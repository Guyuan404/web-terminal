use std::time::{Duration, Instant};

use axum::extract::ws::rejection::WebSocketUpgradeRejection;
use axum::extract::ws::{Message, WebSocket, WebSocketUpgrade};
use axum::extract::{Query, State};
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use axum_extra::extract::cookie::CookieJar;
use futures_util::{SinkExt, StreamExt};
use russh::client::Handle;
use russh::ChannelMsg;
use serde::Deserialize;
use tokio::sync::mpsc;
use tokio::time::timeout;
use tracing::{debug, warn};

use crate::auth::AuthCheck;
use crate::db::HostSecrets;
use crate::monitor::{
    build_collect_command, ErrorNotice, InfoNotice, MonitorMessage, MonitorState,
};
use crate::pool::SshPool;
use crate::routes::extract_sid;
use crate::ssh::ClientHandler;
use crate::AppState;

const COLLECT_INTERVAL: Duration = Duration::from_millis(2000);
const EXEC_TIMEOUT: Duration = Duration::from_secs(15);
const KILL_TIMEOUT: Duration = Duration::from_secs(10);

#[derive(Deserialize)]
pub struct MonitorQuery {
    host_id: Option<String>,
}

pub async fn monitor_ws(
    State(state): State<AppState>,
    jar: CookieJar,
    Query(query): Query<MonitorQuery>,
    ws: Result<WebSocketUpgrade, WebSocketUpgradeRejection>,
) -> Response {
    let sid = extract_sid(&jar);
    if !matches!(
        state.sessions.check_authenticated(sid.as_deref()).await,
        AuthCheck::Valid(_)
    ) {
        return (StatusCode::UNAUTHORIZED, "请先登录").into_response();
    }

    let host_id = match query.host_id {
        Some(id) if !id.trim().is_empty() => id,
        _ => return (StatusCode::BAD_REQUEST, "缺少 host_id 参数").into_response(),
    };

    match ws {
        Ok(ws) => ws.on_upgrade(move |socket| handle_monitor_socket(socket, state, host_id)),
        Err(rejection) => rejection.into_response(),
    }
}

pub(crate) struct ExecOutput {
    pub stdout: String,
    pub stderr: String,
    pub exit_status: Option<u32>,
}

pub(crate) async fn exec_command(
    handle: &Handle<ClientHandler>,
    command: &str,
) -> Result<ExecOutput, String> {
    let mut channel = handle
        .channel_open_session()
        .await
        .map_err(|e| format!("打开 SSH 会话通道失败: {e}"))?;

    channel
        .exec(true, command.to_string())
        .await
        .map_err(|e| format!("发送远端命令失败: {e}"))?;

    let mut stdout: Vec<u8> = Vec::new();
    let mut stderr: Vec<u8> = Vec::new();
    let mut exit_status: Option<u32> = None;

    loop {
        match channel.wait().await {
            Some(ChannelMsg::Data { data }) => stdout.extend_from_slice(&data),
            Some(ChannelMsg::ExtendedData { data, .. }) => stderr.extend_from_slice(&data),
            Some(ChannelMsg::ExitStatus { exit_status: code }) => exit_status = Some(code),
            Some(ChannelMsg::Eof) => {}
            Some(ChannelMsg::Close) | None => break,
            Some(_) => {}
        }
    }

    Ok(ExecOutput {
        stdout: String::from_utf8_lossy(&stdout).into_owned(),
        stderr: String::from_utf8_lossy(&stderr).into_owned(),
        exit_status,
    })
}

async fn collect_output(pool: &SshPool, host: &HostSecrets) -> Result<String, String> {
    let cmd = build_collect_command();
    let mut last_err = String::new();

    for attempt in 0..2 {
        let handle = match pool.acquire(host).await {
            Ok(h) => h,
            Err(e) => {
                pool.invalidate(host).await;
                last_err = e;
                if attempt == 0 {
                    continue;
                }
                break;
            }
        };

        match timeout(EXEC_TIMEOUT, exec_command(&handle, &cmd)).await {
            Ok(Ok(out)) => {
                if out.stdout.trim().is_empty() {
                    let detail = out.stderr.trim();
                    last_err = if detail.is_empty() {
                        "采集命令没有返回数据，目标主机可能不是 Linux 系统".to_string()
                    } else {
                        format!("采集命令执行失败: {detail}")
                    };
                    pool.invalidate(host).await;
                } else {
                    return Ok(out.stdout);
                }
            }
            Ok(Err(e)) => {
                pool.invalidate(host).await;
                last_err = e;
            }
            Err(_) => {
                pool.invalidate(host).await;
                last_err = "采集命令执行超时".to_string();
            }
        }
    }

    Err(last_err)
}

async fn send_message(tx: &mpsc::Sender<String>, msg: &MonitorMessage) -> Result<(), ()> {
    match serde_json::to_string(msg) {
        Ok(text) => tx.send(text).await.map_err(|_| ()),
        Err(e) => {
            warn!("Failed to serialize monitor message: {e}");
            Ok(())
        }
    }
}

fn parse_pid_value(value: &serde_json::Value) -> Option<u32> {
    match value {
        serde_json::Value::Number(n) => n.as_u64().and_then(|v| u32::try_from(v).ok()),
        serde_json::Value::String(s) => s.trim().parse::<u32>().ok(),
        _ => None,
    }
}

async fn handle_kill(
    pool: &SshPool,
    host: &HostSecrets,
    tx: &mpsc::Sender<String>,
    pid: u32,
    signal: &str,
) {
    let sig = signal.trim().to_ascii_uppercase();
    if !matches!(sig.as_str(), "TERM" | "KILL" | "HUP") {
        let _ = send_message(
            tx,
            &MonitorMessage::Error(ErrorNotice::new("不支持的信号，仅支持 TERM、KILL、HUP")),
        )
        .await;
        return;
    }

    let handle = match pool.acquire(host).await {
        Ok(h) => h,
        Err(e) => {
            let _ = send_message(
                tx,
                &MonitorMessage::Error(ErrorNotice::new(format!("连接主机失败: {e}"))),
            )
            .await;
            return;
        }
    };

    // pid is a parsed u32 and sig comes from a strict whitelist, so this
    // command string cannot be influenced by arbitrary client input.
    let cmd = format!("LC_ALL=C kill -s {sig} {pid}");
    match timeout(KILL_TIMEOUT, exec_command(&handle, &cmd)).await {
        Ok(Ok(out)) => {
            let code = out.exit_status.unwrap_or(0);
            if code == 0 && out.stderr.trim().is_empty() {
                let _ = send_message(
                    tx,
                    &MonitorMessage::Info(InfoNotice::new(format!(
                        "已向进程 {pid} 发送 {sig} 信号"
                    ))),
                )
                .await;
            } else {
                let detail = if !out.stderr.trim().is_empty() {
                    out.stderr.trim().to_string()
                } else {
                    format!("退出码 {code}")
                };
                let _ = send_message(
                    tx,
                    &MonitorMessage::Error(ErrorNotice::new(format!("发送信号失败: {detail}"))),
                )
                .await;
            }
        }
        Ok(Err(e)) => {
            pool.invalidate(host).await;
            let _ = send_message(
                tx,
                &MonitorMessage::Error(ErrorNotice::new(format!("发送信号失败: {e}"))),
            )
            .await;
        }
        Err(_) => {
            pool.invalidate(host).await;
            let _ = send_message(
                tx,
                &MonitorMessage::Error(ErrorNotice::new("发送信号超时")),
            )
            .await;
        }
    }
}

async fn handle_client_text(
    pool: &SshPool,
    host: &HostSecrets,
    tx: &mpsc::Sender<String>,
    text: &str,
) {
    let parsed: Result<serde_json::Value, _> = serde_json::from_str(text);
    let Ok(value) = parsed else {
        debug!("Invalid monitor WS message: {text}");
        return;
    };

    if value.get("type").and_then(|v| v.as_str()) != Some("kill") {
        return;
    }

    let signal = value
        .get("signal")
        .and_then(|v| v.as_str())
        .unwrap_or("TERM")
        .to_string();

    match value.get("pid").and_then(parse_pid_value) {
        Some(pid) => handle_kill(pool, host, tx, pid, &signal).await,
        None => {
            let _ = send_message(
                tx,
                &MonitorMessage::Error(ErrorNotice::new("无效的进程 PID")),
            )
            .await;
        }
    }
}

async fn handle_monitor_socket(socket: WebSocket, state: AppState, host_id: String) {
    let (mut ws_tx, mut ws_rx) = socket.split();
    let (msg_tx, mut msg_rx) = mpsc::channel::<String>(128);

    let writer_task = tokio::spawn(async move {
        while let Some(text) = msg_rx.recv().await {
            if ws_tx.send(Message::Text(text.into())).await.is_err() {
                break;
            }
        }
        let _ = ws_tx.close().await;
    });

    let host = match state.db.get_host_secrets(&host_id) {
        Ok(Some(h)) => h,
        Ok(None) => {
            let _ = send_message(
                &msg_tx,
                &MonitorMessage::Error(ErrorNotice::new("目标主机不存在或已被删除")),
            )
            .await;
            drop(msg_tx);
            let _ = writer_task.await;
            return;
        }
        Err(e) => {
            let _ = send_message(
                &msg_tx,
                &MonitorMessage::Error(ErrorNotice::new(format!("读取主机凭据失败: {e}"))),
            )
            .await;
            drop(msg_tx);
            let _ = writer_task.await;
            return;
        }
    };

    let mut monitor_state = MonitorState::new();
    let mut interval = tokio::time::interval(COLLECT_INTERVAL);
    interval.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);

    loop {
        tokio::select! {
            _ = interval.tick() => {
                match collect_output(&state.pool, &host).await {
                    Ok(output) => {
                        match monitor_state.build_snapshot(&output, Instant::now()) {
                            Ok(snapshot) => {
                                if send_message(&msg_tx, &MonitorMessage::Snapshot(snapshot)).await.is_err() {
                                    break;
                                }
                            }
                            Err(e) => {
                                let _ = send_message(&msg_tx, &MonitorMessage::Error(ErrorNotice::new(e))).await;
                                break;
                            }
                        }
                    }
                    Err(e) => {
                        let _ = send_message(&msg_tx, &MonitorMessage::Error(ErrorNotice::new(e))).await;
                        break;
                    }
                }
            }
            frame = ws_rx.next() => {
                match frame {
                    Some(Ok(Message::Text(text))) => {
                        handle_client_text(&state.pool, &host, &msg_tx, &text).await;
                    }
                    Some(Ok(Message::Close(_))) | None => break,
                    Some(Ok(_)) => {}
                    Some(Err(_)) => break,
                }
            }
        }
    }

    drop(msg_tx);
    let _ = writer_task.await;
}

use axum::extract::ws::rejection::WebSocketUpgradeRejection;
use axum::extract::ws::{Message, WebSocket, WebSocketUpgrade};
use axum::extract::State;
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use axum_extra::extract::cookie::CookieJar;
use futures_util::{SinkExt, StreamExt};
use serde::{Deserialize, Serialize};
use tokio::sync::mpsc;
use tokio::task::JoinHandle;
use tracing::warn;

use crate::auth::AuthCheck;
use crate::db::AuthType;
use crate::routes::extract_sid;
use crate::sftp::secrets_to_ssh_auth;
use crate::ssh::{SshAuth, SshConnectParams};
use crate::terminal_sessions::{SessionStatus, TerminalEvent};
use crate::AppState;

#[derive(Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
enum ClientWsMessage {
    ConnectHost {
        host_id: String,
        #[serde(default = "default_cols")]
        cols: u32,
        #[serde(default = "default_rows")]
        rows: u32,
    },
    ConnectSsh {
        hostname: String,
        #[serde(default = "default_port")]
        port: u16,
        username: String,
        #[serde(default = "default_auth_type")]
        auth_type: AuthType,
        #[serde(default)]
        password: Option<String>,
        #[serde(default)]
        private_key: Option<String>,
        #[serde(default)]
        passphrase: Option<String>,
        #[serde(default = "default_cols")]
        cols: u32,
        #[serde(default = "default_rows")]
        rows: u32,
    },
    AttachSession {
        session_id: String,
        #[serde(default = "default_cols")]
        cols: u32,
        #[serde(default = "default_rows")]
        rows: u32,
    },
    Data {
        data: String,
    },
    Resize {
        cols: u32,
        rows: u32,
    },
    DisconnectSsh,
    ReconnectSsh,
    CloseSession,
}

fn default_port() -> u16 {
    22
}

fn default_auth_type() -> AuthType {
    AuthType::Password
}

fn default_cols() -> u32 {
    100
}

fn default_rows() -> u32 {
    30
}

#[derive(Serialize)]
#[serde(tag = "type", rename_all = "snake_case")]
enum ServerWsMessage {
    SessionAttached {
        session_id: String,
        title: String,
        subtitle: String,
        host_id: Option<String>,
        status: SessionStatus,
        label: String,
        scrollback: String,
    },
    DebugInfo { message: String },
    SshConnected { label: String },
    SshError { error: String },
    SshDisconnected { reason: String },
    Output { output: String },
}

struct Attachment {
    session_id: String,
    subscriber_id: u64,
    forward_task: JoinHandle<()>,
}

pub async fn terminal_ws(
    State(state): State<AppState>,
    jar: CookieJar,
    ws: Result<WebSocketUpgrade, WebSocketUpgradeRejection>,
) -> Response {
    let sid = extract_sid(&jar);
    if !matches!(
        state.sessions.check_authenticated(sid.as_deref()).await,
        AuthCheck::Valid(_)
    ) {
        return (StatusCode::UNAUTHORIZED, "请先登录").into_response();
    }

    match ws {
        Ok(ws) => ws.on_upgrade(move |socket| handle_socket(socket, state)),
        Err(rejection) => rejection.into_response(),
    }
}

async fn detach_current(state: &AppState, current: &mut Option<Attachment>) {
    if let Some(att) = current.take() {
        att.forward_task.abort();
        state
            .terminal_sessions
            .detach(&att.session_id, att.subscriber_id);
    }
}

async fn attach_to(
    state: &AppState,
    session_id: &str,
    cols: u32,
    rows: u32,
    out_tx: &mpsc::Sender<ServerWsMessage>,
    current: &mut Option<Attachment>,
) {
    detach_current(state, current).await;
    match state.terminal_sessions.attach(session_id, cols, rows).await {
        Ok(info) => {
            let sid = info.session.id.clone();
            let msg = ServerWsMessage::SessionAttached {
                session_id: sid.clone(),
                title: info.title,
                subtitle: info.subtitle,
                host_id: info.host_id,
                status: info.status,
                label: info.label,
                scrollback: info.scrollback,
            };
            if out_tx.send(msg).await.is_err() {
                state.terminal_sessions.detach(&sid, info.subscriber_id);
                return;
            }

            let tx = out_tx.clone();
            let mut rx = info.event_rx;
            let forward_task = tokio::spawn(async move {
                while let Some(ev) = rx.recv().await {
                    let msg = match ev {
                        TerminalEvent::Output { output } => ServerWsMessage::Output { output },
                        TerminalEvent::SshConnected { label } => {
                            ServerWsMessage::SshConnected { label }
                        }
                        TerminalEvent::SshDisconnected { reason } => {
                            ServerWsMessage::SshDisconnected { reason }
                        }
                        TerminalEvent::SshError { error } => ServerWsMessage::SshError { error },
                        TerminalEvent::DebugInfo { message } => {
                            ServerWsMessage::DebugInfo { message }
                        }
                    };
                    if tx.send(msg).await.is_err() {
                        break;
                    }
                }
            });

            *current = Some(Attachment {
                session_id: sid,
                subscriber_id: info.subscriber_id,
                forward_task,
            });
        }
        Err(err) => {
            let _ = out_tx.send(ServerWsMessage::SshError { error: err }).await;
        }
    }
}

async fn handle_socket(socket: WebSocket, state: AppState) {
    let (mut ws_tx, mut ws_rx) = socket.split();
    let (out_tx, mut out_rx) = mpsc::channel::<ServerWsMessage>(256);

    let writer_task = tokio::spawn(async move {
        while let Some(msg) = out_rx.recv().await {
            if let Ok(json) = serde_json::to_string(&msg) {
                if ws_tx.send(Message::Text(json.into())).await.is_err() {
                    break;
                }
            }
        }
    });

    let _ = out_tx
        .send(ServerWsMessage::DebugInfo {
            message: "WebSocket 通道已建立".to_string(),
        })
        .await;

    let mut current: Option<Attachment> = None;

    while let Some(Ok(frame)) = ws_rx.next().await {
        match frame {
            Message::Text(text) => {
                let parsed: Result<ClientWsMessage, _> = serde_json::from_str(&text);
                match parsed {
                    Ok(ClientWsMessage::ConnectHost {
                        host_id,
                        cols,
                        rows,
                    }) => {
                        detach_current(&state, &mut current).await;
                        match state.db.get_host_secrets(&host_id) {
                            Ok(Some(host)) => match secrets_to_ssh_auth(&host) {
                                Ok(auth) => {
                                    let subtitle = format!(
                                        "{}@{}:{}",
                                        host.username, host.hostname, host.port
                                    );
                                    let title = host.name.clone();
                                    let params = SshConnectParams {
                                        hostname: host.hostname,
                                        port: host.port,
                                        username: host.username,
                                        auth,
                                        cols,
                                        rows,
                                    };
                                    match state.terminal_sessions.create_session(
                                        params,
                                        title,
                                        subtitle,
                                        Some(host_id),
                                    ) {
                                        Ok(session) => {
                                            attach_to(
                                                &state,
                                                &session.id,
                                                cols,
                                                rows,
                                                &out_tx,
                                                &mut current,
                                            )
                                            .await;
                                        }
                                        Err(err) => {
                                            let _ = out_tx
                                                .send(ServerWsMessage::SshError { error: err })
                                                .await;
                                        }
                                    }
                                }
                                Err(err) => {
                                    let _ = out_tx
                                        .send(ServerWsMessage::SshError { error: err })
                                        .await;
                                }
                            },
                            Ok(None) => {
                                let _ = out_tx
                                    .send(ServerWsMessage::SshError {
                                        error: "目标主机不存在或已被删除".to_string(),
                                    })
                                    .await;
                            }
                            Err(e) => {
                                let _ = out_tx
                                    .send(ServerWsMessage::SshError {
                                        error: format!("读取主机凭据失败: {e}"),
                                    })
                                    .await;
                            }
                        }
                    }
                    Ok(ClientWsMessage::ConnectSsh {
                        hostname,
                        port,
                        username,
                        auth_type,
                        password,
                        private_key,
                        passphrase,
                        cols,
                        rows,
                    }) => {
                        detach_current(&state, &mut current).await;
                        let auth_res = match auth_type {
                            AuthType::Password => password
                                .filter(|s| !s.is_empty())
                                .map(SshAuth::Password)
                                .ok_or_else(|| "请输入 SSH 密码".to_string()),
                            AuthType::Key => private_key
                                .filter(|s| !s.trim().is_empty())
                                .map(|key_pem| SshAuth::PrivateKey {
                                    key_pem,
                                    passphrase,
                                })
                                .ok_or_else(|| "请输入 SSH 私钥内容".to_string()),
                        };

                        match auth_res {
                            Ok(auth) => {
                                let title = format!("{username}@{hostname}");
                                let subtitle = format!("{hostname}:{port}");
                                let params = SshConnectParams {
                                    hostname,
                                    port,
                                    username,
                                    auth,
                                    cols,
                                    rows,
                                };
                                match state.terminal_sessions.create_session(
                                    params,
                                    title,
                                    subtitle,
                                    None,
                                ) {
                                    Ok(session) => {
                                        attach_to(
                                            &state,
                                            &session.id,
                                            cols,
                                            rows,
                                            &out_tx,
                                            &mut current,
                                        )
                                        .await;
                                    }
                                    Err(err) => {
                                        let _ = out_tx
                                            .send(ServerWsMessage::SshError { error: err })
                                            .await;
                                    }
                                }
                            }
                            Err(err) => {
                                let _ = out_tx
                                    .send(ServerWsMessage::SshError { error: err })
                                    .await;
                            }
                        }
                    }
                    Ok(ClientWsMessage::AttachSession {
                        session_id,
                        cols,
                        rows,
                    }) => {
                        attach_to(&state, &session_id, cols, rows, &out_tx, &mut current).await;
                    }
                    Ok(ClientWsMessage::Data { data }) => {
                        if let Some(ref att) = current {
                            state
                                .terminal_sessions
                                .input(&att.session_id, data)
                                .await;
                        }
                    }
                    Ok(ClientWsMessage::Resize { cols, rows }) => {
                        if let Some(ref att) = current {
                            state
                                .terminal_sessions
                                .resize(&att.session_id, cols, rows)
                                .await;
                        }
                    }
                    Ok(ClientWsMessage::DisconnectSsh) => {
                        if let Some(ref att) = current {
                            state.terminal_sessions.disconnect(&att.session_id).await;
                        }
                    }
                    Ok(ClientWsMessage::ReconnectSsh) => {
                        if let Some(ref att) = current {
                            if let Err(err) =
                                state.terminal_sessions.reconnect(&att.session_id).await
                            {
                                let _ = out_tx
                                    .send(ServerWsMessage::SshError { error: err })
                                    .await;
                            }
                        }
                    }
                    Ok(ClientWsMessage::CloseSession) => {
                        if let Some(ref att) = current {
                            let id = att.session_id.clone();
                            state.terminal_sessions.close(&id).await;
                        }
                        detach_current(&state, &mut current).await;
                    }
                    Err(e) => {
                        warn!("Invalid WS message: {e}");
                        let _ = out_tx
                            .send(ServerWsMessage::DebugInfo {
                                message: format!("无效的客户端消息: {e}"),
                            })
                            .await;
                    }
                }
            }
            Message::Close(_) => break,
            Message::Ping(_) | Message::Pong(_) | Message::Binary(_) => {}
        }
    }

    // 只解除订阅，保持后端终端会话与 SSH 连接常驻
    detach_current(&state, &mut current).await;
    drop(out_tx);
    let _ = writer_task.await;
}

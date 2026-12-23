use std::sync::Arc;
use std::time::Duration;

use async_trait::async_trait;
use russh::client;
use russh::ChannelMsg;
use tokio::sync::mpsc;
use tokio::time::timeout;

#[derive(Debug, Clone)]
pub enum SshAuth {
    Password(String),
    PrivateKey {
        key_pem: String,
        passphrase: Option<String>,
    },
}

#[derive(Debug, Clone)]
pub struct SshConnectParams {
    pub hostname: String,
    pub port: u16,
    pub username: String,
    pub auth: SshAuth,
    pub cols: u32,
    pub rows: u32,
}

#[derive(Debug)]
pub enum SshCommand {
    Input(Vec<u8>),
    Resize { cols: u32, rows: u32 },
    Disconnect,
}

#[derive(Debug)]
pub enum SshEvent {
    Output(String),
    Debug(String),
    Closed(String),
}

pub(crate) struct ClientHandler;

#[async_trait]
impl client::Handler for ClientHandler {
    type Error = russh::Error;

    async fn check_server_key(
        &mut self,
        _server_public_key: &russh_keys::PublicKey,
    ) -> Result<bool, Self::Error> {
        Ok(true)
    }
}

/// Shared authenticated SSH connection builder used by both Terminal PTY and SFTP.
pub(crate) async fn open_authenticated_handle(
    hostname: &str,
    port: u16,
    username: &str,
    auth: &SshAuth,
) -> Result<client::Handle<ClientHandler>, String> {
    let config = Arc::new(client::Config {
        inactivity_timeout: Some(Duration::from_secs(300)),
        keepalive_interval: Some(Duration::from_secs(30)),
        keepalive_max: 3,
        ..Default::default()
    });

    let addr = if hostname.contains(':') {
        format!("[{hostname}]:{port}")
    } else {
        format!("{hostname}:{port}")
    };

    let mut handle = timeout(
        Duration::from_secs(30),
        client::connect(config, addr, ClientHandler),
    )
    .await
    .map_err(|_| "SSH 连接超时（30 秒）".to_string())?
    .map_err(|e| format!("无法建立 TCP/SSH 连接: {e}"))?;

    let auth_ok = match auth {
        SshAuth::Password(password) => timeout(
            Duration::from_secs(30),
            handle.authenticate_password(username, password),
        )
        .await
        .map_err(|_| "SSH 密码认证超时".to_string())?
        .map_err(|e| format!("SSH 密码认证错误: {e}"))?,

        SshAuth::PrivateKey {
            key_pem,
            passphrase,
        } => {
            let key_pair = russh_keys::decode_secret_key(
                key_pem,
                passphrase.as_deref().filter(|s| !s.is_empty()),
            )
            .map_err(|e| format!("SSH 私钥解析失败（请检查格式或私钥口令）: {e}"))?;

            let key_arc = Arc::new(key_pair);
            let candidates: Vec<Option<russh_keys::HashAlg>> = if key_arc.algorithm().is_rsa() {
                vec![
                    Some(russh_keys::HashAlg::Sha512),
                    Some(russh_keys::HashAlg::Sha256),
                    None,
                ]
            } else {
                vec![None]
            };

            let mut authenticated = false;
            for hash_alg in candidates {
                let key_with_alg =
                    russh_keys::key::PrivateKeyWithHashAlg::new(Arc::clone(&key_arc), hash_alg)
                        .map_err(|e| format!("私钥签名算法初始化失败: {e}"))?;

                let ok = timeout(
                    Duration::from_secs(30),
                    handle.authenticate_publickey(username, key_with_alg),
                )
                .await
                .map_err(|_| "SSH 私钥认证超时".to_string())?
                .map_err(|e| format!("SSH 私钥认证错误: {e}"))?;

                if ok {
                    authenticated = true;
                    break;
                }
            }
            authenticated
        }
    };

    if !auth_ok {
        return Err("SSH 认证失败：用户名、密码或私钥无效".to_string());
    }

    Ok(handle)
}

#[derive(Clone)]
pub struct SshSessionHandle {
    pub cmd_tx: mpsc::Sender<SshCommand>,
}

impl SshSessionHandle {
    pub async fn send_input(&self, data: Vec<u8>) -> Result<(), String> {
        self.cmd_tx
            .send(SshCommand::Input(data))
            .await
            .map_err(|_| "SSH 会话已关闭".to_string())
    }

    pub async fn resize(&self, cols: u32, rows: u32) -> Result<(), String> {
        self.cmd_tx
            .send(SshCommand::Resize { cols, rows })
            .await
            .map_err(|_| "SSH 会话已关闭".to_string())
    }

    pub async fn disconnect(&self) {
        let _ = self.cmd_tx.send(SshCommand::Disconnect).await;
    }
}

pub async fn connect_ssh(
    params: SshConnectParams,
    event_tx: mpsc::Sender<SshEvent>,
) -> Result<SshSessionHandle, String> {
    let auth_label = match &params.auth {
        SshAuth::Password(_) => "密码认证",
        SshAuth::PrivateKey { .. } => "私钥认证",
    };

    let _ = event_tx
        .send(SshEvent::Debug(format!(
            "开始连接到 {}:{}（{}@{}，{}）",
            params.hostname, params.port, params.username, params.hostname, auth_label
        )))
        .await;

    let handle =
        open_authenticated_handle(&params.hostname, params.port, &params.username, &params.auth)
            .await?;

    let _ = event_tx
        .send(SshEvent::Debug("SSH 认证成功，正在申请 PTY 通道...".to_string()))
        .await;

    let mut channel = handle
        .channel_open_session()
        .await
        .map_err(|e| format!("无法打开 SSH 会话通道: {e}"))?;

    let cols = params.cols.clamp(20, 500);
    let rows = params.rows.clamp(5, 200);

    channel
        .request_pty(false, "xterm-256color", cols, rows, 0, 0, &[])
        .await
        .map_err(|e| format!("请求 PTY 失败: {e}"))?;

    channel
        .request_shell(false)
        .await
        .map_err(|e| format!("启动远端 Shell 失败: {e}"))?;

    let _ = event_tx
        .send(SshEvent::Debug(format!("Shell 通道已就绪 ({cols}x{rows})")))
        .await;

    let (cmd_tx, mut cmd_rx) = mpsc::channel::<SshCommand>(256);

    tokio::spawn(async move {
        let mut close_reason = "SSH 连接已关闭".to_string();
        loop {
            tokio::select! {
                Some(cmd) = cmd_rx.recv() => {
                    match cmd {
                        SshCommand::Input(bytes) => {
                            if let Err(e) = channel.data(&bytes[..]).await {
                                close_reason = format!("发送数据失败: {e}");
                                break;
                            }
                        }
                        SshCommand::Resize { cols, rows } => {
                            let c = cols.clamp(20, 500);
                            let r = rows.clamp(5, 200);
                            if let Err(e) = channel.window_change(c, r, 0, 0).await {
                                let _ = event_tx
                                    .send(SshEvent::Debug(format!("调整终端尺寸失败: {e}")))
                                    .await;
                            }
                        }
                        SshCommand::Disconnect => {
                            let _ = channel.eof().await;
                            let _ = channel.close().await;
                            close_reason = "已主动断开 SSH 连接".to_string();
                            break;
                        }
                    }
                }
                msg = channel.wait() => {
                    match msg {
                        Some(ChannelMsg::Data { data }) => {
                            let text = String::from_utf8_lossy(&data).into_owned();
                            if event_tx.send(SshEvent::Output(text)).await.is_err() {
                                break;
                            }
                        }
                        Some(ChannelMsg::ExtendedData { data, .. }) => {
                            let text = String::from_utf8_lossy(&data).into_owned();
                            if event_tx.send(SshEvent::Output(text)).await.is_err() {
                                break;
                            }
                        }
                        Some(ChannelMsg::Eof) | Some(ChannelMsg::Close) | None => {
                            close_reason = "远端已关闭 Shell 会话".to_string();
                            break;
                        }
                        Some(ChannelMsg::ExitStatus { exit_status }) => {
                            let _ = event_tx
                                .send(SshEvent::Debug(format!("远端进程退出，状态码: {exit_status}")))
                                .await;
                        }
                        Some(_) => {}
                    }
                }
            }
        }

        let _ = handle
            .disconnect(russh::Disconnect::ByApplication, "closed", "en")
            .await;
        let _ = event_tx.send(SshEvent::Closed(close_reason)).await;
    });

    Ok(SshSessionHandle { cmd_tx })
}

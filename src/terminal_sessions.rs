use std::collections::HashMap;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use serde::Serialize;
use tokio::sync::mpsc;
use uuid::Uuid;

use crate::ssh::{connect_ssh, SshConnectParams, SshEvent, SshSessionHandle};

pub const SCROLLBACK_LIMIT: usize = 200 * 1024;

const MIN_COLS: u32 = 20;
const MAX_COLS: u32 = 500;
const MIN_ROWS: u32 = 5;
const MAX_ROWS: u32 = 200;

pub fn now_unix() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0)
}

pub fn clamp_cols(cols: u32) -> u32 {
    cols.clamp(MIN_COLS, MAX_COLS)
}

pub fn clamp_rows(rows: u32) -> u32 {
    rows.clamp(MIN_ROWS, MAX_ROWS)
}

/// Appends `chunk` to `buf`, then trims from the head so that `buf.len() <= limit`.
/// Trimming always lands on a UTF-8 char boundary, so multi-byte characters are never split.
pub fn append_scrollback(buf: &mut String, chunk: &str, limit: usize) {
    buf.push_str(chunk);
    if buf.len() <= limit {
        return;
    }
    let mut cut = buf.len() - limit;
    while cut < buf.len() && !buf.is_char_boundary(cut) {
        cut += 1;
    }
    if cut >= buf.len() {
        buf.clear();
    } else if cut > 0 {
        buf.drain(..cut);
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum SessionStatus {
    Connecting,
    Connected,
    Disconnected,
    Error,
}

#[derive(Debug, Clone, Serialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum TerminalEvent {
    Output { output: String },
    SshConnected { label: String },
    SshDisconnected { reason: String },
    SshError { error: String },
    DebugInfo { message: String },
}

#[derive(Debug, Clone, Serialize)]
pub struct SessionSummary {
    pub id: String,
    pub title: String,
    pub subtitle: String,
    pub host_id: Option<String>,
    pub status: SessionStatus,
    pub created_at: i64,
    pub last_active: i64,
}

struct SessionInner {
    last_active: i64,
    status: SessionStatus,
    cols: u32,
    rows: u32,
    scrollback: String,
    subscribers: HashMap<u64, mpsc::UnboundedSender<TerminalEvent>>,
    ssh: Option<SshSessionHandle>,
    closed: bool,
    generation: u64,
}

pub struct TerminalSession {
    pub id: String,
    pub title: String,
    pub subtitle: String,
    pub host_id: Option<String>,
    pub label: String,
    pub created_at: i64,
    params: SshConnectParams,
    inner: Mutex<SessionInner>,
}

pub struct AttachInfo {
    pub session: Arc<TerminalSession>,
    pub subscriber_id: u64,
    pub event_rx: mpsc::UnboundedReceiver<TerminalEvent>,
    pub scrollback: String,
    pub title: String,
    pub subtitle: String,
    pub host_id: Option<String>,
    pub status: SessionStatus,
    pub label: String,
    pub cols: u32,
    pub rows: u32,
}

struct ManagerInner {
    sessions: Mutex<HashMap<String, Arc<TerminalSession>>>,
    ttl_secs: u64,
    max_sessions: usize,
    next_subscriber_id: AtomicU64,
}

#[derive(Clone)]
pub struct TerminalSessionManager {
    inner: Arc<ManagerInner>,
}

fn broadcast(
    subscribers: &mut HashMap<u64, mpsc::UnboundedSender<TerminalEvent>>,
    event: TerminalEvent,
) {
    subscribers.retain(|_, tx| tx.send(event.clone()).is_ok());
}

impl TerminalSession {
    fn handle_ssh_event(&self, generation: u64, ev: SshEvent) {
        let mut inner = match self.inner.lock() {
            Ok(g) => g,
            Err(_) => return,
        };
        if inner.closed || inner.generation != generation {
            return;
        }
        match ev {
            SshEvent::Output(output) => {
                append_scrollback(&mut inner.scrollback, &output, SCROLLBACK_LIMIT);
                inner.last_active = now_unix();
                broadcast(&mut inner.subscribers, TerminalEvent::Output { output });
            }
            SshEvent::Debug(message) => {
                broadcast(&mut inner.subscribers, TerminalEvent::DebugInfo { message });
            }
            SshEvent::Closed(reason) => {
                inner.ssh = None;
                inner.status = SessionStatus::Disconnected;
                inner.last_active = now_unix();
                broadcast(
                    &mut inner.subscribers,
                    TerminalEvent::SshDisconnected { reason },
                );
            }
        }
    }
}

impl TerminalSessionManager {
    pub fn new(ttl_secs: u64, max_sessions: usize) -> Self {
        Self {
            inner: Arc::new(ManagerInner {
                sessions: Mutex::new(HashMap::new()),
                ttl_secs,
                max_sessions,
                next_subscriber_id: AtomicU64::new(1),
            }),
        }
    }

    pub fn spawn_cleanup_task(&self) {
        let inner = self.inner.clone();
        tokio::spawn(async move {
            let mut ticker = tokio::time::interval(Duration::from_secs(60));
            ticker.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
            loop {
                ticker.tick().await;
                let now = now_unix();
                let ttl = inner.ttl_secs as i64;
                let expired: Vec<Arc<TerminalSession>> = {
                    let mut map = match inner.sessions.lock() {
                        Ok(g) => g,
                        Err(_) => continue,
                    };
                    let expired_ids: Vec<String> = map
                        .iter()
                        .filter_map(|(id, s)| {
                            let si = s.inner.lock().ok()?;
                            if si.subscribers.is_empty() && now - si.last_active > ttl {
                                Some(id.clone())
                            } else {
                                None
                            }
                        })
                        .collect();
                    expired_ids
                        .into_iter()
                        .filter_map(|id| map.remove(&id))
                        .collect()
                };
                for s in expired {
                    let ssh = {
                        let mut si = match s.inner.lock() {
                            Ok(g) => g,
                            Err(_) => continue,
                        };
                        si.closed = true;
                        si.generation = si.generation.wrapping_add(1);
                        si.status = SessionStatus::Disconnected;
                        si.subscribers.clear();
                        si.ssh.take()
                    };
                    if let Some(handle) = ssh {
                        handle.disconnect().await;
                    }
                }
            }
        });
    }

    pub fn create_session(
        &self,
        params: SshConnectParams,
        title: String,
        subtitle: String,
        host_id: Option<String>,
    ) -> Result<Arc<TerminalSession>, String> {
        let label = format!("{}@{}:{}", params.username, params.hostname, params.port);
        let cols = clamp_cols(params.cols);
        let rows = clamp_rows(params.rows);
        let mut params = params;
        params.cols = cols;
        params.rows = rows;

        let mut map = self
            .inner
            .sessions
            .lock()
            .map_err(|_| "终端会话管理器不可用".to_string())?;
        if map.len() >= self.inner.max_sessions {
            return Err("会话数量已达上限，请先关闭不用的终端标签".to_string());
        }
        let id = Uuid::new_v4().to_string();
        let now = now_unix();
        let session = Arc::new(TerminalSession {
            id: id.clone(),
            title,
            subtitle,
            host_id,
            label,
            created_at: now,
            params,
            inner: Mutex::new(SessionInner {
                last_active: now,
                status: SessionStatus::Connecting,
                cols,
                rows,
                scrollback: String::new(),
                subscribers: HashMap::new(),
                ssh: None,
                closed: false,
                generation: 1,
            }),
        });
        map.insert(id, session.clone());
        drop(map);

        spawn_connect_task(session.clone());
        Ok(session)
    }

    pub async fn attach(&self, id: &str, cols: u32, rows: u32) -> Result<AttachInfo, String> {
        let session = {
            let map = self
                .inner
                .sessions
                .lock()
                .map_err(|_| "会话不存在或已过期".to_string())?;
            map.get(id).cloned()
        }
        .ok_or_else(|| "会话不存在或已过期".to_string())?;

        let cols = clamp_cols(cols);
        let rows = clamp_rows(rows);
        let subscriber_id = self
            .inner
            .next_subscriber_id
            .fetch_add(1, Ordering::Relaxed);
        let (tx, event_rx) = mpsc::unbounded_channel::<TerminalEvent>();

        let (scrollback, status, label, title, subtitle, host_id, ssh) = {
            let mut inner = session
                .inner
                .lock()
                .map_err(|_| "会话不存在或已过期".to_string())?;
            if inner.closed {
                return Err("会话不存在或已过期".to_string());
            }
            inner.subscribers.insert(subscriber_id, tx);
            let scrollback = inner.scrollback.clone();
            inner.cols = cols;
            inner.rows = rows;
            inner.last_active = now_unix();
            (
                scrollback,
                inner.status,
                session.label.clone(),
                session.title.clone(),
                session.subtitle.clone(),
                session.host_id.clone(),
                inner.ssh.clone(),
            )
        };

        if status == SessionStatus::Connected {
            if let Some(handle) = ssh {
                let _ = handle.resize(cols, rows).await;
            }
        }

        Ok(AttachInfo {
            session,
            subscriber_id,
            event_rx,
            scrollback,
            title,
            subtitle,
            host_id,
            status,
            label,
            cols,
            rows,
        })
    }

    pub fn detach(&self, id: &str, subscriber_id: u64) {
        let session = {
            let map = match self.inner.sessions.lock() {
                Ok(g) => g,
                Err(_) => return,
            };
            map.get(id).cloned()
        };
        if let Some(session) = session {
            if let Ok(mut inner) = session.inner.lock() {
                inner.subscribers.remove(&subscriber_id);
                inner.last_active = now_unix();
            }
        }
    }

    pub async fn input(&self, id: &str, data: String) {
        let ssh = self.ssh_handle(id);
        if let Some(handle) = ssh {
            if let Err(e) = handle.send_input(data.into_bytes()).await {
                tracing::debug!("Failed to write SSH input: {e}");
            }
        }
    }

    pub async fn resize(&self, id: &str, cols: u32, rows: u32) {
        let cols = clamp_cols(cols);
        let rows = clamp_rows(rows);
        let ssh = {
            let session = self.get(id);
            match session {
                Some(session) => match session.inner.lock() {
                    Ok(mut inner) => {
                        inner.cols = cols;
                        inner.rows = rows;
                        inner.last_active = now_unix();
                        inner.ssh.clone()
                    }
                    Err(_) => None,
                },
                None => None,
            }
        };
        if let Some(handle) = ssh {
            let _ = handle.resize(cols, rows).await;
        }
    }

    pub async fn disconnect(&self, id: &str) {
        let ssh = {
            let session = self.get(id);
            match session {
                Some(session) => match session.inner.lock() {
                    Ok(mut inner) => {
                        inner.last_active = now_unix();
                        inner.ssh.take()
                    }
                    Err(_) => None,
                },
                None => None,
            }
        };
        if let Some(handle) = ssh {
            handle.disconnect().await;
        }
    }

    pub async fn reconnect(&self, id: &str) -> Result<(), String> {
        let session = self
            .get(id)
            .ok_or_else(|| "会话不存在或已过期".to_string())?;
        let old_ssh = {
            let mut inner = session
                .inner
                .lock()
                .map_err(|_| "会话不存在或已过期".to_string())?;
            if inner.closed {
                return Err("会话不存在或已过期".to_string());
            }
            inner.generation = inner.generation.wrapping_add(1);
            inner.status = SessionStatus::Connecting;
            inner.last_active = now_unix();
            broadcast(
                &mut inner.subscribers,
                TerminalEvent::DebugInfo {
                    message: "正在重新连接…".to_string(),
                },
            );
            inner.ssh.take()
        };
        if let Some(handle) = old_ssh {
            handle.disconnect().await;
        }
        spawn_connect_task(session);
        Ok(())
    }

    pub async fn close(&self, id: &str) -> bool {
        let removed = {
            let mut map = match self.inner.sessions.lock() {
                Ok(g) => g,
                Err(_) => return false,
            };
            map.remove(id)
        };
        let Some(session) = removed else {
            return false;
        };
        let ssh = {
            match session.inner.lock() {
                Ok(mut inner) => {
                    inner.closed = true;
                    inner.generation = inner.generation.wrapping_add(1);
                    inner.status = SessionStatus::Disconnected;
                    broadcast(
                        &mut inner.subscribers,
                        TerminalEvent::SshDisconnected {
                            reason: "会话已关闭".to_string(),
                        },
                    );
                    inner.subscribers.clear();
                    inner.ssh.take()
                }
                Err(_) => None,
            }
        };
        if let Some(handle) = ssh {
            handle.disconnect().await;
        }
        true
    }

    pub fn list(&self) -> Vec<SessionSummary> {
        let sessions: Vec<Arc<TerminalSession>> = {
            let map = match self.inner.sessions.lock() {
                Ok(g) => g,
                Err(_) => return Vec::new(),
            };
            map.values().cloned().collect()
        };
        let mut out: Vec<SessionSummary> = sessions
            .into_iter()
            .filter_map(|s| {
                let inner = s.inner.lock().ok()?;
                Some(SessionSummary {
                    id: s.id.clone(),
                    title: s.title.clone(),
                    subtitle: s.subtitle.clone(),
                    host_id: s.host_id.clone(),
                    status: inner.status,
                    created_at: s.created_at,
                    last_active: inner.last_active,
                })
            })
            .collect();
        out.sort_by(|a, b| a.created_at.cmp(&b.created_at).then_with(|| a.id.cmp(&b.id)));
        out
    }

    fn get(&self, id: &str) -> Option<Arc<TerminalSession>> {
        let map = self.inner.sessions.lock().ok()?;
        map.get(id).cloned()
    }

    fn ssh_handle(&self, id: &str) -> Option<SshSessionHandle> {
        let session = self.get(id)?;
        let inner = session.inner.lock().ok()?;
        inner.ssh.clone()
    }
}

fn spawn_connect_task(session: Arc<TerminalSession>) {
    tokio::spawn(async move {
        let generation = match session.inner.lock() {
            Ok(inner) => {
                if inner.closed {
                    return;
                }
                inner.generation
            }
            Err(_) => return,
        };

        let (ev_tx, mut ev_rx) = mpsc::channel::<SshEvent>(256);
        let forward_session = session.clone();
        let forwarder = tokio::spawn(async move {
            while let Some(ev) = ev_rx.recv().await {
                forward_session.handle_ssh_event(generation, ev);
            }
        });

        let mut params = session.params.clone();
        {
            let inner = match session.inner.lock() {
                Ok(g) => g,
                Err(_) => return,
            };
            params.cols = inner.cols;
            params.rows = inner.rows;
        }

        match connect_ssh(params, ev_tx).await {
            Ok(handle) => {
                let stale = {
                    match session.inner.lock() {
                        Ok(mut inner) => {
                            if inner.closed || inner.generation != generation {
                                true
                            } else {
                                inner.ssh = Some(handle.clone());
                                inner.status = SessionStatus::Connected;
                                inner.last_active = now_unix();
                                broadcast(
                                    &mut inner.subscribers,
                                    TerminalEvent::SshConnected {
                                        label: session.label.clone(),
                                    },
                                );
                                false
                            }
                        }
                        Err(_) => true,
                    }
                };
                if stale {
                    handle.disconnect().await;
                }
            }
            Err(e) => {
                let _ = forwarder.await;
                if let Ok(mut inner) = session.inner.lock() {
                    if !inner.closed && inner.generation == generation {
                        inner.status = SessionStatus::Error;
                        inner.last_active = now_unix();
                        broadcast(&mut inner.subscribers, TerminalEvent::SshError { error: e });
                    }
                }
            }
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ssh::SshAuth;

    fn dummy_params() -> SshConnectParams {
        SshConnectParams {
            hostname: "127.0.0.1".to_string(),
            port: 1,
            username: "root".to_string(),
            auth: SshAuth::Password("pw".to_string()),
            cols: 80,
            rows: 24,
        }
    }

    #[test]
    fn append_scrollback_keeps_content_under_limit() {
        let mut buf = String::new();
        append_scrollback(&mut buf, "hello", 100);
        append_scrollback(&mut buf, " world", 100);
        assert_eq!(buf, "hello world");
    }

    #[test]
    fn append_scrollback_trims_head_to_limit() {
        let mut buf = String::from("abcdef");
        append_scrollback(&mut buf, "ghij", 5);
        assert_eq!(buf, "fghij");
        assert!(buf.len() <= 5);
    }

    #[test]
    fn append_scrollback_utf8_boundary_safe() {
        let mut buf = String::new();
        append_scrollback(&mut buf, "a中b文c", 7);
        assert!(buf.len() <= 7);
        assert!(buf.is_char_boundary(0));
        // total bytes = 1 + 3 + 1 + 3 + 1 = 9, cut starts at 2 -> advances to 4
        assert_eq!(buf, "b文c");
    }

    #[test]
    fn append_scrollback_chinese_heavy_never_panics() {
        let mut buf = String::new();
        let chunk = "终端输出中文测试数据";
        for _ in 0..500 {
            append_scrollback(&mut buf, chunk, 37);
            assert!(buf.len() <= 37);
            assert!(buf.chars().count() >= 9);
            assert!(buf.ends_with('据'));
        }
    }

    #[test]
    fn append_scrollback_preserves_ansi_when_not_trimmed() {
        let mut buf = String::new();
        let chunk = "\x1b[32m中文\x1b[0m";
        append_scrollback(&mut buf, chunk, 1024);
        assert_eq!(buf, chunk);
    }

    #[test]
    fn append_scrollback_respects_large_limit() {
        let mut buf = String::new();
        let chunk = "0123456789abcdef";
        for _ in 0..20000 {
            append_scrollback(&mut buf, chunk, SCROLLBACK_LIMIT);
        }
        assert!(buf.len() <= SCROLLBACK_LIMIT);
        assert!(buf.len() > SCROLLBACK_LIMIT - 64);
        assert!(buf.is_char_boundary(0));
    }

    #[tokio::test]
    async fn manager_enforces_max_sessions_and_lifecycle() {
        let manager = TerminalSessionManager::new(3600, 1);
        let s = manager
            .create_session(
                dummy_params(),
                "h1".to_string(),
                "root@127.0.0.1:1".to_string(),
                Some("host-1".to_string()),
            )
            .expect("first create");

        let err = manager
            .create_session(
                dummy_params(),
                "h2".to_string(),
                "root@127.0.0.1:1".to_string(),
                None,
            )
            .err()
            .expect("second create should fail");
        assert_eq!(err, "会话数量已达上限，请先关闭不用的终端标签");

        let info = manager.attach(&s.id, 10, 1000).await.expect("attach");
        assert_eq!(info.cols, 20);
        assert_eq!(info.rows, 200);
        assert_eq!(info.status, SessionStatus::Connecting);
        assert!(info.scrollback.is_empty());
        assert_eq!(info.title, "h1");
        assert_eq!(info.host_id.as_deref(), Some("host-1"));

        let list = manager.list();
        assert_eq!(list.len(), 1);
        assert_eq!(list[0].id, s.id);
        assert_eq!(list[0].host_id.as_deref(), Some("host-1"));

        manager.detach(&s.id, info.subscriber_id);
        assert_eq!(manager.list().len(), 1);

        assert!(manager.close(&s.id).await);
        assert!(!manager.close(&s.id).await);
        assert!(manager.list().is_empty());
        assert!(manager.attach(&s.id, 80, 24).await.is_err());
    }

    #[test]
    fn session_summary_and_event_serialization() {
        let summary = SessionSummary {
            id: "id".to_string(),
            title: "t".to_string(),
            subtitle: "s".to_string(),
            host_id: None,
            status: SessionStatus::Connected,
            created_at: 1,
            last_active: 2,
        };
        let v = serde_json::to_value(&summary).unwrap();
        assert_eq!(v["status"], "connected");
        assert_eq!(v["host_id"], serde_json::Value::Null);
        assert!(v.get("created_at").is_some());

        let ev = TerminalEvent::SshDisconnected {
            reason: "bye".to_string(),
        };
        let v = serde_json::to_value(&ev).unwrap();
        assert_eq!(v["type"], "ssh_disconnected");
        assert_eq!(v["reason"], "bye");

        let ev = TerminalEvent::Output {
            output: "x".to_string(),
        };
        let v = serde_json::to_value(&ev).unwrap();
        assert_eq!(v["type"], "output");
        assert_eq!(v["output"], "x");
    }
}

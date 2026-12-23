use std::time::{Duration, Instant};

use axum::extract::{Path, State};
use axum::http::{HeaderMap, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::Json;
use axum_extra::extract::cookie::CookieJar;
use serde::{Deserialize, Serialize};
use tokio::net::TcpStream;
use tokio::process::Command;
use tokio::time::timeout;

use crate::db::HostUpsertInput;
use crate::routes::{require_auth, require_auth_and_csrf};
use crate::AppState;

pub async fn list_hosts(State(state): State<AppState>, jar: CookieJar) -> Response {
    if let Err(resp) = require_auth(&state, &jar).await {
        return resp;
    }

    match state.db.list_hosts() {
        Ok(hosts) => Json(serde_json::json!({ "hosts": hosts })).into_response(),
        Err(e) => (
            StatusCode::INTERNAL_SERVER_ERROR,
            Json(serde_json::json!({ "error": e })),
        )
            .into_response(),
    }
}

pub async fn create_host(
    State(state): State<AppState>,
    jar: CookieJar,
    headers: HeaderMap,
    Json(payload): Json<HostUpsertInput>,
) -> Response {
    if let Err(resp) = require_auth_and_csrf(&state, &jar, &headers).await {
        return resp;
    }

    match state.db.create_host(payload) {
        Ok(host) => (
            StatusCode::CREATED,
            Json(serde_json::json!({ "host": host })),
        )
            .into_response(),
        Err(e) => (
            StatusCode::BAD_REQUEST,
            Json(serde_json::json!({ "error": e })),
        )
            .into_response(),
    }
}

pub async fn update_host(
    State(state): State<AppState>,
    jar: CookieJar,
    headers: HeaderMap,
    Path(id): Path<String>,
    Json(payload): Json<HostUpsertInput>,
) -> Response {
    if let Err(resp) = require_auth_and_csrf(&state, &jar, &headers).await {
        return resp;
    }

    match state.db.update_host(&id, payload) {
        Ok(Some(host)) => Json(serde_json::json!({ "host": host })).into_response(),
        Ok(None) => (
            StatusCode::NOT_FOUND,
            Json(serde_json::json!({ "error": "主机不存在" })),
        )
            .into_response(),
        Err(e) => (
            StatusCode::BAD_REQUEST,
            Json(serde_json::json!({ "error": e })),
        )
            .into_response(),
    }
}

pub async fn delete_host(
    State(state): State<AppState>,
    jar: CookieJar,
    headers: HeaderMap,
    Path(id): Path<String>,
) -> Response {
    if let Err(resp) = require_auth_and_csrf(&state, &jar, &headers).await {
        return resp;
    }

    match state.db.delete_host(&id) {
        Ok(true) => Json(serde_json::json!({ "deleted": true })).into_response(),
        Ok(false) => (
            StatusCode::NOT_FOUND,
            Json(serde_json::json!({ "error": "主机不存在" })),
        )
            .into_response(),
        Err(e) => (
            StatusCode::INTERNAL_SERVER_ERROR,
            Json(serde_json::json!({ "error": e })),
        )
            .into_response(),
    }
}

pub async fn test_saved_host(
    State(state): State<AppState>,
    jar: CookieJar,
    headers: HeaderMap,
    Path(id): Path<String>,
) -> Response {
    if let Err(resp) = require_auth_and_csrf(&state, &jar, &headers).await {
        return resp;
    }

    let host = match state.db.get_host_public(&id) {
        Ok(Some(h)) => h,
        Ok(None) => {
            return (
                StatusCode::NOT_FOUND,
                Json(serde_json::json!({ "error": "主机不存在" })),
            )
                .into_response();
        }
        Err(e) => {
            return (
                StatusCode::INTERNAL_SERVER_ERROR,
                Json(serde_json::json!({ "error": e })),
            )
                .into_response();
        }
    };

    run_tcp_probe(&host.hostname, host.port, false).await
}

#[derive(Deserialize)]
pub struct TestConnectionRequest {
    hostname: String,
    #[serde(default = "default_port")]
    port: u16,
    #[serde(default)]
    include_ping: bool,
}

fn default_port() -> u16 {
    22
}

#[derive(Serialize)]
struct ProbeResponse {
    hostname: String,
    port: u16,
    tcp_reachable: bool,
    latency_ms: Option<u64>,
    port_check: String,
    ping: Option<String>,
}

pub fn is_valid_hostname(host: &str) -> bool {
    if host.is_empty() || host.len() > 253 || host.starts_with('-') {
        return false;
    }
    host.chars()
        .all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | ':'))
}

pub async fn test_connection(
    State(state): State<AppState>,
    jar: CookieJar,
    headers: HeaderMap,
    Json(payload): Json<TestConnectionRequest>,
) -> Response {
    if let Err(resp) = require_auth_and_csrf(&state, &jar, &headers).await {
        return resp;
    }

    let hostname = payload.hostname.trim();
    if !is_valid_hostname(hostname) || payload.port == 0 {
        return (
            StatusCode::BAD_REQUEST,
            Json(serde_json::json!({ "error": "无效的主机地址或端口" })),
        )
            .into_response();
    }

    run_tcp_probe(hostname, payload.port, payload.include_ping).await
}

async fn run_tcp_probe(hostname: &str, port: u16, include_ping: bool) -> Response {
    let addr = if hostname.contains(':') {
        format!("[{hostname}]:{port}")
    } else {
        format!("{hostname}:{port}")
    };

    let started = Instant::now();
    let (tcp_reachable, latency_ms, port_check) =
        match timeout(Duration::from_secs(5), TcpStream::connect(&addr)).await {
            Ok(Ok(_)) => {
                let ms = started.elapsed().as_millis() as u64;
                (true, Some(ms), format!("TCP 连通成功 ({ms} ms)"))
            }
            Ok(Err(e)) => (false, None, format!("TCP 连接失败: {e}")),
            Err(_) => (false, None, "TCP 连接超时（5 秒）".to_string()),
        };

    let ping = if include_ping {
        Some(run_safe_ping(hostname).await)
    } else {
        None
    };

    Json(ProbeResponse {
        hostname: hostname.to_string(),
        port,
        tcp_reachable,
        latency_ms,
        port_check,
        ping,
    })
    .into_response()
}

async fn run_safe_ping(hostname: &str) -> String {
    let mut cmd = Command::new("ping");
    #[cfg(target_os = "windows")]
    cmd.args(["-n", "2", "-w", "2000", hostname]);
    #[cfg(not(target_os = "windows"))]
    cmd.args(["-c", "2", "-W", "2", hostname]);

    match timeout(Duration::from_secs(6), cmd.output()).await {
        Ok(Ok(out)) => {
            let stdout = String::from_utf8_lossy(&out.stdout);
            let stderr = String::from_utf8_lossy(&out.stderr);
            format!("{stdout}{stderr}").trim().to_string()
        }
        Ok(Err(e)) => format!("ping 不可用: {e}"),
        Err(_) => "ping 超时".to_string(),
    }
}

#[cfg(test)]
mod tests {
    use super::is_valid_hostname;

    #[test]
    fn blocks_command_injection_in_hostname() {
        assert!(is_valid_hostname("prod-01.example.com"));
        assert!(is_valid_hostname("10.0.0.1"));
        assert!(is_valid_hostname("::1"));
        assert!(!is_valid_hostname("127.0.0.1; rm -rf /"));
        assert!(!is_valid_hostname("-oProxyCommand=id"));
    }
}


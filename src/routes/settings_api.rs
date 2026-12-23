use axum::extract::State;
use axum::http::{HeaderMap, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::Json;
use axum_extra::extract::cookie::CookieJar;
use serde::Deserialize;

use crate::db::is_valid_theme;
use crate::routes::{require_auth, require_auth_and_csrf};
use crate::AppState;

pub async fn get_settings(State(state): State<AppState>, jar: CookieJar) -> Response {
    if let Err(resp) = require_auth(&state, &jar).await {
        return resp;
    }
    Json(state.db.get_settings()).into_response()
}

#[derive(Deserialize)]
pub struct HttpsSettingsRequest {
    enabled: bool,
}

pub async fn update_https(
    State(state): State<AppState>,
    jar: CookieJar,
    headers: HeaderMap,
    Json(payload): Json<HttpsSettingsRequest>,
) -> Response {
    if let Err(resp) = require_auth_and_csrf(&state, &jar, &headers).await {
        return resp;
    }

    if let Err(e) = state
        .db
        .set_setting("use_https", if payload.enabled { "true" } else { "false" })
    {
        return (
            StatusCode::INTERNAL_SERVER_ERROR,
            Json(serde_json::json!({ "error": e })),
        )
            .into_response();
    }

    let settings = state.db.get_settings();
    Json(serde_json::json!({
        "settings": settings,
        "message": "HTTPS 设置已保存（重启服务后生效）"
    }))
    .into_response()
}

#[derive(Deserialize)]
pub struct SslSettingsRequest {
    #[serde(rename = "certPath")]
    cert_path: String,
    #[serde(rename = "keyPath")]
    key_path: String,
}

pub async fn update_ssl(
    State(state): State<AppState>,
    jar: CookieJar,
    headers: HeaderMap,
    Json(payload): Json<SslSettingsRequest>,
) -> Response {
    if let Err(resp) = require_auth_and_csrf(&state, &jar, &headers).await {
        return resp;
    }

    let cert = payload.cert_path.trim();
    let key = payload.key_path.trim();
    if cert.is_empty() || key.is_empty() {
        return (
            StatusCode::BAD_REQUEST,
            Json(serde_json::json!({ "error": "证书路径与密钥路径不能为空" })),
        )
            .into_response();
    }

    if let Err(e) = state
        .db
        .set_setting("ssl_cert_path", cert)
        .and_then(|_| state.db.set_setting("ssl_key_path", key))
    {
        return (
            StatusCode::INTERNAL_SERVER_ERROR,
            Json(serde_json::json!({ "error": e })),
        )
            .into_response();
    }

    let settings = state.db.get_settings();
    Json(serde_json::json!({
        "settings": settings,
        "message": "SSL 证书路径已保存（重启服务后生效）"
    }))
    .into_response()
}

#[derive(Deserialize)]
pub struct TerminalSettingsRequest {
    terminal_font_size: u16,
    terminal_theme: String,
}

pub async fn update_terminal(
    State(state): State<AppState>,
    jar: CookieJar,
    headers: HeaderMap,
    Json(payload): Json<TerminalSettingsRequest>,
) -> Response {
    if let Err(resp) = require_auth_and_csrf(&state, &jar, &headers).await {
        return resp;
    }

    let size = payload.terminal_font_size.clamp(10, 28);
    let theme = payload.terminal_theme.trim();
    if theme.is_empty() {
        return (
            StatusCode::BAD_REQUEST,
            Json(serde_json::json!({ "error": "终端主题不能为空" })),
        )
            .into_response();
    }

    if let Err(e) = state
        .db
        .set_setting("terminal_font_size", &size.to_string())
        .and_then(|_| state.db.set_setting("terminal_theme", theme))
    {
        return (
            StatusCode::INTERNAL_SERVER_ERROR,
            Json(serde_json::json!({ "error": e })),
        )
            .into_response();
    }

    Json(serde_json::json!({
        "settings": state.db.get_settings(),
        "message": "终端外观设置已保存"
    }))
    .into_response()
}

#[derive(Deserialize)]
pub struct ThemeSettingsRequest {
    theme: String,
}

pub async fn update_theme(
    State(state): State<AppState>,
    jar: CookieJar,
    headers: HeaderMap,
    Json(payload): Json<ThemeSettingsRequest>,
) -> Response {
    if let Err(resp) = require_auth_and_csrf(&state, &jar, &headers).await {
        return resp;
    }

    let theme = payload.theme.trim();
    if !is_valid_theme(theme) {
        return (
            StatusCode::BAD_REQUEST,
            Json(serde_json::json!({ "error": "无效的主题名称" })),
        )
            .into_response();
    }

    if let Err(e) = state.db.set_setting("theme", theme) {
        return (
            StatusCode::INTERNAL_SERVER_ERROR,
            Json(serde_json::json!({ "error": e })),
        )
            .into_response();
    }

    Json(serde_json::json!({
        "settings": state.db.get_settings(),
        "message": "主题已保存"
    }))
    .into_response()
}


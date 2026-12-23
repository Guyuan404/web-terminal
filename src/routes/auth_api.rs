use axum::extract::State;
use axum::http::{HeaderMap, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::Json;
use axum_extra::extract::cookie::CookieJar;
use serde::Deserialize;
use tracing::{info, warn};

use crate::auth::{constant_time_eq, hash_password, verify_password, AuthCheck};
use crate::routes::{build_session_cookie, extract_sid};
use crate::AppState;

pub async fn me(State(state): State<AppState>, jar: CookieJar) -> Response {
    let sid_opt = extract_sid(&jar);
    let use_https = state.db.get_settings().use_https;

    if !state.db.has_auth_credential() {
        let (new_sid, session) = state.sessions.clear(sid_opt.as_deref()).await;
        let jar = jar.add(build_session_cookie(new_sid, use_https));
        return (
            jar,
            Json(serde_json::json!({
                "authenticated": false,
                "username": null,
                "setup_required": true,
                "csrf_token": session.csrf_token
            })),
        )
            .into_response();
    }

    if let AuthCheck::Valid(session) = state.sessions.check_authenticated(sid_opt.as_deref()).await {
        return Json(serde_json::json!({
            "authenticated": true,
            "username": session.username,
            "setup_required": false,
            "csrf_token": session.csrf_token
        }))
        .into_response();
    }

    let (sid, session) = state.sessions.get_or_create(sid_opt.as_deref()).await;
    let jar = jar.add(build_session_cookie(sid, use_https));
    (
        jar,
        Json(serde_json::json!({
            "authenticated": false,
            "username": null,
            "setup_required": false,
            "csrf_token": session.csrf_token
        })),
    )
        .into_response()
}

#[derive(Deserialize)]
pub struct LoginRequest {
    username: String,
    password: String,
}

#[derive(Deserialize)]
pub struct SetupRequest {
    username: String,
    password: String,
}

pub async fn setup(
    State(state): State<AppState>,
    jar: CookieJar,
    headers: HeaderMap,
    Json(payload): Json<SetupRequest>,
) -> Response {
    let sid_opt = extract_sid(&jar);
    let (sid, session) = state.sessions.get_or_create(sid_opt.as_deref()).await;
    let use_https = state.db.get_settings().use_https;

    let valid_csrf = headers
        .get("X-CSRFToken")
        .and_then(|v| v.to_str().ok())
        .map(|t| constant_time_eq(t, &session.csrf_token))
        .unwrap_or(false);

    if !valid_csrf {
        let jar = jar.add(build_session_cookie(sid, use_https));
        return (
            jar,
            (
                StatusCode::FORBIDDEN,
                Json(serde_json::json!({ "error": "CSRF 验证失败，请刷新重试" })),
            ),
        )
            .into_response();
    }

    if state.db.has_auth_credential() {
        let jar = jar.add(build_session_cookie(sid, use_https));
        return (
            jar,
            (
                StatusCode::CONFLICT,
                Json(serde_json::json!({
                    "error": "已注册账号，请直接登录",
                    "code": "already_registered"
                })),
            ),
        )
            .into_response();
    }

    let username = payload.username.trim();
    if username.is_empty() {
        let jar = jar.add(build_session_cookie(sid, use_https));
        return (
            jar,
            (
                StatusCode::BAD_REQUEST,
                Json(serde_json::json!({ "error": "用户名不能为空" })),
            ),
        )
            .into_response();
    }
    if username.chars().count() > 64 {
        let jar = jar.add(build_session_cookie(sid, use_https));
        return (
            jar,
            (
                StatusCode::BAD_REQUEST,
                Json(serde_json::json!({ "error": "用户名过长" })),
            ),
        )
            .into_response();
    }

    let password_len = payload.password.chars().count();
    if password_len < 6 {
        let jar = jar.add(build_session_cookie(sid, use_https));
        return (
            jar,
            (
                StatusCode::BAD_REQUEST,
                Json(serde_json::json!({ "error": "密码长度至少 6 位" })),
            ),
        )
            .into_response();
    }
    if password_len > 128 {
        let jar = jar.add(build_session_cookie(sid, use_https));
        return (
            jar,
            (
                StatusCode::BAD_REQUEST,
                Json(serde_json::json!({ "error": "密码长度不能超过 128 位" })),
            ),
        )
            .into_response();
    }

    let password_hash = hash_password(&payload.password, None);
    match state.db.create_initial_credential(username, &password_hash) {
        Ok(true) => {}
        Ok(false) => {
            let jar = jar.add(build_session_cookie(sid, use_https));
            return (
                jar,
                (
                    StatusCode::CONFLICT,
                    Json(serde_json::json!({
                        "error": "已注册账号，请直接登录",
                        "code": "already_registered"
                    })),
                ),
            )
                .into_response();
        }
        Err(e) => {
            warn!("Failed to register user '{username}': {e}");
            let jar = jar.add(build_session_cookie(sid, use_https));
            return (
                jar,
                (
                    StatusCode::INTERNAL_SERVER_ERROR,
                    Json(serde_json::json!({ "error": e })),
                ),
            )
                .into_response();
        }
    }

    info!("User '{username}' registered");
    let (new_sid, new_session) = state
        .sessions
        .login_rotate(Some(&sid), username.to_string())
        .await;
    let jar = jar.add(build_session_cookie(new_sid, use_https));
    (
        jar,
        Json(serde_json::json!({
            "authenticated": true,
            "username": new_session.username,
            "setup_required": false,
            "csrf_token": new_session.csrf_token
        })),
    )
        .into_response()
}

pub async fn login(
    State(state): State<AppState>,
    jar: CookieJar,
    headers: HeaderMap,
    Json(payload): Json<LoginRequest>,
) -> Response {
    let sid_opt = extract_sid(&jar);
    let (sid, session) = state.sessions.get_or_create(sid_opt.as_deref()).await;
    let use_https = state.db.get_settings().use_https;

    let valid_csrf = headers
        .get("X-CSRFToken")
        .and_then(|v| v.to_str().ok())
        .map(|t| constant_time_eq(t, &session.csrf_token))
        .unwrap_or(false);

    if !valid_csrf {
        let jar = jar.add(build_session_cookie(sid, use_https));
        return (
            jar,
            (
                StatusCode::FORBIDDEN,
                Json(serde_json::json!({ "error": "CSRF 验证失败，请刷新重试" })),
            ),
        )
            .into_response();
    }

    let Some((stored_username, stored_hash)) = state.db.get_auth_credential() else {
        let jar = jar.add(build_session_cookie(sid, use_https));
        return (
            jar,
            (
                StatusCode::CONFLICT,
                Json(serde_json::json!({
                    "error": "尚未注册账号，请先完成初始化注册",
                    "code": "setup_required"
                })),
            ),
        )
            .into_response();
    };

    let username = payload.username.trim();
    let user_ok = constant_time_eq(username, &stored_username);
    let pass_ok = verify_password(&stored_hash, &payload.password);

    if user_ok && pass_ok {
        info!("User '{username}' logged in");
        let (new_sid, new_session) = state
            .sessions
            .login_rotate(Some(&sid), username.to_string())
            .await;
        let jar = jar.add(build_session_cookie(new_sid, use_https));
        (
            jar,
            Json(serde_json::json!({
                "authenticated": true,
                "username": new_session.username,
                "setup_required": false,
                "csrf_token": new_session.csrf_token
            })),
        )
            .into_response()
    } else {
        warn!("Failed login attempt for '{username}'");
        let jar = jar.add(build_session_cookie(sid, use_https));
        (
            jar,
            (
                StatusCode::UNAUTHORIZED,
                Json(serde_json::json!({ "error": "用户名或密码错误" })),
            ),
        )
            .into_response()
    }
}

pub async fn logout(
    State(state): State<AppState>,
    jar: CookieJar,
    headers: HeaderMap,
) -> Response {
    let sid_opt = extract_sid(&jar);
    let use_https = state.db.get_settings().use_https;

    if let AuthCheck::Valid(session) = state.sessions.check_authenticated(sid_opt.as_deref()).await {
        let valid_csrf = headers
            .get("X-CSRFToken")
            .and_then(|v| v.to_str().ok())
            .map(|t| constant_time_eq(t, &session.csrf_token))
            .unwrap_or(false);
        if !valid_csrf {
            return (
                StatusCode::FORBIDDEN,
                Json(serde_json::json!({ "error": "CSRF 验证失败" })),
            )
                .into_response();
        }
    }

    let (new_sid, new_session) = state.sessions.clear(sid_opt.as_deref()).await;
    let jar = jar.add(build_session_cookie(new_sid, use_https));
    (
        jar,
        Json(serde_json::json!({
            "authenticated": false,
            "setup_required": !state.db.has_auth_credential(),
            "csrf_token": new_session.csrf_token
        })),
    )
        .into_response()
}

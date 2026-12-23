pub mod auth_api;
pub mod hosts_api;
pub mod monitor_ws;
pub mod settings_api;
pub mod sftp_api;
pub mod snippets_api;
pub mod terminal_api;
pub mod ws;

use axum::extract::DefaultBodyLimit;
use axum::http::{header, HeaderMap, HeaderValue, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::routing::{delete, get, post, put};
use axum::{Json, Router};
use axum_extra::extract::cookie::{Cookie, CookieJar, SameSite};
use tower_http::set_header::SetResponseHeaderLayer;
use tower_http::trace::TraceLayer;

use crate::auth::{constant_time_eq, AuthCheck, SessionData, SESSION_COOKIE_NAME};
use crate::static_assets::serve_spa;
use crate::AppState;

pub(crate) fn extract_sid(jar: &CookieJar) -> Option<String> {
    jar.get(SESSION_COOKIE_NAME)
        .map(|c| c.value().to_string())
}

pub(crate) fn build_session_cookie(sid: String, secure: bool) -> Cookie<'static> {
    Cookie::build((SESSION_COOKIE_NAME, sid))
        .path("/")
        .http_only(true)
        .same_site(SameSite::Lax)
        .secure(secure)
        .build()
}

pub(crate) async fn require_auth(
    state: &AppState,
    jar: &CookieJar,
) -> Result<SessionData, Response> {
    let sid = extract_sid(jar);
    match state.sessions.check_authenticated(sid.as_deref()).await {
        AuthCheck::Valid(session) => {
            if !state.db.has_auth_credential() {
                return Err((
                    StatusCode::UNAUTHORIZED,
                    Json(serde_json::json!({
                        "error": "账号已重置，请重新注册",
                        "code": "setup_required"
                    })),
                )
                    .into_response());
            }
            Ok(session)
        }
        AuthCheck::Expired => Err((
            StatusCode::UNAUTHORIZED,
            Json(serde_json::json!({ "error": "会话已过期，请重新登录" })),
        )
            .into_response()),
        AuthCheck::NotLoggedIn => Err((
            StatusCode::UNAUTHORIZED,
            Json(serde_json::json!({ "error": "请先登录" })),
        )
            .into_response()),
    }
}

pub(crate) async fn require_auth_and_csrf(
    state: &AppState,
    jar: &CookieJar,
    headers: &HeaderMap,
) -> Result<SessionData, Response> {
    let session = require_auth(state, jar).await?;
    let provided = headers
        .get("X-CSRFToken")
        .and_then(|v| v.to_str().ok());

    let ok = provided
        .map(|t| constant_time_eq(t, &session.csrf_token))
        .unwrap_or(false);

    if !ok {
        return Err((
            StatusCode::FORBIDDEN,
            Json(serde_json::json!({ "error": "CSRF 验证失败，请刷新页面重试" })),
        )
            .into_response());
    }

    Ok(session)
}

pub fn router(state: AppState) -> Router {
    let api_router = Router::new()
        // Auth
        .route("/auth/me", get(auth_api::me))
        .route("/auth/login", post(auth_api::login))
        .route("/auth/setup", post(auth_api::setup))
        .route("/auth/logout", post(auth_api::logout))
        // Hosts
        .route("/hosts", get(hosts_api::list_hosts).post(hosts_api::create_host))
        .route(
            "/hosts/{id}",
            put(hosts_api::update_host).delete(hosts_api::delete_host),
        )
        .route("/hosts/{id}/test", post(hosts_api::test_saved_host))
        .route("/test_connection", post(hosts_api::test_connection))
        // Snippets
        .route(
            "/snippets",
            get(snippets_api::list_snippets).post(snippets_api::create_snippet),
        )
        .route(
            "/snippets/{id}",
            put(snippets_api::update_snippet).delete(snippets_api::delete_snippet),
        )
        // SFTP
        .route("/sftp/{host_id}/list", get(sftp_api::list_dir))
        .route("/sftp/{host_id}/download", get(sftp_api::download))
        .route(
            "/sftp/{host_id}/upload",
            post(sftp_api::upload).layer(DefaultBodyLimit::max(100 * 1024 * 1024)),
        )
        .route(
            "/sftp/{host_id}/upload_stream",
            post(sftp_api::upload_stream).layer(DefaultBodyLimit::disable()),
        )
        .route("/sftp/{host_id}/read", get(sftp_api::read_file))
        .route("/sftp/{host_id}/write", put(sftp_api::write_file))
        .route("/sftp/{host_id}/mkdir", post(sftp_api::mkdir))
        .route("/sftp/{host_id}/rename", post(sftp_api::rename))
        .route("/sftp/{host_id}/entry", delete(sftp_api::remove_entry))
        // Terminal sessions
        .route("/terminal/sessions", get(terminal_api::list_sessions))
        .route("/terminal/sessions/{id}", delete(terminal_api::delete_session))
        // Settings
        .route("/settings", get(settings_api::get_settings))
        .route("/settings/https", put(settings_api::update_https))
        .route("/settings/ssl", put(settings_api::update_ssl))
        .route("/settings/terminal", put(settings_api::update_terminal))
        .route("/settings/theme", put(settings_api::update_theme));

    Router::new()
        .nest("/api", api_router)
        .route("/ws/terminal", get(ws::terminal_ws))
        .route("/ws/monitor", get(monitor_ws::monitor_ws))
        .fallback(serve_spa)
        .with_state(state)
        .layer(SetResponseHeaderLayer::overriding(
            header::X_CONTENT_TYPE_OPTIONS,
            HeaderValue::from_static("nosniff"),
        ))
        .layer(SetResponseHeaderLayer::overriding(
            header::X_FRAME_OPTIONS,
            HeaderValue::from_static("DENY"),
        ))
        .layer(SetResponseHeaderLayer::overriding(
            header::REFERRER_POLICY,
            HeaderValue::from_static("strict-origin-when-cross-origin"),
        ))
        .layer(TraceLayer::new_for_http())
}

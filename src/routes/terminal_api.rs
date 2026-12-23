use axum::extract::{Path, State};
use axum::http::HeaderMap;
use axum::response::{IntoResponse, Response};
use axum::Json;
use axum_extra::extract::cookie::CookieJar;

use crate::routes::{require_auth, require_auth_and_csrf};
use crate::AppState;

pub async fn list_sessions(State(state): State<AppState>, jar: CookieJar) -> Response {
    if let Err(resp) = require_auth(&state, &jar).await {
        return resp;
    }

    Json(serde_json::json!({ "sessions": state.terminal_sessions.list() })).into_response()
}

pub async fn delete_session(
    State(state): State<AppState>,
    jar: CookieJar,
    headers: HeaderMap,
    Path(id): Path<String>,
) -> Response {
    if let Err(resp) = require_auth_and_csrf(&state, &jar, &headers).await {
        return resp;
    }

    let closed = state.terminal_sessions.close(&id).await;
    Json(serde_json::json!({ "closed": closed })).into_response()
}

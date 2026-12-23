use axum::extract::{Path, State};
use axum::http::{HeaderMap, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::Json;
use axum_extra::extract::cookie::CookieJar;

use crate::db::SnippetUpsertInput;
use crate::routes::{require_auth, require_auth_and_csrf};
use crate::AppState;

pub async fn list_snippets(State(state): State<AppState>, jar: CookieJar) -> Response {
    if let Err(resp) = require_auth(&state, &jar).await {
        return resp;
    }

    match state.db.list_snippets() {
        Ok(snippets) => Json(serde_json::json!({ "snippets": snippets })).into_response(),
        Err(e) => (
            StatusCode::INTERNAL_SERVER_ERROR,
            Json(serde_json::json!({ "error": e })),
        )
            .into_response(),
    }
}

pub async fn create_snippet(
    State(state): State<AppState>,
    jar: CookieJar,
    headers: HeaderMap,
    Json(payload): Json<SnippetUpsertInput>,
) -> Response {
    if let Err(resp) = require_auth_and_csrf(&state, &jar, &headers).await {
        return resp;
    }

    match state.db.create_snippet(payload) {
        Ok(snippet) => (
            StatusCode::CREATED,
            Json(serde_json::json!({ "snippet": snippet })),
        )
            .into_response(),
        Err(e) => (
            StatusCode::BAD_REQUEST,
            Json(serde_json::json!({ "error": e })),
        )
            .into_response(),
    }
}

pub async fn update_snippet(
    State(state): State<AppState>,
    jar: CookieJar,
    headers: HeaderMap,
    Path(id): Path<String>,
    Json(payload): Json<SnippetUpsertInput>,
) -> Response {
    if let Err(resp) = require_auth_and_csrf(&state, &jar, &headers).await {
        return resp;
    }

    match state.db.update_snippet(&id, payload) {
        Ok(Some(snippet)) => Json(serde_json::json!({ "snippet": snippet })).into_response(),
        Ok(None) => (
            StatusCode::NOT_FOUND,
            Json(serde_json::json!({ "error": "命令片段不存在" })),
        )
            .into_response(),
        Err(e) => (
            StatusCode::BAD_REQUEST,
            Json(serde_json::json!({ "error": e })),
        )
            .into_response(),
    }
}

pub async fn delete_snippet(
    State(state): State<AppState>,
    jar: CookieJar,
    headers: HeaderMap,
    Path(id): Path<String>,
) -> Response {
    if let Err(resp) = require_auth_and_csrf(&state, &jar, &headers).await {
        return resp;
    }

    match state.db.delete_snippet(&id) {
        Ok(true) => Json(serde_json::json!({ "deleted": true })).into_response(),
        Ok(false) => (
            StatusCode::NOT_FOUND,
            Json(serde_json::json!({ "error": "命令片段不存在" })),
        )
            .into_response(),
        Err(e) => (
            StatusCode::INTERNAL_SERVER_ERROR,
            Json(serde_json::json!({ "error": e })),
        )
            .into_response(),
    }
}


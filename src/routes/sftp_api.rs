use axum::body::Body;
use axum::extract::{Multipart, Path, Query, State};
use axum::http::{header, HeaderMap, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::Json;
use axum_extra::extract::cookie::CookieJar;
use futures_util::StreamExt;
use serde::Deserialize;

use crate::db::HostSecrets;
use crate::routes::{require_auth, require_auth_and_csrf};
use crate::sftp::{self, SftpError, WriteFileInput};
use crate::AppState;

const STREAM_CHUNK_SIZE: usize = 64 * 1024;

fn load_host_secrets(state: &AppState, host_id: &str) -> Result<HostSecrets, Response> {
    match state.db.get_host_secrets(host_id) {
        Ok(Some(secrets)) => Ok(secrets),
        Ok(None) => Err((
            StatusCode::NOT_FOUND,
            Json(serde_json::json!({ "error": "主机不存在" })),
        )
            .into_response()),
        Err(e) => Err((
            StatusCode::INTERNAL_SERVER_ERROR,
            Json(serde_json::json!({ "error": format!("解密主机凭据失败: {e}") })),
        )
            .into_response()),
    }
}

fn bad_gateway(error: String) -> Response {
    (
        StatusCode::BAD_GATEWAY,
        Json(serde_json::json!({ "error": error })),
    )
        .into_response()
}

fn join_remote_path(dir: &str, name: &str) -> String {
    if dir == "/" {
        format!("/{name}")
    } else {
        format!("{}/{}", dir.trim_end_matches('/'), name)
    }
}

#[derive(Deserialize)]
pub struct PathQuery {
    path: Option<String>,
}

pub async fn list_dir(
    State(state): State<AppState>,
    jar: CookieJar,
    Path(host_id): Path<String>,
    Query(query): Query<PathQuery>,
) -> Response {
    if let Err(resp) = require_auth(&state, &jar).await {
        return resp;
    }
    let host = match load_host_secrets(&state, &host_id) {
        Ok(h) => h,
        Err(resp) => return resp,
    };

    match sftp::list_dir(&state.pool, &host, query.path.as_deref()).await {
        Ok(listing) => Json(listing).into_response(),
        Err(e) => bad_gateway(e),
    }
}

#[derive(Deserialize)]
pub struct RequiredPathQuery {
    path: String,
}

pub async fn download(
    State(state): State<AppState>,
    jar: CookieJar,
    Path(host_id): Path<String>,
    Query(query): Query<RequiredPathQuery>,
) -> Response {
    if let Err(resp) = require_auth(&state, &jar).await {
        return resp;
    }
    let host = match load_host_secrets(&state, &host_id) {
        Ok(h) => h,
        Err(resp) => return resp,
    };

    let bytes = match sftp::download_file(&state.pool, &host, &query.path).await {
        Ok(b) => b,
        Err(e) => return bad_gateway(e),
    };

    let filename = query
        .path
        .rsplit('/')
        .next()
        .filter(|s| !s.is_empty())
        .unwrap_or("download.bin")
        .replace(['"', '\r', '\n'], "_");

    Response::builder()
        .status(StatusCode::OK)
        .header(header::CONTENT_TYPE, "application/octet-stream")
        .header(
            header::CONTENT_DISPOSITION,
            format!("attachment; filename=\"{filename}\""),
        )
        .body(Body::from(bytes))
        .unwrap()
}

pub async fn upload(
    State(state): State<AppState>,
    jar: CookieJar,
    headers: HeaderMap,
    Path(host_id): Path<String>,
    Query(query): Query<PathQuery>,
    mut multipart: Multipart,
) -> Response {
    if let Err(resp) = require_auth_and_csrf(&state, &jar, &headers).await {
        return resp;
    }
    let host = match load_host_secrets(&state, &host_id) {
        Ok(h) => h,
        Err(resp) => return resp,
    };

    let target_dir = query
        .path
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or(".");

    let mut uploaded_paths = Vec::new();
    while let Ok(Some(field)) = multipart.next_field().await {
        let Some(raw_name) = field.file_name().map(str::to_string) else {
            continue;
        };
        let safe_name = raw_name
            .rsplit(['/', '\\'])
            .next()
            .unwrap_or(&raw_name)
            .trim()
            .to_string();
        if safe_name.is_empty() || safe_name == "." || safe_name == ".." {
            continue;
        }
        let data = match field.bytes().await {
            Ok(b) => b,
            Err(e) => {
                return (
                    StatusCode::BAD_REQUEST,
                    Json(serde_json::json!({ "error": format!("读取上传文件失败: {e}") })),
                )
                    .into_response();
            }
        };

        let remote_path = join_remote_path(target_dir, &safe_name);

        if let Err(e) = sftp::upload_file(&state.pool, &host, &remote_path, &data).await {
            return bad_gateway(e);
        }
        uploaded_paths.push(remote_path);
    }

    if uploaded_paths.is_empty() {
        return (
            StatusCode::BAD_REQUEST,
            Json(serde_json::json!({ "error": "未收到可上传的文件" })),
        )
            .into_response();
    }

    Json(serde_json::json!({
        "uploaded": true,
        "paths": uploaded_paths
    }))
    .into_response()
}

#[derive(Deserialize)]
pub struct UploadStreamQuery {
    path: Option<String>,
    name: String,
    #[serde(default)]
    overwrite: Option<String>,
}

pub async fn upload_stream(
    State(state): State<AppState>,
    jar: CookieJar,
    headers: HeaderMap,
    Path(host_id): Path<String>,
    Query(query): Query<UploadStreamQuery>,
    body: Body,
) -> Response {
    if let Err(resp) = require_auth_and_csrf(&state, &jar, &headers).await {
        return resp;
    }
    let host = match load_host_secrets(&state, &host_id) {
        Ok(h) => h,
        Err(resp) => return resp,
    };

    let safe_name = match sftp::sanitize_basename(&query.name) {
        Ok(n) => n,
        Err(e) => {
            return (
                StatusCode::BAD_REQUEST,
                Json(serde_json::json!({ "error": e })),
            )
                .into_response();
        }
    };

    let target_dir = query
        .path
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or(".");
    let remote_path = join_remote_path(target_dir, &safe_name);

    let overwrite = query
        .overwrite
        .as_deref()
        .map(|v| {
            let v = v.trim();
            v.eq_ignore_ascii_case("true") || v == "1"
        })
        .unwrap_or(false);

    if !overwrite {
        match sftp::remote_exists(&state.pool, &host, &remote_path).await {
            Ok(true) => {
                return (
                    StatusCode::CONFLICT,
                    Json(serde_json::json!({ "error": "文件已存在", "code": "exists" })),
                )
                    .into_response();
            }
            Ok(false) => {}
            Err(e) => return bad_gateway(e),
        }
    }

    let mut writer = match sftp::open_upload_stream(&state.pool, &host, &remote_path).await {
        Ok(w) => w,
        Err(e) => return bad_gateway(e),
    };

    let mut stream = body.into_data_stream();
    let mut buf: Vec<u8> = Vec::with_capacity(STREAM_CHUNK_SIZE);

    loop {
        match stream.next().await {
            Some(Ok(chunk)) => {
                buf.extend_from_slice(&chunk);
                while buf.len() >= STREAM_CHUNK_SIZE {
                    let rest = buf.split_off(STREAM_CHUNK_SIZE);
                    if let Err(e) = writer.write_chunk(&buf).await {
                        return bad_gateway(e);
                    }
                    buf = rest;
                }
            }
            Some(Err(e)) => {
                return (
                    StatusCode::BAD_REQUEST,
                    Json(serde_json::json!({ "error": format!("读取上传流失败: {e}") })),
                )
                    .into_response();
            }
            None => break,
        }
    }

    if !buf.is_empty() {
        if let Err(e) = writer.write_chunk(&buf).await {
            return bad_gateway(e);
        }
    }

    if let Err(e) = writer.finish().await {
        return bad_gateway(e);
    }

    Json(serde_json::json!({
        "uploaded": true,
        "path": remote_path
    }))
    .into_response()
}

pub async fn read_file(
    State(state): State<AppState>,
    jar: CookieJar,
    Path(host_id): Path<String>,
    Query(query): Query<RequiredPathQuery>,
) -> Response {
    if let Err(resp) = require_auth(&state, &jar).await {
        return resp;
    }
    let host = match load_host_secrets(&state, &host_id) {
        Ok(h) => h,
        Err(resp) => return resp,
    };

    match sftp::read_file(&state.pool, &host, &query.path).await {
        Ok(result) => Json(result).into_response(),
        Err(SftpError::TooLarge) => (
            StatusCode::PAYLOAD_TOO_LARGE,
            Json(serde_json::json!({ "error": "文件超过 2MB，无法在线编辑，请下载查看" })),
        )
            .into_response(),
        Err(SftpError::Message(e)) => bad_gateway(e),
        Err(SftpError::Conflict { .. }) => bad_gateway("读取文件失败".to_string()),
    }
}

#[derive(Deserialize)]
pub struct WriteFileRequest {
    path: String,
    content: String,
    #[serde(default)]
    expected_mtime: Option<u64>,
    #[serde(default)]
    mode: Option<u32>,
    #[serde(default)]
    encoding: Option<String>,
    #[serde(default)]
    create_backup: bool,
}

pub async fn write_file(
    State(state): State<AppState>,
    jar: CookieJar,
    headers: HeaderMap,
    Path(host_id): Path<String>,
    Json(payload): Json<WriteFileRequest>,
) -> Response {
    if let Err(resp) = require_auth_and_csrf(&state, &jar, &headers).await {
        return resp;
    }
    let host = match load_host_secrets(&state, &host_id) {
        Ok(h) => h,
        Err(resp) => return resp,
    };

    let path = payload.path.trim().to_string();
    if path.is_empty() {
        return (
            StatusCode::BAD_REQUEST,
            Json(serde_json::json!({ "error": "文件路径不能为空" })),
        )
            .into_response();
    }

    let input = WriteFileInput {
        path,
        content: payload.content,
        expected_mtime: payload.expected_mtime,
        mode: payload.mode,
        encoding: payload.encoding,
        create_backup: payload.create_backup,
    };

    match sftp::write_file(&state.pool, &host, input).await {
        Ok(result) => Json(serde_json::json!({
            "saved": true,
            "path": result.path,
            "mtime": result.mtime,
            "size": result.size
        }))
        .into_response(),
        Err(SftpError::Conflict { mtime, size }) => (
            StatusCode::CONFLICT,
            Json(serde_json::json!({
                "error": "文件已被远端修改",
                "code": "conflict",
                "mtime": mtime,
                "size": size
            })),
        )
            .into_response(),
        Err(SftpError::TooLarge) => (
            StatusCode::PAYLOAD_TOO_LARGE,
            Json(serde_json::json!({ "error": "文件超过 2MB，无法在线编辑，请下载查看" })),
        )
            .into_response(),
        Err(SftpError::Message(e)) => bad_gateway(e),
    }
}

#[derive(Deserialize)]
pub struct MkdirRequest {
    path: String,
}

pub async fn mkdir(
    State(state): State<AppState>,
    jar: CookieJar,
    headers: HeaderMap,
    Path(host_id): Path<String>,
    Json(payload): Json<MkdirRequest>,
) -> Response {
    if let Err(resp) = require_auth_and_csrf(&state, &jar, &headers).await {
        return resp;
    }
    let host = match load_host_secrets(&state, &host_id) {
        Ok(h) => h,
        Err(resp) => return resp,
    };

    match sftp::create_dir(&state.pool, &host, payload.path.trim()).await {
        Ok(()) => Json(serde_json::json!({ "created": true })).into_response(),
        Err(e) => bad_gateway(e),
    }
}

#[derive(Deserialize)]
pub struct RenameRequest {
    old_path: String,
    new_path: String,
}

pub async fn rename(
    State(state): State<AppState>,
    jar: CookieJar,
    headers: HeaderMap,
    Path(host_id): Path<String>,
    Json(payload): Json<RenameRequest>,
) -> Response {
    if let Err(resp) = require_auth_and_csrf(&state, &jar, &headers).await {
        return resp;
    }
    let host = match load_host_secrets(&state, &host_id) {
        Ok(h) => h,
        Err(resp) => return resp,
    };

    match sftp::rename_entry(
        &state.pool,
        &host,
        payload.old_path.trim(),
        payload.new_path.trim(),
    )
    .await
    {
        Ok(()) => Json(serde_json::json!({ "renamed": true })).into_response(),
        Err(e) => bad_gateway(e),
    }
}

#[derive(Deserialize)]
pub struct DeleteEntryQuery {
    path: String,
    #[serde(default)]
    is_dir: bool,
}

pub async fn remove_entry(
    State(state): State<AppState>,
    jar: CookieJar,
    headers: HeaderMap,
    Path(host_id): Path<String>,
    Query(query): Query<DeleteEntryQuery>,
) -> Response {
    if let Err(resp) = require_auth_and_csrf(&state, &jar, &headers).await {
        return resp;
    }
    let host = match load_host_secrets(&state, &host_id) {
        Ok(h) => h,
        Err(resp) => return resp,
    };

    match sftp::remove_entry(&state.pool, &host, query.path.trim(), query.is_dir).await {
        Ok(()) => Json(serde_json::json!({ "deleted": true })).into_response(),
        Err(e) => bad_gateway(e),
    }
}

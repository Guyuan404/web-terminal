use std::future::Future;
use std::time::{SystemTime, UNIX_EPOCH};

use russh::client::Handle;
use russh_sftp::client::fs::File;
use russh_sftp::client::SftpSession;
use serde::Serialize;
use tokio::io::AsyncWriteExt;

use crate::db::{AuthType, HostSecrets};
use crate::pool::SshPool;
use crate::ssh::{ClientHandler, SshAuth};

pub const MAX_EDIT_FILE_SIZE: u64 = 2 * 1024 * 1024;

#[derive(Debug, Clone, Serialize)]
pub struct SftpEntry {
    pub name: String,
    pub path: String,
    pub is_dir: bool,
    pub size: u64,
    pub permissions: String,
    pub modified: Option<u32>,
}

#[derive(Debug, Clone, Serialize)]
pub struct SftpListResponse {
    pub current_path: String,
    pub entries: Vec<SftpEntry>,
}

#[derive(Debug, Clone)]
pub enum SftpError {
    TooLarge,
    Conflict { mtime: u64, size: u64 },
    Message(String),
}

impl From<String> for SftpError {
    fn from(value: String) -> Self {
        SftpError::Message(value)
    }
}

pub fn secrets_to_ssh_auth(host: &HostSecrets) -> Result<SshAuth, String> {
    match host.auth_type {
        AuthType::Password => {
            let pw = host
                .password
                .clone()
                .filter(|s| !s.is_empty())
                .ok_or_else(|| "该主机未配置密码".to_string())?;
            Ok(SshAuth::Password(pw))
        }
        AuthType::Key => {
            let key_pem = host
                .private_key
                .clone()
                .filter(|s| !s.trim().is_empty())
                .ok_or_else(|| "该主机未配置 SSH 私钥".to_string())?;
            Ok(SshAuth::PrivateKey {
                key_pem,
                passphrase: host.passphrase.clone(),
            })
        }
    }
}

async fn open_sftp_session(handle: &Handle<ClientHandler>) -> Result<SftpSession, String> {
    let channel = handle
        .channel_open_session()
        .await
        .map_err(|e| format!("无法打开 SFTP 通道: {e}"))?;

    channel
        .request_subsystem(true, "sftp")
        .await
        .map_err(|e| format!("远端主机不支持或拒绝 SFTP 子系统: {e}"))?;

    SftpSession::new(channel.into_stream())
        .await
        .map_err(|e| format!("初始化 SFTP 会话失败: {e}"))
}

/// Runs an SFTP operation against a pooled SSH connection. On any failure the
/// pooled connection is invalidated and the operation is retried once on a
/// brand-new connection.
async fn with_sftp<T, E, F, Fut>(pool: &SshPool, host: &HostSecrets, op: F) -> Result<T, E>
where
    F: Fn(SftpSession) -> Fut,
    Fut: Future<Output = Result<T, E>>,
    E: From<String>,
{
    let mut last_err: Option<E> = None;
    for attempt in 0..2 {
        let handle = match pool.acquire(host).await {
            Ok(h) => h,
            Err(e) => {
                pool.invalidate(host).await;
                last_err = Some(E::from(e));
                if attempt == 0 {
                    continue;
                }
                break;
            }
        };

        let sftp = match open_sftp_session(&handle).await {
            Ok(s) => s,
            Err(e) => {
                pool.invalidate(host).await;
                last_err = Some(E::from(e));
                continue;
            }
        };

        match op(sftp).await {
            Ok(v) => return Ok(v),
            Err(e) => {
                pool.invalidate(host).await;
                last_err = Some(e);
            }
        }
    }
    Err(last_err.unwrap_or_else(|| E::from("SFTP 操作失败".to_string())))
}

fn format_mode(perms: Option<u32>, is_dir: bool) -> String {
    let Some(mode) = perms else {
        return if is_dir { "drwxr-xr-x" } else { "-rw-r--r--" }.to_string();
    };
    let mut s = String::with_capacity(10);
    s.push(if is_dir { 'd' } else { '-' });
    let flags = [
        (0o400, 'r'),
        (0o200, 'w'),
        (0o100, 'x'),
        (0o040, 'r'),
        (0o020, 'w'),
        (0o010, 'x'),
        (0o004, 'r'),
        (0o002, 'w'),
        (0o001, 'x'),
    ];
    for (bit, ch) in flags {
        s.push(if mode & bit != 0 { ch } else { '-' });
    }
    s
}

fn join_remote_path(base: &str, name: &str) -> String {
    if base == "/" {
        format!("/{name}")
    } else {
        format!("{}/{}", base.trim_end_matches('/'), name)
    }
}

/// Sanitizes an uploaded file name into a safe basename (no path components).
pub fn sanitize_basename(raw: &str) -> Result<String, String> {
    let base = raw
        .rsplit(['/', '\\'])
        .next()
        .unwrap_or("")
        .trim()
        .to_string();
    if base.is_empty() || base == "." || base == ".." {
        return Err("无效的文件名".to_string());
    }
    if base.contains('\0') {
        return Err("无效的文件名".to_string());
    }
    Ok(base)
}

fn decode_text(bytes: &[u8]) -> (String, &'static str) {
    let utf8 = if bytes.starts_with(&[0xEF, 0xBB, 0xBF]) {
        std::str::from_utf8(&bytes[3..]).ok().map(|s| s.to_string())
    } else {
        std::str::from_utf8(bytes).ok().map(|s| s.to_string())
    };

    match utf8 {
        Some(text) => (text, "utf-8"),
        None => {
            let (cow, _, _) = encoding_rs::GB18030.decode(bytes);
            (cow.into_owned(), "gb18030")
        }
    }
}

pub async fn list_dir(
    pool: &SshPool,
    host: &HostSecrets,
    requested_path: Option<&str>,
) -> Result<SftpListResponse, String> {
    let raw_path = requested_path
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or(".")
        .to_string();

    with_sftp(pool, host, move |sftp| {
        let raw_path = raw_path.clone();
        async move {
            let current_path = sftp
                .canonicalize(raw_path.as_str())
                .await
                .unwrap_or_else(|_| raw_path.clone());

            let read_dir = sftp
                .read_dir(&current_path)
                .await
                .map_err(|e| format!("读取目录 '{current_path}' 失败: {e}"))?;

            let mut entries = Vec::new();
            for entry in read_dir {
                let name = entry.file_name();
                if name == "." || name == ".." {
                    continue;
                }
                let meta = entry.metadata();
                let is_dir = meta.is_dir();
                let size = meta.size.unwrap_or(0);
                let permissions = format_mode(meta.permissions, is_dir);
                let modified = meta.mtime;
                let path = join_remote_path(&current_path, &name);

                entries.push(SftpEntry {
                    name,
                    path,
                    is_dir,
                    size,
                    permissions,
                    modified,
                });
            }

            entries.sort_by(|a, b| {
                b.is_dir
                    .cmp(&a.is_dir)
                    .then_with(|| a.name.to_lowercase().cmp(&b.name.to_lowercase()))
            });

            Ok(SftpListResponse {
                current_path,
                entries,
            })
        }
    })
    .await
}

pub async fn download_file(pool: &SshPool, host: &HostSecrets, path: &str) -> Result<Vec<u8>, String> {
    let p = path.to_string();
    with_sftp(pool, host, move |sftp| {
        let p = p.clone();
        async move {
            sftp.read(p.as_str())
                .await
                .map_err(|e| format!("下载文件 '{p}' 失败: {e}"))
        }
    })
    .await
}

pub async fn upload_file(
    pool: &SshPool,
    host: &HostSecrets,
    remote_path: &str,
    data: &[u8],
) -> Result<(), String> {
    let p = remote_path.to_string();
    let data = data.to_vec();
    with_sftp(pool, host, move |sftp| {
        let p = p.clone();
        let data = data.clone();
        async move {
            sftp.write(p.as_str(), &data)
                .await
                .map_err(|e| format!("上传文件到 '{p}' 失败: {e}"))
        }
    })
    .await
}

pub async fn create_dir(pool: &SshPool, host: &HostSecrets, remote_path: &str) -> Result<(), String> {
    let p = remote_path.to_string();
    with_sftp(pool, host, move |sftp| {
        let p = p.clone();
        async move {
            sftp.create_dir(p.as_str())
                .await
                .map_err(|e| format!("创建目录 '{p}' 失败: {e}"))
        }
    })
    .await
}

pub async fn remove_entry(
    pool: &SshPool,
    host: &HostSecrets,
    remote_path: &str,
    is_dir: bool,
) -> Result<(), String> {
    let p = remote_path.to_string();
    with_sftp(pool, host, move |sftp| {
        let p = p.clone();
        async move {
            let res = if is_dir {
                sftp.remove_dir(p.as_str()).await
            } else {
                sftp.remove_file(p.as_str()).await
            };
            res.map_err(|e| format!("删除 '{p}' 失败: {e}"))
        }
    })
    .await
}

pub async fn rename_entry(
    pool: &SshPool,
    host: &HostSecrets,
    old_path: &str,
    new_path: &str,
) -> Result<(), String> {
    let old = old_path.to_string();
    let new = new_path.to_string();
    with_sftp(pool, host, move |sftp| {
        let old = old.clone();
        let new = new.clone();
        async move {
            sftp.rename(old.as_str(), new.as_str())
                .await
                .map_err(|e| format!("重命名失败: {e}"))
        }
    })
    .await
}

pub async fn remote_exists(pool: &SshPool, host: &HostSecrets, path: &str) -> Result<bool, String> {
    let p = path.to_string();
    with_sftp(pool, host, move |sftp| {
        let p = p.clone();
        async move {
            match sftp.metadata(p.as_str()).await {
                Ok(_) => Ok(true),
                Err(russh_sftp::client::error::Error::Status(status))
                    if status.status_code == russh_sftp::protocol::StatusCode::NoSuchFile =>
                {
                    Ok(false)
                }
                Err(e) => Err(format!("检查远端文件失败: {e}")),
            }
        }
    })
    .await
}

#[derive(Debug, Clone, Serialize)]
pub struct ReadFileResult {
    pub path: String,
    pub content: String,
    pub size: u64,
    pub mtime: u64,
    pub encoding: String,
    pub mode: u32,
    pub is_binary: bool,
    pub truncated: bool,
}

pub async fn read_file(
    pool: &SshPool,
    host: &HostSecrets,
    path: &str,
) -> Result<ReadFileResult, SftpError> {
    let p = path.to_string();
    with_sftp::<ReadFileResult, SftpError, _, _>(pool, host, move |sftp| {
        let p = p.clone();
        async move {
            let meta = sftp
                .metadata(p.as_str())
                .await
                .map_err(|e| SftpError::Message(format!("读取文件信息 '{p}' 失败: {e}")))?;

            let size = meta.size.unwrap_or(0);
            let mtime = meta.mtime.map(|v| v as u64).unwrap_or(0);
            let mode = meta.permissions.map(|v| v & 0o7777).unwrap_or(0o644);

            if size > MAX_EDIT_FILE_SIZE {
                return Err(SftpError::TooLarge);
            }

            let bytes = sftp
                .read(p.as_str())
                .await
                .map_err(|e| SftpError::Message(format!("读取文件 '{p}' 失败: {e}")))?;

            if bytes.len() as u64 > MAX_EDIT_FILE_SIZE {
                return Err(SftpError::TooLarge);
            }

            let is_binary = bytes.iter().take(8192).any(|&b| b == 0);
            let (content, encoding) = if is_binary {
                (String::new(), "utf-8")
            } else {
                decode_text(&bytes)
            };

            Ok(ReadFileResult {
                path: p,
                content,
                size: bytes.len() as u64,
                mtime,
                encoding: encoding.to_string(),
                mode,
                is_binary,
                truncated: false,
            })
        }
    })
    .await
}

#[derive(Debug, Clone)]
pub struct WriteFileInput {
    pub path: String,
    pub content: String,
    pub expected_mtime: Option<u64>,
    pub mode: Option<u32>,
    pub encoding: Option<String>,
    pub create_backup: bool,
}

#[derive(Debug, Clone, Serialize)]
pub struct WriteFileResult {
    pub path: String,
    pub mtime: u64,
    pub size: u64,
}

fn now_unix_secs() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

pub async fn write_file(
    pool: &SshPool,
    host: &HostSecrets,
    input: WriteFileInput,
) -> Result<WriteFileResult, SftpError> {
    let path = input.path.clone();
    let tmp_path = format!("{path}.wt-tmp-{:08x}", rand::random::<u32>());

    with_sftp::<WriteFileResult, SftpError, _, _>(pool, host, {
        let path = path.clone();
        let tmp_path = tmp_path.clone();
        let content = input.content;
        let expected_mtime = input.expected_mtime;
        let mode = input.mode;
        let encoding = input.encoding;
        let create_backup = input.create_backup;

        move |sftp| {
            let path = path.clone();
            let tmp_path = tmp_path.clone();
            let content = content.clone();
            let encoding = encoding.clone();
            async move {
                let existing = sftp.metadata(path.as_str()).await.ok();
                let current_mtime = existing.as_ref().and_then(|m| m.mtime).map(|v| v as u64);
                let current_size = existing.as_ref().and_then(|m| m.size).unwrap_or(0);

                if let Some(expected) = expected_mtime {
                    let actual = current_mtime.unwrap_or(0);
                    if actual != expected {
                        return Err(SftpError::Conflict {
                            mtime: actual,
                            size: current_size,
                        });
                    }
                }

                let bytes: Vec<u8> = match encoding.as_deref() {
                    Some(enc)
                        if enc.eq_ignore_ascii_case("gb18030")
                            || enc.eq_ignore_ascii_case("gbk")
                            || enc.eq_ignore_ascii_case("gb2312") =>
                    {
                        let (cow, _, _) = encoding_rs::GB18030.encode(&content);
                        cow.into_owned()
                    }
                    _ => content.as_bytes().to_vec(),
                };

                let write_result: Result<WriteFileResult, SftpError> = async {
                    let mut file = sftp
                        .create(tmp_path.as_str())
                        .await
                        .map_err(|e| SftpError::Message(format!("创建临时文件失败: {e}")))?;

                    file.write_all(&bytes)
                        .await
                        .map_err(|e| SftpError::Message(format!("写入临时文件失败: {e}")))?;
                    file.flush()
                        .await
                        .map_err(|e| SftpError::Message(format!("刷新临时文件失败: {e}")))?;
                    file.close()
                        .await
                        .map_err(|e| SftpError::Message(format!("关闭临时文件失败: {e}")))?;

                    let target_mode = mode
                        .or_else(|| existing.as_ref().and_then(|m| m.permissions.map(|v| v & 0o7777)));
                    if let Some(perm) = target_mode {
                        let attrs = russh_sftp::client::fs::Metadata {
                            permissions: Some(perm & 0o7777),
                            ..Default::default()
                        };
                        let _ = sftp.set_metadata(tmp_path.as_str(), attrs).await;
                    }

                    if create_backup && existing.is_some() {
                        if let Ok(original) = sftp.read(path.as_str()).await {
                            let backup_path = format!("{path}.bak");
                            let _ = sftp.write(backup_path.as_str(), &original).await;
                        }
                    }

                    // SFTP v3 RENAME 在多数服务端（如 OpenSSH）不允许覆盖已存在目标：
                    // 先尝试原子 rename，失败则删除旧目标后再 rename 临时文件。
                    if let Err(first_err) = sftp.rename(tmp_path.as_str(), path.as_str()).await {
                        if existing.is_some() {
                            sftp.remove_file(path.as_str())
                                .await
                                .map_err(|e| {
                                    let _ = first_err;
                                    SftpError::Message(format!("移除旧目标文件失败: {e}"))
                                })?;
                            if let Err(e) = sftp.rename(tmp_path.as_str(), path.as_str()).await {
                                return Err(SftpError::Message(format!(
                                    "替换目标文件失败: {e}"
                                )));
                            }
                        } else {
                            return Err(SftpError::Message(format!("替换目标文件失败: {first_err}")));
                        }
                    }

                    let new_meta = sftp.metadata(path.as_str()).await.ok();
                    let mtime = new_meta
                        .as_ref()
                        .and_then(|m| m.mtime)
                        .map(|v| v as u64)
                        .unwrap_or_else(now_unix_secs);
                    let size = new_meta
                        .as_ref()
                        .and_then(|m| m.size)
                        .unwrap_or(bytes.len() as u64);

                    Ok(WriteFileResult {
                        path: path.clone(),
                        mtime,
                        size,
                    })
                }
                .await;

                if write_result.is_err() {
                    let _ = sftp.remove_file(tmp_path.as_str()).await;
                }

                write_result
            }
        }
    })
    .await
}

/// Handle for streaming uploads: writes directly into an SFTP file in chunks.
pub struct SftpUploadWriter {
    #[allow(dead_code)]
    sftp: SftpSession,
    file: Option<File>,
}

impl SftpUploadWriter {
    pub async fn write_chunk(&mut self, data: &[u8]) -> Result<(), String> {
        let file = self
            .file
            .as_mut()
            .ok_or_else(|| "上传流已关闭".to_string())?;
        file.write_all(data)
            .await
            .map_err(|e| format!("写入远端文件失败: {e}"))
    }

    pub async fn finish(mut self) -> Result<(), String> {
        if let Some(mut file) = self.file.take() {
            file.flush()
                .await
                .map_err(|e| format!("刷新远端文件失败: {e}"))?;
            file.close()
                .await
                .map_err(|e| format!("关闭远端文件失败: {e}"))?;
        }
        Ok(())
    }
}

pub async fn open_upload_stream(
    pool: &SshPool,
    host: &HostSecrets,
    remote_path: &str,
) -> Result<SftpUploadWriter, String> {
    let handle = match pool.acquire(host).await {
        Ok(h) => h,
        Err(e) => {
            pool.invalidate(host).await;
            return Err(e);
        }
    };

    let sftp = match open_sftp_session(&handle).await {
        Ok(s) => s,
        Err(e) => {
            pool.invalidate(host).await;
            return Err(e);
        }
    };

    let file = match sftp.create(remote_path).await {
        Ok(f) => f,
        Err(e) => {
            pool.invalidate(host).await;
            return Err(format!("创建远端文件 '{remote_path}' 失败: {e}"));
        }
    };

    Ok(SftpUploadWriter {
        sftp,
        file: Some(file),
    })
}

#[cfg(test)]
mod tests {
    use super::{decode_text, sanitize_basename};

    #[test]
    fn sanitize_basename_strips_paths_and_rejects_traversal() {
        assert_eq!(sanitize_basename("report.txt").unwrap(), "report.txt");
        assert_eq!(sanitize_basename("../../etc/passwd").unwrap(), "passwd");
        assert_eq!(sanitize_basename("C:\\temp\\a.log").unwrap(), "a.log");
        assert!(sanitize_basename("..").is_err());
        assert!(sanitize_basename(".").is_err());
        assert!(sanitize_basename("dir/").is_err());
        assert!(sanitize_basename("").is_err());
    }

    #[test]
    fn decode_text_prefers_utf8_strips_bom_and_falls_back_to_gb18030() {
        let (text, enc) = decode_text(b"hello world");
        assert_eq!(text, "hello world");
        assert_eq!(enc, "utf-8");

        let mut with_bom = vec![0xEF, 0xBB, 0xBF];
        with_bom.extend_from_slice("中文".as_bytes());
        let (text, enc) = decode_text(&with_bom);
        assert_eq!(text, "中文");
        assert_eq!(enc, "utf-8");

        let (gbk, _, _) = encoding_rs::GB18030.encode("配置文件");
        let (text, enc) = decode_text(&gbk);
        assert_eq!(text, "配置文件");
        assert_eq!(enc, "gb18030");
    }
}

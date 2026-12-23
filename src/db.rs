use std::collections::BTreeMap;
use std::path::Path;
use std::sync::{Arc, Mutex};

use chrono::Utc;
use rusqlite::{params, Connection, OptionalExtension};
use serde::{Deserialize, Deserializer, Serialize};
use tracing::{info, warn};
use uuid::Uuid;

use crate::crypto::Vault;

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum AuthType {
    Password,
    Key,
}

impl AuthType {
    pub fn as_str(&self) -> &'static str {
        match self {
            AuthType::Password => "password",
            AuthType::Key => "key",
        }
    }

    pub fn parse(s: &str) -> Self {
        match s {
            "key" => AuthType::Key,
            _ => AuthType::Password,
        }
    }
}

/// Public host DTO returned to the frontend (never exposes secrets!).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct HostPublic {
    pub id: String,
    pub name: String,
    pub group_name: String,
    pub tags: Vec<String>,
    pub hostname: String,
    pub port: u16,
    pub username: String,
    pub auth_type: AuthType,
    pub has_password: bool,
    pub has_private_key: bool,
    pub has_passphrase: bool,
    pub notes: String,
    pub created_at: String,
    pub updated_at: String,
}

/// Decrypted credentials used only inside the backend for SSH / SFTP connections.
#[derive(Debug, Clone)]
pub struct HostSecrets {
    pub id: String,
    pub name: String,
    pub hostname: String,
    pub port: u16,
    pub username: String,
    pub auth_type: AuthType,
    pub password: Option<String>,
    pub private_key: Option<String>,
    pub passphrase: Option<String>,
    pub updated_at: String,
}

#[derive(Debug, Clone, Deserialize)]
pub struct HostUpsertInput {
    pub name: String,
    #[serde(default)]
    pub group_name: String,
    #[serde(default)]
    pub tags: Vec<String>,
    pub hostname: String,
    #[serde(default = "default_port")]
    pub port: u16,
    pub username: String,
    #[serde(default = "default_auth_type")]
    pub auth_type: AuthType,
    #[serde(default)]
    pub password: Option<String>,
    #[serde(default)]
    pub private_key: Option<String>,
    #[serde(default)]
    pub passphrase: Option<String>,
    #[serde(default)]
    pub notes: String,
}

fn default_port() -> u16 {
    22
}

fn default_auth_type() -> AuthType {
    AuthType::Password
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Snippet {
    pub id: String,
    pub name: String,
    pub command: String,
    pub category: String,
    pub description: String,
    pub created_at: String,
    pub updated_at: String,
}

#[derive(Debug, Clone, Deserialize)]
pub struct SnippetUpsertInput {
    pub name: String,
    pub command: String,
    #[serde(default)]
    pub category: String,
    #[serde(default)]
    pub description: String,
}

pub const DEFAULT_THEME: &str = "mono-contrast";
pub const VALID_THEMES: [&str; 5] = [
    "mono-contrast",
    "desert-rose",
    "ocean-depths",
    "modern-minimalist",
    "arctic-frost",
];

pub fn is_valid_theme(theme: &str) -> bool {
    VALID_THEMES.contains(&theme)
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AppSettings {
    pub use_https: bool,
    pub ssl_cert_path: String,
    pub ssl_key_path: String,
    pub terminal_font_size: u16,
    pub terminal_theme: String,
    pub theme: String,
}

impl Default for AppSettings {
    fn default() -> Self {
        Self {
            use_https: false,
            ssl_cert_path: "certs/cert.pem".to_string(),
            ssl_key_path: "certs/key.pem".to_string(),
            terminal_font_size: 14,
            terminal_theme: "tokyo-night".to_string(),
            theme: DEFAULT_THEME.to_string(),
        }
    }
}

#[derive(Clone)]
pub struct Database {
    conn: Arc<Mutex<Connection>>,
    vault: Vault,
}

impl Database {
    pub fn open(db_path: &Path, vault: Vault, legacy_hosts_file: &Path) -> Result<Self, String> {
        if let Some(parent) = db_path.parent() {
            if !parent.as_os_str().is_empty() {
                std::fs::create_dir_all(parent)
                    .map_err(|e| format!("Failed to create DB directory: {e}"))?;
            }
        }

        let conn = Connection::open(db_path)
            .map_err(|e| format!("Failed to open SQLite database {}: {e}", db_path.display()))?;

        conn.execute_batch(
            r#"
            PRAGMA journal_mode = WAL;
            PRAGMA foreign_keys = ON;

            CREATE TABLE IF NOT EXISTS hosts (
                id TEXT PRIMARY KEY,
                name TEXT NOT NULL UNIQUE,
                group_name TEXT NOT NULL DEFAULT '默认分组',
                tags_json TEXT NOT NULL DEFAULT '[]',
                hostname TEXT NOT NULL,
                port INTEGER NOT NULL DEFAULT 22,
                username TEXT NOT NULL,
                auth_type TEXT NOT NULL DEFAULT 'password',
                encrypted_password TEXT NOT NULL DEFAULT '',
                encrypted_private_key TEXT NOT NULL DEFAULT '',
                encrypted_passphrase TEXT NOT NULL DEFAULT '',
                notes TEXT NOT NULL DEFAULT '',
                created_at TEXT NOT NULL,
                updated_at TEXT NOT NULL
            );

            CREATE TABLE IF NOT EXISTS snippets (
                id TEXT PRIMARY KEY,
                name TEXT NOT NULL,
                command TEXT NOT NULL,
                category TEXT NOT NULL DEFAULT '通用',
                description TEXT NOT NULL DEFAULT '',
                created_at TEXT NOT NULL,
                updated_at TEXT NOT NULL
            );

            CREATE TABLE IF NOT EXISTS settings (
                key TEXT PRIMARY KEY,
                value TEXT NOT NULL
            );
            "#,
        )
        .map_err(|e| format!("Failed to initialize SQLite schema: {e}"))?;

        let db = Self {
            conn: Arc::new(Mutex::new(conn)),
            vault,
        };

        db.seed_default_snippets();
        db.migrate_legacy_hosts_json(legacy_hosts_file);
        db.seed_default_local_host();
        Ok(db)
    }

    /// 首次启动且没有任何主机时，写入一个"本机"默认主机，便于开箱即用连接容器内置 sshd。
    /// 可通过 LOCAL_SSH_HOST / LOCAL_SSH_PORT / LOCAL_SSH_USER / LOCAL_SSH_PASSWORD 覆盖。
    fn seed_default_local_host(&self) {
        if self.get_setting_raw("default_local_host_seeded").is_some() {
            return;
        }
        let host_count: i64 = {
            let guard = self.conn.lock().unwrap();
            guard
                .query_row("SELECT COUNT(*) FROM hosts", [], |r| r.get(0))
                .unwrap_or(0)
        };
        let _ = self.set_setting("default_local_host_seeded", "1");
        if host_count > 0 {
            return;
        }

        let hostname =
            std::env::var("LOCAL_SSH_HOST").unwrap_or_else(|_| "127.0.0.1".to_string());
        let port = std::env::var("LOCAL_SSH_PORT")
            .ok()
            .and_then(|v| v.trim().parse::<u16>().ok())
            .filter(|&p| p > 0)
            .unwrap_or(22);
        let username = std::env::var("LOCAL_SSH_USER").unwrap_or_else(|_| "root".to_string());
        let password = std::env::var("LOCAL_SSH_PASSWORD")
            .ok()
            .filter(|s| !s.is_empty())
            .unwrap_or_else(|| "default_password".to_string());

        let _ = self.create_host(HostUpsertInput {
            name: "本机".to_string(),
            group_name: "默认分组".to_string(),
            tags: vec!["本机".to_string(), "localhost".to_string()],
            hostname,
            port,
            username: username.trim().to_string(),
            auth_type: AuthType::Password,
            password: Some(password),
            private_key: None,
            passphrase: None,
            notes: "容器内置本机 SSH（LOCAL_SSH_* 环境变量可覆盖）".to_string(),
        });
    }

    fn get_setting_raw(&self, key: &str) -> Option<String> {
        let guard = self.conn.lock().unwrap();
        guard
            .query_row(
                "SELECT value FROM settings WHERE key = ?1",
                params![key],
                |r| r.get::<_, String>(0),
            )
            .optional()
            .ok()
            .flatten()
    }

    fn seed_default_snippets(&self) {
        let count: i64 = {
            let guard = self.conn.lock().unwrap();
            guard
                .query_row("SELECT COUNT(*) FROM snippets", [], |r| r.get(0))
                .unwrap_or(0)
        };
        if count > 0 {
            return;
        }

        let defaults = [
            ("系统概览", "uname -a && uptime && free -h && df -h", "系统监控", "查看内核、负载、内存与磁盘使用率"),
            ("实时进程", "top -bn1 | head -n 20", "系统监控", "快速查看占用最高的前 20 行进程"),
            ("Docker 容器", "docker ps --format 'table {{.Names}}\\t{{.Status}}\\t{{.Ports}}'", "容器运维", "列出运行中的 Docker 容器状态与端口"),
            ("监听端口", "ss -tulpn || netstat -tulpn", "网络排查", "查看当前服务器监听的 TCP/UDP 端口"),
        ];

        for (name, cmd, cat, desc) in defaults {
            let _ = self.create_snippet(SnippetUpsertInput {
                name: name.to_string(),
                command: cmd.to_string(),
                category: cat.to_string(),
                description: desc.to_string(),
            });
        }
    }

    fn migrate_legacy_hosts_json(&self, legacy_path: &Path) {
        if !legacy_path.exists() {
            return;
        }
        let existing_count: i64 = {
            let guard = self.conn.lock().unwrap();
            guard
                .query_row("SELECT COUNT(*) FROM hosts", [], |r| r.get(0))
                .unwrap_or(0)
        };
        if existing_count > 0 {
            return;
        }

        #[derive(Deserialize)]
        struct LegacyHost {
            hostname: String,
            #[serde(deserialize_with = "deserialize_legacy_port")]
            port: u16,
            username: String,
            password: String,
        }

        fn deserialize_legacy_port<'de, D>(deserializer: D) -> Result<u16, D::Error>
        where
            D: Deserializer<'de>,
        {
            #[derive(Deserialize)]
            #[serde(untagged)]
            enum PortVal {
                Num(u16),
                Str(String),
            }
            match PortVal::deserialize(deserializer)? {
                PortVal::Num(n) if n > 0 => Ok(n),
                PortVal::Str(s) => s
                    .trim()
                    .parse::<u16>()
                    .ok()
                    .filter(|&p| p > 0)
                    .ok_or_else(|| serde::de::Error::custom("invalid port")),
                _ => Err(serde::de::Error::custom("invalid port")),
            }
        }

        if let Ok(content) = std::fs::read_to_string(legacy_path) {
            if let Ok(map) = serde_json::from_str::<BTreeMap<String, LegacyHost>>(&content) {
                let mut migrated = 0usize;
                for (name, h) in map {
                    if self
                        .create_host(HostUpsertInput {
                            name,
                            group_name: "已迁移主机".to_string(),
                            tags: vec!["legacy".to_string()],
                            hostname: h.hostname,
                            port: h.port,
                            username: h.username,
                            auth_type: AuthType::Password,
                            password: Some(h.password),
                            private_key: None,
                            passphrase: None,
                            notes: "从旧版 hosts.json 自动迁移".to_string(),
                        })
                        .is_ok()
                    {
                        migrated += 1;
                    }
                }
                if migrated > 0 {
                    info!(
                        "Migrated {migrated} host(s) from {} into encrypted SQLite vault",
                        legacy_path.display()
                    );
                }
            } else {
                warn!("Could not parse legacy {}", legacy_path.display());
            }
        }
    }

    // ---- Hosts ----

    pub fn list_hosts(&self) -> Result<Vec<HostPublic>, String> {
        let guard = self.conn.lock().unwrap();
        let mut stmt = guard
            .prepare(
                "SELECT id, name, group_name, tags_json, hostname, port, username, auth_type,
                        encrypted_password, encrypted_private_key, encrypted_passphrase,
                        notes, created_at, updated_at
                 FROM hosts
                 ORDER BY group_name ASC, name ASC",
            )
            .map_err(|e| format!("DB query error: {e}"))?;

        let rows = stmt
            .query_map([], row_to_host_public)
            .map_err(|e| format!("DB map error: {e}"))?;

        let mut list = Vec::new();
        for item in rows {
            list.push(item.map_err(|e| format!("DB row error: {e}"))?);
        }
        Ok(list)
    }

    pub fn get_host_public(&self, id: &str) -> Result<Option<HostPublic>, String> {
        let guard = self.conn.lock().unwrap();
        guard
            .query_row(
                "SELECT id, name, group_name, tags_json, hostname, port, username, auth_type,
                        encrypted_password, encrypted_private_key, encrypted_passphrase,
                        notes, created_at, updated_at
                 FROM hosts WHERE id = ?1",
                params![id],
                row_to_host_public,
            )
            .optional()
            .map_err(|e| format!("DB query error: {e}"))
    }

    pub fn get_host_secrets(&self, id: &str) -> Result<Option<HostSecrets>, String> {
        let row: Option<(String, String, String, u16, String, String, String, String, String, String)> = {
            let guard = self.conn.lock().unwrap();
            guard
                .query_row(
                    "SELECT id, name, hostname, port, username, auth_type,
                            encrypted_password, encrypted_private_key, encrypted_passphrase,
                            updated_at
                     FROM hosts WHERE id = ?1",
                    params![id],
                    |r| {
                        Ok((
                            r.get(0)?,
                            r.get(1)?,
                            r.get(2)?,
                            r.get(3)?,
                            r.get(4)?,
                            r.get(5)?,
                            r.get(6)?,
                            r.get(7)?,
                            r.get(8)?,
                            r.get(9)?,
                        ))
                    },
                )
                .optional()
                .map_err(|e| format!("DB query error: {e}"))?
        };

        let Some((id, name, hostname, port, username, auth_type, enc_pw, enc_key, enc_pass, updated_at)) = row
        else {
            return Ok(None);
        };

        let password = if enc_pw.is_empty() {
            None
        } else {
            Some(self.vault.decrypt(&enc_pw)?)
        };
        let private_key = if enc_key.is_empty() {
            None
        } else {
            Some(self.vault.decrypt(&enc_key)?)
        };
        let passphrase = if enc_pass.is_empty() {
            None
        } else {
            Some(self.vault.decrypt(&enc_pass)?)
        };

        Ok(Some(HostSecrets {
            id,
            name,
            hostname,
            port,
            username,
            auth_type: AuthType::parse(&auth_type),
            password,
            private_key,
            passphrase,
            updated_at,
        }))
    }

    pub fn create_host(&self, input: HostUpsertInput) -> Result<HostPublic, String> {
        let name = input.name.trim().to_string();
        let hostname = input.hostname.trim().to_string();
        let username = input.username.trim().to_string();
        if name.is_empty() || hostname.is_empty() || username.is_empty() {
            return Err("主机名称、地址和用户名不能为空".to_string());
        }
        if input.port == 0 {
            return Err("端口号必须介于 1-65535 之间".to_string());
        }

        let group_name = if input.group_name.trim().is_empty() {
            "默认分组".to_string()
        } else {
            input.group_name.trim().to_string()
        };

        let tags: Vec<String> = input
            .tags
            .into_iter()
            .map(|t| t.trim().to_string())
            .filter(|t| !t.is_empty())
            .collect();
        let tags_json = serde_json::to_string(&tags).unwrap_or_else(|_| "[]".to_string());

        let enc_pw = match input.password.as_deref() {
            Some(pw) if !pw.is_empty() => self.vault.encrypt(pw)?,
            _ => String::new(),
        };
        let enc_key = match input.private_key.as_deref() {
            Some(k) if !k.trim().is_empty() => self.vault.encrypt(k.trim())?,
            _ => String::new(),
        };
        let enc_pass = match input.passphrase.as_deref() {
            Some(p) if !p.is_empty() => self.vault.encrypt(p)?,
            _ => String::new(),
        };

        match input.auth_type {
            AuthType::Password if enc_pw.is_empty() => {
                return Err("密码认证方式必须提供 SSH 密码".to_string());
            }
            AuthType::Key if enc_key.is_empty() => {
                return Err("私钥认证方式必须提供 SSH 私钥内容".to_string());
            }
            _ => {}
        }

        let id = Uuid::new_v4().to_string();
        let now = Utc::now().to_rfc3339();

        {
            let guard = self.conn.lock().unwrap();
            guard
                .execute(
                    "INSERT INTO hosts (
                        id, name, group_name, tags_json, hostname, port, username, auth_type,
                        encrypted_password, encrypted_private_key, encrypted_passphrase,
                        notes, created_at, updated_at
                    ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14)",
                    params![
                        id,
                        name,
                        group_name,
                        tags_json,
                        hostname,
                        input.port,
                        username,
                        input.auth_type.as_str(),
                        enc_pw,
                        enc_key,
                        enc_pass,
                        input.notes.trim(),
                        now,
                        now
                    ],
                )
                .map_err(|e| {
                    if e.to_string().contains("UNIQUE") {
                        "已存在同名主机，请更换主机名称".to_string()
                    } else {
                        format!("保存主机失败: {e}")
                    }
                })?;
        }

        self.get_host_public(&id)?
            .ok_or_else(|| "创建主机后读取失败".to_string())
    }

    pub fn update_host(&self, id: &str, input: HostUpsertInput) -> Result<Option<HostPublic>, String> {
        let existing: Option<(String, String, String)> = {
            let guard = self.conn.lock().unwrap();
            guard
                .query_row(
                    "SELECT encrypted_password, encrypted_private_key, encrypted_passphrase
                     FROM hosts WHERE id = ?1",
                    params![id],
                    |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
                )
                .optional()
                .map_err(|e| format!("DB query error: {e}"))?
        };

        let Some((old_pw, old_key, old_pass)) = existing else {
            return Ok(None);
        };

        let name = input.name.trim().to_string();
        let hostname = input.hostname.trim().to_string();
        let username = input.username.trim().to_string();
        if name.is_empty() || hostname.is_empty() || username.is_empty() || input.port == 0 {
            return Err("主机名称、地址、端口和用户名不能为空".to_string());
        }

        let group_name = if input.group_name.trim().is_empty() {
            "默认分组".to_string()
        } else {
            input.group_name.trim().to_string()
        };

        let tags: Vec<String> = input
            .tags
            .into_iter()
            .map(|t| t.trim().to_string())
            .filter(|t| !t.is_empty())
            .collect();
        let tags_json = serde_json::to_string(&tags).unwrap_or_else(|_| "[]".to_string());

        // Preserve existing encrypted secrets when user leaves secret field empty during edit
        let enc_pw = match input.password.as_deref() {
            Some(pw) if !pw.is_empty() => self.vault.encrypt(pw)?,
            _ => old_pw,
        };
        let enc_key = match input.private_key.as_deref() {
            Some(k) if !k.trim().is_empty() => self.vault.encrypt(k.trim())?,
            _ => old_key,
        };
        let enc_pass = match input.passphrase.as_deref() {
            Some(p) if !p.is_empty() => self.vault.encrypt(p)?,
            _ => old_pass,
        };

        let now = Utc::now().to_rfc3339();
        {
            let guard = self.conn.lock().unwrap();
            guard
                .execute(
                    "UPDATE hosts SET
                        name = ?1, group_name = ?2, tags_json = ?3, hostname = ?4, port = ?5,
                        username = ?6, auth_type = ?7, encrypted_password = ?8,
                        encrypted_private_key = ?9, encrypted_passphrase = ?10,
                        notes = ?11, updated_at = ?12
                     WHERE id = ?13",
                    params![
                        name,
                        group_name,
                        tags_json,
                        hostname,
                        input.port,
                        username,
                        input.auth_type.as_str(),
                        enc_pw,
                        enc_key,
                        enc_pass,
                        input.notes.trim(),
                        now,
                        id
                    ],
                )
                .map_err(|e| {
                    if e.to_string().contains("UNIQUE") {
                        "已存在同名主机".to_string()
                    } else {
                        format!("更新主机失败: {e}")
                    }
                })?;
        }

        self.get_host_public(id)
    }

    pub fn delete_host(&self, id: &str) -> Result<bool, String> {
        let guard = self.conn.lock().unwrap();
        let affected = guard
            .execute("DELETE FROM hosts WHERE id = ?1", params![id])
            .map_err(|e| format!("删除主机失败: {e}"))?;
        Ok(affected > 0)
    }

    // ---- Snippets ----

    pub fn list_snippets(&self) -> Result<Vec<Snippet>, String> {
        let guard = self.conn.lock().unwrap();
        let mut stmt = guard
            .prepare(
                "SELECT id, name, command, category, description, created_at, updated_at
                 FROM snippets ORDER BY category ASC, name ASC",
            )
            .map_err(|e| format!("DB query error: {e}"))?;

        let rows = stmt
            .query_map([], |r| {
                Ok(Snippet {
                    id: r.get(0)?,
                    name: r.get(1)?,
                    command: r.get(2)?,
                    category: r.get(3)?,
                    description: r.get(4)?,
                    created_at: r.get(5)?,
                    updated_at: r.get(6)?,
                })
            })
            .map_err(|e| format!("DB map error: {e}"))?;

        let mut list = Vec::new();
        for item in rows {
            list.push(item.map_err(|e| format!("DB row error: {e}"))?);
        }
        Ok(list)
    }

    pub fn create_snippet(&self, input: SnippetUpsertInput) -> Result<Snippet, String> {
        let name = input.name.trim().to_string();
        let command = input.command.trim().to_string();
        if name.is_empty() || command.is_empty() {
            return Err("命令名称和命令内容不能为空".to_string());
        }
        let category = if input.category.trim().is_empty() {
            "通用".to_string()
        } else {
            input.category.trim().to_string()
        };
        let description = input.description.trim().to_string();
        let id = Uuid::new_v4().to_string();
        let now = Utc::now().to_rfc3339();

        let guard = self.conn.lock().unwrap();
        guard
            .execute(
                "INSERT INTO snippets (id, name, command, category, description, created_at, updated_at)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
                params![id, name, command, category, description, now, now],
            )
            .map_err(|e| format!("创建命令片段失败: {e}"))?;

        Ok(Snippet {
            id,
            name,
            command,
            category,
            description,
            created_at: now.clone(),
            updated_at: now,
        })
    }

    pub fn update_snippet(&self, id: &str, input: SnippetUpsertInput) -> Result<Option<Snippet>, String> {
        let name = input.name.trim().to_string();
        let command = input.command.trim().to_string();
        if name.is_empty() || command.is_empty() {
            return Err("命令名称和命令内容不能为空".to_string());
        }
        let category = if input.category.trim().is_empty() {
            "通用".to_string()
        } else {
            input.category.trim().to_string()
        };
        let description = input.description.trim().to_string();
        let now = Utc::now().to_rfc3339();

        let guard = self.conn.lock().unwrap();
        let affected = guard
            .execute(
                "UPDATE snippets SET name = ?1, command = ?2, category = ?3, description = ?4, updated_at = ?5
                 WHERE id = ?6",
                params![name, command, category, description, now, id],
            )
            .map_err(|e| format!("更新命令片段失败: {e}"))?;

        if affected == 0 {
            return Ok(None);
        }

        let created_at: String = guard
            .query_row("SELECT created_at FROM snippets WHERE id = ?1", params![id], |r| r.get(0))
            .unwrap_or_else(|_| now.clone());

        Ok(Some(Snippet {
            id: id.to_string(),
            name,
            command,
            category,
            description,
            created_at,
            updated_at: now,
        }))
    }

    pub fn delete_snippet(&self, id: &str) -> Result<bool, String> {
        let guard = self.conn.lock().unwrap();
        let affected = guard
            .execute("DELETE FROM snippets WHERE id = ?1", params![id])
            .map_err(|e| format!("删除命令片段失败: {e}"))?;
        Ok(affected > 0)
    }

    // ---- Settings ----

    pub fn get_settings(&self) -> AppSettings {
        let mut settings = AppSettings::default();
        let guard = self.conn.lock().unwrap();

        if let Ok(mut stmt) = guard.prepare("SELECT key, value FROM settings") {
            if let Ok(rows) = stmt.query_map([], |r| {
                Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?))
            }) {
                for (k, v) in rows.flatten() {
                    match k.as_str() {
                        "use_https" => settings.use_https = v == "true",
                        "ssl_cert_path" => settings.ssl_cert_path = v,
                        "ssl_key_path" => settings.ssl_key_path = v,
                        "terminal_font_size" => {
                            if let Ok(sz) = v.parse::<u16>() {
                                settings.terminal_font_size = sz.clamp(10, 28);
                            }
                        }
                        "terminal_theme" => settings.terminal_theme = v,
                        "theme" => {
                            if is_valid_theme(&v) {
                                settings.theme = v;
                            }
                        }
                        _ => {}
                    }
                }
            }
        }

        if let Ok(v) = std::env::var("USE_HTTPS") {
            settings.use_https = matches!(v.to_lowercase().as_str(), "1" | "true" | "yes");
        }
        if let Ok(v) = std::env::var("SSL_CERT_PATH") {
            if !v.trim().is_empty() {
                settings.ssl_cert_path = v;
            }
        }
        if let Ok(v) = std::env::var("SSL_KEY_PATH") {
            if !v.trim().is_empty() {
                settings.ssl_key_path = v;
            }
        }

        settings
    }

    pub fn set_setting(&self, key: &str, value: &str) -> Result<(), String> {
        let guard = self.conn.lock().unwrap();
        guard
            .execute(
                "INSERT INTO settings (key, value) VALUES (?1, ?2)
                 ON CONFLICT(key) DO UPDATE SET value = excluded.value",
                params![key, value],
            )
            .map_err(|e| format!("保存设置失败: {e}"))?;
        Ok(())
    }

    pub fn has_auth_credential(&self) -> bool {
        self.get_auth_credential().is_some()
    }

    pub fn get_auth_credential(&self) -> Option<(String, String)> {
        let guard = self.conn.lock().unwrap();
        let read = |key: &str| -> Option<String> {
            guard
                .query_row(
                    "SELECT value FROM settings WHERE key = ?1",
                    params![key],
                    |r| r.get::<_, String>(0),
                )
                .optional()
                .ok()
                .flatten()
                .filter(|v| !v.trim().is_empty())
        };
        let username = read("auth_username")?;
        let password_hash = read("auth_password_hash")?;
        Some((username, password_hash))
    }

    pub fn create_initial_credential(
        &self,
        username: &str,
        password_hash: &str,
    ) -> Result<bool, String> {
        let mut guard = self.conn.lock().unwrap();
        let tx = guard
            .transaction()
            .map_err(|e| format!("开启事务失败: {e}"))?;
        let existing: i64 = tx
            .query_row(
                "SELECT COUNT(*) FROM settings
                 WHERE key IN ('auth_username', 'auth_password_hash') AND TRIM(value) <> ''",
                [],
                |r| r.get(0),
            )
            .map_err(|e| format!("DB query error: {e}"))?;
        if existing >= 2 {
            return Ok(false);
        }
        tx.execute(
            "INSERT INTO settings (key, value) VALUES ('auth_username', ?1)
             ON CONFLICT(key) DO UPDATE SET value = excluded.value",
            params![username],
        )
        .map_err(|e| format!("保存账号失败: {e}"))?;
        tx.execute(
            "INSERT INTO settings (key, value) VALUES ('auth_password_hash', ?1)
             ON CONFLICT(key) DO UPDATE SET value = excluded.value",
            params![password_hash],
        )
        .map_err(|e| format!("保存密码失败: {e}"))?;
        tx.commit().map_err(|e| format!("提交事务失败: {e}"))?;
        Ok(true)
    }

    pub fn clear_auth_credential(&self) -> Result<(), String> {
        let guard = self.conn.lock().unwrap();
        guard
            .execute(
                "DELETE FROM settings WHERE key IN ('auth_username', 'auth_password_hash')",
                [],
            )
            .map_err(|e| format!("清除登录凭据失败: {e}"))?;
        Ok(())
    }
}

fn row_to_host_public(r: &rusqlite::Row<'_>) -> rusqlite::Result<HostPublic> {
    let tags_raw: String = r.get(3)?;
    let tags: Vec<String> = serde_json::from_str(&tags_raw).unwrap_or_default();
    let auth_type_str: String = r.get(7)?;
    let enc_pw: String = r.get(8)?;
    let enc_key: String = r.get(9)?;
    let enc_pass: String = r.get(10)?;

    Ok(HostPublic {
        id: r.get(0)?,
        name: r.get(1)?,
        group_name: r.get(2)?,
        tags,
        hostname: r.get(4)?,
        port: r.get(5)?,
        username: r.get(6)?,
        auth_type: AuthType::parse(&auth_type_str),
        has_password: !enc_pw.is_empty(),
        has_private_key: !enc_key.is_empty(),
        has_passphrase: !enc_pass.is_empty(),
        notes: r.get(11)?,
        created_at: r.get(12)?,
        updated_at: r.get(13)?,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::tempdir;

    #[test]
    fn sqlite_vault_encrypts_secrets_and_migrates_legacy_json() {
        let dir = tempdir().unwrap();
        let legacy = dir.path().join("hosts.json");
        std::fs::write(
            &legacy,
            r#"{"legacy-box":{"hostname":"10.1.2.3","port":"2222","username":"ops","password":"legacy-pw"}}"#,
        )
        .unwrap();

        let vault = Vault::from_passphrase("unit-test-key");
        let db = Database::open(&dir.path().join("app.db"), vault, &legacy).unwrap();

        let hosts = db.list_hosts().unwrap();
        assert_eq!(hosts.len(), 1);
        assert_eq!(hosts[0].name, "legacy-box");
        assert_eq!(hosts[0].port, 2222);

        let secrets = db.get_host_secrets(&hosts[0].id).unwrap().unwrap();
        assert_eq!(secrets.password.as_deref(), Some("legacy-pw"));

        // Verify raw SQLite value is actually encrypted (not plaintext)
        let raw_pw: String = {
            let guard = db.conn.lock().unwrap();
            guard
                .query_row(
                    "SELECT encrypted_password FROM hosts WHERE id = ?1",
                    params![&hosts[0].id],
                    |r| r.get(0),
                )
                .unwrap()
        };
        assert!(raw_pw.starts_with("v1:"));
        assert!(!raw_pw.contains("legacy-pw"));
    }

    #[test]
    fn seeds_default_local_host_once_when_no_hosts_exist() {
        let dir = tempdir().unwrap();
        let db_path = dir.path().join("app.db");
        let legacy = dir.path().join("hosts.json");

        let db = Database::open(&db_path, Vault::from_passphrase("k"), &legacy).unwrap();
        let hosts = db.list_hosts().unwrap();
        assert_eq!(hosts.len(), 1);
        assert_eq!(hosts[0].name, "本机");
        assert_eq!(hosts[0].hostname, "127.0.0.1");
        assert_eq!(hosts[0].port, 22);
        assert_eq!(hosts[0].username, "root");
        let secrets = db.get_host_secrets(&hosts[0].id).unwrap().unwrap();
        assert_eq!(secrets.password.as_deref(), Some("default_password"));

        // 删除后重新打开不应再次自动生成
        db.delete_host(&hosts[0].id).unwrap();
        let db2 = Database::open(&db_path, Vault::from_passphrase("k"), &legacy).unwrap();
        assert!(db2.list_hosts().unwrap().is_empty());
    }
}


pub mod auth;
pub mod config;
pub mod crypto;
pub mod db;
pub mod monitor;
pub mod pool;
pub mod routes;
pub mod sftp;
pub mod ssh;
pub mod static_assets;
pub mod terminal_sessions;

use axum::Router;

use crate::auth::SessionStore;
use crate::config::AppConfig;
use crate::crypto::Vault;
use crate::db::Database;
use crate::pool::SshPool;
use crate::terminal_sessions::TerminalSessionManager;

#[derive(Clone)]
pub struct AppState {
    pub config: AppConfig,
    pub sessions: SessionStore,
    pub db: Database,
    pub pool: SshPool,
    pub terminal_sessions: TerminalSessionManager,
}

impl AppState {
    pub fn from_config(config: AppConfig) -> Result<Self, String> {
        let vault = Vault::load_or_create(
            config.master_key_env.as_deref(),
            &config.master_key_path,
        )?;
        let db = Database::open(&config.db_path, vault, &config.legacy_hosts_file)?;
        let sessions = SessionStore::new(config.session_ttl_secs);

        let terminal_session_ttl_secs: u64 = std::env::var("TERMINAL_SESSION_TTL_SECS")
            .ok()
            .and_then(|v| v.trim().parse().ok())
            .unwrap_or(86400);
        let terminal_max_sessions: usize = std::env::var("TERMINAL_MAX_SESSIONS")
            .ok()
            .and_then(|v| v.trim().parse().ok())
            .filter(|v| *v > 0)
            .unwrap_or(24);
        let terminal_sessions = TerminalSessionManager::new(
            terminal_session_ttl_secs,
            terminal_max_sessions,
        );
        terminal_sessions.spawn_cleanup_task();

        Ok(Self {
            config,
            sessions,
            db,
            pool: SshPool::new(),
            terminal_sessions,
        })
    }
}

pub fn build_app(state: AppState) -> Router {
    routes::router(state)
}

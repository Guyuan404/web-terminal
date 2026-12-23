use std::net::SocketAddr;
use std::path::PathBuf;

#[derive(Debug, Clone)]
pub struct AppConfig {
    pub bind_addr: SocketAddr,
    pub db_path: PathBuf,
    pub master_key_path: PathBuf,
    pub master_key_env: Option<String>,
    pub legacy_hosts_file: PathBuf,
    pub session_ttl_secs: i64,
}

impl AppConfig {
    pub fn from_env() -> Self {
        let host = std::env::var("BIND_HOST").unwrap_or_else(|_| "0.0.0.0".to_string());
        let port: u16 = std::env::var("PORT")
            .ok()
            .and_then(|v| v.parse().ok())
            .unwrap_or(8000);
        let bind_addr: SocketAddr = format!("{host}:{port}")
            .parse()
            .unwrap_or_else(|_| SocketAddr::from(([0, 0, 0, 0], 8000)));

        let db_path = std::env::var("DB_PATH")
            .map(PathBuf::from)
            .unwrap_or_else(|_| PathBuf::from("data/web_terminal.db"));

        let master_key_path = std::env::var("MASTER_KEY_FILE")
            .map(PathBuf::from)
            .unwrap_or_else(|_| PathBuf::from("data/.master.key"));

        let master_key_env = std::env::var("MASTER_KEY")
            .ok()
            .filter(|v| !v.trim().is_empty());

        let legacy_hosts_file = std::env::var("HOSTS_FILE")
            .map(PathBuf::from)
            .unwrap_or_else(|_| PathBuf::from("hosts.json"));

        let session_ttl_secs: i64 = std::env::var("SESSION_TTL_SECS")
            .ok()
            .and_then(|v| v.parse().ok())
            .unwrap_or(3600 * 8);

        Self {
            bind_addr,
            db_path,
            master_key_path,
            master_key_env,
            legacy_hosts_file,
            session_ttl_secs,
        }
    }
}

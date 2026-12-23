use std::path::Path;

use axum_server::tls_rustls::RustlsConfig;
use tracing::{info, warn};
use tracing_subscriber::EnvFilter;

use web_terminal::config::AppConfig;
use web_terminal::crypto::Vault;
use web_terminal::db::Database;
use web_terminal::{build_app, AppState};

#[tokio::main]
async fn main() {
    let _ = dotenvy::dotenv();

    if let Some(cmd) = std::env::args().nth(1) {
        if cmd == "reset-password" {
            if let Err(e) = reset_password() {
                eprintln!("清除登录凭据失败: {e}");
                std::process::exit(1);
            }
            return;
        }
        eprintln!("忽略未知子命令: {cmd}");
    }

    tracing_subscriber::fmt()
        .with_env_filter(
            EnvFilter::try_from_default_env()
                .unwrap_or_else(|_| EnvFilter::new("web_terminal=info,tower_http=info")),
        )
        .init();

    let config = AppConfig::from_env();
    let bind_addr = config.bind_addr;
    let state = AppState::from_config(config).expect("failed to initialize application state");
    let current_settings = state.db.get_settings();
    let app = build_app(state);

    if current_settings.use_https {
        let cert_path = Path::new(&current_settings.ssl_cert_path);
        let key_path = Path::new(&current_settings.ssl_key_path);

        if cert_path.exists() && key_path.exists() {
            match RustlsConfig::from_pem_file(cert_path, key_path).await {
                Ok(tls_config) => {
                    info!("Starting Web Terminal v2 (HTTPS) on https://{bind_addr}");
                    if let Err(e) = axum_server::bind_rustls(bind_addr, tls_config)
                        .serve(app.into_make_service())
                        .await
                    {
                        tracing::error!("HTTPS server exited with error: {e}");
                        std::process::exit(1);
                    }
                    return;
                }
                Err(e) => {
                    warn!(
                        "Failed to load TLS certificate ({}, {}): {e}. Falling back to HTTP.",
                        cert_path.display(),
                        key_path.display()
                    );
                }
            }
        } else {
            warn!(
                "USE_HTTPS is enabled but cert/key files were not found ({}, {}). Falling back to HTTP.",
                cert_path.display(),
                key_path.display()
            );
        }
    }

    info!("Starting Web Terminal v2 (HTTP) on http://{bind_addr}");
    let listener = tokio::net::TcpListener::bind(bind_addr)
        .await
        .expect("failed to bind TCP listener");

    axum::serve(listener, app)
        .with_graceful_shutdown(shutdown_signal())
        .await
        .expect("server exited with error");
}

fn reset_password() -> Result<(), String> {
    let config = AppConfig::from_env();
    let vault = Vault::load_or_create(config.master_key_env.as_deref(), &config.master_key_path)?;
    let db = Database::open(&config.db_path, vault, &config.legacy_hosts_file)?;
    db.clear_auth_credential()?;
    println!("已清除登录账号与密码，其余配置保持不变。请刷新页面重新注册账号。");
    Ok(())
}

async fn shutdown_signal() {
    let ctrl_c = async {
        let _ = tokio::signal::ctrl_c().await;
    };

    #[cfg(unix)]
    let terminate = async {
        if let Ok(mut sig) =
            tokio::signal::unix::signal(tokio::signal::unix::SignalKind::terminate())
        {
            sig.recv().await;
        }
    };

    #[cfg(not(unix))]
    let terminate = std::future::pending::<()>();

    tokio::select! {
        _ = ctrl_c => {},
        _ = terminate => {},
    }
    info!("Shutdown signal received, stopping server...");
}

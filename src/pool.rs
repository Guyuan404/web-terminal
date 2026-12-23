use std::collections::HashMap;
use std::sync::Arc;
use std::time::{Duration, Instant};

use russh::client::Handle;
use tokio::sync::Mutex;

use crate::db::HostSecrets;
use crate::sftp::secrets_to_ssh_auth;
use crate::ssh::{open_authenticated_handle, ClientHandler};

pub const POOL_IDLE_TIMEOUT: Duration = Duration::from_secs(90);

pub fn pool_key(host: &HostSecrets) -> String {
    format!("{}:{}", host.id, host.updated_at)
}

pub(crate) type SharedHandle = Arc<Handle<ClientHandler>>;

struct PooledHandle {
    handle: SharedHandle,
    last_used: Instant,
}

#[derive(Clone, Default)]
pub struct SshPool {
    inner: Arc<Mutex<HashMap<String, PooledHandle>>>,
}

impl SshPool {
    pub fn new() -> Self {
        Self::default()
    }

    /// Returns a live (or freshly established) authenticated handle for the host.
    pub(crate) async fn acquire(&self, host: &HostSecrets) -> Result<SharedHandle, String> {
        let key = pool_key(host);
        {
            let mut map = self.inner.lock().await;
            let mut drop_entry = false;
            if let Some(entry) = map.get_mut(&key) {
                if entry.last_used.elapsed() > POOL_IDLE_TIMEOUT || entry.handle.is_closed() {
                    drop_entry = true;
                } else {
                    entry.last_used = Instant::now();
                    return Ok(Arc::clone(&entry.handle));
                }
            }
            if drop_entry {
                map.remove(&key);
            }
        }

        let auth = secrets_to_ssh_auth(host)?;
        let handle = open_authenticated_handle(&host.hostname, host.port, &host.username, &auth)
            .await?;
        let shared = Arc::new(handle);

        {
            let mut map = self.inner.lock().await;
            let prefix = format!("{}:", host.id);
            map.retain(|k, _| !(k.starts_with(&prefix) && k != &key));
            map.insert(
                key,
                PooledHandle {
                    handle: Arc::clone(&shared),
                    last_used: Instant::now(),
                },
            );
        }

        Ok(shared)
    }

    pub(crate) async fn invalidate(&self, host: &HostSecrets) {
        let key = pool_key(host);
        self.inner.lock().await.remove(&key);
    }
}

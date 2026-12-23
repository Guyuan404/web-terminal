use std::collections::HashMap;
use std::sync::Arc;

use chrono::{DateTime, Duration, Utc};
use hmac::Hmac;
use pbkdf2::pbkdf2;
use rand::RngCore;
use sha2::Sha256;
use subtle::ConstantTimeEq;
use tokio::sync::RwLock;

pub const SESSION_COOKIE_NAME: &str = "web_terminal_session";
const PBKDF2_ITERATIONS: u32 = 100_000;

#[derive(Debug, Clone)]
pub struct SessionData {
    pub logged_in: bool,
    pub username: Option<String>,
    pub login_time: Option<DateTime<Utc>>,
    pub csrf_token: String,
    pub last_touched: DateTime<Utc>,
}

impl SessionData {
    pub fn new_anonymous() -> Self {
        Self {
            logged_in: false,
            username: None,
            login_time: None,
            csrf_token: generate_random_hex(32),
            last_touched: Utc::now(),
        }
    }

    pub fn is_login_expired(&self, ttl_secs: i64) -> bool {
        if !self.logged_in {
            return true;
        }
        match self.login_time {
            Some(ts) => Utc::now() - ts > Duration::seconds(ttl_secs),
            None => true,
        }
    }
}

#[derive(Debug, Clone)]
pub struct SessionStore {
    inner: Arc<RwLock<HashMap<String, SessionData>>>,
    ttl_secs: i64,
}

impl SessionStore {
    pub fn new(ttl_secs: i64) -> Self {
        Self {
            inner: Arc::new(RwLock::new(HashMap::new())),
            ttl_secs,
        }
    }

    pub async fn get_or_create(&self, sid: Option<&str>) -> (String, SessionData) {
        let mut map = self.inner.write().await;
        self.purge_stale_locked(&mut map);

        if let Some(id) = sid {
            if let Some(session) = map.get_mut(id) {
                session.last_touched = Utc::now();
                return (id.to_string(), session.clone());
            }
        }

        let new_id = generate_random_hex(32);
        let session = SessionData::new_anonymous();
        map.insert(new_id.clone(), session.clone());
        (new_id, session)
    }

    pub async fn login_rotate(
        &self,
        old_sid: Option<&str>,
        username: String,
    ) -> (String, SessionData) {
        let mut map = self.inner.write().await;
        if let Some(old) = old_sid {
            map.remove(old);
        }

        let new_sid = generate_random_hex(32);
        let now = Utc::now();
        let session = SessionData {
            logged_in: true,
            username: Some(username),
            login_time: Some(now),
            csrf_token: generate_random_hex(32),
            last_touched: now,
        };
        map.insert(new_sid.clone(), session.clone());
        (new_sid, session)
    }

    pub async fn clear(&self, old_sid: Option<&str>) -> (String, SessionData) {
        let mut map = self.inner.write().await;
        if let Some(old) = old_sid {
            map.remove(old);
        }
        let new_sid = generate_random_hex(32);
        let session = SessionData::new_anonymous();
        map.insert(new_sid.clone(), session.clone());
        (new_sid, session)
    }

    pub async fn check_authenticated(&self, sid: Option<&str>) -> AuthCheck {
        let Some(id) = sid else {
            return AuthCheck::NotLoggedIn;
        };
        let mut map = self.inner.write().await;
        let Some(session) = map.get_mut(id) else {
            return AuthCheck::NotLoggedIn;
        };

        if !session.logged_in {
            return AuthCheck::NotLoggedIn;
        }
        if session.is_login_expired(self.ttl_secs) {
            session.logged_in = false;
            session.username = None;
            session.login_time = None;
            return AuthCheck::Expired;
        }

        session.last_touched = Utc::now();
        AuthCheck::Valid(session.clone())
    }

    fn purge_stale_locked(&self, map: &mut HashMap<String, SessionData>) {
        let max_idle = Duration::seconds(self.ttl_secs.max(3600) + 3600);
        let now = Utc::now();
        map.retain(|_, s| now - s.last_touched < max_idle);
    }
}

#[derive(Debug, Clone)]
pub enum AuthCheck {
    Valid(SessionData),
    NotLoggedIn,
    Expired,
}

pub fn generate_random_hex(num_bytes: usize) -> String {
    let mut buf = vec![0u8; num_bytes];
    rand::thread_rng().fill_bytes(&mut buf);
    hex::encode(buf)
}

pub fn hash_password(password: &str, salt: Option<&str>) -> String {
    let salt_str = match salt {
        Some(s) => s.to_string(),
        None => generate_random_hex(8),
    };
    let mut dk = [0u8; 32];
    pbkdf2::<Hmac<Sha256>>(
        password.as_bytes(),
        salt_str.as_bytes(),
        PBKDF2_ITERATIONS,
        &mut dk,
    )
    .expect("HMAC-SHA256 can be initialized with any key length");
    format!("{}:{}", salt_str, hex::encode(dk))
}

pub fn verify_password(stored_password: &str, provided_password: &str) -> bool {
    let Some((salt, _)) = stored_password.split_once(':') else {
        return false;
    };
    let computed = hash_password(provided_password, Some(salt));
    constant_time_eq(stored_password, &computed)
}

pub fn constant_time_eq(a: &str, b: &str) -> bool {
    let ab = a.as_bytes();
    let bb = b.as_bytes();
    if ab.len() != bb.len() {
        return false;
    }
    ab.ct_eq(bb).into()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn password_hash_and_verify() {
        let hashed = hash_password("secret-pass", None);
        assert!(verify_password(&hashed, "secret-pass"));
        assert!(!verify_password(&hashed, "wrong-pass"));
    }

    #[tokio::test]
    async fn session_rotation_invalidates_old_id() {
        let store = SessionStore::new(3600);
        let (anon_id, _) = store.get_or_create(None).await;
        let (auth_id, _) = store.login_rotate(Some(&anon_id), "admin".into()).await;
        assert_ne!(anon_id, auth_id);
        assert!(matches!(
            store.check_authenticated(Some(&anon_id)).await,
            AuthCheck::NotLoggedIn
        ));
        assert!(matches!(
            store.check_authenticated(Some(&auth_id)).await,
            AuthCheck::Valid(_)
        ));
    }
}

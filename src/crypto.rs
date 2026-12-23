use std::path::Path;

use aes_gcm::aead::{Aead, KeyInit};
use aes_gcm::{Aes256Gcm, Nonce};
use base64::engine::general_purpose::STANDARD as B64;
use base64::Engine;
use rand::RngCore;
use sha2::{Digest, Sha256};

const CIPHER_PREFIX: &str = "v1:";

/// AES-256-GCM credential vault for encrypting SSH passwords, private keys, and passphrases at rest.
#[derive(Clone)]
pub struct Vault {
    key: [u8; 32],
}

impl Vault {
    pub fn from_raw_key(key: [u8; 32]) -> Self {
        Self { key }
    }

    pub fn from_passphrase(secret: &str) -> Self {
        let digest = Sha256::digest(secret.as_bytes());
        let mut key = [0u8; 32];
        key.copy_from_slice(&digest);
        Self { key }
    }

    /// Load master key from environment variable, or load/create a persistent key file.
    pub fn load_or_create(env_key: Option<&str>, key_file: &Path) -> Result<Self, String> {
        if let Some(secret) = env_key {
            if let Ok(raw) = hex::decode(secret.trim()) {
                if raw.len() == 32 {
                    let mut key = [0u8; 32];
                    key.copy_from_slice(&raw);
                    return Ok(Self { key });
                }
            }
            return Ok(Self::from_passphrase(secret));
        }

        if key_file.exists() {
            let content = std::fs::read_to_string(key_file)
                .map_err(|e| format!("Failed to read master key file: {e}"))?;
            let raw = hex::decode(content.trim())
                .map_err(|e| format!("Invalid master key hex in {}: {e}", key_file.display()))?;
            if raw.len() != 32 {
                return Err(format!(
                    "Master key in {} must be 32 bytes (64 hex chars)",
                    key_file.display()
                ));
            }
            let mut key = [0u8; 32];
            key.copy_from_slice(&raw);
            return Ok(Self { key });
        }

        if let Some(parent) = key_file.parent() {
            if !parent.as_os_str().is_empty() {
                std::fs::create_dir_all(parent)
                    .map_err(|e| format!("Failed to create master key directory: {e}"))?;
            }
        }

        let mut key = [0u8; 32];
        rand::thread_rng().fill_bytes(&mut key);
        std::fs::write(key_file, hex::encode(key))
            .map_err(|e| format!("Failed to write master key file: {e}"))?;

        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let _ = std::fs::set_permissions(key_file, std::fs::Permissions::from_mode(0o600));
        }

        Ok(Self { key })
    }

    pub fn encrypt(&self, plaintext: &str) -> Result<String, String> {
        if plaintext.is_empty() {
            return Ok(String::new());
        }
        let cipher = Aes256Gcm::new_from_slice(&self.key)
            .map_err(|e| format!("Cipher init error: {e}"))?;
        let mut nonce_bytes = [0u8; 12];
        rand::thread_rng().fill_bytes(&mut nonce_bytes);
        let nonce = Nonce::from_slice(&nonce_bytes);
        let ciphertext = cipher
            .encrypt(nonce, plaintext.as_bytes())
            .map_err(|e| format!("Encryption error: {e}"))?;

        Ok(format!(
            "{CIPHER_PREFIX}{}:{}",
            B64.encode(nonce_bytes),
            B64.encode(ciphertext)
        ))
    }

    pub fn decrypt(&self, encoded: &str) -> Result<String, String> {
        if encoded.is_empty() {
            return Ok(String::new());
        }
        let rest = encoded
            .strip_prefix(CIPHER_PREFIX)
            .ok_or_else(|| "Unsupported ciphertext format".to_string())?;
        let (nonce_b64, ct_b64) = rest
            .split_once(':')
            .ok_or_else(|| "Malformed ciphertext payload".to_string())?;

        let nonce_bytes = B64
            .decode(nonce_b64)
            .map_err(|e| format!("Invalid nonce base64: {e}"))?;
        if nonce_bytes.len() != 12 {
            return Err("Invalid nonce length".to_string());
        }
        let ciphertext = B64
            .decode(ct_b64)
            .map_err(|e| format!("Invalid ciphertext base64: {e}"))?;

        let cipher = Aes256Gcm::new_from_slice(&self.key)
            .map_err(|e| format!("Cipher init error: {e}"))?;
        let plaintext = cipher
            .decrypt(Nonce::from_slice(&nonce_bytes), ciphertext.as_ref())
            .map_err(|_| "Decryption failed (wrong master key or corrupted data)".to_string())?;

        String::from_utf8(plaintext).map_err(|e| format!("Decrypted text is not UTF-8: {e}"))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn aes_256_gcm_roundtrip_and_unique_nonces() {
        let vault = Vault::from_passphrase("test-master-secret");
        let c1 = vault.encrypt("my-super-secret-password").unwrap();
        let c2 = vault.encrypt("my-super-secret-password").unwrap();
        assert_ne!(c1, c2, "random nonces must produce distinct ciphertexts");
        assert!(c1.starts_with("v1:"));
        assert_eq!(vault.decrypt(&c1).unwrap(), "my-super-secret-password");
        assert_eq!(vault.decrypt(&c2).unwrap(), "my-super-secret-password");

        let other_vault = Vault::from_passphrase("wrong-secret");
        assert!(other_vault.decrypt(&c1).is_err());
    }
}


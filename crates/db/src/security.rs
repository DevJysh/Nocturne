use std::fmt;

use argon2::{
    password_hash::{rand_core::OsRng, SaltString},
    Algorithm, Argon2, Params, PasswordHash, PasswordHasher, PasswordVerifier, Version,
};
use chacha20poly1305::{
    aead::{Aead, KeyInit},
    XChaCha20Poly1305, XNonce,
};
use rand::RngCore;
use serde::{Deserialize, Serialize};
use zeroize::{Zeroize, ZeroizeOnDrop};

use crate::error::DbError;

const BLOB_MAGIC: &[u8; 5] = b"NOCB\x01";
const BACKUP_MAGIC: &[u8; 6] = b"NOCBK\x01";
const NONCE_LEN: usize = 24;
const SALT_LEN: usize = 16;

/// 256-bit secret key that automatically zeroes itself on drop and never prints in Debug.
#[derive(Clone, Zeroize, ZeroizeOnDrop)]
pub struct SecretKey {
    bytes: [u8; 32],
}

impl SecretKey {
    pub fn from_bytes(bytes: [u8; 32]) -> Self {
        Self { bytes }
    }

    pub fn generate() -> Self {
        let mut bytes = [0u8; 32];
        rand::thread_rng().fill_bytes(&mut bytes);
        Self { bytes }
    }

    pub fn as_bytes(&self) -> &[u8; 32] {
        &self.bytes
    }

    /// Lowercase 64-char hex encoding for SQLCipher raw key pragma.
    pub fn to_hex(&self) -> SecretString {
        let mut s = String::with_capacity(64);
        for b in &self.bytes {
            use std::fmt::Write;
            let _ = write!(&mut s, "{b:02x}");
        }
        SecretString::new(s)
    }
}

impl fmt::Debug for SecretKey {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("SecretKey([REDACTED])")
    }
}

/// String wrapper that zeroes its buffer on drop and redacts Debug output.
#[derive(Clone, Zeroize, ZeroizeOnDrop)]
pub struct SecretString {
    inner: String,
}

impl SecretString {
    pub fn new(inner: String) -> Self {
        Self { inner }
    }

    pub fn expose(&self) -> &str {
        &self.inner
    }
}

impl fmt::Debug for SecretString {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("SecretString([REDACTED])")
    }
}

fn argon2id_instance() -> Argon2<'static> {
    // Balanced Argon2id parameters: strong resistance on mobile & fast enough for interactive unlock.
    let params = Params::new(19 * 1024, 2, 1, Some(32)).expect("valid argon2 params");
    Argon2::new(Algorithm::Argon2id, Version::V0x13, params)
}

/// Derive a 32-byte encryption key from a passphrase/PIN and salt using Argon2id.
pub fn derive_key(secret: &str, salt: &[u8]) -> Result<SecretKey, DbError> {
    if salt.len() < 8 {
        return Err(DbError::Kdf("salt must be at least 8 bytes".into()));
    }
    let mut out = [0u8; 32];
    argon2id_instance()
        .hash_password_into(secret.as_bytes(), salt, &mut out)
        .map_err(|e| DbError::Kdf(e.to_string()))?;
    Ok(SecretKey::from_bytes(out))
}

/// Hash a PIN or passphrase into a PHC-formatted `$argon2id$...` string for storage.
pub fn hash_pin(pin: &str) -> Result<String, DbError> {
    let salt = SaltString::generate(&mut OsRng);
    let hash = argon2id_instance()
        .hash_password(pin.as_bytes(), &salt)
        .map_err(|e| DbError::Kdf(e.to_string()))?;
    Ok(hash.to_string())
}

/// Constant-time verification of a PIN/passphrase against a stored PHC Argon2id hash.
pub fn verify_pin(pin: &str, phc_hash: &str) -> Result<bool, DbError> {
    let parsed = PasswordHash::new(phc_hash).map_err(|e| DbError::Kdf(e.to_string()))?;
    Ok(argon2id_instance()
        .verify_password(pin.as_bytes(), &parsed)
        .is_ok())
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PinConfig {
    pub primary_hash: String,
    pub duress_hash: Option<String>,
    pub vault_hash: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum PinDecision {
    Primary,
    Duress,
    HiddenVault,
    Invalid,
}

/// Evaluate a candidate PIN against primary, duress/decoy, and hidden vault hashes.
pub fn evaluate_pin(pin: &str, config: &PinConfig) -> Result<PinDecision, DbError> {
    if verify_pin(pin, &config.primary_hash)? {
        return Ok(PinDecision::Primary);
    }
    if let Some(ref duress) = config.duress_hash {
        if verify_pin(pin, duress)? {
            return Ok(PinDecision::Duress);
        }
    }
    if let Some(ref vault) = config.vault_hash {
        if verify_pin(pin, vault)? {
            return Ok(PinDecision::HiddenVault);
        }
    }
    Ok(PinDecision::Invalid)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct LockoutPolicy {
    pub free_attempts: u32,
    pub base_delay_secs: u64,
    pub max_delay_secs: u64,
    pub self_destruct_after: Option<u32>,
}

impl Default for LockoutPolicy {
    fn default() -> Self {
        Self {
            free_attempts: 3,
            base_delay_secs: 5,
            max_delay_secs: 900,
            self_destruct_after: None,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct LockoutOutcome {
    pub failed_attempts: u32,
    pub lockout_secs: u64,
    pub should_self_destruct: bool,
}

#[derive(Debug, Default, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct LockoutState {
    pub failed_attempts: u32,
}

impl LockoutState {
    pub fn record_failure(&mut self, policy: &LockoutPolicy) -> LockoutOutcome {
        self.failed_attempts = self.failed_attempts.saturating_add(1);
        let lockout_secs = if self.failed_attempts <= policy.free_attempts {
            0
        } else {
            let exp = (self.failed_attempts - policy.free_attempts - 1).min(20);
            let factor = 1u64 << exp;
            policy
                .base_delay_secs
                .saturating_mul(factor)
                .min(policy.max_delay_secs)
        };
        let should_self_destruct = policy
            .self_destruct_after
            .is_some_and(|limit| self.failed_attempts >= limit);

        LockoutOutcome {
            failed_attempts: self.failed_attempts,
            lockout_secs,
            should_self_destruct,
        }
    }

    pub fn record_success(&mut self) {
        self.failed_attempts = 0;
    }
}

/// Encrypt an arbitrary binary blob (photo, voice note, etc.) using XChaCha20-Poly1305.
pub fn encrypt_blob(key: &SecretKey, plaintext: &[u8]) -> Result<Vec<u8>, DbError> {
    let cipher = XChaCha20Poly1305::new(key.as_bytes().into());
    let mut nonce_bytes = [0u8; NONCE_LEN];
    rand::thread_rng().fill_bytes(&mut nonce_bytes);
    let nonce = XNonce::from_slice(&nonce_bytes);

    let ciphertext = cipher
        .encrypt(nonce, plaintext)
        .map_err(|e| DbError::Crypto(e.to_string()))?;

    let mut out = Vec::with_capacity(BLOB_MAGIC.len() + NONCE_LEN + ciphertext.len());
    out.extend_from_slice(BLOB_MAGIC);
    out.extend_from_slice(&nonce_bytes);
    out.extend_from_slice(&ciphertext);
    Ok(out)
}

/// Decrypt a blob produced by `encrypt_blob`.
pub fn decrypt_blob(key: &SecretKey, data: &[u8]) -> Result<Vec<u8>, DbError> {
    let header_len = BLOB_MAGIC.len() + NONCE_LEN;
    if data.len() < header_len || &data[..BLOB_MAGIC.len()] != BLOB_MAGIC {
        return Err(DbError::Crypto("invalid blob header".into()));
    }
    let nonce = XNonce::from_slice(&data[BLOB_MAGIC.len()..header_len]);
    let ciphertext = &data[header_len..];
    let cipher = XChaCha20Poly1305::new(key.as_bytes().into());

    cipher
        .decrypt(nonce, ciphertext)
        .map_err(|_| DbError::Crypto("blob decryption or authentication failed".into()))
}

/// Encrypt a backup archive with a user-supplied passphrase (Argon2id + XChaCha20-Poly1305).
pub fn encrypt_backup(passphrase: &str, plaintext: &[u8]) -> Result<Vec<u8>, DbError> {
    let mut salt = [0u8; SALT_LEN];
    let mut nonce_bytes = [0u8; NONCE_LEN];
    let mut rng = rand::thread_rng();
    rng.fill_bytes(&mut salt);
    rng.fill_bytes(&mut nonce_bytes);

    let key = derive_key(passphrase, &salt)?;
    let cipher = XChaCha20Poly1305::new(key.as_bytes().into());
    let nonce = XNonce::from_slice(&nonce_bytes);
    let ciphertext = cipher
        .encrypt(nonce, plaintext)
        .map_err(|e| DbError::Crypto(e.to_string()))?;

    let mut out = Vec::with_capacity(BACKUP_MAGIC.len() + SALT_LEN + NONCE_LEN + ciphertext.len());
    out.extend_from_slice(BACKUP_MAGIC);
    out.extend_from_slice(&salt);
    out.extend_from_slice(&nonce_bytes);
    out.extend_from_slice(&ciphertext);
    Ok(out)
}

/// Decrypt a passphrase-encrypted backup archive produced by `encrypt_backup`.
pub fn decrypt_backup(passphrase: &str, data: &[u8]) -> Result<Vec<u8>, DbError> {
    let salt_start = BACKUP_MAGIC.len();
    let nonce_start = salt_start + SALT_LEN;
    let body_start = nonce_start + NONCE_LEN;
    if data.len() < body_start || &data[..BACKUP_MAGIC.len()] != BACKUP_MAGIC {
        return Err(DbError::Crypto("invalid backup header".into()));
    }

    let salt = &data[salt_start..nonce_start];
    let nonce = XNonce::from_slice(&data[nonce_start..body_start]);
    let ciphertext = &data[body_start..];

    let key = derive_key(passphrase, salt)?;
    let cipher = XChaCha20Poly1305::new(key.as_bytes().into());
    cipher
        .decrypt(nonce, ciphertext)
        .map_err(|_| DbError::Crypto("backup decryption failed (wrong passphrase or corrupted)".into()))
}

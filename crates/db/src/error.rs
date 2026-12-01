use thiserror::Error;

#[derive(Debug, Error)]
pub enum DbError {
    #[error("sqlite error: {0}")]
    Sqlite(#[from] rusqlite::Error),

    #[error("invalid encryption key or corrupted database")]
    InvalidKey,

    #[error("SQLCipher is not active in this SQLite build")]
    CipherNotActive,

    #[error("key derivation error: {0}")]
    Kdf(String),

    #[error("encryption/decryption failed: {0}")]
    Crypto(String),

    #[error("authentication failed")]
    AuthFailed,

    #[error("invalid data: {0}")]
    InvalidData(String),
}

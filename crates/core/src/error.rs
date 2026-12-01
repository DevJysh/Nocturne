use thiserror::Error;

#[derive(Debug, Error)]
pub enum CoreError {
    #[error("database error: {0}")]
    Db(#[from] nocturne_db::DbError),

    #[error("sqlite error: {0}")]
    Sqlite(#[from] rusqlite::Error),

    #[error("serialization error: {0}")]
    Json(#[from] serde_json::Error),

    #[error("invalid mood value {0}: must be between 1 and 7")]
    InvalidMood(u8),

    #[error("invalid date or timestamp: {0}")]
    InvalidDateTime(String),

    #[error("not found: {0}")]
    NotFound(String),
}

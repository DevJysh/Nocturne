//! Nocturne encrypted storage, SQLCipher migrations, FTS5 search, and security primitives.

pub mod database;
pub mod error;
pub mod migrations;
pub mod security;

pub use database::{Database, FtsHit, FtsScope, IntruderLogEntry};
pub use error::DbError;

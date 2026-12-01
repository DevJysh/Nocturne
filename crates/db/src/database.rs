use std::path::Path;

use chrono::Utc;
use rusqlite::{params, Connection};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

use crate::error::DbError;
use crate::migrations::{current_schema_version, run_migrations};
use crate::security::{evaluate_pin, PinConfig, PinDecision, SecretKey, SecretString};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum FtsScope {
    All,
    Diary,
    Notes,
    People,
    Transcripts,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct FtsHit {
    pub source_kind: String,
    pub source_id: String,
    pub title: String,
    pub snippet: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct IntruderLogEntry {
    pub id: String,
    pub attempted_at: String,
    pub mode_attempted: String,
    pub failed_count: u32,
    pub note: Option<String>,
}

pub struct Database {
    conn: Connection,
}

impl Database {
    /// Open or create a SQLCipher-encrypted database at `path` using a 256-bit `SecretKey`.
    pub fn open_encrypted(path: &Path, key: &SecretKey) -> Result<Self, DbError> {
        let conn = Connection::open(path)?;
        Self::init_encrypted_connection(conn, key)
    }

    /// Open an in-memory database (with migrations applied) for fast isolated tests.
    pub fn open_in_memory() -> Result<Self, DbError> {
        let key = SecretKey::generate();
        let conn = Connection::open_in_memory()?;
        Self::init_encrypted_connection(conn, &key)
    }

    /// Route PIN authentication to either the primary encrypted DB or the separate decoy DB.
    pub fn open_with_pin(
        primary_path: &Path,
        decoy_path: &Path,
        pin: &str,
        config: &PinConfig,
        primary_key: &SecretKey,
        decoy_key: &SecretKey,
    ) -> Result<(PinDecision, Self), DbError> {
        let decision = evaluate_pin(pin, config)?;
        match decision {
            PinDecision::Primary | PinDecision::HiddenVault => {
                let db = Self::open_encrypted(primary_path, primary_key)?;
                Ok((decision, db))
            }
            PinDecision::Duress => {
                let db = Self::open_encrypted(decoy_path, decoy_key)?;
                Ok((decision, db))
            }
            PinDecision::Invalid => Err(DbError::AuthFailed),
        }
    }

    fn init_encrypted_connection(conn: Connection, key: &SecretKey) -> Result<Self, DbError> {
        let hex_key = key.to_hex();
        let pragma_key = SecretString::new(format!("x'{}'", hex_key.expose()));
        conn.pragma_update(None, "key", pragma_key.expose())?;

        let version: Option<String> = conn
            .query_row("PRAGMA cipher_version", [], |r| r.get(0))
            .ok();
        if version.as_deref().unwrap_or("").is_empty() {
            return Err(DbError::CipherNotActive);
        }

        // Verify the key can decrypt an existing DB (or initialize a new one).
        conn.query_row("SELECT count(*) FROM sqlite_master", [], |r| r.get::<_, i64>(0))
            .map_err(|_| DbError::InvalidKey)?;

        conn.pragma_update(None, "foreign_keys", "ON")?;
        run_migrations(&conn)?;
        Ok(Self { conn })
    }

    pub fn conn(&self) -> &Connection {
        &self.conn
    }

    pub fn cipher_version(&self) -> Result<String, DbError> {
        let v: String = self
            .conn
            .query_row("PRAGMA cipher_version", [], |r| r.get(0))?;
        Ok(v)
    }

    pub fn schema_version(&self) -> Result<i64, DbError> {
        current_schema_version(&self.conn)
    }

    /// Full-text search across diary entries, notes, people, and audio transcripts using FTS5.
    /// Excludes Hidden Vault and trashed items by default.
    pub fn search_fts(&self, query: &str, scope: FtsScope) -> Result<Vec<FtsHit>, DbError> {
        self.search_fts_with_options(query, scope, false)
    }

    /// Full-text search with explicit control over whether Hidden Vault items are included.
    /// Trashed notes are always excluded.
    pub fn search_fts_with_options(
        &self,
        query: &str,
        scope: FtsScope,
        include_vault: bool,
    ) -> Result<Vec<FtsHit>, DbError> {
        let sanitized = sanitize_fts_query(query);
        if sanitized.is_empty() {
            return Ok(Vec::new());
        }

        let include_vault_flag = i64::from(include_vault);
        let mut hits = Vec::new();
        let include = |target: FtsScope| scope == FtsScope::All || scope == target;

        if include(FtsScope::Diary) {
            let mut stmt = self.conn.prepare(
                "SELECT entry_fts.entry_id, entry_fts.title, snippet(entry_fts, 2, '[', ']', '...', 12)
                 FROM entry_fts
                 INNER JOIN entry e ON e.id = entry_fts.entry_id
                 WHERE entry_fts MATCH ?1 AND (?2 = 1 OR e.is_vault = 0)
                 ORDER BY bm25(entry_fts)",
            )?;
            let rows = stmt.query_map(params![&sanitized, include_vault_flag], |r| {
                Ok(FtsHit {
                    source_kind: "entry".into(),
                    source_id: r.get(0)?,
                    title: r.get(1)?,
                    snippet: r.get(2)?,
                })
            })?;
            for row in rows {
                hits.push(row?);
            }
        }

        if include(FtsScope::Notes) {
            let mut stmt = self.conn.prepare(
                "SELECT note_fts.note_id, note_fts.title, snippet(note_fts, 2, '[', ']', '...', 12)
                 FROM note_fts
                 INNER JOIN note n ON n.id = note_fts.note_id
                 WHERE note_fts MATCH ?1 AND n.trashed = 0 AND (?2 = 1 OR n.is_vault = 0)
                 ORDER BY bm25(note_fts)",
            )?;
            let rows = stmt.query_map(params![&sanitized, include_vault_flag], |r| {
                Ok(FtsHit {
                    source_kind: "note".into(),
                    source_id: r.get(0)?,
                    title: r.get(1)?,
                    snippet: r.get(2)?,
                })
            })?;
            for row in rows {
                hits.push(row?);
            }
        }

        if include(FtsScope::People) {
            let mut stmt = self.conn.prepare(
                "SELECT person_id, name, snippet(person_fts, 3, '[', ']', '...', 12)
                 FROM person_fts
                 WHERE person_fts MATCH ?1
                 ORDER BY rank",
            )?;
            let rows = stmt.query_map([&sanitized], |r| {
                Ok(FtsHit {
                    source_kind: "person".into(),
                    source_id: r.get(0)?,
                    title: r.get(1)?,
                    snippet: r.get(2)?,
                })
            })?;
            for row in rows {
                hits.push(row?);
            }
        }

        if include(FtsScope::Transcripts) {
            let mut stmt = self.conn.prepare(
                "SELECT transcript_fts.transcript_id, snippet(transcript_fts, 1, '[', ']', '...', 12)
                 FROM transcript_fts
                 INNER JOIN transcript t ON t.id = transcript_fts.transcript_id
                 INNER JOIN attachment a ON a.id = t.attachment_id
                 WHERE transcript_fts MATCH ?1 AND (?2 = 1 OR a.is_vault = 0)
                 ORDER BY bm25(transcript_fts)",
            )?;
            let rows = stmt.query_map(params![&sanitized, include_vault_flag], |r| {
                Ok(FtsHit {
                    source_kind: "transcript".into(),
                    source_id: r.get(0)?,
                    title: "Voice Transcript".into(),
                    snippet: r.get(1)?,
                })
            })?;
            for row in rows {
                hits.push(row?);
            }
        }

        Ok(hits)
    }

    pub fn log_intruder_attempt(
        &self,
        mode_attempted: &str,
        failed_count: u32,
        note: Option<&str>,
    ) -> Result<IntruderLogEntry, DbError> {
        let entry = IntruderLogEntry {
            id: Uuid::new_v4().to_string(),
            attempted_at: Utc::now().to_rfc3339(),
            mode_attempted: mode_attempted.to_string(),
            failed_count,
            note: note.map(str::to_string),
        };
        self.conn.execute(
            "INSERT INTO intruder_log (id, attempted_at, mode_attempted, failed_count, note)
             VALUES (?1, ?2, ?3, ?4, ?5)",
            params![
                entry.id,
                entry.attempted_at,
                entry.mode_attempted,
                entry.failed_count,
                entry.note,
            ],
        )?;
        Ok(entry)
    }

    pub fn list_intruder_logs(&self, limit: usize) -> Result<Vec<IntruderLogEntry>, DbError> {
        let mut stmt = self.conn.prepare(
            "SELECT id, attempted_at, mode_attempted, failed_count, note
             FROM intruder_log
             ORDER BY rowid DESC
             LIMIT ?1",
        )?;
        let rows = stmt.query_map([limit as i64], |r| {
            Ok(IntruderLogEntry {
                id: r.get(0)?,
                attempted_at: r.get(1)?,
                mode_attempted: r.get(2)?,
                failed_count: r.get::<_, u32>(3)?,
                note: r.get(4)?,
            })
        })?;
        rows.collect::<Result<Vec<_>, _>>().map_err(DbError::from)
    }
}

/// Quote each whitespace-separated token so punctuation (`e-mail`, `don't`, `"unclosed`)
/// never triggers an FTS5 syntax error.
fn sanitize_fts_query(raw: &str) -> String {
    raw.split_whitespace()
        .filter_map(|tok| {
            let cleaned = tok.replace('"', "\"\"");
            if cleaned.is_empty() {
                None
            } else {
                Some(format!("\"{cleaned}\""))
            }
        })
        .collect::<Vec<_>>()
        .join(" ")
}

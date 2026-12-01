use std::collections::BTreeMap;

use chrono::Utc;
use nocturne_db::Database;
use rusqlite::{params, OptionalExtension};

use crate::error::CoreError;

pub struct SettingsRepo<'a> {
    db: &'a Database,
}

impl<'a> SettingsRepo<'a> {
    pub fn new(db: &'a Database) -> Self {
        Self { db }
    }

    pub fn set(&self, key: &str, value: &str) -> Result<(), CoreError> {
        let now = Utc::now().to_rfc3339();
        self.db.conn().execute(
            "INSERT INTO settings (key, value, updated_at) VALUES (?1, ?2, ?3)
             ON CONFLICT(key) DO UPDATE SET value = excluded.value, updated_at = excluded.updated_at",
            params![key, value, now],
        )?;
        Ok(())
    }

    pub fn get(&self, key: &str) -> Result<Option<String>, CoreError> {
        self.db
            .conn()
            .query_row("SELECT value FROM settings WHERE key = ?1", [key], |r| {
                r.get(0)
            })
            .optional()
            .map_err(CoreError::from)
    }

    pub fn delete(&self, key: &str) -> Result<bool, CoreError> {
        let affected = self
            .db
            .conn()
            .execute("DELETE FROM settings WHERE key = ?1", [key])?;
        Ok(affected > 0)
    }

    pub fn list_all(&self) -> Result<BTreeMap<String, String>, CoreError> {
        let mut stmt = self
            .db
            .conn()
            .prepare("SELECT key, value FROM settings ORDER BY key ASC")?;
        let rows = stmt.query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?)))?;
        let mut map = BTreeMap::new();
        for row in rows {
            let (k, v) = row?;
            map.insert(k, v);
        }
        Ok(map)
    }
}

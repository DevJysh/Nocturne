use std::collections::HashSet;

use chrono::Utc;
use nocturne_db::Database;
use rusqlite::{params, OptionalExtension};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

use crate::error::CoreError;
use crate::tags::{load_tags, replace_tags};

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ChecklistItem {
    pub text: String,
    pub checked: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Note {
    pub id: String,
    pub title: String,
    pub body: String,
    pub folder: Option<String>,
    pub checklist: Vec<ChecklistItem>,
    pub tags: Vec<String>,
    pub pinned: bool,
    pub archived: bool,
    pub trashed: bool,
    pub is_vault: bool,
    pub created_at: String,
    pub updated_at: String,
}

#[derive(Debug, Clone)]
pub struct NoteInput {
    pub title: String,
    pub body: String,
    pub folder: Option<String>,
    pub checklist: Vec<ChecklistItem>,
    pub tags: Vec<String>,
    pub pinned: bool,
    pub is_vault: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SavedSearch {
    pub id: String,
    pub name: String,
    pub query: String,
    pub filters_json: String,
    pub created_at: String,
}

#[derive(Debug, Clone)]
pub struct SavedSearchInput {
    pub name: String,
    pub query: String,
    pub filters_json: String,
}

/// Extract unique `[[Target]]` or `[[Target|Alias]]` wiki links in order of first appearance.
pub fn parse_wiki_links(text: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut seen = HashSet::new();
    let mut rest = text;

    while let Some(start) = rest.find("[[") {
        let after = &rest[start + 2..];
        let Some(end) = after.find("]]") else {
            break;
        };
        let raw = &after[..end];
        let target = raw.split('|').next().unwrap_or("").trim();
        if !target.is_empty() && seen.insert(target.to_string()) {
            out.push(target.to_string());
        }
        rest = &after[end + 2..];
    }
    out
}

/// Extract unique `@Name` or `@"Full Name"` mentions in order of appearance, skipping email addresses.
pub fn parse_mentions(text: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut seen = HashSet::new();
    let chars: Vec<(usize, char)> = text.char_indices().collect();
    let mut i = 0;

    while i < chars.len() {
        if chars[i].1 == '@' {
            // Skip email addresses like test@example.com
            let prev_is_ident = i > 0 && {
                let prev = chars[i - 1].1;
                prev.is_alphanumeric() || prev == '_' || prev == '.'
            };
            if !prev_is_ident && i + 1 < chars.len() {
                if chars[i + 1].1 == '"' {
                    // Quoted full name: @"Elena Vance"
                    let mut j = i + 2;
                    while j < chars.len() && chars[j].1 != '"' {
                        j += 1;
                    }
                    if j < chars.len() {
                        let start_byte = chars[i + 2].0;
                        let end_byte = chars[j].0;
                        let name = text[start_byte..end_byte].trim();
                        if !name.is_empty() && seen.insert(name.to_string()) {
                            out.push(name.to_string());
                        }
                        i = j + 1;
                        continue;
                    }
                } else if chars[i + 1].1.is_alphabetic() {
                    let start_byte = chars[i + 1].0;
                    let mut j = i + 1;
                    while j < chars.len()
                        && (chars[j].1.is_alphanumeric() || chars[j].1 == '_' || chars[j].1 == '-')
                    {
                        j += 1;
                    }
                    let end_byte = if j < chars.len() {
                        chars[j].0
                    } else {
                        text.len()
                    };
                    let name = text[start_byte..end_byte].trim();
                    if !name.is_empty() && seen.insert(name.to_string()) {
                        out.push(name.to_string());
                    }
                    i = j;
                    continue;
                }
            }
        }
        i += 1;
    }
    out
}

pub struct NoteRepo<'a> {
    db: &'a Database,
}

impl<'a> NoteRepo<'a> {
    pub fn new(db: &'a Database) -> Self {
        Self { db }
    }

    pub fn create(&self, input: NoteInput) -> Result<Note, CoreError> {
        let id = Uuid::new_v4().to_string();
        let now = Utc::now().to_rfc3339();
        let checklist_json = serde_json::to_string(&input.checklist)?;

        self.db.conn().execute(
            "INSERT INTO note (id, title, body, folder, checklist_json, pinned, archived, trashed, is_vault, created_at, updated_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, 0, 0, ?7, ?8, ?9)",
            params![
                id,
                input.title,
                input.body,
                input.folder,
                checklist_json,
                i64::from(input.pinned),
                i64::from(input.is_vault),
                now,
                now,
            ],
        )?;

        replace_tags(self.db.conn(), "note", &id, &input.tags)?;
        let tags = load_tags(self.db.conn(), "note", &id)?;

        Ok(Note {
            id,
            title: input.title,
            body: input.body,
            folder: input.folder,
            checklist: input.checklist,
            tags,
            pinned: input.pinned,
            archived: false,
            trashed: false,
            is_vault: input.is_vault,
            created_at: now.clone(),
            updated_at: now,
        })
    }

    pub fn get(&self, id: &str) -> Result<Option<Note>, CoreError> {
        let raw = self
            .db
            .conn()
            .query_row(
                "SELECT id, title, body, folder, checklist_json, pinned, archived, trashed, is_vault, created_at, updated_at
                 FROM note WHERE id = ?1",
                [id],
                |r| self.row_to_raw(r),
            )
            .optional()?;
        match raw {
            Some(r) => Ok(Some(self.hydrate(r)?)),
            None => Ok(None),
        }
    }

    pub fn set_pinned(&self, id: &str, pinned: bool) -> Result<(), CoreError> {
        self.db.conn().execute(
            "UPDATE note SET pinned = ?2, updated_at = ?3 WHERE id = ?1",
            params![id, i64::from(pinned), Utc::now().to_rfc3339()],
        )?;
        Ok(())
    }

    pub fn set_archived(&self, id: &str, archived: bool) -> Result<(), CoreError> {
        self.db.conn().execute(
            "UPDATE note SET archived = ?2, updated_at = ?3 WHERE id = ?1",
            params![id, i64::from(archived), Utc::now().to_rfc3339()],
        )?;
        Ok(())
    }

    pub fn set_trashed(&self, id: &str, trashed: bool) -> Result<(), CoreError> {
        self.db.conn().execute(
            "UPDATE note SET trashed = ?2, updated_at = ?3 WHERE id = ?1",
            params![id, i64::from(trashed), Utc::now().to_rfc3339()],
        )?;
        Ok(())
    }

    pub fn list_active(&self, folder: Option<&str>) -> Result<Vec<Note>, CoreError> {
        let mut raws = Vec::new();
        if let Some(f) = folder {
            let mut stmt = self.db.conn().prepare(
                "SELECT id, title, body, folder, checklist_json, pinned, archived, trashed, is_vault, created_at, updated_at
                 FROM note WHERE archived = 0 AND trashed = 0 AND is_vault = 0 AND folder = ?1
                 ORDER BY pinned DESC, updated_at DESC",
            )?;
            for row in stmt.query_map([f], |r| self.row_to_raw(r))? {
                raws.push(row?);
            }
        } else {
            let mut stmt = self.db.conn().prepare(
                "SELECT id, title, body, folder, checklist_json, pinned, archived, trashed, is_vault, created_at, updated_at
                 FROM note WHERE archived = 0 AND trashed = 0 AND is_vault = 0
                 ORDER BY pinned DESC, updated_at DESC",
            )?;
            for row in stmt.query_map([], |r| self.row_to_raw(r))? {
                raws.push(row?);
            }
        }
        raws.into_iter().map(|r| self.hydrate(r)).collect()
    }

    pub fn save_search(&self, input: SavedSearchInput) -> Result<SavedSearch, CoreError> {
        let item = SavedSearch {
            id: Uuid::new_v4().to_string(),
            name: input.name,
            query: input.query,
            filters_json: input.filters_json,
            created_at: Utc::now().to_rfc3339(),
        };
        self.db.conn().execute(
            "INSERT INTO saved_search (id, name, query, filters_json, created_at)
             VALUES (?1, ?2, ?3, ?4, ?5)",
            params![item.id, item.name, item.query, item.filters_json, item.created_at],
        )?;
        Ok(item)
    }

    pub fn list_saved_searches(&self) -> Result<Vec<SavedSearch>, CoreError> {
        let mut stmt = self.db.conn().prepare(
            "SELECT id, name, query, filters_json, created_at FROM saved_search ORDER BY created_at DESC",
        )?;
        let rows = stmt.query_map([], |r| {
            Ok(SavedSearch {
                id: r.get(0)?,
                name: r.get(1)?,
                query: r.get(2)?,
                filters_json: r.get(3)?,
                created_at: r.get(4)?,
            })
        })?;
        rows.collect::<Result<Vec<_>, _>>().map_err(CoreError::from)
    }

    fn row_to_raw(&self, r: &rusqlite::Row<'_>) -> rusqlite::Result<RawNote> {
        Ok(RawNote {
            id: r.get(0)?,
            title: r.get(1)?,
            body: r.get(2)?,
            folder: r.get(3)?,
            checklist_json: r.get(4)?,
            pinned: r.get::<_, i64>(5)? != 0,
            archived: r.get::<_, i64>(6)? != 0,
            trashed: r.get::<_, i64>(7)? != 0,
            is_vault: r.get::<_, i64>(8)? != 0,
            created_at: r.get(9)?,
            updated_at: r.get(10)?,
        })
    }

    fn hydrate(&self, raw: RawNote) -> Result<Note, CoreError> {
        let checklist: Vec<ChecklistItem> = serde_json::from_str(&raw.checklist_json)?;
        let tags = load_tags(self.db.conn(), "note", &raw.id)?;
        Ok(Note {
            id: raw.id,
            title: raw.title,
            body: raw.body,
            folder: raw.folder,
            checklist,
            tags,
            pinned: raw.pinned,
            archived: raw.archived,
            trashed: raw.trashed,
            is_vault: raw.is_vault,
            created_at: raw.created_at,
            updated_at: raw.updated_at,
        })
    }
}

struct RawNote {
    id: String,
    title: String,
    body: String,
    folder: Option<String>,
    checklist_json: String,
    pinned: bool,
    archived: bool,
    trashed: bool,
    is_vault: bool,
    created_at: String,
    updated_at: String,
}

use chrono::Utc;
use rusqlite::Connection;

use crate::error::DbError;

struct Migration {
    version: i64,
    name: &'static str,
    sql: &'static str,
}

const MIGRATIONS: &[Migration] = &[Migration {
    version: 1,
    name: "initial_schema_and_fts5",
    sql: r#"
CREATE TABLE IF NOT EXISTS entry (
    id TEXT PRIMARY KEY NOT NULL,
    title TEXT NOT NULL,
    body TEXT NOT NULL,
    mood INTEGER NOT NULL CHECK (mood BETWEEN 1 AND 7),
    weather TEXT,
    template TEXT,
    pinned INTEGER NOT NULL DEFAULT 0,
    favorite INTEGER NOT NULL DEFAULT 0,
    is_vault INTEGER NOT NULL DEFAULT 0,
    entry_date TEXT NOT NULL,
    created_at TEXT NOT NULL,
    updated_at TEXT NOT NULL
);
CREATE INDEX IF NOT EXISTS idx_entry_date ON entry(entry_date);

CREATE TABLE IF NOT EXISTS note (
    id TEXT PRIMARY KEY NOT NULL,
    title TEXT NOT NULL,
    body TEXT NOT NULL,
    folder TEXT,
    checklist_json TEXT NOT NULL DEFAULT '[]',
    pinned INTEGER NOT NULL DEFAULT 0,
    archived INTEGER NOT NULL DEFAULT 0,
    trashed INTEGER NOT NULL DEFAULT 0,
    is_vault INTEGER NOT NULL DEFAULT 0,
    created_at TEXT NOT NULL,
    updated_at TEXT NOT NULL
);
CREATE INDEX IF NOT EXISTS idx_note_folder ON note(folder);

CREATE TABLE IF NOT EXISTS person (
    id TEXT PRIMARY KEY NOT NULL,
    name TEXT NOT NULL,
    nicknames_json TEXT NOT NULL DEFAULT '[]',
    phones_json TEXT NOT NULL DEFAULT '[]',
    emails_json TEXT NOT NULL DEFAULT '[]',
    birthday TEXT,
    relationship TEXT,
    address TEXT,
    social_links_json TEXT NOT NULL DEFAULT '[]',
    how_we_met TEXT,
    facts TEXT,
    likes_json TEXT NOT NULL DEFAULT '[]',
    dislikes_json TEXT NOT NULL DEFAULT '[]',
    gift_ideas_json TEXT NOT NULL DEFAULT '[]',
    private_notes TEXT,
    circle TEXT NOT NULL DEFAULT 'friends',
    nudge_interval_days INTEGER,
    photo_attachment_id TEXT,
    created_at TEXT NOT NULL,
    updated_at TEXT NOT NULL
);

CREATE TABLE IF NOT EXISTS person_field (
    id TEXT PRIMARY KEY NOT NULL,
    person_id TEXT NOT NULL REFERENCES person(id) ON DELETE CASCADE,
    field_key TEXT NOT NULL,
    field_value TEXT NOT NULL,
    sort_order INTEGER NOT NULL DEFAULT 0
);
CREATE INDEX IF NOT EXISTS idx_person_field_person ON person_field(person_id);

CREATE TABLE IF NOT EXISTS interaction (
    id TEXT PRIMARY KEY NOT NULL,
    person_id TEXT NOT NULL REFERENCES person(id) ON DELETE CASCADE,
    kind TEXT NOT NULL,
    notes TEXT,
    occurred_at TEXT NOT NULL,
    created_at TEXT NOT NULL
);
CREATE INDEX IF NOT EXISTS idx_interaction_person_time ON interaction(person_id, occurred_at DESC);

CREATE TABLE IF NOT EXISTS mention (
    id TEXT PRIMARY KEY NOT NULL,
    source_kind TEXT NOT NULL,
    source_id TEXT NOT NULL,
    person_id TEXT NOT NULL REFERENCES person(id) ON DELETE CASCADE,
    created_at TEXT NOT NULL
);
CREATE INDEX IF NOT EXISTS idx_mention_person ON mention(person_id);
CREATE INDEX IF NOT EXISTS idx_mention_source ON mention(source_kind, source_id);

CREATE TABLE IF NOT EXISTS group_tbl (
    id TEXT PRIMARY KEY NOT NULL,
    name TEXT NOT NULL,
    color TEXT NOT NULL,
    emblem TEXT NOT NULL,
    created_at TEXT NOT NULL
);

CREATE TABLE IF NOT EXISTS membership (
    group_id TEXT NOT NULL REFERENCES group_tbl(id) ON DELETE CASCADE,
    person_id TEXT NOT NULL REFERENCES person(id) ON DELETE CASCADE,
    PRIMARY KEY (group_id, person_id)
);

CREATE TABLE IF NOT EXISTS relationship (
    id TEXT PRIMARY KEY NOT NULL,
    person_a_id TEXT NOT NULL REFERENCES person(id) ON DELETE CASCADE,
    person_b_id TEXT NOT NULL REFERENCES person(id) ON DELETE CASCADE,
    kind TEXT NOT NULL,
    weight REAL NOT NULL DEFAULT 1.0,
    notes TEXT,
    created_at TEXT NOT NULL
);

CREATE TABLE IF NOT EXISTS event (
    id TEXT PRIMARY KEY NOT NULL,
    person_id TEXT REFERENCES person(id) ON DELETE SET NULL,
    title TEXT NOT NULL,
    kind TEXT NOT NULL,
    event_date TEXT NOT NULL,
    recurring INTEGER NOT NULL DEFAULT 1,
    milestone_start_year INTEGER,
    notify_7d INTEGER NOT NULL DEFAULT 1,
    notify_1d INTEGER NOT NULL DEFAULT 1,
    notify_day_of INTEGER NOT NULL DEFAULT 1,
    notes TEXT,
    created_at TEXT NOT NULL
);

CREATE TABLE IF NOT EXISTS attachment (
    id TEXT PRIMARY KEY NOT NULL,
    owner_kind TEXT NOT NULL,
    owner_id TEXT NOT NULL,
    kind TEXT NOT NULL CHECK (kind IN ('photo', 'audio')),
    file_path TEXT NOT NULL,
    caption TEXT,
    mime_type TEXT NOT NULL DEFAULT 'application/octet-stream',
    exif_stripped INTEGER NOT NULL DEFAULT 1,
    face_blurred INTEGER NOT NULL DEFAULT 0,
    duration_secs REAL,
    sealed_until TEXT,
    is_vault INTEGER NOT NULL DEFAULT 0,
    created_at TEXT NOT NULL
);
CREATE INDEX IF NOT EXISTS idx_attachment_owner ON attachment(owner_kind, owner_id);

CREATE TABLE IF NOT EXISTS transcript (
    id TEXT PRIMARY KEY NOT NULL,
    attachment_id TEXT NOT NULL REFERENCES attachment(id) ON DELETE CASCADE,
    text TEXT NOT NULL,
    language TEXT,
    created_at TEXT NOT NULL
);

CREATE TABLE IF NOT EXISTS tag (
    id TEXT PRIMARY KEY NOT NULL,
    name TEXT NOT NULL UNIQUE,
    color TEXT
);

CREATE TABLE IF NOT EXISTS tagging (
    tag_id TEXT NOT NULL REFERENCES tag(id) ON DELETE CASCADE,
    target_kind TEXT NOT NULL,
    target_id TEXT NOT NULL,
    PRIMARY KEY (tag_id, target_kind, target_id)
);
CREATE INDEX IF NOT EXISTS idx_tagging_target ON tagging(target_kind, target_id);

CREATE TABLE IF NOT EXISTS reminder (
    id TEXT PRIMARY KEY NOT NULL,
    title TEXT NOT NULL,
    kind TEXT NOT NULL,
    due_at TEXT NOT NULL,
    target_kind TEXT,
    target_id TEXT,
    hide_content INTEGER NOT NULL DEFAULT 1,
    completed INTEGER NOT NULL DEFAULT 0,
    created_at TEXT NOT NULL
);

CREATE TABLE IF NOT EXISTS reading (
    id TEXT PRIMARY KEY NOT NULL,
    spread TEXT NOT NULL,
    cards_json TEXT NOT NULL,
    person_id TEXT REFERENCES person(id) ON DELETE SET NULL,
    notes TEXT,
    rang_true INTEGER,
    audio_attachment_id TEXT REFERENCES attachment(id) ON DELETE SET NULL,
    created_at TEXT NOT NULL
);

CREATE TABLE IF NOT EXISTS tarot_progress (
    card_id TEXT PRIMARY KEY NOT NULL,
    met_at TEXT NOT NULL,
    times_drawn INTEGER NOT NULL DEFAULT 1,
    favorite INTEGER NOT NULL DEFAULT 0,
    quiz_correct INTEGER NOT NULL DEFAULT 0,
    quiz_attempts INTEGER NOT NULL DEFAULT 0
);

CREATE TABLE IF NOT EXISTS settings (
    key TEXT PRIMARY KEY NOT NULL,
    value TEXT NOT NULL,
    updated_at TEXT NOT NULL
);

CREATE TABLE IF NOT EXISTS intruder_log (
    id TEXT PRIMARY KEY NOT NULL,
    attempted_at TEXT NOT NULL,
    mode_attempted TEXT NOT NULL,
    failed_count INTEGER NOT NULL,
    note TEXT
);

CREATE TABLE IF NOT EXISTS saved_search (
    id TEXT PRIMARY KEY NOT NULL,
    name TEXT NOT NULL,
    query TEXT NOT NULL,
    filters_json TEXT NOT NULL DEFAULT '{}',
    created_at TEXT NOT NULL
);

-- FTS5 virtual tables for fast offline full-text search
CREATE VIRTUAL TABLE IF NOT EXISTS entry_fts USING fts5(
    entry_id UNINDEXED,
    title,
    body
);

CREATE VIRTUAL TABLE IF NOT EXISTS note_fts USING fts5(
    note_id UNINDEXED,
    title,
    body,
    folder
);

CREATE VIRTUAL TABLE IF NOT EXISTS person_fts USING fts5(
    person_id UNINDEXED,
    name,
    nicknames,
    facts,
    how_we_met
);

CREATE VIRTUAL TABLE IF NOT EXISTS transcript_fts USING fts5(
    transcript_id UNINDEXED,
    text
);

-- Keep FTS5 tables automatically synchronized via triggers
CREATE TRIGGER IF NOT EXISTS trg_entry_ai AFTER INSERT ON entry BEGIN
    INSERT INTO entry_fts(entry_id, title, body) VALUES (new.id, new.title, new.body);
END;
CREATE TRIGGER IF NOT EXISTS trg_entry_au AFTER UPDATE ON entry BEGIN
    DELETE FROM entry_fts WHERE entry_id = old.id;
    INSERT INTO entry_fts(entry_id, title, body) VALUES (new.id, new.title, new.body);
END;
CREATE TRIGGER IF NOT EXISTS trg_entry_ad AFTER DELETE ON entry BEGIN
    DELETE FROM entry_fts WHERE entry_id = old.id;
END;

CREATE TRIGGER IF NOT EXISTS trg_note_ai AFTER INSERT ON note BEGIN
    INSERT INTO note_fts(note_id, title, body, folder)
    VALUES (new.id, new.title, new.body, COALESCE(new.folder, ''));
END;
CREATE TRIGGER IF NOT EXISTS trg_note_au AFTER UPDATE ON note BEGIN
    DELETE FROM note_fts WHERE note_id = old.id;
    INSERT INTO note_fts(note_id, title, body, folder)
    VALUES (new.id, new.title, new.body, COALESCE(new.folder, ''));
END;
CREATE TRIGGER IF NOT EXISTS trg_note_ad AFTER DELETE ON note BEGIN
    DELETE FROM note_fts WHERE note_id = old.id;
END;

CREATE TRIGGER IF NOT EXISTS trg_person_ai AFTER INSERT ON person BEGIN
    INSERT INTO person_fts(person_id, name, nicknames, facts, how_we_met)
    VALUES (new.id, new.name, new.nicknames_json, COALESCE(new.facts, ''), COALESCE(new.how_we_met, ''));
END;
CREATE TRIGGER IF NOT EXISTS trg_person_au AFTER UPDATE ON person BEGIN
    DELETE FROM person_fts WHERE person_id = old.id;
    INSERT INTO person_fts(person_id, name, nicknames, facts, how_we_met)
    VALUES (new.id, new.name, new.nicknames_json, COALESCE(new.facts, ''), COALESCE(new.how_we_met, ''));
END;
CREATE TRIGGER IF NOT EXISTS trg_person_ad AFTER DELETE ON person BEGIN
    DELETE FROM person_fts WHERE person_id = old.id;
END;

CREATE TRIGGER IF NOT EXISTS trg_transcript_ai AFTER INSERT ON transcript BEGIN
    INSERT INTO transcript_fts(transcript_id, text) VALUES (new.id, new.text);
END;
CREATE TRIGGER IF NOT EXISTS trg_transcript_au AFTER UPDATE ON transcript BEGIN
    DELETE FROM transcript_fts WHERE transcript_id = old.id;
    INSERT INTO transcript_fts(transcript_id, text) VALUES (new.id, new.text);
END;
CREATE TRIGGER IF NOT EXISTS trg_transcript_ad AFTER DELETE ON transcript BEGIN
    DELETE FROM transcript_fts WHERE transcript_id = old.id;
END;
"#,
}];

pub fn run_migrations(conn: &Connection) -> Result<(), DbError> {
    conn.execute_batch(
        "CREATE TABLE IF NOT EXISTS schema_migrations (
            version INTEGER PRIMARY KEY NOT NULL,
            name TEXT NOT NULL,
            applied_at TEXT NOT NULL
        );",
    )?;

    let current: i64 = conn.query_row(
        "SELECT COALESCE(MAX(version), 0) FROM schema_migrations",
        [],
        |r| r.get(0),
    )?;

    for m in MIGRATIONS {
        if m.version > current {
            let tx = conn.unchecked_transaction()?;
            tx.execute_batch(m.sql)?;
            tx.execute(
                "INSERT INTO schema_migrations (version, name, applied_at) VALUES (?1, ?2, ?3)",
                (m.version, m.name, Utc::now().to_rfc3339()),
            )?;
            tx.commit()?;
        }
    }
    Ok(())
}

pub fn current_schema_version(conn: &Connection) -> Result<i64, DbError> {
    let v: i64 = conn.query_row(
        "SELECT COALESCE(MAX(version), 0) FROM schema_migrations",
        [],
        |r| r.get(0),
    )?;
    Ok(v)
}

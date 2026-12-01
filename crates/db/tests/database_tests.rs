use std::path::PathBuf;
use nocturne_db::security::{hash_pin, PinConfig, PinDecision, SecretKey};
use nocturne_db::{Database, FtsScope};
use uuid::Uuid;

struct TempDb {
    path: PathBuf,
}

impl TempDb {
    fn new(label: &str) -> Self {
        let path = std::env::temp_dir().join(format!("nocturne_{label}_{}.db", Uuid::new_v4()));
        Self { path }
    }
}

impl Drop for TempDb {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.path);
        let _ = std::fs::remove_file(format!("{}-wal", self.path.display()));
        let _ = std::fs::remove_file(format!("{}-shm", self.path.display()));
    }
}

#[test]
fn sqlcipher_encrypts_file_at_rest_and_rejects_wrong_key() {
    let tmp = TempDb::new("cipher");
    let key = SecretKey::generate();
    let secret_phrase = "SUPER_SECRET_PEACOCK_DIARY_ENTRY_98765";

    {
        let db = Database::open_encrypted(&tmp.path, &key).expect("open encrypted");
        assert!(!db.cipher_version().expect("cipher version").is_empty());
        db.conn()
            .execute(
                "INSERT INTO settings (key, value, updated_at) VALUES (?1, ?2, ?3)",
                ("test_secret", secret_phrase, "2026-11-29T00:00:00Z"),
            )
            .expect("insert secret");
    }

    // Raw file must NOT be plaintext SQLite and must NOT contain our secret string
    let raw = std::fs::read(&tmp.path).expect("read raw db bytes");
    assert!(!raw.starts_with(b"SQLite format 3\0"), "database must be encrypted by SQLCipher");
    assert!(
        !raw.windows(secret_phrase.len()).any(|w| w == secret_phrase.as_bytes()),
        "plaintext secret must not appear on disk"
    );

    // Wrong key must fail
    let wrong_key = SecretKey::generate();
    assert!(Database::open_encrypted(&tmp.path, &wrong_key).is_err());

    // Correct key succeeds and reads back data
    let db = Database::open_encrypted(&tmp.path, &key).expect("reopen with right key");
    let val: String = db
        .conn()
        .query_row("SELECT value FROM settings WHERE key = 'test_secret'", [], |r| r.get(0))
        .expect("query secret");
    assert_eq!(val, secret_phrase);
}

#[test]
fn migrations_create_all_required_tables_and_are_idempotent() {
    let tmp = TempDb::new("migrations");
    let key = SecretKey::generate();

    let db = Database::open_encrypted(&tmp.path, &key).expect("open");
    let expected_tables = [
        "entry",
        "note",
        "person",
        "person_field",
        "interaction",
        "mention",
        "group_tbl",
        "membership",
        "relationship",
        "event",
        "attachment",
        "transcript",
        "tag",
        "tagging",
        "reminder",
        "reading",
        "tarot_progress",
        "settings",
        "intruder_log",
        "saved_search",
        "schema_migrations",
    ];

    for table in expected_tables {
        let count: i64 = db
            .conn()
            .query_row(
                "SELECT count(*) FROM sqlite_master WHERE type='table' AND name=?1",
                [table],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(count, 1, "missing table: {table}");
    }

    let v1 = db.schema_version().expect("version");
    assert!(v1 >= 1);
    drop(db);

    // Reopening runs migrations idempotently
    let db2 = Database::open_encrypted(&tmp.path, &key).expect("reopen");
    assert_eq!(db2.schema_version().expect("version 2"), v1);
}

#[test]
fn fts5_searches_diary_notes_people_and_transcripts() {
    let db = Database::open_in_memory().expect("in memory");
    let now = "2026-11-29T10:00:00Z";

    db.conn()
        .execute(
            "INSERT INTO entry (id, title, body, mood, entry_date, created_at, updated_at)
             VALUES ('e1', 'Moonlit Walk', 'Saw a sapphire peacock by the lake', 6, '2026-11-29', ?1, ?1)",
            [now],
        )
        .unwrap();
    db.conn()
        .execute(
            "INSERT INTO note (id, title, body, folder, created_at, updated_at)
             VALUES ('n1', 'Book List', 'Sapphire skies and quiet libraries', 'Reading', ?1, ?1)",
            [now],
        )
        .unwrap();
    db.conn()
        .execute(
            "INSERT INTO person (id, name, facts, created_at, updated_at)
             VALUES ('p1', 'Elena Vance', 'Loves sapphire tea cups', ?1, ?1)",
            [now],
        )
        .unwrap();
    db.conn()
        .execute(
            "INSERT INTO attachment (id, owner_kind, owner_id, kind, file_path, created_at)
             VALUES ('a1', 'entry', 'e1', 'audio', '/vault/a1.ogg.enc', ?1)",
            [now],
        )
        .unwrap();
    db.conn()
        .execute(
            "INSERT INTO transcript (id, attachment_id, text, created_at)
             VALUES ('t1', 'a1', 'Voice memo about sapphire rain', ?1)",
            [now],
        )
        .unwrap();

    let all_hits = db.search_fts("sapphire", FtsScope::All).expect("fts all");
    assert_eq!(all_hits.len(), 4);

    let diary_hits = db.search_fts("peacock", FtsScope::Diary).expect("fts diary");
    assert_eq!(diary_hits.len(), 1);
    assert_eq!(diary_hits[0].source_id, "e1");

    let people_hits = db.search_fts("Elena", FtsScope::People).expect("fts people");
    assert_eq!(people_hits.len(), 1);
    assert_eq!(people_hits[0].source_id, "p1");
}

#[test]
fn duress_pin_opens_separate_decoy_database() {
    let primary_tmp = TempDb::new("primary");
    let decoy_tmp = TempDb::new("decoy");
    let primary_key = SecretKey::generate();
    let decoy_key = SecretKey::generate();

    let cfg = PinConfig {
        primary_hash: hash_pin("123456").unwrap(),
        duress_hash: Some(hash_pin("654321").unwrap()),
        vault_hash: None,
    };

    // Seed primary with real secret
    {
        let (decision, db) = Database::open_with_pin(
            &primary_tmp.path,
            &decoy_tmp.path,
            "123456",
            &cfg,
            &primary_key,
            &decoy_key,
        )
        .expect("open primary");
        assert_eq!(decision, PinDecision::Primary);
        db.conn()
            .execute(
                "INSERT INTO settings (key, value, updated_at) VALUES ('owner', 'real', '2026-11-29T00:00:00Z')",
                [],
            )
            .unwrap();
    }

    // Duress PIN opens decoy DB, which does NOT contain primary's data
    let (decision, decoy_db) = Database::open_with_pin(
        &primary_tmp.path,
        &decoy_tmp.path,
        "654321",
        &cfg,
        &primary_key,
        &decoy_key,
    )
    .expect("open decoy");
    assert_eq!(decision, PinDecision::Duress);
    let count: i64 = decoy_db
        .conn()
        .query_row("SELECT count(*) FROM settings WHERE key = 'owner'", [], |r| r.get(0))
        .unwrap();
    assert_eq!(count, 0, "decoy DB must be completely isolated from primary DB");
}

#[test]
fn intruder_log_records_and_lists_failed_attempts() {
    let db = Database::open_in_memory().expect("in memory");
    db.log_intruder_attempt("pin", 1, Some("wrong primary pin")).unwrap();
    db.log_intruder_attempt("vault", 2, Some("wrong vault pin")).unwrap();

    let logs = db.list_intruder_logs(10).unwrap();
    assert_eq!(logs.len(), 2);
    assert_eq!(logs[0].mode_attempted, "vault");
    assert_eq!(logs[0].failed_count, 2);
    assert_eq!(logs[1].mode_attempted, "pin");
}

#[test]
fn fts5_excludes_vault_and_trashed_items_by_default() {
    let db = Database::open_in_memory().expect("in memory");
    let now = "2026-11-29T10:00:00Z";

    // Normal diary entry
    db.conn()
        .execute(
            "INSERT INTO entry (id, title, body, mood, is_vault, entry_date, created_at, updated_at)
             VALUES ('e_pub', 'Public Walk', 'obsidian mirror', 5, 0, '2026-11-29', ?1, ?1)",
            [now],
        )
        .unwrap();
    // Vault diary entry
    db.conn()
        .execute(
            "INSERT INTO entry (id, title, body, mood, is_vault, entry_date, created_at, updated_at)
             VALUES ('e_vault', 'Secret Vault Entry', 'obsidian vault secret', 3, 1, '2026-11-29', ?1, ?1)",
            [now],
        )
        .unwrap();
    // Vault note and trashed note
    db.conn()
        .execute(
            "INSERT INTO note (id, title, body, is_vault, trashed, created_at, updated_at)
             VALUES ('n_vault', 'Vault Note', 'obsidian note secret', 1, 0, ?1, ?1)",
            [now],
        )
        .unwrap();
    db.conn()
        .execute(
            "INSERT INTO note (id, title, body, is_vault, trashed, created_at, updated_at)
             VALUES ('n_trash', 'Trashed Note', 'obsidian trashed note', 0, 1, ?1, ?1)",
            [now],
        )
        .unwrap();
    // Vault voice transcript
    db.conn()
        .execute(
            "INSERT INTO attachment (id, owner_kind, owner_id, kind, file_path, is_vault, created_at)
             VALUES ('a_vault', 'entry', 'e_vault', 'audio', '/vault/v.ogg.enc', 1, ?1)",
            [now],
        )
        .unwrap();
    db.conn()
        .execute(
            "INSERT INTO transcript (id, attachment_id, text, created_at)
             VALUES ('t_vault', 'a_vault', 'obsidian secret voice', ?1)",
            [now],
        )
        .unwrap();

    // Default global search must only return the public entry
    let default_hits = db.search_fts("obsidian", FtsScope::All).unwrap();
    assert_eq!(default_hits.len(), 1);
    assert_eq!(default_hits[0].source_id, "e_pub");

    // Opt-in vault search returns public + vault items, still excluding trashed notes
    let vault_hits = db.search_fts_with_options("obsidian", FtsScope::All, true).unwrap();
    let ids: Vec<&str> = vault_hits.iter().map(|h| h.source_id.as_str()).collect();
    assert!(ids.contains(&"e_pub"));
    assert!(ids.contains(&"e_vault"));
    assert!(ids.contains(&"n_vault"));
    assert!(ids.contains(&"t_vault"));
    assert!(!ids.contains(&"n_trash"));
}

#[test]
fn fts5_handles_punctuation_and_unclosed_quotes_safely() {
    let db = Database::open_in_memory().expect("in memory");
    let now = "2026-11-29T10:00:00Z";

    db.conn()
        .execute(
            "INSERT INTO note (id, title, body, created_at, updated_at)
             VALUES ('n1', 'Draft', 'don''t forget the e-mail address', ?1, ?1)",
            [now],
        )
        .unwrap();

    // None of these should fail with fts5 syntax error
    let h1 = db.search_fts("e-mail", FtsScope::Notes).expect("hyphenated query");
    assert_eq!(h1.len(), 1);
    let h2 = db.search_fts("don't", FtsScope::Notes).expect("apostrophe query");
    assert_eq!(h2.len(), 1);
    let h3 = db.search_fts("\"unclosed", FtsScope::Notes).expect("unclosed quote query");
    assert!(h3.is_empty());
}

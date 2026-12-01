use rusqlite::{params, Connection};
use uuid::Uuid;

use crate::error::CoreError;

pub(crate) fn replace_tags(
    conn: &Connection,
    target_kind: &str,
    target_id: &str,
    tags: &[String],
) -> Result<(), CoreError> {
    conn.execute(
        "DELETE FROM tagging WHERE target_kind = ?1 AND target_id = ?2",
        params![target_kind, target_id],
    )?;

    for raw in tags {
        let name = raw.trim().to_lowercase();
        if name.is_empty() {
            continue;
        }
        let tag_id: String = match conn.query_row(
            "SELECT id FROM tag WHERE name = ?1",
            [&name],
            |r| r.get(0),
        ) {
            Ok(id) => id,
            Err(rusqlite::Error::QueryReturnedNoRows) => {
                let id = Uuid::new_v4().to_string();
                conn.execute(
                    "INSERT INTO tag (id, name) VALUES (?1, ?2)",
                    params![id, name],
                )?;
                id
            }
            Err(e) => return Err(e.into()),
        };

        conn.execute(
            "INSERT OR IGNORE INTO tagging (tag_id, target_kind, target_id) VALUES (?1, ?2, ?3)",
            params![tag_id, target_kind, target_id],
        )?;
    }
    Ok(())
}

pub(crate) fn load_tags(
    conn: &Connection,
    target_kind: &str,
    target_id: &str,
) -> Result<Vec<String>, CoreError> {
    let mut stmt = conn.prepare(
        "SELECT t.name FROM tag t
         INNER JOIN tagging tg ON tg.tag_id = t.id
         WHERE tg.target_kind = ?1 AND tg.target_id = ?2
         ORDER BY t.name ASC",
    )?;
    let rows = stmt.query_map(params![target_kind, target_id], |r| r.get(0))?;
    rows.collect::<Result<Vec<_>, _>>().map_err(CoreError::from)
}

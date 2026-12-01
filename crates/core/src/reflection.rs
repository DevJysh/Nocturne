use std::collections::BTreeSet;

use chrono::NaiveDate;
use nocturne_db::Database;
use rusqlite::params;
use serde::{Deserialize, Serialize};

use crate::error::CoreError;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct WeeklyReflection {
    pub start_date: NaiveDate,
    pub end_date: NaiveDate,
    pub entry_count: usize,
    pub average_mood: Option<f64>,
    pub tarot_cards_drawn: Vec<String>,
    pub people_connected: Vec<String>,
}

/// Compute a local weekly reflection report combining mood, tarot readings, and people connections.
pub fn weekly_reflection(
    db: &Database,
    start_date: NaiveDate,
    end_date: NaiveDate,
) -> Result<WeeklyReflection, CoreError> {
    let start_s = start_date.format("%Y-%m-%d").to_string();
    let end_s = end_date.format("%Y-%m-%d").to_string();

    // 1. Diary entries & moods (excluding hidden vault)
    let mut entry_stmt = db.conn().prepare(
        "SELECT id, mood FROM entry
         WHERE is_vault = 0 AND entry_date >= ?1 AND entry_date <= ?2",
    )?;
    let entries: Vec<(String, i64)> = entry_stmt
        .query_map(params![start_s, end_s], |r| Ok((r.get(0)?, r.get(1)?)))?
        .collect::<Result<Vec<_>, _>>()?;

    let entry_count = entries.len();
    let average_mood = if entry_count == 0 {
        None
    } else {
        let sum: i64 = entries.iter().map(|(_, m)| *m).sum();
        Some(sum as f64 / entry_count as f64)
    };

    // 2. Tarot cards drawn in the date window
    let start_ts = format!("{start_s}T00:00:00");
    let end_ts = format!("{end_s}T23:59:59.999999999Z");
    let mut reading_stmt = db.conn().prepare(
        "SELECT cards_json FROM reading WHERE created_at >= ?1 AND created_at <= ?2",
    )?;
    let card_jsons: Vec<String> = reading_stmt
        .query_map(params![start_ts, end_ts], |r| r.get(0))?
        .collect::<Result<Vec<_>, _>>()?;

    let mut cards_set = BTreeSet::new();
    for raw in card_jsons {
        let cards: Vec<String> = serde_json::from_str(&raw)?;
        for c in cards {
            cards_set.insert(c);
        }
    }

    // 3. People connected via interactions or mentions during the week
    let mut people_set = BTreeSet::new();
    let mut inter_stmt = db.conn().prepare(
        "SELECT DISTINCT p.name
         FROM person p
         INNER JOIN interaction i ON i.person_id = p.id
         WHERE i.occurred_at >= ?1 AND i.occurred_at <= ?2",
    )?;
    for row in inter_stmt.query_map(params![start_ts, end_ts], |r| r.get::<_, String>(0))? {
        people_set.insert(row?);
    }

    let mut mention_stmt = db.conn().prepare(
        "SELECT DISTINCT p.name
         FROM person p
         INNER JOIN mention m ON m.person_id = p.id
         INNER JOIN entry e ON m.source_kind = 'entry' AND m.source_id = e.id
         WHERE e.is_vault = 0 AND e.entry_date >= ?1 AND e.entry_date <= ?2",
    )?;
    for row in mention_stmt.query_map(params![start_s, end_s], |r| r.get::<_, String>(0))? {
        people_set.insert(row?);
    }

    Ok(WeeklyReflection {
        start_date,
        end_date,
        entry_count,
        average_mood,
        tarot_cards_drawn: cards_set.into_iter().collect(),
        people_connected: people_set.into_iter().collect(),
    })
}

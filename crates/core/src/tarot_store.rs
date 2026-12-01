use chrono::{DateTime, Utc};
use nocturne_db::Database;
use rusqlite::{params, OptionalExtension};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

use crate::error::CoreError;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Reading {
    pub id: String,
    pub spread: String,
    pub cards: Vec<String>,
    pub person_id: Option<String>,
    pub notes: Option<String>,
    pub rang_true: Option<bool>,
    pub audio_attachment_id: Option<String>,
    pub created_at: DateTime<Utc>,
}

#[derive(Debug, Clone)]
pub struct ReadingInput {
    pub spread: String,
    pub cards: Vec<String>,
    pub person_id: Option<String>,
    pub notes: Option<String>,
    pub rang_true: Option<bool>,
    pub audio_attachment_id: Option<String>,
    pub created_at: DateTime<Utc>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TarotProgress {
    pub card_id: String,
    pub met_at: String,
    pub times_drawn: u32,
    pub favorite: bool,
    pub quiz_correct: u32,
    pub quiz_attempts: u32,
}

pub struct TarotRepo<'a> {
    db: &'a Database,
}

impl<'a> TarotRepo<'a> {
    pub fn new(db: &'a Database) -> Self {
        Self { db }
    }

    pub fn save_reading(&self, input: ReadingInput) -> Result<Reading, CoreError> {
        let id = Uuid::new_v4().to_string();
        let cards_json = serde_json::to_string(&input.cards)?;
        let rang_true_i = input.rang_true.map(i64::from);

        self.db.conn().execute(
            "INSERT INTO reading (id, spread, cards_json, person_id, notes, rang_true, audio_attachment_id, created_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)",
            params![
                id,
                input.spread,
                cards_json,
                input.person_id,
                input.notes,
                rang_true_i,
                input.audio_attachment_id,
                input.created_at.to_rfc3339(),
            ],
        )?;

        Ok(Reading {
            id,
            spread: input.spread,
            cards: input.cards,
            person_id: input.person_id,
            notes: input.notes,
            rang_true: input.rang_true,
            audio_attachment_id: input.audio_attachment_id,
            created_at: input.created_at,
        })
    }

    pub fn list_readings(&self) -> Result<Vec<Reading>, CoreError> {
        let mut stmt = self.db.conn().prepare(
            "SELECT id, spread, cards_json, person_id, notes, rang_true, audio_attachment_id, created_at
             FROM reading ORDER BY created_at DESC",
        )?;
        let rows = stmt
            .query_map([], |r| {
                Ok((
                    r.get::<_, String>(0)?,
                    r.get::<_, String>(1)?,
                    r.get::<_, String>(2)?,
                    r.get::<_, Option<String>>(3)?,
                    r.get::<_, Option<String>>(4)?,
                    r.get::<_, Option<i64>>(5)?,
                    r.get::<_, Option<String>>(6)?,
                    r.get::<_, String>(7)?,
                ))
            })?
            .collect::<Result<Vec<_>, _>>()?;

        let mut out = Vec::with_capacity(rows.len());
        for (id, spread, cards_json, person_id, notes, rang_true, audio_attachment_id, created_at) in
            rows
        {
            let dt = DateTime::parse_from_rfc3339(&created_at)
                .map_err(|e| CoreError::InvalidDateTime(e.to_string()))?
                .with_timezone(&Utc);
            out.push(Reading {
                id,
                spread,
                cards: serde_json::from_str(&cards_json)?,
                person_id,
                notes,
                rang_true: rang_true.map(|v| v != 0),
                audio_attachment_id,
                created_at: dt,
            });
        }
        Ok(out)
    }

    pub fn mark_card_met(&self, card_id: &str) -> Result<(), CoreError> {
        let now = Utc::now().to_rfc3339();
        self.db.conn().execute(
            "INSERT INTO tarot_progress (card_id, met_at, times_drawn, favorite, quiz_correct, quiz_attempts)
             VALUES (?1, ?2, 1, 0, 0, 0)
             ON CONFLICT(card_id) DO UPDATE SET times_drawn = times_drawn + 1",
            params![card_id, now],
        )?;
        Ok(())
    }

    pub fn set_favorite(&self, card_id: &str, favorite: bool) -> Result<(), CoreError> {
        let now = Utc::now().to_rfc3339();
        self.db.conn().execute(
            "INSERT INTO tarot_progress (card_id, met_at, times_drawn, favorite, quiz_correct, quiz_attempts)
             VALUES (?1, ?2, 0, ?3, 0, 0)
             ON CONFLICT(card_id) DO UPDATE SET favorite = excluded.favorite",
            params![card_id, now, i64::from(favorite)],
        )?;
        Ok(())
    }

    pub fn record_quiz_result(&self, card_id: &str, correct: bool) -> Result<(), CoreError> {
        let now = Utc::now().to_rfc3339();
        let inc_correct = i64::from(correct);
        self.db.conn().execute(
            "INSERT INTO tarot_progress (card_id, met_at, times_drawn, favorite, quiz_correct, quiz_attempts)
             VALUES (?1, ?2, 0, 0, ?3, 1)
             ON CONFLICT(card_id) DO UPDATE SET
                quiz_correct = quiz_correct + excluded.quiz_correct,
                quiz_attempts = quiz_attempts + 1",
            params![card_id, now, inc_correct],
        )?;
        Ok(())
    }

    pub fn get_progress(&self, card_id: &str) -> Result<Option<TarotProgress>, CoreError> {
        self.db
            .conn()
            .query_row(
                "SELECT card_id, met_at, times_drawn, favorite, quiz_correct, quiz_attempts
                 FROM tarot_progress WHERE card_id = ?1",
                [card_id],
                |r| {
                    Ok(TarotProgress {
                        card_id: r.get(0)?,
                        met_at: r.get(1)?,
                        times_drawn: r.get(2)?,
                        favorite: r.get::<_, i64>(3)? != 0,
                        quiz_correct: r.get(4)?,
                        quiz_attempts: r.get(5)?,
                    })
                },
            )
            .optional()
            .map_err(CoreError::from)
    }

    pub fn cards_met_count(&self) -> Result<u32, CoreError> {
        let count: u32 = self.db.conn().query_row(
            "SELECT count(*) FROM tarot_progress WHERE times_drawn > 0",
            [],
            |r| r.get(0),
        )?;
        Ok(count)
    }
}

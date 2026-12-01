use std::collections::{BTreeMap, BTreeSet};

use chrono::{Datelike, Duration, NaiveDate, Utc};
use nocturne_db::Database;
use rusqlite::{params, OptionalExtension};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

use crate::error::CoreError;
use crate::tags::{load_tags, replace_tags};

/// Peacock-feather mood scale from 1 (deep indigo / stormy) to 7 (radiant gold / elated).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub struct Mood(u8);

impl Mood {
    pub fn as_u8(self) -> u8 {
        self.0
    }

    pub fn feather_label(self) -> &'static str {
        match self.0 {
            1 => "Midnight Indigo",
            2 => "Deep Plum",
            3 => "Dusk Violet",
            4 => "Slate Teal",
            5 => "Peacock Teal",
            6 => "Copper Glow",
            7 => "Radiant Gold",
            _ => "Unknown",
        }
    }

    pub fn feather_hex(self) -> &'static str {
        match self.0 {
            1 => "#0E0B2B",
            2 => "#7A2A6B",
            3 => "#4B2E9E",
            4 => "#3A7A8C",
            5 => "#19B5C9",
            6 => "#F2A65A",
            7 => "#E0A23B",
            _ => "#19B5C9",
        }
    }
}

impl TryFrom<u8> for Mood {
    type Error = CoreError;

    fn try_from(value: u8) -> Result<Self, Self::Error> {
        if (1..=7).contains(&value) {
            Ok(Self(value))
        } else {
            Err(CoreError::InvalidMood(value))
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum DiaryTemplate {
    Freeform,
    Gratitude,
    Dream,
    WeeklyReview,
}

impl DiaryTemplate {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Freeform => "freeform",
            Self::Gratitude => "gratitude",
            Self::Dream => "dream",
            Self::WeeklyReview => "weekly_review",
        }
    }

    pub fn from_str_opt(s: Option<String>) -> Option<Self> {
        match s.as_deref() {
            Some("freeform") => Some(Self::Freeform),
            Some("gratitude") => Some(Self::Gratitude),
            Some("dream") => Some(Self::Dream),
            Some("weekly_review") => Some(Self::WeeklyReview),
            _ => None,
        }
    }

    pub fn scaffold(self) -> &'static str {
        match self {
            Self::Freeform => "",
            Self::Gratitude => {
                "1. Three small moments I appreciated today:\n- \n- \n- \n\n2. Someone I am grateful for:\n"
            }
            Self::Dream => {
                "Setting & symbols:\n\nPeople or figures present:\n\nFeeling on waking:\n"
            }
            Self::WeeklyReview => {
                "Highlights of the week:\n\nWhat drained my energy:\n\nWhat I want to carry into next week:\n"
            }
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DiaryEntry {
    pub id: String,
    pub title: String,
    pub body: String,
    pub mood: Mood,
    pub weather: Option<String>,
    pub template: Option<DiaryTemplate>,
    pub tags: Vec<String>,
    pub pinned: bool,
    pub favorite: bool,
    pub is_vault: bool,
    pub entry_date: NaiveDate,
    pub created_at: String,
    pub updated_at: String,
}

#[derive(Debug, Clone)]
pub struct DiaryEntryInput {
    pub title: String,
    pub body: String,
    pub mood: Mood,
    pub weather: Option<String>,
    pub template: Option<DiaryTemplate>,
    pub tags: Vec<String>,
    pub pinned: bool,
    pub favorite: bool,
    pub is_vault: bool,
    pub entry_date: NaiveDate,
}

pub struct DiaryRepo<'a> {
    db: &'a Database,
}

impl<'a> DiaryRepo<'a> {
    pub fn new(db: &'a Database) -> Self {
        Self { db }
    }

    pub fn create(&self, input: DiaryEntryInput) -> Result<DiaryEntry, CoreError> {
        let id = Uuid::new_v4().to_string();
        let now = Utc::now().to_rfc3339();
        let entry_date_str = input.entry_date.format("%Y-%m-%d").to_string();

        self.db.conn().execute(
            "INSERT INTO entry (id, title, body, mood, weather, template, pinned, favorite, is_vault, entry_date, created_at, updated_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12)",
            params![
                id,
                input.title,
                input.body,
                input.mood.as_u8() as i64,
                input.weather,
                input.template.map(DiaryTemplate::as_str),
                i64::from(input.pinned),
                i64::from(input.favorite),
                i64::from(input.is_vault),
                entry_date_str,
                now,
                now,
            ],
        )?;

        replace_tags(self.db.conn(), "entry", &id, &input.tags)?;
        let tags = load_tags(self.db.conn(), "entry", &id)?;

        Ok(DiaryEntry {
            id,
            title: input.title,
            body: input.body,
            mood: input.mood,
            weather: input.weather,
            template: input.template,
            tags,
            pinned: input.pinned,
            favorite: input.favorite,
            is_vault: input.is_vault,
            entry_date: input.entry_date,
            created_at: now.clone(),
            updated_at: now,
        })
    }

    pub fn get(&self, id: &str) -> Result<Option<DiaryEntry>, CoreError> {
        let row = self
            .db
            .conn()
            .query_row(
                "SELECT id, title, body, mood, weather, template, pinned, favorite, is_vault, entry_date, created_at, updated_at
                 FROM entry WHERE id = ?1",
                [id],
                |r| self.row_to_raw(r),
            )
            .optional()?;
        match row {
            Some(raw) => Ok(Some(self.hydrate(raw)?)),
            None => Ok(None),
        }
    }

    pub fn update(&self, id: &str, input: DiaryEntryInput) -> Result<DiaryEntry, CoreError> {
        let now = Utc::now().to_rfc3339();
        let entry_date_str = input.entry_date.format("%Y-%m-%d").to_string();
        let affected = self.db.conn().execute(
            "UPDATE entry
             SET title = ?2, body = ?3, mood = ?4, weather = ?5, template = ?6,
                 pinned = ?7, favorite = ?8, is_vault = ?9, entry_date = ?10, updated_at = ?11
             WHERE id = ?1",
            params![
                id,
                input.title,
                input.body,
                input.mood.as_u8() as i64,
                input.weather,
                input.template.map(DiaryTemplate::as_str),
                i64::from(input.pinned),
                i64::from(input.favorite),
                i64::from(input.is_vault),
                entry_date_str,
                now,
            ],
        )?;
        if affected == 0 {
            return Err(CoreError::NotFound(format!("diary entry {id}")));
        }
        replace_tags(self.db.conn(), "entry", id, &input.tags)?;
        self.get(id)?.ok_or_else(|| CoreError::NotFound(format!("diary entry {id}")))
    }

    pub fn delete(&self, id: &str) -> Result<bool, CoreError> {
        self.db.conn().execute(
            "DELETE FROM tagging WHERE target_kind = 'entry' AND target_id = ?1",
            [id],
        )?;
        let affected = self.db.conn().execute("DELETE FROM entry WHERE id = ?1", [id])?;
        Ok(affected > 0)
    }

    pub fn list(&self, include_vault: bool) -> Result<Vec<DiaryEntry>, CoreError> {
        let sql = if include_vault {
            "SELECT id, title, body, mood, weather, template, pinned, favorite, is_vault, entry_date, created_at, updated_at
             FROM entry ORDER BY pinned DESC, entry_date DESC, created_at DESC"
        } else {
            "SELECT id, title, body, mood, weather, template, pinned, favorite, is_vault, entry_date, created_at, updated_at
             FROM entry WHERE is_vault = 0 ORDER BY pinned DESC, entry_date DESC, created_at DESC"
        };
        let mut stmt = self.db.conn().prepare(sql)?;
        let raws = stmt
            .query_map([], |r| self.row_to_raw(r))?
            .collect::<Result<Vec<_>, _>>()?;
        raws.into_iter().map(|raw| self.hydrate(raw)).collect()
    }

    pub fn list_by_tag(&self, tag: &str) -> Result<Vec<DiaryEntry>, CoreError> {
        let normalized = tag.trim().to_lowercase();
        let mut stmt = self.db.conn().prepare(
            "SELECT e.id, e.title, e.body, e.mood, e.weather, e.template, e.pinned, e.favorite, e.is_vault, e.entry_date, e.created_at, e.updated_at
             FROM entry e
             INNER JOIN tagging tg ON tg.target_kind = 'entry' AND tg.target_id = e.id
             INNER JOIN tag t ON t.id = tg.tag_id
             WHERE t.name = ?1 AND e.is_vault = 0
             ORDER BY e.entry_date DESC, e.created_at DESC",
        )?;
        let raws = stmt
            .query_map([normalized], |r| self.row_to_raw(r))?
            .collect::<Result<Vec<_>, _>>()?;
        raws.into_iter().map(|raw| self.hydrate(raw)).collect()
    }

    /// Consecutive days with at least one non-vault entry ending on `today` (or `today - 1`).
    pub fn current_streak(&self, today: NaiveDate) -> Result<u32, CoreError> {
        let dates = self.distinct_entry_dates()?;
        if dates.is_empty() {
            return Ok(0);
        }
        let mut cursor = if dates.contains(&today) {
            today
        } else if dates.contains(&(today - Duration::days(1))) {
            today - Duration::days(1)
        } else {
            return Ok(0);
        };
        let mut streak = 0u32;
        while dates.contains(&cursor) {
            streak += 1;
            cursor -= Duration::days(1);
        }
        Ok(streak)
    }

    /// Longest consecutive-day writing streak across all non-vault entries.
    pub fn longest_streak(&self) -> Result<u32, CoreError> {
        let dates = self.distinct_entry_dates()?;
        let mut best = 0u32;
        let mut run = 0u32;
        let mut prev: Option<NaiveDate> = None;
        for d in dates {
            if prev.is_some_and(|p| p + Duration::days(1) == d) {
                run += 1;
            } else {
                run = 1;
            }
            if run > best {
                best = run;
            }
            prev = Some(d);
        }
        Ok(best)
    }

    /// Year-in-feathers heatmap: maps each date in `year` with entries to its latest mood (1..=7).
    pub fn year_in_feathers(&self, year: i32) -> Result<BTreeMap<NaiveDate, Mood>, CoreError> {
        let prefix = format!("{year:04}-%");
        let mut stmt = self.db.conn().prepare(
            "SELECT entry_date, mood FROM entry
             WHERE is_vault = 0 AND entry_date LIKE ?1
             ORDER BY entry_date ASC, created_at ASC",
        )?;
        let rows = stmt.query_map([prefix], |r| {
            Ok((r.get::<_, String>(0)?, r.get::<_, i64>(1)?))
        })?;
        let mut map = BTreeMap::new();
        for row in rows {
            let (date_str, mood_i) = row?;
            let date = NaiveDate::parse_from_str(&date_str, "%Y-%m-%d")
                .map_err(|e| CoreError::InvalidDateTime(e.to_string()))?;
            let mood = Mood::try_from(mood_i as u8)?;
            map.insert(date, mood);
        }
        Ok(map)
    }

    /// "This day last year" (and earlier years): entries sharing the same month & day from prior years.
    pub fn on_this_day(&self, today: NaiveDate) -> Result<Vec<DiaryEntry>, CoreError> {
        let mm_dd = format!("%-{:02}-{:02}", today.month(), today.day());
        let today_str = today.format("%Y-%m-%d").to_string();
        let mut stmt = self.db.conn().prepare(
            "SELECT id, title, body, mood, weather, template, pinned, favorite, is_vault, entry_date, created_at, updated_at
             FROM entry
             WHERE is_vault = 0 AND entry_date LIKE ?1 AND entry_date < ?2
             ORDER BY entry_date DESC",
        )?;
        let raws = stmt
            .query_map(params![mm_dd, today_str], |r| self.row_to_raw(r))?
            .collect::<Result<Vec<_>, _>>()?;
        raws.into_iter().map(|raw| self.hydrate(raw)).collect()
    }

    fn distinct_entry_dates(&self) -> Result<BTreeSet<NaiveDate>, CoreError> {
        let mut stmt = self
            .db
            .conn()
            .prepare("SELECT DISTINCT entry_date FROM entry WHERE is_vault = 0 ORDER BY entry_date ASC")?;
        let rows = stmt.query_map([], |r| r.get::<_, String>(0))?;
        let mut set = BTreeSet::new();
        for row in rows {
            let s = row?;
            let d = NaiveDate::parse_from_str(&s, "%Y-%m-%d")
                .map_err(|e| CoreError::InvalidDateTime(e.to_string()))?;
            set.insert(d);
        }
        Ok(set)
    }

    fn row_to_raw(&self, r: &rusqlite::Row<'_>) -> rusqlite::Result<RawEntry> {
        Ok(RawEntry {
            id: r.get(0)?,
            title: r.get(1)?,
            body: r.get(2)?,
            mood: r.get(3)?,
            weather: r.get(4)?,
            template: r.get(5)?,
            pinned: r.get::<_, i64>(6)? != 0,
            favorite: r.get::<_, i64>(7)? != 0,
            is_vault: r.get::<_, i64>(8)? != 0,
            entry_date: r.get(9)?,
            created_at: r.get(10)?,
            updated_at: r.get(11)?,
        })
    }

    fn hydrate(&self, raw: RawEntry) -> Result<DiaryEntry, CoreError> {
        let entry_date = NaiveDate::parse_from_str(&raw.entry_date, "%Y-%m-%d")
            .map_err(|e| CoreError::InvalidDateTime(e.to_string()))?;
        let tags = load_tags(self.db.conn(), "entry", &raw.id)?;
        Ok(DiaryEntry {
            id: raw.id,
            title: raw.title,
            body: raw.body,
            mood: Mood::try_from(raw.mood as u8)?,
            weather: raw.weather,
            template: DiaryTemplate::from_str_opt(raw.template),
            tags,
            pinned: raw.pinned,
            favorite: raw.favorite,
            is_vault: raw.is_vault,
            entry_date,
            created_at: raw.created_at,
            updated_at: raw.updated_at,
        })
    }
}

struct RawEntry {
    id: String,
    title: String,
    body: String,
    mood: i64,
    weather: Option<String>,
    template: Option<String>,
    pinned: bool,
    favorite: bool,
    is_vault: bool,
    entry_date: String,
    created_at: String,
    updated_at: String,
}

use chrono::{DateTime, NaiveDate, Utc};
use nocturne_db::Database;
use rusqlite::{params, OptionalExtension};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

use crate::error::CoreError;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum Circle {
    Inner,
    Close,
    Friends,
    Acquaintances,
}

impl Circle {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Inner => "inner",
            Self::Close => "close",
            Self::Friends => "friends",
            Self::Acquaintances => "acquaintances",
        }
    }

    pub fn from_db_str(s: &str) -> Self {
        match s {
            "inner" => Self::Inner,
            "close" => Self::Close,
            "acquaintances" => Self::Acquaintances,
            _ => Self::Friends,
        }
    }

    pub fn default_nudge_interval_days(self) -> i64 {
        match self {
            Self::Inner => 7,
            Self::Close => 14,
            Self::Friends => 30,
            Self::Acquaintances => 90,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct GiftIdea {
    pub title: String,
    pub budget_cents: Option<i64>,
    pub purchased: bool,
    pub notes: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Person {
    pub id: String,
    pub name: String,
    pub nicknames: Vec<String>,
    pub phones: Vec<String>,
    pub emails: Vec<String>,
    pub birthday: Option<NaiveDate>,
    pub relationship: Option<String>,
    pub address: Option<String>,
    pub social_links: Vec<String>,
    pub how_we_met: Option<String>,
    pub facts: Option<String>,
    pub likes: Vec<String>,
    pub dislikes: Vec<String>,
    pub gift_ideas: Vec<GiftIdea>,
    pub private_notes: Option<String>,
    pub circle: Circle,
    pub nudge_interval_days: Option<i64>,
    pub photo_attachment_id: Option<String>,
    pub created_at: String,
    pub updated_at: String,
}

impl Person {
    pub fn effective_nudge_interval_days(&self) -> i64 {
        self.nudge_interval_days
            .unwrap_or_else(|| self.circle.default_nudge_interval_days())
    }
}

#[derive(Debug, Clone)]
pub struct PersonInput {
    pub name: String,
    pub nicknames: Vec<String>,
    pub phones: Vec<String>,
    pub emails: Vec<String>,
    pub birthday: Option<NaiveDate>,
    pub relationship: Option<String>,
    pub address: Option<String>,
    pub social_links: Vec<String>,
    pub how_we_met: Option<String>,
    pub facts: Option<String>,
    pub likes: Vec<String>,
    pub dislikes: Vec<String>,
    pub gift_ideas: Vec<GiftIdea>,
    pub private_notes: Option<String>,
    pub circle: Circle,
    pub nudge_interval_days: Option<i64>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PersonField {
    pub id: String,
    pub person_id: String,
    pub field_key: String,
    pub field_value: String,
    pub sort_order: i64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum InteractionKind {
    Called,
    Met,
    Texted,
    Letter,
    Other,
}

impl InteractionKind {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Called => "called",
            Self::Met => "met",
            Self::Texted => "texted",
            Self::Letter => "letter",
            Self::Other => "other",
        }
    }

    pub fn from_db_str(s: &str) -> Self {
        match s {
            "called" => Self::Called,
            "met" => Self::Met,
            "texted" => Self::Texted,
            "letter" => Self::Letter,
            _ => Self::Other,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Interaction {
    pub id: String,
    pub person_id: String,
    pub kind: InteractionKind,
    pub notes: Option<String>,
    pub occurred_at: DateTime<Utc>,
    pub created_at: String,
}

#[derive(Debug, Clone)]
pub struct InteractionInput {
    pub person_id: String,
    pub kind: InteractionKind,
    pub notes: Option<String>,
    pub occurred_at: DateTime<Utc>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct OverdueNudge {
    pub person: Person,
    pub days_since_contact: Option<i64>,
    pub threshold_days: i64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Mention {
    pub id: String,
    pub source_kind: String,
    pub source_id: String,
    pub person_id: String,
    pub created_at: String,
}

pub struct PeopleRepo<'a> {
    db: &'a Database,
}

impl<'a> PeopleRepo<'a> {
    pub fn new(db: &'a Database) -> Self {
        Self { db }
    }

    pub fn create(&self, input: PersonInput) -> Result<Person, CoreError> {
        let id = Uuid::new_v4().to_string();
        let now = Utc::now().to_rfc3339();
        let birthday_str = input.birthday.map(|b| b.format("%Y-%m-%d").to_string());

        self.db.conn().execute(
            "INSERT INTO person (
                id, name, nicknames_json, phones_json, emails_json, birthday, relationship,
                address, social_links_json, how_we_met, facts, likes_json, dislikes_json,
                gift_ideas_json, private_notes, circle, nudge_interval_days, photo_attachment_id,
                created_at, updated_at
             ) VALUES (
                ?1, ?2, ?3, ?4, ?5, ?6, ?7,
                ?8, ?9, ?10, ?11, ?12, ?13,
                ?14, ?15, ?16, ?17, NULL,
                ?18, ?19
             )",
            params![
                id,
                input.name,
                serde_json::to_string(&input.nicknames)?,
                serde_json::to_string(&input.phones)?,
                serde_json::to_string(&input.emails)?,
                birthday_str,
                input.relationship,
                input.address,
                serde_json::to_string(&input.social_links)?,
                input.how_we_met,
                input.facts,
                serde_json::to_string(&input.likes)?,
                serde_json::to_string(&input.dislikes)?,
                serde_json::to_string(&input.gift_ideas)?,
                input.private_notes,
                input.circle.as_str(),
                input.nudge_interval_days,
                now,
                now,
            ],
        )?;

        Ok(Person {
            id,
            name: input.name,
            nicknames: input.nicknames,
            phones: input.phones,
            emails: input.emails,
            birthday: input.birthday,
            relationship: input.relationship,
            address: input.address,
            social_links: input.social_links,
            how_we_met: input.how_we_met,
            facts: input.facts,
            likes: input.likes,
            dislikes: input.dislikes,
            gift_ideas: input.gift_ideas,
            private_notes: input.private_notes,
            circle: input.circle,
            nudge_interval_days: input.nudge_interval_days,
            photo_attachment_id: None,
            created_at: now.clone(),
            updated_at: now,
        })
    }

    pub fn get(&self, id: &str) -> Result<Option<Person>, CoreError> {
        let raw = self
            .db
            .conn()
            .query_row(
                "SELECT id, name, nicknames_json, phones_json, emails_json, birthday, relationship,
                        address, social_links_json, how_we_met, facts, likes_json, dislikes_json,
                        gift_ideas_json, private_notes, circle, nudge_interval_days, photo_attachment_id,
                        created_at, updated_at
                 FROM person WHERE id = ?1",
                [id],
                row_to_raw_person,
            )
            .optional()?;
        raw.map(hydrate_person).transpose()
    }

    pub fn list(&self) -> Result<Vec<Person>, CoreError> {
        let mut stmt = self.db.conn().prepare(
            "SELECT id, name, nicknames_json, phones_json, emails_json, birthday, relationship,
                    address, social_links_json, how_we_met, facts, likes_json, dislikes_json,
                    gift_ideas_json, private_notes, circle, nudge_interval_days, photo_attachment_id,
                    created_at, updated_at
             FROM person ORDER BY name ASC",
        )?;
        let raws = stmt
            .query_map([], row_to_raw_person)?
            .collect::<Result<Vec<_>, _>>()?;
        raws.into_iter().map(hydrate_person).collect()
    }

    pub fn set_custom_field(
        &self,
        person_id: &str,
        field_key: &str,
        field_value: &str,
    ) -> Result<PersonField, CoreError> {
        let existing_id: Option<String> = self
            .db
            .conn()
            .query_row(
                "SELECT id FROM person_field WHERE person_id = ?1 AND field_key = ?2",
                params![person_id, field_key],
                |r| r.get(0),
            )
            .optional()?;

        if let Some(id) = existing_id {
            self.db.conn().execute(
                "UPDATE person_field SET field_value = ?2 WHERE id = ?1",
                params![id, field_value],
            )?;
            Ok(PersonField {
                id,
                person_id: person_id.to_string(),
                field_key: field_key.to_string(),
                field_value: field_value.to_string(),
                sort_order: 0,
            })
        } else {
            let id = Uuid::new_v4().to_string();
            self.db.conn().execute(
                "INSERT INTO person_field (id, person_id, field_key, field_value, sort_order)
                 VALUES (?1, ?2, ?3, ?4, 0)",
                params![id, person_id, field_key, field_value],
            )?;
            Ok(PersonField {
                id,
                person_id: person_id.to_string(),
                field_key: field_key.to_string(),
                field_value: field_value.to_string(),
                sort_order: 0,
            })
        }
    }

    pub fn list_custom_fields(&self, person_id: &str) -> Result<Vec<PersonField>, CoreError> {
        let mut stmt = self.db.conn().prepare(
            "SELECT id, person_id, field_key, field_value, sort_order
             FROM person_field WHERE person_id = ?1 ORDER BY sort_order ASC, field_key ASC",
        )?;
        let rows = stmt.query_map([person_id], |r| {
            Ok(PersonField {
                id: r.get(0)?,
                person_id: r.get(1)?,
                field_key: r.get(2)?,
                field_value: r.get(3)?,
                sort_order: r.get(4)?,
            })
        })?;
        rows.collect::<Result<Vec<_>, _>>().map_err(CoreError::from)
    }

    pub fn log_interaction(&self, input: InteractionInput) -> Result<Interaction, CoreError> {
        let item = Interaction {
            id: Uuid::new_v4().to_string(),
            person_id: input.person_id,
            kind: input.kind,
            notes: input.notes,
            occurred_at: input.occurred_at,
            created_at: Utc::now().to_rfc3339(),
        };
        self.db.conn().execute(
            "INSERT INTO interaction (id, person_id, kind, notes, occurred_at, created_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
            params![
                item.id,
                item.person_id,
                item.kind.as_str(),
                item.notes,
                item.occurred_at.to_rfc3339(),
                item.created_at,
            ],
        )?;
        Ok(item)
    }

    pub fn last_contacted(&self, person_id: &str) -> Result<Option<DateTime<Utc>>, CoreError> {
        let ts: Option<String> = self
            .db
            .conn()
            .query_row(
                "SELECT occurred_at FROM interaction WHERE person_id = ?1 ORDER BY occurred_at DESC LIMIT 1",
                [person_id],
                |r| r.get(0),
            )
            .optional()?;
        match ts {
            Some(s) => {
                let dt = DateTime::parse_from_rfc3339(&s)
                    .map_err(|e| CoreError::InvalidDateTime(e.to_string()))?
                    .with_timezone(&Utc);
                Ok(Some(dt))
            }
            None => Ok(None),
        }
    }

    /// Return people who haven't been contacted within their circle's (or custom) nudge interval.
    pub fn overdue_nudges(&self, as_of: DateTime<Utc>) -> Result<Vec<OverdueNudge>, CoreError> {
        let people = self.list()?;
        let mut nudges = Vec::new();
        for person in people {
            let threshold = person.effective_nudge_interval_days();
            let last = self.last_contacted(&person.id)?;
            let days_since = last.map(|dt| (as_of - dt).num_days());
            let is_overdue = match days_since {
                Some(days) => days >= threshold,
                None => true,
            };
            if is_overdue {
                nudges.push(OverdueNudge {
                    person,
                    days_since_contact: days_since,
                    threshold_days: threshold,
                });
            }
        }
        Ok(nudges)
    }

    pub fn record_mention(
        &self,
        source_kind: &str,
        source_id: &str,
        person_id: &str,
    ) -> Result<Mention, CoreError> {
        let item = Mention {
            id: Uuid::new_v4().to_string(),
            source_kind: source_kind.to_string(),
            source_id: source_id.to_string(),
            person_id: person_id.to_string(),
            created_at: Utc::now().to_rfc3339(),
        };
        self.db.conn().execute(
            "INSERT INTO mention (id, source_kind, source_id, person_id, created_at)
             VALUES (?1, ?2, ?3, ?4, ?5)",
            params![item.id, item.source_kind, item.source_id, item.person_id, item.created_at],
        )?;
        Ok(item)
    }

    pub fn mentions_for_person(&self, person_id: &str) -> Result<Vec<Mention>, CoreError> {
        let mut stmt = self.db.conn().prepare(
            "SELECT id, source_kind, source_id, person_id, created_at
             FROM mention WHERE person_id = ?1 ORDER BY created_at DESC",
        )?;
        let rows = stmt.query_map([person_id], |r| {
            Ok(Mention {
                id: r.get(0)?,
                source_kind: r.get(1)?,
                source_id: r.get(2)?,
                person_id: r.get(3)?,
                created_at: r.get(4)?,
            })
        })?;
        rows.collect::<Result<Vec<_>, _>>().map_err(CoreError::from)
    }
}

pub(crate) struct RawPerson {
    id: String,
    name: String,
    nicknames_json: String,
    phones_json: String,
    emails_json: String,
    birthday: Option<String>,
    relationship: Option<String>,
    address: Option<String>,
    social_links_json: String,
    how_we_met: Option<String>,
    facts: Option<String>,
    likes_json: String,
    dislikes_json: String,
    gift_ideas_json: String,
    private_notes: Option<String>,
    circle: String,
    nudge_interval_days: Option<i64>,
    photo_attachment_id: Option<String>,
    created_at: String,
    updated_at: String,
}

pub(crate) fn row_to_raw_person(r: &rusqlite::Row<'_>) -> rusqlite::Result<RawPerson> {
    Ok(RawPerson {
        id: r.get(0)?,
        name: r.get(1)?,
        nicknames_json: r.get(2)?,
        phones_json: r.get(3)?,
        emails_json: r.get(4)?,
        birthday: r.get(5)?,
        relationship: r.get(6)?,
        address: r.get(7)?,
        social_links_json: r.get(8)?,
        how_we_met: r.get(9)?,
        facts: r.get(10)?,
        likes_json: r.get(11)?,
        dislikes_json: r.get(12)?,
        gift_ideas_json: r.get(13)?,
        private_notes: r.get(14)?,
        circle: r.get(15)?,
        nudge_interval_days: r.get(16)?,
        photo_attachment_id: r.get(17)?,
        created_at: r.get(18)?,
        updated_at: r.get(19)?,
    })
}

pub(crate) fn hydrate_person(raw: RawPerson) -> Result<Person, CoreError> {
    let birthday = raw
        .birthday
        .as_deref()
        .map(|s| {
            NaiveDate::parse_from_str(s, "%Y-%m-%d")
                .map_err(|e| CoreError::InvalidDateTime(e.to_string()))
        })
        .transpose()?;

    Ok(Person {
        id: raw.id,
        name: raw.name,
        nicknames: serde_json::from_str(&raw.nicknames_json)?,
        phones: serde_json::from_str(&raw.phones_json)?,
        emails: serde_json::from_str(&raw.emails_json)?,
        birthday,
        relationship: raw.relationship,
        address: raw.address,
        social_links: serde_json::from_str(&raw.social_links_json)?,
        how_we_met: raw.how_we_met,
        facts: raw.facts,
        likes: serde_json::from_str(&raw.likes_json)?,
        dislikes: serde_json::from_str(&raw.dislikes_json)?,
        gift_ideas: serde_json::from_str(&raw.gift_ideas_json)?,
        private_notes: raw.private_notes,
        circle: Circle::from_db_str(&raw.circle),
        nudge_interval_days: raw.nudge_interval_days,
        photo_attachment_id: raw.photo_attachment_id,
        created_at: raw.created_at,
        updated_at: raw.updated_at,
    })
}

use chrono::Utc;
use nocturne_db::Database;
use rusqlite::params;
use serde::{Deserialize, Serialize};
use uuid::Uuid;

use crate::error::CoreError;
use crate::people::{hydrate_person, row_to_raw_person, Person};

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Group {
    pub id: String,
    pub name: String,
    pub color: String,
    pub emblem: String,
    pub created_at: String,
}

#[derive(Debug, Clone)]
pub struct GroupInput {
    pub name: String,
    pub color: String,
    pub emblem: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Relationship {
    pub id: String,
    pub person_a_id: String,
    pub person_b_id: String,
    pub kind: String,
    pub weight: f64,
    pub notes: Option<String>,
    pub created_at: String,
}

#[derive(Debug, Clone)]
pub struct RelationshipInput {
    pub person_a_id: String,
    pub person_b_id: String,
    pub kind: String,
    pub weight: f64,
    pub notes: Option<String>,
}

pub struct GroupRepo<'a> {
    db: &'a Database,
}

impl<'a> GroupRepo<'a> {
    pub fn new(db: &'a Database) -> Self {
        Self { db }
    }

    pub fn create_group(&self, input: GroupInput) -> Result<Group, CoreError> {
        let item = Group {
            id: Uuid::new_v4().to_string(),
            name: input.name,
            color: input.color,
            emblem: input.emblem,
            created_at: Utc::now().to_rfc3339(),
        };
        self.db.conn().execute(
            "INSERT INTO group_tbl (id, name, color, emblem, created_at)
             VALUES (?1, ?2, ?3, ?4, ?5)",
            params![item.id, item.name, item.color, item.emblem, item.created_at],
        )?;
        Ok(item)
    }

    pub fn list_groups(&self) -> Result<Vec<Group>, CoreError> {
        let mut stmt = self.db.conn().prepare(
            "SELECT id, name, color, emblem, created_at FROM group_tbl ORDER BY name ASC",
        )?;
        let rows = stmt.query_map([], |r| {
            Ok(Group {
                id: r.get(0)?,
                name: r.get(1)?,
                color: r.get(2)?,
                emblem: r.get(3)?,
                created_at: r.get(4)?,
            })
        })?;
        rows.collect::<Result<Vec<_>, _>>().map_err(CoreError::from)
    }

    pub fn add_member(&self, group_id: &str, person_id: &str) -> Result<(), CoreError> {
        self.db.conn().execute(
            "INSERT OR IGNORE INTO membership (group_id, person_id) VALUES (?1, ?2)",
            params![group_id, person_id],
        )?;
        Ok(())
    }

    pub fn remove_member(&self, group_id: &str, person_id: &str) -> Result<(), CoreError> {
        self.db.conn().execute(
            "DELETE FROM membership WHERE group_id = ?1 AND person_id = ?2",
            params![group_id, person_id],
        )?;
        Ok(())
    }

    pub fn list_members(&self, group_id: &str) -> Result<Vec<Person>, CoreError> {
        let mut stmt = self.db.conn().prepare(
            "SELECT p.id, p.name, p.nicknames_json, p.phones_json, p.emails_json, p.birthday,
                    p.relationship, p.address, p.social_links_json, p.how_we_met, p.facts,
                    p.likes_json, p.dislikes_json, p.gift_ideas_json, p.private_notes, p.circle,
                    p.nudge_interval_days, p.photo_attachment_id, p.created_at, p.updated_at
             FROM person p
             INNER JOIN membership m ON m.person_id = p.id
             WHERE m.group_id = ?1
             ORDER BY p.name ASC",
        )?;
        let raws = stmt
            .query_map([group_id], row_to_raw_person)?
            .collect::<Result<Vec<_>, _>>()?;
        raws.into_iter().map(hydrate_person).collect()
    }

    pub fn create_relationship(&self, input: RelationshipInput) -> Result<Relationship, CoreError> {
        let item = Relationship {
            id: Uuid::new_v4().to_string(),
            person_a_id: input.person_a_id,
            person_b_id: input.person_b_id,
            kind: input.kind,
            weight: input.weight,
            notes: input.notes,
            created_at: Utc::now().to_rfc3339(),
        };
        self.db.conn().execute(
            "INSERT INTO relationship (id, person_a_id, person_b_id, kind, weight, notes, created_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
            params![
                item.id,
                item.person_a_id,
                item.person_b_id,
                item.kind,
                item.weight,
                item.notes,
                item.created_at,
            ],
        )?;
        Ok(item)
    }

    pub fn list_relationships(&self) -> Result<Vec<Relationship>, CoreError> {
        let mut stmt = self.db.conn().prepare(
            "SELECT id, person_a_id, person_b_id, kind, weight, notes, created_at
             FROM relationship ORDER BY created_at DESC",
        )?;
        let rows = stmt.query_map([], |r| {
            Ok(Relationship {
                id: r.get(0)?,
                person_a_id: r.get(1)?,
                person_b_id: r.get(2)?,
                kind: r.get(3)?,
                weight: r.get(4)?,
                notes: r.get(5)?,
                created_at: r.get(6)?,
            })
        })?;
        rows.collect::<Result<Vec<_>, _>>().map_err(CoreError::from)
    }
}

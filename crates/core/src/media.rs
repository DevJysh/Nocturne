use chrono::Utc;
use nocturne_db::Database;
use rusqlite::params;
use serde::{Deserialize, Serialize};
use uuid::Uuid;

use crate::error::CoreError;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum AttachmentKind {
    Photo,
    Audio,
}

impl AttachmentKind {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Photo => "photo",
            Self::Audio => "audio",
        }
    }

    pub fn from_db_str(s: &str) -> Self {
        match s {
            "audio" => Self::Audio,
            _ => Self::Photo,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Attachment {
    pub id: String,
    pub owner_kind: String,
    pub owner_id: String,
    pub kind: AttachmentKind,
    pub file_path: String,
    pub caption: Option<String>,
    pub mime_type: String,
    pub exif_stripped: bool,
    pub face_blurred: bool,
    pub duration_secs: Option<f64>,
    pub sealed_until: Option<String>,
    pub is_vault: bool,
    pub created_at: String,
}

#[derive(Debug, Clone)]
pub struct AttachmentInput {
    pub owner_kind: String,
    pub owner_id: String,
    pub kind: AttachmentKind,
    pub file_path: String,
    pub caption: Option<String>,
    pub mime_type: String,
    pub exif_stripped: bool,
    pub face_blurred: bool,
    pub duration_secs: Option<f64>,
    pub sealed_until: Option<String>,
    pub is_vault: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Transcript {
    pub id: String,
    pub attachment_id: String,
    pub text: String,
    pub language: Option<String>,
    pub created_at: String,
}

/// Strip EXIF (APP1), APP2-APP15 metadata, and COM comment segments from a JPEG image while
/// preserving SOI, APP0 (JFIF), quantization/Huffman/frame tables, scan image data, and EOI.
/// Non-JPEG input is returned unchanged.
pub fn strip_exif_jpeg(bytes: &[u8]) -> Vec<u8> {
    if bytes.len() < 4 || bytes[0] != 0xFF || bytes[1] != 0xD8 {
        return bytes.to_vec();
    }

    let mut out = Vec::with_capacity(bytes.len());
    out.extend_from_slice(&[0xFF, 0xD8]);
    let mut i = 2;

    while i + 1 < bytes.len() {
        if bytes[i] != 0xFF {
            out.extend_from_slice(&bytes[i..]);
            break;
        }
        // Skip fill 0xFF bytes
        while i + 1 < bytes.len() && bytes[i + 1] == 0xFF {
            i += 1;
        }
        if i + 1 >= bytes.len() {
            break;
        }
        let marker = bytes[i + 1];

        // Start of Scan (0xDA): copy remainder of entropy-coded stream verbatim through EOI
        if marker == 0xDA {
            out.extend_from_slice(&bytes[i..]);
            break;
        }
        // End of Image (0xD9) or standalone markers (RST0..RST7, TEM)
        if marker == 0xD9 {
            out.extend_from_slice(&[0xFF, 0xD9]);
            break;
        }
        if (0xD0..=0xD7).contains(&marker) || marker == 0x01 {
            out.extend_from_slice(&[0xFF, marker]);
            i += 2;
            continue;
        }

        // Variable-length segment
        if i + 3 >= bytes.len() {
            break;
        }
        let seg_len = u16::from_be_bytes([bytes[i + 2], bytes[i + 3]]) as usize;
        if seg_len < 2 || i + 2 + seg_len > bytes.len() {
            out.extend_from_slice(&bytes[i..]);
            break;
        }

        // Strip APP1..APP15 (0xE1..=0xEF: Exif, XMP, ICC, IPTC) and COM (0xFE)
        let should_strip = (0xE1..=0xEF).contains(&marker) || marker == 0xFE;
        if !should_strip {
            out.extend_from_slice(&bytes[i..i + 2 + seg_len]);
        }
        i += 2 + seg_len;
    }

    out
}

pub struct AttachmentRepo<'a> {
    db: &'a Database,
}

impl<'a> AttachmentRepo<'a> {
    pub fn new(db: &'a Database) -> Self {
        Self { db }
    }

    pub fn create(&self, input: AttachmentInput) -> Result<Attachment, CoreError> {
        let item = Attachment {
            id: Uuid::new_v4().to_string(),
            owner_kind: input.owner_kind,
            owner_id: input.owner_id,
            kind: input.kind,
            file_path: input.file_path,
            caption: input.caption,
            mime_type: input.mime_type,
            exif_stripped: input.exif_stripped,
            face_blurred: input.face_blurred,
            duration_secs: input.duration_secs,
            sealed_until: input.sealed_until,
            is_vault: input.is_vault,
            created_at: Utc::now().to_rfc3339(),
        };

        self.db.conn().execute(
            "INSERT INTO attachment (id, owner_kind, owner_id, kind, file_path, caption, mime_type, exif_stripped, face_blurred, duration_secs, sealed_until, is_vault, created_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13)",
            params![
                item.id,
                item.owner_kind,
                item.owner_id,
                item.kind.as_str(),
                item.file_path,
                item.caption,
                item.mime_type,
                i64::from(item.exif_stripped),
                i64::from(item.face_blurred),
                item.duration_secs,
                item.sealed_until,
                i64::from(item.is_vault),
                item.created_at,
            ],
        )?;
        Ok(item)
    }

    pub fn list_for_owner(&self, owner_kind: &str, owner_id: &str) -> Result<Vec<Attachment>, CoreError> {
        let mut stmt = self.db.conn().prepare(
            "SELECT id, owner_kind, owner_id, kind, file_path, caption, mime_type, exif_stripped, face_blurred, duration_secs, sealed_until, is_vault, created_at
             FROM attachment WHERE owner_kind = ?1 AND owner_id = ?2 ORDER BY created_at ASC",
        )?;
        let rows = stmt.query_map(params![owner_kind, owner_id], |r| {
            Ok(Attachment {
                id: r.get(0)?,
                owner_kind: r.get(1)?,
                owner_id: r.get(2)?,
                kind: AttachmentKind::from_db_str(&r.get::<_, String>(3)?),
                file_path: r.get(4)?,
                caption: r.get(5)?,
                mime_type: r.get(6)?,
                exif_stripped: r.get::<_, i64>(7)? != 0,
                face_blurred: r.get::<_, i64>(8)? != 0,
                duration_secs: r.get(9)?,
                sealed_until: r.get(10)?,
                is_vault: r.get::<_, i64>(11)? != 0,
                created_at: r.get(12)?,
            })
        })?;
        rows.collect::<Result<Vec<_>, _>>().map_err(CoreError::from)
    }

    pub fn add_transcript(
        &self,
        attachment_id: &str,
        text: &str,
        language: Option<&str>,
    ) -> Result<Transcript, CoreError> {
        let item = Transcript {
            id: Uuid::new_v4().to_string(),
            attachment_id: attachment_id.to_string(),
            text: text.to_string(),
            language: language.map(str::to_string),
            created_at: Utc::now().to_rfc3339(),
        };
        self.db.conn().execute(
            "INSERT INTO transcript (id, attachment_id, text, language, created_at)
             VALUES (?1, ?2, ?3, ?4, ?5)",
            params![item.id, item.attachment_id, item.text, item.language, item.created_at],
        )?;
        Ok(item)
    }
}

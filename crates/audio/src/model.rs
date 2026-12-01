use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

use crate::crypto::{decrypt_audio, encrypt_audio, AudioKey, EncryptedAudio};
use crate::error::AudioError;
use crate::playback::{Bookmark, PlaybackConfig, TrimRange};
use crate::transcribe::MentionSpan;

/// Specialized voice-note variants in Nocturne.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum VoiceNoteKind {
    /// Standard private voice note.
    Standard,
    /// Spoken journal entry convertible into a diary entry draft.
    VoiceDiary,
    /// Voice letter addressed to a specific person.
    VoiceLetter { recipient_person_id: String },
    /// Sealed time capsule locked until `unlock_at`.
    TimeCapsule { unlock_at: DateTime<Utc> },
}

/// Structured diary draft generated from a [`VoiceNoteKind::VoiceDiary`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DiaryEntryDraft {
    pub source_voice_note_id: String,
    pub title: String,
    pub body: String,
    pub mentions: Vec<MentionSpan>,
    pub created_at: DateTime<Utc>,
}

/// Domain model for an encrypted Nocturne voice note.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct VoiceNote {
    pub id: String,
    pub kind: VoiceNoteKind,
    pub created_at: DateTime<Utc>,
    pub duration_ms: u64,
    pub encrypted_audio: EncryptedAudio,
    pub waveform_peaks: Vec<f32>,
    pub transcript: Option<String>,
    pub mentions: Vec<MentionSpan>,
    pub playback: PlaybackConfig,
    pub bookmarks: Vec<Bookmark>,
    pub trim: Option<TrimRange>,
    /// Secret Voice Vault flag (requires second-lock vault authentication).
    pub secret_vault: bool,
}

impl VoiceNote {
    /// Generate a fresh UUID string for a new voice note.
    pub fn new_id() -> String {
        Uuid::new_v4().to_string()
    }

    /// Encrypt raw audio bytes and construct a [`VoiceNote`].
    pub fn create_encrypted(
        id: impl Into<String>,
        kind: VoiceNoteKind,
        raw_audio: &[u8],
        key: &AudioKey,
        duration_ms: u64,
        created_at: DateTime<Utc>,
    ) -> Result<Self, AudioError> {
        let id = id.into();
        let encrypted_audio = encrypt_audio(key, raw_audio, id.as_bytes())?;
        Ok(Self {
            id,
            kind,
            created_at,
            duration_ms,
            encrypted_audio,
            waveform_peaks: Vec::new(),
            transcript: None,
            mentions: Vec::new(),
            playback: PlaybackConfig::default(),
            bookmarks: Vec::new(),
            trim: None,
            secret_vault: false,
        })
    }

    /// Check whether this voice note may currently be opened/played.
    /// Enforces both Time Capsule seal timestamps and Secret Voice Vault lock state.
    pub fn can_open(&self, now: DateTime<Utc>, vault_unlocked: bool) -> Result<(), AudioError> {
        if let VoiceNoteKind::TimeCapsule { unlock_at } = self.kind {
            if now < unlock_at {
                return Err(AudioError::TimeCapsuleSealed { unlock_at });
            }
        }
        if self.secret_vault && !vault_unlocked {
            return Err(AudioError::VaultLocked);
        }
        Ok(())
    }

    /// Decrypt audio bytes for playback after enforcing time-capsule and vault checks.
    pub fn decrypt_for_playback(
        &self,
        key: &AudioKey,
        now: DateTime<Utc>,
        vault_unlocked: bool,
    ) -> Result<Vec<u8>, AudioError> {
        self.can_open(now, vault_unlocked)?;
        decrypt_audio(key, &self.encrypted_audio, self.id.as_bytes())
    }

    /// Return the linked person id if this note is a [`VoiceNoteKind::VoiceLetter`].
    pub fn recipient_person_id(&self) -> Option<&str> {
        match &self.kind {
            VoiceNoteKind::VoiceLetter {
                recipient_person_id,
            } => Some(recipient_person_id.as_str()),
            _ => None,
        }
    }

    pub fn set_transcript(&mut self, text: impl Into<String>) {
        self.transcript = Some(text.into());
    }

    /// Convert a [`VoiceNoteKind::VoiceDiary`] transcript into a diary entry draft.
    pub fn to_diary_draft(&self) -> Result<DiaryEntryDraft, AudioError> {
        if self.kind != VoiceNoteKind::VoiceDiary {
            return Err(AudioError::NotAVoiceDiary);
        }
        let body = self
            .transcript
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .ok_or(AudioError::EmptyTranscript)?
            .to_string();

        let title = format!("Voice Diary — {}", self.created_at.format("%Y-%m-%d"));
        Ok(DiaryEntryDraft {
            source_voice_note_id: self.id.clone(),
            title,
            body,
            mentions: self.mentions.clone(),
            created_at: self.created_at,
        })
    }

    /// Add a bookmark validated against `duration_ms` and keep bookmarks sorted by timestamp.
    pub fn add_bookmark(&mut self, bookmark: Bookmark) -> Result<(), AudioError> {
        if bookmark.timestamp_ms > self.duration_ms {
            return Err(AudioError::BookmarkOutOfRange {
                timestamp_ms: bookmark.timestamp_ms,
                duration_ms: self.duration_ms,
            });
        }
        self.bookmarks.push(bookmark);
        self.bookmarks.sort_by_key(|b| b.timestamp_ms);
        Ok(())
    }

    pub fn remove_bookmark(&mut self, bookmark_id: &str) -> bool {
        let before = self.bookmarks.len();
        self.bookmarks.retain(|b| b.id != bookmark_id);
        self.bookmarks.len() != before
    }

    /// Apply a non-destructive trim window validated against `duration_ms`.
    pub fn set_trim(&mut self, trim: TrimRange) -> Result<(), AudioError> {
        if trim.end_ms > self.duration_ms || trim.start_ms >= trim.end_ms {
            return Err(AudioError::InvalidTrimRange {
                start_ms: trim.start_ms,
                end_ms: trim.end_ms,
                duration_ms: self.duration_ms,
            });
        }
        self.trim = Some(trim);
        Ok(())
    }

    pub fn clear_trim(&mut self) {
        self.trim = None;
    }

    /// Effective playback duration considering any active non-destructive trim.
    pub fn effective_duration_ms(&self) -> u64 {
        self.trim
            .map_or(self.duration_ms, |t| t.duration_ms())
    }
}

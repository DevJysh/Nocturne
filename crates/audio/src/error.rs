use chrono::{DateTime, Utc};
use thiserror::Error;

use crate::recorder::{RecordingGesture, RecordingState};

#[derive(Debug, Error, PartialEq)]
pub enum AudioError {
    #[error("invalid recording transition from {from:?} via {gesture:?}")]
    InvalidTransition {
        from: RecordingState,
        gesture: RecordingGesture,
    },
    #[error("audio encryption failed")]
    EncryptionFailed,
    #[error("audio decryption failed (wrong key, AAD, or tampered ciphertext)")]
    DecryptionFailed,
    #[error("time capsule is sealed until {unlock_at}")]
    TimeCapsuleSealed { unlock_at: DateTime<Utc> },
    #[error("secret voice vault is locked")]
    VaultLocked,
    #[error("voice note is not a voice diary")]
    NotAVoiceDiary,
    #[error("voice diary has no transcript to convert")]
    EmptyTranscript,
    #[error("playback speed {0} out of supported range 0.5..=2.0")]
    InvalidPlaybackSpeed(f32),
    #[error("invalid trim range {start_ms}..{end_ms} (duration {duration_ms}ms)")]
    InvalidTrimRange {
        start_ms: u64,
        end_ms: u64,
        duration_ms: u64,
    },
    #[error("bookmark timestamp {timestamp_ms}ms exceeds duration {duration_ms}ms")]
    BookmarkOutOfRange {
        timestamp_ms: u64,
        duration_ms: u64,
    },
    #[error("transcription failed: {0}")]
    TranscriptionFailed(String),
}

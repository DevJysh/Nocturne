//! Encrypted voice-note capture, waveform analysis, playback controls, and offline transcription.

pub mod crypto;
pub mod error;
pub mod model;
pub mod playback;
pub mod recorder;
pub mod transcribe;
pub mod waveform;

pub use crypto::{decrypt_audio, encrypt_audio, AudioKey, EncryptedAudio};
pub use error::AudioError;
pub use model::{DiaryEntryDraft, VoiceNote, VoiceNoteKind};
pub use playback::{
    detect_non_silent_from_envelope, detect_non_silent_ranges, Bookmark, PlaybackConfig,
    TimeRangeMs, TrimRange, MAX_PLAYBACK_SPEED, MIN_PLAYBACK_SPEED,
};
pub use recorder::{RecorderMachine, RecordingGesture, RecordingOutcome, RecordingState};
pub use transcribe::{
    link_mentions, LinkedTranscript, MentionSpan, MockTranscriber, PersonRef, Transcriber,
    Transcript,
};
pub use waveform::{analyze_pcm_f32, analyze_pcm_i16, WaveformEnvelope};

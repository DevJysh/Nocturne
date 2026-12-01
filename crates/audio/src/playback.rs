use serde::{Deserialize, Serialize};

use crate::error::AudioError;

pub const MIN_PLAYBACK_SPEED: f32 = 0.5;
pub const MAX_PLAYBACK_SPEED: f32 = 2.0;

/// Playback configuration for a voice note.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PlaybackConfig {
    /// Playback speed multiplier (`0.5..=2.0`).
    pub speed: f32,
    /// Whisper-mode EQ / soft-compression gain boost for quiet recordings.
    pub whisper_mode: bool,
    /// Whether playback skips detected silent stretches.
    pub skip_silence: bool,
}

impl Default for PlaybackConfig {
    fn default() -> Self {
        Self {
            speed: 1.0,
            whisper_mode: false,
            skip_silence: false,
        }
    }
}

impl PlaybackConfig {
    pub fn set_speed(&mut self, speed: f32) -> Result<(), AudioError> {
        if !speed.is_finite() || !(MIN_PLAYBACK_SPEED..=MAX_PLAYBACK_SPEED).contains(&speed) {
            return Err(AudioError::InvalidPlaybackSpeed(speed));
        }
        self.speed = speed;
        Ok(())
    }

    /// Extra gain in decibels when whisper mode is active.
    pub fn effective_gain_db(&self) -> f32 {
        if self.whisper_mode {
            10.0
        } else {
            0.0
        }
    }

    /// Apply whisper-mode gain with soft-limiting (`tanh`) to prevent digital clipping.
    pub fn apply_whisper_gain(&self, samples: &mut [f32]) {
        if !self.whisper_mode {
            return;
        }
        let linear_gain = 10.0_f32.powf(self.effective_gain_db() / 20.0);
        for s in samples.iter_mut() {
            *s = (*s * linear_gain).tanh().clamp(-1.0, 1.0);
        }
    }
}

/// A half-open time range in milliseconds (`[start_ms, end_ms)`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct TimeRangeMs {
    pub start_ms: u64,
    pub end_ms: u64,
}

/// Analyze normalized `f32` PCM samples and return non-silent time ranges, skipping silent
/// stretches of at least `min_silence_ms` where frame RMS falls below `threshold`.
pub fn detect_non_silent_ranges(
    samples: &[f32],
    sample_rate: u32,
    threshold: f32,
    min_silence_ms: u64,
) -> Vec<TimeRangeMs> {
    if samples.is_empty() || sample_rate == 0 {
        return Vec::new();
    }
    let frame_ms: u64 = 20;
    let frame_samples = ((sample_rate as u64 * frame_ms) / 1000).max(1) as usize;
    let mut envelope = Vec::with_capacity(samples.len().div_ceil(frame_samples));
    for chunk in samples.chunks(frame_samples) {
        let sum_sq: f32 = chunk.iter().map(|&s| s * s).sum();
        envelope.push((sum_sq / chunk.len() as f32).sqrt());
    }
    let total_ms = (samples.len() as u64 * 1000) / sample_rate as u64;
    detect_non_silent_from_envelope(&envelope, frame_ms, total_ms, threshold, min_silence_ms)
}

/// Detect non-silent ranges directly from precomputed per-frame envelope amplitudes.
pub fn detect_non_silent_from_envelope(
    envelope: &[f32],
    frame_ms: u64,
    total_ms: u64,
    threshold: f32,
    min_silence_ms: u64,
) -> Vec<TimeRangeMs> {
    if envelope.is_empty() || frame_ms == 0 {
        return Vec::new();
    }

    // Collect raw active frames.
    let mut raw: Vec<TimeRangeMs> = Vec::new();
    let mut active_start: Option<u64> = None;

    for (idx, &amp) in envelope.iter().enumerate() {
        let t_start = (idx as u64) * frame_ms;
        if amp >= threshold {
            if active_start.is_none() {
                active_start = Some(t_start);
            }
        } else if let Some(start) = active_start.take() {
            raw.push(TimeRangeMs {
                start_ms: start,
                end_ms: t_start.min(total_ms),
            });
        }
    }
    if let Some(start) = active_start {
        raw.push(TimeRangeMs {
            start_ms: start,
            end_ms: total_ms,
        });
    }

    // Merge adjacent ranges separated by less than `min_silence_ms`.
    let mut merged: Vec<TimeRangeMs> = Vec::with_capacity(raw.len());
    for range in raw {
        if let Some(last) = merged.last_mut() {
            if range.start_ms.saturating_sub(last.end_ms) < min_silence_ms {
                last.end_ms = range.end_ms;
                continue;
            }
        }
        merged.push(range);
    }
    merged
}

/// Named bookmark pointing to a moment in a voice note.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Bookmark {
    pub id: String,
    pub timestamp_ms: u64,
    pub label: String,
}

impl Bookmark {
    pub fn new(id: impl Into<String>, timestamp_ms: u64, label: impl Into<String>) -> Self {
        Self {
            id: id.into(),
            timestamp_ms,
            label: label.into(),
        }
    }
}

/// Non-destructive trim window (`start_ms..end_ms`) over the underlying encrypted audio.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct TrimRange {
    pub start_ms: u64,
    pub end_ms: u64,
}

impl TrimRange {
    pub fn new(start_ms: u64, end_ms: u64) -> Result<Self, AudioError> {
        if start_ms >= end_ms {
            return Err(AudioError::InvalidTrimRange {
                start_ms,
                end_ms,
                duration_ms: end_ms,
            });
        }
        Ok(Self { start_ms, end_ms })
    }

    pub fn duration_ms(&self) -> u64 {
        self.end_ms.saturating_sub(self.start_ms)
    }
}

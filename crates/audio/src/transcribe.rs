use serde::{Deserialize, Serialize};

use crate::error::AudioError;

/// Offline transcription output.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Transcript {
    pub text: String,
    pub language: Option<String>,
    pub confidence: f32,
}

/// Trait implemented by offline speech-to-text backends (e.g., optional sideloaded whisper.cpp).
pub trait Transcriber: Send + Sync {
    fn transcribe(&self, pcm_samples: &[f32], sample_rate: u32) -> Result<Transcript, AudioError>;
}

/// Deterministic mock/stub transcriber for tests and builds without a sideloaded model.
#[derive(Debug, Clone)]
pub struct MockTranscriber {
    canned_text: String,
    language: Option<String>,
}

impl MockTranscriber {
    pub fn with_text(text: impl Into<String>) -> Self {
        Self {
            canned_text: text.into(),
            language: Some("en".into()),
        }
    }
}

impl Transcriber for MockTranscriber {
    fn transcribe(&self, pcm_samples: &[f32], sample_rate: u32) -> Result<Transcript, AudioError> {
        if sample_rate == 0 {
            return Err(AudioError::TranscriptionFailed(
                "sample rate must be > 0".into(),
            ));
        }
        let text = if pcm_samples.is_empty() {
            String::new()
        } else {
            self.canned_text.clone()
        };
        Ok(Transcript {
            text,
            language: self.language.clone(),
            confidence: 1.0,
        })
    }
}

/// Minimal person descriptor used by the smart `@name` mention linker.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PersonRef {
    pub id: String,
    pub name: String,
    pub nicknames: Vec<String>,
}

/// A matched person mention inside a transcript.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct MentionSpan {
    pub person_id: String,
    pub canonical_name: String,
    pub matched_text: String,
    pub start: usize,
    pub end: usize,
}

/// Result of running smart `@name` mention linking over a transcript.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct LinkedTranscript {
    pub mentions: Vec<MentionSpan>,
    pub annotated_text: String,
}

fn is_word_char(c: char) -> bool {
    c.is_alphanumeric() || c == '_'
}

fn is_boundary_before(text: &str, byte_idx: usize) -> bool {
    if byte_idx == 0 {
        return true;
    }
    text[..byte_idx]
        .chars()
        .next_back()
        .is_none_or(|c| !is_word_char(c))
}

fn is_boundary_after(text: &str, byte_idx: usize) -> bool {
    if byte_idx >= text.len() {
        return true;
    }
    text[byte_idx..]
        .chars()
        .next()
        .is_none_or(|c| !is_word_char(c))
}

/// Match known people (names, nicknames, and explicit `@name` tags) in a transcript.
/// Matches are case-insensitive, word-boundary-aware, and prefer longest non-overlapping spans.
pub fn link_mentions(transcript: &str, people: &[PersonRef]) -> LinkedTranscript {
    // Build candidate patterns sorted by descending length so "Maya Lin" beats "Maya".
    let mut patterns: Vec<(String, &PersonRef)> = Vec::new();
    for person in people {
        if !person.name.trim().is_empty() {
            patterns.push((person.name.to_lowercase(), person));
        }
        for nick in &person.nicknames {
            if !nick.trim().is_empty() {
                patterns.push((nick.to_lowercase(), person));
            }
        }
    }
    patterns.sort_by_key(|a| std::cmp::Reverse(a.0.len()));

    let lower = transcript.to_lowercase();
    // Only safe to index byte offsets between `lower` and `transcript` when lengths match;
    // for ASCII/most Latin scripts they match, and we guard with `is_char_boundary`.
    let mut mentions: Vec<MentionSpan> = Vec::new();
    let mut occupied = vec![false; transcript.len()];

    for (pat, person) in &patterns {
        let mut search_from = 0;
        while search_from < lower.len() {
            let Some(rel) = lower[search_from..].find(pat.as_str()) else {
                break;
            };
            let start = search_from + rel;
            let end = start + pat.len();
            search_from = start + pat.len().max(1);

            if end > transcript.len()
                || !transcript.is_char_boundary(start)
                || !transcript.is_char_boundary(end)
            {
                continue;
            }
            if !is_boundary_before(transcript, start) || !is_boundary_after(transcript, end) {
                continue;
            }
            // Include a leading '@' if already present so we don't produce "@@Leo".
            let span_start = if start > 0 && transcript.as_bytes()[start - 1] == b'@' {
                start - 1
            } else {
                start
            };
            if occupied[span_start..end].iter().any(|&used| used) {
                continue;
            }
            for flag in &mut occupied[span_start..end] {
                *flag = true;
            }
            mentions.push(MentionSpan {
                person_id: person.id.clone(),
                canonical_name: person.name.clone(),
                matched_text: transcript[start..end].to_string(),
                start: span_start,
                end,
            });
        }
    }

    mentions.sort_by_key(|m| m.start);

    let mut annotated = String::with_capacity(transcript.len() + mentions.len() * 4);
    let mut cursor = 0;
    for m in &mentions {
        annotated.push_str(&transcript[cursor..m.start]);
        annotated.push('@');
        annotated.push_str(&m.canonical_name);
        cursor = m.end;
    }
    annotated.push_str(&transcript[cursor..]);

    LinkedTranscript {
        mentions,
        annotated_text: annotated,
    }
}

use serde::{Deserialize, Serialize};

use crate::error::AudioError;

/// Recording lifecycle states matching hold-to-record, swipe-up-to-lock, swipe-left-to-cancel.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum RecordingState {
    Idle,
    Recording,
    Locked,
    Cancelled,
}

/// User gesture or control event driving the recording state machine.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum RecordingGesture {
    /// Finger pressed and held on the record button.
    HoldStart,
    /// Finger swiped upward to lock hands-free recording.
    SwipeUpLock,
    /// Finger swiped left (or cancel tapped while locked) to discard.
    SwipeLeftCancel,
    /// Finger released while in hold-to-record mode.
    Release,
    /// Stop button tapped while in locked mode.
    StopLocked,
    /// Acknowledge cancelled state and return to idle.
    Reset,
}

/// Result of applying a [`RecordingGesture`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RecordingOutcome {
    InProgress(RecordingState),
    Finished,
    Discarded,
}

/// Deterministic state machine for voice-note capture gestures.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RecorderMachine {
    state: RecordingState,
}

impl Default for RecorderMachine {
    fn default() -> Self {
        Self::new()
    }
}

impl RecorderMachine {
    pub fn new() -> Self {
        Self {
            state: RecordingState::Idle,
        }
    }

    pub fn state(&self) -> RecordingState {
        self.state
    }

    pub fn apply(&mut self, gesture: RecordingGesture) -> Result<RecordingOutcome, AudioError> {
        use RecordingGesture::*;
        use RecordingState::*;

        match (self.state, gesture) {
            (Idle, HoldStart) => {
                self.state = Recording;
                Ok(RecordingOutcome::InProgress(Recording))
            }
            (Recording, SwipeUpLock) => {
                self.state = Locked;
                Ok(RecordingOutcome::InProgress(Locked))
            }
            (Recording, SwipeLeftCancel) | (Locked, SwipeLeftCancel) => {
                self.state = Cancelled;
                Ok(RecordingOutcome::Discarded)
            }
            (Recording, Release) | (Locked, StopLocked) => {
                self.state = Idle;
                Ok(RecordingOutcome::Finished)
            }
            (Cancelled, Reset) => {
                self.state = Idle;
                Ok(RecordingOutcome::InProgress(Idle))
            }
            (from, gesture) => Err(AudioError::InvalidTransition { from, gesture }),
        }
    }
}

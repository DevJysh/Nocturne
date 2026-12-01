//! Shared data types and error definitions for Nocturne's platform abstraction.

use serde::{Deserialize, Serialize};
use thiserror::Error;
use zeroize::Zeroize;

#[derive(Debug, Error)]
pub enum PlatformError {
    #[error("biometric authentication unavailable: {0}")]
    BiometricUnavailable(String),

    #[error("biometric authentication failed: {0}")]
    BiometricFailed(String),

    #[error("keystore operation failed: {0}")]
    Keystore(String),

    #[error("window security flag error: {0}")]
    SecureWindow(String),

    #[error("notification scheduling failed: {0}")]
    Notification(String),

    #[error("permission request failed: {0}")]
    Permission(String),

    #[error("file picker error: {0}")]
    FilePicker(String),

    #[error("JNI bridge error: {0}")]
    Jni(String),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum BiometricStatus {
    Available,
    NotEnrolled,
    HardwareUnavailable,
    Unsupported,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct BiometricPromptRequest {
    pub title: String,
    pub subtitle: Option<String>,
    pub negative_button_text: String,
    /// When false (default), requires strong biometric (Class 3) without silent fallback.
    pub allow_device_credential: bool,
}

impl Default for BiometricPromptRequest {
    fn default() -> Self {
        Self {
            title: "Unlock Nocturne".into(),
            subtitle: Some("Verify your identity to open your private sanctuary".into()),
            negative_button_text: "Use PIN".into(),
            allow_device_credential: false,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum BiometricOutcome {
    Authenticated,
    Cancelled,
    UseFallbackPin,
    Failed,
    Lockout,
}

/// Encrypted key blob produced by Android Keystore (AES-GCM / StrongBox) or desktop mock.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct WrappedKey {
    pub key_alias: String,
    pub ciphertext: Vec<u8>,
    pub nonce: Vec<u8>,
    pub strongbox_backed: bool,
}

impl Drop for WrappedKey {
    fn drop(&mut self) {
        self.ciphertext.zeroize();
        self.nonce.zeroize();
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum NotificationChannel {
    EventReminder,
    BackupReminder,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct NotificationRequest {
    pub id: String,
    pub trigger_at_epoch_ms: i64,
    pub channel: NotificationChannel,
    pub title: String,
    pub body: String,
    /// Security default: hide sensitive content on lock screen / notification shade.
    pub hide_content_on_lockscreen: bool,
}

impl NotificationRequest {
    /// Creates a notification request with lock-screen content hidden by default.
    pub fn new(
        id: impl Into<String>,
        trigger_at_epoch_ms: i64,
        channel: NotificationChannel,
        title: impl Into<String>,
        body: impl Into<String>,
    ) -> Self {
        Self {
            id: id.into(),
            trigger_at_epoch_ms,
            channel,
            title: title.into(),
            body: body.into(),
            hide_content_on_lockscreen: true,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum PermissionStatus {
    NotRequested,
    Granted,
    Denied,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum FilePickerFilter {
    Images,
    BackupArchive,
    WhisperModel,
    Any,
}

impl FilePickerFilter {
    pub fn mime_types(&self) -> &'static [&'static str] {
        match self {
            FilePickerFilter::Images => &["image/jpeg", "image/png", "image/webp"],
            FilePickerFilter::BackupArchive => &["application/octet-stream"],
            FilePickerFilter::WhisperModel => &["application/octet-stream"],
            FilePickerFilter::Any => &["*/*"],
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PickedFile {
    pub display_name: String,
    pub mime_type: String,
    pub bytes: Vec<u8>,
}

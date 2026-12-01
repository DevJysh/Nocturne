//! Platform abstraction for Nocturne.
//!
//! Defines [`PlatformServices`] for Android-specific capabilities (biometrics,
//! Android Keystore / StrongBox key wrapping, `FLAG_SECURE`, private local
//! notifications, on-demand microphone permission, and SAF file picking) along
//! with [`MockPlatform`] for desktop builds and automated tests.

pub mod mock;
pub mod types;

#[cfg(target_os = "android")]
pub mod android;

use std::path::PathBuf;
use zeroize::Zeroizing;

pub use mock::MockPlatform;
pub use types::{
    BiometricOutcome, BiometricPromptRequest, BiometricStatus, FilePickerFilter,
    NotificationChannel, NotificationRequest, PermissionStatus, PickedFile, PlatformError,
    WrappedKey,
};

/// Abstraction over OS-level security and device capabilities.
pub trait PlatformServices: Send + Sync {
    // --- Biometric authentication ---
    fn is_biometric_available(&self) -> BiometricStatus;
    fn authenticate_biometric(
        &self,
        prompt: &BiometricPromptRequest,
    ) -> Result<BiometricOutcome, PlatformError>;

    // --- Android Keystore / StrongBox key wrapping ---
    fn is_strongbox_available(&self) -> bool;
    fn wrap_key(&self, key_alias: &str, plaintext_key: &[u8]) -> Result<WrappedKey, PlatformError>;
    fn unwrap_key(
        &self,
        key_alias: &str,
        wrapped: &WrappedKey,
    ) -> Result<Zeroizing<Vec<u8>>, PlatformError>;
    fn delete_key(&self, key_alias: &str) -> Result<(), PlatformError>;

    // --- Window privacy (FLAG_SECURE: no screenshots, hidden in recents) ---
    fn set_secure_window(&self, enabled: bool) -> Result<(), PlatformError>;
    fn is_secure_window_enabled(&self) -> bool;

    // --- Local notifications (content hidden on lock screen by default) ---
    fn schedule_notification(&self, req: &NotificationRequest) -> Result<(), PlatformError>;
    fn cancel_notification(&self, id: &str) -> Result<(), PlatformError>;

    // --- Microphone permission (requested on demand only, never at startup) ---
    fn mic_permission_status(&self) -> PermissionStatus;
    fn request_mic_permission(&self) -> Result<PermissionStatus, PlatformError>;

    // --- Storage Access Framework file picker ---
    fn pick_file(&self, filter: FilePickerFilter) -> Result<Option<PickedFile>, PlatformError>;
    fn save_file(
        &self,
        suggested_name: &str,
        mime_type: &str,
        bytes: &[u8],
    ) -> Result<Option<String>, PlatformError>;

    // --- Private app storage directory ---
    fn app_data_dir(&self) -> PathBuf;
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mock_platform_security_defaults() {
        let plat = MockPlatform::default();
        assert!(plat.is_secure_window_enabled());
        assert_eq!(plat.mic_permission_status(), PermissionStatus::NotRequested);
        assert_eq!(plat.is_biometric_available(), BiometricStatus::Available);
    }

    #[test]
    fn biometric_prompt_defaults_and_outcomes() {
        let plat = MockPlatform::default();
        let req = BiometricPromptRequest::default();
        assert!(!req.allow_device_credential);

        assert_eq!(
            plat.authenticate_biometric(&req).unwrap(),
            BiometricOutcome::Authenticated
        );

        plat.set_next_biometric_outcome(BiometricOutcome::UseFallbackPin);
        assert_eq!(
            plat.authenticate_biometric(&req).unwrap(),
            BiometricOutcome::UseFallbackPin
        );

        plat.set_biometric_status(BiometricStatus::NotEnrolled);
        assert!(matches!(
            plat.authenticate_biometric(&req),
            Err(PlatformError::BiometricUnavailable(_))
        ));
    }

    #[test]
    fn key_wrap_unwrap_and_tamper_detection() {
        let plat = MockPlatform::default();
        plat.set_strongbox_available(true);
        let secret = [0x42u8; 32];

        let mut wrapped = plat.wrap_key("nocturne_db_key", &secret).unwrap();
        assert!(wrapped.strongbox_backed);
        assert_ne!(wrapped.ciphertext.as_slice(), &secret);

        let unwrapped = plat.unwrap_key("nocturne_db_key", &wrapped).unwrap();
        assert_eq!(unwrapped.as_slice(), &secret);

        // Wrong alias must fail
        assert!(plat.unwrap_key("other_alias", &wrapped).is_err());

        // Tampered ciphertext must fail AEAD authentication
        wrapped.ciphertext[0] ^= 0xFF;
        assert!(plat.unwrap_key("nocturne_db_key", &wrapped).is_err());

        // Deleted key must fail unwrap
        let wrapped2 = plat.wrap_key("nocturne_db_key", &secret).unwrap();
        plat.delete_key("nocturne_db_key").unwrap();
        assert!(plat.unwrap_key("nocturne_db_key", &wrapped2).is_err());
    }

    #[test]
    fn notification_hides_content_by_default() {
        let plat = MockPlatform::default();
        let req = NotificationRequest::new(
            "bday-1",
            1_800_000_000_000,
            NotificationChannel::EventReminder,
            "Alex's Birthday",
            "Tomorrow!",
        );
        assert!(req.hide_content_on_lockscreen);

        plat.schedule_notification(&req).unwrap();
        assert_eq!(plat.scheduled_notifications().len(), 1);

        plat.cancel_notification("bday-1").unwrap();
        assert!(plat.scheduled_notifications().is_empty());
    }

    #[test]
    fn mic_permission_is_on_demand() {
        let plat = MockPlatform::default();
        assert_eq!(plat.mic_permission_status(), PermissionStatus::NotRequested);

        plat.set_grant_mic_on_request(false);
        assert_eq!(
            plat.request_mic_permission().unwrap(),
            PermissionStatus::Denied
        );
        assert_eq!(plat.mic_permission_status(), PermissionStatus::Denied);

        plat.set_grant_mic_on_request(true);
        assert_eq!(
            plat.request_mic_permission().unwrap(),
            PermissionStatus::Granted
        );
        assert_eq!(plat.mic_permission_status(), PermissionStatus::Granted);
    }

    #[test]
    fn file_picker_and_save_roundtrip() {
        let plat = MockPlatform::default();
        assert!(plat.pick_file(FilePickerFilter::Images).unwrap().is_none());

        plat.set_next_picked_file(Some(PickedFile {
            display_name: "feather.png".into(),
            mime_type: "image/png".into(),
            bytes: vec![1, 2, 3, 4],
        }));

        let picked = plat.pick_file(FilePickerFilter::Images).unwrap().unwrap();
        assert_eq!(picked.display_name, "feather.png");
        assert_eq!(picked.bytes, vec![1, 2, 3, 4]);

        let uri = plat
            .save_file("backup.nocturne", "application/octet-stream", &[9, 8, 7])
            .unwrap()
            .unwrap();
        assert!(uri.contains("backup.nocturne"));
        assert_eq!(plat.saved_files().len(), 1);
    }
}

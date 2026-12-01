//! Desktop / test mock implementation of [`PlatformServices`].
//! Uses real XChaCha20-Poly1305 encryption in memory to validate key-wrapping behavior.

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::Mutex;

use chacha20poly1305::aead::{Aead, KeyInit, Payload};
use chacha20poly1305::{XChaCha20Poly1305, XNonce};
use rand::RngCore;
use zeroize::Zeroizing;

use crate::types::{
    BiometricOutcome, BiometricPromptRequest, BiometricStatus, FilePickerFilter,
    NotificationRequest, PermissionStatus, PickedFile, PlatformError, WrappedKey,
};
use crate::PlatformServices;

#[derive(Debug)]
struct MockState {
    biometric_status: BiometricStatus,
    next_biometric_outcome: BiometricOutcome,
    strongbox_available: bool,
    secure_window_enabled: bool,
    mic_permission: PermissionStatus,
    grant_mic_on_request: bool,
    master_keys: HashMap<String, Zeroizing<[u8; 32]>>,
    notifications: HashMap<String, NotificationRequest>,
    next_picked_file: Option<PickedFile>,
    saved_files: Vec<(String, String, Vec<u8>)>,
}

/// Deterministic, thread-safe mock implementation of [`PlatformServices`] for desktop and unit tests.
pub struct MockPlatform {
    data_dir: PathBuf,
    state: Mutex<MockState>,
}

impl Default for MockPlatform {
    fn default() -> Self {
        Self::new(std::env::temp_dir().join("nocturne-mock"))
    }
}

impl MockPlatform {
    pub fn new(data_dir: PathBuf) -> Self {
        Self {
            data_dir,
            state: Mutex::new(MockState {
                biometric_status: BiometricStatus::Available,
                next_biometric_outcome: BiometricOutcome::Authenticated,
                strongbox_available: false,
                // Security-by-default: FLAG_SECURE enabled from launch.
                secure_window_enabled: true,
                // Mic permission is never granted until explicitly requested.
                mic_permission: PermissionStatus::NotRequested,
                grant_mic_on_request: true,
                master_keys: HashMap::new(),
                notifications: HashMap::new(),
                next_picked_file: None,
                saved_files: Vec::new(),
            }),
        }
    }

    pub fn set_biometric_status(&self, status: BiometricStatus) {
        self.state.lock().unwrap().biometric_status = status;
    }

    pub fn set_next_biometric_outcome(&self, outcome: BiometricOutcome) {
        self.state.lock().unwrap().next_biometric_outcome = outcome;
    }

    pub fn set_strongbox_available(&self, available: bool) {
        self.state.lock().unwrap().strongbox_available = available;
    }

    pub fn set_grant_mic_on_request(&self, grant: bool) {
        self.state.lock().unwrap().grant_mic_on_request = grant;
    }

    pub fn set_next_picked_file(&self, file: Option<PickedFile>) {
        self.state.lock().unwrap().next_picked_file = file;
    }

    pub fn scheduled_notifications(&self) -> Vec<NotificationRequest> {
        self.state
            .lock()
            .unwrap()
            .notifications
            .values()
            .cloned()
            .collect()
    }

    pub fn saved_files(&self) -> Vec<(String, String, Vec<u8>)> {
        self.state.lock().unwrap().saved_files.clone()
    }
}

impl PlatformServices for MockPlatform {
    fn is_biometric_available(&self) -> BiometricStatus {
        self.state.lock().unwrap().biometric_status
    }

    fn authenticate_biometric(
        &self,
        _prompt: &BiometricPromptRequest,
    ) -> Result<BiometricOutcome, PlatformError> {
        let state = self.state.lock().unwrap();
        if state.biometric_status != BiometricStatus::Available {
            return Err(PlatformError::BiometricUnavailable(format!(
                "{:?}",
                state.biometric_status
            )));
        }
        Ok(state.next_biometric_outcome)
    }

    fn is_strongbox_available(&self) -> bool {
        self.state.lock().unwrap().strongbox_available
    }

    fn wrap_key(&self, key_alias: &str, plaintext_key: &[u8]) -> Result<WrappedKey, PlatformError> {
        if key_alias.is_empty() {
            return Err(PlatformError::Keystore("key alias must not be empty".into()));
        }
        if plaintext_key.is_empty() {
            return Err(PlatformError::Keystore(
                "plaintext key must not be empty".into(),
            ));
        }

        let mut state = self.state.lock().unwrap();
        let strongbox = state.strongbox_available;
        let master_key = state
            .master_keys
            .entry(key_alias.to_string())
            .or_insert_with(|| {
                let mut key = Zeroizing::new([0u8; 32]);
                rand::thread_rng().fill_bytes(&mut *key);
                key
            });

        let cipher = XChaCha20Poly1305::new((&**master_key).into());
        let mut nonce_bytes = [0u8; 24];
        rand::thread_rng().fill_bytes(&mut nonce_bytes);
        let nonce = XNonce::from_slice(&nonce_bytes);

        let ciphertext = cipher
            .encrypt(
                nonce,
                Payload {
                    msg: plaintext_key,
                    aad: key_alias.as_bytes(),
                },
            )
            .map_err(|e| PlatformError::Keystore(format!("mock wrap failed: {e}")))?;

        Ok(WrappedKey {
            key_alias: key_alias.to_string(),
            ciphertext,
            nonce: nonce_bytes.to_vec(),
            strongbox_backed: strongbox,
        })
    }

    fn unwrap_key(
        &self,
        key_alias: &str,
        wrapped: &WrappedKey,
    ) -> Result<Zeroizing<Vec<u8>>, PlatformError> {
        if wrapped.key_alias != key_alias {
            return Err(PlatformError::Keystore("key alias mismatch".into()));
        }
        if wrapped.nonce.len() != 24 {
            return Err(PlatformError::Keystore("invalid wrapped key nonce length".into()));
        }

        let state = self.state.lock().unwrap();
        let master_key = state
            .master_keys
            .get(key_alias)
            .ok_or_else(|| PlatformError::Keystore(format!("unknown key alias: {key_alias}")))?;

        let cipher = XChaCha20Poly1305::new((&**master_key).into());
        let nonce = XNonce::from_slice(&wrapped.nonce);
        let plaintext = cipher
            .decrypt(
                nonce,
                Payload {
                    msg: &wrapped.ciphertext,
                    aad: key_alias.as_bytes(),
                },
            )
            .map_err(|_| PlatformError::Keystore("decryption/authentication failed".into()))?;

        Ok(Zeroizing::new(plaintext))
    }

    fn delete_key(&self, key_alias: &str) -> Result<(), PlatformError> {
        self.state.lock().unwrap().master_keys.remove(key_alias);
        Ok(())
    }

    fn set_secure_window(&self, enabled: bool) -> Result<(), PlatformError> {
        self.state.lock().unwrap().secure_window_enabled = enabled;
        Ok(())
    }

    fn is_secure_window_enabled(&self) -> bool {
        self.state.lock().unwrap().secure_window_enabled
    }

    fn schedule_notification(&self, req: &NotificationRequest) -> Result<(), PlatformError> {
        if req.id.is_empty() {
            return Err(PlatformError::Notification(
                "notification id must not be empty".into(),
            ));
        }
        self.state
            .lock()
            .unwrap()
            .notifications
            .insert(req.id.clone(), req.clone());
        Ok(())
    }

    fn cancel_notification(&self, id: &str) -> Result<(), PlatformError> {
        self.state.lock().unwrap().notifications.remove(id);
        Ok(())
    }

    fn mic_permission_status(&self) -> PermissionStatus {
        self.state.lock().unwrap().mic_permission
    }

    fn request_mic_permission(&self) -> Result<PermissionStatus, PlatformError> {
        let mut state = self.state.lock().unwrap();
        let next = if state.grant_mic_on_request {
            PermissionStatus::Granted
        } else {
            PermissionStatus::Denied
        };
        state.mic_permission = next;
        Ok(next)
    }

    fn pick_file(&self, _filter: FilePickerFilter) -> Result<Option<PickedFile>, PlatformError> {
        Ok(self.state.lock().unwrap().next_picked_file.take())
    }

    fn save_file(
        &self,
        suggested_name: &str,
        mime_type: &str,
        bytes: &[u8],
    ) -> Result<Option<String>, PlatformError> {
        let mut state = self.state.lock().unwrap();
        let uri = format!("mock://saved/{suggested_name}");
        state.saved_files.push((
            suggested_name.to_string(),
            mime_type.to_string(),
            bytes.to_vec(),
        ));
        Ok(Some(uri))
    }

    fn app_data_dir(&self) -> PathBuf {
        self.data_dir.clone()
    }
}

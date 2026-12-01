//! Android JNI platform implementation bridging Rust to `com.nocturne.app.NocturnePlatformBridge`.

use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};

use jni::objects::{GlobalRef, JByteArray, JObject, JString, JValue};
use jni::JavaVM;
use zeroize::Zeroizing;

use crate::types::{
    BiometricOutcome, BiometricPromptRequest, BiometricStatus, FilePickerFilter,
    NotificationChannel, NotificationRequest, PermissionStatus, PickedFile, PlatformError,
    WrappedKey,
};
use crate::PlatformServices;

pub struct AndroidPlatform {
    vm: JavaVM,
    bridge: GlobalRef,
    data_dir: PathBuf,
    secure_window_enabled: AtomicBool,
}

impl AndroidPlatform {
    /// Creates an [`AndroidPlatform`] bound to an instance of `com.nocturne.app.NocturnePlatformBridge`.
    pub fn new(vm: JavaVM, bridge: GlobalRef, data_dir: PathBuf) -> Self {
        Self {
            vm,
            bridge,
            data_dir,
            secure_window_enabled: AtomicBool::new(true),
        }
    }

    fn with_env<T, F>(&self, f: F) -> Result<T, PlatformError>
    where
        F: FnOnce(&mut jni::JNIEnv<'_>) -> Result<T, PlatformError>,
    {
        let mut env = self
            .vm
            .attach_current_thread()
            .map_err(|e| PlatformError::Jni(format!("attach_current_thread failed: {e}")))?;
        f(&mut env)
    }
}

impl PlatformServices for AndroidPlatform {
    fn is_biometric_available(&self) -> BiometricStatus {
        self.with_env(|env| {
            let code = env
                .call_method(self.bridge.as_obj(), "getBiometricStatus", "()I", &[])
                .and_then(|v| v.i())
                .map_err(|e| PlatformError::Jni(e.to_string()))?;
            Ok(match code {
                0 => BiometricStatus::Available,
                1 => BiometricStatus::NotEnrolled,
                2 => BiometricStatus::HardwareUnavailable,
                _ => BiometricStatus::Unsupported,
            })
        })
        .unwrap_or(BiometricStatus::Unsupported)
    }

    fn authenticate_biometric(
        &self,
        prompt: &BiometricPromptRequest,
    ) -> Result<BiometricOutcome, PlatformError> {
        self.with_env(|env| {
            let title = env
                .new_string(&prompt.title)
                .map_err(|e| PlatformError::Jni(e.to_string()))?;
            let subtitle = env
                .new_string(prompt.subtitle.as_deref().unwrap_or(""))
                .map_err(|e| PlatformError::Jni(e.to_string()))?;
            let negative = env
                .new_string(&prompt.negative_button_text)
                .map_err(|e| PlatformError::Jni(e.to_string()))?;

            let code = env
                .call_method(
                    self.bridge.as_obj(),
                    "authenticateBiometricBlocking",
                    "(Ljava/lang/String;Ljava/lang/String;Ljava/lang/String;Z)I",
                    &[
                        JValue::Object(&title),
                        JValue::Object(&subtitle),
                        JValue::Object(&negative),
                        JValue::Bool(u8::from(prompt.allow_device_credential)),
                    ],
                )
                .and_then(|v| v.i())
                .map_err(|e| PlatformError::BiometricFailed(e.to_string()))?;

            Ok(match code {
                0 => BiometricOutcome::Authenticated,
                1 => BiometricOutcome::Cancelled,
                2 => BiometricOutcome::UseFallbackPin,
                4 => BiometricOutcome::Lockout,
                _ => BiometricOutcome::Failed,
            })
        })
    }

    fn is_strongbox_available(&self) -> bool {
        self.with_env(|env| {
            env.call_method(self.bridge.as_obj(), "isStrongBoxAvailable", "()Z", &[])
                .and_then(|v| v.z())
                .map_err(|e| PlatformError::Jni(e.to_string()))
        })
        .unwrap_or(false)
    }

    fn wrap_key(&self, key_alias: &str, plaintext_key: &[u8]) -> Result<WrappedKey, PlatformError> {
        self.with_env(|env| {
            let alias = env
                .new_string(key_alias)
                .map_err(|e| PlatformError::Jni(e.to_string()))?;
            let input = env
                .byte_array_from_slice(plaintext_key)
                .map_err(|e| PlatformError::Jni(e.to_string()))?;

            // Kotlin returns [nonce_len (1 byte) | nonce | ciphertext]
            let obj = env
                .call_method(
                    self.bridge.as_obj(),
                    "wrapKey",
                    "(Ljava/lang/String;[B)[B",
                    &[JValue::Object(&alias), JValue::Object(&input)],
                )
                .and_then(|v| v.l())
                .map_err(|e| PlatformError::Keystore(e.to_string()))?;

            if obj.is_null() {
                return Err(PlatformError::Keystore("wrapKey returned null".into()));
            }
            let arr = JByteArray::from(obj);
            let packed = env
                .convert_byte_array(arr)
                .map_err(|e| PlatformError::Keystore(e.to_string()))?;
            if packed.len() < 2 {
                return Err(PlatformError::Keystore("invalid wrapped blob".into()));
            }
            let nonce_len = packed[0] as usize;
            if packed.len() < 1 + nonce_len {
                return Err(PlatformError::Keystore("truncated wrapped blob".into()));
            }
            let nonce = packed[1..1 + nonce_len].to_vec();
            let ciphertext = packed[1 + nonce_len..].to_vec();
            let strongbox_backed = self.is_strongbox_available();

            Ok(WrappedKey {
                key_alias: key_alias.to_string(),
                ciphertext,
                nonce,
                strongbox_backed,
            })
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
        self.with_env(|env| {
            let alias = env
                .new_string(key_alias)
                .map_err(|e| PlatformError::Jni(e.to_string()))?;
            let nonce = env
                .byte_array_from_slice(&wrapped.nonce)
                .map_err(|e| PlatformError::Jni(e.to_string()))?;
            let ciphertext = env
                .byte_array_from_slice(&wrapped.ciphertext)
                .map_err(|e| PlatformError::Jni(e.to_string()))?;

            let obj = env
                .call_method(
                    self.bridge.as_obj(),
                    "unwrapKey",
                    "(Ljava/lang/String;[B[B)[B",
                    &[
                        JValue::Object(&alias),
                        JValue::Object(&nonce),
                        JValue::Object(&ciphertext),
                    ],
                )
                .and_then(|v| v.l())
                .map_err(|e| PlatformError::Keystore(e.to_string()))?;

            if obj.is_null() {
                return Err(PlatformError::Keystore("unwrapKey returned null".into()));
            }
            let arr = JByteArray::from(obj);
            let plaintext = env
                .convert_byte_array(arr)
                .map_err(|e| PlatformError::Keystore(e.to_string()))?;
            Ok(Zeroizing::new(plaintext))
        })
    }

    fn delete_key(&self, key_alias: &str) -> Result<(), PlatformError> {
        self.with_env(|env| {
            let alias = env
                .new_string(key_alias)
                .map_err(|e| PlatformError::Jni(e.to_string()))?;
            env.call_method(
                self.bridge.as_obj(),
                "deleteKey",
                "(Ljava/lang/String;)V",
                &[JValue::Object(&alias)],
            )
            .map_err(|e| PlatformError::Keystore(e.to_string()))?;
            Ok(())
        })
    }

    fn set_secure_window(&self, enabled: bool) -> Result<(), PlatformError> {
        self.with_env(|env| {
            env.call_method(
                self.bridge.as_obj(),
                "setSecureWindow",
                "(Z)V",
                &[JValue::Bool(u8::from(enabled))],
            )
            .map_err(|e| PlatformError::SecureWindow(e.to_string()))?;
            self.secure_window_enabled.store(enabled, Ordering::SeqCst);
            Ok(())
        })
    }

    fn is_secure_window_enabled(&self) -> bool {
        self.secure_window_enabled.load(Ordering::SeqCst)
    }

    fn schedule_notification(&self, req: &NotificationRequest) -> Result<(), PlatformError> {
        self.with_env(|env| {
            let id = env
                .new_string(&req.id)
                .map_err(|e| PlatformError::Jni(e.to_string()))?;
            let channel = env
                .new_string(match req.channel {
                    NotificationChannel::EventReminder => "event_reminders",
                    NotificationChannel::BackupReminder => "backup_reminders",
                })
                .map_err(|e| PlatformError::Jni(e.to_string()))?;
            let title = env
                .new_string(&req.title)
                .map_err(|e| PlatformError::Jni(e.to_string()))?;
            let body = env
                .new_string(&req.body)
                .map_err(|e| PlatformError::Jni(e.to_string()))?;

            env.call_method(
                self.bridge.as_obj(),
                "scheduleNotification",
                "(Ljava/lang/String;JLjava/lang/String;Ljava/lang/String;Ljava/lang/String;Z)V",
                &[
                    JValue::Object(&id),
                    JValue::Long(req.trigger_at_epoch_ms),
                    JValue::Object(&channel),
                    JValue::Object(&title),
                    JValue::Object(&body),
                    JValue::Bool(u8::from(req.hide_content_on_lockscreen)),
                ],
            )
            .map_err(|e| PlatformError::Notification(e.to_string()))?;
            Ok(())
        })
    }

    fn cancel_notification(&self, id: &str) -> Result<(), PlatformError> {
        self.with_env(|env| {
            let jid = env
                .new_string(id)
                .map_err(|e| PlatformError::Jni(e.to_string()))?;
            env.call_method(
                self.bridge.as_obj(),
                "cancelNotification",
                "(Ljava/lang/String;)V",
                &[JValue::Object(&jid)],
            )
            .map_err(|e| PlatformError::Notification(e.to_string()))?;
            Ok(())
        })
    }

    fn mic_permission_status(&self) -> PermissionStatus {
        self.with_env(|env| {
            let code = env
                .call_method(self.bridge.as_obj(), "getMicPermissionStatus", "()I", &[])
                .and_then(|v| v.i())
                .map_err(|e| PlatformError::Jni(e.to_string()))?;
            Ok(match code {
                1 => PermissionStatus::Granted,
                2 => PermissionStatus::Denied,
                _ => PermissionStatus::NotRequested,
            })
        })
        .unwrap_or(PermissionStatus::NotRequested)
    }

    fn request_mic_permission(&self) -> Result<PermissionStatus, PlatformError> {
        self.with_env(|env| {
            let code = env
                .call_method(
                    self.bridge.as_obj(),
                    "requestMicPermissionBlocking",
                    "()I",
                    &[],
                )
                .and_then(|v| v.i())
                .map_err(|e| PlatformError::Permission(e.to_string()))?;
            Ok(match code {
                1 => PermissionStatus::Granted,
                2 => PermissionStatus::Denied,
                _ => PermissionStatus::NotRequested,
            })
        })
    }

    fn pick_file(&self, filter: FilePickerFilter) -> Result<Option<PickedFile>, PlatformError> {
        self.with_env(|env| {
            let mime_csv = filter.mime_types().join(",");
            let mime = env
                .new_string(&mime_csv)
                .map_err(|e| PlatformError::Jni(e.to_string()))?;
            let bytes_obj = env
                .call_method(
                    self.bridge.as_obj(),
                    "pickFileBlocking",
                    "(Ljava/lang/String;)[B",
                    &[JValue::Object(&mime)],
                )
                .and_then(|v| v.l())
                .map_err(|e| PlatformError::FilePicker(e.to_string()))?;

            if bytes_obj.is_null() {
                return Ok(None);
            }
            let bytes = env
                .convert_byte_array(JByteArray::from(bytes_obj))
                .map_err(|e| PlatformError::FilePicker(e.to_string()))?;

            let name_obj = env
                .call_method(
                    self.bridge.as_obj(),
                    "getLastPickedFileName",
                    "()Ljava/lang/String;",
                    &[],
                )
                .and_then(|v| v.l())
                .unwrap_or_else(|_| JObject::null());

            let display_name = if name_obj.is_null() {
                "attachment".to_string()
            } else {
                let jstr = JString::from(name_obj);
                env.get_string(&jstr)
                    .map(|s| s.into())
                    .unwrap_or_else(|_| "attachment".to_string())
            };

            Ok(Some(PickedFile {
                display_name,
                mime_type: filter.mime_types()[0].to_string(),
                bytes,
            }))
        })
    }

    fn save_file(
        &self,
        suggested_name: &str,
        mime_type: &str,
        bytes: &[u8],
    ) -> Result<Option<String>, PlatformError> {
        self.with_env(|env| {
            let name = env
                .new_string(suggested_name)
                .map_err(|e| PlatformError::Jni(e.to_string()))?;
            let mime = env
                .new_string(mime_type)
                .map_err(|e| PlatformError::Jni(e.to_string()))?;
            let payload = env
                .byte_array_from_slice(bytes)
                .map_err(|e| PlatformError::Jni(e.to_string()))?;

            let uri_obj = env
                .call_method(
                    self.bridge.as_obj(),
                    "saveFileBlocking",
                    "(Ljava/lang/String;Ljava/lang/String;[B)Ljava/lang/String;",
                    &[
                        JValue::Object(&name),
                        JValue::Object(&mime),
                        JValue::Object(&payload),
                    ],
                )
                .and_then(|v| v.l())
                .map_err(|e| PlatformError::FilePicker(e.to_string()))?;

            if uri_obj.is_null() {
                return Ok(None);
            }
            let jstr = JString::from(uri_obj);
            let uri: String = env
                .get_string(&jstr)
                .map(|s| s.into())
                .map_err(|e| PlatformError::FilePicker(e.to_string()))?;
            Ok(Some(uri))
        })
    }

    fn app_data_dir(&self) -> PathBuf {
        self.data_dir.clone()
    }
}

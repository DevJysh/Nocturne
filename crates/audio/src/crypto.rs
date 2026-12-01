use chacha20poly1305::aead::{Aead, KeyInit, Payload};
use chacha20poly1305::{XChaCha20Poly1305, XNonce};
use rand::RngCore;
use serde::{Deserialize, Serialize};
use zeroize::{Zeroize, ZeroizeOnDrop};

use crate::error::AudioError;

/// 256-bit symmetric key for encrypting voice notes at rest.
/// Zeroized automatically on drop; intentionally omits raw key material from `Debug`.
#[derive(Zeroize, ZeroizeOnDrop)]
pub struct AudioKey([u8; 32]);

impl std::fmt::Debug for AudioKey {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("AudioKey([REDACTED])")
    }
}

impl AudioKey {
    pub fn from_bytes(bytes: [u8; 32]) -> Self {
        Self(bytes)
    }

    /// Generate a fresh random 256-bit key using the OS CSPRNG.
    pub fn generate() -> Self {
        let mut bytes = [0u8; 32];
        rand::rngs::OsRng.fill_bytes(&mut bytes);
        Self(bytes)
    }

    pub fn as_bytes(&self) -> &[u8; 32] {
        &self.0
    }
}

/// Encrypted audio blob stored at rest (XChaCha20-Poly1305 with 192-bit random nonce).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct EncryptedAudio {
    pub nonce: [u8; 24],
    pub ciphertext: Vec<u8>,
}

/// Encrypt raw audio bytes with XChaCha20-Poly1305 and associated data (e.g. voice note ID).
pub fn encrypt_audio(
    key: &AudioKey,
    plaintext: &[u8],
    aad: &[u8],
) -> Result<EncryptedAudio, AudioError> {
    let cipher = XChaCha20Poly1305::new(key.as_bytes().into());
    let mut nonce_bytes = [0u8; 24];
    rand::rngs::OsRng.fill_bytes(&mut nonce_bytes);
    let nonce = XNonce::from_slice(&nonce_bytes);
    let ciphertext = cipher
        .encrypt(
            nonce,
            Payload {
                msg: plaintext,
                aad,
            },
        )
        .map_err(|_| AudioError::EncryptionFailed)?;

    Ok(EncryptedAudio {
        nonce: nonce_bytes,
        ciphertext,
    })
}

/// Decrypt an [`EncryptedAudio`] blob, verifying authenticity and associated data.
pub fn decrypt_audio(
    key: &AudioKey,
    encrypted: &EncryptedAudio,
    aad: &[u8],
) -> Result<Vec<u8>, AudioError> {
    let cipher = XChaCha20Poly1305::new(key.as_bytes().into());
    let nonce = XNonce::from_slice(&encrypted.nonce);
    cipher
        .decrypt(
            nonce,
            Payload {
                msg: encrypted.ciphertext.as_slice(),
                aad,
            },
        )
        .map_err(|_| AudioError::DecryptionFailed)
}

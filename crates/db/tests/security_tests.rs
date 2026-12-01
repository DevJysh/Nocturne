use nocturne_db::security::{
    decrypt_backup, decrypt_blob, derive_key, encrypt_backup, encrypt_blob, evaluate_pin,
    hash_pin, verify_pin, LockoutPolicy, LockoutState, PinConfig, PinDecision, SecretKey,
};

#[test]
fn secret_key_debug_is_redacted() {
    let key = SecretKey::from_bytes([0xAB; 32]);
    let dbg = format!("{key:?}");
    assert!(!dbg.contains("171"));
    assert!(!dbg.contains("ab"));
    assert!(dbg.contains("REDACTED"));
}

#[test]
fn argon2id_pin_hash_verify_and_key_derivation() {
    let hash = hash_pin("246810").expect("hash_pin");
    assert!(hash.starts_with("$argon2id$"));
    assert!(verify_pin("246810", &hash).expect("verify correct"));
    assert!(!verify_pin("999999", &hash).expect("verify wrong"));

    let salt = b"nocturne-salt-16";
    let k1 = derive_key("my-passphrase", salt).expect("derive 1");
    let k2 = derive_key("my-passphrase", salt).expect("derive 2");
    let k3 = derive_key("other-passphrase", salt).expect("derive 3");
    assert_eq!(k1.as_bytes(), k2.as_bytes());
    assert_ne!(k1.as_bytes(), k3.as_bytes());
}

#[test]
fn pin_decision_distinguishes_primary_duress_and_vault() {
    let cfg = PinConfig {
        primary_hash: hash_pin("111111").unwrap(),
        duress_hash: Some(hash_pin("999999").unwrap()),
        vault_hash: Some(hash_pin("777777").unwrap()),
    };

    assert_eq!(evaluate_pin("111111", &cfg).unwrap(), PinDecision::Primary);
    assert_eq!(evaluate_pin("999999", &cfg).unwrap(), PinDecision::Duress);
    assert_eq!(evaluate_pin("777777", &cfg).unwrap(), PinDecision::HiddenVault);
    assert_eq!(evaluate_pin("000000", &cfg).unwrap(), PinDecision::Invalid);
}

#[test]
fn lockout_policy_grows_delays_and_triggers_self_destruct() {
    let policy = LockoutPolicy {
        free_attempts: 3,
        base_delay_secs: 5,
        max_delay_secs: 300,
        self_destruct_after: Some(6),
    };
    let mut state = LockoutState::default();

    // First 3 failures have 0 delay
    for _ in 0..3 {
        let outcome = state.record_failure(&policy);
        assert_eq!(outcome.lockout_secs, 0);
        assert!(!outcome.should_self_destruct);
    }

    // 4th failure: 5s
    let o4 = state.record_failure(&policy);
    assert_eq!(o4.lockout_secs, 5);
    assert!(!o4.should_self_destruct);

    // 5th failure: 10s (growing)
    let o5 = state.record_failure(&policy);
    assert!(o5.lockout_secs > o4.lockout_secs);
    assert!(!o5.should_self_destruct);

    // 6th failure: hits self_destruct_after
    let o6 = state.record_failure(&policy);
    assert!(o6.should_self_destruct);

    // Reset clears counter
    state.record_success();
    assert_eq!(state.failed_attempts, 0);
}

#[test]
fn xchacha20_blob_encrypt_decrypt_and_tamper_detection() {
    let key = SecretKey::generate();
    let plaintext = b"Peacock feathers shimmer at midnight.";

    let ct1 = encrypt_blob(&key, plaintext).expect("encrypt 1");
    let ct2 = encrypt_blob(&key, plaintext).expect("encrypt 2");
    assert_ne!(ct1, ct2, "fresh random nonce should produce different ciphertexts");

    let pt = decrypt_blob(&key, &ct1).expect("decrypt");
    assert_eq!(pt, plaintext);

    // Tamper with a byte
    let mut tampered = ct1.clone();
    let last = tampered.len() - 1;
    tampered[last] ^= 0xFF;
    assert!(decrypt_blob(&key, &tampered).is_err());

    // Wrong key
    let wrong_key = SecretKey::generate();
    assert!(decrypt_blob(&wrong_key, &ct1).is_err());
}

#[test]
fn passphrase_backup_roundtrip_and_wrong_passphrase() {
    let payload = b"Nocturne full encrypted backup payload v1";
    let blob = encrypt_backup("indigo-peacock-42", payload).expect("encrypt backup");
    assert!(!blob.windows(payload.len()).any(|w| w == payload));

    let restored = decrypt_backup("indigo-peacock-42", &blob).expect("decrypt backup");
    assert_eq!(restored, payload);

    assert!(decrypt_backup("wrong-pass", &blob).is_err());
}

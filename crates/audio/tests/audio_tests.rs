use chrono::{Duration, Utc};
use nocturne_audio::{
    analyze_pcm_f32, analyze_pcm_i16, decrypt_audio, detect_non_silent_ranges, encrypt_audio,
    link_mentions, AudioError, AudioKey, Bookmark, MockTranscriber, PersonRef, PlaybackConfig,
    RecorderMachine, RecordingGesture, RecordingOutcome, RecordingState, TimeRangeMs, Transcriber,
    TrimRange, VoiceNote, VoiceNoteKind, WaveformEnvelope,
};

#[test]
fn recording_state_machine_handles_hold_lock_cancel_and_finish() {
    let mut rec = RecorderMachine::new();
    assert_eq!(rec.state(), RecordingState::Idle);

    // Hold to record -> release finishes
    assert_eq!(
        rec.apply(RecordingGesture::HoldStart).unwrap(),
        RecordingOutcome::InProgress(RecordingState::Recording)
    );
    assert_eq!(
        rec.apply(RecordingGesture::Release).unwrap(),
        RecordingOutcome::Finished
    );
    assert_eq!(rec.state(), RecordingState::Idle);

    // Hold -> swipe up to lock -> stop locked finishes
    rec.apply(RecordingGesture::HoldStart).unwrap();
    assert_eq!(
        rec.apply(RecordingGesture::SwipeUpLock).unwrap(),
        RecordingOutcome::InProgress(RecordingState::Locked)
    );
    assert_eq!(rec.state(), RecordingState::Locked);
    assert_eq!(
        rec.apply(RecordingGesture::StopLocked).unwrap(),
        RecordingOutcome::Finished
    );
    assert_eq!(rec.state(), RecordingState::Idle);

    // Hold -> swipe left to cancel -> reset returns to idle
    rec.apply(RecordingGesture::HoldStart).unwrap();
    assert_eq!(
        rec.apply(RecordingGesture::SwipeLeftCancel).unwrap(),
        RecordingOutcome::Discarded
    );
    assert_eq!(rec.state(), RecordingState::Cancelled);
    rec.apply(RecordingGesture::Reset).unwrap();
    assert_eq!(rec.state(), RecordingState::Idle);

    // Invalid transition fails
    assert!(matches!(
        rec.apply(RecordingGesture::SwipeUpLock),
        Err(AudioError::InvalidTransition { .. })
    ));
}

#[test]
fn waveform_analyzer_computes_normalized_feather_fan_peaks() {
    // Silence -> loud tone -> half tone -> silence
    let mut samples = vec![0.0_f32; 100];
    samples.extend(std::iter::repeat_n(1.0_f32, 100));
    samples.extend(std::iter::repeat_n(0.5_f32, 100));
    samples.extend(std::iter::repeat_n(0.0_f32, 100));

    let bins = analyze_pcm_f32(&samples, 4);
    assert_eq!(bins.len(), 4);
    assert_eq!(bins[0], 0.0);
    assert!((bins[1] - 1.0).abs() < 1e-4);
    assert!((bins[2] - 0.5).abs() < 1e-4);
    assert_eq!(bins[3], 0.0);
    assert!(bins.iter().all(|&v| (0.0..=1.0).contains(&v)));

    // i16 variant
    let i16_samples: Vec<i16> = vec![0, i16::MAX, i16::MIN, 0];
    let i16_bins = analyze_pcm_i16(&i16_samples, 2);
    assert_eq!(i16_bins.len(), 2);
    assert!(i16_bins[0] > 0.5 && i16_bins[1] > 0.5);

    // Streaming breathing envelope
    let mut env = WaveformEnvelope::new(8);
    let silent = env.push_frame(&[0.0; 16]);
    let loud = env.push_frame(&[0.8; 16]);
    assert!(loud > silent);
    assert_eq!(env.bins().len(), 8);
}

#[test]
fn xchacha20_encryption_roundtrip_and_tamper_rejection() {
    let key = AudioKey::from_bytes([0x42; 32]);
    assert_eq!(format!("{key:?}"), "AudioKey([REDACTED])");
    let wrong_key = AudioKey::from_bytes([0x99; 32]);
    let plaintext = b"midnight voice diary sample bytes 0123456789";
    let aad = b"note-uuid-123";

    let encrypted = encrypt_audio(&key, plaintext, aad).expect("encrypt must succeed");
    assert_ne!(encrypted.ciphertext, plaintext);

    let decrypted = decrypt_audio(&key, &encrypted, aad).expect("decrypt must succeed");
    assert_eq!(decrypted, plaintext);

    // Wrong key fails
    assert!(matches!(
        decrypt_audio(&wrong_key, &encrypted, aad),
        Err(AudioError::DecryptionFailed)
    ));

    // Wrong AAD fails
    assert!(matches!(
        decrypt_audio(&key, &encrypted, b"other-note"),
        Err(AudioError::DecryptionFailed)
    ));

    // Tampered ciphertext fails
    let mut tampered = encrypted.clone();
    tampered.ciphertext[0] ^= 0xFF;
    assert!(matches!(
        decrypt_audio(&key, &tampered, aad),
        Err(AudioError::DecryptionFailed)
    ));
}

#[test]
fn time_capsule_and_secret_vault_enforce_unlock_checks() {
    let key = AudioKey::from_bytes([0x11; 32]);
    let now = Utc::now();
    let unlock_at = now + Duration::days(30);

    let mut capsule = VoiceNote::create_encrypted(
        "capsule-1",
        VoiceNoteKind::TimeCapsule { unlock_at },
        b"hello future me",
        &key,
        5_000,
        now,
    )
    .unwrap();
    capsule.secret_vault = true;

    // Before unlock date -> sealed
    assert!(matches!(
        capsule.decrypt_for_playback(&key, now, true),
        Err(AudioError::TimeCapsuleSealed { .. })
    ));

    // After unlock date, but vault locked -> vault locked
    let future = unlock_at + Duration::seconds(1);
    assert!(matches!(
        capsule.decrypt_for_playback(&key, future, false),
        Err(AudioError::VaultLocked)
    ));

    // After unlock date AND vault unlocked -> succeeds
    let audio = capsule
        .decrypt_for_playback(&key, future, true)
        .expect("unlocked capsule should decrypt");
    assert_eq!(audio, b"hello future me");
}

#[test]
fn voice_diary_and_voice_letter_types() {
    let key = AudioKey::from_bytes([0x22; 32]);
    let now = Utc::now();

    let mut diary_note = VoiceNote::create_encrypted(
        "diary-1",
        VoiceNoteKind::VoiceDiary,
        b"audio-bytes",
        &key,
        12_000,
        now,
    )
    .unwrap();
    diary_note.set_transcript("Had coffee with Maya today and felt much calmer.");
    let draft = diary_note
        .to_diary_draft()
        .expect("voice diary converts to draft");
    assert_eq!(draft.source_voice_note_id, "diary-1");
    assert!(draft.body.contains("Maya"));
    assert_eq!(draft.created_at, now);

    let letter = VoiceNote::create_encrypted(
        "letter-1",
        VoiceNoteKind::VoiceLetter {
            recipient_person_id: "person-maya".into(),
        },
        b"letter-bytes",
        &key,
        8_000,
        now,
    )
    .unwrap();
    assert_eq!(letter.recipient_person_id(), Some("person-maya"));
    assert!(matches!(
        letter.to_diary_draft(),
        Err(AudioError::NotAVoiceDiary)
    ));
}

#[test]
fn playback_controls_skip_silence_bookmarks_and_non_destructive_trim() {
    let mut cfg = PlaybackConfig::default();
    assert_eq!(cfg.speed, 1.0);
    assert!(!cfg.whisper_mode);

    cfg.set_speed(1.5).unwrap();
    assert_eq!(cfg.speed, 1.5);
    assert!(cfg.set_speed(3.0).is_err());
    assert!(cfg.set_speed(0.2).is_err());

    cfg.whisper_mode = true;
    let mut buf = vec![0.1_f32, -0.1_f32];
    cfg.apply_whisper_gain(&mut buf);
    assert!(buf[0] > 0.1 && buf[0] <= 1.0);
    assert!(buf[1] < -0.1 && buf[1] >= -1.0);

    // Skip-silence detector: 1s speech, 1s silence, 1s speech at 1000 Hz
    let sr = 1000;
    let mut pcm = Vec::new();
    pcm.extend(std::iter::repeat_n(0.4_f32, 1000));
    pcm.extend(std::iter::repeat_n(0.0_f32, 1000));
    pcm.extend(std::iter::repeat_n(0.5_f32, 1000));
    let ranges = detect_non_silent_ranges(&pcm, sr, 0.05, 300);
    assert_eq!(
        ranges,
        vec![
            TimeRangeMs {
                start_ms: 0,
                end_ms: 1000
            },
            TimeRangeMs {
                start_ms: 2000,
                end_ms: 3000
            }
        ]
    );

    // Bookmarks & non-destructive trim
    let key = AudioKey::from_bytes([0x33; 32]);
    let mut note = VoiceNote::create_encrypted(
        "note-1",
        VoiceNoteKind::Standard,
        b"raw",
        &key,
        10_000,
        Utc::now(),
    )
    .unwrap();
    note.add_bookmark(Bookmark::new("b2", 7_500, "Key insight"))
        .unwrap();
    note.add_bookmark(Bookmark::new("b1", 2_000, "Intro"))
        .unwrap();
    assert!(note
        .add_bookmark(Bookmark::new("b3", 12_000, "Out of range"))
        .is_err());
    // Sorted by timestamp
    assert_eq!(note.bookmarks[0].id, "b1");
    assert_eq!(note.bookmarks[1].id, "b2");

    note.set_trim(TrimRange::new(1_500, 8_500).unwrap())
        .unwrap();
    assert_eq!(note.effective_duration_ms(), 7_000);
    assert_eq!(note.duration_ms, 10_000); // non-destructive
    assert!(note.set_trim(TrimRange::new(5_000, 11_000).unwrap()).is_err());
}

#[test]
fn offline_transcriber_and_smart_at_mention_linker() {
    let transcriber = MockTranscriber::with_text(
        "Met Maya Lin and @leo for tea; Maya brought her tarot deck.",
    );
    let transcript = transcriber.transcribe(&[0.1, 0.2, 0.3], 16_000).unwrap();
    assert!(transcript.text.contains("Maya Lin"));

    let people = vec![
        PersonRef {
            id: "p1".into(),
            name: "Maya Lin".into(),
            nicknames: vec!["Maya".into()],
        },
        PersonRef {
            id: "p2".into(),
            name: "Leo".into(),
            nicknames: vec![],
        },
    ];

    let linked = link_mentions(&transcript.text, &people);
    assert_eq!(linked.mentions.len(), 3);
    assert_eq!(linked.mentions[0].person_id, "p1");
    assert_eq!(linked.mentions[0].matched_text, "Maya Lin");
    assert_eq!(linked.mentions[1].person_id, "p2");
    assert_eq!(linked.mentions[2].person_id, "p1");
    assert_eq!(linked.mentions[2].matched_text, "Maya");
    assert!(linked.annotated_text.contains("@Maya Lin"));
    assert!(linked.annotated_text.contains("@Leo"));
}

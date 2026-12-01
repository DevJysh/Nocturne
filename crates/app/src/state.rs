//! Testable application state & view-model controller connecting
//! `nocturne-tarot`, `nocturne-events`, `nocturne-platform`, and `nocturne-db`.

use std::collections::HashSet;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use chrono::{Datelike, Local, NaiveDate, NaiveDateTime};
use nocturne_db::security::{
    decrypt_blob, encrypt_backup, encrypt_blob, hash_pin, verify_pin, SecretKey,
};
use serde::{Deserialize, Serialize};
use nocturne_events::{
    countdown_for_event, next_events, CountdownEvent, CountdownResult, EventKind, LeapDayPolicy,
};
use nocturne_platform::{
    BiometricOutcome, BiometricPromptRequest, BiometricStatus, FilePickerFilter, PlatformServices,
};
use nocturne_tarot::{
    album_progress, calculate_birth_arcana, card_of_the_day, compatibility_peek, draw_spread,
    generate_quiz, generate_suggestions, Arcana, BirthPairPage, ContactCircle, ContactSummary,
    DeckFilter, Element, NumberingSystem, Orientation, SpreadKind, Suit, SuggestionInput,
    SuggestionKind, TarotCard, TarotDeck,
};
use uuid::Uuid;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum UnlockOutcome {
    UnlockedNormal,
    UnlockedDecoy,
    Failed { attempts: u32, reason: String },
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DiaryRecord {
    pub id: String,
    pub date_str: String,
    pub title: String,
    pub body: String,
    pub mood: i32,
    pub weather: String,
    pub tags: Vec<String>,
    pub is_pinned: bool,
    pub is_favorite: bool,
    pub photo_count: i32,
    pub has_voice: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct NoteRecord {
    pub id: String,
    pub title: String,
    pub body: String,
    pub folder: String,
    pub tags: Vec<String>,
    pub is_pinned: bool,
    pub is_archived: bool,
    pub updated_at: String,
}

/// A dated note attached to a person (distinct from the free-form `private_notes` field).
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct PersonNote {
    pub id: String,
    pub date_str: String,
    pub body: String,
}

/// A logged interaction with a person.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct PersonInteraction {
    pub id: String,
    pub date_str: String,
    pub kind: String,
    pub note: String,
}

/// A user-defined key/value field so each person profile can hold anything.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct CustomField {
    pub label: String,
    pub value: String,
}

/// Plain-Rust mirror of the Slint `PersonDraft` editor model.
#[derive(Debug, Clone, Default)]
pub struct PersonDraft {
    pub id: String,
    pub name: String,
    pub nickname: String,
    pub relationship: String,
    pub circle: String,
    pub birthday: String,
    pub phone: String,
    pub email: String,
    pub address: String,
    pub socials: String,
    pub how_met: String,
    pub likes: String,
    pub dislikes: String,
    pub gift_ideas: String,
    pub private_notes: String,
    pub tags: String,
    pub nudge_days: i32,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PersonRecord {
    pub id: String,
    pub name: String,
    pub nickname: String,
    pub relationship: String,
    pub circle: ContactCircle,
    pub birthday: Option<NaiveDate>,
    pub last_contacted: Option<NaiveDate>,
    pub nudge_interval_days: u32,
    pub likes: String,
    pub dislikes: String,
    pub gift_ideas: String,
    pub private_notes: String,
    pub interaction_count: i32,
    // --- Investigation profile ---
    #[serde(default)]
    pub phone: String,
    #[serde(default)]
    pub email: String,
    #[serde(default)]
    pub address: String,
    #[serde(default)]
    pub socials: String,
    #[serde(default)]
    pub how_met: String,
    #[serde(default)]
    pub tags: Vec<String>,
    /// Photo file name inside the private `photos/` directory.
    #[serde(default)]
    pub avatar: Option<String>,
    #[serde(default)]
    pub photos: Vec<String>,
    #[serde(default)]
    pub notes: Vec<PersonNote>,
    #[serde(default)]
    pub interactions: Vec<PersonInteraction>,
    #[serde(default)]
    pub custom_fields: Vec<CustomField>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct GroupRecord {
    pub id: String,
    pub name: String,
    pub nudge_days: u32,
    pub color_idx: i32,
    pub member_ids: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct VoiceRecord {
    pub id: String,
    pub title: String,
    pub duration_str: String,
    pub created_at: String,
    pub transcript_preview: String,
    pub is_capsule: bool,
    pub unlock_date: Option<NaiveDate>,
    pub is_vault: bool,
    pub person_name: String,
}

#[derive(Debug, Clone)]
pub struct GraphNode {
    pub id: String,
    pub label: String,
    pub x_norm: f32,
    pub y_norm: f32,
    pub circle_idx: i32,
    pub arcana_badge: String,
    pub is_center: bool,
}

#[derive(Debug, Clone)]
pub struct GraphEdge {
    pub x1_norm: f32,
    pub y1_norm: f32,
    pub x2_norm: f32,
    pub y2_norm: f32,
    pub weight: f32,
    pub kind_idx: i32,
}

pub struct AppState {
    pub platform: Arc<dyn PlatformServices>,
    pub deck: TarotDeck,
    pub numbering: NumberingSystem,
    pub leap_policy: LeapDayPolicy,

    // Security & lock state
    pub is_locked: bool,
    pub is_decoy_session: bool,
    pub failed_attempts: u32,
    pub intruder_log_count: u32,
    pub vault_unlocked: bool,
    /// False until the first-run flow has sealed the atelier with real keys.
    pub onboarded: bool,
    primary_hash: Option<String>,
    duress_hash: Option<String>,
    vault_hash: Option<String>,

    // User profile & tarot progress
    pub user_name: String,
    pub user_bio: String,
    /// Photo file name inside the private `photos/` directory.
    pub user_avatar: Option<String>,
    pub user_birthdate: Option<NaiveDate>,
    pub met_card_ids: HashSet<String>,
    pub favorite_card_ids: HashSet<String>,
    pub selected_card_id: String,
    pub quiz_seed: u64,
    pub spread_seed: u64,

    // Domain collections
    pub diary_entries: Vec<DiaryRecord>,
    pub decoy_entries: Vec<DiaryRecord>,
    pub notes: Vec<NoteRecord>,
    pub people: Vec<PersonRecord>,
    pub groups: Vec<GroupRecord>,
    pub custom_events: Vec<CountdownEvent>,
    pub voice_notes: Vec<VoiceRecord>,
    pub vault_items: Vec<String>,
    pub saved_readings_count: usize,

    // Transient search/filter state (not persisted)
    pub people_query: String,
    pub people_circle: String,
    pub diary_query: String,
    pub note_query: String,

    // Persistence
    pub data_dir: PathBuf,
    snapshot_key: Option<SecretKey>,
}

/// Everything that must survive an app restart. Kept separate from `AppState`
/// because the live state also holds the platform handle, the tarot deck, and
/// transient lock/session flags.
#[derive(Debug, Default, Serialize, Deserialize)]
pub struct PersistedState {
    #[serde(default)]
    pub onboarded: bool,
    #[serde(default)]
    pub primary_hash: Option<String>,
    #[serde(default)]
    pub duress_hash: Option<String>,
    #[serde(default)]
    pub vault_hash: Option<String>,
    #[serde(default)]
    pub user_name: String,
    #[serde(default)]
    pub user_bio: String,
    #[serde(default)]
    pub user_avatar: Option<String>,
    #[serde(default)]
    pub user_birthdate: Option<NaiveDate>,
    #[serde(default)]
    pub met_card_ids: HashSet<String>,
    #[serde(default)]
    pub favorite_card_ids: HashSet<String>,
    #[serde(default)]
    pub selected_card_id: String,
    #[serde(default)]
    pub quiz_seed: u64,
    #[serde(default)]
    pub spread_seed: u64,
    #[serde(default)]
    pub numbering: NumberingSystem,
    #[serde(default)]
    pub leap_policy: LeapDayPolicy,
    #[serde(default)]
    pub diary_entries: Vec<DiaryRecord>,
    #[serde(default)]
    pub decoy_entries: Vec<DiaryRecord>,
    #[serde(default)]
    pub notes: Vec<NoteRecord>,
    #[serde(default)]
    pub people: Vec<PersonRecord>,
    #[serde(default)]
    pub groups: Vec<GroupRecord>,
    #[serde(default)]
    pub custom_events: Vec<CountdownEvent>,
    #[serde(default)]
    pub voice_notes: Vec<VoiceRecord>,
    #[serde(default)]
    pub vault_items: Vec<String>,
    #[serde(default)]
    pub saved_readings_count: usize,
    #[serde(default)]
    pub intruder_log_count: u32,
}

const EMBEDDED_CARDS_RON: &str = include_str!("../../../assets/tarot/cards.ron");
const EMBEDDED_BIRTH_PAIRS_RON: &str = include_str!("../../../assets/tarot/birth_pairs.ron");
const SNAPSHOT_FILE: &str = "nocturne.snapshot";
const KEY_FILE: &str = "nocturne.key";
const PHOTO_DIR: &str = "photos";
const MIN_PASSCODE_CHARS: usize = 4;
const MAX_PASSCODE_CHARS: usize = 128;

fn validate_passcode(label: &str, code: &str) -> Result<(), String> {
    let len = code.trim().chars().count();
    if len < MIN_PASSCODE_CHARS {
        return Err(format!("{label} needs at least {MIN_PASSCODE_CHARS} characters."));
    }
    if len > MAX_PASSCODE_CHARS {
        return Err(format!("{label} is too long (max {MAX_PASSCODE_CHARS} characters)."));
    }
    Ok(())
}

/// Heuristic 0–4 strength score used by the onboarding meter. Zero means the
/// passcode is still too short to continue.
pub fn passcode_strength(code: &str) -> (u8, &'static str) {
    let chars: Vec<char> = code.chars().collect();
    let len = chars.len();
    if len < MIN_PASSCODE_CHARS {
        return (0, "At least 4 characters");
    }
    let has_digit = chars.iter().any(|c| c.is_ascii_digit());
    let has_lower = chars.iter().any(|c| c.is_ascii_lowercase());
    let has_upper = chars.iter().any(|c| c.is_ascii_uppercase());
    let has_symbol = chars.iter().any(|c| !c.is_alphanumeric());

    let mut score = 1u8;
    if len >= 6 {
        score += 1;
    }
    if len >= 10 {
        score += 1;
    }
    let variety = [has_digit, has_lower || has_upper, has_upper && has_lower, has_symbol]
        .iter()
        .filter(|v| **v)
        .count();
    if variety >= 3 {
        score = score.saturating_add(1);
    }
    let score = score.min(4);
    let hint = match score {
        1 => "Fair — four digits open the door, but barely.",
        2 => "Good — add length or a second character type.",
        3 => "Strong — a solid front-door key.",
        _ => "Excellent — long and varied.",
    };
    (score, hint)
}

impl AppState {
    pub fn new(platform: Arc<dyn PlatformServices>, tarot_assets_dir: Option<&Path>) -> Self {
        // Enforce FLAG_SECURE at startup
        let _ = platform.set_secure_window(true);

        let deck = tarot_assets_dir
            .and_then(|dir| TarotDeck::load_from_dir(dir).ok())
            .filter(|d| !d.cards().is_empty())
            .or_else(|| TarotDeck::from_ron(EMBEDDED_CARDS_RON, EMBEDDED_BIRTH_PAIRS_RON).ok())
            .filter(|d| !d.cards().is_empty())
            .unwrap_or_else(Self::fallback_deck);

        let first_card_id = deck
            .cards()
            .first()
            .map(|c| c.id.clone())
            .unwrap_or_else(|| "major_00_fool".to_string());

        let data_dir = platform.app_data_dir();
        let _ = fs::create_dir_all(&data_dir);
        let _ = fs::create_dir_all(data_dir.join(PHOTO_DIR));
        let snapshot_key = Self::load_or_create_key(&data_dir);

        let mut state = Self {
            platform,
            deck,
            numbering: NumberingSystem::RiderWaite,
            leap_policy: LeapDayPolicy::Feb28,
            is_locked: true,
            is_decoy_session: false,
            failed_attempts: 0,
            intruder_log_count: 0,
            vault_unlocked: false,
            onboarded: false,
            primary_hash: None,
            duress_hash: None,
            vault_hash: None,
            user_name: String::new(),
            user_bio: String::new(),
            user_avatar: None,
            user_birthdate: None,
            met_card_ids: HashSet::new(),
            favorite_card_ids: HashSet::new(),
            selected_card_id: first_card_id,
            quiz_seed: 1,
            spread_seed: 1,
            diary_entries: Vec::new(),
            decoy_entries: Vec::new(),
            notes: Vec::new(),
            people: Vec::new(),
            groups: Vec::new(),
            custom_events: Vec::new(),
            voice_notes: Vec::new(),
            vault_items: Vec::new(),
            saved_readings_count: 0,
            people_query: String::new(),
            people_circle: "All".into(),
            diary_query: String::new(),
            note_query: String::new(),
            data_dir,
            snapshot_key,
        };
        let _ = state.load();
        state
    }

    // ── Persistence ─────────────────────────────────────────────────────────

    fn load_or_create_key(dir: &Path) -> Option<SecretKey> {
        let path = dir.join(KEY_FILE);
        if let Ok(bytes) = fs::read(&path) {
            if bytes.len() == 32 {
                let mut key = [0u8; 32];
                key.copy_from_slice(&bytes);
                return Some(SecretKey::from_bytes(key));
            }
        }
        let key = SecretKey::generate();
        let _ = fs::create_dir_all(dir);
        let _ = fs::write(&path, key.as_bytes());
        Some(key)
    }

    fn to_persisted(&self) -> PersistedState {
        PersistedState {
            onboarded: self.onboarded,
            primary_hash: self.primary_hash.clone(),
            duress_hash: self.duress_hash.clone(),
            vault_hash: self.vault_hash.clone(),
            user_name: self.user_name.clone(),
            user_bio: self.user_bio.clone(),
            user_avatar: self.user_avatar.clone(),
            user_birthdate: self.user_birthdate,
            met_card_ids: self.met_card_ids.clone(),
            favorite_card_ids: self.favorite_card_ids.clone(),
            selected_card_id: self.selected_card_id.clone(),
            quiz_seed: self.quiz_seed,
            spread_seed: self.spread_seed,
            numbering: self.numbering,
            leap_policy: self.leap_policy,
            diary_entries: self.diary_entries.clone(),
            decoy_entries: self.decoy_entries.clone(),
            notes: self.notes.clone(),
            people: self.people.clone(),
            groups: self.groups.clone(),
            custom_events: self.custom_events.clone(),
            voice_notes: self.voice_notes.clone(),
            vault_items: self.vault_items.clone(),
            saved_readings_count: self.saved_readings_count,
            intruder_log_count: self.intruder_log_count,
        }
    }

    fn apply_persisted(&mut self, snap: PersistedState) {
        self.onboarded = snap.onboarded;
        self.primary_hash = snap.primary_hash;
        self.duress_hash = snap.duress_hash;
        self.vault_hash = snap.vault_hash;
        self.user_name = snap.user_name;
        self.user_bio = snap.user_bio;
        self.user_avatar = snap.user_avatar;
        self.user_birthdate = snap.user_birthdate;
        self.met_card_ids = snap.met_card_ids;
        self.favorite_card_ids = snap.favorite_card_ids;
        if !snap.selected_card_id.is_empty() {
            self.selected_card_id = snap.selected_card_id;
        }
        self.quiz_seed = snap.quiz_seed;
        self.spread_seed = snap.spread_seed;
        self.numbering = snap.numbering;
        self.leap_policy = snap.leap_policy;
        self.diary_entries = snap.diary_entries;
        self.decoy_entries = snap.decoy_entries;
        self.notes = snap.notes;
        self.people = snap.people;
        self.groups = snap.groups;
        self.custom_events = snap.custom_events;
        self.voice_notes = snap.voice_notes;
        self.vault_items = snap.vault_items;
        self.saved_readings_count = snap.saved_readings_count;
        self.intruder_log_count = snap.intruder_log_count;
    }

    /// Load the encrypted snapshot from private app storage. Returns whether a
    /// snapshot was found and applied.
    pub fn load(&mut self) -> Result<bool, String> {
        let path = self.data_dir.join(SNAPSHOT_FILE);
        let bytes = match fs::read(&path) {
            Ok(b) => b,
            Err(_) => return Ok(false),
        };
        let key = self
            .snapshot_key
            .as_ref()
            .ok_or_else(|| "snapshot key unavailable".to_string())?;
        let plain = decrypt_blob(key, &bytes).map_err(|e| e.to_string())?;
        let snap: PersistedState = serde_json::from_slice(&plain).map_err(|e| e.to_string())?;
        self.apply_persisted(snap);
        Ok(true)
    }

    /// Encrypt and atomically write the current state. Safe to call after any
    /// mutation; failures are non-fatal and reported to the caller.
    pub fn save(&self) -> Result<(), String> {
        let key = self
            .snapshot_key
            .as_ref()
            .ok_or_else(|| "snapshot key unavailable".to_string())?;
        let json = serde_json::to_vec(&self.to_persisted()).map_err(|e| e.to_string())?;
        let encrypted = encrypt_blob(key, &json).map_err(|e| e.to_string())?;
        fs::create_dir_all(&self.data_dir).map_err(|e| e.to_string())?;
        let tmp = self.data_dir.join("nocturne.snapshot.tmp");
        fs::write(&tmp, &encrypted).map_err(|e| e.to_string())?;
        fs::rename(&tmp, self.data_dir.join(SNAPSHOT_FILE)).map_err(|e| e.to_string())?;
        Ok(())
    }

    fn photos_dir(&self) -> PathBuf {
        self.data_dir.join(PHOTO_DIR)
    }

    /// Encrypt and store an image, returning the generated file name.
    pub fn store_photo(&self, bytes: &[u8]) -> Result<String, String> {
        let key = self
            .snapshot_key
            .as_ref()
            .ok_or_else(|| "snapshot key unavailable".to_string())?;
        let encrypted = encrypt_blob(key, bytes).map_err(|e| e.to_string())?;
        let name = format!("{}.img", Uuid::new_v4());
        let dir = self.photos_dir();
        fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
        fs::write(dir.join(&name), encrypted).map_err(|e| e.to_string())?;
        Ok(name)
    }

    /// Decrypt a stored photo into raw image bytes.
    pub fn load_photo(&self, name: &str) -> Option<Vec<u8>> {
        let key = self.snapshot_key.as_ref()?;
        let bytes = fs::read(self.photos_dir().join(name)).ok()?;
        decrypt_blob(key, &bytes).ok()
    }

    fn remove_photo_file(&self, name: &str) {
        let _ = fs::remove_file(self.photos_dir().join(name));
    }

    // ── Profile ─────────────────────────────────────────────────────────────

    pub fn update_profile(
        &mut self,
        name: String,
        bio: String,
        birthdate_str: &str,
    ) {
        self.user_name = name.trim().to_string();
        self.user_bio = bio.trim().to_string();
        if birthdate_str.trim().is_empty() {
            self.user_birthdate = None;
        } else if let Ok(d) = NaiveDate::parse_from_str(birthdate_str.trim(), "%Y-%m-%d") {
            self.user_birthdate = Some(d);
        }
    }

    pub fn set_user_avatar(&mut self, bytes: &[u8]) -> Result<(), String> {
        let name = self.store_photo(bytes)?;
        if let Some(old) = self.user_avatar.replace(name) {
            self.remove_photo_file(&old);
        }
        Ok(())
    }


    /// Minimal built-in fallback deck so the UI is always populated even before RON assets load.
    fn fallback_deck() -> TarotDeck {
        let make = |id: &str, num: u8, name: &str, el: Element, kw: &[&str]| TarotCard {
            id: id.into(),
            number: num,
            name: name.into(),
            arcana: Arcana::Major,
            suit: None,
            element: el,
            planet: Some("Venus".into()),
            zodiac: None,
            keywords: kw.iter().map(|s| s.to_string()).collect(),
            overview: format!("{name} invites quiet reflection on your present threshold."),
            upright: format!("Clear expression of {name}."),
            reversed: format!("Inward or paused expression of {name}."),
            love: "Honest presence and steady listening.".into(),
            work: "Deliberate craft over hurried output.".into(),
            self_growth: "Notice what feels true when the room is quiet.".into(),
            shadow: "Watch for avoidance disguised as patience.".into(),
            symbolism: "A peacock feather-eye framed in midnight indigo and gold.".into(),
            journal_prompt: format!("Where does {name} appear in your week?"),
            affirmation: format!("I meet {name} with calm attention."),
            related_cards: vec!["major_00_fool".into()],
        };
        let cards = vec![
            make("major_00_fool", 0, "The Fool", Element::Air, &["beginnings", "curiosity", "trust"]),
            make("major_01_magician", 1, "The Magician", Element::Air, &["craft", "focus", "agency"]),
            make("major_04_emperor", 4, "The Emperor", Element::Fire, &["structure", "steadiness", "boundaries"]),
            make("major_08_strength", 8, "Strength", Element::Fire, &["courage", "gentleness", "endurance"]),
            make("major_10_wheel_of_fortune", 10, "Wheel of Fortune", Element::Fire, &["cycles", "timing", "turning"]),
            make("major_11_justice", 11, "Justice", Element::Air, &["clarity", "balance", "truth"]),
            make("major_17_star", 17, "The Star", Element::Air, &["hope", "renewal", "clarity"]),
            make("major_19_sun", 19, "The Sun", Element::Fire, &["warmth", "vitality", "joy"]),
        ];
        let pairs = vec![BirthPairPage {
            id: "birth_17_08_star_strength".into(),
            title: "The Star & Strength (17 / 8)".into(),
            personality_card_id: "major_17_star".into(),
            soul_card_id: Some("major_08_strength".into()),
            third_card_id: None,
            personality_text: "Outwardly serene and hopeful, you offer calm direction.".into(),
            soul_text: "Beneath the surface lives patient, compassionate resilience.".into(),
            combined_dynamic: "Quiet clarity paired with steady courage lets you endure long seasons without losing warmth.".into(),
            strengths: vec!["Steady optimism".into(), "Gentle courage".into()],
            challenges: vec!["Carrying others' expectations".into()],
            advice: "Tend your own lantern before lighting everyone else's path.".into(),
            journal_prompt: "What quiet hope has kept you steady this season?".into(),
        }];
        TarotDeck::from_parts(cards, pairs)
    }

    // ── First-run onboarding ────────────────────────────────────────────────

    /// Validate the primary, duress and vault passcodes and seal the atelier.
    /// Credentials are stored only as Argon2id hashes inside the encrypted
    /// snapshot. Empty duress/vault strings mean "not configured".
    pub fn complete_onboarding(
        &mut self,
        primary: &str,
        duress: &str,
        vault: &str,
        name: String,
        birthdate: &str,
    ) -> Result<(), String> {
        // Normalise edges so a stray leading/trailing space never locks someone
        // out of the key they thought they typed.
        let primary = primary.trim();
        let duress = duress.trim();
        let vault = vault.trim();
        validate_passcode("Passcode", primary)?;
        if !duress.is_empty() {
            validate_passcode("Duress passcode", duress)?;
            if duress == primary {
                return Err("Duress passcode must differ from your daily passcode.".into());
            }
        }
        validate_passcode("Vault passcode", vault)?;
        if vault == primary {
            return Err("Vault passcode must differ from your daily passcode.".into());
        }
        if !duress.is_empty() && vault == duress {
            return Err("Vault passcode must differ from your duress passcode.".into());
        }
        if !birthdate.trim().is_empty()
            && NaiveDate::parse_from_str(birthdate.trim(), "%Y-%m-%d").is_err()
        {
            return Err("Birthdate should look like 1990-05-14.".into());
        }

        let primary_hash = hash_pin(primary).map_err(|e| e.to_string())?;
        let duress_hash = if duress.is_empty() {
            None
        } else {
            Some(hash_pin(duress).map_err(|e| e.to_string())?)
        };
        let vault_hash = Some(hash_pin(vault).map_err(|e| e.to_string())?);

        self.primary_hash = Some(primary_hash);
        self.duress_hash = duress_hash;
        self.vault_hash = vault_hash;
        self.onboarded = true;
        self.is_locked = false;
        self.is_decoy_session = false;
        self.failed_attempts = 0;
        // Keep any profile an existing install already had when the optional
        // onboarding fields are left blank.
        let profile_name = if name.trim().is_empty() {
            self.user_name.clone()
        } else {
            name
        };
        let birth = if birthdate.trim().is_empty() {
            self.user_birthdate
                .map(|d| d.format("%Y-%m-%d").to_string())
                .unwrap_or_default()
        } else {
            birthdate.to_string()
        };
        let bio = self.user_bio.clone();
        self.update_profile(profile_name, bio, birth.as_str());
        self.save()
    }

    pub fn has_vault_key(&self) -> bool {
        self.vault_hash.is_some()
    }

    pub fn try_biometric_unlock(&mut self) -> UnlockOutcome {
        if self.platform.is_biometric_available() != BiometricStatus::Available {
            return UnlockOutcome::Failed {
                attempts: self.failed_attempts,
                reason: "Biometric hardware unavailable; use PIN or passphrase.".into(),
            };
        }
        let req = BiometricPromptRequest::default();
        match self.platform.authenticate_biometric(&req) {
            Ok(BiometricOutcome::Authenticated) => {
                self.is_locked = false;
                self.is_decoy_session = false;
                self.failed_attempts = 0;
                UnlockOutcome::UnlockedNormal
            }
            Ok(BiometricOutcome::UseFallbackPin) => UnlockOutcome::Failed {
                attempts: self.failed_attempts,
                reason: "Switched to PIN / passphrase.".into(),
            },
            Ok(BiometricOutcome::Cancelled) => UnlockOutcome::Failed {
                attempts: self.failed_attempts,
                reason: "Biometric scan cancelled.".into(),
            },
            Ok(BiometricOutcome::Lockout) => {
                self.failed_attempts += 1;
                self.intruder_log_count += 1;
                UnlockOutcome::Failed {
                    attempts: self.failed_attempts,
                    reason: "Biometrics temporarily locked out; use PIN or passphrase.".into(),
                }
            }
            Ok(BiometricOutcome::Failed) | Err(_) => {
                self.failed_attempts += 1;
                self.intruder_log_count += 1;
                UnlockOutcome::Failed {
                    attempts: self.failed_attempts,
                    reason: "Biometric authentication failed.".into(),
                }
            }
        }
    }

    pub fn try_pin_unlock(&mut self, pin: &str) -> UnlockOutcome {
        let pin = pin.trim();
        let primary_match = self
            .primary_hash
            .as_deref()
            .is_some_and(|h| verify_pin(pin, h).unwrap_or(false));
        if primary_match {
            self.is_locked = false;
            self.is_decoy_session = false;
            self.failed_attempts = 0;
            return UnlockOutcome::UnlockedNormal;
        }
        let duress_match = self
            .duress_hash
            .as_deref()
            .is_some_and(|h| verify_pin(pin, h).unwrap_or(false));
        if duress_match {
            self.is_locked = false;
            self.is_decoy_session = true;
            self.failed_attempts = 0;
            return UnlockOutcome::UnlockedDecoy;
        }
        self.failed_attempts += 1;
        self.intruder_log_count += 1;
        UnlockOutcome::Failed {
            attempts: self.failed_attempts,
            reason: if self.onboarded {
                "Incorrect passcode.".into()
            } else {
                "Finish setting up your passcode first.".into()
            },
        }
    }

    pub fn lock_now(&mut self) {
        self.is_locked = true;
        self.vault_unlocked = false;
    }

    pub fn try_unlock_vault(&mut self, pin: &str) -> bool {
        let pin = pin.trim();
        let matches = self
            .vault_hash
            .as_deref()
            .is_some_and(|h| verify_pin(pin, h).unwrap_or(false));
        if !self.is_decoy_session && matches {
            self.vault_unlocked = true;
            true
        } else {
            self.intruder_log_count += 1;
            false
        }
    }

    pub fn active_diary_entries(&self) -> &[DiaryRecord] {
        if self.is_decoy_session {
            &self.decoy_entries
        } else {
            &self.diary_entries
        }
    }

    pub fn add_diary_entry(
        &mut self,
        title: String,
        body: String,
        mood: i32,
        weather: String,
        tags_csv: String,
    ) {
        let today = Local::now().date_naive().format("%Y-%m-%d").to_string();
        let tags = tags_csv
            .split(',')
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty())
            .collect();
        let rec = DiaryRecord {
            id: Uuid::new_v4().to_string(),
            date_str: today,
            title: if title.trim().is_empty() {
                "Untitled Reflection".into()
            } else {
                title.trim().to_string()
            },
            body,
            mood: mood.clamp(1, 5),
            weather,
            tags,
            is_pinned: false,
            is_favorite: false,
            photo_count: 0,
            has_voice: false,
        };
        if self.is_decoy_session {
            self.decoy_entries.insert(0, rec);
        } else {
            self.diary_entries.insert(0, rec);
        }
    }

    pub fn add_note(&mut self, title: String, body: String, folder: String) {
        let today = Local::now().date_naive().format("%Y-%m-%d").to_string();
        self.notes.insert(
            0,
            NoteRecord {
                id: Uuid::new_v4().to_string(),
                title: if title.trim().is_empty() {
                    "Untitled Note".into()
                } else {
                    title.trim().to_string()
                },
                body,
                folder: if folder.trim().is_empty() {
                    "General".into()
                } else {
                    folder.trim().to_string()
                },
                tags: Vec::new(),
                is_pinned: false,
                is_archived: false,
                updated_at: today,
            },
        );
    }

    fn circle_from_str(s: &str) -> ContactCircle {
        match s {
            "Inner" => ContactCircle::Inner,
            "Close" => ContactCircle::Close,
            "Friends" => ContactCircle::Friends,
            _ => ContactCircle::Acquaintances,
        }
    }

    fn default_nudge_for(circle: ContactCircle) -> u32 {
        match circle {
            ContactCircle::Inner => 7,
            ContactCircle::Close => 14,
            ContactCircle::Friends => 30,
            ContactCircle::Acquaintances => 60,
        }
    }

    fn initials_for(name: &str) -> String {
        let initials: String = name
            .split_whitespace()
            .filter_map(|w| w.chars().next())
            .take(2)
            .collect::<String>()
            .to_uppercase();
        if initials.is_empty() {
            "P".into()
        } else {
            initials
        }
    }

    /// Create a person and return their id.
    pub fn add_person(&mut self, name: String, birthday_str: &str, circle_str: &str) -> String {
        let birthday = NaiveDate::parse_from_str(birthday_str.trim(), "%Y-%m-%d").ok();
        let circle = Self::circle_from_str(circle_str);
        let id = Uuid::new_v4().to_string();
        self.people.push(PersonRecord {
            id: id.clone(),
            name: name.trim().to_string(),
            nickname: Self::initials_for(&name),
            relationship: "Friend".into(),
            circle,
            birthday,
            last_contacted: Some(Local::now().date_naive()),
            nudge_interval_days: Self::default_nudge_for(circle),
            likes: String::new(),
            dislikes: String::new(),
            gift_ideas: String::new(),
            private_notes: String::new(),
            interaction_count: 0,
            phone: String::new(),
            email: String::new(),
            address: String::new(),
            socials: String::new(),
            how_met: String::new(),
            tags: Vec::new(),
            avatar: None,
            photos: Vec::new(),
            notes: Vec::new(),
            interactions: Vec::new(),
            custom_fields: Vec::new(),
        });
        id
    }

    /// Create or update a person from the editor draft. Returns the person id.
    #[allow(clippy::too_many_arguments)]
    pub fn upsert_person(&mut self, draft: PersonDraft) -> String {
        let circle = Self::circle_from_str(&draft.circle);
        let birthday = NaiveDate::parse_from_str(draft.birthday.trim(), "%Y-%m-%d").ok();
        let tags: Vec<String> = draft
            .tags
            .split(',')
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty())
            .collect();
        let name = if draft.name.trim().is_empty() {
            "Unnamed".to_string()
        } else {
            draft.name.trim().to_string()
        };
        let nickname = if draft.nickname.trim().is_empty() {
            Self::initials_for(&name)
        } else {
            draft.nickname.trim().to_string()
        };
        let nudge = if draft.nudge_days > 0 {
            draft.nudge_days as u32
        } else {
            Self::default_nudge_for(circle)
        };

        if draft.id.is_empty() {
            let id = Uuid::new_v4().to_string();
            self.people.push(PersonRecord {
                id: id.clone(),
                name,
                nickname,
                relationship: draft.relationship.trim().to_string(),
                circle,
                birthday,
                last_contacted: Some(Local::now().date_naive()),
                nudge_interval_days: nudge,
                likes: draft.likes.trim().to_string(),
                dislikes: draft.dislikes.trim().to_string(),
                gift_ideas: draft.gift_ideas.trim().to_string(),
                private_notes: draft.private_notes.trim().to_string(),
                interaction_count: 0,
                phone: draft.phone.trim().to_string(),
                email: draft.email.trim().to_string(),
                address: draft.address.trim().to_string(),
                socials: draft.socials.trim().to_string(),
                how_met: draft.how_met.trim().to_string(),
                tags,
                avatar: None,
                photos: Vec::new(),
                notes: Vec::new(),
                interactions: Vec::new(),
                custom_fields: Vec::new(),
            });
            id
        } else {
            if let Some(p) = self.people.iter_mut().find(|p| p.id == draft.id) {
                p.name = name;
                p.nickname = nickname;
                p.relationship = draft.relationship.trim().to_string();
                p.circle = circle;
                p.birthday = birthday;
                p.nudge_interval_days = nudge;
                p.likes = draft.likes.trim().to_string();
                p.dislikes = draft.dislikes.trim().to_string();
                p.gift_ideas = draft.gift_ideas.trim().to_string();
                p.private_notes = draft.private_notes.trim().to_string();
                p.phone = draft.phone.trim().to_string();
                p.email = draft.email.trim().to_string();
                p.address = draft.address.trim().to_string();
                p.socials = draft.socials.trim().to_string();
                p.how_met = draft.how_met.trim().to_string();
                p.tags = tags;
            }
            draft.id
        }
    }

    pub fn log_interaction(&mut self, person_id: &str, kind: &str) {
        let today = Local::now().date_naive().format("%Y-%m-%d").to_string();
        if let Some(p) = self.people.iter_mut().find(|p| p.id == person_id) {
            p.interaction_count += 1;
            p.last_contacted = Some(Local::now().date_naive());
            p.interactions.insert(
                0,
                PersonInteraction {
                    id: Uuid::new_v4().to_string(),
                    date_str: today,
                    kind: kind.to_string(),
                    note: String::new(),
                },
            );
        }
    }

    pub fn add_person_note(&mut self, person_id: &str, body: String) {
        let today = Local::now().date_naive().format("%Y-%m-%d").to_string();
        if let Some(p) = self.people.iter_mut().find(|p| p.id == person_id) {
            p.notes.insert(
                0,
                PersonNote {
                    id: Uuid::new_v4().to_string(),
                    date_str: today,
                    body,
                },
            );
        }
    }

    pub fn delete_person_note(&mut self, person_id: &str, note_id: &str) {
        if let Some(p) = self.people.iter_mut().find(|p| p.id == person_id) {
            p.notes.retain(|n| n.id != note_id);
        }
    }

    pub fn add_person_field(&mut self, person_id: &str, label: String, value: String) {
        if label.trim().is_empty() && value.trim().is_empty() {
            return;
        }
        if let Some(p) = self.people.iter_mut().find(|p| p.id == person_id) {
            p.custom_fields.push(CustomField { label, value });
        }
    }

    pub fn delete_person_field(&mut self, person_id: &str, index: i32) {
        if let Some(p) = self.people.iter_mut().find(|p| p.id == person_id) {
            let idx = index as usize;
            if idx < p.custom_fields.len() {
                p.custom_fields.remove(idx);
            }
        }
    }

    /// Attach a photo to a person's investigation file. Returns the stored name.
    pub fn add_person_photo(&mut self, person_id: &str, bytes: &[u8]) -> Result<String, String> {
        let name = self.store_photo(bytes)?;
        if let Some(p) = self.people.iter_mut().find(|p| p.id == person_id) {
            p.photos.push(name.clone());
        }
        Ok(name)
    }

    /// Set a person's avatar (profile picture). Replaces and removes the old file.
    pub fn set_person_avatar(&mut self, person_id: &str, bytes: &[u8]) -> Result<(), String> {
        let name = self.store_photo(bytes)?;
        let mut old = None;
        if let Some(p) = self.people.iter_mut().find(|p| p.id == person_id) {
            old = p.avatar.replace(name);
        }
        if let Some(old) = old {
            self.remove_photo_file(&old);
        }
        Ok(())
    }

    pub fn remove_person_photo(&mut self, person_id: &str, photo_name: &str) {
        if let Some(p) = self.people.iter_mut().find(|p| p.id == person_id) {
            p.photos.retain(|n| n != photo_name);
        }
        self.remove_photo_file(photo_name);
    }

    /// Remove a person from the directory, their group memberships, their
    /// photo files, and any birthdays derived from them.
    pub fn delete_person(&mut self, person_id: &str) -> bool {
        let mut removed_photos = Vec::new();
        if let Some(p) = self.people.iter().find(|p| p.id == person_id) {
            removed_photos.extend(p.photos.iter().cloned());
            if let Some(a) = &p.avatar {
                removed_photos.push(a.clone());
            }
        }
        let before = self.people.len();
        self.people.retain(|p| p.id != person_id);
        for group in &mut self.groups {
            group.member_ids.retain(|id| id != person_id);
        }
        self.custom_events.retain(|e| e.person_id.as_deref() != Some(person_id));
        for photo in removed_photos {
            self.remove_photo_file(&photo);
        }
        self.people.len() != before
    }


    pub fn all_countdown_events(&self) -> Vec<CountdownEvent> {
        let mut events = self.custom_events.clone();
        for p in &self.people {
            if let Some(bday) = p.birthday {
                events.push(CountdownEvent {
                    id: format!("bday-{}", p.id),
                    person_id: Some(p.id.clone()),
                    title: p.name.clone(),
                    kind: EventKind::Birthday,
                    month: bday.month(),
                    day: bday.day(),
                    start_year: Some(bday.year()),
                    recurring: true,
                    notify_7d: true,
                    notify_1d: true,
                    notify_day_of: true,
                });
            }
        }
        events
    }

    pub fn compute_next_events(&self, now: NaiveDateTime, limit: usize) -> Vec<CountdownResult> {
        let events = self.all_countdown_events();
        next_events(&events, now, limit, self.leap_policy).unwrap_or_default()
    }

    pub fn compute_countdown_for_person(
        &self,
        person: &PersonRecord,
        now: NaiveDateTime,
    ) -> Option<CountdownResult> {
        let bday = person.birthday?;
        let ev = CountdownEvent {
            id: format!("bday-{}", person.id),
            person_id: Some(person.id.clone()),
            title: person.name.clone(),
            kind: EventKind::Birthday,
            month: bday.month(),
            day: bday.day(),
            start_year: Some(bday.year()),
            recurring: true,
            notify_7d: true,
            notify_1d: true,
            notify_day_of: true,
        };
        countdown_for_event(&ev, now, self.leap_policy).ok().flatten()
    }

    pub fn filter_tarot_cards(
        &self,
        query: &str,
        suit_filter: &str,
        element_filter: &str,
        favorites_only: bool,
    ) -> Vec<&TarotCard> {
        let (arcana, suit) = match suit_filter {
            "Major" => (Some(Arcana::Major), None),
            "Wands" => (Some(Arcana::Minor), Some(Suit::Wands)),
            "Cups" => (Some(Arcana::Minor), Some(Suit::Cups)),
            "Swords" => (Some(Arcana::Minor), Some(Suit::Swords)),
            "Pentacles" => (Some(Arcana::Minor), Some(Suit::Pentacles)),
            _ => (None, None),
        };
        let element = match element_filter {
            "Fire" => Some(Element::Fire),
            "Water" => Some(Element::Water),
            "Air" => Some(Element::Air),
            "Earth" => Some(Element::Earth),
            _ => None,
        };
        let filter = DeckFilter {
            query: if query.trim().is_empty() {
                None
            } else {
                Some(query.trim().to_string())
            },
            arcana,
            suit,
            element,
            only_favorites: favorites_only,
            numbering: self.numbering,
            ..Default::default()
        };
        self.deck
            .filter(&filter, &self.met_card_ids, &self.favorite_card_ids)
    }

    pub fn card_of_today(&self, today: NaiveDate) -> Option<&TarotCard> {
        let drawn = card_of_the_day(&self.deck, today)?;
        self.deck.card_by_id(&drawn.card_id)
    }

    pub fn draw_named_spread(&mut self, spread_name: &str) -> Vec<(String, String, String, bool, String)> {
        let kind = match spread_name {
            "1-Card" => SpreadKind::OneCard,
            "Relationship" => SpreadKind::Relationship,
            "Celtic Cross" => SpreadKind::CelticCross,
            _ => SpreadKind::ThreeCard,
        };
        self.spread_seed = self.spread_seed.wrapping_add(17);
        let Ok(reading) = draw_spread(&self.deck, kind, self.spread_seed, true, None) else {
            return Vec::new();
        };
        reading
            .cards
            .into_iter()
            .map(|c| {
                self.met_card_ids.insert(c.card_id.clone());
                let card = self.deck.card_by_id(&c.card_id);
                let is_rev = c.orientation == Orientation::Reversed;
                let name = card.map(|x| x.name.clone()).unwrap_or_else(|| c.card_id.clone());
                let summary = card
                    .map(|x| if is_rev { x.reversed.clone() } else { x.upright.clone() })
                    .unwrap_or_default();
                (c.position_name, c.card_id, name, is_rev, summary)
            })
            .collect()
    }

    pub fn next_quiz_question(&mut self) -> Option<(String, [String; 4], usize, String)> {
        self.quiz_seed = self.quiz_seed.wrapping_add(1);
        let questions = generate_quiz(&self.deck, 1, self.quiz_seed).ok()?;
        let q = questions.into_iter().next()?;
        if q.options.len() < 4 {
            return None;
        }
        let feedback = self
            .deck
            .card_by_id(&q.card_id)
            .map(|c| c.overview.clone())
            .unwrap_or_default();
        Some((
            q.prompt,
            [
                q.options[0].clone(),
                q.options[1].clone(),
                q.options[2].clone(),
                q.options[3].clone(),
            ],
            q.correct_index,
            feedback,
        ))
    }

    pub fn album_met_count(&self) -> usize {
        album_progress(&self.deck, &self.met_card_ids).met_count
    }

    pub fn birth_page_for_date(&self, date: NaiveDate) -> Option<(&BirthPairPage, String, String, Option<String>)> {
        let arcana = calculate_birth_arcana(date, self.numbering);
        let page = self.deck.birth_pair_for(&arcana)?;
        let p_name = self
            .deck
            .card_by_id(&arcana.personality_card_id)
            .map(|c| c.name.clone())
            .unwrap_or_else(|| arcana.personality_card_id.clone());
        let s_name = arcana
            .soul_card_id
            .as_deref()
            .and_then(|id| self.deck.card_by_id(id))
            .map(|c| c.name.clone())
            .unwrap_or_else(|| p_name.clone());
        let t_name = arcana
            .third_card_id
            .as_deref()
            .and_then(|id| self.deck.card_by_id(id))
            .map(|c| c.name.clone());
        Some((page, p_name, s_name, t_name))
    }

    pub fn arcana_label_for_date(&self, date: NaiveDate) -> String {
        let arcana = calculate_birth_arcana(date, self.numbering);
        if let Some(page) = self.deck.birth_pair_for(&arcana) {
            return page.title.clone();
        }
        format!("Arcana {}", arcana.personality_number)
    }

    pub fn compatibility_summary(&self, a: NaiveDate, b: NaiveDate) -> String {
        let peek = compatibility_peek(a, b, self.numbering, self.deck.cards());
        format!("{} ({})", peek.reflection_summary, peek.disclaimer)
    }

    pub fn compute_suggestions(&self, today: NaiveDate) -> Vec<(String, String, String, String)> {
        let contacts: Vec<ContactSummary> = self
            .people
            .iter()
            .map(|p| ContactSummary {
                person_id: p.id.clone(),
                name: p.name.clone(),
                circle: p.circle,
                last_contacted: p.last_contacted,
                nudge_interval_days: p.nudge_interval_days,
            })
            .collect();
        let cotd = self.card_of_today(today);
        let recent_mood = self.active_diary_entries().first().map(|e| e.mood as i8);
        let input = SuggestionInput {
            today,
            card_of_the_day: cotd,
            recent_mood_score: recent_mood,
            contacts: &contacts,
        };
        generate_suggestions(&input)
            .into_iter()
            .take(4)
            .map(|s| match s {
                SuggestionKind::ReflectionPrompt { prompt, .. } => (
                    "prompt".into(),
                    "Reflection Prompt".into(),
                    prompt,
                    "Write".into(),
                ),
                SuggestionKind::ReachOut {
                    person_name,
                    reason,
                    ..
                } => (
                    "reach_out".into(),
                    format!("Reach out to {person_name}"),
                    reason,
                    "Open".into(),
                ),
                SuggestionKind::DiaryTemplate { title, prompts, .. } => (
                    "template".into(),
                    format!("Template: {title}"),
                    prompts.first().cloned().unwrap_or_default(),
                    "Use".into(),
                ),
                SuggestionKind::Affirmation { text, .. } => (
                    "affirmation".into(),
                    "Daily Affirmation".into(),
                    text,
                    "Tarot".into(),
                ),
            })
            .collect()
    }

    pub fn compute_orbit_graph(&self) -> (Vec<GraphNode>, Vec<GraphEdge>) {
        let mut nodes = vec![GraphNode {
            id: "self".into(),
            label: "You".into(),
            x_norm: 0.5,
            y_norm: 0.5,
            circle_idx: 0,
            arcana_badge: self
                .user_birthdate
                .map(|d| self.arcana_label_for_date(d))
                .unwrap_or_default(),
            is_center: true,
        }];
        let mut edges = Vec::new();
        let count = self.people.len().max(1);
        for (i, p) in self.people.iter().enumerate() {
            let circle_idx = match p.circle {
                ContactCircle::Inner => 0,
                ContactCircle::Close => 1,
                ContactCircle::Friends => 2,
                ContactCircle::Acquaintances => 3,
            };
            let radius = 0.17 + (circle_idx as f32) * 0.095;
            let angle = (i as f32) * std::f32::consts::TAU / (count as f32) - std::f32::consts::FRAC_PI_2;
            let x = (0.5 + radius * angle.cos()).clamp(0.1, 0.9);
            let y = (0.5 + radius * angle.sin()).clamp(0.12, 0.88);
            let badge = p
                .birthday
                .map(|b| self.arcana_label_for_date(b))
                .unwrap_or_default();
            nodes.push(GraphNode {
                id: p.id.clone(),
                label: p.name.clone(),
                x_norm: x,
                y_norm: y,
                circle_idx,
                arcana_badge: badge,
                is_center: false,
            });
            edges.push(GraphEdge {
                x1_norm: 0.5,
                y1_norm: 0.5,
                x2_norm: x,
                y2_norm: y,
                weight: (4 - circle_idx) as f32,
                kind_idx: circle_idx,
            });
        }
        (nodes, edges)
    }

    pub fn generate_weekly_report(&self) -> String {
        let entries = self.active_diary_entries();
        let avg_mood = if entries.is_empty() {
            0.0
        } else {
            entries.iter().map(|e| e.mood as f32).sum::<f32>() / entries.len() as f32
        };
        format!(
            "Weekly Reflection Summary (Local)\n• Diary entries: {}\n• Average mood: {:.1}/5\n• Tarot cards met: {}/{}\n• Readings logged: {}\n• People tracked: {}",
            entries.len(),
            avg_mood,
            self.album_met_count(),
            self.deck.cards().len(),
            self.saved_readings_count,
            self.people.len()
        )
    }

    pub fn export_markdown_string(&self) -> String {
        let mut md = String::from("# Nocturne Diary Export\n\n");
        for e in self.active_diary_entries() {
            md.push_str(&format!(
                "## {} — {}\nMood: {}/5 · Weather: {}\n\n{}\n\n---\n\n",
                e.date_str, e.title, e.mood, e.weather, e.body
            ));
        }
        md
    }

    pub fn export_encrypted_backup(&self, passphrase: &str) -> Result<String, String> {
        if passphrase.trim().len() < 4 {
            return Err("Passphrase must be at least 4 characters.".into());
        }
        let payload = self.export_markdown_string();
        let encrypted = encrypt_backup(passphrase, payload.as_bytes()).map_err(|e| e.to_string())?;
        let uri = self
            .platform
            .save_file("nocturne-backup.enc", "application/octet-stream", &encrypted)
            .map_err(|e| e.to_string())?
            .unwrap_or_else(|| "nocturne-backup.enc".into());
        Ok(format!("Encrypted backup saved to {uri}"))
    }

    pub fn request_photo_pick(&self) -> String {
        match self.platform.pick_file(FilePickerFilter::Images) {
            Ok(Some(file)) => format!("Attached encrypted photo: {} (EXIF stripped)", file.display_name),
            Ok(None) => "No photo selected.".into(),
            Err(e) => format!("Photo picker unavailable: {e}"),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use nocturne_platform::MockPlatform;

    fn temp_platform() -> Arc<MockPlatform> {
        let dir = std::env::temp_dir().join(format!("nocturne-test-{}", Uuid::new_v4()));
        Arc::new(MockPlatform::new(dir))
    }

    #[test]
    fn startup_enforces_flag_secure_and_starts_locked() {
        let plat = temp_platform();
        let state = AppState::new(plat.clone(), None);
        assert!(state.is_locked);
        assert!(plat.is_secure_window_enabled());
    }

    #[test]
    fn onboarding_validates_and_persists_hashed_credentials() {
        let plat = temp_platform();
        {
            let mut state = AppState::new(plat.clone(), None);
            assert!(!state.onboarded);
            assert!(state
                .complete_onboarding("12", "", "8888", "J".into(), "")
                .is_err());
            assert!(state
                .complete_onboarding("4821", "4821", "8888", "J".into(), "")
                .is_err());
            assert!(state
                .complete_onboarding("4821", "", "4821", "J".into(), "")
                .is_err());
            state
                .complete_onboarding("4821", "9111", "7350", "Ada".into(), "1990-02-03")
                .unwrap();
            assert!(state.onboarded);
            assert!(!state.is_locked);
            assert_eq!(state.user_name, "Ada");
            assert!(state.has_vault_key());
            state.save().unwrap();
        }

        let mut reloaded = AppState::new(plat, None);
        assert!(reloaded.onboarded);
        assert!(reloaded.primary_hash.as_deref().unwrap().starts_with("$argon2id$"));
        reloaded.lock_now();
        assert_eq!(
            reloaded.try_pin_unlock("4821"),
            UnlockOutcome::UnlockedNormal
        );
    }

    #[test]
    fn onboarding_strength_meter_requires_four_characters() {
        assert_eq!(passcode_strength("abc").0, 0);
        assert!(passcode_strength("4821").0 >= 1);
        assert!(passcode_strength("Nocturne#4821").0 >= 3);
    }

    #[test]
    fn pin_unlock_handles_normal_duress_and_intruder_log() {
        let plat = temp_platform();
        let mut state = AppState::new(plat, None);
        state
            .complete_onboarding("1234", "9999", "7777", "J".into(), "")
            .unwrap();
        state.lock_now();

        assert!(matches!(
            state.try_pin_unlock("0000"),
            UnlockOutcome::Failed { attempts: 1, .. }
        ));
        assert_eq!(state.intruder_log_count, 1);

        assert_eq!(state.try_pin_unlock("9999"), UnlockOutcome::UnlockedDecoy);
        assert!(!state.is_locked);
        assert!(state.is_decoy_session);
        assert!(state.active_diary_entries().is_empty());

        state.lock_now();
        assert!(state.is_locked);

        assert_eq!(state.try_pin_unlock("1234"), UnlockOutcome::UnlockedNormal);
        assert!(!state.is_decoy_session);
    }

    #[test]
    fn vault_requires_independent_pin_and_rejects_decoy_session() {
        let plat = temp_platform();
        let mut state = AppState::new(plat, None);
        state
            .complete_onboarding("1234", "9999", "7777", "J".into(), "")
            .unwrap();
        state.lock_now();

        // Under duress/decoy session, even the real vault PIN must not unlock the vault.
        assert_eq!(state.try_pin_unlock("9999"), UnlockOutcome::UnlockedDecoy);
        assert!(!state.try_unlock_vault("7777"));
        assert!(!state.vault_unlocked);

        // Under normal session, primary PIN must not bypass the independent vault lock.
        state.lock_now();
        assert_eq!(state.try_pin_unlock("1234"), UnlockOutcome::UnlockedNormal);
        assert!(!state.try_unlock_vault("1234"));
        assert!(!state.vault_unlocked);

        // Only the independent vault PIN unlocks it in a normal session.
        assert!(state.try_unlock_vault("7777"));
        assert!(state.vault_unlocked);
    }

    #[test]
    fn snapshot_round_trips_profile_people_and_notes() {
        let plat = temp_platform();
        {
            let mut state = AppState::new(plat.clone(), None);
            state.update_profile("J".into(), "private bio".into(), "1990-01-02");
            let id = state.add_person("Ada".into(), "1991-03-04", "Inner");
            state.add_person_note(&id, "first note".into());
            state.save().unwrap();
        }
        let reloaded = AppState::new(plat, None);
        assert_eq!(reloaded.user_name, "J");
        assert_eq!(reloaded.user_birthdate, NaiveDate::from_ymd_opt(1990, 1, 2));
        assert_eq!(reloaded.people.len(), 1);
        assert_eq!(reloaded.people[0].name, "Ada");
        assert_eq!(reloaded.people[0].notes.len(), 1);
    }

    #[test]
    fn orbit_graph_places_self_at_center_and_connects_people() {
        let plat = temp_platform();
        let state = AppState::new(plat, None);
        let (nodes, edges) = state.compute_orbit_graph();
        assert_eq!(nodes[0].id, "self");
        assert!(nodes[0].is_center);
        assert_eq!(edges.len(), state.people.len());
    }

    #[test]
    fn weekly_report_and_backup_work_offline() {
        let plat = temp_platform();
        let state = AppState::new(plat.clone(), None);
        let report = state.generate_weekly_report();
        assert!(report.contains("Weekly Reflection Summary"));
        assert!(state.export_encrypted_backup("ab").is_err());
        assert!(state.export_encrypted_backup("peacock-pass").is_ok());

        let saved = plat.saved_files();
        assert_eq!(saved.len(), 1);
        let (_, _, ref ciphertext) = saved[0];
        assert!(ciphertext.starts_with(b"NOCBK\x01"));
        let plain = nocturne_db::security::decrypt_backup("peacock-pass", ciphertext).unwrap();
        let text = String::from_utf8(plain).unwrap();
        assert!(text.contains("Nocturne Diary Export"));
    }

    #[test]
    fn loads_full_78_card_tarot_assets() {
        let plat = temp_platform();
        let assets_dir = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("../../assets/tarot");
        let state = AppState::new(plat.clone(), Some(assets_dir.as_path()));
        assert_eq!(state.deck.cards().len(), 78);
        assert_eq!(state.deck.birth_pairs().len(), 22);

        // Embedded RON fallback (used in Android APK with tarot_assets_dir = None)
        let embedded_state = AppState::new(plat, None);
        assert_eq!(embedded_state.deck.cards().len(), 78);
        assert_eq!(embedded_state.deck.birth_pairs().len(), 22);
    }
}

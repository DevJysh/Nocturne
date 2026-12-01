use chrono::{NaiveDate, TimeZone, Utc};
use nocturne_core::diary::{DiaryEntryInput, DiaryRepo, DiaryTemplate, Mood};
use nocturne_core::export::export_markdown;
use nocturne_core::groups::{GroupInput, GroupRepo, RelationshipInput};
use nocturne_core::media::{strip_exif_jpeg, AttachmentInput, AttachmentKind, AttachmentRepo};
use nocturne_core::notes::{
    parse_mentions, parse_wiki_links, ChecklistItem, NoteInput, NoteRepo, SavedSearchInput,
};
use nocturne_core::people::{
    Circle, GiftIdea, InteractionInput, InteractionKind, PeopleRepo, PersonInput,
};
use nocturne_core::reflection::weekly_reflection;
use nocturne_core::settings::SettingsRepo;
use nocturne_core::tarot_store::{ReadingInput, TarotRepo};
use nocturne_db::Database;

fn d(y: i32, m: u32, day: u32) -> NaiveDate {
    NaiveDate::from_ymd_opt(y, m, day).unwrap()
}

#[test]
fn diary_mood_scale_streaks_heatmap_and_on_this_day() {
    let db = Database::open_in_memory().unwrap();
    let repo = DiaryRepo::new(&db);

    assert!(Mood::try_from(0).is_err());
    assert!(Mood::try_from(8).is_err());
    assert_eq!(Mood::try_from(5).unwrap().as_u8(), 5);
    assert!(!Mood::try_from(7).unwrap().feather_label().is_empty());

    // Templates exist and have non-empty body
    assert!(!DiaryTemplate::Gratitude.scaffold().is_empty());
    assert!(!DiaryTemplate::Dream.scaffold().is_empty());
    assert!(!DiaryTemplate::WeeklyReview.scaffold().is_empty());

    // Create entries for streak (Nov 27, 28, 29, 2026) and last year (Nov 29, 2025)
    for (date, mood, title) in [
        (d(2025, 11, 29), 6, "Last Year Memory"),
        (d(2026, 11, 27), 4, "Day 1"),
        (d(2026, 11, 28), 5, "Day 2"),
        (d(2026, 11, 29), 7, "Day 3"),
    ] {
        repo.create(DiaryEntryInput {
            title: title.into(),
            body: format!("Body for {title}"),
            mood: Mood::try_from(mood).unwrap(),
            weather: Some("Clear".into()),
            template: Some(DiaryTemplate::Gratitude),
            tags: vec!["peacock".into(), "evening".into()],
            pinned: date == d(2026, 11, 29),
            favorite: date == d(2026, 11, 29),
            is_vault: false,
            entry_date: date,
        })
        .unwrap();
    }

    assert_eq!(repo.current_streak(d(2026, 11, 29)).unwrap(), 3);
    assert_eq!(repo.longest_streak().unwrap(), 3);

    let heatmap = repo.year_in_feathers(2026).unwrap();
    assert_eq!(heatmap.get(&d(2026, 11, 29)).map(|m| m.as_u8()), Some(7));
    assert_eq!(heatmap.len(), 3);

    let on_this_day = repo.on_this_day(d(2026, 11, 29)).unwrap();
    assert_eq!(on_this_day.len(), 1);
    assert_eq!(on_this_day[0].title, "Last Year Memory");

    // Tag filtering
    let tagged = repo.list_by_tag("peacock").unwrap();
    assert_eq!(tagged.len(), 4);
}

#[test]
fn notes_parsers_lifecycle_and_saved_searches() {
    let links = parse_wiki_links("See [[Peacock Feather]] and [[Tarot Guide|Guide]] plus [[Peacock Feather]].");
    assert_eq!(links, vec!["Peacock Feather", "Tarot Guide"]);

    let mentions = parse_mentions("Met @Maya and @\"Elena Vance\" near email test@example.com");
    assert_eq!(mentions, vec!["Maya", "Elena Vance"]);

    let db = Database::open_in_memory().unwrap();
    let repo = NoteRepo::new(&db);

    let note = repo
        .create(NoteInput {
            title: "Packing List".into(),
            body: "Bring [[Journal]] for @Maya".into(),
            folder: Some("Travel".into()),
            checklist: vec![
                ChecklistItem { text: "Pen".into(), checked: true },
                ChecklistItem { text: "Tarot deck".into(), checked: false },
            ],
            tags: vec!["trip".into()],
            pinned: false,
            is_vault: false,
        })
        .unwrap();

    assert_eq!(note.checklist.len(), 2);
    repo.set_pinned(&note.id, true).unwrap();
    repo.set_archived(&note.id, true).unwrap();
    let fetched = repo.get(&note.id).unwrap().unwrap();
    assert!(fetched.pinned);
    assert!(fetched.archived);

    repo.set_trashed(&note.id, true).unwrap();
    assert!(repo.list_active(None).unwrap().is_empty());

    let saved = repo
        .save_search(SavedSearchInput {
            name: "Travel Notes".into(),
            query: "Tarot".into(),
            filters_json: r#"{"folder":"Travel"}"#.into(),
        })
        .unwrap();
    let all_saved = repo.list_saved_searches().unwrap();
    assert_eq!(all_saved.len(), 1);
    assert_eq!(all_saved[0].id, saved.id);
}

#[test]
fn photo_journal_attachment_and_jpeg_exif_stripping() {
    // Build a synthetic JPEG with SOI + APP1 (Exif GPS secret) + APP0 + SOS + image bytes + EOI
    let mut jpeg = Vec::new();
    jpeg.extend_from_slice(&[0xFF, 0xD8]); // SOI
    // APP1 Exif segment containing secret GPS string
    let exif_payload = b"Exif\0\0GPS_LAT_37.7749_SECRET";
    let app1_len = (exif_payload.len() + 2) as u16;
    jpeg.extend_from_slice(&[0xFF, 0xE1]);
    jpeg.extend_from_slice(&app1_len.to_be_bytes());
    jpeg.extend_from_slice(exif_payload);
    // APP0 JFIF segment (kept)
    let jfif = b"JFIF\0\x01\x01\0\0\x01\0\x01\0\0";
    let app0_len = (jfif.len() + 2) as u16;
    jpeg.extend_from_slice(&[0xFF, 0xE0]);
    jpeg.extend_from_slice(&app0_len.to_be_bytes());
    jpeg.extend_from_slice(jfif);
    // SOS + minimal entropy data + EOI
    jpeg.extend_from_slice(&[0xFF, 0xDA, 0x00, 0x04, 0x00, 0x00, 0x11, 0x22, 0xFF, 0xD9]);

    let stripped = strip_exif_jpeg(&jpeg);
    assert!(stripped.starts_with(&[0xFF, 0xD8]));
    assert!(stripped.ends_with(&[0xFF, 0xD9]));
    assert!(!stripped.windows(10).any(|w| w == b"GPS_LAT_37"), "EXIF must be stripped");
    assert!(stripped.windows(4).any(|w| w == b"JFIF"), "JFIF header should remain");

    let db = Database::open_in_memory().unwrap();
    let repo = AttachmentRepo::new(&db);
    let att = repo
        .create(AttachmentInput {
            owner_kind: "entry".into(),
            owner_id: "e1".into(),
            kind: AttachmentKind::Photo,
            file_path: "/vault/photo1.jpg.enc".into(),
            caption: Some("Moonlit lake".into()),
            mime_type: "image/jpeg".into(),
            exif_stripped: true,
            face_blurred: false,
            duration_secs: None,
            sealed_until: None,
            is_vault: false,
        })
        .unwrap();

    let list = repo.list_for_owner("entry", "e1").unwrap();
    assert_eq!(list.len(), 1);
    assert_eq!(list[0].id, att.id);
    assert!(list[0].exif_stripped);
}

#[test]
fn people_interactions_nudges_groups_and_relationships() {
    let db = Database::open_in_memory().unwrap();
    let people_repo = PeopleRepo::new(&db);
    let group_repo = GroupRepo::new(&db);

    let maya = people_repo
        .create(PersonInput {
            name: "Maya Lin".into(),
            nicknames: vec!["May".into()],
            phones: vec!["+1-555-0100".into()],
            emails: vec!["maya@example.com".into()],
            birthday: Some(d(1996, 5, 20)),
            relationship: Some("Best Friend".into()),
            address: None,
            social_links: vec![],
            how_we_met: Some("University astronomy club".into()),
            facts: Some("Prefers oolong tea".into()),
            likes: vec!["tea".into(), "stargazing".into()],
            dislikes: vec!["crowds".into()],
            gift_ideas: vec![GiftIdea {
                title: "Ceramic teapot".into(),
                budget_cents: Some(4500),
                purchased: false,
                notes: None,
            }],
            private_notes: Some("PRIVATE_NOTE_DO_NOT_EXPORT".into()),
            circle: Circle::Inner,
            nudge_interval_days: None, // Inner defaults to 7 days
        })
        .unwrap();

    let sam = people_repo
        .create(PersonInput {
            name: "Samira".into(),
            nicknames: vec![],
            phones: vec![],
            emails: vec![],
            birthday: None,
            relationship: Some("Colleague".into()),
            address: None,
            social_links: vec![],
            how_we_met: None,
            facts: None,
            likes: vec![],
            dislikes: vec![],
            gift_ideas: vec![],
            private_notes: None,
            circle: Circle::Acquaintances,
            nudge_interval_days: Some(60),
        })
        .unwrap();

    // Custom person_field
    people_repo.set_custom_field(&maya.id, "Coffee Order", "Oat latte").unwrap();
    let fields = people_repo.list_custom_fields(&maya.id).unwrap();
    assert_eq!(fields.len(), 1);
    assert_eq!(fields[0].field_value, "Oat latte");

    // Log interaction 10 days ago for Maya (Inner circle = 7d -> overdue!)
    // and 10 days ago for Samira (custom 60d -> NOT overdue!)
    let ten_days_ago = Utc.with_ymd_and_hms(2026, 11, 19, 12, 0, 0).unwrap();
    let now = Utc.with_ymd_and_hms(2026, 11, 29, 12, 0, 0).unwrap();

    people_repo
        .log_interaction(InteractionInput {
            person_id: maya.id.clone(),
            kind: InteractionKind::Met,
            notes: Some("Tea at the park".into()),
            occurred_at: ten_days_ago,
        })
        .unwrap();
    people_repo
        .log_interaction(InteractionInput {
            person_id: sam.id.clone(),
            kind: InteractionKind::Texted,
            notes: None,
            occurred_at: ten_days_ago,
        })
        .unwrap();

    assert_eq!(people_repo.last_contacted(&maya.id).unwrap(), Some(ten_days_ago));
    let overdue = people_repo.overdue_nudges(now).unwrap();
    assert_eq!(overdue.len(), 1);
    assert_eq!(overdue[0].person.id, maya.id);
    assert_eq!(overdue[0].days_since_contact, Some(10));

    // Groups & memberships
    let grp = group_repo
        .create_group(GroupInput {
            name: "Astronomy Club".into(),
            color: "#19B5C9".into(),
            emblem: "star".into(),
        })
        .unwrap();
    group_repo.add_member(&grp.id, &maya.id).unwrap();
    let members = group_repo.list_members(&grp.id).unwrap();
    assert_eq!(members.len(), 1);
    assert_eq!(members[0].id, maya.id);

    // Relationships
    let rel = group_repo
        .create_relationship(RelationshipInput {
            person_a_id: maya.id.clone(),
            person_b_id: sam.id.clone(),
            kind: "introduced_by".into(),
            weight: 0.8,
            notes: Some("Met at gallery".into()),
        })
        .unwrap();
    assert_eq!(group_repo.list_relationships().unwrap().len(), 1);
    assert_eq!(rel.kind, "introduced_by");
}

#[test]
fn tarot_store_settings_weekly_reflection_and_markdown_export() {
    let db = Database::open_in_memory().unwrap();
    let diary = DiaryRepo::new(&db);
    let people = PeopleRepo::new(&db);
    let tarot = TarotRepo::new(&db);
    let settings = SettingsRepo::new(&db);

    settings.set("theme", "peacock").unwrap();
    assert_eq!(settings.get("theme").unwrap().as_deref(), Some("peacock"));

    let p = people
        .create(PersonInput {
            name: "Aria".into(),
            nicknames: vec![],
            phones: vec![],
            emails: vec![],
            birthday: None,
            relationship: Some("Sister".into()),
            address: None,
            social_links: vec![],
            how_we_met: None,
            facts: None,
            likes: vec![],
            dislikes: vec![],
            gift_ideas: vec![],
            private_notes: Some("SECRET_PRIVATE_NOTE".into()),
            circle: Circle::Inner,
            nudge_interval_days: None,
        })
        .unwrap();

    let e = diary
        .create(DiaryEntryInput {
            title: "Sunday Calm".into(),
            body: "Quiet afternoon with @Aria".into(),
            mood: Mood::try_from(6).unwrap(),
            weather: Some("Breezy".into()),
            template: None,
            tags: vec![],
            pinned: false,
            favorite: false,
            is_vault: false,
            entry_date: d(2026, 11, 29),
        })
        .unwrap();
    people.record_mention("entry", &e.id, &p.id).unwrap();

    // Vault entry should not appear in normal export
    diary
        .create(DiaryEntryInput {
            title: "Hidden Vault Entry".into(),
            body: "TOP_SECRET_VAULT_BODY".into(),
            mood: Mood::try_from(3).unwrap(),
            weather: None,
            template: None,
            tags: vec![],
            pinned: false,
            favorite: false,
            is_vault: true,
            entry_date: d(2026, 11, 29),
        })
        .unwrap();

    tarot
        .save_reading(ReadingInput {
            spread: "3-card".into(),
            cards: vec!["major_17_star".into(), "major_18_moon".into(), "major_19_sun".into()],
            person_id: Some(p.id.clone()),
            notes: Some("Felt hopeful".into()),
            rang_true: Some(true),
            audio_attachment_id: None,
            created_at: Utc.with_ymd_and_hms(2026, 11, 28, 18, 0, 0).unwrap(),
        })
        .unwrap();
    tarot.mark_card_met("major_17_star").unwrap();
    tarot.set_favorite("major_17_star", true).unwrap();
    assert_eq!(tarot.cards_met_count().unwrap(), 1);

    let report = weekly_reflection(&db, d(2026, 11, 23), d(2026, 11, 29)).unwrap();
    assert_eq!(report.entry_count, 1); // excludes vault entry
    assert!((report.average_mood.unwrap() - 6.0).abs() < 0.01);
    assert!(report.tarot_cards_drawn.contains(&"major_17_star".to_string()));
    assert!(report.people_connected.iter().any(|name| name == "Aria"));

    // Markdown export excludes private notes & vault entries by default
    let md_safe = export_markdown(&db, false).unwrap();
    assert!(md_safe.contains("Sunday Calm"));
    assert!(md_safe.contains("Aria"));
    assert!(!md_safe.contains("SECRET_PRIVATE_NOTE"));
    assert!(!md_safe.contains("TOP_SECRET_VAULT_BODY"));

    // Explicit opt-in includes private notes (still excludes vault)
    let md_private = export_markdown(&db, true).unwrap();
    assert!(md_private.contains("SECRET_PRIVATE_NOTE"));
    assert!(!md_private.contains("TOP_SECRET_VAULT_BODY"));
}

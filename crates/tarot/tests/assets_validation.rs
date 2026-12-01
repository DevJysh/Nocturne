use std::collections::HashSet;
use std::path::PathBuf;

use chrono::NaiveDate;
use nocturne_tarot::{
    album_progress, calculate_birth_arcana, card_of_the_day, compatibility_peek, draw_spread,
    generate_quiz, NumberingSystem, SpreadKind, TarotDeck,
};

fn assets_dir() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("..")
        .join("..")
        .join("assets")
        .join("tarot")
}

#[test]
fn real_ron_assets_parse_and_pass_full_validation() {
    let deck = TarotDeck::load_from_dir(&assets_dir())
        .expect("assets/tarot/cards.ron and birth_pairs.ron must parse cleanly");
    if let Err(errors) = deck.validate() {
        panic!("Tarot asset validation failed ({} issues):\n{}", errors.len(), errors.join("\n"));
    }
    assert_eq!(deck.cards().len(), 78);
    assert_eq!(deck.birth_pairs().len(), 22);
}

#[test]
fn real_deck_supports_all_birth_arcana_spreads_quiz_and_album() {
    let deck = TarotDeck::load_from_dir(&assets_dir()).expect("assets load");

    // Verify birth arcana lookups for key dates against the real deck
    let test_dates = [
        (2000, 1, 1),  // 4 single
        (1989, 7, 1),  // 35 -> 8 single
        (1970, 1, 1),  // 19 triad
        (1990, 2, 1),  // 22 Fool + Emperor
        (2000, 2, 29), // leap day 15/6
        (1996, 2, 29), // leap day 38 -> 11/2
    ];
    for (y, m, d) in test_dates {
        let date = NaiveDate::from_ymd_opt(y, m, d).unwrap();
        for numbering in [NumberingSystem::RiderWaite, NumberingSystem::SwappedJusticeStrength] {
            let arcana = calculate_birth_arcana(date, numbering);
            assert!(
                deck.card_by_id(&arcana.personality_card_id).is_some(),
                "missing personality card {}",
                arcana.personality_card_id
            );
            if let Some(ref soul) = arcana.soul_card_id {
                assert!(deck.card_by_id(soul).is_some(), "missing soul card {soul}");
            }
            if let Some(ref third) = arcana.third_card_id {
                assert!(deck.card_by_id(third).is_some(), "missing third card {third}");
            }
            assert!(
                deck.birth_pair_for(&arcana).is_some(),
                "missing birth pair page {}",
                arcana.pair_page_id
            );
        }
    }

    // Compatibility peek with real cards populates shared elements
    let d1 = NaiveDate::from_ymd_opt(1970, 1, 1).unwrap();
    let d2 = NaiveDate::from_ymd_opt(2003, 4, 1).unwrap();
    let peek = compatibility_peek(d1, d2, NumberingSystem::RiderWaite, deck.cards());
    assert!(!peek.shared_cards.is_empty());
    assert!(!peek.shared_elements.is_empty());

    // Card of the Day
    let cotd = card_of_the_day(&deck, NaiveDate::from_ymd_opt(2026, 11, 29).unwrap()).unwrap();
    assert!(deck.card_by_id(&cotd.card_id).is_some());

    // Celtic Cross
    let reading = draw_spread(&deck, SpreadKind::CelticCross, 2026, true, None).unwrap();
    assert_eq!(reading.cards.len(), 10);

    // Quiz
    let quiz = generate_quiz(&deck, 10, 123).unwrap();
    assert_eq!(quiz.len(), 10);

    // Album
    let met: HashSet<String> = ["major_00_fool".to_string()].into_iter().collect();
    let progress = album_progress(&deck, &met);
    assert_eq!(progress.total_cards, 78);
    assert_eq!(progress.met_count, 1);
    assert_eq!(progress.missing_card_ids.len(), 77);
}

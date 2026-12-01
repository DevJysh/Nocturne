use chrono::{Datelike, NaiveDate};
use rand::rngs::StdRng;
use rand::seq::SliceRandom;
use rand::{Rng, SeedableRng};
use serde::{Deserialize, Serialize};

use crate::deck::TarotDeck;
use crate::model::{TarotError, REFLECTION_DISCLAIMER};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum Orientation {
    Upright,
    Reversed,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum SpreadKind {
    OneCard,
    ThreeCard,
    Relationship,
    CelticCross,
}

impl SpreadKind {
    pub fn positions(self) -> &'static [(&'static str, &'static str)] {
        match self {
            SpreadKind::OneCard => &[("Present Focus", "The core theme inviting reflection today.")],
            SpreadKind::ThreeCard => &[
                ("Past", "Influences and roots leading into this moment."),
                ("Present", "What is active and asking for attention now."),
                ("Path Ahead", "Where your current momentum is tending."),
            ],
            SpreadKind::Relationship => &[
                ("You", "What you bring to the connection right now."),
                ("Them", "The energy or perspective the other person brings."),
                ("The Bond", "The shared space between you."),
                ("Challenge", "Friction or blind spots asking for care."),
                ("Growth Together", "How this connection can deepen with intention."),
            ],
            SpreadKind::CelticCross => &[
                ("Present Situation", "The heart of the matter right now."),
                ("Crossing", "What challenges, supports, or intersects the moment."),
                ("Foundation", "Deep roots and underlying assumptions."),
                ("Recent Past", "What is receding or recently settled."),
                ("Crown", "Conscious goals, hopes, or highest perspective."),
                ("Near Future", "What is emerging next in the short term."),
                ("Self", "Your inner stance and personal agency."),
                ("Environment", "People, context, and outer influences."),
                ("Hopes & Fears", "What you long for and what you hesitate around."),
                ("Synthesis", "The integrated takeaway if you stay on this trajectory."),
            ],
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DrawnCard {
    pub card_id: String,
    pub orientation: Orientation,
    pub position_index: usize,
    pub position_name: String,
    pub position_meaning: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SpreadReading {
    pub kind: SpreadKind,
    pub cards: Vec<DrawnCard>,
    pub subject_person: Option<String>,
    pub disclaimer: String,
}

fn splitmix64(mut x: u64) -> u64 {
    x = x.wrapping_add(0x9e37_79b9_7f4a_7c15);
    x = (x ^ (x >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
    x = (x ^ (x >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
    x ^ (x >> 31)
}

pub fn card_of_the_day(deck: &TarotDeck, date: NaiveDate) -> Option<DrawnCard> {
    let cards = deck.cards();
    if cards.is_empty() {
        return None;
    }
    let key = ((date.year() as i64 as u64) << 16)
        ^ ((date.month() as u64) << 8)
        ^ (date.day() as u64);
    let idx = (splitmix64(key) as usize) % cards.len();
    let card = &cards[idx];

    Some(DrawnCard {
        card_id: card.id.clone(),
        orientation: Orientation::Upright,
        position_index: 0,
        position_name: "Card of the Day".to_string(),
        position_meaning: "A daily lens for quiet reflection.".to_string(),
    })
}

pub fn draw_spread(
    deck: &TarotDeck,
    kind: SpreadKind,
    seed: u64,
    allow_reversals: bool,
    subject_person: Option<String>,
) -> Result<SpreadReading, TarotError> {
    let positions = kind.positions();
    let needed = positions.len();
    let available = deck.cards().len();
    if available < needed {
        return Err(TarotError::InsufficientCards { needed, available });
    }

    let mut rng = StdRng::seed_from_u64(seed);
    let mut indices: Vec<usize> = (0..available).collect();
    indices.shuffle(&mut rng);

    let drawn = positions
        .iter()
        .enumerate()
        .map(|(i, (name, meaning))| {
            let card = &deck.cards()[indices[i]];
            let orientation = if allow_reversals && rng.gen_bool(0.35) {
                Orientation::Reversed
            } else {
                Orientation::Upright
            };
            DrawnCard {
                card_id: card.id.clone(),
                orientation,
                position_index: i,
                position_name: (*name).to_string(),
                position_meaning: (*meaning).to_string(),
            }
        })
        .collect();

    Ok(SpreadReading {
        kind,
        cards: drawn,
        subject_person,
        disclaimer: REFLECTION_DISCLAIMER.to_string(),
    })
}

#[cfg(test)]
mod tests {
    use std::collections::HashSet;

    use super::*;
    use crate::deck::test_helpers::sample_card;
    use crate::model::{Arcana, Element};

    fn make_deck_with_n_cards(n: usize) -> TarotDeck {
        let cards = (0..n)
            .map(|i| {
                sample_card(
                    &format!("card_{i:02}"),
                    i as u8,
                    &format!("Card {i}"),
                    Arcana::Major,
                    None,
                    Element::Air,
                    Some("Mercury"),
                    None,
                    &["focus"],
                )
            })
            .collect();
        TarotDeck::from_parts(cards, vec![])
    }

    #[test]
    fn card_of_the_day_is_deterministic_per_date() {
        let deck = make_deck_with_n_cards(78);
        let d1 = NaiveDate::from_ymd_opt(2026, 11, 29).unwrap();
        let d2 = NaiveDate::from_ymd_opt(2026, 11, 30).unwrap();

        let first = card_of_the_day(&deck, d1).unwrap();
        let repeat = card_of_the_day(&deck, d1).unwrap();
        assert_eq!(first, repeat);

        let next_day = card_of_the_day(&deck, d2).unwrap();
        assert!(deck.card_by_id(&next_day.card_id).is_some());
        assert_ne!(first.card_id, next_day.card_id);
    }

    #[test]
    fn spreads_draw_expected_counts_unique_cards_and_are_seeded() {
        let deck = make_deck_with_n_cards(78);

        for (kind, expected_len) in [
            (SpreadKind::OneCard, 1),
            (SpreadKind::ThreeCard, 3),
            (SpreadKind::Relationship, 5),
            (SpreadKind::CelticCross, 10),
        ] {
            let r1 = draw_spread(&deck, kind, 42, true, Some("Alex".into())).unwrap();
            let r2 = draw_spread(&deck, kind, 42, true, Some("Alex".into())).unwrap();
            assert_eq!(r1, r2, "same seed must reproduce identical spread");
            assert_eq!(r1.cards.len(), expected_len);
            let unique: HashSet<_> = r1.cards.iter().map(|c| &c.card_id).collect();
            assert_eq!(unique.len(), expected_len, "no duplicate cards in a spread");
            assert!(r1.disclaimer.to_lowercase().contains("reflection"));
        }
    }

    #[test]
    fn spread_without_reversals_draws_only_upright() {
        let deck = make_deck_with_n_cards(20);
        let reading = draw_spread(&deck, SpreadKind::CelticCross, 99, false, None).unwrap();
        assert!(reading.cards.iter().all(|c| c.orientation == Orientation::Upright));
    }

    #[test]
    fn spread_errors_when_deck_too_small() {
        let deck = make_deck_with_n_cards(3);
        let err = draw_spread(&deck, SpreadKind::CelticCross, 1, true, None).unwrap_err();
        assert!(matches!(err, TarotError::InsufficientCards { needed: 10, available: 3 }));
    }
}

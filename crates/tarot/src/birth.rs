use std::collections::HashSet;

use chrono::{Datelike, NaiveDate};
use serde::{Deserialize, Serialize};

use crate::model::{Element, NumberingSystem, TarotCard, REFLECTION_DISCLAIMER};

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct BirthArcana {
    pub personality_number: u8,
    pub soul_number: Option<u8>,
    pub third_number: Option<u8>,
    pub personality_card_id: String,
    pub soul_card_id: Option<String>,
    pub third_card_id: Option<String>,
    pub pair_page_id: String,
    pub numbering: NumberingSystem,
}

impl BirthArcana {
    pub fn all_card_ids(&self) -> Vec<&str> {
        let mut ids = vec![self.personality_card_id.as_str()];
        if let Some(ref third) = self.third_card_id {
            ids.push(third.as_str());
        }
        if let Some(ref soul) = self.soul_card_id {
            ids.push(soul.as_str());
        }
        ids
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CompatibilityPeek {
    pub person_a: BirthArcana,
    pub person_b: BirthArcana,
    pub shared_cards: Vec<String>,
    pub shared_elements: Vec<Element>,
    pub reflection_summary: String,
    pub reflection_prompts: Vec<String>,
    pub disclaimer: String,
}

fn digit_sum(mut n: u32) -> u32 {
    let mut sum = 0;
    while n > 0 {
        sum += n % 10;
        n /= 10;
    }
    sum
}

pub fn card_id_for_major_number(number: u8, numbering: NumberingSystem) -> String {
    let id = match number {
        0 | 22 => "major_00_fool",
        1 => "major_01_magician",
        2 => "major_02_high_priestess",
        3 => "major_03_empress",
        4 => "major_04_emperor",
        5 => "major_05_hierophant",
        6 => "major_06_lovers",
        7 => "major_07_chariot",
        8 => match numbering {
            NumberingSystem::RiderWaite => "major_08_strength",
            NumberingSystem::SwappedJusticeStrength => "major_11_justice",
        },
        9 => "major_09_hermit",
        10 => "major_10_wheel_of_fortune",
        11 => match numbering {
            NumberingSystem::RiderWaite => "major_11_justice",
            NumberingSystem::SwappedJusticeStrength => "major_08_strength",
        },
        12 => "major_12_hanged_man",
        13 => "major_13_death",
        14 => "major_14_temperance",
        15 => "major_15_devil",
        16 => "major_16_tower",
        17 => "major_17_star",
        18 => "major_18_moon",
        19 => "major_19_sun",
        20 => "major_20_judgement",
        21 => "major_21_world",
        _ => "major_00_fool",
    };
    id.to_string()
}

pub fn pair_page_id_for(personality_number: u8) -> &'static str {
    match personality_number {
        1 => "birth_01_magician",
        2 => "birth_02_high_priestess",
        3 => "birth_03_empress",
        4 => "birth_04_emperor",
        5 => "birth_05_hierophant",
        6 => "birth_06_lovers",
        7 => "birth_07_chariot",
        8 => "birth_08_strength",
        9 => "birth_09_hermit",
        10 => "birth_10_01_wheel_magician",
        11 => "birth_11_02_justice_priestess",
        12 => "birth_12_03_hanged_empress",
        13 => "birth_13_04_death_emperor",
        14 => "birth_14_05_temperance_hierophant",
        15 => "birth_15_06_devil_lovers",
        16 => "birth_16_07_tower_chariot",
        17 => "birth_17_08_star_strength",
        18 => "birth_18_09_moon_hermit",
        19 => "birth_19_10_01_sun_wheel_magician",
        20 => "birth_20_02_judgement_priestess",
        21 => "birth_21_03_world_empress",
        22 => "birth_22_04_fool_emperor",
        _ => "birth_22_04_fool_emperor",
    }
}

pub fn calculate_birth_arcana(date: NaiveDate, numbering: NumberingSystem) -> BirthArcana {
    let mut total =
        digit_sum(date.year().unsigned_abs()) + digit_sum(date.month()) + digit_sum(date.day());

    while total > 22 {
        total = digit_sum(total);
    }

    let personality_number = total as u8;
    let (soul_number, third_number) = match personality_number {
        1..=9 => (None, None),
        19 => (Some(1), Some(10)),
        22 => (Some(4), None),
        n => (Some(digit_sum(n as u32) as u8), None),
    };

    BirthArcana {
        personality_number,
        soul_number,
        third_number,
        personality_card_id: card_id_for_major_number(personality_number, numbering),
        soul_card_id: soul_number.map(|n| card_id_for_major_number(n, numbering)),
        third_card_id: third_number.map(|n| card_id_for_major_number(n, numbering)),
        pair_page_id: pair_page_id_for(personality_number).to_string(),
        numbering,
    }
}

pub fn compatibility_peek(
    date_a: NaiveDate,
    date_b: NaiveDate,
    numbering: NumberingSystem,
    cards: &[TarotCard],
) -> CompatibilityPeek {
    let person_a = calculate_birth_arcana(date_a, numbering);
    let person_b = calculate_birth_arcana(date_b, numbering);

    let b_ids: HashSet<&str> = person_b.all_card_ids().into_iter().collect();
    let mut shared_cards = Vec::new();
    for id in person_a.all_card_ids() {
        if b_ids.contains(id) && !shared_cards.iter().any(|s| s == id) {
            shared_cards.push(id.to_string());
        }
    }

    let elements_for = |arcana: &BirthArcana| -> Vec<Element> {
        let mut elems = Vec::new();
        for id in arcana.all_card_ids() {
            if let Some(card) = cards.iter().find(|c| c.id == id) {
                if !elems.contains(&card.element) {
                    elems.push(card.element);
                }
            }
        }
        elems
    };

    let elems_a = elements_for(&person_a);
    let elems_b = elements_for(&person_b);
    let shared_elements: Vec<Element> =
        elems_a.into_iter().filter(|e| elems_b.contains(e)).collect();

    let reflection_summary = if !shared_cards.is_empty() {
        format!(
            "Your birth arcana share {} archetype(s), creating an immediate sense of recognition and shared rhythm alongside your distinct paths.",
            shared_cards.len()
        )
    } else if !shared_elements.is_empty() {
        "While your birth cards walk different archetypes, you share elemental ground that supports mutual understanding.".to_string()
    } else {
        "Your birth arcana bring contrasting perspectives into the room—an invitation to learn from each other's pacing and priorities.".to_string()
    };

    let reflection_prompts = vec![
        "Where do our natural instincts harmonize effortlessly, and where do they balance each other?"
            .to_string(),
        "What does the other person's archetype remind me to slow down and notice?".to_string(),
        "How can we honor both of our communication styles when navigating a turning point?"
            .to_string(),
    ];

    CompatibilityPeek {
        person_a,
        person_b,
        shared_cards,
        shared_elements,
        reflection_summary,
        reflection_prompts,
        disclaimer: REFLECTION_DISCLAIMER.to_string(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn d(y: i32, m: u32, day: u32) -> NaiveDate {
        NaiveDate::from_ymd_opt(y, m, day).expect("valid date")
    }

    #[test]
    fn ordinary_date_produces_personality_and_soul_pair() {
        // 1990-01-01 -> 1+9+9+0+1+1 = 21 -> Personality 21 (World), Soul 3 (Empress)
        let res = calculate_birth_arcana(d(1990, 1, 1), NumberingSystem::RiderWaite);
        assert_eq!(res.personality_number, 21);
        assert_eq!(res.soul_number, Some(3));
        assert_eq!(res.third_number, None);
        assert_eq!(res.personality_card_id, "major_21_world");
        assert_eq!(res.soul_card_id.as_deref(), Some("major_03_empress"));
        assert_eq!(res.pair_page_id, "birth_21_03_world_empress");
    }

    #[test]
    fn total_22_stays_fool_and_emperor() {
        // 1990-02-01 -> 1+9+9+0+2+1 = 22
        let res = calculate_birth_arcana(d(1990, 2, 1), NumberingSystem::RiderWaite);
        assert_eq!(res.personality_number, 22);
        assert_eq!(res.soul_number, Some(4));
        assert_eq!(res.third_number, None);
        assert_eq!(res.personality_card_id, "major_00_fool");
        assert_eq!(res.soul_card_id.as_deref(), Some("major_04_emperor"));
        assert_eq!(res.pair_page_id, "birth_22_04_fool_emperor");
    }

    #[test]
    fn total_19_gives_sun_wheel_magician_triad() {
        // 1970-01-01 -> 1+9+7+0+1+1 = 19
        let res = calculate_birth_arcana(d(1970, 1, 1), NumberingSystem::RiderWaite);
        assert_eq!(res.personality_number, 19);
        assert_eq!(res.soul_number, Some(1));
        assert_eq!(res.third_number, Some(10));
        assert_eq!(res.personality_card_id, "major_19_sun");
        assert_eq!(res.soul_card_id.as_deref(), Some("major_01_magician"));
        assert_eq!(res.third_card_id.as_deref(), Some("major_10_wheel_of_fortune"));
        assert_eq!(res.pair_page_id, "birth_19_10_01_sun_wheel_magician");
    }

    #[test]
    fn single_digit_1_to_9_produces_single_card() {
        // 2000-01-01 -> 2+0+0+0+1+1 = 4 (Emperor)
        let res = calculate_birth_arcana(d(2000, 1, 1), NumberingSystem::RiderWaite);
        assert_eq!(res.personality_number, 4);
        assert_eq!(res.soul_number, None);
        assert_eq!(res.third_number, None);
        assert_eq!(res.personality_card_id, "major_04_emperor");
        assert_eq!(res.soul_card_id, None);
        assert_eq!(res.pair_page_id, "birth_04_emperor");
    }

    #[test]
    fn digit_sum_35_reduces_to_8() {
        // 1989-07-01 -> 1+9+8+9+7+1 = 35 -> 3+5 = 8
        let res = calculate_birth_arcana(d(1989, 7, 1), NumberingSystem::RiderWaite);
        assert_eq!(res.personality_number, 8);
        assert_eq!(res.soul_number, None);
        assert_eq!(res.personality_card_id, "major_08_strength");
        assert_eq!(res.pair_page_id, "birth_08_strength");
    }

    #[test]
    fn leap_day_feb_29_calculates_correctly() {
        // 2000-02-29 -> 2+0+0+0+2+2+9 = 15 -> 15 Devil / 6 Lovers
        let res = calculate_birth_arcana(d(2000, 2, 29), NumberingSystem::RiderWaite);
        assert_eq!(res.personality_number, 15);
        assert_eq!(res.soul_number, Some(6));
        assert_eq!(res.personality_card_id, "major_15_devil");
        assert_eq!(res.soul_card_id.as_deref(), Some("major_06_lovers"));
        assert_eq!(res.pair_page_id, "birth_15_06_devil_lovers");

        // 1996-02-29 -> 1+9+9+6+2+2+9 = 38 -> 11 -> 11 Justice / 2 High Priestess
        let res2 = calculate_birth_arcana(d(1996, 2, 29), NumberingSystem::RiderWaite);
        assert_eq!(res2.personality_number, 11);
        assert_eq!(res2.soul_number, Some(2));
        assert_eq!(res2.personality_card_id, "major_11_justice");
        assert_eq!(res2.soul_card_id.as_deref(), Some("major_02_high_priestess"));
    }

    #[test]
    fn swapped_numbering_swaps_strength_8_and_justice_11() {
        // 1989-07-01 -> 35 -> 8
        let eight = calculate_birth_arcana(d(1989, 7, 1), NumberingSystem::SwappedJusticeStrength);
        assert_eq!(eight.personality_number, 8);
        assert_eq!(eight.personality_card_id, "major_11_justice");

        // 1996-02-29 -> 38 -> 11 / 2
        let eleven =
            calculate_birth_arcana(d(1996, 2, 29), NumberingSystem::SwappedJusticeStrength);
        assert_eq!(eleven.personality_number, 11);
        assert_eq!(eleven.personality_card_id, "major_08_strength");
        assert_eq!(eleven.soul_card_id.as_deref(), Some("major_02_high_priestess"));

        // 1950-01-01 -> 1+9+5+0+1+1 = 17 -> 17 Star / 8 (Justice when swapped)
        let seventeen =
            calculate_birth_arcana(d(1950, 1, 1), NumberingSystem::SwappedJusticeStrength);
        assert_eq!(seventeen.personality_number, 17);
        assert_eq!(seventeen.soul_number, Some(8));
        assert_eq!(seventeen.personality_card_id, "major_17_star");
        assert_eq!(seventeen.soul_card_id.as_deref(), Some("major_11_justice"));
    }

    #[test]
    fn all_table_pairs_10_through_22_match_master_plan() {
        let cases: &[(NaiveDate, u8, u8, &str, &str)] = &[
            (d(2003, 4, 1), 10, 1, "major_10_wheel_of_fortune", "major_01_magician"),
            (d(2004, 4, 1), 11, 2, "major_11_justice", "major_02_high_priestess"),
            (d(2005, 4, 1), 12, 3, "major_12_hanged_man", "major_03_empress"),
            (d(2006, 4, 1), 13, 4, "major_13_death", "major_04_emperor"),
            (d(2007, 4, 1), 14, 5, "major_14_temperance", "major_05_hierophant"),
            (d(2008, 4, 1), 15, 6, "major_15_devil", "major_06_lovers"),
            (d(2009, 4, 1), 16, 7, "major_16_tower", "major_07_chariot"),
            (d(1950, 1, 1), 17, 8, "major_17_star", "major_08_strength"),
            (d(1960, 1, 1), 18, 9, "major_18_moon", "major_09_hermit"),
            (d(1970, 1, 1), 19, 1, "major_19_sun", "major_01_magician"),
            (d(1980, 1, 1), 20, 2, "major_20_judgement", "major_02_high_priestess"),
            (d(1990, 1, 1), 21, 3, "major_21_world", "major_03_empress"),
            (d(1990, 2, 1), 22, 4, "major_00_fool", "major_04_emperor"),
        ];

        for (date, expected_p, expected_s, expected_p_id, expected_s_id) in cases {
            let res = calculate_birth_arcana(*date, NumberingSystem::RiderWaite);
            assert_eq!(res.personality_number, *expected_p, "date {date}");
            assert_eq!(res.soul_number, Some(*expected_s), "date {date}");
            assert_eq!(res.personality_card_id, *expected_p_id, "date {date}");
            assert_eq!(res.soul_card_id.as_deref(), Some(*expected_s_id), "date {date}");
        }
    }

    #[test]
    fn compatibility_peek_finds_shared_cards_and_includes_disclaimer() {
        let peek = compatibility_peek(
            d(1970, 1, 1),
            d(2003, 4, 1),
            NumberingSystem::RiderWaite,
            &[],
        );
        assert!(peek.shared_cards.contains(&"major_10_wheel_of_fortune".to_string()));
        assert!(peek.shared_cards.contains(&"major_01_magician".to_string()));
        assert!(!peek.reflection_summary.is_empty());
        assert!(!peek.reflection_prompts.is_empty());
        assert!(peek.disclaimer.to_lowercase().contains("reflection"));
    }
}

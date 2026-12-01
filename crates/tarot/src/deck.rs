use std::collections::{HashMap, HashSet};
use std::fs;
use std::path::Path;

use crate::birth::{pair_page_id_for, BirthArcana};
use crate::model::{Arcana, BirthPairPage, Element, NumberingSystem, Suit, TarotCard, TarotError};

const FORBIDDEN_MOTIFS: &[&str] = &["cocoon", "chrysalis"];

#[derive(Debug, Clone, Default)]
pub struct DeckFilter {
    pub query: Option<String>,
    pub arcana: Option<Arcana>,
    pub suit: Option<Suit>,
    pub element: Option<Element>,
    pub planet: Option<String>,
    pub zodiac: Option<String>,
    pub only_drawn: bool,
    pub only_favorites: bool,
    pub numbering: NumberingSystem,
}

#[derive(Debug, Clone)]
pub struct TarotDeck {
    cards: Vec<TarotCard>,
    birth_pairs: Vec<BirthPairPage>,
}

impl TarotDeck {
    pub fn from_parts(cards: Vec<TarotCard>, birth_pairs: Vec<BirthPairPage>) -> Self {
        Self { cards, birth_pairs }
    }

    pub fn from_ron(cards_ron: &str, birth_pairs_ron: &str) -> Result<Self, TarotError> {
        let cards: Vec<TarotCard> = ron::from_str(cards_ron)?;
        let birth_pairs: Vec<BirthPairPage> = ron::from_str(birth_pairs_ron)?;
        Ok(Self { cards, birth_pairs })
    }

    pub fn load_from_dir(dir: &Path) -> Result<Self, TarotError> {
        let cards_ron = fs::read_to_string(dir.join("cards.ron"))?;
        let birth_pairs_ron = fs::read_to_string(dir.join("birth_pairs.ron"))?;
        Self::from_ron(&cards_ron, &birth_pairs_ron)
    }

    pub fn cards(&self) -> &[TarotCard] {
        &self.cards
    }

    pub fn birth_pairs(&self) -> &[BirthPairPage] {
        &self.birth_pairs
    }

    pub fn card_by_id(&self, id: &str) -> Option<&TarotCard> {
        self.cards.iter().find(|c| c.id == id)
    }

    pub fn birth_pair_by_id(&self, id: &str) -> Option<&BirthPairPage> {
        self.birth_pairs.iter().find(|p| p.id == id)
    }

    pub fn birth_pair_for(&self, arcana: &BirthArcana) -> Option<&BirthPairPage> {
        self.birth_pair_by_id(&arcana.pair_page_id)
    }

    pub fn display_number(card: &TarotCard, numbering: NumberingSystem) -> u8 {
        if card.arcana == Arcana::Major && numbering == NumberingSystem::SwappedJusticeStrength {
            match card.number {
                8 => 11,
                11 => 8,
                n => n,
            }
        } else {
            card.number
        }
    }

    pub fn validate(&self) -> Result<(), Vec<String>> {
        let mut errors = Vec::new();

        if self.cards.len() != 78 {
            errors.push(format!("Expected 78 tarot cards, found {}", self.cards.len()));
        }

        let mut seen_card_ids = HashSet::new();
        let mut major_numbers = HashSet::new();
        let mut minor_by_suit: HashMap<Suit, HashSet<u8>> = HashMap::new();

        for card in &self.cards {
            if card.id.trim().is_empty() {
                errors.push("Card has empty id".to_string());
            } else if !seen_card_ids.insert(card.id.as_str()) {
                errors.push(format!("Duplicate card id: {}", card.id));
            }

            match card.arcana {
                Arcana::Major => {
                    if card.suit.is_some() {
                        errors.push(format!("Major card {} must have suit: None", card.id));
                    }
                    if card.number > 21 {
                        errors.push(format!(
                            "Major card {} has out-of-range number {}",
                            card.id, card.number
                        ));
                    } else if !major_numbers.insert(card.number) {
                        errors.push(format!("Duplicate Major Arcana number {}", card.number));
                    }
                }
                Arcana::Minor => match card.suit {
                    None => errors.push(format!("Minor card {} must have a suit", card.id)),
                    Some(suit) => {
                        if !(1..=14).contains(&card.number) {
                            errors.push(format!(
                                "Minor card {} has out-of-range number {}",
                                card.id, card.number
                            ));
                        } else if !minor_by_suit.entry(suit).or_default().insert(card.number) {
                            errors.push(format!(
                                "Duplicate Minor Arcana number {} in {:?}",
                                card.number, suit
                            ));
                        }
                    }
                },
            }

            let text_fields: &[(&str, &str)] = &[
                ("name", &card.name),
                ("overview", &card.overview),
                ("upright", &card.upright),
                ("reversed", &card.reversed),
                ("love", &card.love),
                ("work", &card.work),
                ("self_growth", &card.self_growth),
                ("shadow", &card.shadow),
                ("symbolism", &card.symbolism),
                ("journal_prompt", &card.journal_prompt),
                ("affirmation", &card.affirmation),
            ];
            for (field, value) in text_fields {
                if value.trim().is_empty() {
                    errors.push(format!("Card {} has empty field `{field}`", card.id));
                }
                check_forbidden_motifs(&card.id, field, value, &mut errors);
            }

            if card.keywords.is_empty() || card.keywords.iter().any(|k| k.trim().is_empty()) {
                errors.push(format!("Card {} must have non-empty keywords", card.id));
            }
            if card.related_cards.is_empty() {
                errors.push(format!("Card {} must have at least one related card", card.id));
            }
            if card.planet.as_deref().is_some_and(|s| s.trim().is_empty()) {
                errors.push(format!("Card {} has empty Some(\"\") planet", card.id));
            }
            if card.zodiac.as_deref().is_some_and(|s| s.trim().is_empty()) {
                errors.push(format!("Card {} has empty Some(\"\") zodiac", card.id));
            }
        }

        for card in &self.cards {
            for rel in &card.related_cards {
                if !seen_card_ids.contains(rel.as_str()) {
                    errors.push(format!(
                        "Card {} references unknown related card `{rel}`",
                        card.id
                    ));
                }
            }
        }

        for n in 0..=21 {
            if !major_numbers.contains(&n) {
                errors.push(format!("Missing Major Arcana number {n}"));
            }
        }
        for suit in [Suit::Wands, Suit::Cups, Suit::Swords, Suit::Pentacles] {
            let nums = minor_by_suit.get(&suit);
            for n in 1..=14 {
                if !nums.is_some_and(|set| set.contains(&n)) {
                    errors.push(format!("Missing Minor Arcana {:?} number {n}", suit));
                }
            }
        }

        if self.birth_pairs.len() != 22 {
            errors.push(format!(
                "Expected 22 birth pair pages (1-9 singles, 11 pairs, 19 triad, 22 Fool+Emperor), found {}",
                self.birth_pairs.len()
            ));
        }

        let mut seen_pair_ids = HashSet::new();
        for pair in &self.birth_pairs {
            if pair.id.trim().is_empty() {
                errors.push("BirthPairPage has empty id".to_string());
            } else if !seen_pair_ids.insert(pair.id.as_str()) {
                errors.push(format!("Duplicate birth pair id: {}", pair.id));
            }

            if !seen_card_ids.contains(pair.personality_card_id.as_str()) {
                errors.push(format!(
                    "BirthPairPage {} references unknown personality_card_id `{}`",
                    pair.id, pair.personality_card_id
                ));
            }
            if let Some(ref soul) = pair.soul_card_id {
                if !seen_card_ids.contains(soul.as_str()) {
                    errors.push(format!(
                        "BirthPairPage {} references unknown soul_card_id `{soul}`",
                        pair.id
                    ));
                }
            }
            if let Some(ref third) = pair.third_card_id {
                if !seen_card_ids.contains(third.as_str()) {
                    errors.push(format!(
                        "BirthPairPage {} references unknown third_card_id `{third}`",
                        pair.id
                    ));
                }
            }

            let text_fields: &[(&str, &str)] = &[
                ("title", &pair.title),
                ("personality_text", &pair.personality_text),
                ("soul_text", &pair.soul_text),
                ("combined_dynamic", &pair.combined_dynamic),
                ("advice", &pair.advice),
                ("journal_prompt", &pair.journal_prompt),
            ];
            for (field, value) in text_fields {
                if value.trim().is_empty() {
                    errors.push(format!("BirthPairPage {} has empty field `{field}`", pair.id));
                }
                check_forbidden_motifs(&pair.id, field, value, &mut errors);
            }
            if pair.strengths.is_empty() || pair.strengths.iter().any(|s| s.trim().is_empty()) {
                errors.push(format!("BirthPairPage {} must have non-empty strengths", pair.id));
            }
            if pair.challenges.is_empty() || pair.challenges.iter().any(|s| s.trim().is_empty()) {
                errors.push(format!("BirthPairPage {} must have non-empty challenges", pair.id));
            }
            for s in pair.strengths.iter().chain(pair.challenges.iter()) {
                check_forbidden_motifs(&pair.id, "strengths/challenges", s, &mut errors);
            }
        }

        for n in 1..=22 {
            let expected_id = pair_page_id_for(n);
            if !seen_pair_ids.contains(expected_id) {
                errors.push(format!("Missing birth pair page `{expected_id}`"));
            }
        }

        if errors.is_empty() {
            Ok(())
        } else {
            Err(errors)
        }
    }

    pub fn filter(
        &self,
        filter: &DeckFilter,
        drawn_ids: &HashSet<String>,
        favorite_ids: &HashSet<String>,
    ) -> Vec<&TarotCard> {
        let query = filter
            .query
            .as_deref()
            .map(|q| q.trim().to_lowercase())
            .filter(|q| !q.is_empty());
        let planet_q = filter
            .planet
            .as_deref()
            .map(|p| p.trim().to_lowercase())
            .filter(|p| !p.is_empty());
        let zodiac_q = filter
            .zodiac
            .as_deref()
            .map(|z| z.trim().to_lowercase())
            .filter(|z| !z.is_empty());

        self.cards
            .iter()
            .filter(|card| {
                if let Some(arcana) = filter.arcana {
                    if card.arcana != arcana {
                        return false;
                    }
                }
                if let Some(suit) = filter.suit {
                    if card.suit != Some(suit) {
                        return false;
                    }
                }
                if let Some(element) = filter.element {
                    if card.element != element {
                        return false;
                    }
                }
                if let Some(ref pq) = planet_q {
                    match card.planet.as_deref() {
                        Some(p) if p.to_lowercase().contains(pq) => {}
                        _ => return false,
                    }
                }
                if let Some(ref zq) = zodiac_q {
                    match card.zodiac.as_deref() {
                        Some(z) if z.to_lowercase().contains(zq) => {}
                        _ => return false,
                    }
                }
                if filter.only_drawn && !drawn_ids.contains(&card.id) {
                    return false;
                }
                if filter.only_favorites && !favorite_ids.contains(&card.id) {
                    return false;
                }
                if let Some(ref q) = query {
                    let display_num = Self::display_number(card, filter.numbering).to_string();
                    let name_match = card.name.to_lowercase().contains(q);
                    let kw_match = card.keywords.iter().any(|k| k.to_lowercase().contains(q));
                    let num_match = display_num == *q;
                    if !(name_match || kw_match || num_match) {
                        return false;
                    }
                }
                true
            })
            .collect()
    }
}

fn check_forbidden_motifs(owner_id: &str, field: &str, value: &str, errors: &mut Vec<String>) {
    let lower = value.to_lowercase();
    for motif in FORBIDDEN_MOTIFS {
        if lower.contains(motif) {
            errors.push(format!(
                "{owner_id}.{field} contains forbidden motif `{motif}`"
            ));
        }
    }
}

#[cfg(test)]
pub(crate) mod test_helpers {
    use super::*;

    #[allow(clippy::too_many_arguments)]
    pub fn sample_card(
        id: &str,
        number: u8,
        name: &str,
        arcana: Arcana,
        suit: Option<Suit>,
        element: Element,
        planet: Option<&str>,
        zodiac: Option<&str>,
        keywords: &[&str],
    ) -> TarotCard {
        TarotCard {
            id: id.to_string(),
            number,
            name: name.to_string(),
            arcana,
            suit,
            element,
            planet: planet.map(str::to_string),
            zodiac: zodiac.map(str::to_string),
            keywords: keywords.iter().map(|s| s.to_string()).collect(),
            overview: format!("Overview of {name}"),
            upright: format!("Upright meaning of {name}"),
            reversed: format!("Reversed meaning of {name}"),
            love: format!("Love reflection for {name}"),
            work: format!("Work reflection for {name}"),
            self_growth: format!("Growth reflection for {name}"),
            shadow: format!("Shadow reflection for {name}"),
            symbolism: format!("Peacock symbolism for {name}"),
            journal_prompt: format!("What does {name} invite you to notice?"),
            affirmation: format!("I walk with the clarity of {name}."),
            related_cards: vec!["major_00_fool".to_string()],
        }
    }

    pub fn sample_deck() -> TarotDeck {
        let cards = vec![
            sample_card(
                "major_00_fool",
                0,
                "The Fool",
                Arcana::Major,
                None,
                Element::Air,
                Some("Uranus"),
                None,
                &["beginnings", "trust", "leap"],
            ),
            sample_card(
                "major_08_strength",
                8,
                "Strength",
                Arcana::Major,
                None,
                Element::Fire,
                Some("Sun"),
                Some("Leo"),
                &["courage", "compassion", "steadiness"],
            ),
            sample_card(
                "major_11_justice",
                11,
                "Justice",
                Arcana::Major,
                None,
                Element::Air,
                Some("Venus"),
                Some("Libra"),
                &["truth", "balance", "fairness"],
            ),
            sample_card(
                "cups_01_ace",
                1,
                "Ace of Cups",
                Arcana::Minor,
                Some(Suit::Cups),
                Element::Water,
                None,
                Some("Water signs"),
                &["emotion", "openness", "renewal"],
            ),
        ];
        TarotDeck::from_parts(cards, vec![])
    }
}

#[cfg(test)]
mod tests {
    use super::test_helpers::sample_deck;
    use super::*;

    #[test]
    fn ron_loader_parses_cards_and_birth_pairs() {
        let cards_ron = r#"[
            (
                id: "major_00_fool",
                number: 0,
                name: "The Fool",
                arcana: Major,
                suit: None,
                element: Air,
                planet: Some("Uranus"),
                zodiac: None,
                keywords: ["beginnings", "trust"],
                overview: "Fresh horizon.",
                upright: "Openness.",
                reversed: "Hesitation.",
                love: "Curiosity.",
                work: "New path.",
                self_growth: "Trust.",
                shadow: "Recklessness.",
                symbolism: "White feather.",
                journal_prompt: "Where to step?",
                affirmation: "I step clearly.",
                related_cards: ["major_00_fool"],
            ),
        ]"#;
        let pairs_ron = r#"[
            (
                id: "birth_22_04_fool_emperor",
                title: "The Fool & The Emperor (22 / 4)",
                personality_card_id: "major_00_fool",
                soul_card_id: Some("major_04_emperor"),
                third_card_id: None,
                personality_text: "Open explorer.",
                soul_text: "Steady builder.",
                combined_dynamic: "Wonder meets structure.",
                strengths: ["Curiosity", "Steadiness"],
                challenges: ["Restlessness"],
                advice: "Build room to roam.",
                journal_prompt: "Where do freedom and structure meet?",
            ),
        ]"#;

        let deck = TarotDeck::from_ron(cards_ron, pairs_ron).expect("valid RON");
        assert_eq!(deck.cards().len(), 1);
        assert_eq!(deck.birth_pairs().len(), 1);
        assert_eq!(deck.card_by_id("major_00_fool").unwrap().name, "The Fool");
        assert_eq!(
            deck.birth_pair_by_id("birth_22_04_fool_emperor").unwrap().title,
            "The Fool & The Emperor (22 / 4)"
        );
    }

    #[test]
    fn filter_by_search_query_matches_name_keyword_and_number() {
        let deck = sample_deck();
        let empty = HashSet::new();

        let by_name = deck.filter(
            &DeckFilter { query: Some("cups".into()), ..Default::default() },
            &empty,
            &empty,
        );
        assert_eq!(by_name.len(), 1);
        assert_eq!(by_name[0].id, "cups_01_ace");

        let by_keyword = deck.filter(
            &DeckFilter { query: Some("compassion".into()), ..Default::default() },
            &empty,
            &empty,
        );
        assert_eq!(by_keyword.len(), 1);
        assert_eq!(by_keyword[0].id, "major_08_strength");

        let by_number_swapped = deck.filter(
            &DeckFilter {
                query: Some("8".into()),
                numbering: NumberingSystem::SwappedJusticeStrength,
                ..Default::default()
            },
            &empty,
            &empty,
        );
        assert_eq!(by_number_swapped.len(), 1);
        assert_eq!(by_number_swapped[0].id, "major_11_justice");
    }

    #[test]
    fn filter_by_element_planet_zodiac_drawn_and_favorites() {
        let deck = sample_deck();
        let drawn: HashSet<String> =
            ["major_00_fool".to_string(), "major_08_strength".to_string()].into_iter().collect();
        let favs: HashSet<String> = ["major_08_strength".to_string()].into_iter().collect();

        let fire = deck.filter(
            &DeckFilter { element: Some(Element::Fire), ..Default::default() },
            &drawn,
            &favs,
        );
        assert_eq!(fire.len(), 1);
        assert_eq!(fire[0].id, "major_08_strength");

        let venus = deck.filter(
            &DeckFilter { planet: Some("venus".into()), ..Default::default() },
            &drawn,
            &favs,
        );
        assert_eq!(venus.len(), 1);
        assert_eq!(venus[0].id, "major_11_justice");

        let leo = deck.filter(
            &DeckFilter { zodiac: Some("leo".into()), ..Default::default() },
            &drawn,
            &favs,
        );
        assert_eq!(leo.len(), 1);
        assert_eq!(leo[0].id, "major_08_strength");

        let only_drawn = deck.filter(
            &DeckFilter { only_drawn: true, ..Default::default() },
            &drawn,
            &favs,
        );
        assert_eq!(only_drawn.len(), 2);

        let only_fav = deck.filter(
            &DeckFilter { only_favorites: true, ..Default::default() },
            &drawn,
            &favs,
        );
        assert_eq!(only_fav.len(), 1);
        assert_eq!(only_fav[0].id, "major_08_strength");
    }

    #[test]
    fn validate_rejects_incomplete_deck_and_forbidden_motifs() {
        let mut deck = sample_deck();
        deck.cards[0].overview = "A chrysalis waits in the dark.".into();
        let errs = deck.validate().expect_err("incomplete deck must fail validation");
        assert!(errs.iter().any(|e| e.contains("78")));
        assert!(errs.iter().any(|e| e.to_lowercase().contains("chrysalis")));
    }
}

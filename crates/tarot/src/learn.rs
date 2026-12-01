use std::collections::HashSet;

use rand::rngs::StdRng;
use rand::seq::SliceRandom;
use rand::SeedableRng;
use serde::{Deserialize, Serialize};

use crate::deck::TarotDeck;
use crate::model::{TarotCard, TarotError};

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Flashcard {
    pub card_id: String,
    pub card_name: String,
    pub prompt: String,
    pub answer: String,
    pub keywords: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct QuizQuestion {
    pub card_id: String,
    pub prompt: String,
    pub options: Vec<String>,
    pub correct_index: usize,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct AlbumProgress {
    pub met_count: usize,
    pub total_cards: usize,
    pub completion_ratio: f32,
    pub missing_card_ids: Vec<String>,
}

pub fn generate_flashcard(card: &TarotCard) -> Flashcard {
    Flashcard {
        card_id: card.id.clone(),
        card_name: card.name.clone(),
        prompt: format!("What are the core upright themes of {}?", card.name),
        answer: card.upright.clone(),
        keywords: card.keywords.clone(),
    }
}

pub fn generate_quiz(
    deck: &TarotDeck,
    count: usize,
    seed: u64,
) -> Result<Vec<QuizQuestion>, TarotError> {
    let cards = deck.cards();
    let needed = count.max(4);
    if cards.len() < needed {
        return Err(TarotError::InsufficientCards {
            needed,
            available: cards.len(),
        });
    }

    let mut rng = StdRng::seed_from_u64(seed);
    let mut target_indices: Vec<usize> = (0..cards.len()).collect();
    target_indices.shuffle(&mut rng);

    let mut questions = Vec::with_capacity(count);
    for &idx in target_indices.iter().take(count) {
        let target = &cards[idx];
        let mut distractor_indices: Vec<usize> = (0..cards.len()).filter(|&i| i != idx).collect();
        distractor_indices.shuffle(&mut rng);

        let mut options = vec![target.name.clone()];
        for &d_idx in distractor_indices.iter().take(3) {
            options.push(cards[d_idx].name.clone());
        }
        options.shuffle(&mut rng);

        let correct_index = options
            .iter()
            .position(|opt| opt == &target.name)
            .expect("target name inserted into options");

        let prompt = format!(
            "Which card is associated with these keywords: {}?",
            target.keywords.join(", ")
        );

        questions.push(QuizQuestion {
            card_id: target.id.clone(),
            prompt,
            options,
            correct_index,
        });
    }

    Ok(questions)
}

pub fn album_progress(deck: &TarotDeck, met_card_ids: &HashSet<String>) -> AlbumProgress {
    let total_cards = deck.cards().len();
    let mut met_count = 0;
    let mut missing_card_ids = Vec::new();

    for card in deck.cards() {
        if met_card_ids.contains(&card.id) {
            met_count += 1;
        } else {
            missing_card_ids.push(card.id.clone());
        }
    }

    let completion_ratio = if total_cards == 0 {
        0.0
    } else {
        met_count as f32 / total_cards as f32
    };

    AlbumProgress {
        met_count,
        total_cards,
        completion_ratio,
        missing_card_ids,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::deck::test_helpers::sample_deck;

    #[test]
    fn flashcard_exposes_card_prompt_and_upright_answer() {
        let deck = sample_deck();
        let card = deck.cards().first().unwrap();
        let fc = generate_flashcard(card);
        assert_eq!(fc.card_id, card.id);
        assert_eq!(fc.card_name, card.name);
        assert!(!fc.prompt.is_empty());
        assert_eq!(fc.answer, card.upright);
        assert_eq!(fc.keywords, card.keywords);
    }

    #[test]
    fn quiz_generates_four_distinct_options_with_valid_correct_index() {
        let deck = sample_deck();
        let q1 = generate_quiz(&deck, 3, 7).unwrap();
        let q2 = generate_quiz(&deck, 3, 7).unwrap();
        assert_eq!(q1, q2);
        assert_eq!(q1.len(), 3);
        for q in &q1 {
            assert_eq!(q.options.len(), 4);
            let unique: HashSet<_> = q.options.iter().collect();
            assert_eq!(unique.len(), 4);
            let card = deck.card_by_id(&q.card_id).unwrap();
            assert_eq!(q.options[q.correct_index], card.name);
        }
    }

    #[test]
    fn album_progress_counts_met_and_missing_cards() {
        let deck = sample_deck();
        let met: HashSet<String> =
            ["major_00_fool".to_string(), "cups_01_ace".to_string(), "nonexistent".to_string()]
                .into_iter()
                .collect();
        let progress = album_progress(&deck, &met);
        assert_eq!(progress.met_count, 2);
        assert_eq!(progress.total_cards, 4);
        assert!((progress.completion_ratio - 0.5).abs() < 1e-6);
        assert_eq!(progress.missing_card_ids.len(), 2);
        assert!(progress.missing_card_ids.contains(&"major_08_strength".to_string()));
    }
}

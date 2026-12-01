use serde::{Deserialize, Serialize};
use thiserror::Error;

pub const REFLECTION_DISCLAIMER: &str =
    "Tarot is for personal reflection and insight, not prediction.";

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum Arcana {
    Major,
    Minor,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum Suit {
    Wands,
    Cups,
    Swords,
    Pentacles,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum Element {
    Fire,
    Water,
    Air,
    Earth,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
pub enum NumberingSystem {
    /// Rider-Waite-Smith numbering: Strength = 8, Justice = 11.
    #[default]
    RiderWaite,
    /// Traditional Marseille / Thoth numbering: Justice = 8, Strength = 11.
    SwappedJusticeStrength,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TarotCard {
    pub id: String,
    pub number: u8,
    pub name: String,
    pub arcana: Arcana,
    pub suit: Option<Suit>,
    pub element: Element,
    #[serde(default)]
    pub planet: Option<String>,
    #[serde(default)]
    pub zodiac: Option<String>,
    pub keywords: Vec<String>,
    pub overview: String,
    pub upright: String,
    pub reversed: String,
    pub love: String,
    pub work: String,
    pub self_growth: String,
    pub shadow: String,
    pub symbolism: String,
    pub journal_prompt: String,
    pub affirmation: String,
    pub related_cards: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct BirthPairPage {
    pub id: String,
    pub title: String,
    pub personality_card_id: String,
    #[serde(default)]
    pub soul_card_id: Option<String>,
    #[serde(default)]
    pub third_card_id: Option<String>,
    pub personality_text: String,
    pub soul_text: String,
    pub combined_dynamic: String,
    pub strengths: Vec<String>,
    pub challenges: Vec<String>,
    pub advice: String,
    pub journal_prompt: String,
}

#[derive(Debug, Error)]
pub enum TarotError {
    #[error("IO error: {0}")]
    Io(#[from] std::io::Error),
    #[error("RON parse error: {0}")]
    Ron(#[from] ron::error::SpannedError),
    #[error("Deck has insufficient cards: needed {needed}, available {available}")]
    InsufficientCards { needed: usize, available: usize },
    #[error("Validation failed:\n{}", .0.join("\n"))]
    Validation(Vec<String>),
}

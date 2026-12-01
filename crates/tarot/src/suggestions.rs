use chrono::{Datelike, NaiveDate, Weekday};
use serde::{Deserialize, Serialize};

use crate::model::{Element, TarotCard};

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub enum ContactCircle {
    Inner,
    Close,
    Friends,
    Acquaintances,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ContactSummary {
    pub person_id: String,
    pub name: String,
    pub circle: ContactCircle,
    pub last_contacted: Option<NaiveDate>,
    pub nudge_interval_days: u32,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum DiaryTemplateKind {
    Gratitude,
    Dream,
    WeeklyReview,
    ShadowCheckIn,
    ConnectionNote,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum SuggestionKind {
    ReflectionPrompt {
        card_id: String,
        prompt: String,
    },
    ReachOut {
        person_id: String,
        person_name: String,
        days_since_contact: Option<i64>,
        reason: String,
    },
    DiaryTemplate {
        kind: DiaryTemplateKind,
        title: String,
        prompts: Vec<String>,
    },
    Affirmation {
        card_id: String,
        text: String,
    },
}

#[derive(Debug, Clone)]
pub struct SuggestionInput<'a> {
    pub today: NaiveDate,
    pub card_of_the_day: Option<&'a TarotCard>,
    /// Mood score on a 1..=5 scale (1 = low/heavy, 5 = bright/uplifted).
    pub recent_mood_score: Option<i8>,
    pub contacts: &'a [ContactSummary],
}

pub fn generate_suggestions(input: &SuggestionInput<'_>) -> Vec<SuggestionKind> {
    let mut out = Vec::new();

    if let Some(card) = input.card_of_the_day {
        out.push(SuggestionKind::ReflectionPrompt {
            card_id: card.id.clone(),
            prompt: card.journal_prompt.clone(),
        });
        out.push(SuggestionKind::Affirmation {
            card_id: card.id.clone(),
            text: card.affirmation.clone(),
        });
    }

    let mut overdue: Vec<(&ContactSummary, Option<i64>, i64)> = input
        .contacts
        .iter()
        .filter_map(|c| {
            let interval = c.nudge_interval_days as i64;
            match c.last_contacted {
                Some(last) => {
                    let days = (input.today - last).num_days();
                    if days >= interval {
                        Some((c, Some(days), days - interval))
                    } else {
                        None
                    }
                }
                None => Some((c, None, i64::MAX)),
            }
        })
        .collect();

    overdue.sort_by(|a, b| a.0.circle.cmp(&b.0.circle).then_with(|| b.2.cmp(&a.2)));

    let has_close_overdue = overdue
        .iter()
        .any(|(c, _, _)| matches!(c.circle, ContactCircle::Inner | ContactCircle::Close));

    for (contact, days_since, _) in overdue.into_iter().take(3) {
        let reason = match days_since {
            Some(days) => format!(
                "It has been {days} days since you last connected with {}.",
                contact.name
            ),
            None => format!("You haven't logged a recent check-in with {}.", contact.name),
        };
        out.push(SuggestionKind::ReachOut {
            person_id: contact.person_id.clone(),
            person_name: contact.name.clone(),
            days_since_contact: days_since,
            reason,
        });
    }

    let template = pick_diary_template(input, has_close_overdue);
    out.push(template);

    out
}

fn pick_diary_template(input: &SuggestionInput<'_>, has_close_overdue: bool) -> SuggestionKind {
    if input.today.weekday() == Weekday::Sun {
        SuggestionKind::DiaryTemplate {
            kind: DiaryTemplateKind::WeeklyReview,
            title: "Weekly Review".to_string(),
            prompts: vec![
                "What moment this week felt most grounding?".to_string(),
                "What drained your energy, and what restored it?".to_string(),
                "What one intention do you want to carry into next week?".to_string(),
            ],
        }
    } else if input.recent_mood_score.is_some_and(|m| m <= 2) {
        SuggestionKind::DiaryTemplate {
            kind: DiaryTemplateKind::ShadowCheckIn,
            title: "Gentle Check-In".to_string(),
            prompts: vec![
                "What feels heaviest right now without needing to fix it immediately?".to_string(),
                "What is one small kindness you can offer yourself today?".to_string(),
            ],
        }
    } else if input
        .card_of_the_day
        .is_some_and(|c| c.element == Element::Water || c.id == "major_18_moon")
    {
        SuggestionKind::DiaryTemplate {
            kind: DiaryTemplateKind::Dream,
            title: "Dream & Intuition Log".to_string(),
            prompts: vec![
                "What images, moods, or fragments lingered when you woke?".to_string(),
                "Does any symbol echo something happening in waking life?".to_string(),
            ],
        }
    } else if has_close_overdue {
        SuggestionKind::DiaryTemplate {
            kind: DiaryTemplateKind::ConnectionNote,
            title: "Connection Note".to_string(),
            prompts: vec![
                "Who has been on your mind lately?".to_string(),
                "What is one warm message or memory you could share with them?".to_string(),
            ],
        }
    } else {
        SuggestionKind::DiaryTemplate {
            kind: DiaryTemplateKind::Gratitude,
            title: "Three Feathers of Gratitude".to_string(),
            prompts: vec![
                "Name one small detail today that made you pause.".to_string(),
                "Name one person or comfort you appreciate right now.".to_string(),
                "Name one thing you handled better than you expected.".to_string(),
            ],
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::deck::test_helpers::sample_deck;

    fn d(y: i32, m: u32, day: u32) -> NaiveDate {
        NaiveDate::from_ymd_opt(y, m, day).unwrap()
    }

    #[test]
    fn generates_prompt_affirmation_reach_out_and_template() {
        let deck = sample_deck();
        let cotd = deck.card_by_id("major_08_strength").unwrap();
        let contacts = vec![
            ContactSummary {
                person_id: "p1".into(),
                name: "Maya".into(),
                circle: ContactCircle::Inner,
                last_contacted: Some(d(2026, 11, 1)),
                nudge_interval_days: 7,
            },
            ContactSummary {
                person_id: "p2".into(),
                name: "Sam".into(),
                circle: ContactCircle::Friends,
                last_contacted: Some(d(2026, 11, 25)),
                nudge_interval_days: 14,
            },
        ];

        // 2026-11-29 is a Sunday -> WeeklyReview template expected
        let suggestions = generate_suggestions(&SuggestionInput {
            today: d(2026, 11, 29),
            card_of_the_day: Some(cotd),
            recent_mood_score: Some(3),
            contacts: &contacts,
        });

        assert!(suggestions.iter().any(|s| matches!(
            s,
            SuggestionKind::ReflectionPrompt { card_id, .. } if card_id == "major_08_strength"
        )));
        assert!(suggestions.iter().any(|s| matches!(
            s,
            SuggestionKind::Affirmation { card_id, .. } if card_id == "major_08_strength"
        )));
        assert!(suggestions.iter().any(|s| matches!(
            s,
            SuggestionKind::ReachOut { person_id, days_since_contact: Some(28), .. } if person_id == "p1"
        )));
        assert!(!suggestions.iter().any(|s| matches!(
            s,
            SuggestionKind::ReachOut { person_id, .. } if person_id == "p2"
        )));
        assert!(suggestions.iter().any(|s| matches!(
            s,
            SuggestionKind::DiaryTemplate { kind: DiaryTemplateKind::WeeklyReview, .. }
        )));
    }

    #[test]
    fn low_mood_on_weekday_suggests_shadow_check_in() {
        // 2026-11-25 is a Wednesday
        let suggestions = generate_suggestions(&SuggestionInput {
            today: d(2026, 11, 25),
            card_of_the_day: None,
            recent_mood_score: Some(1),
            contacts: &[],
        });

        assert!(suggestions.iter().any(|s| matches!(
            s,
            SuggestionKind::DiaryTemplate { kind: DiaryTemplateKind::ShadowCheckIn, .. }
        )));
    }
}

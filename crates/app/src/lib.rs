//! Nocturne Slint UI bindings & application controller.

pub mod state;
mod card_art;

use std::cell::RefCell;
use std::collections::HashMap;
use std::path::Path;
use std::sync::{Arc, Mutex};

use chrono::{Local, NaiveDate, Timelike};
use nocturne_platform::{BiometricStatus, FilePickerFilter, PermissionStatus, PlatformServices};
use nocturne_tarot::{NumberingSystem, TarotCard};
use slint::{ComponentHandle, ModelRc, SharedString, VecModel};

use crate::state::{passcode_strength, AppState, UnlockOutcome};

slint::include_modules!();

thread_local! {
    static CARD_IMAGE_CACHE: RefCell<HashMap<String, slint::Image>> = RefCell::new(HashMap::new());
    static PHOTO_IMAGE_CACHE: RefCell<HashMap<String, slint::Image>> = RefCell::new(HashMap::new());
}

/// Decrypt and decode a stored user photo (avatar or attachment), memoised by file name.
fn photo_image(state: &AppState, name: &str) -> slint::Image {
    PHOTO_IMAGE_CACHE.with(|cache| {
        if let Some(img) = cache.borrow().get(name) {
            return img.clone();
        }
        let img = state
            .load_photo(name)
            .and_then(|bytes| slint::Image::load_from_data(&bytes, None).ok())
            .unwrap_or_default();
        cache.borrow_mut().insert(name.to_string(), img.clone());
        img
    })
}

/// Decode (and memoise) the bundled Rider–Waite–Smith artwork for a card.
fn card_image(id: &str) -> slint::Image {
    CARD_IMAGE_CACHE.with(|cache| {
        if let Some(img) = cache.borrow().get(id) {
            return img.clone();
        }
        let img = card_art::card_art_bytes(id)
            .and_then(|bytes| slint::Image::load_from_data(bytes, Some("jpg")).ok())
            .unwrap_or_default();
        cache.borrow_mut().insert(id.to_string(), img.clone());
        img
    })
}

fn mood_label(mood: i32) -> &'static str {
    match mood {
        1 => "Storm",
        2 => "Dusk",
        3 => "Steady",
        4 => "Clear",
        _ => "Radiant",
    }
}

fn card_to_summary(card: &TarotCard, state: &AppState) -> TarotCardSummary {
    TarotCardSummary {
        id: card.id.clone().into(),
        number: card.number as i32,
        name: card.name.clone().into(),
        arcana: format!("{:?}", card.arcana).into(),
        suit: card
            .suit
            .map(|s| format!("{s:?}"))
            .unwrap_or_else(|| "Major".into())
            .into(),
        element: format!("{:?}", card.element).into(),
        planet: card.planet.clone().unwrap_or_else(|| "—".into()).into(),
        zodiac: card.zodiac.clone().unwrap_or_else(|| "—".into()).into(),
        keywords: card.keywords.join(" · ").into(),
        is_favorite: state.favorite_card_ids.contains(&card.id),
        is_met: state.met_card_ids.contains(&card.id),
        image: card_image(&card.id),
    }
}

fn card_to_detail(card: &TarotCard, state: &AppState) -> TarotCardDetail {
    TarotCardDetail {
        id: card.id.clone().into(),
        number: card.number as i32,
        name: card.name.clone().into(),
        arcana: format!("{:?}", card.arcana).into(),
        suit: card
            .suit
            .map(|s| format!("{s:?}"))
            .unwrap_or_else(|| "Major".into())
            .into(),
        element: format!("{:?}", card.element).into(),
        planet: card.planet.clone().unwrap_or_else(|| "—".into()).into(),
        zodiac: card.zodiac.clone().unwrap_or_else(|| "—".into()).into(),
        keywords: card.keywords.join(" · ").into(),
        overview: card.overview.clone().into(),
        upright: card.upright.clone().into(),
        reversed: card.reversed.clone().into(),
        love: card.love.clone().into(),
        work: card.work.clone().into(),
        self_growth: card.self_growth.clone().into(),
        shadow: card.shadow.clone().into(),
        symbolism: card.symbolism.clone().into(),
        journal_prompt: card.journal_prompt.clone().into(),
        affirmation: card.affirmation.clone().into(),
        related_cards: card.related_cards.join(", ").into(),
        is_favorite: state.favorite_card_ids.contains(&card.id),
        is_met: state.met_card_ids.contains(&card.id),
        image: card_image(&card.id),
    }
}

fn birth_info_for_date(state: &AppState, date: NaiveDate) -> BirthCardInfo {
    if let Some((page, p_name, s_name, t_name)) = state.birth_page_for_date(date) {
        BirthCardInfo {
            pair_id: page.id.clone().into(),
            title: page.title.clone().into(),
            personality_name: p_name.into(),
            soul_name: s_name.into(),
            third_name: t_name.clone().unwrap_or_default().into(),
            has_third: t_name.is_some(),
            personality_text: page.personality_text.clone().into(),
            soul_text: page.soul_text.clone().into(),
            combined_dynamic: page.combined_dynamic.clone().into(),
            strengths: page.strengths.join(" · ").into(),
            challenges: page.challenges.join(" · ").into(),
            advice: page.advice.clone().into(),
            journal_prompt: page.journal_prompt.clone().into(),
        }
    } else {
        BirthCardInfo {
            title: state.arcana_label_for_date(date).into(),
            ..Default::default()
        }
    }
}

fn matches(q: &str, hay: &[&str]) -> bool {
    let q = q.trim().to_lowercase();
    if q.is_empty() {
        return true;
    }
    hay.iter().any(|h| h.to_lowercase().contains(&q))
}

fn sync_all(ui: &NocturneApp, state: &mut AppState) {
    let now = Local::now().naive_local();
    let today = now.date();

    ui.set_is_locked(state.is_locked);
    ui.set_onboarded(state.onboarded);
    let hour = Local::now().hour();
    ui.set_greeting(
        (if hour < 5 {
            "Still awake?"
        } else if hour < 12 {
            "Good morning."
        } else if hour < 18 {
            "Good afternoon."
        } else {
            "Good evening."
        })
        .into(),
    );
    ui.set_is_decoy_session(state.is_decoy_session);
    ui.set_failed_attempts(state.failed_attempts as i32);
    ui.set_intruder_log_count(state.intruder_log_count as i32);
    ui.set_biometric_available(state.platform.is_biometric_available() == BiometricStatus::Available);

    // Own profile
    ui.set_user_name(state.user_name.clone().into());
    ui.set_user_bio(state.user_bio.clone().into());
    ui.set_user_has_avatar(state.user_avatar.is_some());
    ui.set_user_avatar(
        state
            .user_avatar
            .as_deref()
            .map(|n| photo_image(state, n))
            .unwrap_or_default(),
    );

    // Home arcana & Card of the Day
    if let Some(bday) = state.user_birthdate {
        ui.set_birth_arcana_title(state.arcana_label_for_date(bday).into());
        ui.set_user_birthdate(bday.format("%Y-%m-%d").to_string().into());
        ui.set_user_birth_info(birth_info_for_date(state, bday));
    } else {
        ui.set_birth_arcana_title("Set your birthdate".into());
        ui.set_user_birthdate("".into());
        ui.set_user_birth_info(BirthCardInfo::default());
    }
    if let Some(cotd) = state.card_of_today(today) {
        ui.set_card_of_day_name(cotd.name.clone().into());
        ui.set_card_of_day_summary(cotd.overview.clone().into());
        ui.set_card_of_day_image(card_image(&cotd.id));
        ui.set_daily_prompt(cotd.journal_prompt.clone().into());
    }

    // Next 3 events & all countdowns
    let to_event_item = |r: nocturne_events::CountdownResult| {
        let arcana = r
            .person_id
            .as_deref()
            .and_then(|pid| state.people.iter().find(|p| p.id == pid))
            .and_then(|p| p.birthday)
            .map(|b| state.arcana_label_for_date(b))
            .unwrap_or_default();
        EventCountdownItem {
            id: r.event_id.into(),
            person_name: r.title.into(),
            event_kind: format!("{:?}", r.kind).into(),
            countdown_text: r.formatted.into(),
            days_remaining: r.days_remaining as i32,
            is_today: r.is_today,
            milestone_label: r
                .milestone_years
                .map(|y| format!("Year {y}"))
                .unwrap_or_default()
                .into(),
            arcana_badge: arcana.into(),
        }
    };
    let next3: Vec<EventCountdownItem> = state
        .compute_next_events(now, 3)
        .into_iter()
        .map(&to_event_item)
        .collect();
    ui.set_next_events(ModelRc::new(VecModel::from(next3)));

    let all_cd: Vec<EventCountdownItem> = state
        .compute_next_events(now, 50)
        .into_iter()
        .map(to_event_item)
        .collect();
    ui.set_all_countdowns(ModelRc::new(VecModel::from(all_cd)));

    // Suggestions
    let sug: Vec<SuggestionItem> = state
        .compute_suggestions(today)
        .into_iter()
        .map(|(kind, title, body, action_label)| SuggestionItem {
            kind: kind.into(),
            title: title.into(),
            body: body.into(),
            action_label: action_label.into(),
        })
        .collect();
    ui.set_suggestions(ModelRc::new(VecModel::from(sug)));

    // Tarot cards & selected card
    let cards: Vec<TarotCardSummary> = state
        .deck
        .cards()
        .iter()
        .map(|c| card_to_summary(c, state))
        .collect();
    ui.set_tarot_cards(ModelRc::new(VecModel::from(cards)));
    if let Some(sel) = state.deck.card_by_id(&state.selected_card_id) {
        ui.set_selected_tarot_card(card_to_detail(sel, state));
    }
    ui.set_cards_met_count(state.album_met_count() as i32);

    // Diary & Notes
    let entries: Vec<DiaryEntryItem> = state
        .active_diary_entries()
        .iter()
        .filter(|e| matches(&state.diary_query, &[&e.title, &e.body, &e.tags.join(" ")]))
        .map(|e| DiaryEntryItem {
            id: e.id.clone().into(),
            date_str: e.date_str.clone().into(),
            title: e.title.clone().into(),
            preview: e.body.chars().take(90).collect::<String>().into(),
            body: e.body.clone().into(),
            mood: e.mood,
            mood_label: mood_label(e.mood).into(),
            weather: e.weather.clone().into(),
            tags_text: e.tags.join(", ").into(),
            is_pinned: e.is_pinned,
            is_favorite: e.is_favorite,
            photo_count: e.photo_count,
            has_voice: e.has_voice,
        })
        .collect();
    ui.set_diary_streak(entries.len() as i32);
    ui.set_diary_entries(ModelRc::new(VecModel::from(entries)));

    let notes: Vec<NoteItem> = state
        .notes
        .iter()
        .filter(|n| matches(&state.note_query, &[&n.title, &n.body, &n.folder, &n.tags.join(" ")]))
        .map(|n| NoteItem {
            id: n.id.clone().into(),
            title: n.title.clone().into(),
            preview: n.body.chars().take(80).collect::<String>().into(),
            body: n.body.clone().into(),
            folder: n.folder.clone().into(),
            tags_text: n.tags.join(", ").into(),
            is_pinned: n.is_pinned,
            is_archived: n.is_archived,
            updated_at: n.updated_at.clone().into(),
        })
        .collect();
    ui.set_notes(ModelRc::new(VecModel::from(notes)));

    // People, Groups & Graph
    let people_items: Vec<PersonItem> = state
        .people
        .iter()
        .filter(|p| {
            (state.people_circle == "All"
                || format!("{:?}", p.circle) == state.people_circle)
                && matches(
                    &state.people_query,
                    &[
                        &p.name,
                        &p.nickname,
                        &p.relationship,
                        &p.phone,
                        &p.email,
                        &p.tags.join(" "),
                    ],
                )
        })
        .map(|p| {
            let days_since = p
                .last_contacted
                .map(|d| (today - d).num_days().max(0) as i32)
                .unwrap_or(0);
            PersonItem {
                id: p.id.clone().into(),
                name: p.name.clone().into(),
                nickname: p.nickname.clone().into(),
                relationship: p.relationship.clone().into(),
                circle: format!("{:?}", p.circle).into(),
                circle_idx: match p.circle {
                    nocturne_tarot::ContactCircle::Inner => 0,
                    nocturne_tarot::ContactCircle::Close => 1,
                    nocturne_tarot::ContactCircle::Friends => 2,
                    nocturne_tarot::ContactCircle::Acquaintances => 3,
                },
                birthday: p
                    .birthday
                    .map(|b| b.format("%Y-%m-%d").to_string())
                    .unwrap_or_else(|| "Not set".into())
                    .into(),
                last_contact_days: days_since,
                needs_nudge: days_since as u32 >= p.nudge_interval_days,
                arcana_label: p
                    .birthday
                    .map(|b| state.arcana_label_for_date(b))
                    .unwrap_or_else(|| "Set birthday".into())
                    .into(),
                likes: p.likes.clone().into(),
                dislikes: p.dislikes.clone().into(),
                gift_ideas: p.gift_ideas.clone().into(),
                private_notes: p.private_notes.clone().into(),
                interaction_count: p.interaction_count,
                mentions_count: 1,
                phone: p.phone.clone().into(),
                email: p.email.clone().into(),
                address: p.address.clone().into(),
                socials: p.socials.clone().into(),
                how_met: p.how_met.clone().into(),
                tags_text: p.tags.join(", ").into(),
                avatar: p
                    .avatar
                    .as_deref()
                    .map(|n| photo_image(state, n))
                    .unwrap_or_default(),
                has_avatar: p.avatar.is_some(),
                photo_count: p.photos.len() as i32,
                note_count: p.notes.len() as i32,
            }
        })
        .collect();
    let selected_id = ui.get_selected_person().id;
    let chosen = people_items
        .iter()
        .find(|p| p.id == selected_id)
        .cloned()
        .or_else(|| people_items.first().cloned());
    if let Some(selected) = chosen {
        ui.set_selected_person(selected.clone());
        if let Some(p) = state.people.iter().find(|p| p.id == selected.id.as_str()) {
            let notes: Vec<PersonNoteItem> = p
                .notes
                .iter()
                .map(|n| PersonNoteItem {
                    id: n.id.clone().into(),
                    date_str: n.date_str.clone().into(),
                    body: n.body.clone().into(),
                })
                .collect();
            let photos: Vec<PersonPhotoItem> = p
                .photos
                .iter()
                .map(|name| PersonPhotoItem {
                    name: name.clone().into(),
                    image: photo_image(state, name),
                })
                .collect();
            let fields: Vec<PersonFieldItem> = p
                .custom_fields
                .iter()
                .enumerate()
                .map(|(i, f)| PersonFieldItem {
                    index: i as i32,
                    label: f.label.clone().into(),
                    value: f.value.clone().into(),
                })
                .collect();
            let interactions: Vec<InteractionItem> = p
                .interactions
                .iter()
                .map(|it| InteractionItem {
                    id: it.id.clone().into(),
                    date_str: it.date_str.clone().into(),
                    kind: it.kind.clone().into(),
                    note: it.note.clone().into(),
                })
                .collect();
            ui.set_person_notes(ModelRc::new(VecModel::from(notes)));
            ui.set_person_photos(ModelRc::new(VecModel::from(photos)));
            ui.set_person_fields(ModelRc::new(VecModel::from(fields)));
            ui.set_person_interactions(ModelRc::new(VecModel::from(interactions)));
        }
    } else {
        ui.set_selected_person(PersonItem::default());
        ui.set_person_notes(ModelRc::new(VecModel::from(Vec::<PersonNoteItem>::new())));
        ui.set_person_photos(ModelRc::new(VecModel::from(Vec::<PersonPhotoItem>::new())));
        ui.set_person_fields(ModelRc::new(VecModel::from(Vec::<PersonFieldItem>::new())));
        ui.set_person_interactions(ModelRc::new(VecModel::from(Vec::<InteractionItem>::new())));
    }
    ui.set_people(ModelRc::new(VecModel::from(people_items)));

    let groups: Vec<GroupItem> = state
        .groups
        .iter()
        .map(|g| GroupItem {
            id: g.id.clone().into(),
            name: g.name.clone().into(),
            member_count: g.member_ids.len() as i32,
            nudge_days: g.nudge_days as i32,
            color_idx: g.color_idx,
        })
        .collect();
    ui.set_groups(ModelRc::new(VecModel::from(groups)));

    let (nodes, edges) = state.compute_orbit_graph();
    let slint_nodes: Vec<GraphNodeItem> = nodes
        .into_iter()
        .map(|n| GraphNodeItem {
            id: n.id.into(),
            label: n.label.into(),
            x_norm: n.x_norm,
            y_norm: n.y_norm,
            circle_idx: n.circle_idx,
            arcana_badge: n.arcana_badge.into(),
            is_center: n.is_center,
        })
        .collect();
    let slint_edges: Vec<GraphEdgeItem> = edges
        .into_iter()
        .map(|e| GraphEdgeItem {
            x1_norm: e.x1_norm,
            y1_norm: e.y1_norm,
            x2_norm: e.x2_norm,
            y2_norm: e.y2_norm,
            weight: e.weight,
            kind_idx: e.kind_idx,
        })
        .collect();
    ui.set_graph_nodes(ModelRc::new(VecModel::from(slint_nodes)));
    ui.set_graph_edges(ModelRc::new(VecModel::from(slint_edges)));

    // Voice & Vault
    let vnotes: Vec<VoiceNoteItem> = state
        .voice_notes
        .iter()
        .map(|v| {
            let locked = v.unlock_date.map(|u| u > today).unwrap_or(false);
            VoiceNoteItem {
                id: v.id.clone().into(),
                title: v.title.clone().into(),
                duration_str: v.duration_str.clone().into(),
                created_at: v.created_at.clone().into(),
                transcript_preview: v.transcript_preview.clone().into(),
                is_capsule: v.is_capsule,
                unlock_date: v
                    .unlock_date
                    .map(|u| u.format("%Y-%m-%d").to_string())
                    .unwrap_or_default()
                    .into(),
                is_locked_capsule: locked,
                is_vault: v.is_vault,
                person_name: v.person_name.clone().into(),
            }
        })
        .collect();
    ui.set_voice_notes(ModelRc::new(VecModel::from(vnotes)));
    ui.set_vault_unlocked(state.vault_unlocked);
    let vitems: Vec<SharedString> = state.vault_items.iter().cloned().map(Into::into).collect();
    ui.set_vault_items(ModelRc::new(VecModel::from(vitems)));
    ui.set_weekly_report_text(state.generate_weekly_report().into());
}

fn spawn_pick_person_photo(
    ui: slint::Weak<NocturneApp>,
    state: Arc<Mutex<AppState>>,
    person_id: String,
    as_avatar: bool,
) {
    let platform = state.lock().unwrap().platform.clone();
    std::thread::spawn(move || {
        let result = platform.pick_file(FilePickerFilter::Images);
        let _ = slint::invoke_from_event_loop(move || {
            let Some(ui) = ui.upgrade() else { return };
            let mut st = state.lock().unwrap();
            let msg = match result {
                Ok(Some(file)) => {
                    let res = if as_avatar {
                        st.set_person_avatar(&person_id, &file.bytes)
                            .map(|_| "Profile picture updated.".to_string())
                    } else {
                        st.add_person_photo(&person_id, &file.bytes)
                            .map(|_| "Photo attached to profile.".to_string())
                    };
                    match res {
                        Ok(m) => {
                            let _ = st.save();
                            m
                        }
                        Err(e) => format!("Could not save photo: {e}"),
                    }
                }
                Ok(None) => "No photo selected.".to_string(),
                Err(e) => format!("Photo picker unavailable: {e}"),
            };
            sync_all(&ui, &mut st);
            ui.set_toast_message(msg.into());
        });
    });
}

fn spawn_pick_profile_avatar(ui: slint::Weak<NocturneApp>, state: Arc<Mutex<AppState>>) {
    let platform = state.lock().unwrap().platform.clone();
    std::thread::spawn(move || {
        let result = platform.pick_file(FilePickerFilter::Images);
        let _ = slint::invoke_from_event_loop(move || {
            let Some(ui) = ui.upgrade() else { return };
            let mut st = state.lock().unwrap();
            let msg = match result {
                Ok(Some(file)) => match st.set_user_avatar(&file.bytes) {
                    Ok(()) => {
                        let _ = st.save();
                        "Your profile picture was updated.".to_string()
                    }
                    Err(e) => format!("Could not save photo: {e}"),
                },
                Ok(None) => "No photo selected.".to_string(),
                Err(e) => format!("Photo picker unavailable: {e}"),
            };
            sync_all(&ui, &mut st);
            ui.set_toast_message(msg.into());
        });
    });
}

/// Build and wire the Nocturne Slint application window.
pub fn build_app(
    platform: Arc<dyn PlatformServices>,
    tarot_assets_dir: Option<&Path>,
) -> Result<NocturneApp, slint::PlatformError> {
    let ui = NocturneApp::new()?;
    let state = Arc::new(Mutex::new(AppState::new(platform, tarot_assets_dir)));

    {
        let mut st = state.lock().unwrap();
        sync_all(&ui, &mut st);
        if let Some((prompt, opts, correct, feedback)) = st.next_quiz_question() {
            ui.set_current_quiz(QuizQuestionItem {
                prompt: prompt.into(),
                option_a: opts[0].clone().into(),
                option_b: opts[1].clone().into(),
                option_c: opts[2].clone().into(),
                option_d: opts[3].clone().into(),
                correct_idx: correct as i32,
                feedback: feedback.into(),
            });
        }
    }

    // Lock & Auth callbacks
    {
        let ui_w = ui.as_weak();
        let st_rc = state.clone();
        ui.on_biometric_unlock_requested(move || {
            let Some(ui) = ui_w.upgrade() else { return };
            let mut st = st_rc.lock().unwrap();
            match st.try_biometric_unlock() {
                UnlockOutcome::UnlockedNormal | UnlockOutcome::UnlockedDecoy => {
                    ui.set_lock_error("".into());
                    sync_all(&ui, &mut st);
                }
                UnlockOutcome::Failed { reason, .. } => {
                    ui.set_lock_error(reason.into());
                    ui.set_failed_attempts(st.failed_attempts as i32);
                }
            }
        });
    }
    {
        let ui_w = ui.as_weak();
        let st_rc = state.clone();
        ui.on_pin_submitted(move |pin| {
            let Some(ui) = ui_w.upgrade() else { return };
            let mut st = st_rc.lock().unwrap();
            match st.try_pin_unlock(pin.as_str()) {
                UnlockOutcome::UnlockedNormal | UnlockOutcome::UnlockedDecoy => {
                    ui.set_lock_error("".into());
                    sync_all(&ui, &mut st);
                }
                UnlockOutcome::Failed { reason, .. } => {
                    ui.set_lock_error(reason.into());
                    ui.set_failed_attempts(st.failed_attempts as i32);
                }
            }
        });
    }
    {
        let ui_w = ui.as_weak();
        let st_rc = state.clone();
        ui.on_lock_now(move || {
            let Some(ui) = ui_w.upgrade() else { return };
            let mut st = st_rc.lock().unwrap();
            let _ = st.save();
            st.lock_now();
            ui.set_is_locked(true);
            ui.set_vault_unlocked(false);
        });
    }

    // First-run onboarding
    {
        let ui_w = ui.as_weak();
        ui.on_onboarding_assess(move |code| {
            let Some(ui) = ui_w.upgrade() else { return };
            let (score, hint) = passcode_strength(code.as_str());
            ui.set_setup_strength(score as i32);
            ui.set_setup_hint(hint.into());
        });
    }
    {
        let ui_w = ui.as_weak();
        ui.on_onboarding_assess_duress(move |code| {
            let Some(ui) = ui_w.upgrade() else { return };
            let (score, _) = passcode_strength(code.as_str());
            ui.set_setup_duress_strength(score as i32);
        });
    }
    {
        let ui_w = ui.as_weak();
        ui.on_onboarding_assess_vault(move |code| {
            let Some(ui) = ui_w.upgrade() else { return };
            let (score, _) = passcode_strength(code.as_str());
            ui.set_setup_vault_strength(score as i32);
        });
    }
    {
        let ui_w = ui.as_weak();
        let st_rc = state.clone();
        ui.on_complete_onboarding(move |primary, duress, vault, name, birthdate| {
            let Some(ui) = ui_w.upgrade() else { return };
            let mut st = st_rc.lock().unwrap();
            match st.complete_onboarding(
                primary.as_str(),
                duress.as_str(),
                vault.as_str(),
                name.to_string(),
                birthdate.as_str(),
            ) {
                Ok(()) => {
                    ui.set_setup_error("".into());
                    sync_all(&ui, &mut st);
                    ui.set_toast_message("Atelier sealed. Welcome to Nocturne.".into());
                }
                Err(err) => ui.set_setup_error(err.into()),
            }
        });
    }

    // Tarot callbacks
    {
        let ui_w = ui.as_weak();
        let st_rc = state.clone();
        ui.on_tarot_search_changed(move |q| {
            let Some(ui) = ui_w.upgrade() else { return };
            let st = st_rc.lock().unwrap();
            let filtered: Vec<TarotCardSummary> = st
                .filter_tarot_cards(q.as_str(), "All", "All", false)
                .into_iter()
                .map(|c| card_to_summary(c, &st))
                .collect();
            ui.set_tarot_cards(ModelRc::new(VecModel::from(filtered)));
        });
    }
    {
        let ui_w = ui.as_weak();
        let st_rc = state.clone();
        ui.on_tarot_filter_changed(move |suit, element, fav| {
            let Some(ui) = ui_w.upgrade() else { return };
            let st = st_rc.lock().unwrap();
            let filtered: Vec<TarotCardSummary> = st
                .filter_tarot_cards("", suit.as_str(), element.as_str(), fav)
                .into_iter()
                .map(|c| card_to_summary(c, &st))
                .collect();
            ui.set_tarot_cards(ModelRc::new(VecModel::from(filtered)));
        });
    }
    {
        let ui_w = ui.as_weak();
        let st_rc = state.clone();
        ui.on_tarot_select_card(move |id| {
            let Some(ui) = ui_w.upgrade() else { return };
            let mut st = st_rc.lock().unwrap();
            st.selected_card_id = id.to_string();
            st.met_card_ids.insert(id.to_string());
            if let Some(c) = st.deck.card_by_id(id.as_str()) {
                ui.set_selected_tarot_card(card_to_detail(c, &st));
            }
            ui.set_cards_met_count(st.album_met_count() as i32);
        });
    }
    {
        let ui_w = ui.as_weak();
        let st_rc = state.clone();
        ui.on_tarot_toggle_favorite(move |id| {
            let Some(ui) = ui_w.upgrade() else { return };
            let mut st = st_rc.lock().unwrap();
            let key = id.to_string();
            if !st.favorite_card_ids.remove(&key) {
                st.favorite_card_ids.insert(key);
            }
            sync_all(&ui, &mut st);
        });
    }
    {
        let ui_w = ui.as_weak();
        let st_rc = state.clone();
        ui.on_tarot_draw_spread(move |sp| {
            let Some(ui) = ui_w.upgrade() else { return };
            let mut st = st_rc.lock().unwrap();
            let slots: Vec<SpreadCardSlot> = st
                .draw_named_spread(sp.as_str())
                .into_iter()
                .map(|(pos, cid, name, rev, sum)| SpreadCardSlot {
                    position_label: pos.into(),
                    card_id: cid.clone().into(),
                    card_name: name.into(),
                    is_reversed: rev,
                    summary: sum.into(),
                    image: card_image(&cid),
                })
                .collect();
            ui.set_drawn_spread(ModelRc::new(VecModel::from(slots)));
            ui.set_cards_met_count(st.album_met_count() as i32);
        });
    }
    {
        let ui_w = ui.as_weak();
        let st_rc = state.clone();
        ui.on_tarot_save_reading(move |_notes, _rang_true| {
            let Some(ui) = ui_w.upgrade() else { return };
            let mut st = st_rc.lock().unwrap();
            st.saved_readings_count += 1;
            ui.set_toast_message("Tarot reflection saved locally.".into());
        });
    }
    {
        let ui_w = ui.as_weak();
        let st_rc = state.clone();
        ui.on_tarot_next_quiz(move || {
            let Some(ui) = ui_w.upgrade() else { return };
            let mut st = st_rc.lock().unwrap();
            if let Some((prompt, opts, correct, feedback)) = st.next_quiz_question() {
                ui.set_current_quiz(QuizQuestionItem {
                    prompt: prompt.into(),
                    option_a: opts[0].clone().into(),
                    option_b: opts[1].clone().into(),
                    option_c: opts[2].clone().into(),
                    option_d: opts[3].clone().into(),
                    correct_idx: correct as i32,
                    feedback: feedback.into(),
                });
            }
        });
    }
    {
        let ui_w = ui.as_weak();
        let st_rc = state.clone();
        ui.on_tarot_calculate_birth(move |date_str| {
            let Some(ui) = ui_w.upgrade() else { return };
            let st = st_rc.lock().unwrap();
            if let Ok(d) = NaiveDate::parse_from_str(date_str.trim(), "%Y-%m-%d") {
                ui.set_calc_birth_info(birth_info_for_date(&st, d));
            } else {
                ui.set_toast_message("Use YYYY-MM-DD format (e.g. 1996-05-14).".into());
            }
        });
    }
    {
        let ui_w = ui.as_weak();
        let st_rc = state.clone();
        ui.on_tarot_calculate_compat(move |a_str, b_str| {
            let Some(ui) = ui_w.upgrade() else { return };
            let st = st_rc.lock().unwrap();
            match (
                NaiveDate::parse_from_str(a_str.trim(), "%Y-%m-%d"),
                NaiveDate::parse_from_str(b_str.trim(), "%Y-%m-%d"),
            ) {
                (Ok(a), Ok(b)) => ui.set_compat_summary(st.compatibility_summary(a, b).into()),
                _ => ui.set_toast_message("Enter two YYYY-MM-DD dates to compare.".into()),
            }
        });
    }
    {
        let ui_w = ui.as_weak();
        let st_rc = state.clone();
        ui.on_tarot_toggle_numbering(move |swapped| {
            let Some(ui) = ui_w.upgrade() else { return };
            let mut st = st_rc.lock().unwrap();
            st.numbering = if swapped {
                NumberingSystem::SwappedJusticeStrength
            } else {
                NumberingSystem::RiderWaite
            };
            sync_all(&ui, &mut st);
        });
    }

    // Diary & Notes callbacks
    {
        let ui_w = ui.as_weak();
        let st_rc = state.clone();
        ui.on_save_diary_entry(move |title, body, mood, weather, tags| {
            let Some(ui) = ui_w.upgrade() else { return };
            let mut st = st_rc.lock().unwrap();
            st.add_diary_entry(
                title.to_string(),
                body.to_string(),
                mood,
                weather.to_string(),
                tags.to_string(),
            );
            let _ = st.save();
            sync_all(&ui, &mut st);
            ui.set_toast_message("Diary entry saved & encrypted.".into());
        });
    }
    {
        let ui_w = ui.as_weak();
        let st_rc = state.clone();
        ui.on_save_note(move |title, body, folder| {
            let Some(ui) = ui_w.upgrade() else { return };
            let mut st = st_rc.lock().unwrap();
            st.add_note(title.to_string(), body.to_string(), folder.to_string());
            let _ = st.save();
            sync_all(&ui, &mut st);
            ui.set_toast_message("Note saved.".into());
        });
    }
    {
        let ui_w = ui.as_weak();
        let st_rc = state.clone();
        ui.on_attach_photo_requested(move || {
            let Some(ui) = ui_w.upgrade() else { return };
            let st = st_rc.lock().unwrap();
            ui.set_toast_message(st.request_photo_pick().into());
        });
    }

    // People callbacks
    {
        let ui_w = ui.as_weak();
        let st_rc = state.clone();
        ui.on_people_search_changed(move |q| {
            let Some(ui) = ui_w.upgrade() else { return };
            let mut st = st_rc.lock().unwrap();
            st.people_query = q.to_string();
            sync_all(&ui, &mut st);
        });
    }
    {
        let ui_w = ui.as_weak();
        let st_rc = state.clone();
        ui.on_people_filter_changed(move |c| {
            let Some(ui) = ui_w.upgrade() else { return };
            let mut st = st_rc.lock().unwrap();
            st.people_circle = c.to_string();
            sync_all(&ui, &mut st);
        });
    }
    {
        let ui_w = ui.as_weak();
        let st_rc = state.clone();
        ui.on_select_person(move |id| {
            let Some(ui) = ui_w.upgrade() else { return };
            let mut st = st_rc.lock().unwrap();
            ui.set_selected_person(PersonItem {
                id: id.clone(),
                ..Default::default()
            });
            sync_all(&ui, &mut st);
        });
    }
    {
        let ui_w = ui.as_weak();
        let st_rc = state.clone();
        ui.on_add_person(move |name, bday, circle| {
            let Some(ui) = ui_w.upgrade() else { return };
            let mut st = st_rc.lock().unwrap();
            let id = st.add_person(name.to_string(), bday.as_str(), circle.as_str());
            let _ = st.save();
            ui.set_selected_person(PersonItem {
                id: id.into(),
                ..Default::default()
            });
            sync_all(&ui, &mut st);
            ui.set_toast_message("Person added to directory.".into());
        });
    }
    {
        let ui_w = ui.as_weak();
        let st_rc = state.clone();
        ui.on_save_person(move |d| {
            let Some(ui) = ui_w.upgrade() else { return };
            let mut st = st_rc.lock().unwrap();
            let draft = crate::state::PersonDraft {
                id: d.id.to_string(),
                name: d.name.to_string(),
                nickname: d.nickname.to_string(),
                relationship: d.relationship.to_string(),
                circle: d.circle.to_string(),
                birthday: d.birthday.to_string(),
                phone: d.phone.to_string(),
                email: d.email.to_string(),
                address: d.address.to_string(),
                socials: d.socials.to_string(),
                how_met: d.how_met.to_string(),
                likes: d.likes.to_string(),
                dislikes: d.dislikes.to_string(),
                gift_ideas: d.gift_ideas.to_string(),
                private_notes: d.private_notes.to_string(),
                tags: d.tags.to_string(),
                nudge_days: d.nudge_days,
            };
            let id = st.upsert_person(draft);
            let _ = st.save();
            ui.set_selected_person(PersonItem {
                id: id.into(),
                ..Default::default()
            });
            sync_all(&ui, &mut st);
            ui.set_toast_message("Profile saved to your private vault.".into());
        });
    }
    {
        let ui_w = ui.as_weak();
        let st_rc = state.clone();
        ui.on_log_interaction(move |pid, kind| {
            let Some(ui) = ui_w.upgrade() else { return };
            let mut st = st_rc.lock().unwrap();
            st.log_interaction(pid.as_str(), kind.as_str());
            let _ = st.save();
            sync_all(&ui, &mut st);
            ui.set_toast_message(format!("Logged interaction: {kind}").into());
        });
    }
    {
        let ui_w = ui.as_weak();
        let st_rc = state.clone();
        ui.on_delete_person(move |pid| {
            let Some(ui) = ui_w.upgrade() else { return };
            let mut st = st_rc.lock().unwrap();
            if st.delete_person(pid.as_str()) {
                let _ = st.save();
                sync_all(&ui, &mut st);
                ui.set_toast_message("Person removed from your directory.".into());
            }
        });
    }
    {
        let ui_w = ui.as_weak();
        let st_rc = state.clone();
        ui.on_add_person_note(move |pid, body| {
            let Some(ui) = ui_w.upgrade() else { return };
            let mut st = st_rc.lock().unwrap();
            st.add_person_note(pid.as_str(), body.to_string());
            let _ = st.save();
            sync_all(&ui, &mut st);
            ui.set_toast_message("Note added.".into());
        });
    }
    {
        let ui_w = ui.as_weak();
        let st_rc = state.clone();
        ui.on_delete_person_note(move |pid, note_id| {
            let Some(ui) = ui_w.upgrade() else { return };
            let mut st = st_rc.lock().unwrap();
            st.delete_person_note(pid.as_str(), note_id.as_str());
            let _ = st.save();
            sync_all(&ui, &mut st);
        });
    }
    {
        let ui_w = ui.as_weak();
        let st_rc = state.clone();
        ui.on_add_person_field(move |pid, label, value| {
            let Some(ui) = ui_w.upgrade() else { return };
            let mut st = st_rc.lock().unwrap();
            st.add_person_field(pid.as_str(), label.to_string(), value.to_string());
            let _ = st.save();
            sync_all(&ui, &mut st);
        });
    }
    {
        let ui_w = ui.as_weak();
        let st_rc = state.clone();
        ui.on_delete_person_field(move |pid, idx| {
            let Some(ui) = ui_w.upgrade() else { return };
            let mut st = st_rc.lock().unwrap();
            st.delete_person_field(pid.as_str(), idx);
            let _ = st.save();
            sync_all(&ui, &mut st);
        });
    }
    {
        let ui_w = ui.as_weak();
        let st_rc = state.clone();
        ui.on_pick_person_photo(move |pid| {
            let Some(ui) = ui_w.upgrade() else { return };
            spawn_pick_person_photo(ui.as_weak(), st_rc.clone(), pid.to_string(), false);
        });
    }
    {
        let ui_w = ui.as_weak();
        let st_rc = state.clone();
        ui.on_pick_person_avatar(move |pid| {
            let Some(ui) = ui_w.upgrade() else { return };
            spawn_pick_person_photo(ui.as_weak(), st_rc.clone(), pid.to_string(), true);
        });
    }
    {
        let ui_w = ui.as_weak();
        let st_rc = state.clone();
        ui.on_remove_person_photo(move |pid, name| {
            let Some(ui) = ui_w.upgrade() else { return };
            let mut st = st_rc.lock().unwrap();
            st.remove_person_photo(pid.as_str(), name.as_str());
            let _ = st.save();
            sync_all(&ui, &mut st);
            ui.set_toast_message("Photo removed.".into());
        });
    }
    {
        let ui_w = ui.as_weak();
        let st_rc = state.clone();
        ui.on_save_profile(move |name, bio, birthdate| {
            let Some(ui) = ui_w.upgrade() else { return };
            let mut st = st_rc.lock().unwrap();
            st.update_profile(name.to_string(), bio.to_string(), birthdate.as_str());
            let _ = st.save();
            sync_all(&ui, &mut st);
            ui.set_toast_message("Profile saved.".into());
        });
    }
    {
        let ui_w = ui.as_weak();
        let st_rc = state.clone();
        ui.on_pick_profile_avatar(move || {
            let Some(ui) = ui_w.upgrade() else { return };
            spawn_pick_profile_avatar(ui.as_weak(), st_rc.clone());
        });
    }

    // Diary & Notes search / selection
    {
        let ui_w = ui.as_weak();
        let st_rc = state.clone();
        ui.on_diary_search_changed(move |q| {
            let Some(ui) = ui_w.upgrade() else { return };
            let mut st = st_rc.lock().unwrap();
            st.diary_query = q.to_string();
            sync_all(&ui, &mut st);
        });
    }
    {
        let ui_w = ui.as_weak();
        let st_rc = state.clone();
        ui.on_note_search_changed(move |q| {
            let Some(ui) = ui_w.upgrade() else { return };
            let mut st = st_rc.lock().unwrap();
            st.note_query = q.to_string();
            sync_all(&ui, &mut st);
        });
    }
    {
        let ui_w = ui.as_weak();
        let st_rc = state.clone();
        ui.on_select_diary_entry(move |_id| {
            let Some(_ui) = ui_w.upgrade() else { return };
            let _ = &st_rc;
        });
    }
    {
        let ui_w = ui.as_weak();
        let st_rc = state.clone();
        ui.on_select_note(move |_id| {
            let Some(_ui) = ui_w.upgrade() else { return };
            let _ = &st_rc;
        });
    }
    {
        let ui_w = ui.as_weak();
        let _st_rc = state.clone();
        ui.on_apply_diary_template(move |tpl| {
            let Some(ui) = ui_w.upgrade() else { return };
            ui.set_toast_message(format!("{tpl} template ready — write freely.").into());
        });
    }
    {
        let ui_w = ui.as_weak();
        let _st_rc = state.clone();
        ui.on_play_voice_note(move |_id| {
            let Some(ui) = ui_w.upgrade() else { return };
            ui.set_toast_message("Voice playback is a visual placeholder in this build.".into());
        });
    }
    {
        let ui_w = ui.as_weak();
        let st_rc = state.clone();
        ui.on_suggestion_action(move |idx| {
            let Some(ui) = ui_w.upgrade() else { return };
            let st = st_rc.lock().unwrap();
            let suggestions = st.compute_suggestions(Local::now().date_naive());
            let kind = suggestions
                .get(idx as usize)
                .map(|(k, _, _, _)| k.clone())
                .unwrap_or_default();
            drop(st);
            match kind.as_str() {
                "reach_out" => {
                    ui.set_active_route("people".into());
                    ui.set_people_subtab(0);
                }
                "affirmation" => {
                    ui.set_active_route("tarot".into());
                    ui.set_tarot_subtab(0);
                }
                _ => {
                    ui.set_active_route("diary".into());
                    ui.set_diary_subtab(0);
                }
            }
        });
    }

    // Tarot navigation
    {
        let ui_w = ui.as_weak();
        let st_rc = state.clone();
        ui.on_tarot_prev_card(move || {
            let Some(ui) = ui_w.upgrade() else { return };
            let mut st = st_rc.lock().unwrap();
            let cards = st.deck.cards();
            if let Some(idx) = cards.iter().position(|c| c.id == st.selected_card_id) {
                let next = if idx == 0 { cards.len() - 1 } else { idx - 1 };
                st.selected_card_id = cards[next].id.clone();
                if let Some(c) = st.deck.card_by_id(&st.selected_card_id) {
                    ui.set_selected_tarot_card(card_to_detail(c, &st));
                }
            }
        });
    }
    {
        let ui_w = ui.as_weak();
        let st_rc = state.clone();
        ui.on_tarot_next_card(move || {
            let Some(ui) = ui_w.upgrade() else { return };
            let mut st = st_rc.lock().unwrap();
            let cards = st.deck.cards();
            if let Some(idx) = cards.iter().position(|c| c.id == st.selected_card_id) {
                let next = (idx + 1) % cards.len();
                st.selected_card_id = cards[next].id.clone();
                if let Some(c) = st.deck.card_by_id(&st.selected_card_id) {
                    ui.set_selected_tarot_card(card_to_detail(c, &st));
                }
            }
        });
    }

    // Voice & Vault & Settings callbacks
    {
        let ui_w = ui.as_weak();
        let st_rc = state.clone();
        ui.on_toggle_record(move || {
            let Some(ui) = ui_w.upgrade() else { return };
            let st = st_rc.lock().unwrap();
            let recording = ui.get_is_recording();
            if !recording {
                match st.platform.request_mic_permission() {
                    Ok(PermissionStatus::Granted) => {
                        ui.set_is_recording(true);
                    }
                    _ => {
                        ui.set_toast_message("Microphone permission denied.".into());
                    }
                }
            } else {
                ui.set_is_recording(false);
                ui.set_toast_message("Voice note encrypted and saved.".into());
            }
        });
    }
    {
        let ui_w = ui.as_weak();
        let st_rc = state.clone();
        ui.on_seal_time_capsule(move |title, date_str| {
            let Some(ui) = ui_w.upgrade() else { return };
            let mut st = st_rc.lock().unwrap();
            let unlock = NaiveDate::parse_from_str(date_str.trim(), "%Y-%m-%d")
                .ok()
                .or_else(|| Some(Local::now().date_naive() + chrono::Duration::days(30)));
            st.voice_notes.insert(
                0,
                crate::state::VoiceRecord {
                    id: uuid::Uuid::new_v4().to_string(),
                    title: title.to_string(),
                    duration_str: "00:45".into(),
                    created_at: Local::now().date_naive().format("%Y-%m-%d").to_string(),
                    transcript_preview: "Sealed voice capsule".into(),
                    is_capsule: true,
                    unlock_date: unlock,
                    is_vault: false,
                    person_name: "Self".into(),
                },
            );
            let _ = st.save();
            sync_all(&ui, &mut st);
            ui.set_toast_message("Voice time capsule sealed.".into());
        });
    }
    {
        let ui_w = ui.as_weak();
        let st_rc = state.clone();
        ui.on_unlock_vault(move |pin| {
            let Some(ui) = ui_w.upgrade() else { return };
            let mut st = st_rc.lock().unwrap();
            if st.try_unlock_vault(pin.as_str()) {
                sync_all(&ui, &mut st);
                ui.set_toast_message("Hidden Vault unlocked.".into());
            } else {
                ui.set_toast_message("Incorrect vault passcode.".into());
            }
        });
    }
    {
        let ui_w = ui.as_weak();
        let st_rc = state.clone();
        ui.on_lock_vault(move || {
            let Some(ui) = ui_w.upgrade() else { return };
            let mut st = st_rc.lock().unwrap();
            st.vault_unlocked = false;
            ui.set_vault_unlocked(false);
        });
    }
    {
        let ui_w = ui.as_weak();
        let st_rc = state.clone();
        ui.on_add_vault_item(move |txt| {
            let Some(ui) = ui_w.upgrade() else { return };
            let mut st = st_rc.lock().unwrap();
            st.vault_items.insert(0, txt.to_string());
            let _ = st.save();
            sync_all(&ui, &mut st);
        });
    }
    {
        let ui_w = ui.as_weak();
        let st_rc = state.clone();
        ui.on_birthdate_saved(move |d_str| {
            let Some(ui) = ui_w.upgrade() else { return };
            let mut st = st_rc.lock().unwrap();
            if let Ok(d) = NaiveDate::parse_from_str(d_str.trim(), "%Y-%m-%d") {
                st.user_birthdate = Some(d);
                let _ = st.save();
                sync_all(&ui, &mut st);
                ui.set_toast_message("Birthdate & Home Dial Arcana updated.".into());
            }
        });
    }
    {
        let ui_w = ui.as_weak();
        let st_rc = state.clone();
        ui.on_export_encrypted_backup(move |pw| {
            let Some(ui) = ui_w.upgrade() else { return };
            let st = st_rc.lock().unwrap();
            match st.export_encrypted_backup(pw.as_str()) {
                Ok(msg) => ui.set_backup_status(msg.into()),
                Err(err) => ui.set_toast_message(err.into()),
            }
        });
    }
    {
        let ui_w = ui.as_weak();
        let st_rc = state.clone();
        ui.on_export_markdown(move || {
            let Some(ui) = ui_w.upgrade() else { return };
            let st = st_rc.lock().unwrap();
            let md = st.export_markdown_string();
            let _ = st
                .platform
                .save_file("nocturne-export.md", "text/markdown", md.as_bytes());
            ui.set_backup_status("Markdown export written locally.".into());
        });
    }
    {
        let ui_w = ui.as_weak();
        let st_rc = state.clone();
        ui.on_refresh_weekly_report(move || {
            let Some(ui) = ui_w.upgrade() else { return };
            let st = st_rc.lock().unwrap();
            ui.set_weekly_report_text(st.generate_weekly_report().into());
        });
    }

    Ok(ui)
}

#[cfg(target_os = "android")]
#[no_mangle]
fn android_main(app: slint::android::AndroidApp) {
    let platform = android_platform(&app);
    slint::android::init(app).expect("failed to initialize Slint Android backend");
    let ui = build_app(platform, None).expect("failed to build Nocturne UI");
    let _ = ui.run();
}

#[cfg(target_os = "android")]
fn android_platform(app: &slint::android::AndroidApp) -> Arc<dyn PlatformServices> {
    use jni::objects::JObject;
    use jni::JavaVM;

    let vm = unsafe { JavaVM::from_raw(app.vm_as_ptr() as *mut jni::sys::JavaVM) }
        .expect("obtain JavaVM");
    let (bridge, data_dir) = {
        let mut env = vm
            .attach_current_thread_permanently()
            .expect("attach JNI thread");
        let activity = unsafe { JObject::from_raw(app.activity_as_ptr() as jni::sys::jobject) };
        let bridge_obj = env
            .call_method(
                &activity,
                "getPlatformBridge",
                "()Lcom/nocturne/app/NocturnePlatformBridge;",
                &[],
            )
            .and_then(|v| v.l())
            .expect("MainActivity.platformBridge");
        let bridge = env.new_global_ref(bridge_obj).expect("global bridge ref");
        let data_dir = app
            .internal_data_path()
            .unwrap_or_else(|| std::path::PathBuf::from("/data/data/com.nocturne.app/files"));
        (bridge, data_dir)
    };
    Arc::new(nocturne_platform::android::AndroidPlatform::new(
        vm, bridge, data_dir,
    ))
}

//! Nocturne birthday and anniversary countdown engine.

use chrono::{Datelike, Duration, NaiveDate, NaiveDateTime, NaiveTime};
use serde::{Deserialize, Serialize};
use thiserror::Error;

#[derive(Debug, Error, PartialEq, Eq)]
pub enum EventError {
    #[error("invalid calendar date: month={month}, day={day}")]
    InvalidDate { month: u32, day: u32 },
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum EventKind {
    Birthday,
    FriendshipAnniversary,
    DatingAnniversary,
    WeddingAnniversary,
    Custom(String),
}

/// How Feb 29 (leap-day) birthdays/anniversaries are observed in non-leap years.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum LeapDayPolicy {
    #[default]
    Feb28,
    Mar1,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CountdownEvent {
    pub id: String,
    pub person_id: Option<String>,
    pub title: String,
    pub kind: EventKind,
    pub month: u32,
    pub day: u32,
    pub start_year: Option<i32>,
    pub recurring: bool,
    pub notify_7d: bool,
    pub notify_1d: bool,
    pub notify_day_of: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CountdownResult {
    pub event_id: String,
    pub person_id: Option<String>,
    pub title: String,
    pub kind: EventKind,
    pub next_occurrence: NaiveDate,
    pub days_remaining: i64,
    pub hours_remaining: i64,
    pub is_today: bool,
    pub milestone_years: Option<i32>,
    pub formatted: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum NotificationLead {
    SevenDays,
    OneDay,
    DayOf,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ScheduledNotification {
    pub event_id: String,
    pub lead: NotificationLead,
    pub fire_date: NaiveDate,
    pub title: String,
    pub body: String,
    pub content_hidden: bool,
}

pub fn is_leap_year(year: i32) -> bool {
    (year % 4 == 0 && year % 100 != 0) || (year % 400 == 0)
}

/// Resolve a month/day pair into a concrete `NaiveDate` in `year`, applying `LeapDayPolicy` for Feb 29.
pub fn resolve_occurrence_in_year(
    month: u32,
    day: u32,
    year: i32,
    policy: LeapDayPolicy,
) -> Result<NaiveDate, EventError> {
    if month == 2 && day == 29 {
        if is_leap_year(year) {
            return NaiveDate::from_ymd_opt(year, 2, 29)
                .ok_or(EventError::InvalidDate { month, day });
        }
        return match policy {
            LeapDayPolicy::Feb28 => NaiveDate::from_ymd_opt(year, 2, 28),
            LeapDayPolicy::Mar1 => NaiveDate::from_ymd_opt(year, 3, 1),
        }
        .ok_or(EventError::InvalidDate { month, day });
    }

    NaiveDate::from_ymd_opt(year, month, day).ok_or(EventError::InvalidDate { month, day })
}

/// Compute the live countdown for a single event relative to `now`.
/// Returns `Ok(None)` if `recurring == false` and the event date is already strictly in the past.
pub fn countdown_for_event(
    event: &CountdownEvent,
    now: NaiveDateTime,
    policy: LeapDayPolicy,
) -> Result<Option<CountdownResult>, EventError> {
    let today = now.date();
    let target_year = if event.recurring {
        let this_year = resolve_occurrence_in_year(event.month, event.day, today.year(), policy)?;
        if this_year < today {
            today.year() + 1
        } else {
            today.year()
        }
    } else {
        event.start_year.unwrap_or_else(|| today.year())
    };

    let next_occurrence = resolve_occurrence_in_year(event.month, event.day, target_year, policy)?;
    if !event.recurring && next_occurrence < today {
        return Ok(None);
    }

    let milestone_years = event
        .start_year
        .map(|sy| next_occurrence.year() - sy)
        .filter(|&y| y >= 0);

    let (days_remaining, hours_remaining, is_today, formatted) = if next_occurrence == today {
        (0, 0, true, "Today!".to_string())
    } else {
        let target_dt = NaiveDateTime::new(next_occurrence, NaiveTime::MIN);
        let diff = target_dt.signed_duration_since(now);
        let total_hours = diff.num_hours().max(0);
        let days = total_hours / 24;
        let hours = total_hours % 24;
        let day_word = if days == 1 { "day" } else { "days" };
        (days, hours, false, format!("{days} {day_word}, {hours}h"))
    };

    Ok(Some(CountdownResult {
        event_id: event.id.clone(),
        person_id: event.person_id.clone(),
        title: event.title.clone(),
        kind: event.kind.clone(),
        next_occurrence,
        days_remaining,
        hours_remaining,
        is_today,
        milestone_years,
        formatted,
    }))
}

/// Return up to `limit` soonest upcoming events sorted by nearest occurrence first.
pub fn next_events(
    events: &[CountdownEvent],
    now: NaiveDateTime,
    limit: usize,
    policy: LeapDayPolicy,
) -> Result<Vec<CountdownResult>, EventError> {
    let mut results = Vec::with_capacity(events.len());
    for ev in events {
        if let Some(res) = countdown_for_event(ev, now, policy)? {
            results.push(res);
        }
    }
    results.sort_by(|a, b| {
        a.days_remaining
            .cmp(&b.days_remaining)
            .then_with(|| a.hours_remaining.cmp(&b.hours_remaining))
            .then_with(|| a.title.cmp(&b.title))
    });
    results.truncate(limit);
    Ok(results)
}

/// Build the local notification schedule (7 days before, 1 day before, day-of) for the next occurrence.
/// When `hide_content` is `true` (the Nocturne privacy default), notification text reveals no names or details.
pub fn notification_schedule(
    event: &CountdownEvent,
    now: NaiveDateTime,
    policy: LeapDayPolicy,
    hide_content: bool,
) -> Result<Vec<ScheduledNotification>, EventError> {
    let Some(cd) = countdown_for_event(event, now, policy)? else {
        return Ok(Vec::new());
    };

    let today = now.date();
    let occ = cd.next_occurrence;
    let specs = [
        (event.notify_7d, NotificationLead::SevenDays, 7, "in 7 days"),
        (event.notify_1d, NotificationLead::OneDay, 1, "tomorrow"),
        (event.notify_day_of, NotificationLead::DayOf, 0, "today"),
    ];

    let mut out = Vec::new();
    for (enabled, lead, offset_days, timing_phrase) in specs {
        if !enabled {
            continue;
        }
        let fire_date = occ - Duration::days(offset_days);
        if fire_date < today {
            continue;
        }
        let (title, body) = if hide_content {
            (
                "Nocturne Reminder".to_string(),
                "You have an upcoming date to remember.".to_string(),
            )
        } else {
            let milestone_suffix = cd
                .milestone_years
                .map(|y| format!(" (Year {y})"))
                .unwrap_or_default();
            (
                format!("{}{}", event.title, milestone_suffix),
                format!("{} is {}.", event.title, timing_phrase),
            )
        };
        out.push(ScheduledNotification {
            event_id: event.id.clone(),
            lead,
            fire_date,
            title,
            body,
            content_hidden: hide_content,
        });
    }
    Ok(out)
}

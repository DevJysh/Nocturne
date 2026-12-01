use chrono::{NaiveDate, NaiveDateTime, NaiveTime};
use nocturne_events::{
    countdown_for_event, next_events, notification_schedule, CountdownEvent, EventKind,
    LeapDayPolicy, NotificationLead,
};

fn dt(y: i32, m: u32, d: u32, h: u32, min: u32) -> NaiveDateTime {
    NaiveDateTime::new(
        NaiveDate::from_ymd_opt(y, m, d).unwrap(),
        NaiveTime::from_hms_opt(h, min, 0).unwrap(),
    )
}

fn sample_birthday(id: &str, title: &str, month: u32, day: u32, start_year: Option<i32>) -> CountdownEvent {
    CountdownEvent {
        id: id.to_string(),
        person_id: Some(format!("person_{id}")),
        title: title.to_string(),
        kind: EventKind::Birthday,
        month,
        day,
        start_year,
        recurring: true,
        notify_7d: true,
        notify_1d: true,
        notify_day_of: true,
    }
}

#[test]
fn countdown_computes_days_hours_and_milestone_years() {
    let ev = sample_birthday("1", "Maya's Birthday", 5, 20, Some(1996));
    // Now is May 7, 2026 at 20:00 -> May 20, 2026 00:00 is 12 days, 4 hours away
    let now = dt(2026, 5, 7, 20, 0);
    let res = countdown_for_event(&ev, now, LeapDayPolicy::Feb28)
        .unwrap()
        .expect("recurring birthday should yield countdown");

    assert_eq!(res.next_occurrence, NaiveDate::from_ymd_opt(2026, 5, 20).unwrap());
    assert_eq!(res.days_remaining, 12);
    assert_eq!(res.hours_remaining, 4);
    assert!(!res.is_today);
    assert_eq!(res.milestone_years, Some(30));
    assert_eq!(res.formatted, "12 days, 4h");
}

#[test]
fn countdown_on_event_day_marks_is_today() {
    let ev = sample_birthday("2", "Leo's Birthday", 8, 15, Some(2000));
    let now = dt(2026, 8, 15, 14, 30);
    let res = countdown_for_event(&ev, now, LeapDayPolicy::Feb28)
        .unwrap()
        .unwrap();

    assert!(res.is_today);
    assert_eq!(res.days_remaining, 0);
    assert_eq!(res.hours_remaining, 0);
    assert_eq!(res.milestone_years, Some(26));
    assert_eq!(res.formatted, "Today!");
}

#[test]
fn countdown_rolls_over_to_next_year_when_date_has_passed() {
    let ev = sample_birthday("3", "Aria's Birthday", 3, 10, Some(1995));
    let now = dt(2026, 3, 11, 9, 0);
    let res = countdown_for_event(&ev, now, LeapDayPolicy::Feb28)
        .unwrap()
        .unwrap();

    assert_eq!(res.next_occurrence, NaiveDate::from_ymd_opt(2027, 3, 10).unwrap());
    assert_eq!(res.milestone_years, Some(32));
}

#[test]
fn leap_day_feb_29_resolves_per_policy_on_non_leap_and_leap_years() {
    let ev = sample_birthday("leap", "Leap Birthday", 2, 29, Some(2000));

    // Non-leap year 2026 with Feb28 policy
    let res_feb28 = countdown_for_event(&ev, dt(2026, 2, 20, 0, 0), LeapDayPolicy::Feb28)
        .unwrap()
        .unwrap();
    assert_eq!(res_feb28.next_occurrence, NaiveDate::from_ymd_opt(2026, 2, 28).unwrap());
    assert_eq!(res_feb28.days_remaining, 8);
    assert_eq!(res_feb28.milestone_years, Some(26));

    // Non-leap year 2026 with Mar1 policy
    let res_mar1 = countdown_for_event(&ev, dt(2026, 2, 20, 0, 0), LeapDayPolicy::Mar1)
        .unwrap()
        .unwrap();
    assert_eq!(res_mar1.next_occurrence, NaiveDate::from_ymd_opt(2026, 3, 1).unwrap());
    assert_eq!(res_mar1.days_remaining, 9);

    // Leap year 2028 resolves to Feb 29 regardless of policy
    let res_leap = countdown_for_event(&ev, dt(2028, 2, 20, 0, 0), LeapDayPolicy::Feb28)
        .unwrap()
        .unwrap();
    assert_eq!(res_leap.next_occurrence, NaiveDate::from_ymd_opt(2028, 2, 29).unwrap());
    assert_eq!(res_leap.days_remaining, 9);
    assert_eq!(res_leap.milestone_years, Some(28));
}

#[test]
fn next_events_returns_top_3_sorted_soonest_first() {
    let events = vec![
        sample_birthday("a", "Far", 12, 25, None),
        sample_birthday("b", "Soonest", 6, 2, None),
        sample_birthday("c", "Second", 6, 10, None),
        sample_birthday("d", "Third", 7, 1, None),
        CountdownEvent {
            id: "e".into(),
            person_id: None,
            title: "Past One-Off".into(),
            kind: EventKind::Custom("Graduation".into()),
            month: 5,
            day: 1,
            start_year: Some(2026),
            recurring: false,
            notify_7d: true,
            notify_1d: true,
            notify_day_of: true,
        },
    ];

    let top3 = next_events(&events, dt(2026, 6, 1, 12, 0), 3, LeapDayPolicy::Feb28).unwrap();
    assert_eq!(top3.len(), 3);
    assert_eq!(top3[0].event_id, "b");
    assert_eq!(top3[1].event_id, "c");
    assert_eq!(top3[2].event_id, "d");
}

#[test]
fn notification_schedule_hides_content_by_default_and_respects_flags() {
    let ev = CountdownEvent {
        id: "anniv".into(),
        person_id: Some("p1".into()),
        title: "5th Friendship Anniversary with Sam".into(),
        kind: EventKind::FriendshipAnniversary,
        month: 10,
        day: 20,
        start_year: Some(2021),
        recurring: true,
        notify_7d: true,
        notify_1d: true,
        notify_day_of: true,
    };

    // Hidden content (privacy default)
    let hidden = notification_schedule(&ev, dt(2026, 10, 1, 8, 0), LeapDayPolicy::Feb28, true).unwrap();
    assert_eq!(hidden.len(), 3);
    assert_eq!(hidden[0].lead, NotificationLead::SevenDays);
    assert_eq!(hidden[0].fire_date, NaiveDate::from_ymd_opt(2026, 10, 13).unwrap());
    assert_eq!(hidden[1].lead, NotificationLead::OneDay);
    assert_eq!(hidden[1].fire_date, NaiveDate::from_ymd_opt(2026, 10, 19).unwrap());
    assert_eq!(hidden[2].lead, NotificationLead::DayOf);
    assert_eq!(hidden[2].fire_date, NaiveDate::from_ymd_opt(2026, 10, 20).unwrap());
    for n in &hidden {
        assert!(n.content_hidden);
        assert!(!n.title.contains("Sam"));
        assert!(!n.body.contains("Sam"));
    }

    // Visible content when explicitly opted in
    let visible = notification_schedule(&ev, dt(2026, 10, 1, 8, 0), LeapDayPolicy::Feb28, false).unwrap();
    assert!(visible[2].title.contains("5th Friendship Anniversary") || visible[2].body.contains("5th Friendship Anniversary"));
    assert!(!visible[2].content_hidden);
}

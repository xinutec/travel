//! What the owner is told of their way, and when: what to do, once, and once
//! more when it clears; on a normal day nothing.

use chrono::{DateTime, Duration, NaiveDate, Utc};
use travel::commute::{
    Bound, Catch, Commute, Phase, StationWalk, Trouble, WalkSource, Warned, Warning, Wrong, notice,
    working_day, wrong,
};

fn utc(s: &str) -> DateTime<Utc> {
    DateTime::parse_from_rfc3339(s).unwrap().with_timezone(&Utc)
}

/// A train on `line` to leave for in ten minutes, there 40 after leaving.
fn train(line: &str, now: DateTime<Utc>) -> Catch {
    let leave_by = now + Duration::minutes(10);
    Catch {
        line: line.into(),
        towards: None,
        leave_by,
        departs: leave_by + Duration::minutes(14),
        arrives: leave_by + Duration::minutes(40),
        changes: 0,
        live: true,
    }
}

fn trouble(line: &str, status: &str, serious: bool, yours: bool) -> Trouble {
    Trouble {
        line: line.into(),
        status: status.into(),
        reason: None,
        serious,
        yours,
    }
}

/// A Monday morning's plan at `at`, the usual line running.
fn plan(at: &str) -> Commute {
    let now = utc(at);
    Commute {
        bound: Bound::Work,
        phase: Phase::Start,
        station: "Example Park".into(),
        walk: StationWalk {
            median_min: 12.0,
            p80_min: 14.0,
            n: 48,
            source: WalkSource::Health,
        },
        catches: vec![train("Metropolitan", now)],
        troubles: Some(vec![]),
        longer_min: None,
        planned_at: now,
    }
}

fn suspended(at: &str) -> Commute {
    Commute {
        catches: vec![train("Jubilee", utc(at))],
        troubles: Some(vec![trouble("Metropolitan", "Part Suspended", true, true)]),
        longer_min: Some(12),
        ..plan(at)
    }
}

/// The minutes from `from`, each planned by `c` and told as the loop would:
/// what was sent, with when.
fn minutes(
    before: Option<Warned>,
    from: &str,
    n: i64,
    c: impl Fn(&str) -> Commute,
) -> (Vec<(String, travel::alerts::Alert)>, Option<Warned>) {
    let mut kept = before;
    let mut sent = Vec::new();
    for m in 0..n {
        let at = (utc(from) + Duration::minutes(m)).to_rfc3339();
        let (noticed, warning) = notice(kept.as_ref(), &c(&at));
        kept = Some(match warning {
            Some(Warning { alert, then }) => {
                sent.push((at[11..16].to_string(), alert));
                then
            }
            None => noticed,
        });
    }
    (sent, kept)
}

#[test]
fn a_normal_morning_is_silent() {
    let (sent, _) = minutes(None, "2026-12-07T06:00:00Z", 180, plan);
    assert_eq!(sent, []);
    // Nor for trouble elsewhere on the line, nor a minor one on their stretch,
    // nor when TfL does not say.
    for troubles in [
        Some(vec![trouble("Metropolitan", "Part Closure", true, false)]),
        Some(vec![trouble("Metropolitan", "Minor Delays", false, true)]),
        None,
    ] {
        let c = |at: &str| Commute {
            troubles: troubles.clone(),
            ..plan(at)
        };
        assert_eq!(minutes(None, "2026-12-07T08:00:00Z", 60, c).0, []);
    }
}

#[test]
fn trouble_on_the_way_is_told_once_with_what_to_do_and_once_when_it_clears() {
    let (sent, kept) = minutes(None, "2026-12-07T08:00:00Z", 60, suspended);
    let (at, alert) = &sent[0];
    // Once it has stood three minutes.
    assert_eq!((sent.len(), at.as_str()), (1, "08:03"));
    assert_eq!(alert.title, "Metropolitan: part suspended");
    assert_eq!(
        alert.body,
        "Take the Jubilee: leave by 08:13, at work 08:53, 12 min longer than usual."
    );
    // Running again, for ten minutes: said, once.
    let (sent, kept) = minutes(kept, "2026-12-07T09:00:00Z", 60, plan);
    let (at, alert) = &sent[0];
    assert_eq!((sent.len(), at.as_str()), (1, "09:10"));
    assert_eq!(alert.title, "Your way is clear again");
    assert_eq!(
        alert.body,
        "The Metropolitan: leave by 09:20, at work 10:00."
    );
    // The next day begins afresh.
    let (sent, _) = minutes(kept, "2026-12-08T08:00:00Z", 10, suspended);
    assert_eq!(sent.len(), 1);
}

#[test]
fn another_message_comes_only_when_what_to_do_changes() {
    let (_, kept) = minutes(None, "2026-12-07T08:00:00Z", 10, suspended);
    // Worse words for the same advice: nothing new.
    let worse = |at: &str| Commute {
        troubles: Some(vec![trouble("Metropolitan", "Suspended", true, true)]),
        ..suspended(at)
    };
    let (sent, kept) = minutes(kept, "2026-12-07T08:10:00Z", 10, worse);
    assert_eq!(sent, []);
    // The other line goes too: nothing to take.
    let none = |at: &str| Commute {
        catches: vec![],
        ..worse(at)
    };
    let (sent, _) = minutes(kept, "2026-12-07T08:20:00Z", 10, none);
    assert_eq!(sent.len(), 1);
    assert_eq!(sent[0].1.title, "No trains to work");
}

#[test]
fn an_answer_that_flickers_is_no_news() {
    let flicker = |at: &str| {
        if utc(at).timestamp() / 60 % 3 == 0 {
            plan(at)
        } else {
            suspended(at)
        }
    };
    assert_eq!(minutes(None, "2026-12-07T08:00:00Z", 60, flicker).0, []);
}

#[test]
fn the_morning_is_not_disturbed_early_and_the_evening_only_once_left() {
    // Trouble since six: told at half past seven, when the listening begins.
    let (sent, _) = minutes(None, "2026-12-07T06:00:00Z", 120, suspended);
    assert_eq!((sent.len(), sent[0].0.as_str()), (1, "07:30"));
    // In the evening at work it may be over long before they go.
    let evening = |at: &str| Commute {
        bound: Bound::Home,
        ..suspended(at)
    };
    let (sent, kept) = minutes(None, "2026-12-07T18:00:00Z", 60, evening);
    assert_eq!(sent, []);
    // Out of the door: at once, and by the train, not by when to leave.
    let left = |at: &str| Commute {
        phase: Phase::Way,
        ..evening(at)
    };
    let (sent, _) = minutes(kept, "2026-12-07T19:00:00Z", 10, left);
    assert_eq!((sent.len(), sent[0].0.as_str()), (1, "19:00"));
    assert_eq!(
        sent[0].1.body,
        "Take the Jubilee: it leaves at 19:24, home 19:50, 12 min longer than usual."
    );
    // On the train there is nothing left to choose.
    let aboard = |at: &str| Commute {
        phase: Phase::Aboard,
        ..evening(at)
    };
    assert_eq!(minutes(None, "2026-12-07T19:00:00Z", 10, aboard).0, []);
}

#[test]
fn the_usual_line_may_still_be_the_quickest_and_a_slow_way_is_trouble_too() {
    let slow = |at: &str| Commute {
        troubles: Some(vec![trouble("Metropolitan", "Severe Delays", true, true)]),
        ..plan(at)
    };
    let (sent, _) = minutes(None, "2026-12-07T08:00:00Z", 5, slow);
    assert_eq!(sent[0].1.title, "Metropolitan: severe delays");
    assert_eq!(
        sent[0].1.body,
        "Still the quickest: leave by 08:13, at work 08:53."
    );
    let longer = |m| Commute {
        longer_min: Some(m),
        ..plan("2026-12-07T08:00:00Z")
    };
    assert_eq!(wrong(&longer(12)), None);
    assert!(matches!(wrong(&longer(25)), Some(Wrong::Longer(_))));
}

#[test]
fn working_days_are_englands_but_for_its_one_off_holidays() {
    let listed: Vec<NaiveDate> =
        serde_json::from_str(include_str!("fixtures/bank_holidays_england.json")).unwrap();
    // The Platinum Jubilee (which moved the spring holiday), the Queen's
    // funeral, the coronation: no rule gives these.
    let one_off = [
        "2022-05-30",
        "2022-06-02",
        "2022-06-03",
        "2022-09-19",
        "2023-05-08",
    ];
    let mut day = NaiveDate::from_ymd_opt(2021, 1, 1).unwrap();
    while day < NaiveDate::from_ymd_opt(2030, 1, 1).unwrap() {
        use chrono::{Datelike, Weekday};
        let weekend = matches!(day.weekday(), Weekday::Sat | Weekday::Sun);
        if !one_off.contains(&day.to_string().as_str()) {
            assert_eq!(
                working_day(day),
                !weekend && !listed.contains(&day),
                "{day}"
            );
        }
        day = day.succ_opt().unwrap();
    }
}

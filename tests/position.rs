//! A ride told from a walk by two fixes: farther than a walk could take
//! anyone in the time, however far off the fixes may be.

use chrono::{DateTime, Duration, Utc};
use travel::itinerary::Geo;
use travel::position::{Position, Track};

fn at(seconds: i64) -> DateTime<Utc> {
    let start = DateTime::parse_from_rfc3339("2026-12-07T18:00:00Z").unwrap();
    start.with_timezone(&Utc) + Duration::seconds(seconds)
}

/// `metres` up an invented meridian, `seconds` in, true to `accuracy_m`.
fn fix(metres: f64, seconds: i64, accuracy_m: f64) -> Position {
    Position {
        at: Geo {
            lat: 51.0 + metres / 111_195.0,
            lon: 0.0,
        },
        taken: at(seconds),
        accuracy_m: Some(accuracy_m),
    }
}

fn track(fixes: &[Position]) -> Track {
    let first = Track {
        last: fixes[0],
        before: None,
    };
    fixes[1..].iter().fold(first, |t, f| t.with(*f))
}

#[test]
fn a_train_is_a_ride_since_the_last_fix_on_foot_and_a_walk_is_none() {
    let station = fix(0.0, 0, 20.0);
    assert_eq!(track(&[station]).riding(), None);
    // A brisk walk, and a run for the bus.
    assert_eq!(track(&[station, fix(100.0, 60, 10.0)]).riding(), None);
    assert_eq!(track(&[station, fix(240.0, 60, 10.0)]).riding(), None);
    // A minute out on a train.
    let out = track(&[station, fix(700.0, 60, 20.0)]);
    assert_eq!(out.riding(), Some(at(0)));
    // Silent for the whole walk to the station: 900 m in 13 minutes is one,
    // 3 km is not.
    assert_eq!(track(&[station, fix(900.0, 780, 12.0)]).riding(), None);
    let train = track(&[station, fix(3000.0, 780, 12.0)]);
    assert_eq!(train.riding(), Some(at(0)));
}

#[test]
fn a_jump_the_fixes_own_error_explains_is_no_ride() {
    // 450 m in a minute, but each may be 100 m off.
    let jump = track(&[fix(0.0, 0, 100.0), fix(450.0, 60, 100.0)]);
    assert_eq!(jump.riding(), None);
    // The same between two sure fixes is one.
    let sure = track(&[fix(0.0, 0, 10.0), fix(450.0, 60, 10.0)]);
    assert_eq!(sure.riding(), Some(at(0)));
}

#[test]
fn a_guess_from_a_mast_neither_starts_a_ride_nor_hides_one() {
    // Waiting underground, the phone says 1.2 km away, give or take 1.8.
    let guess = track(&[fix(0.0, 0, 20.0), fix(1200.0, 60, 1800.0)]);
    assert_eq!(guess.riding(), None);
    // The next good fix is measured from the last good one, not the guess.
    let good = guess.with(fix(1000.0, 100, 100.0));
    assert_eq!(good.riding(), Some(at(0)));
    // A fix that does not say how good it is, is not gone by.
    let mute = Position {
        accuracy_m: None,
        ..fix(3000.0, 60, 0.0)
    };
    assert_eq!(track(&[fix(0.0, 0, 20.0), mute]).riding(), None);
}

#[test]
fn a_late_fix_changes_nothing() {
    let t = track(&[fix(0.0, 0, 20.0), fix(700.0, 60, 20.0)]);
    assert_eq!(t.with(fix(50.0, 30, 5.0)), t);
    assert_eq!(t.with(fix(900.0, 60, 5.0)), t);
}

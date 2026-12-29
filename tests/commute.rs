//! The commute's rules: when each way is due, and which trains to catch from
//! the platform, timed by the owner's own walk.

use chrono::{DateTime, Duration, Utc};
use travel::commute::{Bound, StationWalk, StopOrders, WalkSource, catches, due};
use travel::tfl::{arrivals, routes, stop_order};

fn utc(s: &str) -> DateTime<Utc> {
    DateTime::parse_from_rfc3339(s).unwrap().with_timezone(&Utc)
}

fn fixture(name: &str) -> serde_json::Value {
    let text = std::fs::read_to_string(format!("tests/fixtures/tfl/{name}")).unwrap();
    serde_json::from_str(&text).unwrap()
}

fn walk(p80: f64) -> StationWalk {
    StationWalk {
        median_min: p80 - 2.0,
        p80_min: p80,
        n: 59,
        source: WalkSource::Health,
    }
}

#[test]
fn to_work_is_a_weekday_morning_and_home_the_afternoon_and_evening() {
    // The 7th is a Monday, the 5th a Saturday.
    assert!(due(Bound::Work, utc("2026-12-07T08:00:00Z")));
    assert!(!due(Bound::Work, utc("2026-12-07T04:30:00Z")));
    assert!(due(Bound::Work, utc("2026-12-07T14:30:00Z")));
    assert!(!due(Bound::Work, utc("2026-12-07T15:00:00Z")));
    assert!(!due(Bound::Work, utc("2026-12-05T08:00:00Z")));
    // Summer: 04:30 UTC is 05:30 in London.
    assert!(due(Bound::Work, utc("2026-06-08T04:30:00Z")));
    // Home: from two in the afternoon until midnight; never in the morning.
    assert!(due(Bound::Home, utc("2026-12-07T19:20:00Z")));
    assert!(due(Bound::Home, utc("2026-12-07T23:59:00Z")));
    assert!(!due(Bound::Home, utc("2026-12-07T08:00:00Z")));
    assert!(!due(Bound::Home, utc("2026-12-05T19:20:00Z")));
}

#[test]
fn each_route_catches_its_own_live_train_and_moves_to_the_office_by_it() {
    let r = routes(&fixture("from_station.json"));
    let a = arrivals(&fixture("arrivals.json"));
    let on_platform = utc("2026-12-07T14:46:00Z");
    let c = catches(&r, &a, &StopOrders::new(), on_platform, &walk(14.0));
    // Three planned trains (14:47, 14:49, 14:53), three live ones.
    let departs: Vec<String> = c
        .iter()
        .map(|c| c.departs.format("%H:%M:%S").to_string())
        .collect();
    assert_eq!(departs, ["14:47:26", "14:49:56", "14:52:56"]);
    let first = &c[0];
    assert!(first.live);
    assert_eq!(first.line, "Metropolitan");
    assert_eq!(first.towards.as_deref(), Some("Aldgate"));
    // At the office 26 s later than the timetable's 14:58.
    assert_eq!(first.arrives, utc("2026-12-07T14:58:26Z"));
    assert_eq!(first.leave_by, first.departs - Duration::minutes(14));
}

#[test]
fn a_train_that_ends_short_of_the_ride_is_not_the_routes() {
    // The planner's 14:47 Met to King's Cross, as if timetabled at 15:10.
    let mut r = routes(&fixture("from_station.json"));
    r.truncate(1);
    let shift = utc("2026-12-07T15:10:00Z") - r[0].first.departs;
    r[0].first.departs += shift;
    r[0].arrives += shift;
    let a = arrivals(&fixture("arrivals.json"));
    let on_platform = utc("2026-12-07T15:05:00Z");
    // Without the line's stop order, the nearest is the 15:09:55 to Baker Street.
    let blind = catches(&r, &a, &StopOrders::new(), on_platform, &walk(14.0));
    assert_eq!(blind[0].departs, utc("2026-12-07T15:09:55Z"));
    let orders = StopOrders::from([(
        ("metropolitan".into(), "outbound".into()),
        stop_order(&fixture("sequence_metropolitan.json")),
    )]);
    let c = catches(&r, &a, &orders, on_platform, &walk(14.0));
    assert_ne!(c[0].departs, utc("2026-12-07T15:09:55Z"));
    assert_eq!(
        c[0].towards.as_deref(),
        None,
        "the next has no end on the board"
    );
}

#[test]
fn with_no_service_the_next_days_trains_are_not_ones_to_catch() {
    // On Christmas Day TfL's planner answers with the 26th's.
    let r = routes(&fixture("from_station.json"));
    let day_before = utc("2026-12-06T14:46:00Z");
    let c = catches(&r, &[], &StopOrders::new(), day_before, &walk(14.0));
    assert_eq!(c, []);
}

#[test]
fn a_train_gone_before_the_platform_is_reached_is_not_offered() {
    let r = routes(&fixture("from_station.json"));
    let a = arrivals(&fixture("arrivals.json"));
    let c = catches(
        &r,
        &a,
        &StopOrders::new(),
        utc("2026-12-07T14:50:00Z"),
        &walk(14.0),
    );
    assert!(c.iter().all(|c| c.departs >= utc("2026-12-07T14:50:00Z")));
    assert!(!c.is_empty());
}

#[test]
fn without_a_live_board_the_timetable_stands() {
    let r = routes(&fixture("from_station.json"));
    let c = catches(
        &r,
        &[],
        &StopOrders::new(),
        utc("2026-12-07T14:46:00Z"),
        &walk(14.0),
    );
    assert_eq!(c.len(), 3);
    assert!(c.iter().all(|c| !c.live));
    assert_eq!(c[0].departs, utc("2026-12-07T14:47:00Z"));
}

mod under_way {
    use super::*;
    use health_api::v1::Doing;
    use travel::commute::{
        Before, Catch, HealthNow, Here, Phase, boarded, on_platform, phase, walk_left,
    };
    use travel::itinerary::Geo;
    use travel::position::{Position, Track};

    fn train(departs: &str, arrives: &str) -> Catch {
        Catch {
            line: "Metropolitan".into(),
            towards: None,
            leave_by: utc(departs) - Duration::minutes(11),
            departs: utc(departs),
            arrives: utc(arrives),
            changes: 0,
            live: false,
        }
    }

    fn before(phase: Phase, planned_at: &str) -> Before {
        Before {
            phase,
            planned_at: utc(planned_at),
            left_at: Some(utc("2026-12-07T18:40:00Z")),
            first: Some(train("2026-12-07T18:52:00Z", "2026-12-07T19:26:00Z")),
        }
    }

    const AWAY: Here = Here {
        fresh: true,
        at_start: false,
        at_end: false,
        to_station_m: Some(600.0),
        seen_at: None,
        at_station: None,
        riding: None,
        health: None,
    };

    #[test]
    fn at_the_start_in_its_hours_is_the_start_and_nothing_outside_them() {
        let here = Here {
            at_start: true,
            ..AWAY
        };
        let now = utc("2026-12-07T18:30:00Z");
        assert_eq!(phase(None, here, true, now), Some(Phase::Start));
        assert_eq!(phase(None, here, false, now), None);
    }

    #[test]
    fn leaving_after_a_plan_is_on_the_way_and_without_one_is_nothing() {
        let now = utc("2026-12-07T18:42:00Z");
        let b = before(Phase::Start, "2026-12-07T18:41:00Z");
        assert_eq!(phase(Some(&b), AWAY, true, now), Some(Phase::Way));
        assert_eq!(phase(None, AWAY, true, now), None);
        // A plan too old to go on from: the commute is over.
        let old = before(Phase::Way, "2026-12-07T18:20:00Z");
        assert_eq!(phase(Some(&old), AWAY, true, now), None);
    }

    #[test]
    fn a_silent_phone_has_not_left() {
        // At night it reports once an hour: for half of it, no fix is fresh.
        let silent = Here {
            fresh: false,
            to_station_m: None,
            ..AWAY
        };
        let now = utc("2026-12-07T18:42:00Z");
        let start = before(Phase::Start, "2026-12-07T18:41:00Z");
        assert_eq!(phase(Some(&start), silent, true, now), Some(Phase::Start));
        // With its hours over there is nothing to show, as when seen there.
        assert_eq!(phase(Some(&start), silent, false, now), None);
        // Health sees them walk, by fixes too vague to go by here: left.
        let walking = Here {
            health: told(
                Doing::Walking,
                "2026-12-07T18:38:00Z",
                "2026-12-07T18:41:00Z",
            ),
            ..silent
        };
        assert_eq!(phase(Some(&start), walking, true, now), Some(Phase::Way));
        // Silent once under way: still under way.
        let way = before(Phase::Way, "2026-12-07T18:41:00Z");
        assert_eq!(phase(Some(&way), silent, true, now), Some(Phase::Way));
    }

    #[test]
    fn at_the_station_the_owner_stays_until_they_ride_or_walk_off() {
        let there = Here {
            to_station_m: Some(120.0),
            at_station: Some(utc("2026-12-07T18:47:00Z")),
            ..AWAY
        };
        let way = before(Phase::Way, "2026-12-07T18:47:00Z");
        let now = utc("2026-12-07T18:48:00Z");
        assert_eq!(phase(Some(&way), there, true, now), Some(Phase::Station));
        let s = before(Phase::Station, "2026-12-07T18:48:00Z");
        let now = utc("2026-12-07T18:49:00Z");
        assert_eq!(phase(Some(&s), there, true, now), Some(Phase::Station));
        // Silent for long, underground: still there, as far as anyone knows.
        let silent = Here {
            fresh: false,
            to_station_m: None,
            ..AWAY
        };
        assert_eq!(phase(Some(&s), silent, true, now), Some(Phase::Station));
        // Walked off.
        assert_eq!(phase(Some(&s), AWAY, true, now), Some(Phase::Way));
        // Riding off, on whichever train and in whichever direction.
        let off = Here {
            riding: Some(utc("2026-12-07T18:48:10Z")),
            ..AWAY
        };
        assert_eq!(phase(Some(&s), off, true, now), Some(Phase::Aboard));
        // Riding, when the phone never said it was at the station, or even
        // on the way: it sent the whole walk at once.
        assert_eq!(phase(Some(&way), off, true, now), Some(Phase::Aboard));
        let start = before(Phase::Start, "2026-12-07T18:48:00Z");
        assert_eq!(phase(Some(&start), off, true, now), Some(Phase::Aboard));
        // A ride that no plan led up to is not the commute.
        assert_eq!(phase(None, off, true, now), None);
    }

    #[test]
    fn the_platform_is_two_minutes_from_reaching_the_station_then_at_once() {
        let w = walk(10.0);
        let there = Here {
            at_station: Some(utc("2026-12-07T18:47:00Z")),
            ..AWAY
        };
        let from =
            |phase, here: &Here, now: &str| on_platform(phase, here, &w, Some(1200.0), utc(now));
        let at = |now| from(Phase::Station, &there, now);
        assert_eq!(at("2026-12-07T18:47:30Z"), utc("2026-12-07T18:49:00Z"));
        // On the platform, the train pulling in is still the one to catch.
        assert_eq!(at("2026-12-07T18:49:00Z"), utc("2026-12-07T18:49:00Z"));
        assert_eq!(at("2026-12-07T18:52:00Z"), utc("2026-12-07T18:52:00Z"));
        // On the way, half the walk is left; at the start, all of it, and
        // five minutes to get out of the door.
        let now = "2026-12-07T18:40:00Z";
        assert_eq!(from(Phase::Way, &AWAY, now), utc("2026-12-07T18:45:00Z"));
        assert_eq!(from(Phase::Start, &AWAY, now), utc("2026-12-07T18:55:00Z"));
    }

    #[test]
    fn aboard_lasts_until_seen_at_the_end_or_a_while_after_the_arrival() {
        let a = before(Phase::Aboard, "2026-12-07T19:10:00Z");
        let silent = Here {
            fresh: false,
            to_station_m: None,
            ..AWAY
        };
        assert_eq!(
            phase(Some(&a), silent, false, utc("2026-12-07T19:11:00Z")),
            Some(Phase::Aboard)
        );
        let home = Here {
            at_end: true,
            ..AWAY
        };
        assert_eq!(
            phase(Some(&a), home, false, utc("2026-12-07T19:30:00Z")),
            None
        );
        let late = before(Phase::Aboard, "2026-12-07T19:40:00Z");
        assert_eq!(
            phase(Some(&late), silent, false, utc("2026-12-07T19:42:00Z")),
            None
        );
    }

    #[test]
    fn the_rest_of_the_walk_goes_by_the_distance_left() {
        let w = walk(10.0);
        assert_eq!(walk_left(&w, 500.0, 1000.0), Duration::minutes(5));
        // Never under a fifth, nor over a fifth more.
        assert_eq!(walk_left(&w, 10.0, 1000.0), Duration::minutes(2));
        assert_eq!(walk_left(&w, 5000.0, 1000.0), Duration::minutes(12));
    }

    fn told(doing: Doing, since: &str, until: &str) -> Option<HealthNow> {
        Some(HealthNow {
            doing,
            since: utc(since),
            until: utc(until),
        })
    }

    #[test]
    fn health_seeing_a_train_is_aboard_without_a_fix_at_the_station() {
        // On the way; health has the Metropolitan from 18:53, a minute old.
        let b = before(Phase::Way, "2026-12-07T18:54:00Z");
        let here = Here {
            health: told(Doing::Train, "2026-12-07T18:53:00Z", "2026-12-07T18:54:30Z"),
            ..AWAY
        };
        assert_eq!(
            phase(Some(&b), here, true, utc("2026-12-07T18:55:00Z")),
            Some(Phase::Aboard)
        );
        // The same, but health is ten minutes behind: not believed.
        let stale = Here {
            health: told(Doing::Train, "2026-12-07T18:43:00Z", "2026-12-07T18:45:00Z"),
            ..AWAY
        };
        assert_eq!(
            phase(Some(&b), stale, true, utc("2026-12-07T18:55:00Z")),
            Some(Phase::Way)
        );
    }

    #[test]
    fn health_seeing_the_walk_begun_ends_the_start_inside_its_radius() {
        let inside = Here {
            at_start: true,
            health: told(
                Doing::Walking,
                "2026-12-07T18:40:00Z",
                "2026-12-07T18:42:00Z",
            ),
            ..AWAY
        };
        let now = utc("2026-12-07T18:42:30Z");
        let b = before(Phase::Start, "2026-12-07T18:41:00Z");
        assert_eq!(phase(Some(&b), inside, true, now), Some(Phase::Way));
        // Only from a plan at the start: a walk about the office is no commute.
        assert_eq!(phase(None, inside, true, now), None);
    }

    /// Fixes up an invented meridian, the start at 0, the station at 700 m.
    fn seen(fixes: &[(f64, &str, f64)], there_since: Option<&str>) -> Here {
        let at = |metres: f64| Geo {
            lat: 51.0 + metres / 111_195.0,
            lon: 0.0,
        };
        let fix = |(m, taken, accuracy): &(f64, &str, f64)| Position {
            at: at(*m),
            taken: utc(taken),
            accuracy_m: Some(*accuracy),
        };
        let first = Track {
            last: fix(&fixes[0]),
            before: None,
        };
        let track = fixes[1..].iter().fold(first, |t, f| t.with(fix(f)));
        let since = there_since.map(utc);
        Here::seen(
            at(0.0),
            at(9000.0),
            Some(at(700.0)),
            since,
            Some(track),
            None,
        )
    }

    #[test]
    fn where_the_owner_is_seen_goes_by_the_last_sure_fix() {
        let start = seen(&[(20.0, "2026-12-07T18:40:00Z", 20.0)], None);
        assert!(start.at_start && !start.at_end && start.at_station.is_none());
        // Reached the station; a minute later still there, since then.
        let reached = seen(&[(650.0, "2026-12-07T18:47:00Z", 20.0)], None);
        assert_eq!(reached.at_station, Some(utc("2026-12-07T18:47:00Z")));
        let since = Some("2026-12-07T18:47:00Z");
        let there = seen(&[(690.0, "2026-12-07T18:49:00Z", 20.0)], since);
        assert_eq!(there.at_station, Some(utc("2026-12-07T18:47:00Z")));
        // Underground the phone guesses it is two kilometres on: no news.
        let sure = (690.0, "2026-12-07T18:49:00Z", 20.0);
        let guess = (2700.0, "2026-12-07T18:50:00Z", 1800.0);
        let below = seen(&[sure, guess], since);
        assert_eq!((below.at_station, below.riding), (there.at_station, None));
        assert_eq!(below.seen_at, there.seen_at);
    }

    #[test]
    fn a_ride_is_timed_by_the_last_fix_on_foot_or_by_how_far_it_has_come() {
        // On the platform at 18:51:30; 900 m down the line a minute later.
        let platform = (700.0, "2026-12-07T18:51:30Z", 20.0);
        let out = seen(&[platform, (1600.0, "2026-12-07T18:52:30Z", 20.0)], None);
        assert_eq!(out.riding, Some(utc("2026-12-07T18:51:30Z")));
        // Silent since home, ten minutes ago, and 3 km past the station: the
        // train left it 200 s before, not when the owner left home.
        let home = (0.0, "2026-12-07T18:42:30Z", 20.0);
        let far = seen(&[home, (3700.0, "2026-12-07T18:52:30Z", 20.0)], None);
        assert_eq!(far.riding, Some(utc("2026-12-07T18:49:10Z")));
    }

    #[test]
    fn a_ride_begins_when_health_says_else_by_the_fixes() {
        let riding = Here {
            riding: Some(utc("2026-12-07T18:51:40Z")),
            ..AWAY
        };
        let now = utc("2026-12-07T18:55:00Z");
        assert_eq!(AWAY.boarded_at(now), None);
        assert_eq!(riding.boarded_at(now), riding.riding);
        let told_too = Here {
            health: told(Doing::Train, "2026-12-07T18:52:00Z", "2026-12-07T18:54:00Z"),
            ..riding
        };
        assert_eq!(told_too.boarded_at(now), Some(utc("2026-12-07T18:52:00Z")));
        // Health far behind, or still seeing a walk, says nothing of it.
        for account in [
            told(Doing::Train, "2026-12-07T18:10:00Z", "2026-12-07T18:40:00Z"),
            told(
                Doing::Walking,
                "2026-12-07T18:42:00Z",
                "2026-12-07T18:54:00Z",
            ),
        ] {
            let here = Here {
                health: account,
                ..riding
            };
            assert_eq!(here.boarded_at(now), riding.riding);
        }
    }

    #[test]
    fn the_train_boarded_takes_as_long_as_the_plans_first_from_when_it_began() {
        let next = Catch {
            towards: Some("Uxbridge".into()),
            live: true,
            ..train("2026-12-07T18:59:00Z", "2026-12-07T19:32:00Z")
        };
        let later = train("2026-12-07T19:05:00Z", "2026-12-07T19:40:00Z");
        let on = boarded(&[next, later], utc("2026-12-07T18:52:00Z")).unwrap();
        assert_eq!(on.departs, utc("2026-12-07T18:52:00Z"));
        assert_eq!(on.arrives, utc("2026-12-07T19:25:00Z"));
        assert_eq!(on.line, "Metropolitan");
        // It was another train: where that one ends is not known.
        assert_eq!((on.towards, on.live), (None, false));
        assert_eq!(boarded(&[], utc("2026-12-07T18:52:00Z")), None);
    }
}

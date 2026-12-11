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
    assert!(!due(Bound::Work, utc("2026-12-07T14:30:00Z")));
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
        Before, Catch, HealthNow, Here, Phase, boarded, phase, ride_began, walk_left,
    };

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
        beyond_station: false,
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
    fn near_the_station_is_at_it_and_after_the_train_unseen_is_aboard() {
        let near = Here {
            to_station_m: Some(120.0),
            ..AWAY
        };
        let b = before(Phase::Way, "2026-12-07T18:47:00Z");
        assert_eq!(
            phase(Some(&b), near, true, utc("2026-12-07T18:48:00Z")),
            Some(Phase::Station)
        );
        // The train has gone and the phone is silent (underground): on it.
        let s = before(Phase::Station, "2026-12-07T18:52:00Z");
        let silent = Here {
            fresh: false,
            to_station_m: None,
            ..AWAY
        };
        assert_eq!(
            phase(Some(&s), silent, true, utc("2026-12-07T18:53:00Z")),
            Some(Phase::Aboard)
        );
        // Seen at the station after it left: missed it, still there.
        let seen = Here {
            seen_at: Some(utc("2026-12-07T18:53:00Z")),
            ..near
        };
        assert_eq!(
            phase(Some(&s), seen, true, utc("2026-12-07T18:53:30Z")),
            Some(Phase::Station)
        );
        // The last fix is the entrance before it left, still fresh: that says
        // nothing about after, so aboard.
        let entrance = Here {
            seen_at: Some(utc("2026-12-07T18:49:00Z")),
            ..near
        };
        assert_eq!(
            phase(Some(&s), entrance, true, utc("2026-12-07T18:53:00Z")),
            Some(Phase::Aboard)
        );
        // Silent before the train has gone: still at the station.
        let early = before(Phase::Station, "2026-12-07T18:49:00Z");
        assert_eq!(
            phase(Some(&early), silent, true, utc("2026-12-07T18:50:00Z")),
            Some(Phase::Station)
        );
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
    fn well_past_the_station_after_a_train_left_is_aboard() {
        let b = before(Phase::Way, "2026-12-07T18:54:00Z");
        let past = Here {
            beyond_station: true,
            ..AWAY
        };
        // After the 18:52: on it.
        assert_eq!(
            phase(Some(&b), past, true, utc("2026-12-07T18:55:00Z")),
            Some(Phase::Aboard)
        );
        // Before any train has left, past the station is a walk elsewhere.
        assert_eq!(
            phase(Some(&b), past, true, utc("2026-12-07T18:50:00Z")),
            Some(Phase::Way)
        );
    }

    #[test]
    fn at_the_station_then_well_past_it_is_aboard_a_train_sooner_than_planned() {
        // Planned for the 18:52, the owner ran for one before it.
        let b = before(Phase::Station, "2026-12-07T18:46:00Z");
        let past = Here {
            beyond_station: true,
            ..AWAY
        };
        let now = utc("2026-12-07T18:48:00Z");
        assert_eq!(phase(Some(&b), past, true, now), Some(Phase::Aboard));
        // None of the plan's trains has left: the ride began at the last
        // plan made at the station, to look up in the timetable.
        let planned = [train("2026-12-07T18:52:00Z", "2026-12-07T19:26:00Z")];
        assert_eq!(
            ride_began(None, Some(&b), &planned, now),
            Some(utc("2026-12-07T18:46:00Z"))
        );
        // Once the plan's train has left, it is that one.
        let later = utc("2026-12-07T18:53:00Z");
        assert_eq!(ride_began(None, Some(&b), &planned, later), None);
        // Health's account of the ride beats both.
        let seen = told(Doing::Train, "2026-12-07T18:47:00Z", "2026-12-07T18:48:00Z");
        assert_eq!(
            ride_began(seen.as_ref(), Some(&b), &planned, later),
            Some(utc("2026-12-07T18:47:00Z"))
        );
        // On the way, a plan says nothing of a ride.
        let way = before(Phase::Way, "2026-12-07T18:46:00Z");
        assert_eq!(ride_began(None, Some(&way), &planned, now), None);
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

    #[test]
    fn the_train_boarded_is_the_last_to_leave_by_the_ride_beginning() {
        let trains = [
            train("2026-12-07T18:52:00Z", "2026-12-07T19:26:00Z"),
            train("2026-12-07T18:55:00Z", "2026-12-07T19:31:00Z"),
            train("2026-12-07T18:59:00Z", "2026-12-07T19:33:00Z"),
        ];
        let on = |at: &str| boarded(&trains, utc(at)).map(|c| c.departs);
        assert_eq!(
            on("2026-12-07T18:55:30Z"),
            Some(utc("2026-12-07T18:55:00Z"))
        );
        // The ride's first fix a minute early still names its train.
        assert_eq!(
            on("2026-12-07T18:58:10Z"),
            Some(utc("2026-12-07T18:59:00Z"))
        );
        // Before any: the first.
        assert_eq!(
            on("2026-12-07T18:40:00Z"),
            Some(utc("2026-12-07T18:52:00Z"))
        );
    }

    #[test]
    fn the_train_ridden_is_the_one_leaving_nearest_when_the_ride_began() {
        // The recorded Finchley Road answer: 14:47, 14:49, 14:53.
        let r = routes(&fixture("from_station.json"));
        let c = travel::commute::ridden(&r, utc("2026-12-07T14:49:40Z")).unwrap();
        assert_eq!(c.departs, utc("2026-12-07T14:49:00Z"));
        assert_eq!(c.arrives, utc("2026-12-07T15:02:00Z"));
        assert_eq!(c.line, "Metropolitan");
    }
}

//! What the owner is told when a train they are taking changes, and when they
//! are not told again. Trains and times are invented.

use chrono::{DateTime, Utc};
use serde_json::json;
use travel::alerts::{Alert, Told, Watch, changes};
use travel::itinerary::{Leg, legs};
use travel::status::{Call, Status};

fn utc(s: &str) -> DateTime<Utc> {
    DateTime::parse_from_rfc3339(s).unwrap().with_timezone(&Utc)
}

fn leg() -> Leg {
    let one = json!([{
        "@type": "TrainReservation",
        "reservationNumber": "TESTAA",
        "reservationFor": {
            "@type": "TrainTrip",
            "trainNumber": "ICE 9999",
            "departureStation": {"@type": "TrainStation", "name": "Karlsruhe Hbf"},
            "arrivalStation": {"@type": "TrainStation", "name": "Paris Est"},
            "departureTime": {"@type": "QDateTime", "@value": "2030-03-10T12:08:00+01:00", "timezone": "Europe/Berlin"},
            "arrivalTime": {"@type": "QDateTime", "@value": "2030-03-10T14:51:00+01:00", "timezone": "Europe/Paris"}
        }
    }]);
    legs(&one.to_string(), travel::ids::SourceMessageId(1))
        .unwrap()
        .remove(0)
}

fn call(
    scheduled: &str,
    expected: Option<&str>,
    track: Option<&str>,
    booked_track: Option<&str>,
) -> Call {
    Call {
        scheduled: utc(scheduled),
        expected: expected.map(utc),
        track: track.map(str::to_string),
        scheduled_track: booked_track.map(str::to_string),
        cancelled: false,
    }
}

/// The ICE leaving `late` minutes late, from `track` (timetabled 2).
fn leaving(late: i64, track: &str) -> Status {
    let dep = utc("2030-03-10T11:08:00Z") + chrono::Duration::minutes(late);
    Status {
        source: "Transitous".into(),
        checked_at: utc("2030-03-10T10:00:00Z"),
        departure: Some(call(
            "2030-03-10T11:08:00Z",
            Some(&dep.to_rfc3339()),
            Some(track),
            Some("2"),
        )),
        arrival: Some(call(
            "2030-03-10T13:51:00Z",
            Some("2030-03-10T13:51:00Z"),
            None,
            None,
        )),
        cancelled: false,
        real_time: true,
    }
}

const BEFORE: &str = "2030-03-10T10:30:00Z";
const ON_BOARD: &str = "2030-03-10T12:00:00Z";

/// What is told of the ICE running as `status` says, with no change after it.
fn told(status: &Status, before: &Told, now: &str) -> (Vec<Alert>, Told) {
    let running = Leg {
        status: Some(status.clone()),
        ..leg()
    };
    changes(&running, None, before, utc(now))
}

#[test]
fn a_delay_is_told_once_and_again_only_when_it_has_moved_enough() {
    let (sent, before) = told(&leaving(7, "2"), &Told::default(), BEFORE);
    assert_eq!(sent.len(), 1);
    assert_eq!(sent[0].title, "ICE 9999 is 7 min late");
    // In the station's own time: 12:15 in Karlsruhe, not 11:15 UTC.
    assert_eq!(
        sent[0].body,
        "Leaves Karlsruhe Hbf at 12:15 instead of 12:08."
    );
    assert_eq!(before.late, 7);

    // Creeping a minute at a time: nothing.
    let (sent, before) = told(&leaving(9, "2"), &before, BEFORE);
    assert!(sent.is_empty());
    assert_eq!(before.late, 7, "what was told stays what was told");

    let (sent, before) = told(&leaving(12, "2"), &before, BEFORE);
    assert_eq!(sent[0].title, "ICE 9999 is 12 min late");

    // Made up: back on time is news too.
    let (sent, _) = told(&leaving(1, "2"), &before, BEFORE);
    assert_eq!(sent[0].title, "ICE 9999 is on time again");
}

#[test]
fn on_time_is_not_news() {
    let (sent, now) = told(&leaving(2, "2"), &Told::default(), BEFORE);
    assert!(sent.is_empty());
    assert_eq!(
        now,
        Told {
            track: Some("2".into()),
            ..Told::default()
        }
    );
}

#[test]
fn a_platform_change_is_told_once() {
    let (sent, before) = told(&leaving(0, "5"), &Told::default(), BEFORE);
    assert_eq!(sent.len(), 1);
    assert_eq!(sent[0].title, "ICE 9999: platform 5");
    assert_eq!(sent[0].body, "Leaves Karlsruhe Hbf from platform 5, not 2.");
    let (again, _) = told(&leaving(0, "5"), &before, BEFORE);
    assert!(again.is_empty());
}

#[test]
fn a_cancellation_is_told_loudly_and_once() {
    let mut gone = leaving(0, "2");
    gone.cancelled = true;
    let (sent, before) = told(&gone, &Told::default(), BEFORE);
    assert_eq!(sent[0].title, "ICE 9999 is cancelled");
    assert_eq!(sent[0].priority, 5);
    assert!(told(&gone, &before, BEFORE).0.is_empty());
}

/// The ICE on its way, in `late` minutes late.
fn arriving(late: i64) -> Status {
    let mut st = leaving(20, "2");
    let at = utc("2030-03-10T13:51:00Z") + chrono::Duration::minutes(late);
    let at = at.to_rfc3339();
    st.arrival = Some(call("2030-03-10T13:51:00Z", Some(&at), None, None));
    st
}

#[test]
fn once_it_has_left_the_arrival_is_watched_and_the_known_delay_is_not_told_again() {
    // Left 20 minutes late, arriving 20 late: already known.
    let before = Told {
        late: 20,
        track: Some("2".into()),
        ..Told::default()
    };
    let (sent, before) = told(&arriving(20), &before, ON_BOARD);
    assert!(sent.is_empty(), "{sent:?}");
    assert_eq!(before.watch, Watch::Arrival);
    assert_eq!(before.late, 20);

    // Losing more time on the way: told, as an arrival in Paris's time.
    let (sent, _) = told(&arriving(30), &before, ON_BOARD);
    assert_eq!(sent[0].title, "ICE 9999 is 30 min late");
    assert_eq!(
        sent[0].body,
        "Arrives at Paris Est at 15:21 instead of 14:51."
    );
}

#[test]
fn a_delay_first_heard_of_on_board_is_told() {
    // An operator's email on the way names only the new arrival.
    let mut st = arriving(25);
    st.departure = None;
    let (sent, _) = told(&st, &Told::default(), ON_BOARD);
    assert_eq!(sent[0].title, "ICE 9999 is 25 min late");
}

/// The change after a train: whether it is made, told once each way.
mod change {
    use travel::alerts::Fits;
    use travel::be_there::be_there;
    use travel::walks::Walk;

    use super::*;

    /// From Paris Est itself, at 15:10 there: nineteen minutes after the ICE.
    fn onward() -> Leg {
        let one = json!([{
            "@type": "TrainReservation",
            "reservationNumber": "TESTBB",
            "reservationFor": {
                "@type": "TrainTrip",
                "trainNumber": "TER 8888",
                "departureStation": {"@type": "TrainStation", "name": "Paris Est"},
                "arrivalStation": {"@type": "TrainStation", "name": "Reims"},
                "departureTime": {"@type": "QDateTime", "@value": "2030-03-10T15:10:00+01:00", "timezone": "Europe/Paris"},
                "arrivalTime": {"@type": "QDateTime", "@value": "2030-03-10T16:00:00+01:00", "timezone": "Europe/Paris"}
            }
        }]);
        let mut leg = legs(&one.to_string(), travel::ids::SourceMessageId(2))
            .unwrap()
            .remove(0);
        leg.be_there = be_there(&leg);
        leg
    }

    /// A Eurostar from Gare du Nord at 17:06, eleven minutes away on foot,
    /// which wants its passengers an hour before.
    fn eurostar() -> Leg {
        let mut leg = onward();
        leg.name = Some("Eurostar 7777".into());
        leg.provider = Some("Eurostar".into());
        leg.from.as_mut().unwrap().name = "Paris Gare du Nord".into();
        leg.starts.local = Some("2030-03-10T17:06".into());
        leg.starts.utc = Some(utc("2030-03-10T16:06:00Z"));
        leg.be_there = be_there(&leg);
        leg.walk = Some(Walk {
            from: "Paris Est".into(),
            minutes: 11,
            metres: 734,
            via: vec![],
            stairs: true,
            line: vec![],
        });
        leg
    }

    /// Each message as title and body, on board with the ICE `late` minutes
    /// late, and what is then known.
    fn on_board(late: i64, onward: &Leg, before: &Told) -> (Vec<(String, String)>, Told) {
        let running = Leg {
            status: Some(arriving(late)),
            ..leg()
        };
        let (sent, told) = changes(&running, Some(onward), before, utc(ON_BOARD));
        let words = sent.into_iter().map(|a| (a.title, a.body)).collect();
        (words, told)
    }

    /// On board, and told of nothing yet.
    fn nothing() -> Told {
        Told {
            watch: Watch::Arrival,
            ..Told::default()
        }
    }

    fn one(title: &str, body: &str) -> Vec<(String, String)> {
        vec![(title.into(), body.into())]
    }

    #[test]
    fn a_delay_says_whether_the_next_train_is_still_made() {
        let (sent, _) = on_board(12, &onward(), &nothing());
        let body = "Arrives at Paris Est at 15:03 instead of 14:51. \
                    You’ll still make TER 8888, with 7 min to spare.";
        assert_eq!(sent, one("ICE 9999 is 12 min late", body));
    }

    #[test]
    fn one_too_long_is_told_as_the_train_it_misses_once() {
        let (sent, told) = on_board(25, &onward(), &nothing());
        let body = "ICE 9999 is 25 min late, in at Paris Est at 15:16. TER 8888 leaves at 15:10.";
        assert_eq!(sent, one("You’ll probably miss TER 8888", body));
        assert_eq!((told.late, told.fits), (25, Fits::Missed));
        assert_eq!(on_board(27, &onward(), &told).0, []);
        // Later still: how late, and nothing more to say of the other.
        let body = "Arrives at Paris Est at 15:31 instead of 14:51.";
        let (sent, _) = on_board(40, &onward(), &told);
        assert_eq!(sent, one("ICE 9999 is 40 min late", body));
    }

    #[test]
    fn it_is_loud() {
        let running = Leg {
            status: Some(arriving(25)),
            ..leg()
        };
        let (sent, _) = changes(&running, Some(&onward()), &nothing(), utc(ON_BOARD));
        assert_eq!(sent[0].priority, 5);
    }

    #[test]
    fn made_again_is_told_once_it_is_so_by_some_minutes() {
        let (_, told) = on_board(25, &onward(), &nothing());
        // Two minutes to spare could go either way.
        assert_eq!(on_board(17, &onward(), &told).0.len(), 1, "less late");
        let (sent, told) = on_board(9, &onward(), &told);
        let body = "ICE 9999 is 9 min late, in at Paris Est at 15:00, with 10 min to spare.";
        assert_eq!(sent, one("You’ll make TER 8888 after all", body));
        assert_eq!((told.late, told.fits), (9, Fits::Made));
        assert_eq!(on_board(9, &onward(), &told).0, []);
        // On time in the end.
        let (_, missed) = on_board(25, &onward(), &nothing());
        let (sent, _) = on_board(0, &onward(), &missed);
        let body = "ICE 9999 is in at Paris Est at 14:51, with 19 min to spare.";
        assert_eq!(sent, one("You’ll make TER 8888 after all", body));
    }

    #[test]
    fn late_for_check_in_is_not_yet_missed() {
        // At Gare du Nord sixteen minutes after getting in: due 16:06.
        let (sent, told) = on_board(65, &eurostar(), &nothing());
        let body = "ICE 9999 is 1 h 05 late, in at Paris Est at 15:56. That is Paris Gare du Nord \
                    at about 16:12. Eurostar 7777 wants you there by 16:06, and leaves at 17:06.";
        assert_eq!(sent, one("You may miss Eurostar 7777", body));
        assert_eq!(told.fits, Fits::Short);
        // Another hour, and it will have left.
        let (sent, told) = on_board(125, &eurostar(), &told);
        assert_eq!(sent[0].0, "You’ll probably miss Eurostar 7777");
        assert_eq!(told.fits, Fits::Missed);
    }

    #[test]
    fn before_leaving_both_are_told_when_it_goes_and_what_it_misses() {
        let mut st = leaving(25, "2");
        st.arrival = arriving(25).arrival;
        let running = Leg {
            status: Some(st),
            ..leg()
        };
        let (sent, _) = changes(&running, Some(&onward()), &Told::default(), utc(BEFORE));
        let titles: Vec<_> = sent.iter().map(|a| a.title.as_str()).collect();
        assert_eq!(
            titles,
            ["You’ll probably miss TER 8888", "ICE 9999 is 25 min late"]
        );
        assert_eq!(
            sent[1].body,
            "Leaves Karlsruhe Hbf at 12:33 instead of 12:08."
        );
    }

    #[test]
    fn once_in_it_is_the_owners_to_see() {
        let running = Leg {
            status: Some(arriving(25)),
            ..leg()
        };
        let in_at = utc("2030-03-10T14:16:00Z");
        let (sent, _) = changes(&running, Some(&onward()), &nothing(), in_at);
        assert_eq!(sent.len(), 1);
        assert_eq!(sent[0].title, "ICE 9999 is 25 min late");
    }

    #[test]
    fn what_was_told_before_changes_were_still_reads() {
        let old = r#"{"watch":"Arrival","late":20,"track":null,"cancelled":false}"#;
        let told: Told = serde_json::from_str(old).unwrap();
        assert_eq!((told.late, told.fits), (20, Fits::Made));
    }
}

mod leave {
    use chrono::Duration;
    use travel::alerts::leave_now;
    use travel::be_there::be_there;
    use travel::leave::{FirstRide, Leave};

    use super::{leg, utc};

    /// Leave at 10:41Z for the 10:44Z tram, to be at the station by 11:08Z.
    fn plan(at: &str) -> Leave {
        Leave {
            at: utc(at),
            ride: Some(FirstRide {
                line: "Tram 2".into(),
                from: "Marktplatz".into(),
                at: utc(at) + Duration::minutes(3),
            }),
            arrives: None,
            then: Vec::new(),
            by_car: None,
            car_arrives: None,
            until: None,
            planned_at: utc("2030-03-10T09:00:00Z"),
            position_at: utc("2030-03-10T08:58:00Z"),
        }
    }

    #[test]
    fn said_from_two_minutes_before_in_the_stations_time() {
        let leg = leg();
        let by = be_there(&leg).unwrap();
        let p = plan("2030-03-10T10:41:00Z");
        assert_eq!(
            leave_now(&leg, &p, &by, None, utc("2030-03-10T10:38:00Z")),
            None
        );
        let (a, told) = leave_now(&leg, &p, &by, None, utc("2030-03-10T10:39:00Z")).unwrap();
        assert_eq!(told, Some(utc("2030-03-10T10:41:00Z")));
        assert_eq!(a.title, "Time to leave for ICE 9999");
        assert_eq!(
            a.body,
            "Tram 2 at 11:44 from Marktplatz, to be at Karlsruhe Hbf by 11:58."
        );
        // Once being there is due, it is too late to say.
        assert_eq!(
            leave_now(&leg, &p, &by, None, utc("2030-03-10T11:08:00Z")),
            None
        );
    }

    #[test]
    fn told_once_and_again_only_when_it_says_to_go_earlier() {
        let leg = leg();
        let by = be_there(&leg).unwrap();
        let told = Some(utc("2030-03-10T10:41:00Z"));
        let now = utc("2030-03-10T10:40:00Z");
        // The same plan, or a later leave time: nothing new.
        assert_eq!(
            leave_now(&leg, &plan("2030-03-10T10:41:00Z"), &by, told, now),
            None
        );
        assert_eq!(
            leave_now(&leg, &plan("2030-03-10T10:44:00Z"), &by, told, now),
            None
        );
        // Five minutes earlier than told: said again.
        assert!(leave_now(&leg, &plan("2030-03-10T10:36:00Z"), &by, told, now).is_some());
    }

    #[test]
    fn a_leave_time_that_moves_later_is_corrected_and_told_again_then() {
        let leg = leg();
        let by = be_there(&leg).unwrap();
        let told = Some(utc("2030-03-10T10:21:00Z"));
        let later = plan("2030-03-10T10:41:00Z");
        let (a, now_told) =
            leave_now(&leg, &later, &by, told, utc("2030-03-10T10:22:00Z")).unwrap();
        assert_eq!(a.title, "No rush: leave for ICE 9999 at 11:41");
        assert_eq!(
            a.body,
            "Tram 2 at 11:44 from Marktplatz, to be at Karlsruhe Hbf by 11:58."
        );
        assert_eq!(now_told, None);
        // Nothing standing: at the new time, "time to leave" again.
        assert_eq!(
            leave_now(&leg, &later, &by, None, utc("2030-03-10T10:30:00Z")),
            None
        );
        let (again, _) = leave_now(&leg, &later, &by, None, utc("2030-03-10T10:39:00Z")).unwrap();
        assert_eq!(again.title, "Time to leave for ICE 9999");
    }

    #[test]
    fn on_foot_says_so() {
        let leg = leg();
        let by = be_there(&leg).unwrap();
        let p = Leave {
            ride: None,
            ..plan("2030-03-10T10:41:00Z")
        };
        let (a, _) = leave_now(&leg, &p, &by, None, utc("2030-03-10T10:40:00Z")).unwrap();
        assert_eq!(a.body, "On foot, to be at Karlsruhe Hbf by 11:58.");
    }
}

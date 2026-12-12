//! What the owner is told when a train they are taking changes, and when they
//! are not told again. Trains and times are invented.

use chrono::{DateTime, Utc};
use serde_json::json;
use travel::alerts::{Told, Watch, changes};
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

#[test]
fn a_delay_is_told_once_and_again_only_when_it_has_moved_enough() {
    let (sent, told) = changes(&leg(), &leaving(7, "2"), &Told::default(), utc(BEFORE));
    assert_eq!(sent.len(), 1);
    assert_eq!(sent[0].title, "ICE 9999 is 7 min late");
    // In the station's own time: 12:15 in Karlsruhe, not 11:15 UTC.
    assert_eq!(
        sent[0].body,
        "Leaves Karlsruhe Hbf at 12:15 instead of 12:08."
    );
    assert_eq!(told.late, 7);

    // Creeping a minute at a time: nothing.
    let (sent, told) = changes(&leg(), &leaving(9, "2"), &told, utc(BEFORE));
    assert!(sent.is_empty());
    assert_eq!(told.late, 7, "what was told stays what was told");

    let (sent, told) = changes(&leg(), &leaving(12, "2"), &told, utc(BEFORE));
    assert_eq!(sent[0].title, "ICE 9999 is 12 min late");

    // Made up: back on time is news too.
    let (sent, _) = changes(&leg(), &leaving(1, "2"), &told, utc(BEFORE));
    assert_eq!(sent[0].title, "ICE 9999 is on time again");
}

#[test]
fn on_time_is_not_news() {
    let (sent, told) = changes(&leg(), &leaving(2, "2"), &Told::default(), utc(BEFORE));
    assert!(sent.is_empty());
    assert_eq!(
        told,
        Told {
            track: Some("2".into()),
            ..Told::default()
        }
    );
}

#[test]
fn a_platform_change_is_told_once() {
    let (sent, told) = changes(&leg(), &leaving(0, "5"), &Told::default(), utc(BEFORE));
    assert_eq!(sent.len(), 1);
    assert_eq!(sent[0].title, "ICE 9999: platform 5");
    assert_eq!(sent[0].body, "Leaves Karlsruhe Hbf from platform 5, not 2.");
    let (again, _) = changes(&leg(), &leaving(0, "5"), &told, utc(BEFORE));
    assert!(again.is_empty());
}

#[test]
fn a_cancellation_is_told_loudly_and_once() {
    let mut gone = leaving(0, "2");
    gone.cancelled = true;
    let (sent, told) = changes(&leg(), &gone, &Told::default(), utc(BEFORE));
    assert_eq!(sent[0].title, "ICE 9999 is cancelled");
    assert_eq!(sent[0].priority, 5);
    assert!(changes(&leg(), &gone, &told, utc(BEFORE)).0.is_empty());
}

#[test]
fn once_it_has_left_the_arrival_is_watched_and_the_known_delay_is_not_told_again() {
    // Left 20 minutes late, arriving 20 late: already known.
    let mut st = leaving(20, "2");
    st.arrival = Some(call(
        "2030-03-10T13:51:00Z",
        Some("2030-03-10T14:11:00Z"),
        None,
        None,
    ));
    let told = Told {
        late: 20,
        track: Some("2".into()),
        ..Told::default()
    };
    let on_board = utc("2030-03-10T12:00:00Z");
    let (sent, told) = changes(&leg(), &st, &told, on_board);
    assert!(sent.is_empty(), "{sent:?}");
    assert_eq!(told.watch, Watch::Arrival);
    assert_eq!(told.late, 20);

    // Losing more time on the way: told, as an arrival in Paris's time.
    st.arrival = Some(call(
        "2030-03-10T13:51:00Z",
        Some("2030-03-10T14:21:00Z"),
        None,
        None,
    ));
    let (sent, _) = changes(&leg(), &st, &told, on_board);
    assert_eq!(sent[0].title, "ICE 9999 is 30 min late");
    assert_eq!(
        sent[0].body,
        "Arrives at Paris Est at 15:21 instead of 14:51."
    );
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

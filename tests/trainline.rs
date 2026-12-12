//! Trainline's delay emails: the journey as booked and as it now runs, and
//! nothing that names the booking. The HTML keeps the real email's order of
//! values; the stations, times and days are invented.

use chrono::{TimeZone, Utc};
use serde_json::json;
use travel::itinerary::{Leg, legs_issued, merge};
use travel::trainline::{applies, read_delay};

/// The HTML, in the real email's order: the journey's day, then each end's
/// booked time and station, and its new time when it moved.
fn email(day: &str, dep: (&str, Option<&str>), arr: (&str, Option<&str>)) -> String {
    let moved = |t: Option<&str>| {
        t.map(|t| format!("<tr><td>{t}</td></tr>"))
            .unwrap_or_default()
    };
    format!(
        "<html><body><table><tr><td>Sorry, your train is delayed</td></tr>\
         <tr><td>Your train to Testville Hbf will now depart at 16:15</td></tr>\
         <tr><td>View in app</td></tr><tr><td>Your journey on {day}</td></tr>\
         <tr><td>Outward</td></tr><tr><td>{}&emsp;Paris Gare de l’Est</td></tr>{}\
         <tr><td>{}&emsp;Testville Hbf</td></tr>{}<tr><td>--&gt;</td></tr>\
         <tr><td>Privacy Policy</td></tr></table></body></html>",
        dep.0,
        moved(dep.1),
        arr.0,
        moved(arr.1)
    )
}

/// A booked TGV from Paris Est to Testville, as the ticket PDF writes it.
fn tgv(reference: &str, day: &str, dep: &str) -> String {
    json!([{
        "@type": "TrainReservation",
        "reservationNumber": reference,
        "reservationFor": {
            "@type": "TrainTrip",
            "trainNumber": "TGV INOUI 9999",
            "departureStation": {"@type": "TrainStation", "name": "PARIS EST"},
            "arrivalStation": {"@type": "TrainStation", "name": "TESTVILLE HBF"},
            "departureTime": {"@type": "QDateTime", "@value": format!("{day}T{dep}:00+01:00"), "timezone": "Europe/Paris"},
            "arrivalTime": {"@type": "QDateTime", "@value": format!("{day}T18:34:00+01:00"), "timezone": "Europe/Berlin"}
        }
    }])
    .to_string()
}

fn with_notes(bookings: &[String], notes: &[(String, u32)]) -> Vec<Leg> {
    let booked_at = Utc.with_ymd_and_hms(2030, 2, 1, 9, 0, 0).unwrap();
    let mut all = Vec::new();
    for (n, b) in bookings.iter().enumerate() {
        all.extend(legs_issued(b, travel::ids::SourceMessageId(n as u64 + 1), booked_at).unwrap());
    }
    for (n, (html, hour)) in notes.iter().enumerate() {
        let found = read_delay(html).expect("the note reads");
        let at = Utc.with_ymd_and_hms(2030, 3, 7, *hour, 0, 0).unwrap();
        all.extend(
            legs_issued(
                &json!([found]).to_string(),
                travel::ids::SourceMessageId(90 + n as u64),
                at,
            )
            .unwrap(),
        );
    }
    merge(all)
}

#[test]
fn only_trainlines_delay_mail_is_read() {
    assert!(applies(
        "Trainline <no-reply@comms.trainline.com>",
        "Your train is delayed ⚠️"
    ));
    assert!(!applies(
        "Trainline <auto-confirm@info.thetrainline.com>",
        "Your train is delayed ⚠️"
    ));
    assert!(!applies(
        "Trainline <no-reply@comms.trainline.com>",
        "Get ready for Testville Hbf"
    ));
}

#[test]
fn the_delay_goes_to_the_train_booked_then_and_there() {
    let note = email(
        "07/03/2030",
        ("15:55", Some("16:40")),
        ("18:34", Some("19:34")),
    );
    let all = with_notes(&[tgv("TESTAA", "2030-03-07", "15:55")], &[(note, 14)]);
    assert_eq!(all.len(), 1, "a note is no trip of its own: {all:#?}");
    let st = all[0].status.as_ref().expect("a status");
    assert_eq!(st.source, "Trainline email");
    // 16:40 in Paris, 19:34 in the arrival's own zone.
    let dep = st.departure.as_ref().unwrap();
    assert_eq!(
        dep.scheduled,
        Utc.with_ymd_and_hms(2030, 3, 7, 14, 55, 0).unwrap()
    );
    assert_eq!(
        dep.expected,
        Some(Utc.with_ymd_and_hms(2030, 3, 7, 15, 40, 0).unwrap())
    );
    let arr = st.arrival.as_ref().unwrap();
    assert_eq!(
        arr.expected,
        Some(Utc.with_ymd_and_hms(2030, 3, 7, 18, 34, 0).unwrap())
    );
}

#[test]
fn the_newer_note_wins() {
    let first = email(
        "07/03/2030",
        ("15:55", Some("16:40")),
        ("18:34", Some("19:34")),
    );
    let second = email(
        "07/03/2030",
        ("15:55", Some("16:15")),
        ("18:34", Some("19:09")),
    );
    let all = with_notes(
        &[tgv("TESTAA", "2030-03-07", "15:55")],
        &[(first, 14), (second, 15)],
    );
    let dep = all[0].status.as_ref().unwrap().departure.clone().unwrap();
    assert_eq!(
        dep.expected,
        Some(Utc.with_ymd_and_hms(2030, 3, 7, 15, 15, 0).unwrap())
    );
}

#[test]
fn a_note_for_another_train_or_day_goes_nowhere() {
    let note = email("07/03/2030", ("15:55", Some("16:40")), ("18:34", None));
    // Another day; another booked time.
    for booking in [
        tgv("TESTAA", "2030-03-08", "15:55"),
        tgv("TESTAA", "2030-03-07", "16:10"),
    ] {
        let all = with_notes(&[booking], &[(note.clone(), 14)]);
        assert!(all[0].status.is_none(), "{all:#?}");
    }
}

#[test]
fn a_note_with_nothing_moved_or_another_shape_gives_nothing() {
    assert!(read_delay(&email("07/03/2030", ("15:55", None), ("18:34", None))).is_none());
    assert!(
        read_delay("<p>Votre train pour Testville Hbf partira finalement à 16:40</p>").is_none()
    );
}

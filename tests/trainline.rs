//! Trainline's delay emails: a destination and a new time, and nothing that
//! names the booking. The message keeps the real email's wording; the
//! stations, times and days are invented.

use chrono::{TimeZone, Utc};
use serde_json::json;
use travel::itinerary::{Leg, legs_issued, merge};
use travel::trainline::{applies, read_delay};

/// The body, as Trainline's email has it.
fn email(to: &str, at: &str) -> String {
    format!(
        "<html><body><table><tr><td>Votre train a du retard</td></tr><tr><td>\
         Votre train pour {to} partira finalement à {at}<br>Mais pas de panique : \
         consultez dans notre app les infos de votre trajet en temps réel</td></tr>\
         </table></body></html>"
    )
}

/// A booked TGV, Paris Est 15:55 Paris time to Karlsruhe, on `day`.
fn tgv(reference: &str, day: &str, dep: &str) -> String {
    json!([{
        "@type": "TrainReservation",
        "reservationNumber": reference,
        "reservationFor": {
            "@type": "TrainTrip",
            "trainNumber": "TGV INOUI 9999",
            "departureStation": {"@type": "TrainStation", "name": "PARIS EST"},
            "arrivalStation": {"@type": "TrainStation", "name": "KARLSRUHE HBF"},
            "departureTime": {"@type": "QDateTime", "@value": format!("{day}T{dep}:00+01:00"), "timezone": "Europe/Paris"}
        }
    }])
    .to_string()
}

fn with_note(bookings: &[String], note: &str) -> Vec<Leg> {
    let booked_at = Utc.with_ymd_and_hms(2030, 2, 1, 9, 0, 0).unwrap();
    let mut all = Vec::new();
    for (n, b) in bookings.iter().enumerate() {
        all.extend(legs_issued(b, n as u64 + 1, booked_at).unwrap());
    }
    let received = Utc.with_ymd_and_hms(2030, 3, 7, 14, 30, 0).unwrap();
    let found = read_delay(note, received).expect("the note reads");
    all.extend(legs_issued(&json!([found]).to_string(), 99, received).unwrap());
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
        "Your next trip"
    ));
}

#[test]
fn the_delay_goes_to_the_train_to_that_place_that_day() {
    let all = with_note(
        &[tgv("TESTAA", "2030-03-07", "15:55")],
        &email("Karlsruhe Hbf", "16:40"),
    );
    assert_eq!(all.len(), 1, "a note is no trip of its own: {all:#?}");
    let st = all[0].status.as_ref().expect("a status");
    assert_eq!(st.source, "Trainline email");
    let dep = st.departure.as_ref().unwrap();
    assert_eq!(
        dep.scheduled,
        Utc.with_ymd_and_hms(2030, 3, 7, 14, 55, 0).unwrap()
    );
    // 16:40 in the train's own zone.
    assert_eq!(
        dep.expected,
        Some(Utc.with_ymd_and_hms(2030, 3, 7, 15, 40, 0).unwrap())
    );
}

#[test]
fn a_note_that_fits_no_train_or_two_goes_nowhere() {
    // Another day.
    let other_day = with_note(
        &[tgv("TESTAA", "2030-03-08", "15:55")],
        &email("Karlsruhe Hbf", "16:40"),
    );
    assert!(other_day[0].status.is_none());
    // Another destination.
    let elsewhere = with_note(
        &[tgv("TESTAA", "2030-03-07", "15:55")],
        &email("Strasbourg", "16:40"),
    );
    assert!(elsewhere[0].status.is_none());
    // A "delay" to before the booked time is no delay of this train.
    let earlier = with_note(
        &[tgv("TESTAA", "2030-03-07", "15:55")],
        &email("Karlsruhe Hbf", "15:10"),
    );
    assert!(earlier[0].status.is_none());
    // Two trains it could be: neither.
    let two = with_note(
        &[
            tgv("TESTAA", "2030-03-07", "15:55"),
            tgv("TESTBB", "2030-03-07", "16:10"),
        ],
        &email("Karlsruhe Hbf", "16:40"),
    );
    assert!(two.iter().all(|l| l.status.is_none()), "{two:#?}");
}

#[test]
fn another_wording_gives_nothing() {
    let received = Utc.with_ymd_and_hms(2030, 3, 7, 14, 30, 0).unwrap();
    assert!(
        read_delay(
            "<p>Your train to Karlsruhe Hbf will now leave at 16:40</p>",
            received
        )
        .is_none()
    );
    assert!(read_delay(&email("Karlsruhe Hbf", "bientôt"), received).is_none());
}

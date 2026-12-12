//! Booking.com's confirmations. The HTML keeps the real emails' order of
//! labelled values, in both layouts seen; hotels, numbers and days are
//! invented.

use travel::booking::{applies, read};
use travel::itinerary::{Kind, legs};

const SUBJECT: &str = "🛄 Thanks! Your booking is confirmed at Hotel Testa";

fn email(newer: bool, checkin: &str, checkout: &str) -> String {
    let address = "1 Test Street, 1234 AB Testville, Netherlands";
    let place = if newer {
        format!(
            "<td>You booked for</td><td>1 adult</td><td>Location</td><td>{address}</td><td>Phone</td>"
        )
    } else {
        format!("<td>9.0</td><td>Hotel Testa</td><td>{address}</td><td>Phone:</td>")
    };
    format!(
        "<html><body><table><tr><td>Confirmation:</td><td>1234567890</td><td>PIN:</td><td>0000</td>\
         <td>Hotel Testa</td><td>is expecting you on</td><td>Sat 7 Mar</td>{place}\
         <td>Check-in</td><td>Thursday, 7 March 2030</td><td>{checkin}</td>\
         <td>Check-out</td><td>Saturday, 9 March 2030</td><td>{checkout}</td>\
         </tr></table></body></html>"
    )
}

fn stay(html: &str) -> travel::itinerary::Leg {
    let found = read(SUBJECT, html).expect("reads");
    legs(
        &serde_json::to_string(&[found]).unwrap(),
        travel::ids::SourceMessageId(1),
    )
    .unwrap()
    .remove(0)
}

#[test]
fn only_booking_coms_confirmations_are_read() {
    assert!(applies("noreply@booking.com", SUBJECT));
    assert!(!applies(
        "Booking.com <noreply@booking.com>",
        "Rate Hotel Testa"
    ));
    assert!(!applies("Someone <a@hotel.example>", SUBJECT));
}

#[test]
fn a_stay_is_the_hotel_its_place_and_its_days_in_either_layout() {
    for newer in [true, false] {
        let l = stay(&email(newer, "(15:00-00:00)", "(12:00)"));
        assert_eq!(l.kind, Kind::Lodging);
        assert_eq!(l.reference.as_deref(), Some("1234567890"));
        assert_eq!(l.name.as_deref(), Some("Hotel Testa"));
        assert_eq!(
            l.to.as_ref().and_then(|p| p.country.as_deref()),
            Some("Netherlands"),
            "newer: {newer}"
        );
        assert_eq!(l.starts.local.as_deref(), Some("2030-03-07T15:00"));
        assert_eq!(l.ends.local.as_deref(), Some("2030-03-09T12:00"));
        assert_eq!(
            l.starts.zone, None,
            "the email names no zone, so none is invented"
        );
    }
}

#[test]
fn check_in_is_the_windows_start_and_check_out_its_end() {
    let cases = [
        ("(from 15:00)", "(until 11:00)", "15:00", "11:00"),
        ("(15:00 - 00:00)", "(12:00 - 12:00)", "15:00", "12:00"),
        ("(3:00 PM-12:00 AM)", "(12:00 PM)", "15:00", "12:00"),
        ("(14:30 - 22:00)", "(07:00 - 11:00)", "14:30", "11:00"),
    ];
    for (cin, cout, start, end) in cases {
        let l = stay(&email(true, cin, cout));
        assert_eq!(
            l.starts.local.as_deref().map(|s| &s[11..]),
            Some(start),
            "{cin}"
        );
        assert_eq!(
            l.ends.local.as_deref().map(|s| &s[11..]),
            Some(end),
            "{cout}"
        );
    }
    // Only an end for check-in: the day alone.
    assert_eq!(
        stay(&email(true, "(until 23:00)", "(12:00)"))
            .starts
            .local
            .as_deref(),
        Some("2030-03-07")
    );
}

#[test]
fn a_value_that_does_not_read_gives_nothing() {
    assert!(read(SUBJECT, &email(true, "(soon)", "(12:00)")).is_none());
    assert!(
        read(
            SUBJECT,
            &email(true, "(15:00)", "(12:00)").replace("1234567890", "pending")
        )
        .is_none()
    );
    assert!(read("Your stay", &email(true, "(15:00)", "(12:00)")).is_none());
}

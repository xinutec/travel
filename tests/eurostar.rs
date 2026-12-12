//! Eurostar's confirmation emails, read where kitinerary reads nothing. The
//! fixture keeps the real emails' order of values; its contents are invented.

use chrono::{TimeZone, Utc};
use travel::eurostar::{applies, read};
use travel::itinerary::{legs, legs_issued, merge};

const RETURN: &str = include_str!("fixtures/eurostar_return.html");

fn as_legs(html: &str) -> Vec<travel::itinerary::Leg> {
    let found = read(html).expect("read");
    legs(
        &serde_json::to_string(&found).unwrap(),
        travel::ids::SourceMessageId(1),
    )
    .unwrap()
}

#[test]
fn a_return_booking_is_two_legs_with_their_zones_seats_and_class() {
    let l = as_legs(RETURN);
    assert_eq!(l.len(), 2);

    assert_eq!(l[0].reference.as_deref(), Some("TESTZZ"));
    assert_eq!(l[0].provider.as_deref(), Some("Eurostar"));
    assert_eq!(l[0].from.as_ref().unwrap().name, "London St Pancras Int'l");
    assert_eq!(l[0].to.as_ref().unwrap().name, "Brussels-Midi");
    assert_eq!(l[0].starts.local.as_deref(), Some("2030-03-07T08:01"));
    assert_eq!(l[0].starts.zone.as_deref(), Some("Europe/London"));
    assert_eq!(l[0].ends.local.as_deref(), Some("2030-03-07T11:05"));
    assert_eq!(l[0].ends.zone.as_deref(), Some("Europe/Brussels"));
    assert_eq!(l[0].seat.as_deref(), Some("Coach 3, seat 41"));
    assert_eq!(l[0].ticket.as_deref(), Some("Eurostar Standard"));

    assert_eq!(l[1].starts.local.as_deref(), Some("2030-03-10T18:52"));
    assert_eq!(l[1].seat.as_deref(), Some("Coach 11, seat 22"));
    assert_eq!(l[1].ticket.as_deref(), Some("Eurostar Plus"));
}

#[test]
fn a_value_that_does_not_read_gives_nothing_rather_than_a_guess() {
    assert!(read(&RETURN.replace("Sunday, 10 March 2030", "Sunday, 10 Marhc 2030")).is_none());
    assert!(read(&RETURN.replace("18:52", "6:52pm")).is_none());
    assert!(read(&RETURN.replace("Coach 11 - Seat 22", "Seat to be assigned")).is_none());
    assert!(read("<p>Your journey is coming up</p>").is_none());
}

#[test]
fn a_station_it_does_not_know_keeps_its_wall_time_without_a_zone() {
    let l = as_legs(&RETURN.replace(
        "Brussels-Midi</td><td>London",
        "Somewhere Else</td><td>London",
    ));
    assert_eq!(l[1].from.as_ref().unwrap().name, "Somewhere Else");
    assert_eq!(l[1].starts.local.as_deref(), Some("2030-03-10T18:52"));
    assert_eq!(l[1].starts.zone, None);
}

#[test]
fn only_eurostars_bookings_trip_advice_and_delays_are_read() {
    assert!(applies(
        "Eurostar <noreply@eurostar.com>",
        "Booking confirmation | Thursday, 7 March 2030 - Reference: TESTZZ"
    ));
    assert!(applies(
        "Eurostar <noreply@eurostar.com>",
        "Your exchange confirmation | Sunday, 10 March 2030 - Reference: TESTZZ"
    ));
    assert!(applies(
        "Eurostar <noreply@eurostar.com>",
        "Essential info for your trip to Paris Gare du Nord on 7 March 2030 – ref TESTZZ"
    ));
    assert!(applies(
        "Eurostar <noreply@eurostar.com>",
        "Your train to London St Pancras International on 07/03/2030 is delayed (ref TESTZZ)"
    ));
    assert!(!applies(
        "Eurostar <noreply@eurostar.com>",
        "Your journey is coming up"
    ));
    assert!(!applies("Someone <a@rail.example>", "Booking confirmation"));
}

#[test]
fn an_exchange_replaces_the_trip_it_was_exchanged_from() {
    // The same booking, first for 7 March, then exchanged to 21 March: the
    // first trip must not stay on the itinerary.
    let booked = serde_json::to_string(&read(RETURN).unwrap()).unwrap();
    let exchanged = serde_json::to_string(
        &read(
            &RETURN
                .replace("Thursday, 7 March 2030", "Thursday, 21 March 2030")
                .replace("Sunday, 10 March 2030", "Sunday, 24 March 2030"),
        )
        .unwrap(),
    )
    .unwrap();
    let all = merge(
        legs_issued(
            &booked,
            travel::ids::SourceMessageId(1),
            Utc.with_ymd_and_hms(2030, 1, 1, 9, 0, 0).unwrap(),
        )
        .unwrap()
        .into_iter()
        .chain(
            legs_issued(
                &exchanged,
                travel::ids::SourceMessageId(2),
                Utc.with_ymd_and_hms(2030, 2, 1, 9, 0, 0).unwrap(),
            )
            .unwrap(),
        )
        .collect(),
    );
    let days: Vec<_> = all
        .iter()
        .map(|l| l.starts.local.clone().unwrap()[..10].to_string())
        .collect();
    assert_eq!(days, ["2030-03-21", "2030-03-24"]);
}

/// An "Essential info" email, shaped as Eurostar's are; contents invented.
fn essential(to: &str, date: &str, from: &str, time: &str) -> (String, String) {
    (
        format!("Essential info for your trip to {to} on {date} – ref TESTDT"),
        format!(
            "<html><body><table><tr><td>It’s almost time for your trip to</td></tr>\
             <tr><td>{to}</td></tr><tr><td>Please arrive at {from} at the recommended arrival \
             time indicated below.</td></tr><tr><td>Arrive at Eurostar departures at:</td></tr>\
             <tr><td>{time}</td></tr><tr><td>Local time</td></tr></table></body></html>"
        ),
    )
}

#[test]
fn the_operators_own_advice_lands_on_the_leg_it_is_for_even_on_a_day_trip() {
    use travel::eurostar::read_message;
    // A day trip: both legs under one reference, on one day.
    let day_trip = RETURN
        .replace("TESTZZ", "TESTDT")
        .replace("Sunday, 10 March 2030", "Thursday, 7 March 2030")
        .replace("18:52", "19:12")
        .replace("19:57", "20:30");
    let booking = serde_json::to_string(&read(&day_trip).unwrap()).unwrap();
    let t = |h| Utc.with_ymd_and_hms(2030, 3, 1, h, 0, 0).unwrap();
    let mut all = legs_issued(&booking, travel::ids::SourceMessageId(1), t(9)).unwrap();
    for (n, (to, from, time)) in [
        ("Brussels-Midi", "London St Pancras Int'l", "06:46"),
        ("London St Pancras Int'l", "Brussels-Midi", "18:27"),
    ]
    .into_iter()
    .enumerate()
    {
        let (subject, html) = essential(to, "7 March 2030", from, time);
        let advice = serde_json::to_string(&read_message(&subject, &html).unwrap()).unwrap();
        all.extend(
            legs_issued(&advice, travel::ids::SourceMessageId(10 + n as u64), t(10)).unwrap(),
        );
    }
    let merged = merge(all);
    assert_eq!(merged.len(), 2, "advice is no trip of its own: {merged:#?}");
    assert_eq!(
        merged[0].arrive_by.local.as_deref(),
        Some("2030-03-07T06:46")
    );
    assert_eq!(merged[0].arrive_by.zone.as_deref(), Some("Europe/London"));
    assert_eq!(
        merged[1].arrive_by.local.as_deref(),
        Some("2030-03-07T18:27")
    );
    assert_eq!(merged[1].arrive_by.zone.as_deref(), Some("Europe/Brussels"));
}

#[test]
fn the_newer_of_two_advices_for_one_trip_wins() {
    use travel::eurostar::read_message;
    let booking = serde_json::to_string(&read(RETURN).unwrap()).unwrap();
    let t = |h| Utc.with_ymd_and_hms(2030, 3, 1, h, 0, 0).unwrap();
    let mut all = legs_issued(&booking, travel::ids::SourceMessageId(1), t(8)).unwrap();
    for (n, (time, at)) in [("06:46", 9), ("06:51", 11)].into_iter().enumerate() {
        let (s, h) = essential(
            "Brussels-Midi",
            "7 March 2030",
            "London St Pancras Int'l",
            time,
        );
        let s = s.replace("TESTDT", "TESTZZ");
        let a = serde_json::to_string(&read_message(&s, &h).unwrap()).unwrap();
        all.extend(legs_issued(&a, travel::ids::SourceMessageId(20 + n as u64), t(at)).unwrap());
    }
    let merged = merge(all);
    assert_eq!(
        merged[0].arrive_by.local.as_deref(),
        Some("2030-03-07T06:51")
    );
}

#[test]
fn advice_with_no_booking_to_attach_to_shows_nothing() {
    use travel::eurostar::read_message;
    let (s, h) = essential(
        "Brussels-Midi",
        "7 March 2030",
        "London St Pancras Int'l",
        "06:46",
    );
    let a = serde_json::to_string(&read_message(&s, &h).unwrap()).unwrap();
    assert!(merge(legs(&a, travel::ids::SourceMessageId(1)).unwrap()).is_empty());
}

#[test]
fn eurostar_stations_are_placed_so_the_phone_can_tell_you_are_there() {
    let l = as_legs(RETURN);
    let geo = l[0]
        .from
        .as_ref()
        .unwrap()
        .geo
        .expect("St Pancras is placed");
    assert!(
        (geo.lat - 51.53).abs() < 0.01 && (geo.lon + 0.125).abs() < 0.01,
        "{geo:?}"
    );
    assert!(
        l[0].to.as_ref().unwrap().geo.is_some(),
        "Brussels-Midi is placed"
    );
}

/// A delay email, shaped as Eurostar's are: sentences between `<br>`s in
/// one block. Contents invented.
fn delay(leaves: &str, arrives: Option<&str>) -> (String, String) {
    let leave = if leaves.is_empty() {
        String::new()
    } else {
        format!("leave London St Pancras International around {leaves}")
    };
    let arrive = match (leaves.is_empty(), arrives) {
        (_, None) => String::new(),
        (true, Some(t)) => format!("arrive in Brussels-Midi around {t}"),
        (false, Some(t)) => format!(" and arrive in Brussels-Midi around {t}"),
    };
    (
        "Your train to Brussels-Midi on 07/03/2030 is delayed (ref TESTZZ)".into(),
        format!(
            "<html><body><table><tr><td><div style=\"font-size:14px\">Hello,<br><br>We're \
             contacting you about your journey with us from London St Pancras International \
             to Brussels-Midi on 07/03/2030 (train number 9999).<br><br>Due to an earlier \
             train arriving late, your train is delayed. It will now {leave}{arrive}.<br><br>As a reminder, Eurostar ticket \
             checks close:<br>• 30 minutes before departure</div></td></tr></table></body></html>"
        ),
    )
}

fn booked_and_delayed(mails: &[(String, String, u32)]) -> Vec<travel::itinerary::Leg> {
    use travel::eurostar::read_message;
    let booking = serde_json::to_string(&read(RETURN).unwrap()).unwrap();
    let t = |h| Utc.with_ymd_and_hms(2030, 3, 7, h, 0, 0).unwrap();
    let mut all = legs_issued(
        &booking,
        travel::ids::SourceMessageId(1),
        Utc.with_ymd_and_hms(2030, 2, 1, 9, 0, 0).unwrap(),
    )
    .unwrap();
    for (n, (s, h, at)) in mails.iter().enumerate() {
        let found = serde_json::to_string(&read_message(s, h).unwrap()).unwrap();
        all.extend(
            legs_issued(&found, travel::ids::SourceMessageId(30 + n as u64), t(*at)).unwrap(),
        );
    }
    merge(all)
}

#[test]
fn a_delay_email_is_the_operators_word_on_the_leg_it_names() {
    let (s, h) = delay("08:31", Some("11:40"));
    assert!(applies("Eurostar <noreply@eurostar.com>", &s));
    let merged = booked_and_delayed(&[(s, h, 7)]);
    assert_eq!(
        merged.len(),
        2,
        "a delay is no trip of its own: {merged:#?}"
    );
    let out = &merged[0];
    assert_eq!(
        out.name.as_deref(),
        Some("Eurostar 9999"),
        "the email names the train"
    );
    let st = out.status.as_ref().expect("a status");
    assert_eq!(st.source, "Eurostar email");
    assert_eq!(
        st.checked_at,
        Utc.with_ymd_and_hms(2030, 3, 7, 7, 0, 0).unwrap()
    );
    let dep = st.departure.as_ref().unwrap();
    // Booked 08:01 London, now around 08:31 London (GMT in March 2030).
    assert_eq!(
        dep.scheduled,
        Utc.with_ymd_and_hms(2030, 3, 7, 8, 1, 0).unwrap()
    );
    assert_eq!(
        dep.expected,
        Some(Utc.with_ymd_and_hms(2030, 3, 7, 8, 31, 0).unwrap())
    );
    // Booked 11:05 Brussels (UTC+1), now around 11:40.
    let arr = st.arrival.as_ref().unwrap();
    assert_eq!(
        arr.expected,
        Some(Utc.with_ymd_and_hms(2030, 3, 7, 10, 40, 0).unwrap())
    );
    assert!(merged[1].status.is_none(), "the return is untouched");
}

#[test]
fn the_newest_delay_email_wins_and_one_without_an_arrival_still_reads() {
    let (s1, h1) = delay("08:31", Some("11:40"));
    let (s2, h2) = delay("08:46", None);
    let merged = booked_and_delayed(&[(s1, h1, 7), (s2, h2, 8)]);
    let st = merged[0].status.as_ref().unwrap();
    assert_eq!(
        st.departure.as_ref().unwrap().expected,
        Some(Utc.with_ymd_and_hms(2030, 3, 7, 8, 46, 0).unwrap())
    );
    assert_eq!(st.arrival, None);
}

#[test]
fn a_delay_email_that_does_not_read_gives_nothing() {
    use travel::eurostar::read_delay;
    let (s, h) = delay("08:31", None);
    assert!(read_delay(&s, &h.replace("(train number 9999)", "(train number soon)")).is_none());
    assert!(read_delay(&s, &h.replace("around 08:31", "around half past")).is_none());
    assert!(read_delay(&s.replace("(ref TESTZZ)", ""), &h).is_none());
}

#[test]
fn a_delay_for_a_trip_not_booked_shows_nothing() {
    use travel::eurostar::read_message;
    let (s, h) = delay("08:31", None);
    let a = serde_json::to_string(&read_message(&s, &h).unwrap()).unwrap();
    assert!(merge(legs(&a, travel::ids::SourceMessageId(1)).unwrap()).is_empty());
}

#[test]
fn a_delay_that_starts_on_the_way_gives_only_the_arrival() {
    let (s, h) = delay("", Some("11:40"));
    let merged = booked_and_delayed(&[(s, h, 9)]);
    let st = merged[0].status.as_ref().unwrap();
    assert_eq!(st.departure, None);
    assert_eq!(
        st.arrival.as_ref().unwrap().expected,
        Some(Utc.with_ymd_and_hms(2030, 3, 7, 10, 40, 0).unwrap())
    );
}

#[test]
fn a_ticket_email_gives_its_wallet_pass_link_unwrapped_from_the_tracking() {
    use travel::eurostar::{is_tickets, ticket_links};
    assert!(is_tickets(
        "Eurostar <noreply@eurostar.com>",
        "Your Eurostar tickets to Paris Gare du Nord on Thursday, 7 March 2030"
    ));
    assert!(!is_tickets(
        "Eurostar <noreply@eurostar.com>",
        "Booking confirmation"
    ));
    // The links as the email has them: each behind click tracking. Invented ids.
    let wrap = |l: &str| {
        format!(
            "https://track.example/L0/{}/1/0102-abc/xyz=473",
            l.replace(':', "%3A").replace('/', "%2F")
        )
    };
    let apple = "https://tickets-api.eurostar.com/apple-wallet/tickets/VEVTVFRJQ0tFVDE=";
    let html = format!(
        "<a href=\"{}\">Add to Apple Wallet</a><a href=\"{}\">Google</a>\
         <a href=\"{}\">again</a><a href=\"{}\">app</a>",
        wrap(apple),
        wrap("https://tickets-api.eurostar.com/google/tickets/VEVTVA=="),
        wrap(apple),
        wrap("https://play.google.com/store/apps/details?id=com.eurostar.androidapp"),
    );
    assert_eq!(ticket_links(&html), vec![apple.to_string()]);
    // Elsewhere, or not https: not followed.
    assert!(
        ticket_links("<a href=\"https://evil.example/apple-wallet/tickets/X\">x</a>").is_empty()
    );
    assert!(
        ticket_links("<a href=\"http://tickets-api.eurostar.com/apple-wallet/tickets/X\">x</a>")
            .is_empty()
    );
}

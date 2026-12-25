//! The itinerary from kitinerary's JSON-LD. The fixture has the three shapes a
//! real Trainline email produced (an object with a zone, a UTC string, a wall
//! time with none) and its one ICE read twice; refs and dates are invented.

use travel::itinerary::{Kind, legs, merge, when};
use travel::token::{Token, TokenFormat};

const FIXTURE: &str = include_str!("fixtures/two_documents_one_ice.json");

#[test]
fn the_same_leg_from_two_documents_is_one_leg() {
    let all = merge(legs(FIXTURE, travel::ids::SourceMessageId(7)).unwrap());
    assert_eq!(all.len(), 2, "{all:#?}");

    let out = &all[0];
    assert_eq!(out.kind, Kind::Train);
    assert_eq!(out.name.as_deref(), Some("TGV INOUI 9999"));
    assert_eq!(out.starts.local.as_deref(), Some("2030-03-07T15:55"));
    assert_eq!(out.starts.zone.as_deref(), Some("Europe/Paris"));
    assert_eq!(out.seat.as_deref(), Some("Coach 12, seat 248"));

    let back = &all[1];
    assert_eq!(back.reference.as_deref(), Some("000000000001"));
    // The ticket's wall time and the calendar entry's instant, together.
    assert_eq!(back.starts.local.as_deref(), Some("2030-03-10T12:08"));
    assert_eq!(
        back.starts.zone, None,
        "no zone was given, so none is invented"
    );
    assert_eq!(
        back.starts.utc.map(|u| u.to_rfc3339()),
        Some("2030-03-10T11:08:00+00:00".into())
    );
    assert_eq!(back.name.as_deref(), Some("ICE 9998"));
    assert_eq!(back.seat.as_deref(), Some("Coach 28, seat 21"));
    assert_eq!(back.ticket.as_deref(), Some("Super Sparpreis Europa"));
    assert_eq!(back.provider.as_deref(), Some("DB AG"));
    assert_eq!(
        back.from.as_ref().map(|p| p.name.as_str()),
        Some("Karlsruhe Hbf")
    );
}

#[test]
fn legs_from_two_messages_keep_both_sources() {
    let mut all = legs(FIXTURE, travel::ids::SourceMessageId(1)).unwrap();
    all.extend(legs(FIXTURE, travel::ids::SourceMessageId(2)).unwrap());
    let merged = merge(all);
    assert_eq!(merged.len(), 2);
    for leg in merged {
        let mut m = leg.messages.clone();
        m.sort_unstable();
        assert_eq!(
            m,
            vec![
                travel::ids::SourceMessageId(1),
                travel::ids::SourceMessageId(2)
            ]
        );
    }
}

#[test]
fn different_train_numbers_never_merge() {
    let other = FIXTURE.replace("ICE 9998", "ICE 1111");
    let all = merge(
        legs(&other, travel::ids::SourceMessageId(1))
            .unwrap()
            .into_iter()
            .chain(legs(FIXTURE, travel::ids::SourceMessageId(2)).unwrap())
            .collect(),
    );
    let ices: Vec<_> = all
        .iter()
        .filter_map(|l| l.name.as_deref())
        .filter(|n| n.starts_with("ICE"))
        .collect();
    assert_eq!(ices.len(), 2, "{ices:?}");
}

#[test]
fn a_utc_instant_has_no_wall_time() {
    let w = when(Some(&serde_json::json!("2030-03-10T11:08:00Z")));
    assert_eq!(w.local, None);
    assert!(w.utc.is_some());
}

#[test]
fn an_offset_is_its_own_wall_time() {
    let w = when(Some(&serde_json::json!("2030-03-10T12:08:00+01:00")));
    assert_eq!(w.local.as_deref(), Some("2030-03-10T12:08"));
    assert_eq!(w.zone, None);
}

#[test]
fn nothing_found_is_no_legs_and_garbage_is_an_error() {
    assert!(
        legs("[]", travel::ids::SourceMessageId(1))
            .unwrap()
            .is_empty()
    );
    assert!(legs("not json", travel::ids::SourceMessageId(1)).is_err());
}

/// One reservation as kitinerary prints it, wrapped in its array.
fn one(json: serde_json::Value) -> String {
    serde_json::Value::Array(vec![json]).to_string()
}

#[test]
fn a_ticket_that_is_not_a_reservation_is_shown_on_its_day() {
    // The shape a Zurich transit single came back in: a bare Ticket.
    let t = one(serde_json::json!({
        "@type": "Ticket",
        "name": "City Single Ticket",
        "ticketNumber": "000000",
        "validFrom": "2030-03-07T08:48:00",
        "validUntil": "2030-03-07T09:48:00"
    }));
    let all = merge(legs(&t, travel::ids::SourceMessageId(1)).unwrap());
    assert_eq!(all.len(), 1);
    assert_eq!(all[0].kind, Kind::Ticket);
    assert_eq!(all[0].name.as_deref(), Some("City Single Ticket"));
    assert_eq!(all[0].starts.local.as_deref(), Some("2030-03-07T08:48"));
    assert_eq!(
        all[0].reference, None,
        "a ticket number is not a booking reference"
    );
}

#[test]
fn a_departure_day_without_a_time_dates_the_leg_and_merges_with_the_timed_copy() {
    // A Eurostar came back with `departureDay` and no `departureTime`.
    let dayonly = one(serde_json::json!({
        "@type": "TrainReservation",
        "reservationNumber": "TESTBB",
        "reservationFor": {
            "@type": "TrainTrip",
            "departureDay": "2030-02-26",
            "departureStation": {"@type": "TrainStation", "name": "GBSPX", "identifier": "benerail:GBSPX"},
            "arrivalStation": {"@type": "TrainStation", "name": "FRPNO", "identifier": "benerail:FRPNO"}
        }
    }));
    let alone = merge(legs(&dayonly, travel::ids::SourceMessageId(1)).unwrap());
    assert_eq!(alone[0].starts.local.as_deref(), Some("2030-02-26"));

    let timed = one(serde_json::json!({
        "@type": "TrainReservation",
        "reservationNumber": "TESTBB",
        "reservationFor": {
            "@type": "TrainTrip",
            "trainNumber": "ES 9999",
            "departureTime": {"@type": "QDateTime", "@value": "2030-02-26T09:01:00+00:00", "timezone": "Europe/London"},
            "departureStation": {"@type": "TrainStation", "name": "London St Pancras"}
        }
    }));
    let both = merge(
        legs(&dayonly, travel::ids::SourceMessageId(1))
            .unwrap()
            .into_iter()
            .chain(legs(&timed, travel::ids::SourceMessageId(2)).unwrap())
            .collect(),
    );
    assert_eq!(both.len(), 1, "{both:#?}");
    assert_eq!(
        both[0].starts.local.as_deref(),
        Some("2030-02-26T09:01"),
        "the time beats the day"
    );
    assert_eq!(both[0].starts.zone.as_deref(), Some("Europe/London"));
}

#[test]
fn an_instant_alone_is_told_by_its_stations_clock() {
    // As a ticket's own code gives it: the day, UTC, and the countries.
    let at = |utc: &str, from: &str, to: &str| {
        let station = |name: &str, country: &str| {
            serde_json::json!({
            "@type": "TrainStation", "name": name,
            "address": {"@type": "PostalAddress", "addressCountry": country}})
        };
        let read = one(serde_json::json!({
            "@type": "TrainReservation",
            "reservationNumber": "TESTCC",
            "reservationFor": {
                "@type": "TrainTrip",
                "departureDay": &utc[..10],
                "departureTime": utc,
                "arrivalTime": "2030-06-26T11:18:00Z",
                "departureStation": station("Gare Exemple", from),
                "arrivalStation": station("Beispiel Hbf", to)
            }
        }));
        merge(legs(&read, travel::ids::SourceMessageId(1)).unwrap()).remove(0)
    };
    let l = at("2030-06-26T08:01:00Z", "GB", "FR");
    assert_eq!(l.starts.local.as_deref(), Some("2030-06-26T09:01"));
    assert_eq!(l.starts.zone.as_deref(), Some("Europe/London"));
    assert_eq!(l.ends.local.as_deref(), Some("2030-06-26T13:18"));
    assert_eq!(l.ends.zone.as_deref(), Some("Europe/Paris"));
    // A country of several zones, or none known: nothing is claimed.
    let l = at("2030-06-26T08:01:00Z", "US", "FR");
    assert_eq!((l.starts.local, l.starts.zone), (None, None));
}

#[test]
fn a_cancellation_marks_the_leg_it_cancels() {
    let confirmed = FIXTURE;
    let cancelled = FIXTURE.replacen(
        "\"reservationNumber\": \"TESTAA\"",
        "\"reservationNumber\": \"TESTAA\", \"reservationStatus\": \"http://schema.org/ReservationCancelled\"",
        1,
    );
    let all = merge(
        legs(confirmed, travel::ids::SourceMessageId(1))
            .unwrap()
            .into_iter()
            .chain(legs(&cancelled, travel::ids::SourceMessageId(2)).unwrap())
            .collect(),
    );
    let tgv: Vec<_> = all
        .iter()
        .filter(|l| l.reference.as_deref() == Some("TESTAA"))
        .collect();
    assert_eq!(tgv.len(), 1);
    assert!(tgv[0].cancelled);
    assert!(
        all.iter()
            .filter(|l| l.reference.as_deref() != Some("TESTAA"))
            .all(|l| !l.cancelled)
    );
}

#[test]
fn markup_that_is_not_a_reservation_yields_nothing() {
    // Booking.com's "Review your stay" comes back as an EmailMessage.
    let t = one(serde_json::json!({"@type": "EmailMessage", "description": "Review your stay"}));
    assert!(
        legs(&t, travel::ids::SourceMessageId(1))
            .unwrap()
            .is_empty()
    );
}

#[test]
fn a_station_left_as_its_code_reads_as_the_station() {
    // Eurostar's barcode names stations by Benerail code; kitinerary places
    // them but keeps the code as the name.
    let t = one(serde_json::json!({
        "@type": "TrainReservation",
        "reservationNumber": "TESTCC",
        "reservationFor": {
            "@type": "TrainTrip",
            "departureDay": "2030-02-26",
            "departureStation": {"@type": "TrainStation", "name": "GBSPX", "identifier": "benerail:GBSPX"},
            "arrivalStation": {"@type": "TrainStation", "name": "FRPNO", "identifier": "benerail:FRPNO"}
        }
    }));
    let l = &legs(&t, travel::ids::SourceMessageId(1)).unwrap()[0];
    assert_eq!(l.from.as_ref().unwrap().name, "St Pancras");
    assert_eq!(l.to.as_ref().unwrap().name, "Gare du Nord");

    // A real name is kept, even when the code is known.
    let mut named: serde_json::Value = serde_json::from_str(&t).unwrap();
    named[0]["reservationFor"]["departureStation"]["name"] = "London St Pancras Int'l".into();
    let l = &legs(&named.to_string(), travel::ids::SourceMessageId(1)).unwrap()[0];
    assert_eq!(l.from.as_ref().unwrap().name, "London St Pancras Int'l");
}

#[test]
fn a_ticket_keeps_its_barcode_and_a_copy_seen_twice_shows_it_once() {
    let ice = Token {
        format: TokenFormat::Aztec,
        payload: "I1VUMDFURVNUAAEC/yBpbnZlbnRlZCBJQ0UgdGlja2V0".into(),
        binary: true,
    };
    let all = merge(
        legs(FIXTURE, travel::ids::SourceMessageId(1))
            .unwrap()
            .into_iter()
            .chain(legs(FIXTURE, travel::ids::SourceMessageId(2)).unwrap())
            .collect(),
    );
    assert_eq!(all[0].tickets.len(), 1);
    assert_eq!(all[0].tickets[0].payload, "TESTTGV0000000001");
    assert_eq!(
        all[1].tickets,
        vec![ice],
        "the ICE's two copies, one with the ticket and one without, read twice"
    );
}

#[test]
fn a_bare_ticket_carries_its_own_barcode() {
    let t = one(serde_json::json!({
        "@type": "Ticket",
        "name": "City Single Ticket",
        "ticketToken": "qrcodebin:AAEC",
        "validFrom": "2030-03-07T08:48:00"
    }));
    let all = merge(legs(&t, travel::ids::SourceMessageId(1)).unwrap());
    assert_eq!(all[0].tickets[0].format, TokenFormat::Qr);
    assert!(all[0].tickets[0].binary);
}

#[test]
fn a_ticket_issued_again_shows_the_newest_code_only() {
    use chrono::{TimeZone, Utc};
    let with =
        |code: &str| FIXTURE.replace("aztecCode:TESTTGV0000000001", &format!("aztecCode:{code}"));
    let at = |h| Utc.with_ymd_and_hms(2030, 3, 1, h, 0, 0).unwrap();
    let all = merge(
        travel::itinerary::legs_issued(
            &with("TESTTGV-FIRST"),
            travel::ids::SourceMessageId(1),
            at(9),
        )
        .unwrap()
        .into_iter()
        .chain(
            travel::itinerary::legs_issued(
                &with("TESTTGV-AGAIN"),
                travel::ids::SourceMessageId(2),
                at(10),
            )
            .unwrap(),
        )
        .collect(),
    );
    let codes: Vec<_> = all[0].tickets.iter().map(|t| t.payload.as_str()).collect();
    assert_eq!(codes, ["TESTTGV-AGAIN"]);
}

#[test]
fn a_train_named_by_its_number_alone_is_the_same_train() {
    // A reminder says "8999" where the ticket says "TGV INOUI 8999".
    let short = FIXTURE.replace("\"ICE 9998\"", "\"9998\"");
    let all = merge(
        legs(&short, travel::ids::SourceMessageId(1))
            .unwrap()
            .into_iter()
            .chain(legs(FIXTURE, travel::ids::SourceMessageId(2)).unwrap())
            .collect(),
    );
    assert_eq!(all.len(), 2, "{all:#?}");
}

#[test]
fn a_station_written_in_capitals_reads_in_normal_case() {
    use travel::itinerary::normal_case;
    assert_eq!(normal_case("KARLSRUHE HBF"), "Karlsruhe Hbf");
    assert_eq!(normal_case("PARIS EST"), "Paris Est");
    assert_eq!(normal_case("GARE DE L'EST"), "Gare de l'Est");
    assert_eq!(
        normal_case("SAINT-GERMAIN-EN-LAYE"),
        "Saint-Germain-en-Laye"
    );
    // Through the reader: a capitalised name, but never a code.
    let t = one(serde_json::json!({
        "@type": "TrainReservation",
        "reservationNumber": "TESTCC",
        "reservationFor": {
            "@type": "TrainTrip",
            "departureStation": {"@type": "TrainStation", "name": "PARIS EST"},
            "arrivalStation": {"@type": "TrainStation", "name": "XYZQW", "identifier": "benerail:XYZQW"},
            "departureTime": "2030-03-07T15:55:00"
        }
    }));
    let l = &legs(&t, travel::ids::SourceMessageId(1)).unwrap()[0];
    assert_eq!(l.from.as_ref().unwrap().name, "Paris Est");
    assert_eq!(
        l.to.as_ref().unwrap().name,
        "XYZQW",
        "an unknown code stays a code"
    );
}

/// Eurostar's email names no number; its pass gives the number alone. Merged,
/// the train is called by operator and number, and its key keeps the number.
#[test]
fn a_train_named_by_number_alone_is_called_by_its_operator_too() {
    let email = serde_json::json!([{"@type": "TrainReservation", "reservationNumber": "TESTEN",
        "reservationFor": {"@type": "TrainTrip", "provider": {"@type": "Organization", "name": "Eurostar"},
            "departureStation": {"@type": "TrainStation", "name": "Paris Gare du Nord"},
            "arrivalStation": {"@type": "TrainStation", "name": "London St Pancras"},
            "departureTime": {"@type": "QDateTime", "@value": "2030-03-07T17:06:00+01:00", "timezone": "Europe/Paris"}}}]);
    let pass = serde_json::json!([{"@type": "TrainReservation", "reservationNumber": "TESTEN",
        "reservationFor": {"@type": "TrainTrip", "trainNumber": "9999", "trainName": "Eurostar",
            "departureStation": {"@type": "TrainStation", "name": "Paris Gare du Nord"},
            "arrivalStation": {"@type": "TrainStation", "name": "London St Pancras"},
            "departureTime": {"@type": "QDateTime", "@value": "2030-03-07T17:06:00+01:00", "timezone": "Europe/Paris"}}}]);
    let mut all = legs(&email.to_string(), travel::ids::SourceMessageId(1)).unwrap();
    all.extend(legs(&pass.to_string(), travel::ids::SourceMessageId(2)).unwrap());
    let merged = merge(all);
    assert_eq!(merged.len(), 1);
    assert_eq!(merged[0].name.as_deref(), Some("Eurostar 9999"));
    assert_eq!(merged[0].train_number(), Some("9999"));
    assert_eq!(
        merged[0].key().as_deref(),
        Some("Train|TESTEN|2030-03-07|9999")
    );

    // A name that already says its kind is left alone.
    let ice = serde_json::json!([{"@type": "TrainReservation", "reservationNumber": "TESTIX",
        "reservationFor": {"@type": "TrainTrip", "trainNumber": "ICE 9999", "provider": {"@type": "Organization", "name": "DB AG"},
            "departureStation": {"@type": "TrainStation", "name": "A"}, "arrivalStation": {"@type": "TrainStation", "name": "B"},
            "departureTime": {"@type": "QDateTime", "@value": "2030-03-07T12:08:00+01:00"}}}]);
    let ice = merge(legs(&ice.to_string(), travel::ids::SourceMessageId(3)).unwrap());
    assert_eq!(ice[0].name.as_deref(), Some("ICE 9999"));
}

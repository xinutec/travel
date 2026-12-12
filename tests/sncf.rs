//! SNCF Connect's booking emails. The HTML keeps the real emails' order of
//! values, the zero-width padding included; references, trains, seats and
//! days are invented.

use chrono::{TimeZone, Utc};
use travel::itinerary::{legs_issued, merge};
use travel::sncf::{applies, read_message};
use travel::stations;

const ZW: &str = "<td>\u{200c}</td>";

fn confirmation(train: Option<(&str, &str)>) -> String {
    let named = train
        .map(|(op, n)| format!("<td>OUTBOUND</td><td>{op}</td><td>{n}</td><td>|</td>"))
        .unwrap_or_default();
    format!(
        "<html><body><table><tr><td>Your order summary</td><td>Your journey</td>\
         <td>Paris Montparnasse</td><td>Hendaye</td><td>€52.00</td>\
         <td>Outbound: Thursday, 7 March 2030 at 12:11</td><td>Reference</td><td>TESTSN</td>\
         <td>Name</td><td>Traveller</td>{named}<td>Your payment summary</td></tr></table></body></html>"
    )
}

fn reminder() -> String {
    format!(
        "<html><body><table><tr><td>My travel diary</td><td>Paris Montparnasse → Hendaye</td>\
         <td>On 07/03/2030 at 12:11</td>{ZW}{ZW}<td>Your trip begins</td><td>Thursday 7th March</td>\
         {ZW}<td>14°C</td>{ZW}<td>12:11</td><td>Paris Montparnasse</td><td>17:04</td>\
         <td>Hendaye</td>{ZW}{ZW}<td>8999</td><td>- 2nde classe</td><td>Coach</td><td>8</td>\
         <td>Seat(s)</td><td>86</td>{ZW}<td>Your services:</td><td>Reference:</td><td>TESTSN</td>\
         <td>Arrival at destination</td><td>18:30</td><td>Hendaye</td><td>19:00</td><td>Biarritz</td>\
         </tr></table></body></html>"
    )
}

#[test]
fn only_sncf_connects_booking_mail_is_read() {
    assert!(applies(
        "SNCF Connect <noreply@connect.sncf>",
        "Your trip Paris Montparnasse - Hendaye, outbound on Thursday, 7 March 2030"
    ));
    assert!(applies(
        "SNCF Connect  <info@mail.sncf-connect.com>",
        "Your trip to Hendaye on Thursday 7th March"
    ));
    assert!(!applies(
        "TGV INOUI <noreply@info.sncf-voyageurs.com>",
        "Votre avis (nous) est précieux !"
    ));
}

#[test]
fn a_confirmation_is_the_departure_with_its_zone_and_the_train_when_named() {
    let found = read_message(
        "Your trip …, outbound on …",
        &confirmation(Some(("OUIGO", "7999"))),
    )
    .unwrap();
    let l = &legs_issued(
        &serde_json::to_string(&found).unwrap(),
        travel::ids::SourceMessageId(1),
        Utc::now(),
    )
    .unwrap()[0];
    assert_eq!(l.reference.as_deref(), Some("TESTSN"));
    assert_eq!(l.name.as_deref(), Some("OUIGO 7999"));
    assert_eq!(l.starts.local.as_deref(), Some("2030-03-07T12:11"));
    assert_eq!(
        l.starts.zone.as_deref(),
        Some("Europe/Paris"),
        "a station certain in the table"
    );
    assert!(l.from.as_ref().unwrap().geo.is_some());
    // A TGV's confirmation names no train.
    let tgv = read_message("Your trip …, outbound on …", &confirmation(None)).unwrap();
    assert!(tgv[0]["reservationFor"].get("trainNumber").is_none());
}

#[test]
fn a_reminder_is_each_leg_with_its_train_coach_and_seat_and_nothing_after_the_reference() {
    let found = read_message("Your trip to Hendaye on Thursday 7th March", &reminder()).unwrap();
    assert_eq!(
        found.len(),
        1,
        "the times after the reference are not a leg: {found:#?}"
    );
    let l = &legs_issued(
        &serde_json::to_string(&found).unwrap(),
        travel::ids::SourceMessageId(2),
        Utc::now(),
    )
    .unwrap()[0];
    assert_eq!(l.name.as_deref(), Some("8999"));
    assert_eq!(l.ends.local.as_deref(), Some("2030-03-07T17:04"));
    assert_eq!(l.seat.as_deref(), Some("Coach 8, seat 86"));
}

#[test]
fn the_confirmation_and_the_reminder_are_one_leg() {
    let at = |h| Utc.with_ymd_and_hms(2030, 3, 1, h, 0, 0).unwrap();
    let mut all = Vec::new();
    for (n, (subject, html)) in [
        ("Your trip …, outbound on …", confirmation(None)),
        ("Your trip to Hendaye on Thursday 7th March", reminder()),
    ]
    .into_iter()
    .enumerate()
    {
        let found = read_message(subject, &html).unwrap();
        all.extend(
            legs_issued(
                &serde_json::to_string(&found).unwrap(),
                travel::ids::SourceMessageId(n as u64),
                at(9 + n as u32),
            )
            .unwrap(),
        );
    }
    let merged = merge(all);
    assert_eq!(merged.len(), 1, "{merged:#?}");
    assert_eq!(merged[0].seat.as_deref(), Some("Coach 8, seat 86"));
}

#[test]
fn a_station_is_found_by_name_only_when_certain() {
    assert_eq!(stations::find("Hendaye"), Some("FRAEF"));
    assert_eq!(stations::find("Paris Montparnasse 1 Et 2"), Some("FRPMO"));
    assert_eq!(
        stations::find("Paris - Montparnasse - Hall 1 & 2"),
        Some("FRPMO")
    );
    assert_eq!(stations::find("Paris Gare de l’Est"), Some("FRPST"));
    // Words shared by several stations, none named by exactly them: nothing.
    assert_eq!(stations::find("Paris"), None);
    assert_eq!(stations::find("Gare"), None);
}

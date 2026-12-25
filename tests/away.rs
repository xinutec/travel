//! Which bookings are one trip, and what it is called. Everything here is
//! made up: somebody of Vienna, and the shapes bookings come in: a flight with
//! only its day, a stay with no zone, a way back with no way out.

use serde_json::{Value, json};
use travel::away;
use travel::ids::SourceMessageId;
use travel::itinerary::{Geo, Leg, legs_issued};
use travel::towns::of_station;

const HOME: Geo = Geo {
    lat: 48.2,
    lon: 16.4,
};

/// A station: its name, and where it is.
type Station = (&'static str, f64, f64);

const WIEN: Station = ("Wien Hbf", 48.185, 16.378);
const SALZBURG: Station = ("Salzburg Hbf", 47.813, 13.046);
const VENEZIA: Station = ("Venezia Santa Lucia", 45.441, 12.321);
const PRAHA: Station = ("Praha hl.n.", 50.083, 14.435);
const WARSZAWA: Station = ("Warszawa Centralna", 52.229, 21.003);

fn station((name, lat, lon): Station) -> Value {
    json!({"@type": "TrainStation", "name": name, "geo": {"latitude": lat, "longitude": lon}})
}

fn train(from: Station, to: Station, leaves: &str, arrives: &str) -> Value {
    let at = |t: &str| json!({"@type": "QDateTime", "@value": format!("{t}:00+02:00"), "timezone": "Europe/Vienna"});
    json!({"@type": "TrainReservation", "reservationNumber": format!("T{leaves}"),
        "reservationFor": {"@type": "TrainTrip", "trainNumber": format!("RJ {}", &leaves[11..13]),
            "departureStation": station(from), "arrivalStation": station(to),
            "departureTime": at(leaves), "arrivalTime": at(arrives)}})
}

fn stay(name: &str, country: &str, from: &str, to: &str) -> Value {
    json!({"@type": "LodgingReservation", "reservationNumber": format!("H{from}"),
        "checkinTime": format!("{from}T15:00:00"), "checkoutTime": format!("{to}T11:00:00"),
        "reservationFor": {"@type": "LodgingBusiness", "name": name,
            "address": {"@type": "PostalAddress", "addressCountry": country}}})
}

/// A flight as a boarding pass gives it: codes, and a day.
fn flight(from: &str, to: &str, day: &str) -> Value {
    let airport = |c: &str| json!({"@type": "Airport", "iataCode": c});
    json!({"@type": "FlightReservation", "reservationNumber": format!("F{day}"),
        "reservationFor": {"@type": "Flight", "flightNumber": "1",
            "airline": {"@type": "Airline", "iataCode": "XX"}, "departureDay": day,
            "departureAirport": airport(from), "arrivalAirport": airport(to)}})
}

fn concert(name: &str, at: &str) -> Value {
    json!({"@type": "EventReservation", "reservationNumber": "E1",
        "reservationFor": {"@type": "Event", "name": name, "startDate": format!("{at}:00"),
            "location": {"@type": "Place", "name": "Example Hall"}}})
}

/// Each trip in order: its id, its title, and how many legs it has.
fn trips(bookings: &[Value], home: Option<Geo>) -> Vec<(String, String, usize)> {
    let json = serde_json::to_string(bookings).unwrap();
    let mut legs: Vec<Leg> = legs_issued(&json, SourceMessageId(1), chrono::Utc::now()).unwrap();
    away::name(&mut legs, home);
    legs.sort_by_key(|l| l.starts.local.clone());
    let mut out: Vec<(String, String, usize)> = Vec::new();
    for l in legs {
        let t = l.trip.expect("every dated leg has a trip");
        match out.iter_mut().find(|(id, _, _)| *id == t.id) {
            Some((_, _, n)) => *n += 1,
            None => out.push((t.id, t.title, 1)),
        }
    }
    out
}

fn is(id: &str, title: &str, legs: usize) -> (String, String, usize) {
    (id.to_string(), title.to_string(), legs)
}

fn to_venice_and_back() -> Vec<Value> {
    vec![
        train(WIEN, SALZBURG, "2030-05-04T08:30", "2030-05-04T10:52"),
        train(SALZBURG, VENEZIA, "2030-05-04T12:12", "2030-05-04T18:05"),
        train(VENEZIA, SALZBURG, "2030-05-07T09:55", "2030-05-07T15:48"),
        train(SALZBURG, WIEN, "2030-05-07T16:08", "2030-05-07T18:30"),
    ]
}

#[test]
fn there_and_back_is_one_trip_named_after_the_farthest_place() {
    let venice = [is("2030-05-04", "Venezia", 4)];
    assert_eq!(trips(&to_venice_and_back(), Some(HOME)), venice);
    // With no home set, it is where the first ride began; and the first place
    // gone to names it, as nothing says which is farthest.
    assert_eq!(
        trips(&to_venice_and_back(), None),
        [is("2030-05-04", "Salzburg", 4)]
    );
}

#[test]
fn a_long_stretch_away_is_one_trip_until_home_and_the_next_from_home_another() {
    let mut all = vec![
        train(WIEN, PRAHA, "2030-04-06T09:10", "2030-04-06T13:20"),
        stay("Hotel Example", "Czechia", "2030-04-06", "2030-04-07"),
        train(PRAHA, WARSZAWA, "2030-04-07T10:20", "2030-04-07T18:05"),
        // Thirteen days with nothing booked; then back from there.
        train(WARSZAWA, WIEN, "2030-04-20T08:10", "2030-04-20T15:30"),
    ];
    all.extend(to_venice_and_back());
    let both = [
        is("2030-04-06", "Warszawa", 4),
        is("2030-05-04", "Venezia", 4),
    ];
    assert_eq!(trips(&all, Some(HOME)), both);
    // The order they are read in does not matter.
    all.reverse();
    assert_eq!(trips(&all, Some(HOME)), both);
}

#[test]
fn a_way_home_alone_is_named_after_where_it_came_from() {
    // Bratislava's airport is Vienna's too.
    let t = trips(&[flight("LIS", "BTS", "2030-07-09")], Some(HOME));
    assert_eq!(t, [is("2030-07-09", "Lisbon", 1)]);
}

#[test]
fn a_change_of_planes_does_not_name_the_trip_the_country_slept_in_does() {
    let t = trips(
        &[
            stay("Example Inn", "Japan", "2030-09-02", "2030-09-06"),
            stay("Another Inn", "Japan", "2030-09-06", "2030-09-11"),
            flight("DOH", "VIE", "2030-09-12"),
        ],
        Some(HOME),
    );
    assert_eq!(t, [is("2030-09-02", "Japan", 3)]);
}

#[test]
fn stays_alone_are_named_by_the_one_or_by_their_country() {
    let one = stay("Example Inn", "Japan", "2030-09-02", "2030-09-06");
    assert_eq!(
        trips(std::slice::from_ref(&one), Some(HOME)),
        [is("2030-09-02", "Example Inn", 1)]
    );
    let two = stay("Another Inn", "Japan", "2030-09-06", "2030-09-11");
    assert_eq!(
        trips(&[one, two], Some(HOME)),
        [is("2030-09-02", "Japan", 2)]
    );
}

#[test]
fn a_stay_some_days_after_arriving_is_of_the_same_trip() {
    let t = trips(
        &[
            train(WIEN, WARSZAWA, "2030-10-10T08:10", "2030-10-10T15:30"),
            stay("Example Guesthouse", "Poland", "2030-10-14", "2030-10-16"),
        ],
        Some(HOME),
    );
    assert_eq!(t, [is("2030-10-10", "Warszawa", 2)]);
}

#[test]
fn an_evening_at_home_is_one_of_its_own() {
    let mut all = vec![concert("The Example Players", "2030-05-02T19:30")];
    all.extend(to_venice_and_back());
    let players = is("2030-05-02", "The Example Players", 1);
    assert_eq!(
        trips(&all, Some(HOME)),
        [players, is("2030-05-04", "Venezia", 4)]
    );
}

#[test]
fn an_evening_out_while_away_is_part_of_the_trip() {
    let mut all = vec![concert("The Example Players", "2030-05-05T19:30")];
    all.extend(to_venice_and_back());
    assert_eq!(trips(&all, Some(HOME)), [is("2030-05-04", "Venezia", 5)]);
}

#[test]
fn a_station_is_in_the_town_its_name_begins_with() {
    for (station, town) in [
        ("Amsterdam Centraal", "Amsterdam"),
        ("Antwerpen-Centraal", "Antwerpen"),
        ("Avignon TGV", "Avignon"),
        ("Baden-Baden", "Baden-Baden"),
        ("Barcelona Sants", "Barcelona"),
        ("Basel Bad Bf", "Basel"),
        ("Berlin Südkreuz", "Berlin"),
        ("Bruxelles-Midi", "Bruxelles"),
        ("Firenze S. M. Novella", "Firenze"),
        ("Frankfurt (Main) Hbf", "Frankfurt"),
        ("Gare du Nord", "Paris"),
        ("Hamburg-Altona", "Hamburg"),
        ("København H", "København"),
        ("Lille Europe", "Lille"),
        ("London King’s Cross", "London"),
        ("Lyon Part-Dieu", "Lyon"),
        ("Madrid Puerta de Atocha", "Madrid"),
        ("Marseille Saint-Charles", "Marseille"),
        ("Paris Gare de l'Est", "Paris"),
        ("Paris Montparnasse 1 Et 2", "Paris"),
        ("Praha hl.n.", "Praha"),
        ("St. Pölten Hbf", "St. Pölten"),
        ("St Pancras", "London"),
        ("Torino Porta Susa", "Torino"),
        ("Venezia Santa Lucia", "Venezia"),
        ("Warszawa Centralna", "Warszawa"),
        ("Zürich HB", "Zürich"),
    ] {
        assert_eq!(of_station(station), town, "{station}");
    }
}

#[test]
fn an_airport_is_known_by_its_code() {
    let vienna = travel::airports::by_code("VIE").unwrap();
    assert_eq!((vienna.town, vienna.country), ("Vienna", "AT"));
    assert!(travel::status::transitous::metres(vienna.geo, HOME) < 25_000.0);
    assert_eq!(travel::airports::by_code("ZZZZ"), None);
}

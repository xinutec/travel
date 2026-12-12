//! The walk between two stations: Transitous's answer read, and the changes
//! of station a journey has. Paris Est → Gare du Nord is a real answer.

use serde_json::json;
use travel::itinerary::{Geo, legs};
use travel::walks::{changes, decode, read};

const EST_NORD: &str = include_str!("fixtures/transitous/walk_est_nord.json");

#[test]
fn the_encoded_line_decodes_as_google_documents_it() {
    let line = decode("_p~iF~ps|U_ulLnnqC_mqNvxq`@", 5);
    assert_eq!(line, [[38.5, -120.2], [40.7, -120.95], [43.252, -126.453]]);
}

#[test]
fn the_walk_says_how_long_how_far_and_which_streets() {
    let w = read(&serde_json::from_str(EST_NORD).unwrap(), "Paris Est").unwrap();
    assert_eq!(w.from, "Paris Est");
    assert_eq!((w.minutes, w.metres), (11, 734));
    assert_eq!(w.via.first().map(String::as_str), Some("Rue d'Alsace"));
    assert!(w.stairs);
    // Thinned for a sketch, ends kept: from near Est to near Nord.
    assert!(w.line.len() <= 80 && w.line.len() > 10);
    let (a, b) = (w.line[0], w.line[w.line.len() - 1]);
    assert!(
        (a[0] - 48.876).abs() < 0.003 && (a[1] - 2.359).abs() < 0.003,
        "{a:?}"
    );
    assert!(
        (b[0] - 48.881).abs() < 0.003 && (b[1] - 2.355).abs() < 0.003,
        "{b:?}"
    );
}

fn train(n: &str, from: &str, to: &str, dep: &str, arr: &str) -> travel::itinerary::Leg {
    let one = json!([{"@type": "TrainReservation", "reservationNumber": format!("TEST{n}"),
        "reservationFor": {"@type": "TrainTrip", "trainNumber": n,
            "departureStation": {"@type": "TrainStation", "name": from},
            "arrivalStation": {"@type": "TrainStation", "name": to},
            "departureTime": {"@type": "QDateTime", "@value": dep},
            "arrivalTime": {"@type": "QDateTime", "@value": arr}}}]);
    let mut leg = legs(&one.to_string(), travel::ids::SourceMessageId(1))
        .unwrap()
        .remove(0);
    for p in [leg.from.as_mut(), leg.to.as_mut()].into_iter().flatten() {
        p.geo = Some(Geo {
            lat: 48.88,
            lon: 2.35,
        });
    }
    leg
}

#[test]
fn a_change_of_station_on_one_journey_is_walked_and_one_station_is_not() {
    let ice = train(
        "ICE 1",
        "Karlsruhe Hbf",
        "Paris Est",
        "2030-03-07T11:00:00Z",
        "2030-03-07T13:50:00Z",
    );
    let es = train(
        "ES 2",
        "Paris Gare du Nord",
        "London St Pancras",
        "2030-03-07T16:00:00Z",
        "2030-03-07T17:30:00Z",
    );
    let back = train(
        "ES 3",
        "London St Pancras",
        "Paris Gare du Nord",
        "2030-03-09T09:00:00Z",
        "2030-03-09T12:20:00Z",
    );
    let all = [ice, es, back];
    let found: Vec<(String, String)> = changes(&all)
        .iter()
        .map(|(from, onward)| {
            (
                from.name.clone(),
                onward.from.as_ref().unwrap().name.clone(),
            )
        })
        .collect();
    // Est → Nord, the same day; not St Pancras → St Pancras, nor two days on.
    assert_eq!(
        found,
        [("Paris Est".to_string(), "Paris Gare du Nord".to_string())]
    );
}

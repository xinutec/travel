//! Places to pick a home from, as Transitous's geocoder names them (a public
//! address: 10 Downing Street).

use travel::home::places;

const DOWNING: &str = include_str!("fixtures/transitous/geocode_downing.json");

#[test]
fn a_place_is_named_with_its_area_once_each() {
    let found = places(&serde_json::from_str(DOWNING).unwrap());
    assert!(!found.is_empty());
    let first = &found[0];
    assert!(
        first.label.starts_with("10 Downing Street"),
        "{}",
        first.label
    );
    assert!(first.label.contains("Westminster"), "{}", first.label);
    // Two areas at most: never on to the country.
    assert!(first.label.matches(", ").count() <= 2, "{}", first.label);
    assert!((first.lat - 51.5035).abs() < 0.001 && (first.lon + 0.1278).abs() < 0.001);
    // The geocoder lists the same place as a place and as an address: once.
    let labels: Vec<&str> = found.iter().map(|h| h.label.as_str()).collect();
    let mut unique = labels.clone();
    unique.dedup();
    assert_eq!(labels, unique);
}

//! The itinerary from kitinerary's JSON-LD. The fixture has the three shapes a
//! real Trainline email produced (an object with a zone, a UTC string, a wall
//! time with none) and its one ICE read twice; refs and dates are invented.

use travel::itinerary::{Kind, legs, merge, when};

const FIXTURE: &str = include_str!("fixtures/two_documents_one_ice.json");

#[test]
fn the_same_leg_from_two_documents_is_one_leg() {
    let all = merge(legs(FIXTURE, 7).unwrap());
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
    let mut all = legs(FIXTURE, 1).unwrap();
    all.extend(legs(FIXTURE, 2).unwrap());
    let merged = merge(all);
    assert_eq!(merged.len(), 2);
    for leg in merged {
        let mut m = leg.messages.clone();
        m.sort_unstable();
        assert_eq!(m, vec![1, 2]);
    }
}

#[test]
fn different_train_numbers_never_merge() {
    let other = FIXTURE.replace("ICE 9998", "ICE 1111");
    let all = merge(
        legs(&other, 1)
            .unwrap()
            .into_iter()
            .chain(legs(FIXTURE, 2).unwrap())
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
    assert!(legs("[]", 1).unwrap().is_empty());
    assert!(legs("not json", 1).is_err());
}

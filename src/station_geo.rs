//! Where stations are, by name, once looked up (Transitous's geocoder, the
//! same look-up live status uses to find the boarding stop). A ticket that
//! gives no coordinates, as DB's do not, still lets the screen see the phone is
//! at the station, and the planner skip the look-up.

use std::collections::HashMap;

use anyhow::Result;
use sqlx::MySqlPool;

use crate::itinerary::{Geo, Leg};

/// A station is its name in its country (`""` where the ticket names none).
type Key = (String, String);

fn key(place: &crate::itinerary::Place) -> Key {
    (
        place.name.clone(),
        place.country.clone().unwrap_or_default(),
    )
}

/// Every station placed so far.
pub async fn known(pool: &MySqlPool) -> Result<HashMap<Key, Geo>> {
    let rows: Vec<(String, String, f64, f64)> =
        sqlx::query_as("SELECT name, country, lat, lon FROM station_geo")
            .fetch_all(pool)
            .await?;
    Ok(rows
        .into_iter()
        .map(|(name, country, lat, lon)| ((name, country), Geo { lat, lon }))
        .collect())
}

pub async fn remember(pool: &MySqlPool, place: &crate::itinerary::Place, at: Geo) -> Result<()> {
    let (name, country) = key(place);
    sqlx::query("REPLACE INTO station_geo (name, country, lat, lon) VALUES (?, ?, ?, ?)")
        .bind(name)
        .bind(country)
        .bind(at.lat)
        .bind(at.lon)
        .execute(pool)
        .await?;
    Ok(())
}

/// Places the stations of `legs` that came without coordinates, where known.
pub fn fill(legs: &mut [Leg], known: &HashMap<Key, Geo>) {
    for leg in legs {
        for place in [leg.from.as_mut(), leg.to.as_mut()].into_iter().flatten() {
            if place.geo.is_none() {
                place.geo = known.get(&key(place)).copied();
            }
        }
    }
}

//! Where stations are, by name, once looked up (Transitous's geocoder, the
//! same look-up live status uses to find the boarding stop). A ticket that
//! gives no coordinates, as DB's do not, still lets the card see the phone is
//! at the station, and the planner skip the look-up.

use std::collections::HashMap;

use anyhow::Result;
use sqlx::MySqlPool;

use crate::itinerary::{Geo, Leg};

/// Every station placed so far, by name.
pub async fn known(pool: &MySqlPool) -> Result<HashMap<String, Geo>> {
    let rows: Vec<(String, f64, f64)> = sqlx::query_as("SELECT name, lat, lon FROM station_geo")
        .fetch_all(pool)
        .await?;
    Ok(rows
        .into_iter()
        .map(|(name, lat, lon)| (name, Geo { lat, lon }))
        .collect())
}

pub async fn remember(pool: &MySqlPool, name: &str, at: Geo) -> Result<()> {
    sqlx::query("REPLACE INTO station_geo (name, lat, lon) VALUES (?, ?, ?)")
        .bind(name)
        .bind(at.lat)
        .bind(at.lon)
        .execute(pool)
        .await?;
    Ok(())
}

/// Places the stations of `legs` that came without coordinates, where known.
pub fn fill(legs: &mut [Leg], known: &HashMap<String, Geo>) {
    for leg in legs {
        for place in [leg.from.as_mut(), leg.to.as_mut()].into_iter().flatten() {
            if place.geo.is_none() {
                place.geo = known.get(&place.name).copied();
            }
        }
    }
}

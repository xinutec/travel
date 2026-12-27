//! The owner's itinerary as stored: every message's extraction merged into
//! legs, with each leg's last known status joined on.

use std::collections::HashMap;

use anyhow::{Context, Result};
use chrono::{NaiveDateTime, Utc};
use sqlx::MySqlPool;

use crate::itinerary::{self, Leg};
use crate::status::Status;

/// Every leg, merged, without status.
pub async fn legs(pool: &MySqlPool, user_id: &str) -> Result<Vec<Leg>> {
    let rows: Vec<(crate::ids::SourceMessageId, String, NaiveDateTime)> = sqlx::query_as(
        "SELECT id, extracted, received_at FROM source_message \
         WHERE user_id = ? AND extracted IS NOT NULL AND extracted <> '[]'",
    )
    .bind(user_id)
    .fetch_all(pool)
    .await?;
    let mut all = Vec::new();
    for (id, json, received) in &rows {
        // Checked to be a JSON array when written: one that no longer reads
        // is a fault to report, not an empty trip.
        all.extend(
            itinerary::legs_issued(json, *id, received.and_utc())
                .with_context(|| format!("stored extraction of message {id}"))?,
        );
    }
    // Tickets fetched from links in the mail, cited by the message they came from.
    let docs: Vec<(crate::ids::SourceMessageId, String, NaiveDateTime)> = sqlx::query_as(
        "SELECT message_id, extracted, fetched_at FROM document \
         WHERE user_id = ? AND extracted IS NOT NULL AND extracted <> '[]'",
    )
    .bind(user_id)
    .fetch_all(pool)
    .await?;
    for (id, json, fetched) in &docs {
        all.extend(
            itinerary::legs_issued(json, *id, fetched.and_utc())
                .with_context(|| format!("stored extraction of a document of message {id}"))?,
        );
    }
    Ok(itinerary::merge(all))
}

/// The last status read for each leg key.
pub async fn statuses(pool: &MySqlPool, user_id: &str) -> Result<HashMap<String, Status>> {
    let rows: Vec<(String, String)> = sqlx::query_as(
        "SELECT leg_key, status FROM leg_status WHERE user_id = ? AND status IS NOT NULL",
    )
    .bind(user_id)
    .fetch_all(pool)
    .await?;
    rows.into_iter()
        .map(|(k, json)| {
            let s = serde_json::from_str(&json).with_context(|| format!("stored status of {k}"))?;
            Ok((k, s))
        })
        .collect()
}

/// Every leg with its status.
pub async fn itinerary(pool: &MySqlPool, user_id: &str) -> Result<Vec<Leg>> {
    let mut all = legs(pool, user_id).await?;
    crate::station_geo::fill(&mut all, &crate::station_geo::known(pool).await?);
    let pos = crate::position::last(pool, user_id).await?;
    let mut known = statuses(pool, user_id).await?;
    let mut leaves = crate::leave::stored(pool, user_id).await?;
    let mut homes = crate::homeward::stored(pool, user_id).await?;
    for leg in &mut all {
        // An operator's email and Transitous can both speak.
        let looked_up = leg.key().and_then(|k| known.remove(&k));
        leg.status = crate::status::newer(leg.status.take(), looked_up);
        leg.be_there = crate::be_there::be_there(leg);
        leg.leave = leg.key().and_then(|k| leaves.remove(&k));
        leg.home_way = leg.key().and_then(|k| homes.remove(&k)).map(|mut w| {
            w.until = crate::leave::arrives(leg).map(|e| e + crate::homeward::AFTER);
            w
        });
        leg.here_until =
            crate::leave::here(leg, pos, Utc::now()).map(|t| t + crate::leave::FRESH_NEAR);
    }
    crate::walks::attach(&mut all, &crate::walks::known(pool).await?);
    crate::change::attach(&mut all);
    let home = crate::saved::get(pool, user_id, crate::saved::Role::Home).await?;
    crate::away::name(&mut all, home.map(|h| h.geo()));
    Ok(all)
}

//! What is long past goes. A leave plan or a way home is planned again every
//! few minutes while its leg is near, so one untouched for [`KEEP_PLANS`] is
//! for a trip that is over; the history is kept for [`KEEP_HISTORY`]. Walks
//! and station places stay: they are facts about places, not about a trip,
//! and asked for once.

use anyhow::Result;
use chrono::{DateTime, Duration, Utc};
use sqlx::MySqlPool;

/// How long a plan nobody planned again is kept.
pub const KEEP_PLANS: Duration = Duration::days(30);

/// How long the history is kept: a season of commutes, about a megabyte for
/// each weekday.
pub const KEEP_HISTORY: Duration = Duration::days(90);

/// Drops what is past its keeping at `now`; how many rows went.
pub async fn old(pool: &MySqlPool, now: DateTime<Utc>) -> Result<u64> {
    let mut gone = 0;
    for (sql, keep) in [
        ("DELETE FROM leg_leave WHERE planned_at < ?", KEEP_PLANS),
        ("DELETE FROM leg_home WHERE planned_at < ?", KEEP_PLANS),
        ("DELETE FROM history WHERE at < ?", KEEP_HISTORY),
    ] {
        gone += sqlx::query(sql)
            .bind((now - keep).naive_utc())
            .execute(pool)
            .await?
            .rows_affected();
    }
    Ok(gone)
}

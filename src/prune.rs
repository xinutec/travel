//! Plans for legs long past go. A leave plan or a way home is planned again
//! every few minutes while its leg is near, so one untouched for [`KEEP`] is
//! for a trip that is over. Walks and station places stay: they are facts
//! about places, not about a trip, and asked for once.

use anyhow::Result;
use chrono::{DateTime, Duration, Utc};
use sqlx::MySqlPool;

/// How long a plan nobody planned again is kept.
pub const KEEP: Duration = Duration::days(30);

/// Drops the plans untouched since `now - KEEP`; how many went.
pub async fn plans(pool: &MySqlPool, now: DateTime<Utc>) -> Result<u64> {
    let before = (now - KEEP).naive_utc();
    let mut gone = 0;
    for sql in [
        "DELETE FROM leg_leave WHERE planned_at < ?",
        "DELETE FROM leg_home WHERE planned_at < ?",
    ] {
        gone += sqlx::query(sql)
            .bind(before)
            .execute(pool)
            .await?
            .rows_affected();
    }
    Ok(gone)
}

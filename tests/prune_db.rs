//! Plans for legs long past go, and old history; a plan still being made
//! stays. Needs the gate's MariaDB.

mod common;
mod history_rows;

use chrono::{Duration, Utc};

const OWNER: &str = "prune-owner";

#[tokio::test]
async fn a_plan_untouched_for_a_month_goes_and_a_fresh_one_stays() {
    let (pool, _guard) = common::setup(OWNER).await;
    let now = Utc::now();
    let old = (now - Duration::days(31)).naive_utc();
    let fresh = (now - Duration::minutes(5)).naive_utc();
    sqlx::query("INSERT INTO leg_leave (user_id, leg_key, plan, planned_at) VALUES (?, 'Train|OLD|2000-01-01|1', NULL, ?)")
        .bind(OWNER)
        .bind(old)
        .execute(&pool)
        .await
        .unwrap();
    sqlx::query("INSERT INTO leg_leave (user_id, leg_key, plan, planned_at) VALUES (?, 'Train|NEW|2099-01-01|2', NULL, ?)")
        .bind(OWNER)
        .bind(fresh)
        .execute(&pool)
        .await
        .unwrap();
    sqlx::query("INSERT INTO leg_home (user_id, leg_key, plan, planned_at) VALUES (?, 'Train|OLD|2000-01-01|1', NULL, ?)")
        .bind(OWNER)
        .bind(old)
        .execute(&pool)
        .await
        .unwrap();
    for days in [91, 89] {
        sqlx::query("INSERT INTO history (user_id, at, kind, subject, entry) VALUES (?, ?, 'commute', ?, '{}')")
            .bind(OWNER)
            .bind((now - Duration::days(days)).naive_utc())
            .bind(days.to_string())
            .execute(&pool)
            .await
            .unwrap();
    }
    assert_eq!(travel::prune::old(&pool, now).await.unwrap(), 3);
    let left: Vec<String> = sqlx::query_scalar(
        "SELECT leg_key FROM leg_leave WHERE user_id = ? UNION ALL \
         SELECT leg_key FROM leg_home WHERE user_id = ?",
    )
    .bind(OWNER)
    .bind(OWNER)
    .fetch_all(&pool)
    .await
    .unwrap();
    assert_eq!(left, ["Train|NEW|2099-01-01|2"]);
    let kept = history_rows::history(&pool, OWNER, "commute").await;
    assert_eq!(kept.len(), 1);
    assert_eq!(kept[0].0, "89");
}

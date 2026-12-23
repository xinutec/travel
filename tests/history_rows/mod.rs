//! Reading back what the loop added to the history.

use sqlx::MySqlPool;

/// What the history holds of `kind` for `user`, oldest first: the subject and
/// the entry.
pub async fn history(pool: &MySqlPool, user: &str, kind: &str) -> Vec<(String, serde_json::Value)> {
    let rows: Vec<(String, String)> = sqlx::query_as(
        "SELECT subject, entry FROM history WHERE user_id = ? AND kind = ? ORDER BY id",
    )
    .bind(user)
    .bind(kind)
    .fetch_all(pool)
    .await
    .unwrap();
    rows.into_iter()
        .map(|(s, e)| (s, serde_json::from_str(&e).unwrap()))
        .collect()
}

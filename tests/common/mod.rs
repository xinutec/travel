//! Shared DB-test setup.
//!
//! Each `#[tokio::test]` runs on its OWN runtime, so a pool can't be shared
//! across tests — connections created on one test's runtime die when that
//! runtime shuts down, and a later test using them just hangs. So every test
//! gets its own pool, and the DB tests run one at a time behind one lock, which
//! also keeps the (idempotent) migrations from racing.
//!
//! ⚠ **A missing database FAILS rather than skips.** The queries are runtime
//! strings, so these tests are the only check on the SQL; a skip would let it
//! go unchecked and look green.

use sqlx::MySqlPool;
use tokio::sync::{Mutex, MutexGuard};
use travel::db;

static LOCK: Mutex<()> = Mutex::const_new(());

/// Exclusive DB access, connected and migrated, with `user`'s rows wiped. Keep
/// the guard alive for the whole test (`let (pool, _guard) = …`).
pub async fn setup(user: &str) -> (MySqlPool, MutexGuard<'static, ()>) {
    let url = std::env::var("TRAVEL_TEST_DATABASE_URL").unwrap_or_else(|_| {
        panic!(
            "TRAVEL_TEST_DATABASE_URL is unset, and these tests are the only check on \
             the SQL — so this is a failure rather than a skip.\n\
             \n\
             Run the whole gate, which supplies a throwaway MariaDB itself:\n\
             \x20   nix run ../dev-lint#gate -- . gate.json"
        )
    });
    let guard = LOCK.lock().await;
    let pool = db::connect(&url).await.expect("connect test DB");
    db::migrate(&pool).await.expect("migrate test DB");
    clean(&pool, user).await;
    (pool, guard)
}

/// Every row this user owns.
pub async fn clean(pool: &MySqlPool, user: &str) {
    for sql in [
        "DELETE FROM source_message WHERE user_id = ?",
        "DELETE FROM gmail_account WHERE user_id = ?",
        "DELETE FROM leg_status WHERE user_id = ?",
        "DELETE FROM document WHERE user_id = ?",
        "DELETE FROM sessions WHERE user_id = ?",
        "DELETE FROM last_position WHERE user_id = ?",
        "DELETE FROM leg_leave WHERE user_id = ?",
        "DELETE FROM leg_home WHERE user_id = ?",
        "DELETE FROM saved_place WHERE user_id = ?",
        "DELETE FROM commute WHERE user_id = ?",
        "DELETE FROM history WHERE user_id = ?",
    ] {
        sqlx::query(sql).bind(user).execute(pool).await.unwrap();
    }
}

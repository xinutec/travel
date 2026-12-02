//! Boot-time config guards. These lock two security invariants that `Config::from_env`
//! enforces, tested through the crate's public validators (env-var-driven `from_env`
//! itself is racy + unsafe to exercise under edition 2024's `set_var`).

use travel::config::{
    DEFAULT_GMAIL_QUERY, MIN_SESSION_SECRET_LEN, check_dev_login_safe, check_session_secret,
    gmail_from,
};

#[test]
fn session_secret_rejects_short_keys() {
    assert!(check_session_secret("").is_err());
    assert!(check_session_secret("short").is_err());
    // One below the boundary fails; exactly the boundary passes.
    assert!(check_session_secret(&"x".repeat(MIN_SESSION_SECRET_LEN - 1)).is_err());
    assert!(check_session_secret(&"x".repeat(MIN_SESSION_SECRET_LEN)).is_ok());
    assert!(check_session_secret(&"x".repeat(64)).is_ok());
}

#[test]
fn dev_login_bypass_refused_only_with_static_serving() {
    // Dev: bypass on, no static bundle → allowed.
    assert!(check_dev_login_safe(Some("user"), None).is_ok());
    // Prod: bypass on WHILE serving the bundle → refuse to boot.
    assert!(check_dev_login_safe(Some("user"), Some("/srv/www")).is_err());
    // Prod with the bypass unset is fine; so is bare API-only dev.
    assert!(check_dev_login_safe(None, Some("/srv/www")).is_ok());
    assert!(check_dev_login_safe(None, None).is_ok());
}

fn lookup<'a>(pairs: &'a [(&'a str, &'a str)]) -> impl Fn(&str) -> Option<String> + 'a {
    move |k| {
        pairs
            .iter()
            .find(|(n, _)| *n == k)
            .map(|(_, v)| v.to_string())
    }
}

const ALL: [(&str, &str); 4] = [
    ("GMAIL_OWNER", "owner"),
    ("GOOGLE_CLIENT_ID", "id"),
    ("GOOGLE_CLIENT_SECRET", "secret"),
    ("GOOGLE_REFRESH_TOKEN", "token"),
];

#[test]
fn gmail_is_all_four_settings_or_none() {
    assert!(gmail_from(lookup(&[])).unwrap().is_none());
    let g = gmail_from(lookup(&ALL)).unwrap().expect("linked");
    assert_eq!(
        (
            g.owner.as_str(),
            g.client_id.as_str(),
            g.client_secret.as_str(),
            g.refresh_token.as_str()
        ),
        ("owner", "id", "secret", "token")
    );
    assert_eq!(g.query, DEFAULT_GMAIL_QUERY);
    assert_eq!(g.backfill_days, 365);
    // Each one missing alone is refused, by name.
    for (name, _) in ALL {
        let some: Vec<_> = ALL.iter().filter(|(n, _)| *n != name).copied().collect();
        let err = gmail_from(lookup(&some)).unwrap_err().to_string();
        assert!(err.contains(name), "{err}");
    }
    // Blank counts as unset.
    let mut blank = ALL;
    blank[3].1 = "  ";
    assert!(gmail_from(lookup(&blank)).is_err());
}

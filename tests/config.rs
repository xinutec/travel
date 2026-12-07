//! Boot-time config guards. These lock two security invariants that `Config::from_env`
//! enforces, tested through the crate's public validators (env-var-driven `from_env`
//! itself is racy + unsafe to exercise under edition 2024's `set_var`).

use travel::config::{
    DEFAULT_GMAIL_QUERY, GmailEnv, MIN_SESSION_SECRET_LEN, check_dev_login_safe,
    check_session_secret, gmail_from,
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

fn all() -> GmailEnv {
    GmailEnv {
        owner: Some("owner".into()),
        client_id: Some("id".into()),
        client_secret: Some("secret".into()),
        refresh_token: Some("token".into()),
        ..GmailEnv::default()
    }
}

#[test]
fn gmail_is_all_four_settings_or_none() {
    assert!(gmail_from(GmailEnv::default()).unwrap().is_none());
    let g = gmail_from(all()).unwrap().expect("linked");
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
    type Unset = fn(&mut GmailEnv);
    let without: [(&str, Unset); 4] = [
        ("GMAIL_OWNER", |e| e.owner = None),
        ("GOOGLE_CLIENT_ID", |e| e.client_id = None),
        ("GOOGLE_CLIENT_SECRET", |e| e.client_secret = None),
        ("GOOGLE_REFRESH_TOKEN", |e| e.refresh_token = None),
    ];
    for (name, drop) in without {
        let mut e = all();
        drop(&mut e);
        let err = gmail_from(e).unwrap_err().to_string();
        assert!(err.contains(name), "{err}");
    }
}

#[test]
fn gmail_backfill_must_be_a_number_of_days() {
    let e = GmailEnv {
        backfill_days: Some("a year".into()),
        ..all()
    };
    assert!(gmail_from(e).is_err());
}

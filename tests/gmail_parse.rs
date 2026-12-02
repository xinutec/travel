//! Gmail's `format=raw` answer and the headers read from a stored message.

use travel::gmail::{is_rate_limited, parse_raw, sender_and_subject};

const MESSAGE: &[u8] = b"From: Example Rail <tickets@rail.example>\r\n\
Subject: =?UTF-8?B?WW91ciB0aWNrZXRzIOKAkyBQYXJpcw==?=\r\n\
Content-Type: text/plain\r\n\
\r\n\
Hello.\r\n";

#[test]
fn raw_is_base64url_and_internal_date_is_epoch_millis() {
    use base64::Engine as _;
    let raw = base64::engine::general_purpose::URL_SAFE.encode(MESSAGE);
    let body = format!(r#"{{"id":"abc","raw":"{raw}","internalDate":"1890000000000"}}"#);
    let m = parse_raw("abc", &body).unwrap();
    assert_eq!(m.raw, MESSAGE);
    assert_eq!(m.received_at.timestamp(), 1_890_000_000);
}

#[test]
fn unpadded_base64_is_read_too() {
    use base64::Engine as _;
    let raw = base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(b"x");
    let body = format!(r#"{{"raw":"{raw}","internalDate":"0"}}"#);
    assert_eq!(parse_raw("x", &body).unwrap().raw, b"x");
}

#[test]
fn a_bad_date_is_an_error_not_a_guess() {
    let body = r#"{"raw":"eA","internalDate":"soon"}"#;
    assert!(parse_raw("x", body).is_err());
}

#[test]
fn the_subject_is_decoded() {
    let (sender, subject) = sender_and_subject(MESSAGE);
    assert_eq!(sender, "Example Rail <tickets@rail.example>");
    assert_eq!(subject, "Your tickets – Paris");
}

#[test]
fn a_rate_limit_is_waited_out_and_a_refusal_is_not() {
    // The answer Gmail gave travel's first backfill, trimmed.
    let quota = r#"{"error":{"code":403,"message":"Quota exceeded for quota metric 'Total Query Cost'","errors":[{"reason":"rateLimitExceeded"}],"status":"PERMISSION_DENIED","details":[{"reason":"RATE_LIMIT_EXCEEDED"}]}}"#;
    assert!(is_rate_limited(403, quota));
    assert!(is_rate_limited(429, ""));
    let denied = r#"{"error":{"code":403,"errors":[{"reason":"insufficientPermissions"}]}}"#;
    assert!(!is_rate_limited(403, denied));
    assert!(!is_rate_limited(404, quota));
}

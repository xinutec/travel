//! kitinerary's barcode tokens, one of each shape its live output has held
//! (docs/design/tickets.md); the payloads are invented.

use travel::token::{TokenFormat, parse};

fn check(token: &str, format: TokenFormat, payload: &str, binary: bool) {
    let t = parse(token).unwrap_or_else(|| panic!("{token}: nothing"));
    assert_eq!(
        (t.format, t.payload.as_str(), t.binary),
        (format, payload, binary),
        "{token}"
    );
}

#[test]
fn every_format_seen_in_the_mail_parses() {
    check(
        "aztecCode:M1TEST/TRAVELLER",
        TokenFormat::Aztec,
        "M1TEST/TRAVELLER",
        false,
    );
    check("aztecbin:AAECAw==", TokenFormat::Aztec, "AAECAw==", true);
    check("pdf417:TEST 0001", TokenFormat::Pdf417, "TEST 0001", false);
    check("qrcodebin:CgQIAQ==", TokenFormat::Qr, "CgQIAQ==", true);
    check("qrCode:TEST", TokenFormat::Qr, "TEST", false);
}

#[test]
fn the_rest_of_kitineraries_table() {
    check("barcode128:12345", TokenFormat::Code128, "12345", false);
    check("dataMatrix:X", TokenFormat::DataMatrix, "X", false);
    check("pdf417bin:AA==", TokenFormat::Pdf417, "AA==", true);
    check("code39:ABC", TokenFormat::Code39, "ABC", false);
    check(
        "ean13:4006381333931",
        TokenFormat::Ean13,
        "4006381333931",
        false,
    );
    check("itf:1234", TokenFormat::Itf, "1234", false);
    check("codabar:A1234B", TokenFormat::Codabar, "A1234B", false);
    // `aztec:` is text Aztec too, as kitinerary reads it.
    check("aztec:TEST", TokenFormat::Aztec, "TEST", false);
}

#[test]
fn a_payload_keeps_its_own_colons() {
    check("aztecCode:A:B:C", TokenFormat::Aztec, "A:B:C", false);
}

#[test]
fn binary_only_where_the_symbology_takes_it() {
    // kitinerary has no binary Code 128: the token is not one it knows.
    check(
        "barcode128bin:AA==",
        TokenFormat::Unknown,
        "barcode128bin:AA==",
        false,
    );
}

#[test]
fn a_link_and_an_unknown_prefix_are_kept_whole() {
    check(
        "https://example.org/t/1",
        TokenFormat::Link,
        "https://example.org/t/1",
        false,
    );
    check(
        "maxicode:TEST",
        TokenFormat::Unknown,
        "maxicode:TEST",
        false,
    );
    assert_eq!(parse("  "), None);
}

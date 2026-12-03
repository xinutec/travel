//! A ticket's barcode as kitinerary writes it: `<format>:<payload>`, or
//! `<format>bin:<base64>` for a binary payload (docs/design/tickets.md).
//!
//! The table mirrors kitinerary's `src/lib/datatypes/token.cpp`, in its order:
//! a prefix matches case-insensitively, then `:` gives text and `bin:` gives
//! base64, but only where the symbology takes binary. `aztecCode` comes before
//! `aztec`, which kitinerary accepts as binary Aztec ("for historic reasons").

use serde::Serialize;
use ts_rs::TS;

/// The symbology a scanner expects.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, TS)]
#[serde(rename_all = "snake_case")]
#[ts(export)]
pub enum TokenFormat {
    Qr,
    Aztec,
    Code128,
    DataMatrix,
    Pdf417,
    Code39,
    Ean13,
    Itf,
    Codabar,
    /// A web address to open, not a code to show.
    Link,
    /// A prefix kitinerary does not know either: kept, shown as text.
    Unknown,
}

/// One barcode of a ticket.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, TS)]
#[ts(export)]
pub struct Token {
    pub format: TokenFormat,
    /// The code's content; base64 of its bytes when `binary`.
    pub payload: String,
    pub binary: bool,
}

/// kitinerary's prefixes: name, format, whether `bin:` is accepted.
const TABLE: [(&str, TokenFormat, bool); 10] = [
    ("qrCode", TokenFormat::Qr, true),
    ("aztecCode", TokenFormat::Aztec, false),
    ("aztec", TokenFormat::Aztec, true),
    ("barcode128", TokenFormat::Code128, false),
    ("datamatrix", TokenFormat::DataMatrix, false),
    ("pdf417", TokenFormat::Pdf417, true),
    ("code39", TokenFormat::Code39, false),
    ("ean13", TokenFormat::Ean13, false),
    ("itf", TokenFormat::Itf, false),
    ("codabar", TokenFormat::Codabar, false),
];

/// Strips `prefix` from the start of `s`, ignoring ASCII case.
fn after<'a>(s: &'a str, prefix: &str) -> Option<&'a str> {
    let head = s.get(..prefix.len())?;
    head.eq_ignore_ascii_case(prefix)
        .then(|| &s[prefix.len()..])
}

/// A token as kitinerary wrote it; `None` only for an empty one.
pub fn parse(token: &str) -> Option<Token> {
    let token = token.trim();
    if token.is_empty() {
        return None;
    }
    for (name, format, takes_binary) in TABLE {
        let Some(rest) = after(token, name) else {
            continue;
        };
        if let Some(text) = rest.strip_prefix(':') {
            return Some(Token {
                format,
                payload: text.to_string(),
                binary: false,
            });
        }
        if takes_binary && let Some(b64) = after(rest, "bin:") {
            return Some(Token {
                format,
                payload: b64.to_string(),
                binary: true,
            });
        }
    }
    let format = if after(token, "http").is_some() {
        TokenFormat::Link
    } else {
        TokenFormat::Unknown
    };
    Some(Token {
        format,
        payload: token.to_string(),
        binary: false,
    })
}

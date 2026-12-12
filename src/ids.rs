//! Row ids as types of their own, so one kind cannot be passed for another.

/// A `source_message` row's id: a plain number in SQL, on the wire and in TS.
#[derive(
    Clone,
    Copy,
    Debug,
    PartialEq,
    Eq,
    PartialOrd,
    Ord,
    Hash,
    sqlx::Type,
    serde::Serialize,
    serde::Deserialize,
    ts_rs::TS,
)]
#[sqlx(transparent)]
#[ts(type = "number")]
pub struct SourceMessageId(pub u64);

impl std::fmt::Display for SourceMessageId {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        self.0.fmt(f)
    }
}

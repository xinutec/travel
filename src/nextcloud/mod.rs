//! Nextcloud integration. One boundary only — identity (login). travel
//! never writes to NC and stores no NC tokens; the access token is used once at
//! login to read `{id, displayname}` and discarded.

pub mod identity;

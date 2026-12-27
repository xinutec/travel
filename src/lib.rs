//! travel's backend library: the owner's booking mail read from Gmail, what
//! kitinerary finds in it, and the itinerary built from that. The binary
//! (`src/main.rs`) is a thin wrapper; tests live in `tests/`.

pub mod airports;
pub mod alerts;
pub mod away;
pub mod be_there;
pub mod booking;
pub mod change;
pub mod commute;
pub mod config;
pub mod db;
pub mod documents;
pub mod error;
pub mod eurostar;
pub mod extract;
pub mod gmail;
pub mod health;
pub mod history;
pub mod homeward;
pub mod html;
pub mod ids;
pub mod itinerary;
pub mod leave;
pub mod nextcloud;
pub mod pending_login;
pub mod position;
pub mod prune;
pub mod routes;
pub mod saved;
pub mod session;
pub mod sncf;
pub mod state;
pub mod station_geo;
pub mod stations;
pub mod status;
pub mod swiss;
pub mod tfl;
pub mod token;
pub mod towns;
pub mod trainline;
pub mod trips;
pub mod walks;

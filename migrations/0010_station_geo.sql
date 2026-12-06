-- Where a station is, looked up by name once (src/station_geo.rs): a
-- ticket that gives no coordinates still lets the card see the phone is there.
CREATE TABLE IF NOT EXISTS station_geo (
    name VARCHAR(255) NOT NULL PRIMARY KEY,
    lat DOUBLE NOT NULL,
    lon DOUBLE NOT NULL
);

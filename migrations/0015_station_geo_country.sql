-- A station is its name in its country: two of one name in two countries
-- must not share coordinates (src/station_geo.rs). Unknown country is ''.
ALTER TABLE station_geo ADD COLUMN IF NOT EXISTS country VARCHAR(8) NOT NULL DEFAULT '';
ALTER TABLE station_geo DROP PRIMARY KEY, ADD PRIMARY KEY (name, country);

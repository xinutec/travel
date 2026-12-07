-- The commute once under way (src/commute.rs): where the day's station is,
-- how far along the owner is (at the start, on the way, at the station,
-- aboard), and when they left. Added columns only: the pod being replaced
-- reads none of them.
ALTER TABLE commute
    ADD COLUMN IF NOT EXISTS station_lat DOUBLE NULL,
    ADD COLUMN IF NOT EXISTS station_lon DOUBLE NULL,
    ADD COLUMN IF NOT EXISTS phase VARCHAR(8) NULL,
    ADD COLUMN IF NOT EXISTS left_at DATETIME NULL;

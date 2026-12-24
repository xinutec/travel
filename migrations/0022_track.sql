-- Telling a ride from a walk (src/position.rs): the good fix before the
-- newest. And since when the owner has been at the day's station
-- (src/commute/). Added columns only: the pod being replaced reads none.
ALTER TABLE last_position
    ADD COLUMN IF NOT EXISTS before_lat DOUBLE NULL,
    ADD COLUMN IF NOT EXISTS before_lon DOUBLE NULL,
    ADD COLUMN IF NOT EXISTS before_at DATETIME NULL,
    ADD COLUMN IF NOT EXISTS before_accuracy DOUBLE NULL;
ALTER TABLE commute
    ADD COLUMN IF NOT EXISTS there_since DATETIME NULL;

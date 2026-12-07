-- The commute both ways (src/commute.rs): per user and way, the day's
-- station, the owner's walk to it (from health, kept for hours), and the plan
-- the minute loop last made. `morning` (0017) was the way to work alone; it
-- stays one release, so the pod being replaced finds its table, then goes.
CREATE TABLE IF NOT EXISTS commute (
    user_id VARCHAR(64) NOT NULL,
    bound VARCHAR(8) NOT NULL,
    station VARCHAR(32) NULL,
    station_name VARCHAR(255) NULL,
    station_day DATE NULL,
    walk LONGTEXT NULL,
    walk_at DATETIME NULL,
    plan LONGTEXT NULL,
    planned_at DATETIME NULL,
    PRIMARY KEY (user_id, bound)
);

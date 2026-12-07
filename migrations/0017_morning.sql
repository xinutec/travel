-- The working morning (src/morning.rs): the day's station, the owner's walk
-- to it (from health, kept for hours), and the plan the minute loop last made
-- while the owner was at home. One row per user.
CREATE TABLE IF NOT EXISTS morning (
    user_id VARCHAR(64) NOT NULL PRIMARY KEY,
    station VARCHAR(32) NULL,
    station_name VARCHAR(255) NULL,
    station_day DATE NULL,
    walk LONGTEXT NULL,
    walk_at DATETIME NULL,
    plan LONGTEXT NULL,
    planned_at DATETIME NULL
);

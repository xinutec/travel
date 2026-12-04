-- When to leave for a journey's first train, as last planned from the
-- owner's position (src/leave.rs, JSON). The position itself is not kept here.
CREATE TABLE IF NOT EXISTS leg_leave (
    user_id VARCHAR(64) NOT NULL,
    leg_key VARCHAR(255) NOT NULL,
    -- NULL: planned, and nothing to say (there already, or no way in time).
    plan LONGTEXT NULL,
    planned_at DATETIME NOT NULL,
    PRIMARY KEY (user_id, leg_key)
);

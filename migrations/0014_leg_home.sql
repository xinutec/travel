-- The way home after a journey's last train, as last planned (src/homeward.rs,
-- JSON); NULL once home, or where no way was found.
CREATE TABLE IF NOT EXISTS leg_home (
    user_id VARCHAR(64) NOT NULL,
    leg_key VARCHAR(255) NOT NULL,
    plan LONGTEXT NULL,
    planned_at DATETIME NOT NULL,
    PRIMARY KEY (user_id, leg_key)
);

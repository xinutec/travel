-- What the minute loop saw, planned and told (src/history.rs), appended and
-- never changed: `subject` is a leg's key or a commute's way, `entry` the
-- kind's own JSON. No position in it, only distances. Pruned by age.
CREATE TABLE IF NOT EXISTS history (
    id BIGINT UNSIGNED NOT NULL AUTO_INCREMENT PRIMARY KEY,
    user_id VARCHAR(64) NOT NULL,
    at DATETIME NOT NULL,
    kind VARCHAR(16) NOT NULL,
    subject VARCHAR(255) NOT NULL,
    entry LONGTEXT NOT NULL,
    KEY user_at (user_id, at),
    KEY at (at)
);

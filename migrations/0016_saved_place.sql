-- The owner's own places, as they set them in Settings (src/saved.rs): home,
-- where the way home after a last train goes, and work, where the weekday
-- morning goes. Never inferred. Home moves over from its own table.
CREATE TABLE IF NOT EXISTS saved_place (
    user_id VARCHAR(64) NOT NULL,
    role VARCHAR(8) NOT NULL,
    label VARCHAR(255) NOT NULL,
    lat DOUBLE NOT NULL,
    lon DOUBLE NOT NULL,
    PRIMARY KEY (user_id, role)
);

INSERT INTO saved_place (user_id, role, label, lat, lon)
SELECT user_id, 'home', label, lat, lon FROM home;

DROP TABLE home;

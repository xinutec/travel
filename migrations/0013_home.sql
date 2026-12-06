-- Where the owner lives, as they set it in Settings (src/home.rs): the way
-- home after a journey's last train is planned to it.
CREATE TABLE IF NOT EXISTS home (
    user_id VARCHAR(64) NOT NULL PRIMARY KEY,
    label VARCHAR(255) NOT NULL,
    lat DOUBLE NOT NULL,
    lon DOUBLE NOT NULL
);

-- Where the owner last was, from OwnTracks through health's proxy
-- (src/routes/position.rs): only the newest fix, to say when to leave.
CREATE TABLE IF NOT EXISTS last_position (
    user_id VARCHAR(64) NOT NULL PRIMARY KEY,
    lat DOUBLE NOT NULL,
    lon DOUBLE NOT NULL,
    -- When the phone took the fix, UTC.
    taken_at DATETIME NOT NULL,
    accuracy DOUBLE NULL
);

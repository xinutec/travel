-- How each booked train is running (src/status/). One row per leg, by the
-- leg's key (kind, booking, day, train number), which survives re-reading the
-- mail. Rewritten by every look-up; nothing here is the record of a booking.
CREATE TABLE IF NOT EXISTS leg_status (
    user_id    VARCHAR(255) NOT NULL,
    leg_key    VARCHAR(255) NOT NULL,
    -- The run Transitous named, once its timetable matched the booking.
    trip_id    VARCHAR(512) NULL,
    stop_id    VARCHAR(512) NULL,
    -- The last status read (JSON `status::Status`); kept when a later look-up fails.
    status     LONGTEXT     NULL,
    -- The last look-up, whatever it found.
    checked_at DATETIME     NOT NULL,
    -- Why the last look-up failed; NULL when it did not.
    error      TEXT         NULL,
    PRIMARY KEY (user_id, leg_key)
) CHARACTER SET utf8mb4 COLLATE utf8mb4_unicode_ci;

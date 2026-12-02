-- travel schema, migration 0001. Applied at boot by sqlx::migrate! (src/db.rs).
-- Append-only: never change the SQL of a shipped migration; add a new file.
--
-- Times are UTC DATETIME: the pool sets `time_zone = '+00:00'` (src/db.rs).

CREATE TABLE IF NOT EXISTS sessions (
    id           CHAR(64)     NOT NULL PRIMARY KEY,
    user_id      VARCHAR(255) NOT NULL,
    display_name VARCHAR(255) NOT NULL,
    expires_at   DATETIME     NOT NULL,
    INDEX idx_sessions_expires (expires_at)
) CHARACTER SET utf8mb4 COLLATE utf8mb4_unicode_ci;

-- How far the Gmail reading has come, per owner.
CREATE TABLE IF NOT EXISTS gmail_account (
    user_id        VARCHAR(255) NOT NULL PRIMARY KEY,
    -- Received time of the newest message a COMPLETED run stored. The next run
    -- searches from a day before it. NULL until the first run finishes.
    synced_through DATETIME     NULL,
    last_sync_at   DATETIME     NULL,
    last_error     TEXT         NULL
) CHARACTER SET utf8mb4 COLLATE utf8mb4_unicode_ci;

-- Every message read, verbatim, with what kitinerary made of it. The raw
-- message is the source: a newer extractor re-reads it (src/gmail/sync.rs), and
-- the itinerary is built from `extracted` at read time, so nothing derived is
-- stored twice.
CREATE TABLE IF NOT EXISTS source_message (
    id                BIGINT UNSIGNED NOT NULL AUTO_INCREMENT PRIMARY KEY,
    user_id           VARCHAR(255)    NOT NULL,
    gmail_id          VARCHAR(64)     NOT NULL,
    received_at       DATETIME        NOT NULL,
    sender            VARCHAR(1024)   NOT NULL,
    subject           VARCHAR(2048)   NOT NULL,
    raw               LONGBLOB        NOT NULL,
    -- kitinerary's JSON-LD array; NULL until extracted.
    extracted         LONGTEXT        NULL,
    extractor_version VARCHAR(128)    NULL,
    extracted_at      DATETIME        NULL,
    -- Why extraction failed (not "found nothing": that is `[]`).
    extract_error     TEXT            NULL,
    UNIQUE KEY uq_source_message (user_id, gmail_id),
    INDEX idx_source_message_received (user_id, received_at)
) CHARACTER SET utf8mb4 COLLATE utf8mb4_unicode_ci;

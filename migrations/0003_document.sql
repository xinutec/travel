-- Ticket documents fetched by following a link in a stored message (a Wallet
-- pass from Eurostar's ticket email), kept verbatim like the message and read
-- by kitinerary the same way (src/documents.rs). The itinerary reads
-- `extracted` beside the messages'.
CREATE TABLE IF NOT EXISTS document (
    id                BIGINT UNSIGNED NOT NULL AUTO_INCREMENT PRIMARY KEY,
    user_id           VARCHAR(255)    NOT NULL,
    -- The stored message whose link this came from.
    message_id        BIGINT UNSIGNED NOT NULL,
    link              TEXT            NOT NULL,
    link_hash         CHAR(64)        NOT NULL,
    content_type      VARCHAR(255)    NULL,
    -- NULL when the fetch failed (`fetch_error` says why).
    bytes             LONGBLOB        NULL,
    fetched_at        DATETIME        NOT NULL,
    fetch_error       TEXT            NULL,
    extracted         LONGTEXT        NULL,
    extractor_version VARCHAR(128)    NULL,
    extracted_at      DATETIME        NULL,
    extract_error     TEXT            NULL,
    UNIQUE KEY uq_document_link (user_id, link_hash),
    INDEX idx_document_message (message_id)
) CHARACTER SET utf8mb4 COLLATE utf8mb4_unicode_ci;

-- The Gmail search the mark belongs to (src/gmail/sync.rs). A run with a
-- different search, a sender added, starts again from the backfill window:
-- the mark says how far THAT search has read, not this one.
ALTER TABLE gmail_account ADD COLUMN IF NOT EXISTS searched_query TEXT NULL;

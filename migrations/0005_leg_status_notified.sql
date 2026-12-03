-- What the owner was last told about a leg (src/alerts.rs, JSON): the next
-- alert compares with this, not with the last look-up, so a delay creeping a
-- minute at a time says nothing until it has moved enough to matter.
ALTER TABLE leg_status ADD COLUMN IF NOT EXISTS notified LONGTEXT NULL;

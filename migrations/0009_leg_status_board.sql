-- The run in the boarding country's own feed, when the run followed is from
-- another country's (src/status/transitous.rs pick_local): the departure is
-- read from it. NULL while none is known.
ALTER TABLE leg_status ADD COLUMN IF NOT EXISTS board_trip_id VARCHAR(512) NULL;
ALTER TABLE leg_status ADD COLUMN IF NOT EXISTS board_stop_id VARCHAR(512) NULL;

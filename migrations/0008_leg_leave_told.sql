-- The leave time the owner was told to set off at (src/leave.rs): told once,
-- again only when a later plan says to go earlier.
ALTER TABLE leg_leave ADD COLUMN IF NOT EXISTS told_for DATETIME NULL;

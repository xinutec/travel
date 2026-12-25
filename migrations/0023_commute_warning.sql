-- Warning the owner when their way is in trouble (src/commute/warn.rs): the
-- line they usually take and how long it takes, from health with the walk,
-- and what was noticed and told today. Added columns only: the pod being
-- replaced reads neither.
ALTER TABLE commute
    ADD COLUMN IF NOT EXISTS usual LONGTEXT NULL,
    ADD COLUMN IF NOT EXISTS warned LONGTEXT NULL;

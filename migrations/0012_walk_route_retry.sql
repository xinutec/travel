-- Walks were asked with Transitous's default limit (half an hour), so a
-- change across town came back with no walk (src/walks.rs now asks up to two
-- hours): ask those again.
DELETE FROM walk_route WHERE route IS NULL;

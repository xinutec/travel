-- The walk between two stations, planned once on foot (src/walks.rs, JSON);
-- NULL where no way on foot was found, so it is not asked again.
CREATE TABLE IF NOT EXISTS walk_route (
    from_name VARCHAR(255) NOT NULL,
    to_name VARCHAR(255) NOT NULL,
    route LONGTEXT NULL,
    PRIMARY KEY (from_name, to_name)
);

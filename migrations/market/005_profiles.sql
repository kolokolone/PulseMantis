CREATE TABLE indicator_profiles (
 revision INTEGER PRIMARY KEY,
 period INTEGER NOT NULL CHECK(period BETWEEN 2 AND 200),
 deviations REAL NOT NULL CHECK(deviations BETWEEN 0.1 AND 5.0),
 created_ms INTEGER NOT NULL,
 request_id TEXT UNIQUE,
 base_revision INTEGER
) STRICT;
INSERT INTO indicator_profiles VALUES(1,20,2.0,0,NULL,NULL);
ALTER TABLE indicator_checkpoints ADD COLUMN profile_revision INTEGER NOT NULL DEFAULT 1;
UPDATE indicator_checkpoints SET payload=json_set(payload,'$.revision',1);
CREATE INDEX checkpoint_revision ON indicator_checkpoints(algorithm_version,profile_revision);

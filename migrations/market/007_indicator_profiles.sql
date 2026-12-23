ALTER TABLE indicator_profiles RENAME TO indicator_profiles_legacy;
CREATE TABLE indicator_profiles (
  profile_id TEXT NOT NULL CHECK(length(profile_id) BETWEEN 1 AND 64),
  revision INTEGER NOT NULL CHECK(revision > 0),
  sma_period INTEGER NOT NULL CHECK(sma_period BETWEEN 2 AND 200),
  volume_period INTEGER NOT NULL CHECK(volume_period BETWEEN 2 AND 200),
  bollinger_period INTEGER NOT NULL CHECK(bollinger_period BETWEEN 2 AND 200),
  bollinger_deviations REAL NOT NULL CHECK(bollinger_deviations BETWEEN 0.1 AND 5.0),
  created_ms INTEGER NOT NULL,
  request_id TEXT UNIQUE,
  base_revision INTEGER,
  PRIMARY KEY(profile_id, revision)
) STRICT;
INSERT INTO indicator_profiles(profile_id,revision,sma_period,volume_period,bollinger_period,bollinger_deviations,created_ms,request_id,base_revision)
SELECT 'standard',revision,period,period,period,deviations,created_ms,request_id,base_revision
FROM indicator_profiles_legacy;
DROP TABLE indicator_profiles_legacy;

ALTER TABLE indicator_checkpoints RENAME TO indicator_checkpoints_legacy;
CREATE TABLE indicator_checkpoints (
  profile_id TEXT NOT NULL,
  instrument_id INTEGER NOT NULL REFERENCES instruments(id),
  timeframe TEXT NOT NULL,
  algorithm_version INTEGER NOT NULL,
  open_ms INTEGER NOT NULL,
  payload TEXT NOT NULL CHECK(json_valid(payload)),
  profile_revision INTEGER NOT NULL,
  PRIMARY KEY(profile_id,instrument_id,timeframe,algorithm_version)
) STRICT, WITHOUT ROWID;
INSERT INTO indicator_checkpoints(profile_id,instrument_id,timeframe,algorithm_version,open_ms,payload,profile_revision)
SELECT 'standard',instrument_id,timeframe,algorithm_version,open_ms,
  json_set(payload,'$.middle',json_extract(payload,'$.sma')),profile_revision
FROM indicator_checkpoints_legacy;
DROP TABLE indicator_checkpoints_legacy;
CREATE INDEX checkpoint_revision ON indicator_checkpoints(algorithm_version,profile_revision);

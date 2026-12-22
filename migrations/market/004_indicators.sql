CREATE TABLE indicator_checkpoints(
 instrument_id INTEGER NOT NULL REFERENCES instruments(id),
 timeframe TEXT NOT NULL, algorithm_version INTEGER NOT NULL,
 open_ms INTEGER NOT NULL, payload TEXT NOT NULL CHECK(json_valid(payload)),
 PRIMARY KEY(instrument_id,timeframe,algorithm_version)
) STRICT, WITHOUT ROWID;

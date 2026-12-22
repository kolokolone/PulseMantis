CREATE TABLE candles (
 instrument_id INTEGER NOT NULL REFERENCES instruments(id),
 timeframe TEXT NOT NULL,
 open_ms INTEGER NOT NULL,
 payload TEXT NOT NULL CHECK(json_valid(payload) AND json_extract(payload,'$.open_ms') IS open_ms),
 source TEXT NOT NULL,
 imported_ms INTEGER NOT NULL,
 PRIMARY KEY(instrument_id,timeframe,open_ms)
) STRICT, WITHOUT ROWID;

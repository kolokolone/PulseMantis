-- Candles are append-only. A replay of an equal payload must not advance revision.
CREATE TABLE candle_inventory(
 instrument_id INTEGER NOT NULL REFERENCES instruments(id),
 timeframe TEXT NOT NULL,
 first_ms INTEGER NOT NULL,
 last_ms INTEGER NOT NULL,
 imported_ms INTEGER NOT NULL,
 rows_count INTEGER NOT NULL CHECK(rows_count>0),
 payload_bytes INTEGER NOT NULL,
 revision INTEGER NOT NULL,
 PRIMARY KEY(instrument_id,timeframe)
) STRICT, WITHOUT ROWID;
INSERT INTO candle_inventory
SELECT instrument_id,timeframe,min(open_ms),max(open_ms),max(imported_ms),
 count(*),sum(length(CAST(payload AS BLOB))),count(*)
FROM candles GROUP BY instrument_id,timeframe;
CREATE TRIGGER inventory_added AFTER INSERT ON candles BEGIN
 INSERT INTO candle_inventory VALUES(NEW.instrument_id,NEW.timeframe,NEW.open_ms,NEW.open_ms,
   NEW.imported_ms,1,length(CAST(NEW.payload AS BLOB)),1)
 ON CONFLICT(instrument_id,timeframe) DO UPDATE SET
 first_ms=min(first_ms,excluded.first_ms),last_ms=max(last_ms,excluded.last_ms),
 imported_ms=max(imported_ms,excluded.imported_ms),rows_count=rows_count+1,
 payload_bytes=payload_bytes+excluded.payload_bytes,revision=revision+1;
END;

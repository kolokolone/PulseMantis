CREATE TABLE watch_commands(
 id TEXT PRIMARY KEY NOT NULL,
 venue TEXT NOT NULL REFERENCES exchange_settings(venue_id),
 symbol TEXT NOT NULL,
 timeframe TEXT NOT NULL,
 enabled INTEGER NOT NULL CHECK(enabled IN (0,1)),
 created_ms INTEGER NOT NULL
) STRICT;
CREATE TABLE watches(
 venue TEXT NOT NULL REFERENCES exchange_settings(venue_id),
 symbol TEXT NOT NULL,
 timeframe TEXT NOT NULL,
 id TEXT NOT NULL UNIQUE REFERENCES watch_commands(id),
 next_ms INTEGER NOT NULL CHECK(next_ms >= 0),
 PRIMARY KEY(venue,symbol,timeframe)
) STRICT, WITHOUT ROWID;
CREATE TRIGGER watch_audit AFTER INSERT ON watch_commands BEGIN
 INSERT INTO audit_events(timestamp_ms,request_id,actor,operation,status)
 VALUES(NEW.created_ms,NEW.id,'operator',
 (CASE NEW.enabled WHEN 1 THEN 'WATCH/' ELSE 'UNWATCH/' END)||NEW.venue||'/'||NEW.symbol||'/'||NEW.timeframe,200);
END;
CREATE TRIGGER stop_watches AFTER UPDATE OF state ON exchange_settings
WHEN NEW.state <> 'ENABLED' BEGIN
 DELETE FROM watches WHERE venue=NEW.venue_id;
END;

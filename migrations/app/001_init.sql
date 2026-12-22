CREATE TABLE exchange_settings(
 venue_id TEXT PRIMARY KEY NOT NULL,
 state TEXT NOT NULL CHECK(state IN ('DISABLED','ENABLED','DRAINING')),
 config TEXT NOT NULL CHECK(json_valid(config))
) STRICT;
CREATE TABLE audit_events(
 id INTEGER PRIMARY KEY,
 timestamp_ms INTEGER NOT NULL,
 request_id TEXT NOT NULL,
 actor TEXT,
 operation TEXT NOT NULL,
 status INTEGER NOT NULL,
 reason TEXT,
 correlation TEXT
) STRICT;

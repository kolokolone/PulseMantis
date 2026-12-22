CREATE TABLE imports (
 id TEXT PRIMARY KEY NOT NULL,
 venue TEXT NOT NULL REFERENCES exchange_settings(venue_id),
 request TEXT NOT NULL CHECK(json_valid(request)),
 created_ms INTEGER NOT NULL,
 status TEXT NOT NULL CHECK(status IN ('RUNNING','CANCELLING','CANCELLED','DONE','ERROR','INCOMPLETE')),
 expected INTEGER NOT NULL CHECK(expected>0),
 received INTEGER NOT NULL DEFAULT 0 CHECK(received BETWEEN 0 AND expected),
 error TEXT, retry_ms INTEGER NOT NULL DEFAULT 0
) STRICT;
CREATE UNIQUE INDEX one_import ON imports(venue) WHERE status IN ('RUNNING','CANCELLING');
CREATE INDEX import_retry ON imports(venue,retry_ms);
CREATE TRIGGER import_started AFTER INSERT ON imports BEGIN
 INSERT INTO audit_events(timestamp_ms,request_id,actor,operation,status)
 VALUES(NEW.created_ms,NEW.id,'operator','IMPORT/'||NEW.venue,202);
END;
CREATE TRIGGER import_event AFTER UPDATE OF status ON imports WHEN OLD.status<>NEW.status BEGIN
 INSERT INTO audit_events(timestamp_ms,request_id,actor,operation,status,reason)
 VALUES(CAST(unixepoch('subsec')*1000 AS INTEGER),NEW.id,'operator','IMPORT/'||NEW.venue||'/'||NEW.status,CASE NEW.status WHEN 'ERROR' THEN 500 ELSE 200 END,NEW.error);
END;

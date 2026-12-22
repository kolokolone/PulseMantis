CREATE TABLE catalog_commands(
 id TEXT PRIMARY KEY NOT NULL,
 venue TEXT NOT NULL REFERENCES exchange_settings(venue_id),
 action TEXT NOT NULL CHECK(action IN ('ENABLE','DISABLE','REFRESH')),
 created_ms INTEGER NOT NULL,
 status TEXT NOT NULL CHECK(status IN ('RUNNING','DONE','ERROR')),
 error TEXT,
 retry_ms INTEGER
) STRICT;
CREATE INDEX catalog_history ON catalog_commands(venue,created_ms DESC);
CREATE UNIQUE INDEX one_sync_per_venue ON catalog_commands(venue) WHERE status='RUNNING';
CREATE TRIGGER audit_catalog AFTER INSERT ON catalog_commands BEGIN
 INSERT INTO audit_events(timestamp_ms,request_id,actor,operation,status)
 VALUES(NEW.created_ms,NEW.id,'operator',NEW.action||'/'||NEW.venue,CASE NEW.status WHEN 'RUNNING' THEN 202 ELSE 200 END);
END;

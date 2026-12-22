CREATE INDEX audit_by_actor ON audit_events(actor, timestamp_ms);
CREATE TRIGGER token_created AFTER INSERT ON agent_credentials BEGIN
 INSERT INTO audit_events(timestamp_ms,request_id,actor,operation,status)
 VALUES(CAST(unixepoch('subsec')*1000 AS INTEGER),hex(randomblob(16)),'operator','create/'||NEW.client_id,200);
END;
CREATE TRIGGER token_rotated AFTER UPDATE ON agent_credentials BEGIN
 INSERT INTO audit_events(timestamp_ms,request_id,actor,operation,status)
 VALUES(CAST(unixepoch('subsec')*1000 AS INTEGER),hex(randomblob(16)),'operator','rotate/'||NEW.client_id,200);
END;
CREATE TRIGGER token_revoked AFTER UPDATE OF revoked ON agent_clients WHEN OLD.revoked=0 AND NEW.revoked=1 BEGIN
 INSERT INTO audit_events(timestamp_ms,request_id,actor,operation,status)
 VALUES(CAST(unixepoch('subsec')*1000 AS INTEGER),hex(randomblob(16)),'operator','revoke/'||NEW.id,200);
END;

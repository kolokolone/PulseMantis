CREATE INDEX audit_by_request ON audit_events(request_id);
CREATE TABLE market_clocks(
 venue TEXT PRIMARY KEY NOT NULL REFERENCES exchange_settings(venue_id),
 measured_ms INTEGER NOT NULL,
 offset_ms INTEGER NOT NULL,
 roundtrip_ms INTEGER NOT NULL CHECK(roundtrip_ms>=0)
) STRICT;

CREATE TABLE catalog_snapshots(
 venue TEXT NOT NULL, environment TEXT NOT NULL, market_type TEXT NOT NULL,
 synced_ms INTEGER NOT NULL, count INTEGER NOT NULL CHECK(count>0),
 PRIMARY KEY(venue,environment,market_type)
) STRICT;
ALTER TABLE instruments ADD COLUMN present INTEGER NOT NULL DEFAULT 0 CHECK(present IN (0,1));
CREATE INDEX catalog_symbols ON instruments(venue,environment,market_type,present,symbol);

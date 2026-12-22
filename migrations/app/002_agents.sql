CREATE TABLE agent_clients(
 id TEXT PRIMARY KEY NOT NULL,
 scope TEXT NOT NULL CHECK(scope IN ('system:read','none')),
 revoked INTEGER NOT NULL DEFAULT 0 CHECK(revoked IN (0,1))
) STRICT;
CREATE TABLE agent_credentials(
 client_id TEXT PRIMARY KEY NOT NULL REFERENCES agent_clients(id),
 fingerprint BLOB NOT NULL UNIQUE CHECK(length(fingerprint)=32),
 prefix TEXT NOT NULL,
 expires_ms INTEGER NOT NULL
) STRICT;

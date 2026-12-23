ALTER TABLE agent_clients ADD COLUMN strategy_rights INTEGER NOT NULL DEFAULT 0 CHECK(strategy_rights BETWEEN 0 AND 7);

CREATE TABLE strategies(
 id TEXT PRIMARY KEY, name TEXT NOT NULL, description TEXT NOT NULL,
 author TEXT NOT NULL, favorite INTEGER NOT NULL DEFAULT 0, archived INTEGER NOT NULL DEFAULT 0,
 parent_id TEXT REFERENCES strategies(id), parent_version TEXT REFERENCES strategy_versions(id),
 active_version TEXT REFERENCES strategy_versions(id), updated_ms INTEGER NOT NULL
);
CREATE TABLE strategy_drafts(
 strategy_id TEXT PRIMARY KEY REFERENCES strategies(id), revision INTEGER NOT NULL,
 content TEXT NOT NULL, hash TEXT NOT NULL, author TEXT NOT NULL
);
CREATE TABLE strategy_validations(
 id TEXT PRIMARY KEY, strategy_id TEXT NOT NULL REFERENCES strategies(id),
 revision INTEGER NOT NULL, hash TEXT NOT NULL, valid INTEGER NOT NULL, report TEXT NOT NULL
);
CREATE INDEX validation_history ON strategy_validations(strategy_id,revision);
CREATE TABLE strategy_versions(
 id TEXT PRIMARY KEY, strategy_id TEXT NOT NULL REFERENCES strategies(id),
 validation_id TEXT UNIQUE NOT NULL REFERENCES strategy_validations(id),
 source_hash TEXT NOT NULL, metadata TEXT NOT NULL
);
CREATE INDEX version_history ON strategy_versions(strategy_id);
CREATE TRIGGER immutable_strategy BEFORE UPDATE ON strategy_versions
BEGIN SELECT RAISE(ABORT,'immutable version'); END;
CREATE TABLE strategy_requests(
 actor TEXT NOT NULL, operation TEXT NOT NULL, request_key TEXT NOT NULL,
 digest TEXT NOT NULL, result TEXT NOT NULL, timestamp_ms INTEGER NOT NULL,
 PRIMARY KEY(actor,operation,request_key)
);

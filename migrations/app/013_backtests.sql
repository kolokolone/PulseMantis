ALTER TABLE agent_clients ADD COLUMN backtest_rights INTEGER NOT NULL DEFAULT 0 CHECK(backtest_rights BETWEEN 0 AND 3);
CREATE TABLE backtest_datasets(
 hash TEXT PRIMARY KEY, version_id TEXT NOT NULL REFERENCES strategy_versions(id),
 snapshot TEXT NOT NULL, summary TEXT NOT NULL, created_ms INTEGER NOT NULL
);
CREATE TRIGGER freeze_backtest BEFORE UPDATE ON backtest_datasets
BEGIN SELECT RAISE(ABORT,'immutable snapshot'); END;
CREATE TABLE plans(
 id TEXT PRIMARY KEY, actor TEXT NOT NULL, revision INTEGER NOT NULL,
 mode TEXT NOT NULL CHECK(mode='BACKTEST'), snapshot_hash TEXT NOT NULL REFERENCES backtest_datasets(hash),
 updated_ms INTEGER NOT NULL
);
CREATE TABLE runs(
 id TEXT PRIMARY KEY, actor TEXT NOT NULL, plan_id TEXT NOT NULL REFERENCES plans(id),
 snapshot_hash TEXT NOT NULL REFERENCES backtest_datasets(hash), mode TEXT NOT NULL CHECK(mode='BACKTEST'),
 status TEXT NOT NULL CHECK(status IN ('RUNNING','PAUSED','CANCELLED','ERROR','COMPLETED')),
 processed INTEGER NOT NULL DEFAULT 0, total INTEGER NOT NULL,
 created_ms INTEGER NOT NULL, finished_ms INTEGER, error TEXT,
 metrics TEXT, result_hash TEXT, timing TEXT, replay_of TEXT REFERENCES runs(id),
 CHECK((status='COMPLETED')=(result_hash IS NOT NULL))
);
CREATE INDEX runs_active ON runs(status,actor);
CREATE INDEX runs_actor ON runs(actor,created_ms);
CREATE TABLE run_events(
 run_id TEXT NOT NULL REFERENCES runs(id), seq INTEGER NOT NULL, kind TEXT NOT NULL,
 payload TEXT NOT NULL, PRIMARY KEY(run_id,seq)
) WITHOUT ROWID;
CREATE INDEX run_event_kind ON run_events(run_id,kind,seq);
CREATE TABLE backtest_requests(
 actor TEXT NOT NULL, operation TEXT NOT NULL, request_key TEXT NOT NULL, digest TEXT NOT NULL,
 result TEXT NOT NULL, timestamp_ms INTEGER NOT NULL, PRIMARY KEY(actor,operation,request_key)
);

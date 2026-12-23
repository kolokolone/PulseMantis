-- Backtest-only CHECKs remain intact. A wallet is a single virtual quote envelope per venue.
CREATE TABLE paper_wallets(
 id TEXT PRIMARY KEY,venue TEXT NOT NULL,currency TEXT NOT NULL,capital TEXT NOT NULL,
 free TEXT NOT NULL,halted INTEGER NOT NULL DEFAULT 0,revision INTEGER NOT NULL DEFAULT 1,
 UNIQUE(venue,currency)
);
CREATE TABLE paper_grants(
 client TEXT PRIMARY KEY REFERENCES agent_clients(id),wallet TEXT NOT NULL REFERENCES paper_wallets(id),
 rights INTEGER NOT NULL CHECK(rights IN (1,3,7))
);
CREATE TABLE paper_records(
 id TEXT PRIMARY KEY,wallet TEXT NOT NULL REFERENCES paper_wallets(id),
 kind TEXT NOT NULL CHECK(kind IN ('plans','runs','proposals','checks')),
 revision INTEGER NOT NULL,body TEXT NOT NULL,digest TEXT NOT NULL,updated_ms INTEGER NOT NULL
);
CREATE INDEX paper_scope ON paper_records(wallet,kind);
CREATE UNIQUE INDEX paper_active_plan ON paper_records(json_extract(body,'$.plan_id'))
 WHERE kind='runs' AND json_extract(body,'$.status')!='STOPPED';
CREATE TABLE paper_events(
 seq INTEGER PRIMARY KEY AUTOINCREMENT,run_id TEXT NOT NULL REFERENCES paper_records(id),
 revision INTEGER NOT NULL,kind TEXT NOT NULL,at_ms INTEGER NOT NULL,payload TEXT NOT NULL
);
CREATE INDEX paper_stream ON paper_events(run_id,seq);
CREATE INDEX paper_trace ON paper_events(
 run_id,coalesce(json_extract(payload,'$.order_id'),json_extract(payload,'$.id')),seq
);
CREATE UNIQUE INDEX paper_fill ON paper_events(run_id,json_extract(payload,'$.order_id')) WHERE kind='fills';
CREATE UNIQUE INDEX paper_close ON paper_events(run_id,at_ms) WHERE kind='equity';
CREATE TABLE paper_requests(actor TEXT NOT NULL,request_key TEXT NOT NULL,digest TEXT NOT NULL,
 result TEXT NOT NULL,PRIMARY KEY(actor,request_key));
CREATE TABLE paper_audit(id INTEGER PRIMARY KEY,actor TEXT NOT NULL,action TEXT NOT NULL,at_ms INTEGER NOT NULL,record_id TEXT NOT NULL,revision INTEGER NOT NULL,request_key TEXT NOT NULL);

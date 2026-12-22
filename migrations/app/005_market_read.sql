ALTER TABLE agent_clients ADD COLUMN market_read INTEGER NOT NULL DEFAULT 0 CHECK(market_read IN (0,1));

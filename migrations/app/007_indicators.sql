ALTER TABLE agent_clients ADD COLUMN indicators_read INTEGER NOT NULL DEFAULT 0 CHECK(indicators_read IN (0,1) AND indicators_read <= market_read);

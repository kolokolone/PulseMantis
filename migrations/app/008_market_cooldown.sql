CREATE TABLE stream_cooldowns (
    venue TEXT PRIMARY KEY NOT NULL REFERENCES exchange_settings(venue_id),
    retry_ms INTEGER NOT NULL CHECK(retry_ms >= 0)
) STRICT;

-- The routine one-minute catalog refresh delay applies only to catalog requests.
CREATE VIEW public_cooldowns AS
    SELECT venue, retry_ms FROM stream_cooldowns
    UNION ALL SELECT venue, retry_ms FROM imports WHERE retry_ms > 0
    UNION ALL SELECT venue, retry_ms FROM catalog_commands WHERE error = 'RATE_LIMITED';

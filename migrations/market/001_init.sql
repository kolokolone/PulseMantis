CREATE TABLE instruments(
 id INTEGER PRIMARY KEY,
 venue TEXT NOT NULL, environment TEXT NOT NULL, market_type TEXT NOT NULL,
 symbol TEXT NOT NULL, base TEXT NOT NULL, quote TEXT NOT NULL,
 status TEXT NOT NULL, filters TEXT NOT NULL CHECK(json_valid(filters)),
 UNIQUE(venue,environment,market_type,symbol)
) STRICT;

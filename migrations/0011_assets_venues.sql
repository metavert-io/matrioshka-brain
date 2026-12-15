-- Phase 5 (5.1): assets, markets, pools and venues.
--
-- An asset is a token: the `tokens` table. A pool is one liquidity source
-- on one venue: the `pools` table (its `dex` is CoinGecko's DEX id). A
-- market is an asset against a quote mint, with the pools that trade it:
-- the `markets` view. A venue is a program the engine models exactly
-- ("exact"), prices by an outside quote ("external"), or doesn't support
-- ("none").

CREATE TABLE venues (
    id          text PRIMARY KEY,           -- our name, e.g. 'pumpswap'
    name        text NOT NULL,
    program_id  text,                       -- the program's address, when it has one
    support     text NOT NULL CHECK (support IN ('exact', 'external', 'none')),
    updated_at  timestamptz NOT NULL DEFAULT now()
);

-- CoinGecko DEX ids that are one of our venues.
CREATE TABLE venue_dexes (
    dex    text PRIMARY KEY,
    venue  text NOT NULL REFERENCES venues (id)
);

INSERT INTO venues (id, name, program_id, support) VALUES
    ('pumpswap', 'PumpSwap', 'pAMMBay6oceH9fJKBRHGP5D4bD4sWpmSwMn52FMfXEA', 'exact'),
    ('jupiter', 'Jupiter (aggregator)', 'JUP6LkbZbjS1jKKwapdHNy74zcZ3tLUZoi5QNyVTaV4', 'external');
INSERT INTO venue_dexes (dex, venue) VALUES ('pumpswap', 'pumpswap');

CREATE INDEX pools_base_mint ON pools (base_mint);

-- Markets: each asset against each quote mint it trades in.
CREATE VIEW markets AS
SELECT p.base_mint AS asset,
       p.quote_mint,
       count(*)::int AS pools,
       count(*) FILTER (WHERE vd.venue IS NOT NULL)::int AS modelled_pools,
       sum(p.reserve_usd) AS reserve_usd,
       sum(p.volume_h24_usd) AS volume_h24_usd
FROM pools p
LEFT JOIN venue_dexes vd ON vd.dex = p.dex
GROUP BY p.base_mint, p.quote_mint;

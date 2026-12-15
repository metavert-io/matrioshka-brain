-- Phase 5 (5.4, 5.5): pool quality, CoinGecko's DEX list, and external
-- quotes. Additive only.

-- Pool quality, from CoinGecko pool data (each refresh overwrites it).
-- Locked liquidity comes only from the single-pool and pools/multi
-- endpoints; NULL means CoinGecko hasn't reported it.
ALTER TABLE pools ADD COLUMN buyers_h24 integer;
ALTER TABLE pools ADD COLUMN sellers_h24 integer;
ALTER TABLE pools ADD COLUMN tx_h24 integer;
ALTER TABLE pools ADD COLUMN locked_liquidity_pct double precision;
ALTER TABLE pools ADD COLUMN locked_at timestamptz;
ALTER TABLE pools ADD COLUMN locked_evidence bytea;
-- When a token-pools refresh last listed this pool, and the response.
ALTER TABLE pools ADD COLUMN listed_at timestamptz;
ALTER TABLE pools ADD COLUMN listed_evidence bytea;

-- CoinGecko's DEXes on Solana. A DEX maps to one of our venues through
-- `venue_dexes`; one without a row there is not supported.
CREATE TABLE dexes (
    id          text PRIMARY KEY,           -- CoinGecko's DEX id, e.g. 'pumpswap'
    name        text NOT NULL,
    network     text NOT NULL DEFAULT 'solana',
    first_seen  timestamptz NOT NULL DEFAULT now(),
    last_seen   timestamptz NOT NULL DEFAULT now(),
    evidence    bytea
);

-- Quotes for routes the engine doesn't model (Jupiter for the SOL/USDC
-- hop), as the engine receives them (`Body::Quote`). Raw amounts.
CREATE TABLE external_quotes (
    venue             text        NOT NULL,
    mint_in           text        NOT NULL,
    mint_out          text        NOT NULL,
    amount_in         numeric(20,0) NOT NULL,
    amount_out        numeric(20,0) NOT NULL,
    min_out           numeric(20,0) NOT NULL,
    slippage_bps      integer     NOT NULL,
    context_slot      bigint,
    price_impact_pct  double precision,
    route_label       text        NOT NULL,
    valid_for_us      bigint      NOT NULL,
    event_time        timestamptz NOT NULL,
    available_at      timestamptz NOT NULL,
    evidence          bytea
);
SELECT create_hypertable('external_quotes', by_range('event_time', INTERVAL '1 day'));
CREATE INDEX external_quotes_pair ON external_quotes (mint_in, mint_out, amount_in, event_time DESC);
ALTER TABLE external_quotes SET (timescaledb.compress, timescaledb.compress_segmentby = 'mint_in, mint_out', timescaledb.compress_orderby = 'event_time DESC');
SELECT add_compression_policy('external_quotes', INTERVAL '3 days');

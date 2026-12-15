-- Phase 2: feature vectors, provider hour bars, backfill progress, clients.

-- Live feature vectors. `vals` is the vector's values as little-endian f64
-- bytes, in registry order, so a stored vector compares byte for byte with a
-- replayed one. The event log can recompute any of them, so they are kept
-- only for two weeks.
CREATE TABLE features (
    at             timestamptz NOT NULL,
    instrument_id  integer     NOT NULL,
    registry       bytea       NOT NULL,
    vals           bytea       NOT NULL
);
SELECT create_hypertable('features', by_range('at', INTERVAL '1 day'));
CREATE UNIQUE INDEX features_key ON features (instrument_id, registry, at DESC);
ALTER TABLE features SET (timescaledb.compress, timescaledb.compress_segmentby = 'instrument_id', timescaledb.compress_orderby = 'at DESC');
SELECT add_compression_policy('features', INTERVAL '1 day');
SELECT add_retention_policy('features', INTERVAL '14 days');

-- Hour bars as the provider reports them (backfill and client-tracked pools).
-- The ohlcv_1h view rolls up minute bars; this holds hours we never had
-- minutes for.
CREATE TABLE ohlcv_hour (
    pool          text        NOT NULL,
    bucket        timestamptz NOT NULL,
    available_at  timestamptz NOT NULL,
    open          float8 NOT NULL,
    high          float8 NOT NULL,
    low           float8 NOT NULL,
    close         float8 NOT NULL,
    volume_usd    float8 NOT NULL,
    source        text   NOT NULL,
    evidence      bytea,
    PRIMARY KEY (pool, bucket)
);
SELECT create_hypertable('ohlcv_hour', by_range('bucket', INTERVAL '30 days'));

-- Resumable backfill: how far back each (pool, kind) has been filled.
CREATE TABLE backfill_state (
    pool        text        NOT NULL,
    kind        text        NOT NULL,   -- trades | bars_1m | bars_1h
    target_from timestamptz NOT NULL,   -- how far back we want
    filled_to   timestamptz,            -- oldest time covered so far
    newest      timestamptz,            -- newest time covered when it started
    done        boolean     NOT NULL DEFAULT false,
    calls       integer     NOT NULL DEFAULT 0,
    credits     real        NOT NULL DEFAULT 0,
    last_error  text,
    updated_at  timestamptz NOT NULL DEFAULT now(),
    PRIMARY KEY (pool, kind)
);

-- Apps built on the brain. Tokens are stored as blake3 hashes only.
CREATE TABLE clients (
    name           text PRIMARY KEY,
    token_hash     bytea UNIQUE NOT NULL,
    daily_credits  real    NOT NULL DEFAULT 500,
    max_pools      integer NOT NULL DEFAULT 50,
    created_at     timestamptz NOT NULL DEFAULT now(),
    revoked_at     timestamptz
);

-- Pools a client asked the brain to track, until a time.
CREATE TABLE interest (
    client      text        NOT NULL REFERENCES clients (name),
    pool        text        NOT NULL,
    until       timestamptz NOT NULL,
    created_at  timestamptz NOT NULL DEFAULT now(),
    PRIMARY KEY (client, pool)
);
CREATE INDEX interest_until ON interest (until);

-- Credits spent on behalf of a client.
ALTER TABLE credit_ledger ADD COLUMN client text;

-- How each pool was found (e.g. top_volume, trending_pumpswap, interest:murmuration).
ALTER TABLE pools ADD COLUMN sources text[] NOT NULL DEFAULT '{}';

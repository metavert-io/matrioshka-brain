-- Phase 1 schema: evidence, universe, market observations, operations.
-- Time columns are timestamptz. Every observation table keeps both
-- event_time (when it happened) and available_at (when we could know it).

CREATE EXTENSION IF NOT EXISTS timescaledb;

-- Evidence: one row per stored blob. For REST responses `hash` is the
-- blake3 of the bytes (content-addressed, so repeats deduplicate). For stream
-- batches `hash` is an id fixed when the batch opens, so events can point at
-- it immediately; `content_hash` always holds the blake3 of the bytes.
CREATE TABLE evidence (
    hash          bytea PRIMARY KEY,
    content_hash  bytea NOT NULL,
    source        text        NOT NULL,
    endpoint      text        NOT NULL,
    params        jsonb       NOT NULL DEFAULT '{}'::jsonb,
    status        integer     NOT NULL,
    fetched_at    timestamptz NOT NULL,
    latency_ms    integer,
    bytes         integer     NOT NULL,
    stored_bytes  integer     NOT NULL,
    items         integer     NOT NULL DEFAULT 1
);
CREATE INDEX evidence_fetched ON evidence (fetched_at DESC);

-- Every call or stream message that costs provider credits.
CREATE TABLE credit_ledger (
    ts        timestamptz NOT NULL,
    provider  text        NOT NULL,
    endpoint  text        NOT NULL,
    priority  text        NOT NULL,
    credits   real        NOT NULL,
    status    integer,
    evidence  bytea
);
SELECT create_hypertable('credit_ledger', by_range('ts', INTERVAL '1 day'));

-- Universe.
CREATE TABLE tokens (
    mint          text PRIMARY KEY,
    symbol        text,
    name          text,
    decimals      smallint,
    coingecko_id  text,
    image_url     text,
    first_seen    timestamptz NOT NULL DEFAULT now(),
    info_at       timestamptz,
    holders_at    timestamptz
);

CREATE SEQUENCE instrument_ids START 1;
CREATE TABLE pools (
    address        text PRIMARY KEY,
    instrument_id  integer UNIQUE NOT NULL DEFAULT nextval('instrument_ids'),
    dex            text,
    name           text,
    base_mint      text NOT NULL,
    quote_mint     text NOT NULL,
    created_at     timestamptz,
    first_seen     timestamptz NOT NULL DEFAULT now(),
    last_seen      timestamptz NOT NULL DEFAULT now(),
    tier           text NOT NULL DEFAULT 'cold',
    tier_reason    text,
    tier_since     timestamptz NOT NULL DEFAULT now(),
    base_vault     text,
    quote_vault    text,
    reserve_usd    double precision,
    volume_h24_usd double precision,
    tx_h1          integer
);
CREATE INDEX pools_tier ON pools (tier);

-- Market observations (hypertables).
CREATE TABLE trades (
    pool          text        NOT NULL,
    trade_id      text        NOT NULL,
    event_time    timestamptz NOT NULL,
    available_at  timestamptz NOT NULL,
    side          smallint    NOT NULL,  -- 1 buy, -1 sell
    base_amount   double precision,
    quote_amount  double precision,
    price_usd     double precision,
    volume_usd    double precision,
    trader        text,
    block         bigint,
    source        text        NOT NULL,
    evidence      bytea,
    UNIQUE (pool, trade_id, event_time)
);
SELECT create_hypertable('trades', by_range('event_time', INTERVAL '1 day'));

CREATE TABLE ohlcv_1m (
    pool          text        NOT NULL,
    bucket        timestamptz NOT NULL,
    available_at  timestamptz NOT NULL,
    open          double precision NOT NULL,
    high          double precision NOT NULL,
    low           double precision NOT NULL,
    close         double precision NOT NULL,
    volume_usd    double precision NOT NULL,
    source        text NOT NULL,
    evidence      bytea,
    UNIQUE (pool, bucket)
);
SELECT create_hypertable('ohlcv_1m', by_range('bucket', INTERVAL '7 days'));

CREATE TABLE pool_stats (
    pool            text        NOT NULL,
    event_time      timestamptz NOT NULL,
    available_at    timestamptz NOT NULL,
    price_usd       double precision,
    price_quote     double precision,
    quote_price_usd double precision,
    reserve_usd     double precision,
    fdv_usd         double precision,
    market_cap_usd  double precision,
    change_m5       double precision,
    change_h1       double precision,
    change_h24      double precision,
    buys_m5 integer, sells_m5 integer, buyers_m5 integer, sellers_m5 integer, volume_m5 double precision,
    buys_h1 integer, sells_h1 integer, buyers_h1 integer, sellers_h1 integer, volume_h1 double precision,
    buys_h24 integer, sells_h24 integer, buyers_h24 integer, sellers_h24 integer, volume_h24 double precision,
    evidence        bytea
);
SELECT create_hypertable('pool_stats', by_range('event_time', INTERVAL '1 day'));
CREATE INDEX pool_stats_pool ON pool_stats (pool, event_time DESC);

CREATE TABLE pool_reserves (
    pool          text        NOT NULL,
    event_time    timestamptz NOT NULL,
    available_at  timestamptz NOT NULL,
    slot          bigint      NOT NULL,
    base_raw      numeric(20,0) NOT NULL,
    quote_raw     numeric(20,0) NOT NULL,
    price_quote   double precision,
    evidence      bytea
);
SELECT create_hypertable('pool_reserves', by_range('event_time', INTERVAL '1 day'));
CREATE INDEX pool_reserves_pool ON pool_reserves (pool, event_time DESC);

CREATE TABLE token_info (
    mint             text        NOT NULL,
    event_time       timestamptz NOT NULL,
    available_at     timestamptz NOT NULL,
    gt_score         double precision,
    holders          bigint,
    top10_pct        double precision,
    mint_authority   boolean,
    freeze_authority boolean,
    honeypot         boolean,
    verified         boolean,
    evidence         bytea
);
SELECT create_hypertable('token_info', by_range('event_time', INTERVAL '7 days'));
CREATE INDEX token_info_mint ON token_info (mint, event_time DESC);

CREATE TABLE holders (
    mint          text        NOT NULL,
    event_time    timestamptz NOT NULL,
    available_at  timestamptz NOT NULL,
    top           jsonb       NOT NULL,
    evidence      bytea
);
SELECT create_hypertable('holders', by_range('event_time', INTERVAL '7 days'));

CREATE TABLE price_refs (
    asset         text        NOT NULL,
    event_time    timestamptz NOT NULL,
    available_at  timestamptz NOT NULL,
    usd           double precision NOT NULL,
    source        text        NOT NULL,
    evidence      bytea
);
SELECT create_hypertable('price_refs', by_range('event_time', INTERVAL '7 days'));

CREATE TABLE network_stats (
    event_time    timestamptz NOT NULL,
    available_at  timestamptz NOT NULL,
    slot          bigint      NOT NULL,
    tps           double precision,
    prio_fee_p50  bigint,
    prio_fee_p90  bigint
);
SELECT create_hypertable('network_stats', by_range('event_time', INTERVAL '7 days'));

-- Feed gaps: data the brain knows it is missing.
CREATE TABLE gaps (
    ts       timestamptz NOT NULL,
    feed     text        NOT NULL,
    missing  bigint,
    reason   text        NOT NULL
);
SELECT create_hypertable('gaps', by_range('ts', INTERVAL '7 days'));

-- Operations.
CREATE TABLE telemetry (
    ts     timestamptz NOT NULL,
    key    text        NOT NULL,
    value  double precision NOT NULL
);
SELECT create_hypertable('telemetry', by_range('ts', INTERVAL '1 day'));
CREATE INDEX telemetry_key ON telemetry (key, ts DESC);

CREATE TABLE jobs (
    id           uuid PRIMARY KEY,
    kind         text        NOT NULL,
    status       text        NOT NULL,   -- queued | running | done | failed | cancelled
    params       jsonb       NOT NULL DEFAULT '{}'::jsonb,
    progress     text,
    result       jsonb,
    error        text,
    created_at   timestamptz NOT NULL DEFAULT now(),
    started_at   timestamptz,
    finished_at  timestamptz
);

-- Rollups of 1-minute bars (first/last need the toolkit-free form).
CREATE MATERIALIZED VIEW ohlcv_5m WITH (timescaledb.continuous) AS
SELECT pool, time_bucket(INTERVAL '5 minutes', bucket) AS bucket,
       first(open, bucket) AS open, max(high) AS high, min(low) AS low,
       last(close, bucket) AS close, sum(volume_usd) AS volume_usd,
       max(available_at) AS available_at
FROM ohlcv_1m GROUP BY 1, 2 WITH NO DATA;

CREATE MATERIALIZED VIEW ohlcv_1h WITH (timescaledb.continuous) AS
SELECT pool, time_bucket(INTERVAL '1 hour', bucket) AS bucket,
       first(open, bucket) AS open, max(high) AS high, min(low) AS low,
       last(close, bucket) AS close, sum(volume_usd) AS volume_usd,
       max(available_at) AS available_at
FROM ohlcv_1m GROUP BY 1, 2 WITH NO DATA;

SELECT add_continuous_aggregate_policy('ohlcv_5m', start_offset => INTERVAL '2 days', end_offset => INTERVAL '5 minutes', schedule_interval => INTERVAL '5 minutes');
SELECT add_continuous_aggregate_policy('ohlcv_1h', start_offset => INTERVAL '7 days', end_offset => INTERVAL '1 hour', schedule_interval => INTERVAL '30 minutes');

-- Compression for the high-volume tables once data is a few days old.
ALTER TABLE trades SET (timescaledb.compress, timescaledb.compress_segmentby = 'pool', timescaledb.compress_orderby = 'event_time DESC');
SELECT add_compression_policy('trades', INTERVAL '3 days');
ALTER TABLE pool_reserves SET (timescaledb.compress, timescaledb.compress_segmentby = 'pool', timescaledb.compress_orderby = 'event_time DESC');
SELECT add_compression_policy('pool_reserves', INTERVAL '3 days');
ALTER TABLE pool_stats SET (timescaledb.compress, timescaledb.compress_segmentby = 'pool', timescaledb.compress_orderby = 'event_time DESC');
SELECT add_compression_policy('pool_stats', INTERVAL '3 days');
ALTER TABLE ohlcv_1m SET (timescaledb.compress, timescaledb.compress_segmentby = 'pool', timescaledb.compress_orderby = 'bucket DESC');
SELECT add_compression_policy('ohlcv_1m', INTERVAL '14 days');
ALTER TABLE telemetry SET (timescaledb.compress, timescaledb.compress_segmentby = 'key', timescaledb.compress_orderby = 'ts DESC');
SELECT add_compression_policy('telemetry', INTERVAL '3 days');

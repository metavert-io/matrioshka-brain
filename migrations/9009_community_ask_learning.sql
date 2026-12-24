-- Community edition: Ask the Brain learns from what holders ask. What each
-- lookup found, the coins the brain started collecting because a holder
-- asked about one it had nothing or too little on, the major tokens' prices
-- from Jupiter, longer looks at graduates still alive after 6 hours, and the
-- `survival` view. Holders' questions stay on their turns (deleted with
-- their conversations); nothing here holds a question's text.

-- Every lookup an ask made (seeded ones too) and what came of it. No
-- foreign key to the turn, so the counts outlive a deleted conversation;
-- `detail` is the brain's own words (why it was refused or empty), cleaned.
CREATE TABLE community_ask_lookups (
    id       bigserial   PRIMARY KEY,
    turn     bigint      NOT NULL,
    at       timestamptz NOT NULL DEFAULT now(),
    tool     text        NOT NULL,
    coin     text,
    outcome  text        NOT NULL CHECK (outcome IN ('found', 'empty', 'too_little', 'refused', 'error')),
    detail   text
);
CREATE INDEX community_ask_lookups_at ON community_ask_lookups (at);
CREATE INDEX community_ask_lookups_turn ON community_ask_lookups (turn);
CREATE INDEX community_ask_lookups_coin ON community_ask_lookups (coin, at) WHERE coin IS NOT NULL;

-- A coin the brain started collecting for a holder's question: it joins the
-- coins the brain watches (client interest, as POST /api/v1/interest), its
-- candles and trades come from CoinGecko at backfill priority, and its
-- pool's reserves are read with the other watched pools. `coin` is the
-- address asked about (a pool or a mint), `pool` the pool it resolved to.
-- `wallet` is who asked first (for the per-wallet cap; never shown).
-- One per coin a day: later asks only count (`asks`, `last_turn`).
-- `started_at` is when it went running (its wait for data counts from
-- then, not from the request); `steps` the paid lookups already done, so a
-- retry after CoinGecko's budget ran out never pays for one again;
-- `credits` what it has spent in all.
CREATE TABLE community_ask_acquisitions (
    id            bigserial   PRIMARY KEY,
    coin          text        NOT NULL,
    pool          text,
    symbol        text,
    wallet        text        NOT NULL,
    requested_at  timestamptz NOT NULL,
    state         text        NOT NULL DEFAULT 'pending'
                              CHECK (state IN ('pending', 'running', 'ready', 'failed', 'skipped')),
    reason        text,
    ready_at      timestamptz,
    asks          integer     NOT NULL DEFAULT 1,
    first_turn    bigint,
    last_turn     bigint,
    credits       integer     NOT NULL DEFAULT 0,
    started_at    timestamptz,
    steps         text[]      NOT NULL DEFAULT '{}',
    updated_at    timestamptz NOT NULL DEFAULT now()
);
CREATE INDEX community_ask_acquisitions_coin ON community_ask_acquisitions (coin, requested_at DESC);
CREATE INDEX community_ask_acquisitions_pool ON community_ask_acquisitions (pool, requested_at DESC);
CREATE INDEX community_ask_acquisitions_requested ON community_ask_acquisitions (requested_at);
CREATE INDEX community_ask_acquisitions_wallet ON community_ask_acquisitions (wallet, requested_at);
CREATE INDEX community_ask_acquisitions_open ON community_ask_acquisitions (state)
    WHERE state IN ('pending', 'running');

-- A turn names the acquisitions its lookups started or joined (their state
-- is read live when the turn is served), the question it suggests for the
-- research ballot, and the line telling a holder who doesn't stake that
-- fetching a new coin needs staked MATRIOSHKA (when a lookup wanted one).
ALTER TABLE community_ask_turns
    ADD COLUMN acquisitions   bigint[] NOT NULL DEFAULT '{}',
    ADD COLUMN suggest_ballot text,
    ADD COLUMN stake_note     text;

-- The major tokens' prices in USD from Jupiter's price API (a fixed list of
-- mints, read every minute, each value sanity-checked before it is kept).
CREATE TABLE community_token_prices (
    mint      text             NOT NULL,
    symbol    text             NOT NULL,
    at        timestamptz      NOT NULL,
    usd       double precision NOT NULL CHECK (usd > 0),
    source    text             NOT NULL DEFAULT 'jupiter_price',
    evidence  bytea,
    PRIMARY KEY (mint, at)
);
CREATE INDEX community_token_prices_at ON community_token_prices (at);

-- Longer looks at graduates still alive at their 6-hour look (their pool
-- holding at least a tenth of its starting SOL): 24 hours, 3 days and 7
-- days after graduating, the pool's vaults and supply only (one Solana call
-- for many pools), within the chain watch's daily credit cap. Kept apart
-- from `community_looks`, so the Brain Cam's feed is unchanged.
CREATE TABLE community_long_looks (
    pool      text        NOT NULL REFERENCES community_graduations (pool) ON DELETE CASCADE,
    stage     text        NOT NULL CHECK (stage IN ('24h', '3d', '7d')),
    at        timestamptz NOT NULL,
    facts     jsonb       NOT NULL,
    evidence  jsonb       NOT NULL DEFAULT '[]',
    PRIMARY KEY (pool, stage)
);
CREATE INDEX community_long_looks_at ON community_long_looks (at DESC);

-- The price paths gain the longer looks (columns added at the end; the
-- peak now counts every look).
CREATE OR REPLACE VIEW ask_price_paths AS
WITH l AS (
    SELECT pool, stage,
           (facts->>'sol')::float8 AS sol,
           nullif(facts->>'base_raw', '')::float8 AS base_raw,
           nullif(facts->>'supply', '')::float8 AS supply,
           (facts->>'sol_usd')::float8 AS sol_usd,
           (facts->>'top1_pct')::float8 AS top1_pct
    FROM community_looks
    UNION ALL
    SELECT pool, stage,
           (facts->>'sol')::float8,
           nullif(facts->>'base_raw', '')::float8,
           nullif(facts->>'supply', '')::float8,
           (facts->>'sol_usd')::float8,
           NULL::float8
    FROM community_long_looks
), w AS (
    SELECT g.pool, g.mint, g.symbol, g.graduated_at,
           g.quote_raw::float8 / 1e9 AS sol_start,
           g.quote_raw::float8 / nullif(g.base_raw::float8, 0) AS p0,
           max(l.sol) FILTER (WHERE l.stage = '15m') AS sol_15m,
           max(l.sol) FILTER (WHERE l.stage = '1h') AS sol_1h,
           max(l.sol) FILTER (WHERE l.stage = '6h') AS sol_6h,
           max(l.sol) FILTER (WHERE l.stage = '24h') AS sol_24h,
           max(l.sol) FILTER (WHERE l.stage = '3d') AS sol_3d,
           max(l.sol) FILTER (WHERE l.stage = '7d') AS sol_7d,
           max(l.sol * 1e9 / nullif(l.base_raw, 0)) FILTER (WHERE l.stage = '15m') AS p15,
           max(l.sol * 1e9 / nullif(l.base_raw, 0)) FILTER (WHERE l.stage = '1h') AS p1h,
           max(l.sol * 1e9 / nullif(l.base_raw, 0)) FILTER (WHERE l.stage = '6h') AS p6h,
           max(l.sol * 1e9 / nullif(l.base_raw, 0)) FILTER (WHERE l.stage = '24h') AS p24h,
           max(l.sol * 1e9 / nullif(l.base_raw, 0)) FILTER (WHERE l.stage = '3d') AS p3d,
           max(l.sol * 1e9 / nullif(l.base_raw, 0)) FILTER (WHERE l.stage = '7d') AS p7d,
           max(l.sol * l.supply / nullif(l.base_raw, 0) * l.sol_usd) FILTER (WHERE l.stage = '15m') AS v15,
           max(l.sol * l.supply / nullif(l.base_raw, 0) * l.sol_usd) FILTER (WHERE l.stage = '1h') AS v1h,
           max(l.sol * l.supply / nullif(l.base_raw, 0) * l.sol_usd) FILTER (WHERE l.stage = '6h') AS v6h,
           max(l.sol * l.supply / nullif(l.base_raw, 0) * l.sol_usd) FILTER (WHERE l.stage = '24h') AS v24h,
           max(l.sol * l.supply / nullif(l.base_raw, 0) * l.sol_usd) FILTER (WHERE l.stage = '3d') AS v3d,
           max(l.sol * l.supply / nullif(l.base_raw, 0) * l.sol_usd) FILTER (WHERE l.stage = '7d') AS v7d,
           max(l.top1_pct) FILTER (WHERE l.stage = '15m') AS top1_15m
    FROM community_graduations g
    LEFT JOIN l ON l.pool = g.pool
    GROUP BY g.pool, g.mint, g.symbol, g.graduated_at, g.quote_raw, g.base_raw
)
SELECT w.pool, w.mint, w.symbol, w.graduated_at,
       (SELECT s.pass FROM screens s WHERE s.pool = w.pool AND s.at >= w.graduated_at ORDER BY s.at LIMIT 1) AS passed,
       w.sol_start, w.sol_15m, w.sol_1h, w.sol_6h,
       round(((w.p15 / nullif(w.p0, 0) - 1) * 100)::numeric, 1)::float8 AS price_change_15m_pct,
       round(((w.p1h / nullif(w.p0, 0) - 1) * 100)::numeric, 1)::float8 AS price_change_1h_pct,
       round(((w.p6h / nullif(w.p0, 0) - 1) * 100)::numeric, 1)::float8 AS price_change_6h_pct,
       round(((greatest(w.p15, w.p1h, w.p6h, w.p24h, w.p3d, w.p7d) / nullif(w.p0, 0) - 1) * 100)::numeric, 1)::float8 AS peak_change_pct,
       round(w.v15::numeric)::float8 AS market_value_15m_usd,
       round(w.v1h::numeric)::float8 AS market_value_1h_usd,
       round(w.v6h::numeric)::float8 AS market_value_6h_usd,
       w.top1_15m AS top1_pct_15m,
       w.sol_24h, w.sol_3d, w.sol_7d,
       round(((w.p24h / nullif(w.p0, 0) - 1) * 100)::numeric, 1)::float8 AS price_change_24h_pct,
       round(((w.p3d / nullif(w.p0, 0) - 1) * 100)::numeric, 1)::float8 AS price_change_3d_pct,
       round(((w.p7d / nullif(w.p0, 0) - 1) * 100)::numeric, 1)::float8 AS price_change_7d_pct,
       round(w.v24h::numeric)::float8 AS market_value_24h_usd,
       round(w.v3d::numeric)::float8 AS market_value_3d_usd,
       round(w.v7d::numeric)::float8 AS market_value_7d_usd
FROM w;

-- How long each graduate's pool held up: the first look that saw it below
-- half and below a tenth of the SOL it started with (hours after
-- graduating; the fall happened by then), and whether it was alive (at
-- least a tenth left) at 24 hours, 3 days and 7 days: true when that look
-- saw it, false when that look or an earlier one (by stage, not by the
-- time it was taken: looks are taken a little after they are due) saw it
-- below a tenth, null when not known yet.
CREATE VIEW ask_survival AS
WITH k AS (
    SELECT pool, stage, at, (facts->>'sol')::float8 AS sol FROM community_looks
    UNION ALL
    SELECT pool, stage, at, (facts->>'sol')::float8 FROM community_long_looks
), g AS (
    SELECT pool, mint, symbol, graduated_at, quote_raw::float8 / 1e9 AS sol_start
    FROM community_graduations WHERE quote_raw > 0
)
SELECT g.pool, g.mint, g.symbol, g.graduated_at,
       (SELECT s.pass FROM screens s WHERE s.pool = g.pool AND s.at >= g.graduated_at ORDER BY s.at LIMIT 1) AS passed,
       round(g.sol_start::numeric, 2)::float8 AS sol_start,
       (SELECT round((extract(epoch FROM k.at - g.graduated_at) / 3600)::numeric, 2)::float8 FROM k
         WHERE k.pool = g.pool AND k.sol < 0.5 * g.sol_start ORDER BY k.at LIMIT 1) AS hours_to_below_50pct,
       (SELECT round((extract(epoch FROM k.at - g.graduated_at) / 3600)::numeric, 2)::float8 FROM k
         WHERE k.pool = g.pool AND k.sol < 0.1 * g.sol_start ORDER BY k.at LIMIT 1) AS hours_to_below_10pct,
       CASE WHEN EXISTS (SELECT 1 FROM k WHERE k.pool = g.pool AND k.stage = '24h' AND k.sol >= 0.1 * g.sol_start) THEN true
            WHEN EXISTS (SELECT 1 FROM k WHERE k.pool = g.pool AND k.stage IN ('15m', '1h', '6h', '24h')
                                          AND k.sol < 0.1 * g.sol_start) THEN false
       END AS alive_24h,
       CASE WHEN EXISTS (SELECT 1 FROM k WHERE k.pool = g.pool AND k.stage = '3d' AND k.sol >= 0.1 * g.sol_start) THEN true
            WHEN EXISTS (SELECT 1 FROM k WHERE k.pool = g.pool AND k.stage IN ('15m', '1h', '6h', '24h', '3d')
                                          AND k.sol < 0.1 * g.sol_start) THEN false
       END AS alive_3d,
       CASE WHEN EXISTS (SELECT 1 FROM k WHERE k.pool = g.pool AND k.stage = '7d' AND k.sol >= 0.1 * g.sol_start) THEN true
            WHEN EXISTS (SELECT 1 FROM k WHERE k.pool = g.pool AND k.stage IN ('15m', '1h', '6h', '24h', '3d', '7d')
                                          AND k.sol < 0.1 * g.sol_start) THEN false
       END AS alive_7d,
       (SELECT k.stage FROM k WHERE k.pool = g.pool ORDER BY k.at DESC LIMIT 1) AS last_look,
       (SELECT round(k.sol::numeric, 2)::float8 FROM k WHERE k.pool = g.pool ORDER BY k.at DESC LIMIT 1) AS sol_last,
       (SELECT round((k.sol / g.sol_start * 100)::numeric, 1)::float8 FROM k WHERE k.pool = g.pool
         ORDER BY k.at DESC LIMIT 1) AS kept_pct_last
FROM g;

-- "Check a coin": every fresh check started in a UTC day, found or not
-- (each one reads Solana), counted before it reads anything, so the daily
-- cap holds against lookups that fail and against checks at the same time.
CREATE TABLE community_check_days (
    day       date    PRIMARY KEY,
    attempts  integer NOT NULL DEFAULT 0
);

DO $$
BEGIN
    IF EXISTS (SELECT 1 FROM pg_roles WHERE rolname = 'mb_ask_reader') THEN
        BEGIN
            EXECUTE 'GRANT SELECT ON ask_price_paths, ask_survival TO mb_ask_reader';
        EXCEPTION WHEN insufficient_privilege THEN
            RAISE NOTICE 'mb_ask_reader: grant skipped (%)', SQLERRM;
        END;
    END IF;
END
$$;

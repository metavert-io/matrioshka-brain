-- Community edition: more ways to size the narratives. People (as
-- before), volume (SOL traded in a narrative's coins), SOL still in their
-- pools, and graduations; and a coin treemap on a narrative's page.
-- Settings under community.narratives.volume_*, seeded at the end.

-- ---- volume (GeckoTerminal's pool volume, through the governor) ----

-- One read of graduates' pools: every `volume_every_h` hours on the UTC
-- clock (00:00, 03:00, …), the graduates of the last 28 days still alive at
-- their latest look, 30 pools a pools/multi call, inside the day's calls
-- (`volume_calls_per_day`). `slot` is the clock slot it read for (one read a
-- slot); `due` the pools due then, `planned` those the day's calls left room
-- for (newest graduates first), `read` the pools GeckoTerminal answered for.
-- `done`: every planned call answered; `partial`: the governor or an error
-- stopped it part way; `failed`: nothing read. Whole days' volume counts
-- every reading, a partial read's too (each is a real 24-hour figure), and a
-- day's end counts as read only near a done read; the 24-hour window takes
-- the latest done read alone (`narr_views::volume`).
CREATE TABLE community_volume_runs (
    id           bigserial   PRIMARY KEY,
    slot         timestamptz NOT NULL UNIQUE,
    at           timestamptz NOT NULL,
    due          integer     NOT NULL DEFAULT 0,
    planned      integer     NOT NULL DEFAULT 0,
    read         integer     NOT NULL DEFAULT 0,
    calls        integer     NOT NULL DEFAULT 0,
    state        text        NOT NULL DEFAULT 'running'
                             CHECK (state IN ('running', 'done', 'partial', 'failed')),
    note         text,
    finished_at  timestamptz
);
CREATE INDEX community_volume_runs_at ON community_volume_runs (at DESC);

-- A pool's 24-hour volume as GeckoTerminal reported it at `at` (USD), the
-- SOL price used to show it in SOL (the brain's own, from Jupiter's quotes,
-- else CoinGecko's reference price, else the pool's own quote price in the
-- same answer: `sol_usd_source`), and the answer it came from (`evidence`,
-- the item's index in it). Kept 60 days (the 28-day window and the 28 days
-- before it).
CREATE TABLE community_pool_volume (
    pool            text             NOT NULL,
    at              timestamptz      NOT NULL,
    run_id          bigint           NOT NULL REFERENCES community_volume_runs (id) ON DELETE CASCADE,
    h24_usd         double precision NOT NULL CHECK (h24_usd >= 0),
    sol_usd         double precision NOT NULL CHECK (sol_usd > 0),
    sol_usd_source  text             NOT NULL CHECK (sol_usd_source IN ('jupiter', 'coingecko', 'pool')),
    h24_sol         double precision GENERATED ALWAYS AS (h24_usd / sol_usd) STORED,
    reserve_usd     double precision,
    evidence        bytea            NOT NULL,
    evidence_index  integer          NOT NULL,
    PRIMARY KEY (pool, at)
);
CREATE INDEX community_pool_volume_at ON community_pool_volume (at);

-- ---- SOL still in pools (the looks the brain already reads) ----

-- Every graduate with its graduation deposit (`start_sol`) and the SOL in
-- its pool at its latest look (`sol`, `at`, `stage`): the live watch's
-- 15m/1h/6h looks and the long 24h/3d/7d looks, or the look-back's later
-- read (`stage` 'later'). No new chain reads. `sol` is null until a first
-- look.
CREATE VIEW narrative_pool_sol AS
SELECT g.pool,
       g.mint,
       g.graduated_at,
       g.quote_raw::float8 / 1e9 AS start_sol,
       k.sol,
       k.at,
       k.stage
FROM community_graduations g
LEFT JOIN LATERAL (
    SELECT x.sol, x.at, x.stage FROM (
        SELECT (facts->>'sol')::float8 AS sol, at, stage FROM community_looks WHERE pool = g.pool
        UNION ALL
        SELECT (facts->>'sol')::float8, at, stage FROM community_long_looks WHERE pool = g.pool
    ) x WHERE x.sol IS NOT NULL
    ORDER BY x.at DESC LIMIT 1
) k ON true
WHERE g.quote_raw > 0
UNION ALL
SELECT b.pool,
       b.mint,
       b.graduated_at,
       b.quote_raw::float8 / 1e9,
       b.now_sol,
       b.now_read_at,
       CASE WHEN b.now_sol IS NOT NULL THEN 'later' END
FROM community_backfill_graduates b
WHERE b.quote_raw > 0
  AND NOT EXISTS (SELECT 1 FROM community_graduations x WHERE x.mint = b.mint);

-- Graduates by mint (the view above and narrative_coins join on it): the
-- same index, name and columns as migration 9034's, so whichever
-- runs second makes nothing.
CREATE INDEX IF NOT EXISTS community_graduations_mint ON community_graduations (mint, graduated_at);

-- ---- settings (defaults; `mb settings set` changes them) ----
INSERT INTO settings (key, value, updated_by) VALUES
    ('community.narratives.volume_every_h', '3', 'migration 9035'),
    ('community.narratives.volume_floor_sol', '20', 'migration 9035'),
    ('community.narratives.volume_calls_per_day', '300', 'migration 9035')
ON CONFLICT (key) DO NOTHING;

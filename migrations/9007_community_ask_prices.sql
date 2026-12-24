-- Ask the Brain: each graduate's price path, for the `query` tool's
-- `price_paths` view (one row per coin the chain watch saw graduate). The
-- price at graduation and at each look is the pool's SOL per token (the
-- token's decimals cancel out of every ratio); the change is against the
-- price at graduation; the market value at a look is the token's price in
-- USD (at that look's SOL price) times its supply. `passed` is the first
-- check after graduation (the 15-minute one).
CREATE VIEW ask_price_paths AS
WITH l AS (
    SELECT pool, stage,
           (facts->>'sol')::float8 AS sol,
           nullif(facts->>'base_raw', '')::float8 AS base_raw,
           nullif(facts->>'supply', '')::float8 AS supply,
           (facts->>'sol_usd')::float8 AS sol_usd,
           (facts->>'top1_pct')::float8 AS top1_pct
    FROM community_looks
), w AS (
    SELECT g.pool, g.mint, g.symbol, g.graduated_at,
           g.quote_raw::float8 / 1e9 AS sol_start,
           g.quote_raw::float8 / nullif(g.base_raw::float8, 0) AS p0,
           max(l.sol) FILTER (WHERE l.stage = '15m') AS sol_15m,
           max(l.sol) FILTER (WHERE l.stage = '1h') AS sol_1h,
           max(l.sol) FILTER (WHERE l.stage = '6h') AS sol_6h,
           max(l.sol * 1e9 / nullif(l.base_raw, 0)) FILTER (WHERE l.stage = '15m') AS p15,
           max(l.sol * 1e9 / nullif(l.base_raw, 0)) FILTER (WHERE l.stage = '1h') AS p1h,
           max(l.sol * 1e9 / nullif(l.base_raw, 0)) FILTER (WHERE l.stage = '6h') AS p6h,
           max(l.sol * l.supply / nullif(l.base_raw, 0) * l.sol_usd) FILTER (WHERE l.stage = '15m') AS v15,
           max(l.sol * l.supply / nullif(l.base_raw, 0) * l.sol_usd) FILTER (WHERE l.stage = '1h') AS v1h,
           max(l.sol * l.supply / nullif(l.base_raw, 0) * l.sol_usd) FILTER (WHERE l.stage = '6h') AS v6h,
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
       round(((greatest(w.p15, w.p1h, w.p6h) / nullif(w.p0, 0) - 1) * 100)::numeric, 1)::float8 AS peak_change_pct,
       round(w.v15::numeric)::float8 AS market_value_15m_usd,
       round(w.v1h::numeric)::float8 AS market_value_1h_usd,
       round(w.v6h::numeric)::float8 AS market_value_6h_usd,
       w.top1_15m AS top1_pct_15m
FROM w;

DO $$
BEGIN
    IF EXISTS (SELECT 1 FROM pg_roles WHERE rolname = 'mb_ask_reader') THEN
        BEGIN
            EXECUTE 'GRANT SELECT ON ask_price_paths TO mb_ask_reader';
        EXCEPTION WHEN insufficient_privilege THEN
            RAISE NOTICE 'mb_ask_reader: grant skipped (%)', SQLERRM;
        END;
    END IF;
END
$$;

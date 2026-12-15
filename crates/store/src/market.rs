//! Read queries behind the client data API. Results are built as JSON in
//! PostgreSQL, so each route is one round trip.

use chrono::{DateTime, Utc};
use serde_json::Value;
use sqlx::PgPool;

/// Tracked pools with tokens, discovery sources and the latest statistics.
pub async fn universe(pg: &PgPool, tiers: &[String]) -> anyhow::Result<Value> {
    let (v,): (Value,) = sqlx::query_as(
        r#"SELECT coalesce(jsonb_agg(x ORDER BY x.tier_rank, x.volume_h24_usd DESC NULLS LAST), '[]'::jsonb) FROM (
          SELECT p.address, p.instrument_id, p.dex, p.name, p.tier, p.tier_reason, p.sources,
                 p.created_at, p.first_seen,
                 CASE p.tier WHEN 'hot' THEN 0 WHEN 'warm' THEN 1 ELSE 2 END AS tier_rank,
                 jsonb_build_object('mint', p.base_mint, 'symbol', b.symbol, 'name', b.name, 'image_url', b.image_url, 'decimals', b.decimals) AS base,
                 jsonb_build_object('mint', p.quote_mint, 'symbol', q.symbol, 'name', q.name, 'image_url', q.image_url, 'decimals', q.decimals) AS quote,
                 -- The traded token: not SOL or a stablecoin. A pool of two such
                 -- (e.g. SOL/USDC) has none.
                 CASE WHEN p.base_mint = ANY(ARRAY['So11111111111111111111111111111111111111112', 'EPjFWdd5AufqSSqeM2qN1xzybapC8G4wEGGkZwyTDt1v', 'Es9vMFrzaCERmJfrF4H2FYD4KCoNkY11McCe8BenwNYB'])
                      THEN CASE WHEN p.quote_mint = ANY(ARRAY['So11111111111111111111111111111111111111112', 'EPjFWdd5AufqSSqeM2qN1xzybapC8G4wEGGkZwyTDt1v', 'Es9vMFrzaCERmJfrF4H2FYD4KCoNkY11McCe8BenwNYB'])
                                THEN 'none' ELSE 'quote' END
                      ELSE 'base' END AS token_side,
                 p.volume_h24_usd,
                 s.stats
          FROM pools p
          LEFT JOIN tokens b ON b.mint = p.base_mint
          LEFT JOIN tokens q ON q.mint = p.quote_mint
          LEFT JOIN LATERAL (
            SELECT jsonb_build_object(
              'at', ps.event_time, 'price_usd', ps.price_usd, 'price_quote', ps.price_quote,
              'quote_price_usd', ps.quote_price_usd, 'fdv_usd', ps.fdv_usd,
              'market_cap_usd', ps.market_cap_usd, 'reserve_usd', ps.reserve_usd,
              'change_m5', ps.change_m5, 'change_h1', ps.change_h1, 'change_h24', ps.change_h24,
              'volume_h24_usd', ps.volume_h24, 'buys_h24', ps.buys_h24, 'sells_h24', ps.sells_h24,
              'buyers_h24', ps.buyers_h24, 'sellers_h24', ps.sellers_h24,
              'evidence', encode(ps.evidence, 'hex')) AS stats
            FROM pool_stats ps WHERE ps.pool = p.address AND ps.event_time > now() - INTERVAL '1 day'
            ORDER BY ps.event_time DESC LIMIT 1) s ON true
          WHERE p.tier = ANY($1)
        ) x"#,
    )
    .bind(tiers)
    .fetch_one(pg)
    .await?;
    Ok(v)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Timeframe {
    M1,
    M5,
    H1,
}

impl Timeframe {
    pub fn parse(s: &str) -> Option<Self> {
        match s {
            "1m" => Some(Timeframe::M1),
            "5m" => Some(Timeframe::M5),
            "1h" => Some(Timeframe::H1),
            _ => None,
        }
    }

    pub fn seconds(self) -> i64 {
        match self {
            Timeframe::M1 => 60,
            Timeframe::M5 => 300,
            Timeframe::H1 => 3600,
        }
    }
}

/// Bars per pool: `{ pool: [[t, open, high, low, close, volume_usd], ...] }`,
/// oldest first, `t` the bar's open in UNIX seconds. Hour bars prefer the
/// provider's own hour bar if it was fetched after the hour ended; otherwise
/// a roll-up of minute bars, and an unfinished provider bar only when there
/// are no minute bars for that hour.
pub async fn bars(
    pg: &PgPool,
    pools: &[String],
    tf: Timeframe,
    from: DateTime<Utc>,
    to: DateTime<Utc>,
) -> anyhow::Result<Value> {
    let sql = match tf {
        Timeframe::M1 => {
            "SELECT pool, bucket AS b, open AS o, high AS h, low AS l, close AS c, volume_usd AS v
             FROM ohlcv_1m WHERE pool = ANY($1) AND bucket >= $2 AND bucket <= $3"
        }
        Timeframe::M5 => {
            "SELECT pool, time_bucket(INTERVAL '5 minutes', bucket) AS b, first(open, bucket) AS o, max(high) AS h,
                    min(low) AS l, last(close, bucket) AS c, sum(volume_usd) AS v
             FROM ohlcv_1m WHERE pool = ANY($1) AND bucket >= $2 AND bucket <= $3 GROUP BY 1, 2"
        }
        Timeframe::H1 => {
            "WITH p AS (SELECT pool, bucket AS b, open AS o, high AS h, low AS l, close AS c, volume_usd AS v,
                               available_at >= bucket + INTERVAL '1 hour' AS closed
                        FROM ohlcv_hour WHERE pool = ANY($1) AND bucket >= $2 AND bucket <= $3),
                  m AS (SELECT pool, time_bucket(INTERVAL '1 hour', bucket) AS b, first(open, bucket) AS o, max(high) AS h,
                               min(low) AS l, last(close, bucket) AS c, sum(volume_usd) AS v
                        FROM ohlcv_1m WHERE pool = ANY($1) AND bucket >= $2 AND bucket <= $3 GROUP BY 1, 2)
             SELECT pool, b, o, h, l, c, v FROM p WHERE closed UNION ALL
             SELECT * FROM m WHERE NOT EXISTS (SELECT 1 FROM p WHERE p.pool = m.pool AND p.b = m.b AND p.closed) UNION ALL
             SELECT pool, b, o, h, l, c, v FROM p WHERE NOT closed
               AND NOT EXISTS (SELECT 1 FROM m WHERE m.pool = p.pool AND m.b = p.b)"
        }
    };
    let q = format!(
        "SELECT coalesce(jsonb_object_agg(pool, bars), '{{}}'::jsonb) FROM (
           SELECT pool, jsonb_agg(jsonb_build_array(extract(epoch FROM b)::bigint, o, h, l, c, v) ORDER BY b) AS bars
           FROM ({sql}) x GROUP BY pool) y"
    );
    // Built only from the constant fragments above.
    let (v,): (Value,) = sqlx::query_as(sqlx::AssertSqlSafe(q))
        .bind(pools)
        .bind(from)
        .bind(to)
        .fetch_one(pg)
        .await?;
    Ok(v)
}

/// Trades per pool since `since`, newest first, at most `limit` per pool.
/// Each carries the transaction, the signer and the evidence it came from.
pub async fn trades(
    pg: &PgPool,
    pools: &[String],
    since: DateTime<Utc>,
    limit: i64,
) -> anyhow::Result<Value> {
    let (v,): (Value,) = sqlx::query_as(
        r#"SELECT coalesce(jsonb_object_agg(pool, trades), '{}'::jsonb) FROM (
             SELECT pool, jsonb_agg(jsonb_build_object(
                 'id', trade_id, 'tx', split_part(trade_id, ':', 1), 'at', extract(epoch FROM event_time),
                 'available_at', extract(epoch FROM available_at),
                 'side', CASE WHEN side > 0 THEN 'buy' ELSE 'sell' END,
                 'base_amount', base_amount, 'quote_amount', quote_amount, 'price_usd', price_usd,
                 'volume_usd', volume_usd, 'trader', trader, 'block', block, 'source', source,
                 'evidence', encode(evidence, 'hex')) ORDER BY event_time DESC) AS trades
             FROM (SELECT *, row_number() OVER (PARTITION BY pool ORDER BY event_time DESC) AS rn
                   FROM trades WHERE pool = ANY($1) AND event_time > $2) t
             WHERE rn <= $3 GROUP BY pool) y"#,
    )
    .bind(pools)
    .bind(since)
    .bind(limit)
    .fetch_one(pg)
    .await?;
    Ok(v)
}

/// Latest holder summary and top holders per mint. `top10_pct` comes from
/// CoinGecko's distribution when it has one, else from the top-holder list.
pub async fn holders(pg: &PgPool, mints: &[String]) -> anyhow::Result<Value> {
    let (v,): (Value,) = sqlx::query_as(
        r#"SELECT coalesce(jsonb_object_agg(mint, info), '{}'::jsonb) FROM (
             SELECT t.mint, jsonb_build_object(
               'info', (SELECT jsonb_build_object('at', ti.event_time, 'holders', ti.holders, 'top10_pct', ti.top10_pct,
                          'gt_score', ti.gt_score, 'mint_authority', ti.mint_authority, 'freeze_authority', ti.freeze_authority,
                          'honeypot', ti.honeypot, 'verified', ti.verified, 'evidence', encode(ti.evidence, 'hex'))
                        FROM token_info ti WHERE ti.mint = t.mint ORDER BY ti.event_time DESC LIMIT 1),
               'top', (SELECT jsonb_build_object('at', h.event_time,
                          -- Rows are objects since contract v2 (older ones are arrays).
                          'holders', (SELECT coalesce(jsonb_agg(jsonb_build_object(
                                         'address', coalesce(e->>'address', e->>0), 'pct', coalesce(e->'pct', e->1),
                                         'amount', e->'amount', 'label', coalesce(e->'label', e->2)) ORDER BY n), '[]'::jsonb)
                                      FROM jsonb_array_elements(h.top) WITH ORDINALITY AS x(e, n)),
                          'top10_pct_from_list', (SELECT CASE WHEN count(*) FILTER (WHERE jsonb_typeof(e->'pct') = 'number') = count(*)
                                                              THEN sum((e->>'pct')::float8) END
                                                  FROM jsonb_array_elements(h.top) WITH ORDINALITY AS x(e, n)
                                                  WHERE n <= 10 AND jsonb_typeof(e) = 'object'),
                          'supply', h.supply, 'supply_evidence', encode(h.supply_evidence, 'hex'),
                          'evidence', encode(h.evidence, 'hex'))
                       FROM holders h WHERE h.mint = t.mint ORDER BY h.event_time DESC LIMIT 1),
               'history', (SELECT jsonb_build_object('at', x.fetched_at, 'points', x.data, 'evidence', encode(x.evidence, 'hex'))
                           FROM token_extras x WHERE x.mint = t.mint AND x.kind = 'holders_chart'),
               'top_traders', (SELECT jsonb_build_object('at', x.fetched_at, 'traders', x.data, 'evidence', encode(x.evidence, 'hex'))
                               FROM token_extras x WHERE x.mint = t.mint AND x.kind = 'top_traders')) AS info
             FROM unnest($1::text[]) AS t(mint)) y"#,
    )
    .bind(mints)
    .fetch_one(pg)
    .await?;
    Ok(v)
}

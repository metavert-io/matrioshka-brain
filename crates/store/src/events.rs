//! Batch writer: events into their hypertables, one UNNEST insert per kind.

use mb_contracts::{Body, Event, Side};
use mb_types::InstrumentId;
use sqlx::PgPool;

use crate::ts;

/// Counts of rows written per table.
#[derive(Debug, Default, Clone, Copy)]
pub struct Written {
    pub trades: usize,
    pub bars: usize,
    pub stats: usize,
    pub reserves: usize,
    pub token_info: usize,
    pub holders: usize,
    pub price_refs: usize,
    pub network: usize,
    pub gaps: usize,
    pub quotes: usize,
    pub skipped: usize,
}

fn ev_bytes(e: &Event) -> Option<Vec<u8>> {
    e.evidence.map(|r| r.hash.to_vec())
}

/// Writes a batch of events. `pool_of` resolves an instrument to its pool
/// address; events for unknown instruments are skipped and counted.
pub async fn write(
    pg: &PgPool,
    events: &[Event],
    pool_of: &(dyn Fn(InstrumentId) -> Option<String> + Sync),
) -> anyhow::Result<Written> {
    let mut w = Written::default();

    // Trades.
    let mut t = (
        vec![],
        vec![],
        vec![],
        vec![],
        vec![],
        vec![],
        vec![],
        vec![],
        vec![],
        vec![],
        vec![],
        vec![],
        vec![],
    );
    // Bars.
    let mut b = (
        vec![],
        vec![],
        vec![],
        vec![],
        vec![],
        vec![],
        vec![],
        vec![],
        vec![],
        vec![],
    );
    // Pool stats.
    let mut s: Vec<(String, &Event, &mb_contracts::PoolStats)> = vec![];
    // Reserves.
    let mut r = (
        vec![],
        vec![],
        vec![],
        vec![],
        vec![],
        vec![],
        vec![],
        vec![],
        vec![],
    );
    let mut ti: Vec<(&Event, &mb_contracts::TokenInfo)> = vec![];
    let mut ho: Vec<(&Event, &mb_contracts::Holders)> = vec![];
    let mut pr: Vec<(&Event, &mb_contracts::PriceRef)> = vec![];
    let mut nw: Vec<(&Event, &mb_contracts::NetworkStat)> = vec![];
    let mut gp: Vec<(&Event, &mb_contracts::Gap)> = vec![];
    let mut qu: Vec<(&Event, &mb_contracts::ExternalQuote)> = vec![];
    let mut hb: Vec<(String, &Event, &mb_contracts::Bar)> = vec![];

    for e in events {
        let pool = e.instrument.and_then(pool_of);
        match (&e.body, pool) {
            (Body::Trade(x), Some(pool)) => {
                t.0.push(pool);
                t.1.push(x.id.clone());
                t.2.push(ts(e.event_time));
                t.3.push(ts(e.available_at));
                t.4.push(if x.side == Side::Buy { 1i16 } else { -1i16 });
                t.5.push(x.base_amount);
                t.6.push(x.quote_amount);
                t.7.push(x.price_usd);
                t.8.push(x.volume_usd);
                t.9.push(x.trader.map(|p| p.to_string()));
                t.10.push(x.block.map(|v| v as i64));
                t.11.push(e.source.as_str());
                t.12.push(ev_bytes(e));
            }
            (Body::Bar(x), Some(pool)) if x.interval_s == 60 => {
                b.0.push(pool);
                b.1.push(ts(e.event_time));
                b.2.push(ts(e.available_at));
                b.3.push(x.open);
                b.4.push(x.high);
                b.5.push(x.low);
                b.6.push(x.close);
                b.7.push(x.volume_usd);
                b.8.push(e.source.as_str());
                b.9.push(ev_bytes(e));
            }
            (Body::Bar(x), Some(pool)) if x.interval_s == 3600 => hb.push((pool, e, x)),
            (Body::PoolStats(x), Some(pool)) => s.push((pool, e, x)),
            (Body::PoolReserves(x), Some(pool)) => {
                r.0.push(pool);
                r.1.push(ts(e.event_time));
                r.2.push(ts(e.available_at));
                r.3.push(x.slot as i64);
                r.4.push(x.base_raw.to_string());
                r.5.push(x.quote_raw.to_string());
                r.6.push(x.price_quote);
                r.7.push(ev_bytes(e));
                r.8.push(x.virtual_quote);
            }
            (Body::TokenInfo(x), _) if x.mint.is_some() => ti.push((e, x)),
            (Body::Holders(x), _) if x.mint.is_some() => ho.push((e, x)),
            (Body::PriceRef(x), _) => pr.push((e, x)),
            (Body::Network(x), _) => nw.push((e, x)),
            (Body::Gap(x), _) => gp.push((e, x)),
            (Body::Quote(x), _) => qu.push((e, x)),
            _ => w.skipped += 1,
        }
    }

    let mut tx = pg.begin().await?;
    if !t.0.is_empty() {
        w.trades = t.0.len();
        sqlx::query(
            "INSERT INTO trades (pool, trade_id, event_time, available_at, side, base_amount, quote_amount, price_usd, volume_usd, trader, block, source, evidence)
             SELECT * FROM UNNEST($1::text[], $2::text[], $3::timestamptz[], $4::timestamptz[], $5::int2[], $6::float8[], $7::float8[], $8::float8[], $9::float8[], $10::text[], $11::int8[], $12::text[], $13::bytea[])
             ON CONFLICT DO NOTHING",
        )
        .bind(&t.0).bind(&t.1).bind(&t.2).bind(&t.3).bind(&t.4).bind(&t.5).bind(&t.6).bind(&t.7).bind(&t.8).bind(&t.9).bind(&t.10).bind(&t.11).bind(&t.12)
        .execute(&mut *tx)
        .await?;
    }
    if !hb.is_empty() {
        w.bars += hb.len();
        let pool: Vec<&str> = hb.iter().map(|x| x.0.as_str()).collect();
        let bucket: Vec<_> = hb.iter().map(|x| ts(x.1.event_time)).collect();
        let avail: Vec<_> = hb.iter().map(|x| ts(x.1.available_at)).collect();
        let col =
            |f: fn(&mb_contracts::Bar) -> f64| hb.iter().map(|x| f(x.2)).collect::<Vec<f64>>();
        let src: Vec<&str> = hb.iter().map(|x| x.1.source.as_str()).collect();
        let evb: Vec<Option<Vec<u8>>> = hb.iter().map(|x| ev_bytes(x.1)).collect();
        sqlx::query(
            "INSERT INTO ohlcv_hour (pool, bucket, available_at, open, high, low, close, volume_usd, source, evidence)
             SELECT * FROM UNNEST($1::text[], $2::timestamptz[], $3::timestamptz[], $4::float8[], $5::float8[], $6::float8[], $7::float8[], $8::float8[], $9::text[], $10::bytea[])
             ON CONFLICT (pool, bucket) DO UPDATE SET available_at = EXCLUDED.available_at, open = EXCLUDED.open, high = EXCLUDED.high,
               low = EXCLUDED.low, close = EXCLUDED.close, volume_usd = EXCLUDED.volume_usd, source = EXCLUDED.source, evidence = EXCLUDED.evidence
             WHERE ohlcv_hour.available_at < EXCLUDED.available_at",
        )
        .bind(&pool).bind(&bucket).bind(&avail)
        .bind(col(|b| b.open)).bind(col(|b| b.high)).bind(col(|b| b.low)).bind(col(|b| b.close)).bind(col(|b| b.volume_usd))
        .bind(&src).bind(&evb)
        .execute(&mut *tx)
        .await?;
    }
    if !b.0.is_empty() {
        w.bars += b.0.len();
        // A later observation of the same bar replaces an earlier, partial one.
        sqlx::query(
            "INSERT INTO ohlcv_1m (pool, bucket, available_at, open, high, low, close, volume_usd, source, evidence)
             SELECT * FROM UNNEST($1::text[], $2::timestamptz[], $3::timestamptz[], $4::float8[], $5::float8[], $6::float8[], $7::float8[], $8::float8[], $9::text[], $10::bytea[])
             ON CONFLICT (pool, bucket) DO UPDATE SET available_at = EXCLUDED.available_at, open = EXCLUDED.open, high = EXCLUDED.high,
               low = EXCLUDED.low, close = EXCLUDED.close, volume_usd = EXCLUDED.volume_usd, source = EXCLUDED.source, evidence = EXCLUDED.evidence
             WHERE ohlcv_1m.available_at < EXCLUDED.available_at",
        )
        .bind(&b.0).bind(&b.1).bind(&b.2).bind(&b.3).bind(&b.4).bind(&b.5).bind(&b.6).bind(&b.7).bind(&b.8).bind(&b.9)
        .execute(&mut *tx)
        .await?;
    }
    for (pool, e, x) in &s {
        sqlx::query(
            "INSERT INTO pool_stats (pool, event_time, available_at, price_usd, price_quote, quote_price_usd, reserve_usd, fdv_usd, market_cap_usd,
               change_m5, change_h1, change_h24,
               buys_m5, sells_m5, buyers_m5, sellers_m5, volume_m5,
               buys_h1, sells_h1, buyers_h1, sellers_h1, volume_h1,
               buys_h24, sells_h24, buyers_h24, sellers_h24, volume_h24, evidence)
             VALUES ($1,$2,$3,$4,$5,$6,$7,$8,$9,$10,$11,$12,$13,$14,$15,$16,$17,$18,$19,$20,$21,$22,$23,$24,$25,$26,$27,$28)",
        )
        .bind(pool).bind(ts(e.event_time)).bind(ts(e.available_at))
        .bind(x.price_usd).bind(x.price_quote).bind(x.quote_price_usd).bind(x.reserve_usd).bind(x.fdv_usd).bind(x.market_cap_usd)
        .bind(x.change_m5).bind(x.change_h1).bind(x.change_h24)
        .bind(x.m5.buys as i32).bind(x.m5.sells as i32).bind(x.m5.buyers as i32).bind(x.m5.sellers as i32).bind(x.m5.volume_usd)
        .bind(x.h1.buys as i32).bind(x.h1.sells as i32).bind(x.h1.buyers as i32).bind(x.h1.sellers as i32).bind(x.h1.volume_usd)
        .bind(x.h24.buys as i32).bind(x.h24.sells as i32).bind(x.h24.buyers as i32).bind(x.h24.sellers as i32).bind(x.h24.volume_usd)
        .bind(ev_bytes(e))
        .execute(&mut *tx)
        .await?;
    }
    w.stats = s.len();
    if !r.0.is_empty() {
        w.reserves = r.0.len();
        sqlx::query(
            "INSERT INTO pool_reserves (pool, event_time, available_at, slot, base_raw, quote_raw, price_quote, evidence, virtual_quote)
             SELECT p, et, aa, sl, br::numeric, qr::numeric, pq, ev, vq FROM UNNEST($1::text[], $2::timestamptz[], $3::timestamptz[], $4::int8[], $5::text[], $6::text[], $7::float8[], $8::bytea[], $9::int8[])
               AS t(p, et, aa, sl, br, qr, pq, ev, vq)",
        )
        .bind(&r.0).bind(&r.1).bind(&r.2).bind(&r.3).bind(&r.4).bind(&r.5).bind(&r.6).bind(&r.7).bind(&r.8)
        .execute(&mut *tx)
        .await?;
    }
    for (e, x) in &ti {
        sqlx::query(
            "INSERT INTO token_info (mint, event_time, available_at, gt_score, holders, top10_pct, mint_authority, freeze_authority, honeypot, verified, evidence)
             VALUES ($1,$2,$3,$4,$5,$6,$7,$8,$9,$10,$11)",
        )
        .bind(x.mint.unwrap().to_string()).bind(ts(e.event_time)).bind(ts(e.available_at))
        .bind(x.gt_score).bind(x.holders.map(|v| v as i64)).bind(x.top10_pct)
        .bind(x.mint_authority).bind(x.freeze_authority).bind(x.honeypot).bind(x.verified).bind(ev_bytes(e))
        .execute(&mut *tx)
        .await?;
    }
    w.token_info = ti.len();
    for (e, x) in &ho {
        let top = serde_json::to_value(&x.top)?;
        sqlx::query("INSERT INTO holders (mint, event_time, available_at, top, evidence, supply, supply_evidence) VALUES ($1,$2,$3,$4,$5,$6,$7)")
            .bind(x.mint.unwrap().to_string()).bind(ts(e.event_time)).bind(ts(e.available_at)).bind(top).bind(ev_bytes(e))
            .bind(x.supply).bind(x.supply_evidence.map(|r| r.hash.to_vec()))
            .execute(&mut *tx)
            .await?;
    }
    w.holders = ho.len();
    for (e, x) in &pr {
        sqlx::query("INSERT INTO price_refs (asset, event_time, available_at, usd, source, evidence) VALUES ($1,$2,$3,$4,$5,$6)")
            .bind(x.asset.to_string()).bind(ts(e.event_time)).bind(ts(e.available_at)).bind(x.usd).bind(e.source.as_str()).bind(ev_bytes(e))
            .execute(&mut *tx)
            .await?;
    }
    w.price_refs = pr.len();
    for (e, x) in &nw {
        sqlx::query("INSERT INTO network_stats (event_time, available_at, slot, tps, prio_fee_p50, prio_fee_p90, instrument) VALUES ($1,$2,$3,$4,$5,$6,$7)")
            .bind(ts(e.event_time)).bind(ts(e.available_at)).bind(x.slot as i64).bind(x.tps)
            .bind(x.prio_fee_p50.map(|v| v as i64)).bind(x.prio_fee_p90.map(|v| v as i64))
            .bind(e.instrument.map(|i| i.0 as i32))
            .execute(&mut *tx)
            .await?;
    }
    w.network = nw.len();
    for (e, x) in &gp {
        sqlx::query("INSERT INTO gaps (ts, feed, missing, reason) VALUES ($1,$2,$3,$4)")
            .bind(ts(e.available_at))
            .bind(&x.feed)
            .bind(x.missing.map(|v| v as i64))
            .bind(&x.reason)
            .execute(&mut *tx)
            .await?;
    }
    w.gaps = gp.len();
    for (e, x) in &qu {
        sqlx::query(
            "INSERT INTO external_quotes (venue, mint_in, mint_out, amount_in, amount_out, min_out, slippage_bps,
               context_slot, price_impact_pct, route_label, valid_for_us, event_time, available_at, evidence)
             VALUES ($1, $2, $3, $4::text::numeric, $5::text::numeric, $6::text::numeric, $7, $8, $9, $10, $11, $12, $13, $14)",
        )
        .bind(x.venue.as_str())
        .bind(x.mint_in.to_string())
        .bind(x.mint_out.to_string())
        .bind(x.amount_in.to_string())
        .bind(x.amount_out.to_string())
        .bind(x.min_out.to_string())
        .bind(x.slippage_bps as i32)
        .bind(x.context_slot.map(|v| v as i64))
        .bind(x.price_impact_pct)
        .bind(&x.route_label)
        .bind(x.valid_for_us.min(i64::MAX as u64) as i64)
        .bind(ts(e.event_time))
        .bind(ts(e.available_at))
        .bind(ev_bytes(e))
        .execute(&mut *tx)
        .await?;
    }
    w.quotes = qu.len();
    tx.commit().await?;
    Ok(w)
}

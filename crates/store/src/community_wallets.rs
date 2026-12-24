//! Wallet Forensics' tape (migration 9037; docs/wallets-tape.md): the
//! windows read per graduate, the swaps, fingerprints and first-hop
//! destinations found in them. The reading itself is
//! `mb_service::community::wallets`.

use chrono::{DateTime, Utc};
use serde::Serialize;
use sqlx::PgPool;

/// A window's kinds: the pool's first minutes, the curve's last minutes.
pub const POOL_FIRST: &str = "pool_first";
pub const CURVE_LAST: &str = "curve_last";

/// A window as stored.
#[derive(Clone, Debug, PartialEq, Serialize, sqlx::FromRow)]
pub struct Window {
    pub mint: String,
    pub kind: String,
    pub address: String,
    pub pool: String,
    pub graduated_at: DateTime<Utc>,
    pub from_at: DateTime<Utc>,
    pub to_at: DateTime<Utc>,
    pub state: String,
    pub tier: i16,
    pub estimate: Option<i32>,
    pub cursor: Option<String>,
    pub requests: i32,
    pub transactions: i32,
    pub swaps: i32,
    pub unread: i32,
    pub dropped: i32,
    pub credits: i32,
    pub errors: i32,
    pub outages: i32,
    pub fails: i32,
    pub retry_at: Option<DateTime<Utc>>,
    pub last_error: Option<String>,
    pub started_at: Option<DateTime<Utc>>,
    pub done_at: Option<DateTime<Utc>>,
    pub complete: bool,
}

const WINDOW_COLS: &str = "mint, kind, address, pool, graduated_at, from_at, to_at, state, tier, estimate, cursor,
     requests, transactions, swaps, unread, dropped, credits, errors, outages, fails, retry_at, last_error,
     started_at, done_at, complete";

/// A window to plan.
#[derive(Clone, Debug, PartialEq)]
pub struct NewWindow {
    pub mint: String,
    pub kind: &'static str,
    pub address: String,
    pub pool: String,
    pub graduated_at: DateTime<Utc>,
    pub from_at: DateTime<Utc>,
    pub to_at: DateTime<Utc>,
}

/// A graduate (since `since`) missing one of its windows: none yet, or
/// (after a stop part way) its curve window when curve windows are read.
#[derive(Clone, Debug, PartialEq, sqlx::FromRow)]
pub struct Graduate {
    pub mint: String,
    pub pool: String,
    pub graduated_at: DateTime<Utc>,
}

pub async fn unplanned(
    pg: &PgPool,
    since: DateTime<Utc>,
    curve: bool,
    limit: i64,
) -> anyhow::Result<Vec<Graduate>> {
    Ok(sqlx::query_as(
        "SELECT g.mint, g.pool, g.graduated_at FROM community_graduations g
         WHERE g.graduated_at >= $1
           AND (NOT EXISTS (SELECT 1 FROM community_wallet_windows w WHERE w.mint = g.mint AND w.kind = 'pool_first')
                OR ($2 AND NOT EXISTS (SELECT 1 FROM community_wallet_windows w
                                        WHERE w.mint = g.mint AND w.kind = 'curve_last')))
         ORDER BY g.graduated_at
         LIMIT $3",
    )
    .bind(since)
    .bind(curve)
    .bind(limit)
    .fetch_all(pg)
    .await?)
}

/// Adds windows, all in one transaction (one already there is left as it
/// is); how many were new.
pub async fn plan(pg: &PgPool, w: &[NewWindow], now: DateTime<Utc>) -> anyhow::Result<u64> {
    let mut tx = pg.begin().await?;
    let n = insert_windows(&mut tx, w, now).await?;
    tx.commit().await?;
    Ok(n)
}

async fn insert_windows(
    tx: &mut sqlx::PgConnection,
    w: &[NewWindow],
    now: DateTime<Utc>,
) -> anyhow::Result<u64> {
    let mut n = 0;
    for x in w {
        n += sqlx::query(
            "INSERT INTO community_wallet_windows (mint, kind, address, pool, graduated_at, from_at, to_at, planned_at)
             VALUES ($1, $2, $3, $4, $5, $6, $7, $8) ON CONFLICT (mint, kind) DO NOTHING",
        )
        .bind(&x.mint)
        .bind(x.kind)
        .bind(&x.address)
        .bind(&x.pool)
        .bind(x.graduated_at)
        .bind(x.from_at)
        .bind(x.to_at)
        .bind(now)
        .execute(&mut *tx)
        .await?
        .rows_affected();
    }
    Ok(n)
}

/// Sets each unread window's tier and estimate from what the brain knows
/// now: the screen's latest verdict on its pool, narratives and visitors'
/// checks of its coin, its 15-minute look's trade count.
pub async fn prioritize(pg: &PgPool) -> anyhow::Result<u64> {
    Ok(sqlx::query(
        "UPDATE community_wallet_windows w SET
            tier = CASE
                WHEN coalesce((SELECT s.pass FROM screens s WHERE s.pool = w.pool ORDER BY s.at DESC, s.id DESC LIMIT 1), false) THEN 0
                WHEN EXISTS (SELECT 1 FROM community_coin_narratives n WHERE n.mint = w.mint AND n.shown)
                  OR EXISTS (SELECT 1 FROM community_checks k WHERE k.mint = w.mint AND k.at >= w.graduated_at) THEN 1
                ELSE 2 END,
            estimate = (SELECT CASE WHEN jsonb_typeof(l.facts->'trades') = 'number'
                                    THEN least((l.facts->>'trades')::numeric, 2147483647)::int END
                        FROM community_looks l WHERE l.pool = w.pool AND l.stage = '15m')
         WHERE w.state IN ('pending', 'reading')",
    )
    .execute(pg)
    .await?
    .rows_affected())
}

/// Windows still unread whose graduate is older than `before`: never read
/// now (coverage missing, said so). How many. A coin someone asked for
/// keeps its windows until its graduate is older than `requested_before`.
pub async fn skip_old(
    pg: &PgPool,
    before: DateTime<Utc>,
    requested_before: DateTime<Utc>,
    now: DateTime<Utc>,
) -> anyhow::Result<u64> {
    Ok(sqlx::query(
        "UPDATE community_wallet_windows w SET state = 'skipped', done_at = $2, cursor = NULL
         WHERE w.state IN ('pending', 'reading') AND w.graduated_at < $1
           AND (w.graduated_at < $3
                OR NOT EXISTS (SELECT 1 FROM community_wallet_requests r WHERE r.mint = w.mint))",
    )
    .bind(before)
    .bind(now)
    .bind(requested_before)
    .execute(pg)
    .await?
    .rows_affected())
}

/// The next window to read, and whether someone asked for its coin.
#[derive(Clone, Debug, PartialEq, sqlx::FromRow)]
pub struct Next {
    #[sqlx(flatten)]
    pub window: Window,
    pub requested: bool,
}

/// The next window to read: coins someone asked for before all others
/// (first asked, first read, a coin to its end before the next), then one
/// part read, then by tier, the fewest trades, the oldest; only windows that
/// ended `ready_s` seconds before now, whose graduate is still young enough
/// (`since`; `requested_since` for a requested coin), and not backing off
/// (`retry_at`). A `failed` window comes back once its cool-down is over.
pub async fn next(
    pg: &PgPool,
    now: DateTime<Utc>,
    ready_s: i64,
    since: DateTime<Utc>,
    requested_since: DateTime<Utc>,
) -> anyhow::Result<Option<Next>> {
    Ok(sqlx::query_as(sqlx::AssertSqlSafe(format!(
        "SELECT {WINDOW_COLS}, r.asked_at IS NOT NULL AS requested
         FROM community_wallet_windows
         LEFT JOIN (SELECT mint AS asked, min(requested_at) AS asked_at
                    FROM community_wallet_requests WHERE requested_at >= $4 GROUP BY mint) r
                ON r.asked = mint
         WHERE (state IN ('pending', 'reading') OR (state = 'failed' AND retry_at IS NOT NULL))
           AND to_at + make_interval(secs => $2) <= $1
           AND graduated_at >= CASE WHEN r.asked_at IS NOT NULL THEN $4 ELSE $3 END
           AND (retry_at IS NULL OR retry_at <= $1)
         ORDER BY r.asked_at NULLS LAST, r.asked, (state = 'reading') DESC, tier,
                  estimate NULLS LAST, graduated_at, kind
         LIMIT 1"
    )))
    .bind(now)
    .bind(ready_s as f64)
    .bind(since)
    .bind(requested_since)
    .fetch_optional(pg)
    .await?)
}

pub async fn window(pg: &PgPool, mint: &str, kind: &str) -> anyhow::Result<Option<Window>> {
    Ok(sqlx::query_as(sqlx::AssertSqlSafe(format!(
        "SELECT {WINDOW_COLS} FROM community_wallet_windows WHERE mint = $1 AND kind = $2"
    )))
    .bind(mint)
    .bind(kind)
    .fetch_optional(pg)
    .await?)
}

/// One swap row.
#[derive(Clone, Debug, PartialEq)]
pub struct SwapRow {
    pub at: DateTime<Utc>,
    pub slot: i64,
    pub signature: String,
    pub ix: i16,
    pub venue: &'static str,
    pub mint: String,
    pub pool: Option<String>,
    pub wallet: String,
    pub buy: bool,
    pub token_raw: i64,
    pub sol_raw: i64,
    pub wallet_sol_raw: i64,
    pub fee_raw: i64,
    pub bound_raw: Option<u64>,
    pub min_token_raw: Option<u64>,
    pub slippage_bps: Option<i16>,
    pub pool_sol_raw: i64,
    pub pool_token_raw: i64,
    pub ix_name: Option<String>,
    pub fee_payer: String,
    pub depth: Option<i16>,
    pub caller: Option<String>,
}

/// One fingerprint row.
#[derive(Clone, Debug, PartialEq)]
pub struct FingerprintRow {
    pub at: DateTime<Utc>,
    pub slot: i64,
    pub signature: String,
    pub fee_payer: String,
    pub signers: i16,
    pub version: String,
    pub cu_limit: Option<i64>,
    pub cu_price_micro: Option<i64>,
    pub v1_priority_fee: Option<i64>,
    pub tip_account: Option<String>,
    pub tip_lamports: Option<i64>,
    pub programs: Vec<String>,
    pub alts: Vec<String>,
    pub opens: Vec<String>,
    pub closes: i32,
    pub transfers: i32,
    pub instructions: i16,
    pub sol_round: Option<i16>,
}

/// One first-hop destination row.
#[derive(Clone, Debug, PartialEq)]
pub struct DestinationRow {
    pub at: DateTime<Utc>,
    pub slot: i64,
    pub signature: String,
    pub wallet: String,
    pub dest: String,
    pub kind: &'static str,
    pub lamports: Option<i64>,
}

/// One answer read for a window, and where the window stands after it.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Page {
    pub swaps: Vec<SwapRow>,
    pub fingerprints: Vec<FingerprintRow>,
    pub destinations: Vec<DestinationRow>,
    pub transactions: i32,
    pub unread: i32,
    /// Swaps seen but not stored (an amount past what the tape holds).
    pub dropped: i32,
    pub credits: i32,
    /// The answer's evidence hash.
    pub evidence: Vec<u8>,
    /// Where the next read resumes; `None` with `done`.
    pub cursor: Option<String>,
    pub done: bool,
}

/// Stores one answer's rows and moves the window on, in one transaction:
/// a read that stops part way resumes at the last stored cursor, and rows
/// read twice are kept once.
pub async fn save_page(
    pg: &PgPool,
    mint: &str,
    kind: &str,
    p: &Page,
    now: DateTime<Utc>,
) -> anyhow::Result<()> {
    let mut tx = pg.begin().await?;
    if !p.swaps.is_empty() {
        let s = &p.swaps;
        let col = |f: &dyn Fn(&SwapRow) -> String| s.iter().map(f).collect::<Vec<_>>();
        sqlx::query(
            "INSERT INTO community_wallet_swaps (at, slot, signature, ix, venue, mint, pool, wallet, buy, token_raw,
                 sol_raw, wallet_sol_raw, fee_raw, bound_raw, min_token_raw, slippage_bps, pool_sol_raw, pool_token_raw,
                 ix_name, fee_payer, depth, caller, window_kind, evidence)
             SELECT at, slot, signature, ix, venue, mint, pool, wallet, buy, token_raw, sol_raw, wallet_sol_raw, fee_raw,
                    bound::numeric, min_token::numeric, slippage, pool_sol, pool_token, ix_name, fee_payer, depth, caller, $23, $24
             FROM UNNEST($1::timestamptz[], $2::int8[], $3::text[], $4::int2[], $5::text[], $6::text[], $7::text[],
                         $8::text[], $9::bool[], $10::int8[], $11::int8[], $12::int8[], $13::int8[], $14::text[],
                         $15::text[], $16::int2[], $17::int8[], $18::int8[], $19::text[], $20::text[], $21::int2[], $22::text[])
                  AS t(at, slot, signature, ix, venue, mint, pool, wallet, buy, token_raw, sol_raw, wallet_sol_raw, fee_raw,
                       bound, min_token, slippage, pool_sol, pool_token, ix_name, fee_payer, depth, caller)
             ON CONFLICT DO NOTHING",
        )
        .bind(s.iter().map(|r| r.at).collect::<Vec<_>>())
        .bind(s.iter().map(|r| r.slot).collect::<Vec<_>>())
        .bind(col(&|r| r.signature.clone()))
        .bind(s.iter().map(|r| r.ix).collect::<Vec<_>>())
        .bind(col(&|r| r.venue.to_string()))
        .bind(col(&|r| r.mint.clone()))
        .bind(s.iter().map(|r| r.pool.clone()).collect::<Vec<_>>())
        .bind(col(&|r| r.wallet.clone()))
        .bind(s.iter().map(|r| r.buy).collect::<Vec<_>>())
        .bind(s.iter().map(|r| r.token_raw).collect::<Vec<_>>())
        .bind(s.iter().map(|r| r.sol_raw).collect::<Vec<_>>())
        .bind(s.iter().map(|r| r.wallet_sol_raw).collect::<Vec<_>>())
        .bind(s.iter().map(|r| r.fee_raw).collect::<Vec<_>>())
        .bind(
            s.iter()
                .map(|r| r.bound_raw.map(|v| v.to_string()))
                .collect::<Vec<_>>(),
        )
        .bind(
            s.iter()
                .map(|r| r.min_token_raw.map(|v| v.to_string()))
                .collect::<Vec<_>>(),
        )
        .bind(s.iter().map(|r| r.slippage_bps).collect::<Vec<_>>())
        .bind(s.iter().map(|r| r.pool_sol_raw).collect::<Vec<_>>())
        .bind(s.iter().map(|r| r.pool_token_raw).collect::<Vec<_>>())
        .bind(s.iter().map(|r| r.ix_name.clone()).collect::<Vec<_>>())
        .bind(col(&|r| r.fee_payer.clone()))
        .bind(s.iter().map(|r| r.depth).collect::<Vec<_>>())
        .bind(s.iter().map(|r| r.caller.clone()).collect::<Vec<_>>())
        .bind(kind)
        .bind(&p.evidence)
        .execute(&mut *tx)
        .await?;
    }
    for f in &p.fingerprints {
        sqlx::query(
            "INSERT INTO community_wallet_fingerprints (at, slot, signature, mint, fee_payer, signers, version, cu_limit,
                 cu_price_micro, v1_priority_fee, tip_account, tip_lamports, programs, alts, opens, closes, transfers,
                 instructions, sol_round, evidence)
             VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11, $12, $13, $14, $15, $16, $17, $18, $19, $20)
             ON CONFLICT DO NOTHING",
        )
        .bind(f.at)
        .bind(f.slot)
        .bind(&f.signature)
        .bind(mint)
        .bind(&f.fee_payer)
        .bind(f.signers)
        .bind(&f.version)
        .bind(f.cu_limit)
        .bind(f.cu_price_micro)
        .bind(f.v1_priority_fee)
        .bind(&f.tip_account)
        .bind(f.tip_lamports)
        .bind(&f.programs)
        .bind(&f.alts)
        .bind(&f.opens)
        .bind(f.closes)
        .bind(f.transfers)
        .bind(f.instructions)
        .bind(f.sol_round)
        .bind(&p.evidence)
        .execute(&mut *tx)
        .await?;
    }
    if !p.destinations.is_empty() {
        let d = &p.destinations;
        sqlx::query(
            "INSERT INTO community_wallet_destinations (at, slot, signature, mint, wallet, dest, kind, lamports, evidence)
             SELECT at, slot, signature, $7, wallet, dest, kind, lamports, $8
             FROM UNNEST($1::timestamptz[], $2::int8[], $3::text[], $4::text[], $5::text[], $6::text[], $9::int8[])
                  AS t(at, slot, signature, wallet, dest, kind, lamports)
             ON CONFLICT DO NOTHING",
        )
        .bind(d.iter().map(|r| r.at).collect::<Vec<_>>())
        .bind(d.iter().map(|r| r.slot).collect::<Vec<_>>())
        .bind(d.iter().map(|r| r.signature.clone()).collect::<Vec<_>>())
        .bind(d.iter().map(|r| r.wallet.clone()).collect::<Vec<_>>())
        .bind(d.iter().map(|r| r.dest.clone()).collect::<Vec<_>>())
        .bind(d.iter().map(|r| r.kind.to_string()).collect::<Vec<_>>())
        .bind(mint)
        .bind(&p.evidence)
        .bind(d.iter().map(|r| r.lamports).collect::<Vec<_>>())
        .execute(&mut *tx)
        .await?;
    }
    sqlx::query(
        "UPDATE community_wallet_windows SET
            state = CASE WHEN $3 THEN 'done' ELSE 'reading' END,
            cursor = $4,
            requests = requests + 1,
            transactions = transactions + $5,
            swaps = swaps + $6,
            unread = unread + $7,
            credits = credits + $8,
            evidence = array_append(evidence, $9),
            started_at = coalesce(started_at, $10),
            done_at = CASE WHEN $3 THEN $10 END,
            dropped = dropped + $11,
            fails = 0,
            retry_at = NULL,
            last_error = NULL
         WHERE mint = $1 AND kind = $2",
    )
    .bind(mint)
    .bind(kind)
    .bind(p.done)
    .bind(&p.cursor)
    .bind(p.transactions)
    .bind(p.swaps.len() as i32)
    .bind(p.unread)
    .bind(p.credits)
    .bind(&p.evidence)
    .bind(now)
    .bind(p.dropped)
    .execute(&mut *tx)
    .await?;
    tx.commit().await?;
    Ok(())
}

/// A read that failed. One about this window (`counts`: refused,
/// unreadable, not stored) is counted, and after `give_up` of them the
/// window is `failed` (coverage missing) until `cooldown_s` have passed;
/// one that wasn't (an outage) is only noted. Either way the window backs
/// off: 60 seconds, doubling with each failure in a row, at most 30
/// minutes. Its state after.
#[allow(clippy::too_many_arguments)]
pub async fn failed_read(
    pg: &PgPool,
    mint: &str,
    kind: &str,
    error: &str,
    counts: bool,
    give_up: i32,
    cooldown_s: i64,
    now: DateTime<Utc>,
) -> anyhow::Result<String> {
    Ok(sqlx::query_scalar(
        "UPDATE community_wallet_windows SET
            errors = errors + CASE WHEN $4 THEN 1 ELSE 0 END,
            outages = outages + CASE WHEN $4 THEN 0 ELSE 1 END,
            fails = fails + 1,
            last_error = $3,
            state = CASE WHEN $4 AND errors + 1 >= $5 THEN 'failed' ELSE state END,
            retry_at = CASE WHEN $4 AND errors + 1 >= $5 THEN $7 + make_interval(secs => $6)
                            ELSE $7 + make_interval(secs => least(60 * power(2, least(fails, 10)), 1800)) END,
            done_at = CASE WHEN $4 AND errors + 1 >= $5 THEN $7 ELSE done_at END,
            started_at = coalesce(started_at, $7)
         WHERE mint = $1 AND kind = $2 RETURNING state",
    )
    .bind(mint)
    .bind(kind)
    .bind(error)
    .bind(counts)
    .bind(give_up)
    .bind(cooldown_s as f64)
    .bind(now)
    .fetch_one(pg)
    .await?)
}

/// What the tape has done: windows by state (finished in `since`..), the
/// backlog, credits and swaps.
#[derive(Clone, Debug, Default, PartialEq, Serialize, sqlx::FromRow)]
pub struct Counts {
    pub done: i64,
    pub skipped: i64,
    pub failed: i64,
    pub swaps: i64,
    pub credits: i64,
    /// Unread windows ready now, and waiting for their window to end.
    pub ready: i64,
    pub waiting: i64,
}

pub async fn counts(
    pg: &PgPool,
    since: DateTime<Utc>,
    now: DateTime<Utc>,
    ready_s: i64,
) -> anyhow::Result<Counts> {
    Ok(sqlx::query_as(
        "SELECT count(*) FILTER (WHERE state = 'done' AND done_at >= $1) AS done,
                count(*) FILTER (WHERE state = 'skipped' AND done_at >= $1) AS skipped,
                count(*) FILTER (WHERE state = 'failed' AND done_at >= $1) AS failed,
                coalesce(sum(swaps) FILTER (WHERE done_at >= $1 OR state = 'reading'), 0)::int8 AS swaps,
                0::int8 AS credits,
                count(*) FILTER (WHERE state IN ('pending', 'reading') AND to_at + make_interval(secs => $3) <= $2) AS ready,
                count(*) FILTER (WHERE state IN ('pending', 'reading') AND to_at + make_interval(secs => $3) > $2) AS waiting
         FROM community_wallet_windows
         WHERE done_at >= $1 OR state IN ('pending', 'reading')",
    )
    .bind(since)
    .bind(now)
    .bind(ready_s as f64)
    .fetch_one(pg)
    .await?)
}

/// A coin's windows: what is known of its swaps (only `complete` windows
/// are; a coin with none is missing, not quiet).
#[derive(Clone, Debug, PartialEq, Serialize, sqlx::FromRow)]
pub struct Coverage {
    pub mint: String,
    pub kind: String,
    pub state: String,
    pub from_at: DateTime<Utc>,
    pub to_at: DateTime<Utc>,
    pub swaps: i32,
    pub transactions: i32,
    pub unread: i32,
    pub dropped: i32,
    /// Read to its end with every transaction read: the only coverage that
    /// counts as complete.
    pub complete: bool,
}

pub async fn coverage(pg: &PgPool, mints: &[String]) -> anyhow::Result<Vec<Coverage>> {
    Ok(sqlx::query_as(
        "SELECT mint, kind, state, from_at, to_at, swaps, transactions, unread, dropped, complete
         FROM community_wallet_windows WHERE mint = ANY($1) ORDER BY mint, kind",
    )
    .bind(mints)
    .fetch_all(pg)
    .await?)
}

/// The evidence of windows that ended before `before` (the caller passes a
/// time past the tape's retention, so every row citing it, whose block time
/// is inside its window, is gone): the hashes, cleared from the windows
/// (marked pruned) and their evidence rows deleted. The caller removes the
/// files.
pub async fn prune(
    pg: &PgPool,
    before: DateTime<Utc>,
    now: DateTime<Utc>,
) -> anyhow::Result<Vec<Vec<u8>>> {
    let mut tx = pg.begin().await?;
    let hashes: Vec<Vec<u8>> = sqlx::query_scalar(
        "SELECT DISTINCT unnest(evidence) FROM community_wallet_windows
         WHERE to_at < $1 AND pruned_at IS NULL",
    )
    .bind(before)
    .fetch_all(&mut *tx)
    .await?;
    sqlx::query("DELETE FROM evidence WHERE hash = ANY($1)")
        .bind(&hashes)
        .execute(&mut *tx)
        .await?;
    sqlx::query(
        "UPDATE community_wallet_windows SET evidence = '{}', pruned_at = $2
         WHERE to_at < $1 AND pruned_at IS NULL",
    )
    .bind(before)
    .bind(now)
    .execute(&mut *tx)
    .await?;
    tx.commit().await?;
    Ok(hashes)
}

/// UTC days with swaps on the tape, before `before`, not sealed yet (from
/// the windows: a window's swaps lie inside it).
pub async fn unsealed_days(
    pg: &PgPool,
    before: chrono::NaiveDate,
) -> anyhow::Result<Vec<chrono::NaiveDate>> {
    Ok(sqlx::query_scalar(
        "SELECT DISTINCT d FROM (
             SELECT (from_at AT TIME ZONE 'UTC')::date AS d FROM community_wallet_windows WHERE swaps > 0
             UNION
             SELECT ((to_at - interval '1 second') AT TIME ZONE 'UTC')::date FROM community_wallet_windows WHERE swaps > 0
         ) days
         WHERE d < $1 AND NOT EXISTS (SELECT 1 FROM community_wallet_day_seals s WHERE s.day = d)
         ORDER BY d",
    )
    .bind(before)
    .fetch_all(pg)
    .await?)
}

/// A day's figures per wallet and coin, computed from its swaps exactly as
/// `community_wallet_coin_days` does (JSON, sums exact), how many swaps,
/// and the answers (evidence hashes) those swaps came from.
pub async fn day_figures(
    pg: &PgPool,
    day: chrono::NaiveDate,
) -> anyhow::Result<(serde_json::Value, i64, Vec<Vec<u8>>)> {
    let from = day
        .and_hms_opt(0, 0, 0)
        .map(|d| d.and_utc())
        .ok_or_else(|| anyhow::anyhow!("a day without a midnight"))?;
    let to = from + chrono::Duration::days(1);
    let (figures, swaps): (serde_json::Value, i64) = sqlx::query_as(
        "SELECT coalesce(jsonb_agg(f ORDER BY f.wallet, f.mint), '[]'::jsonb), coalesce(sum(f.buys + f.sells), 0)::int8
         FROM (SELECT wallet, mint,
                      count(*) FILTER (WHERE buy) AS buys,
                      count(*) FILTER (WHERE NOT buy) AS sells,
                      coalesce(sum(wallet_sol_raw) FILTER (WHERE buy), 0) AS sol_in_raw,
                      coalesce(sum(wallet_sol_raw) FILTER (WHERE NOT buy), 0) AS sol_out_raw,
                      coalesce(sum(token_raw) FILTER (WHERE buy), 0) AS token_in_raw,
                      coalesce(sum(token_raw) FILTER (WHERE NOT buy), 0) AS token_out_raw,
                      min(slot) FILTER (WHERE buy) AS first_buy_slot,
                      max(slot) FILTER (WHERE NOT buy) AS last_sell_slot,
                      min(at) AS first_at, max(at) AS last_at
               FROM community_wallet_swaps WHERE at >= $1 AND at < $2
               GROUP BY wallet, mint) f",
    )
    .bind(from)
    .bind(to)
    .fetch_one(pg)
    .await?;
    let cited: Vec<Vec<u8>> = sqlx::query_scalar(
        "SELECT DISTINCT evidence FROM community_wallet_swaps WHERE at >= $1 AND at < $2 ORDER BY evidence",
    )
    .bind(from)
    .bind(to)
    .fetch_all(pg)
    .await?;
    Ok((figures, swaps, cited))
}

pub async fn seal(
    pg: &PgPool,
    day: chrono::NaiveDate,
    rows: i32,
    swaps: i64,
    evidence: &[u8],
    now: DateTime<Utc>,
) -> anyhow::Result<()> {
    sqlx::query(
        "INSERT INTO community_wallet_day_seals (day, rows, swaps, evidence, sealed_at)
         VALUES ($1, $2, $3, $4, $5) ON CONFLICT (day) DO NOTHING",
    )
    .bind(day)
    .bind(rows)
    .bind(swaps)
    .bind(evidence)
    .bind(now)
    .execute(pg)
    .await?;
    Ok(())
}

/// A sealed day: its figures' evidence.
pub async fn seal_of(
    pg: &PgPool,
    day: chrono::NaiveDate,
) -> anyhow::Result<Option<(i32, i64, Vec<u8>)>> {
    Ok(sqlx::query_as(
        "SELECT rows, swaps, evidence FROM community_wallet_day_seals WHERE day = $1",
    )
    .bind(day)
    .fetch_optional(pg)
    .await?)
}

// ---- coins someone asked for (migration 9048) ----

/// A report asked for.
pub struct NewRequest<'a> {
    pub mint: &'a str,
    /// The asking wallet, or `owner`.
    pub who: &'a str,
    /// New coins this asker may still ask for in a UTC day (`None`: no
    /// limit).
    pub per_day: Option<i64>,
    /// The windows the coin gets (one already there is left).
    pub windows: &'a [NewWindow],
    /// Given-up windows come back when their graduate is at least this
    /// young.
    pub since: DateTime<Utc>,
    pub now: DateTime<Utc>,
}

/// What became of a request.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Requested {
    /// Recorded (it counts for the asker's day).
    New,
    /// Already asked for today, or asked for before and still being read:
    /// nothing counted.
    Again,
    /// The asker's day is used.
    Limit,
}

/// Records a request, in one transaction (one at a time, so a wallet's
/// day can't be passed by asking twice at once): plans the coin's windows,
/// and brings back its given-up ones from their start (their partial counts
/// go; rows read again are kept once).
pub async fn request(pg: &PgPool, r: &NewRequest<'_>) -> anyhow::Result<Requested> {
    let mut tx = pg.begin().await?;
    sqlx::query("SELECT pg_advisory_xact_lock(hashtext('community_wallet_requests'))")
        .execute(&mut *tx)
        .await?;
    let day = r.now.date_naive();
    let again: bool = sqlx::query_scalar(
        "SELECT EXISTS (SELECT 1 FROM community_wallet_requests q WHERE q.mint = $1 AND
             (q.day = $2 OR EXISTS (SELECT 1 FROM community_wallet_windows w
                                    WHERE w.mint = $1 AND w.state IN ('pending', 'reading'))))",
    )
    .bind(r.mint)
    .bind(day)
    .fetch_one(&mut *tx)
    .await?;
    if again {
        return Ok(Requested::Again);
    }
    if let Some(most) = r.per_day {
        let used: i64 = sqlx::query_scalar(
            "SELECT count(*) FROM community_wallet_requests WHERE day = $1 AND wallet = $2",
        )
        .bind(day)
        .bind(r.who)
        .fetch_one(&mut *tx)
        .await?;
        if used >= most {
            return Ok(Requested::Limit);
        }
    }
    sqlx::query(
        "INSERT INTO community_wallet_requests (mint, day, wallet, requested_at) VALUES ($1, $2, $3, $4)",
    )
    .bind(r.mint)
    .bind(day)
    .bind(r.who)
    .bind(r.now)
    .execute(&mut *tx)
    .await?;
    sqlx::query(
        "UPDATE community_wallet_windows SET state = 'pending', cursor = NULL, transactions = 0, swaps = 0,
             unread = 0, dropped = 0, errors = 0, fails = 0, retry_at = NULL, last_error = NULL, done_at = NULL
         WHERE mint = $1 AND state IN ('skipped', 'failed') AND graduated_at >= $2",
    )
    .bind(r.mint)
    .bind(r.since)
    .execute(&mut *tx)
    .await?;
    insert_windows(&mut tx, r.windows, r.now).await?;
    tx.commit().await?;
    Ok(Requested::New)
}

/// New coins `who` asked for on `day`.
pub async fn requests_of(pg: &PgPool, who: &str, day: chrono::NaiveDate) -> anyhow::Result<i64> {
    Ok(sqlx::query_scalar(
        "SELECT count(*) FROM community_wallet_requests WHERE day = $1 AND wallet = $2",
    )
    .bind(day)
    .bind(who)
    .fetch_one(pg)
    .await?)
}

/// Whether anyone asked for a coin on `day`.
pub async fn asked_today(pg: &PgPool, mint: &str, day: chrono::NaiveDate) -> anyhow::Result<bool> {
    Ok(sqlx::query_scalar(
        "SELECT EXISTS (SELECT 1 FROM community_wallet_requests WHERE mint = $1 AND day = $2)",
    )
    .bind(mint)
    .bind(day)
    .fetch_one(pg)
    .await?)
}

/// When a coin was first asked for (since `since`).
pub async fn asked_at(
    pg: &PgPool,
    mint: &str,
    since: DateTime<Utc>,
) -> anyhow::Result<Option<DateTime<Utc>>> {
    Ok(sqlx::query_scalar(
        "SELECT min(requested_at) FROM community_wallet_requests WHERE mint = $1 AND requested_at >= $2",
    )
    .bind(mint)
    .bind(since)
    .fetch_one(pg)
    .await?)
}

/// Asked-for coins with a window ready to read that come before the coin
/// `mint` asked for at `at`, in [`next`]'s order.
pub async fn requests_ahead(
    pg: &PgPool,
    mint: &str,
    at: DateTime<Utc>,
    now: DateTime<Utc>,
    ready_s: i64,
    since: DateTime<Utc>,
) -> anyhow::Result<i64> {
    Ok(sqlx::query_scalar(
        "SELECT count(*) FROM (
             SELECT mint, min(requested_at) AS asked_at FROM community_wallet_requests
             WHERE requested_at >= $5 GROUP BY mint) r
         WHERE (r.asked_at, r.mint) < ($2, $1)
           AND EXISTS (SELECT 1 FROM community_wallet_windows w
                       WHERE w.mint = r.mint AND w.state IN ('pending', 'reading') AND w.graduated_at >= $5
                         AND w.to_at + make_interval(secs => $4) <= $3)",
    )
    .bind(mint)
    .bind(at)
    .bind(now)
    .bind(ready_s as f64)
    .bind(since)
    .fetch_one(pg)
    .await?)
}

/// Whether a coin asked for since `since` has its windows read and isn't
/// on the tape of the latest run whose coins are stored: what a run
/// started early is for.
pub async fn requests_wait_for_run(pg: &PgPool, since: DateTime<Utc>) -> anyhow::Result<bool> {
    Ok(sqlx::query_scalar(
        "SELECT EXISTS (
             SELECT 1 FROM community_wallet_requests r
             WHERE r.requested_at >= $1
               AND EXISTS (SELECT 1 FROM community_wallet_windows w
                           WHERE w.mint = r.mint AND w.kind = 'pool_first' AND w.complete)
               AND NOT EXISTS (SELECT 1 FROM community_wallet_windows w
                               WHERE w.mint = r.mint AND w.state IN ('pending', 'reading'))
               AND NOT EXISTS (SELECT 1 FROM community_forensics_run_coins c
                               WHERE c.run_id = (SELECT max(run_id) FROM community_forensics_run_coins)
                                 AND c.mint = r.mint))",
    )
    .bind(since)
    .fetch_one(pg)
    .await?)
}

/// Forgets requests made before `before`.
pub async fn prune_requests(pg: &PgPool, before: chrono::NaiveDate) -> anyhow::Result<u64> {
    Ok(
        sqlx::query("DELETE FROM community_wallet_requests WHERE day < $1")
            .bind(before)
            .execute(pg)
            .await?
            .rows_affected(),
    )
}

/// Takes `n` credits of a day's allowance `kind` for an automatic read:
/// everything read automatically stays within `daily - reserve` (what the
/// requested reads, counted apart as `requested_kind`, used doesn't count
/// against it), and the whole within `daily`. The total now, or `None` when
/// it doesn't fit (nothing taken).
pub async fn spend_automatic(
    pg: &PgPool,
    day: chrono::NaiveDate,
    (kind, requested_kind): (&str, &str),
    n: i64,
    daily: i64,
    reserve: i64,
) -> anyhow::Result<Option<i64>> {
    sqlx::query(
        "INSERT INTO community_outside_reads (day, kind, n) VALUES ($1, $2, 0) ON CONFLICT DO NOTHING",
    )
    .bind(day)
    .bind(kind)
    .execute(pg)
    .await?;
    Ok(sqlx::query_scalar(
        "UPDATE community_outside_reads SET n = n + $4
         WHERE day = $1 AND kind = $2
           AND n + $4 <= least($5, greatest($5 - $6, 0) + coalesce(
                 (SELECT r.n FROM community_outside_reads r WHERE r.day = $1 AND r.kind = $3), 0))
         RETURNING n::int8",
    )
    .bind(day)
    .bind(kind)
    .bind(requested_kind)
    .bind(n as i32)
    .bind(daily)
    .bind(reserve)
    .fetch_optional(pg)
    .await?)
}

/// A window read to its end with transactions not read in full.
#[derive(Clone, Debug, PartialEq, sqlx::FromRow)]
pub struct Gap {
    pub mint: String,
    pub kind: String,
    pub unread: i32,
    pub evidence: Vec<Vec<u8>>,
}

/// The windows with gaps whose answers are still kept, the newest first.
pub async fn gaps(pg: &PgPool) -> anyhow::Result<Vec<Gap>> {
    Ok(sqlx::query_as(
        "SELECT mint, kind, unread, evidence FROM community_wallet_windows
         WHERE state = 'done' AND unread > 0 AND pruned_at IS NULL
         ORDER BY from_at DESC, mint, kind",
    )
    .fetch_all(pg)
    .await?)
}

/// `n` transactions of a window counted unread turned out read in full
/// (only while the window is as `g` found it).
pub async fn close_gap(pg: &PgPool, g: &Gap, n: i32) -> anyhow::Result<bool> {
    Ok(sqlx::query(
        "UPDATE community_wallet_windows SET unread = unread - $5, transactions = transactions + $5
         WHERE mint = $1 AND kind = $2 AND state = 'done' AND unread = $3 AND evidence = $4 AND $5 <= unread",
    )
    .bind(&g.mint)
    .bind(&g.kind)
    .bind(g.unread)
    .bind(&g.evidence)
    .bind(n)
    .execute(pg)
    .await?
    .rows_affected()
        == 1)
}

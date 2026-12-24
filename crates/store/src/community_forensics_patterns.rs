//! Wallet Forensics' non-atomic co-movement (items 4–9, migration 9045;
//! docs/ownership-2.md §11): the targeted reads (longer windows for coins
//! with a candidate group or pair, trade histories for candidate wallets)
//! with their coverage, the swaps they found, what a run reads of them and
//! of the tape's amounts, and each run's pair rows. The methods are
//! `mb_service::community::forensics::patterns`.

use chrono::{DateTime, Utc};
use serde::Serialize;
use serde_json::Value;
use sqlx::PgPool;

use crate::community_forensics::Resolved;

/// How long `community_forensics_trades` keeps a swap: migration 9045's
/// retention policy (`add_retention_policy(..., INTERVAL '60 days')`). What
/// the database says wins ([`trades_retention`]); this is its fallback, and
/// a test keeps the two the same.
pub const TRADES_RETENTION_DAYS: i64 = 60;

/// The trades' retention as the database's policy has it (seconds), else
/// [`TRADES_RETENTION_DAYS`]. Coverage older than now minus this is gone
/// with its swaps: a read never claims it (review F1).
pub async fn trades_retention(pg: &PgPool) -> anyhow::Result<chrono::Duration> {
    let s: Option<f64> = sqlx::query_scalar(
        "SELECT EXTRACT(EPOCH FROM (config->>'drop_after')::interval)::float8
         FROM timescaledb_information.jobs
         WHERE proc_name = 'policy_retention' AND hypertable_name = 'community_forensics_trades'
         LIMIT 1",
    )
    .fetch_optional(pg)
    .await?
    .flatten();
    Ok(s.filter(|x| *x > 0.0)
        .map(|x| chrono::Duration::seconds(x as i64))
        .unwrap_or_else(|| chrono::Duration::days(TRADES_RETENTION_DAYS)))
}

/// The read kinds.
pub const WINDOW: &str = "window";
pub const HISTORY: &str = "history";
pub const HISTORY_NEWEST: &str = "history_newest";

/// A read as stored.
#[derive(Clone, Debug, PartialEq, Serialize, sqlx::FromRow)]
pub struct Read {
    pub id: i64,
    pub kind: String,
    pub subject: String,
    pub address: String,
    pub programs: Vec<String>,
    pub mint: Option<String>,
    pub from_at: DateTime<Utc>,
    pub to_at: DateTime<Utc>,
    pub state: String,
    pub rank: f64,
    pub reason: Value,
    pub run_id: Option<i64>,
    pub cursor: Option<String>,
    pub requests: i32,
    pub transactions: i32,
    pub swaps: i32,
    pub unread: i32,
    pub dropped: i32,
    pub credits: i32,
    pub scanned: i32,
    pub errors: i32,
    pub outages: i32,
    pub fails: i32,
    pub retry_at: Option<DateTime<Utc>>,
    pub last_error: Option<String>,
    pub covered_from: Option<DateTime<Utc>>,
    pub covered_to: Option<DateTime<Utc>>,
    pub planned_at: DateTime<Utc>,
    pub started_at: Option<DateTime<Utc>>,
    pub done_at: Option<DateTime<Utc>>,
    pub complete: bool,
}

const READ_COLS: &str = "id, kind, subject, address, programs, mint, from_at, to_at, state, rank, reason, run_id,
     cursor, requests, transactions, swaps, unread, dropped, credits, scanned, errors, outages, fails, retry_at,
     last_error, covered_from, covered_to, planned_at, started_at, done_at, complete";

/// A read to plan.
#[derive(Clone, Debug, PartialEq)]
pub struct NewRead {
    pub kind: &'static str,
    pub subject: String,
    pub address: String,
    pub programs: Vec<String>,
    pub mint: Option<String>,
    pub from_at: DateTime<Utc>,
    pub to_at: DateTime<Utc>,
    pub rank: f64,
    pub reason: Value,
    pub run_id: Option<i64>,
}

/// Plans reads. One already planned (same kind, subject and start) that is
/// still wanted and not read yet takes the higher rank, the newer reason
/// and the new plan time (so it doesn't go stale while runs keep asking for
/// it): a `pending` one stays pending, a `failed` one keeps its back-off
/// (`retry_at`), a `skipped` one is pending again (review F6); one done,
/// partial or being read keeps its place. How many are new.
pub async fn plan(pg: &PgPool, rs: &[NewRead], now: DateTime<Utc>) -> anyhow::Result<u64> {
    let mut n = 0;
    for r in rs {
        let fresh: Option<bool> = sqlx::query_scalar(
            "INSERT INTO community_forensics_reads (kind, subject, address, programs, mint, from_at, to_at, rank,
                 reason, run_id, planned_at)
             VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11)
             ON CONFLICT (kind, subject, from_at) DO UPDATE SET
                 rank = greatest(community_forensics_reads.rank, EXCLUDED.rank),
                 reason = EXCLUDED.reason, run_id = EXCLUDED.run_id,
                 planned_at = EXCLUDED.planned_at,
                 state = CASE WHEN community_forensics_reads.state = 'skipped' THEN 'pending'
                              ELSE community_forensics_reads.state END,
                 done_at = CASE WHEN community_forensics_reads.state = 'skipped' THEN NULL
                                ELSE community_forensics_reads.done_at END
             WHERE community_forensics_reads.state IN ('pending', 'failed', 'skipped')
             RETURNING (xmax = 0)",
        )
        .bind(r.kind)
        .bind(&r.subject)
        .bind(&r.address)
        .bind(&r.programs)
        .bind(&r.mint)
        .bind(r.from_at)
        .bind(r.to_at)
        .bind(r.rank)
        .bind(&r.reason)
        .bind(r.run_id)
        .bind(now)
        .fetch_optional(pg)
        .await?;
        n += u64::from(fresh == Some(true));
    }
    Ok(n)
}

/// A subject's latest read of a kind.
#[derive(Clone, Debug, PartialEq, sqlx::FromRow)]
pub struct Latest {
    pub subject: String,
    pub from_at: DateTime<Utc>,
    pub to_at: DateTime<Utc>,
    pub state: String,
    /// The end of its latest `done` or `partial` read of the kind, if any.
    pub finished_to: Option<DateTime<Utc>>,
}

/// The latest read of each subject of a kind (the latest end first), with
/// where its latest finished one ended.
pub async fn latest(pg: &PgPool, kind: &str, subjects: &[String]) -> anyhow::Result<Vec<Latest>> {
    Ok(sqlx::query_as(
        "SELECT DISTINCT ON (r.subject) r.subject, r.from_at, r.to_at, r.state,
                (SELECT max(f.to_at) FROM community_forensics_reads f
                 WHERE f.kind = r.kind AND f.subject = r.subject AND f.state IN ('done', 'partial'))
                    AS finished_to
         FROM community_forensics_reads r
         WHERE r.kind = $1 AND r.subject = ANY($2) ORDER BY r.subject, r.to_at DESC, r.id DESC",
    )
    .bind(kind)
    .bind(subjects)
    .fetch_all(pg)
    .await?)
}

/// The next read: one part read first, then the highest rank, the oldest
/// plan; not backing off; a `failed` one once its cool-down is over; only
/// reads whose end is `ready_s` past (finalized and indexed), so one not
/// ready yet never holds up those that are (review F4, F7).
pub async fn next(pg: &PgPool, now: DateTime<Utc>, ready_s: i64) -> anyhow::Result<Option<Read>> {
    Ok(sqlx::query_as(sqlx::AssertSqlSafe(format!(
        "SELECT {READ_COLS} FROM community_forensics_reads
         WHERE (state IN ('pending', 'reading') OR (state = 'failed' AND retry_at IS NOT NULL))
           AND (retry_at IS NULL OR retry_at <= $1)
           AND to_at + make_interval(secs => $2) <= $1
         ORDER BY (state = 'reading') DESC, rank DESC, planned_at, id
         LIMIT 1"
    )))
    .bind(now)
    .bind(ready_s as f64)
    .fetch_optional(pg)
    .await?)
}

pub async fn read(pg: &PgPool, id: i64) -> anyhow::Result<Option<Read>> {
    Ok(sqlx::query_as(sqlx::AssertSqlSafe(format!(
        "SELECT {READ_COLS} FROM community_forensics_reads WHERE id = $1"
    )))
    .bind(id)
    .fetch_optional(pg)
    .await?)
}

/// One swap found.
#[derive(Clone, Debug, PartialEq)]
pub struct TradeRow {
    pub at: DateTime<Utc>,
    pub slot: i64,
    pub signature: String,
    pub ix: i16,
    pub venue: &'static str,
    pub mint: Option<String>,
    pub pool: Option<String>,
    pub wallet: String,
    pub buy: bool,
    pub token_raw: i64,
    pub sol_raw: i64,
    pub wallet_sol_raw: i64,
    pub pool_sol_raw: i64,
    pub pool_token_raw: i64,
    pub ix_name: Option<String>,
    pub fee_payer: String,
}

/// What one answer gives a read.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Page {
    pub trades: Vec<TradeRow>,
    pub transactions: i32,
    pub unread: i32,
    pub dropped: i32,
    pub scanned: i32,
    pub credits: i32,
    /// The answer's evidence hash.
    pub evidence: Vec<u8>,
    /// The cursor to resume from (`None` once finished).
    pub cursor: Option<String>,
    /// `done`, `reading` or `partial` after this page.
    pub state: &'static str,
    /// What is read so far (block times).
    pub covered_from: Option<DateTime<Utc>>,
    pub covered_to: Option<DateTime<Utc>>,
}

/// Stores one answer's swaps and moves the read on, in one transaction.
pub async fn save_page(
    pg: &PgPool,
    read: &Read,
    source: &str,
    p: &Page,
    now: DateTime<Utc>,
) -> anyhow::Result<()> {
    let mut tx = pg.begin().await?;
    if !p.trades.is_empty() {
        let t = &p.trades;
        let col = |f: &dyn Fn(&TradeRow) -> String| t.iter().map(f).collect::<Vec<_>>();
        sqlx::query(
            "INSERT INTO community_forensics_trades (at, slot, signature, ix, venue, mint, pool, wallet, buy,
                 token_raw, sol_raw, wallet_sol_raw, pool_sol_raw, pool_token_raw, ix_name, fee_payer, source,
                 read_id, evidence)
             SELECT at, slot, signature, ix, venue, mint, pool, wallet, buy, token_raw, sol_raw, wallet_sol_raw,
                    pool_sol, pool_token, ix_name, fee_payer, $17, $18, $19
             FROM UNNEST($1::timestamptz[], $2::int8[], $3::text[], $4::int2[], $5::text[], $6::text[],
                         $7::text[], $8::text[], $9::bool[], $10::int8[], $11::int8[], $12::int8[], $13::int8[],
                         $14::int8[], $15::text[], $16::text[])
                  AS t(at, slot, signature, ix, venue, mint, pool, wallet, buy, token_raw, sol_raw,
                       wallet_sol_raw, pool_sol, pool_token, ix_name, fee_payer)
             ON CONFLICT DO NOTHING",
        )
        .bind(t.iter().map(|r| r.at).collect::<Vec<_>>())
        .bind(t.iter().map(|r| r.slot).collect::<Vec<_>>())
        .bind(col(&|r| r.signature.clone()))
        .bind(t.iter().map(|r| r.ix).collect::<Vec<_>>())
        .bind(col(&|r| r.venue.to_string()))
        .bind(t.iter().map(|r| r.mint.clone()).collect::<Vec<_>>())
        .bind(t.iter().map(|r| r.pool.clone()).collect::<Vec<_>>())
        .bind(col(&|r| r.wallet.clone()))
        .bind(t.iter().map(|r| r.buy).collect::<Vec<_>>())
        .bind(t.iter().map(|r| r.token_raw).collect::<Vec<_>>())
        .bind(t.iter().map(|r| r.sol_raw).collect::<Vec<_>>())
        .bind(t.iter().map(|r| r.wallet_sol_raw).collect::<Vec<_>>())
        .bind(t.iter().map(|r| r.pool_sol_raw).collect::<Vec<_>>())
        .bind(t.iter().map(|r| r.pool_token_raw).collect::<Vec<_>>())
        .bind(t.iter().map(|r| r.ix_name.clone()).collect::<Vec<_>>())
        .bind(col(&|r| r.fee_payer.clone()))
        .bind(source)
        .bind(read.id)
        .bind(&p.evidence)
        .execute(&mut *tx)
        .await?;
    }
    sqlx::query(
        "UPDATE community_forensics_reads SET
            state = $2,
            cursor = $3,
            requests = requests + 1,
            transactions = transactions + $4,
            swaps = swaps + $5,
            unread = unread + $6,
            dropped = dropped + $7,
            scanned = scanned + $8,
            credits = credits + $9,
            evidence = array_append(evidence, $10),
            covered_from = $11,
            covered_to = $12,
            started_at = coalesce(started_at, $13),
            done_at = CASE WHEN $2 IN ('done', 'partial') THEN $13 END,
            fails = 0,
            retry_at = NULL,
            last_error = NULL
         WHERE id = $1",
    )
    .bind(read.id)
    .bind(p.state)
    .bind(&p.cursor)
    .bind(p.transactions)
    .bind(p.trades.len() as i32)
    .bind(p.unread)
    .bind(p.dropped)
    .bind(p.scanned)
    .bind(p.credits)
    .bind(&p.evidence)
    .bind(p.covered_from)
    .bind(p.covered_to)
    .bind(now)
    .execute(&mut *tx)
    .await?;
    tx.commit().await?;
    Ok(())
}

/// A failed read: counted when it was about the read (refused,
/// unreadable, not stored), `give_up` of those make it `failed` until
/// `cooldown_s` pass; an outage is only noted. It backs off either way
/// (60 s, doubling, at most 30 minutes). Its state after.
pub async fn failed(
    pg: &PgPool,
    id: i64,
    error: &str,
    counts: bool,
    give_up: i32,
    cooldown_s: i64,
    now: DateTime<Utc>,
) -> anyhow::Result<String> {
    Ok(sqlx::query_scalar(
        "UPDATE community_forensics_reads SET
            errors = errors + CASE WHEN $3 THEN 1 ELSE 0 END,
            outages = outages + CASE WHEN $3 THEN 0 ELSE 1 END,
            fails = fails + 1,
            last_error = $2,
            state = CASE WHEN $3 AND errors + 1 >= $4 THEN 'failed' ELSE state END,
            retry_at = CASE WHEN $3 AND errors + 1 >= $4 THEN $6 + make_interval(secs => $5)
                            ELSE $6 + make_interval(secs => least(60 * power(2, least(fails, 10)), 1800)) END,
            done_at = CASE WHEN $3 AND errors + 1 >= $4 THEN $6 ELSE done_at END,
            started_at = coalesce(started_at, $6)
         WHERE id = $1 RETURNING state",
    )
    .bind(id)
    .bind(error)
    .bind(counts)
    .bind(give_up)
    .bind(cooldown_s as f64)
    .bind(now)
    .fetch_one(pg)
    .await?)
}

/// Gives up reads still waiting that were planned before `before`
/// (their subjects no longer candidates for that long): `skipped`. How
/// many.
pub async fn skip_stale(
    pg: &PgPool,
    before: DateTime<Utc>,
    now: DateTime<Utc>,
) -> anyhow::Result<u64> {
    Ok(sqlx::query(
        "UPDATE community_forensics_reads SET state = 'skipped', done_at = $2, retry_at = NULL
         WHERE state IN ('pending', 'failed') AND planned_at < $1",
    )
    .bind(before)
    .bind(now)
    .execute(pg)
    .await?
    .rows_affected())
}

/// A coin's complete pool window on the tape (where a longer window
/// starts).
#[derive(Clone, Debug, PartialEq, sqlx::FromRow)]
pub struct PoolWindow {
    pub mint: String,
    pub pool: String,
    pub graduated_at: DateTime<Utc>,
    pub to_at: DateTime<Utc>,
}

pub async fn pool_windows(pg: &PgPool, mints: &[String]) -> anyhow::Result<Vec<PoolWindow>> {
    Ok(sqlx::query_as(
        "SELECT mint, pool, graduated_at, to_at FROM community_wallet_windows
         WHERE mint = ANY($1) AND kind = 'pool_first' AND complete",
    )
    .bind(mints)
    .fetch_all(pg)
    .await?)
}

/// The coins of PumpSwap pools the brain knows (its graduates).
pub async fn pool_mints(pg: &PgPool, pools: &[String]) -> anyhow::Result<Vec<(String, String)>> {
    Ok(
        sqlx::query_as("SELECT pool, mint FROM community_graduations WHERE pool = ANY($1)")
            .bind(pools)
            .fetch_all(pg)
            .await?,
    )
}

// ---- what a run reads ----

/// A swap with what the patterns need (amounts, the pool's reserves).
#[derive(Clone, Debug, PartialEq, sqlx::FromRow)]
pub struct SwapFull {
    pub at: DateTime<Utc>,
    pub slot: i64,
    pub mint: String,
    pub wallet: String,
    pub buy: bool,
    pub token_raw: i64,
    pub sol_raw: i64,
    pub wallet_sol_raw: i64,
    pub pool_sol_raw: i64,
    pub pool_token_raw: i64,
    pub ix_name: Option<String>,
    pub signature: String,
    pub ix: i16,
    pub fee_payer: String,
    /// From a longer window (a targeted read), not the tape's own.
    pub extended: bool,
}

/// The tape's swaps of `mints` inside their complete windows, and the
/// longer windows' swaps inside a complete window read of their coin (any
/// one: a swap first stored by a read that later failed counts once a
/// complete read covers it, review F14), between block times `lo..hi`.
pub async fn swaps_full_of(
    pg: &PgPool,
    mints: &[String],
    lo: DateTime<Utc>,
    hi: DateTime<Utc>,
) -> anyhow::Result<Vec<SwapFull>> {
    Ok(sqlx::query_as(
        "SELECT s.at, s.slot, s.mint, s.wallet, s.buy, s.token_raw, s.sol_raw, s.wallet_sol_raw,
                s.pool_sol_raw, s.pool_token_raw, s.ix_name, s.signature, s.ix, s.fee_payer,
                false AS extended
         FROM community_wallet_swaps s
         JOIN community_wallet_windows w ON w.mint = s.mint AND w.kind = s.window_kind
         WHERE s.mint = ANY($1) AND s.at >= $2 AND s.at < $3
           AND w.complete AND s.at >= w.from_at AND s.at < w.to_at
         UNION ALL
         SELECT t.at, t.slot, t.mint, t.wallet, t.buy, t.token_raw, t.sol_raw, t.wallet_sol_raw,
                t.pool_sol_raw, t.pool_token_raw, t.ix_name, t.signature, t.ix, t.fee_payer,
                true AS extended
         FROM community_forensics_trades t
         WHERE t.source = 'window' AND t.mint = ANY($1) AND t.at >= $2 AND t.at < $3
           AND EXISTS (SELECT 1 FROM community_forensics_reads r
                       WHERE r.kind = 'window' AND r.subject = t.mint AND r.complete
                         AND t.at >= r.from_at AND t.at < r.to_at)",
    )
    .bind(mints)
    .bind(lo)
    .bind(hi)
    .fetch_all(pg)
    .await?)
}

/// A coin's coverage: its complete windows' (and longer windows') spans.
#[derive(Clone, Debug, PartialEq, sqlx::FromRow)]
pub struct Span {
    pub mint: String,
    pub from_at: DateTime<Utc>,
    pub to_at: DateTime<Utc>,
    pub extended: bool,
}

pub async fn spans_of(pg: &PgPool, mints: &[String]) -> anyhow::Result<Vec<Span>> {
    Ok(sqlx::query_as(
        "SELECT mint, from_at, to_at, false AS extended FROM community_wallet_windows
         WHERE mint = ANY($1) AND complete
         UNION ALL
         SELECT subject AS mint, from_at, to_at, true AS extended FROM community_forensics_reads
         WHERE kind = 'window' AND subject = ANY($1) AND complete",
    )
    .bind(mints)
    .fetch_all(pg)
    .await?)
}

/// A history read's coverage.
#[derive(Clone, Debug, PartialEq, sqlx::FromRow)]
pub struct HistorySpan {
    pub wallet: String,
    pub from_at: DateTime<Utc>,
    pub to_at: DateTime<Utc>,
    pub partial: bool,
    /// Its start was cut at the trades' retention horizon: what it read
    /// before is gone, so its first activity there is unknown.
    pub clipped: bool,
    /// Its answers (evidence hashes).
    pub evidence: Vec<Vec<u8>>,
}

/// The history spans read for `wallets` (complete reads, and partial ones
/// for what they covered), clipped to `horizon` (now minus the trades'
/// retention, [`trades_retention`]): coverage whose swaps are gone isn't
/// coverage (review F1).
pub async fn history_spans(
    pg: &PgPool,
    wallets: &[String],
    horizon: DateTime<Utc>,
) -> anyhow::Result<Vec<HistorySpan>> {
    Ok(sqlx::query_as(
        "SELECT subject AS wallet, greatest(coalesce(covered_from, from_at), $2) AS from_at,
                coalesce(covered_to, to_at) AS to_at, state = 'partial' AS partial,
                coalesce(covered_from, from_at) < $2 AS clipped, evidence
         FROM community_forensics_reads
         WHERE kind IN ('history', 'history_newest') AND subject = ANY($1)
           AND (complete OR (state = 'partial' AND unread = 0))
           AND coalesce(covered_to, to_at) > greatest(coalesce(covered_from, from_at), $2)",
    )
    .bind(wallets)
    .bind(horizon)
    .fetch_all(pg)
    .await?)
}

/// A history's swap: when, its coin (the mint, else the pool), its
/// transaction and the answer it was read from.
#[derive(Clone, Debug, PartialEq, sqlx::FromRow)]
pub struct HistoryTrade {
    pub wallet: String,
    pub at: DateTime<Utc>,
    pub coin: String,
    pub signature: String,
    pub evidence: Vec<u8>,
}

/// The swaps of `wallets`' histories since `since` that a read that counts
/// covers (any one: the swap's own read may have failed after storing it,
/// and a later complete read found it again, review F14).
pub async fn history_trades(
    pg: &PgPool,
    wallets: &[String],
    since: DateTime<Utc>,
) -> anyhow::Result<Vec<HistoryTrade>> {
    Ok(sqlx::query_as(
        "SELECT t.wallet, t.at, coalesce(t.mint, t.pool, '') AS coin, t.signature, t.evidence
         FROM community_forensics_trades t
         WHERE t.source = 'history' AND t.wallet = ANY($1) AND t.at >= $2
           AND EXISTS (SELECT 1 FROM community_forensics_reads r
                       WHERE r.kind IN ('history', 'history_newest') AND r.subject = t.wallet
                         AND (r.complete OR (r.state = 'partial' AND r.unread = 0))
                         AND t.at >= coalesce(r.covered_from, r.from_at)
                         AND t.at < coalesce(r.covered_to, r.to_at))
         ORDER BY t.wallet, t.at",
    )
    .bind(wallets)
    .bind(since)
    .fetch_all(pg)
    .await?)
}

/// The longer windows' swaps links rest on, by (mint, wallet, slot, buy)
/// (`community_forensics::resolve` reads the tape's).
pub async fn resolve(
    pg: &PgPool,
    refs: &[(String, String, i64, bool)],
    lo: DateTime<Utc>,
    hi: DateTime<Utc>,
) -> anyhow::Result<Vec<Resolved>> {
    let mut out = vec![];
    for chunk in refs.chunks(5000) {
        let mints: Vec<&str> = chunk.iter().map(|r| r.0.as_str()).collect();
        let wallets: Vec<&str> = chunk.iter().map(|r| r.1.as_str()).collect();
        let slots: Vec<i64> = chunk.iter().map(|r| r.2).collect();
        let buys: Vec<bool> = chunk.iter().map(|r| r.3).collect();
        let rows: Vec<Resolved> = sqlx::query_as(
            "SELECT DISTINCT ON (t.mint, t.wallet, t.slot, t.buy)
                    t.mint, t.wallet, t.slot, t.buy, t.signature, t.evidence
             FROM community_forensics_trades t
             JOIN UNNEST($1::text[], $2::text[], $3::int8[], $4::bool[]) AS r(mint, wallet, slot, buy)
               ON t.mint = r.mint AND t.wallet = r.wallet AND t.slot = r.slot AND t.buy = r.buy
             WHERE t.source = 'window' AND t.at >= $5 AND t.at < $6
             ORDER BY t.mint, t.wallet, t.slot, t.buy, t.signature, t.ix",
        )
        .bind(&mints)
        .bind(&wallets)
        .bind(&slots)
        .bind(&buys)
        .bind(lo)
        .bind(hi)
        .fetch_all(pg)
        .await?;
        out.extend(rows);
    }
    Ok(out)
}

// ---- pair rows ----

/// One pair's row (item 9).
#[derive(Clone, Debug, PartialEq, Serialize, sqlx::FromRow)]
pub struct PairRow {
    pub a: String,
    pub b: String,
    pub score: i32,
    pub label: String,
    pub families: Vec<String>,
    pub features: Value,
}

pub async fn insert_pairs(pg: &PgPool, run_id: i64, rows: &[PairRow]) -> anyhow::Result<()> {
    for chunk in rows.chunks(2000) {
        sqlx::query(
            "INSERT INTO community_forensics_pattern_pairs (run_id, a, b, score, label, families, features)
             SELECT $1, a, b, score, label, string_to_array(families, ','), features
             FROM UNNEST($2::text[], $3::text[], $4::int4[], $5::text[], $6::text[], $7::jsonb[])
                  AS t(a, b, score, label, families, features)
             ON CONFLICT DO NOTHING",
        )
        .bind(run_id)
        .bind(chunk.iter().map(|r| r.a.clone()).collect::<Vec<_>>())
        .bind(chunk.iter().map(|r| r.b.clone()).collect::<Vec<_>>())
        .bind(chunk.iter().map(|r| r.score).collect::<Vec<_>>())
        .bind(chunk.iter().map(|r| r.label.clone()).collect::<Vec<_>>())
        .bind(
            chunk
                .iter()
                .map(|r| r.families.join(","))
                .collect::<Vec<_>>(),
        )
        .bind(chunk.iter().map(|r| r.features.clone()).collect::<Vec<_>>())
        .execute(pg)
        .await?;
    }
    Ok(())
}

/// A run's pair rows, the best scored first (a wallet's when `wallet`).
pub async fn pairs_of(
    pg: &PgPool,
    run_id: i64,
    wallet: Option<&str>,
    limit: i64,
) -> anyhow::Result<Vec<PairRow>> {
    Ok(sqlx::query_as(
        "SELECT a, b, score, label, families, features FROM community_forensics_pattern_pairs
         WHERE run_id = $1 AND ($2::text IS NULL OR a = $2 OR b = $2)
         ORDER BY score DESC, a, b LIMIT $3",
    )
    .bind(run_id)
    .bind(wallet)
    .bind(limit)
    .fetch_all(pg)
    .await?)
}

/// Removes the answers' evidence of reads that ended before `before` (no
/// swap they found is kept by then): their hashes.
pub async fn prune(
    pg: &PgPool,
    before: DateTime<Utc>,
    now: DateTime<Utc>,
) -> anyhow::Result<Vec<Vec<u8>>> {
    let mut tx = pg.begin().await?;
    let hashes: Vec<Vec<u8>> = sqlx::query_scalar(
        "SELECT DISTINCT unnest(evidence) FROM community_forensics_reads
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
        "UPDATE community_forensics_reads SET evidence = '{}', pruned_at = $2
         WHERE to_at < $1 AND pruned_at IS NULL",
    )
    .bind(before)
    .bind(now)
    .execute(&mut *tx)
    .await?;
    tx.commit().await?;
    Ok(hashes)
}

/// Marks a history read partial at its request cap (what it covered stays
/// as stored).
pub async fn stop_partial(pg: &PgPool, id: i64, now: DateTime<Utc>) -> anyhow::Result<()> {
    sqlx::query(
        "UPDATE community_forensics_reads SET state = 'partial', cursor = NULL, done_at = $2
         WHERE id = $1",
    )
    .bind(id)
    .bind(now)
    .execute(pg)
    .await?;
    Ok(())
}

// ---- status ----

/// The targeted reads at a glance: by kind and state (all time), credits
/// and swaps since `since`.
#[derive(Clone, Debug, Default, PartialEq, Serialize, sqlx::FromRow)]
pub struct Counts {
    pub kind: String,
    pub state: String,
    pub reads: i64,
    pub credits: i64,
    pub swaps: i64,
    pub scanned: i64,
}

pub async fn counts(pg: &PgPool) -> anyhow::Result<Vec<Counts>> {
    Ok(sqlx::query_as(
        "SELECT kind, state, count(*)::int8 AS reads, coalesce(sum(credits), 0)::int8 AS credits,
                coalesce(sum(swaps), 0)::int8 AS swaps, coalesce(sum(scanned), 0)::int8 AS scanned
         FROM community_forensics_reads GROUP BY kind, state ORDER BY kind, state",
    )
    .fetch_all(pg)
    .await?)
}

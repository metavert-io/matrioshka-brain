//! Wallet Forensics' methods, `ownership/2` (migration 9038;
//! docs/ownership-2.md): what a run reads from the tape (only `done`
//! windows), the chain checks (lookup tables' authorities, the relayer
//! rule), each run's links, groups and wallet classes, the validation
//! measurements, and what the pictures and the scanner read (a coin's
//! buyers and trades, the links among them, groups' early buys together). The analysis is `mb_service::community::forensics`.

use std::collections::{BTreeSet, HashMap};

use chrono::{DateTime, Utc};
use serde::Serialize;
use serde_json::Value;
use sqlx::PgPool;

// ---- what a run reads ----

/// A graduate with at least one `done` window.
#[derive(Clone, Debug, PartialEq, sqlx::FromRow)]
pub struct DoneCoin {
    pub mint: String,
    pub symbol: Option<String>,
    pub graduated_at: DateTime<Utc>,
    pub slot: i64,
    pub pool_done: bool,
    pub curve_done: bool,
    pub creator: Option<String>,
    /// Swaps in its `done` windows (what the reader counted).
    pub swaps: i64,
}

/// Graduates in `from..to` with a `done` window, newest first, at most
/// `max`, with their graduation slot (the launch anchor), the creator
/// their latest ownership map names and their `done` windows' swaps.
pub async fn done_coins(
    pg: &PgPool,
    from: DateTime<Utc>,
    to: DateTime<Utc>,
    max: i64,
) -> anyhow::Result<Vec<DoneCoin>> {
    Ok(sqlx::query_as(
        "SELECT w.mint, g.symbol, min(w.graduated_at) AS graduated_at, g.slot,
                bool_or(w.kind = 'pool_first' AND w.complete) AS pool_done,
                bool_or(w.kind = 'curve_last' AND w.complete) AS curve_done,
                (SELECT d.doc->'creator'->>'wallet' FROM community_ownership_docs d
                 WHERE d.mint = w.mint ORDER BY d.slot DESC, d.id DESC LIMIT 1) AS creator,
                coalesce(sum(w.swaps) FILTER (WHERE w.complete), 0)::int8 AS swaps
         FROM community_wallet_windows w JOIN community_graduations g ON g.pool = w.pool
         WHERE w.graduated_at >= $1 AND w.graduated_at < $2
         GROUP BY w.mint, g.symbol, g.slot
         HAVING bool_or(w.complete)
         ORDER BY min(w.graduated_at) DESC, w.mint LIMIT $3",
    )
    .bind(from)
    .bind(to)
    .bind(max)
    .fetch_all(pg)
    .await?)
}

/// Windows of graduates in `from..to` that are not `done` (missing
/// coverage).
pub async fn missing_windows(
    pg: &PgPool,
    from: DateTime<Utc>,
    to: DateTime<Utc>,
) -> anyhow::Result<i64> {
    Ok(sqlx::query_scalar(
        "SELECT count(*) FROM community_wallet_windows
         WHERE graduated_at >= $1 AND graduated_at < $2 AND NOT complete",
    )
    .bind(from)
    .bind(to)
    .fetch_one(pg)
    .await?)
}

/// A swap as a run reads it (no amounts, no evidence: the analysis needs
/// neither; the links' own transactions are read back afterwards).
#[derive(Clone, Debug, PartialEq, sqlx::FromRow)]
pub struct SwapLite {
    pub slot: i64,
    pub signature: String,
    pub ix: i16,
    pub mint: String,
    pub wallet: String,
    pub buy: bool,
    pub fee_payer: String,
}

/// The swaps of `mints` inside their complete windows only (`complete`:
/// `done` with every transaction read), between block
/// times `lo..hi` (chunk exclusion on the hypertable).
pub async fn swaps_of(
    pg: &PgPool,
    mints: &[String],
    lo: DateTime<Utc>,
    hi: DateTime<Utc>,
) -> anyhow::Result<Vec<SwapLite>> {
    Ok(sqlx::query_as(
        "SELECT s.slot, s.signature, s.ix, s.mint, s.wallet, s.buy, s.fee_payer
         FROM community_wallet_swaps s
         JOIN community_wallet_windows w ON w.mint = s.mint AND w.kind = s.window_kind
         WHERE s.mint = ANY($1) AND s.at >= $2 AND s.at < $3
           AND w.complete AND s.at >= w.from_at AND s.at < w.to_at
         ORDER BY s.mint, s.slot, s.signature, s.ix",
    )
    .bind(mints)
    .bind(lo)
    .bind(hi)
    .fetch_all(pg)
    .await?)
}

/// Rows of a hypertable `x` inside their coin's complete windows.
const IN_DONE: &str = "EXISTS (SELECT 1 FROM community_wallet_windows w
    WHERE w.mint = x.mint AND w.complete AND x.at >= w.from_at AND x.at < w.to_at)";

/// One payer's use of one informative setting combination.
#[derive(Clone, Debug, PartialEq, sqlx::FromRow)]
pub struct ComboRow {
    pub fee_payer: String,
    pub cu_limit: Option<i64>,
    pub cu_price_micro: Option<i64>,
    pub tip_lamports: Option<i64>,
    pub programs: Vec<String>,
    pub opens: Vec<String>,
    pub txs: i64,
    pub signature: String,
    pub mint: String,
    pub evidence: Vec<u8>,
}

/// Each payer's setting combinations (those with a compute limit, a price
/// or a tip) in `mints`' `done` windows: how many transactions, and the
/// first.
pub async fn combos_of(
    pg: &PgPool,
    mints: &[String],
    lo: DateTime<Utc>,
    hi: DateTime<Utc>,
) -> anyhow::Result<Vec<ComboRow>> {
    Ok(sqlx::query_as(sqlx::AssertSqlSafe(format!(
        "SELECT x.fee_payer, x.cu_limit, x.cu_price_micro, x.tip_lamports, x.programs, x.opens,
                count(DISTINCT x.signature) AS txs,
                (array_agg(x.signature ORDER BY x.at, x.signature))[1] AS signature,
                (array_agg(x.mint ORDER BY x.at, x.signature))[1] AS mint,
                (array_agg(x.evidence ORDER BY x.at, x.signature))[1] AS evidence
         FROM community_wallet_fingerprints x
         WHERE x.mint = ANY($1) AND x.at >= $2 AND x.at < $3 AND {IN_DONE}
           AND (x.cu_limit IS NOT NULL OR x.cu_price_micro IS NOT NULL OR x.tip_lamports IS NOT NULL)
         GROUP BY x.fee_payer, x.cu_limit, x.cu_price_micro, x.tip_lamports, x.programs, x.opens
         ORDER BY x.fee_payer, x.cu_limit, x.cu_price_micro, x.tip_lamports"
    )))
    .bind(mints)
    .bind(lo)
    .bind(hi)
    .fetch_all(pg)
    .await?)
}

/// One payer's use of one lookup table.
#[derive(Clone, Debug, PartialEq, sqlx::FromRow)]
pub struct AltUseRow {
    pub alt: String,
    pub fee_payer: String,
    pub signature: String,
    pub mint: String,
    pub evidence: Vec<u8>,
}

/// Each payer's lookup tables in `mints`' `done` windows, with the first
/// transaction that used each.
pub async fn alt_uses_of(
    pg: &PgPool,
    mints: &[String],
    lo: DateTime<Utc>,
    hi: DateTime<Utc>,
) -> anyhow::Result<Vec<AltUseRow>> {
    Ok(sqlx::query_as(sqlx::AssertSqlSafe(format!(
        "SELECT a.alt, x.fee_payer,
                (array_agg(x.signature ORDER BY x.at, x.signature))[1] AS signature,
                (array_agg(x.mint ORDER BY x.at, x.signature))[1] AS mint,
                (array_agg(x.evidence ORDER BY x.at, x.signature))[1] AS evidence
         FROM community_wallet_fingerprints x CROSS JOIN LATERAL unnest(x.alts) AS a(alt)
         WHERE x.mint = ANY($1) AND x.at >= $2 AND x.at < $3 AND {IN_DONE}
         GROUP BY a.alt, x.fee_payer ORDER BY a.alt, x.fee_payer"
    )))
    .bind(mints)
    .bind(lo)
    .bind(hi)
    .fetch_all(pg)
    .await?)
}

/// The signer counts of `mints`' transactions whose fee payer isn't the
/// trader.
pub async fn signers_of(
    pg: &PgPool,
    mints: &[String],
    lo: DateTime<Utc>,
    hi: DateTime<Utc>,
) -> anyhow::Result<Vec<(String, i16)>> {
    Ok(sqlx::query_as(sqlx::AssertSqlSafe(format!(
        "SELECT DISTINCT x.signature, x.signers FROM community_wallet_fingerprints x
         WHERE x.mint = ANY($1) AND x.at >= $2 AND x.at < $3 AND {IN_DONE}
           AND EXISTS (SELECT 1 FROM community_wallet_swaps s
                       WHERE s.signature = x.signature AND s.at = x.at AND s.fee_payer <> s.wallet)"
    )))
    .bind(mints)
    .bind(lo)
    .bind(hi)
    .fetch_all(pg)
    .await?)
}

/// One sender's payments of one kind to one receiver.
#[derive(Clone, Debug, PartialEq, sqlx::FromRow)]
pub struct DestUseRow {
    pub dest: String,
    pub wallet: String,
    pub kind: String,
    pub n: i64,
    pub signatures: Vec<String>,
    pub mints: Vec<String>,
    pub evidence: Vec<Vec<u8>>,
}

/// Each sender's receivers (tips aside) in `mints`' `done` windows: how
/// many payments, and the first five.
pub async fn dest_uses_of(
    pg: &PgPool,
    mints: &[String],
    lo: DateTime<Utc>,
    hi: DateTime<Utc>,
) -> anyhow::Result<Vec<DestUseRow>> {
    Ok(sqlx::query_as(sqlx::AssertSqlSafe(format!(
        "SELECT x.dest, x.wallet, x.kind, count(DISTINCT x.signature) AS n,
                (array_agg(x.signature ORDER BY x.at, x.signature))[1:5] AS signatures,
                (array_agg(x.mint ORDER BY x.at, x.signature))[1:5] AS mints,
                (array_agg(x.evidence ORDER BY x.at, x.signature))[1:5] AS evidence
         FROM community_wallet_destinations x
         WHERE x.mint = ANY($1) AND x.at >= $2 AND x.at < $3 AND x.kind <> 'tip' AND {IN_DONE}
         GROUP BY x.dest, x.wallet, x.kind ORDER BY x.dest, x.wallet, x.kind"
    )))
    .bind(mints)
    .bind(lo)
    .bind(hi)
    .fetch_all(pg)
    .await?)
}

/// The tip accounts paid in `mints`' `done` windows.
pub async fn tips_of(
    pg: &PgPool,
    mints: &[String],
    lo: DateTime<Utc>,
    hi: DateTime<Utc>,
) -> anyhow::Result<Vec<String>> {
    Ok(sqlx::query_scalar(sqlx::AssertSqlSafe(format!(
        "SELECT DISTINCT x.dest FROM community_wallet_destinations x
         WHERE x.mint = ANY($1) AND x.at >= $2 AND x.at < $3 AND x.kind = 'tip' AND {IN_DONE}"
    )))
    .bind(mints)
    .bind(lo)
    .bind(hi)
    .fetch_all(pg)
    .await?)
}

/// A swap a link rests on, as read back.
#[derive(Clone, Debug, PartialEq, sqlx::FromRow)]
pub struct Resolved {
    pub mint: String,
    pub wallet: String,
    pub slot: i64,
    pub buy: bool,
    pub signature: String,
    pub evidence: Vec<u8>,
}

/// The swaps links rest on, by (mint, wallet, slot, buy): each one's first
/// transaction in that slot and its answer (inside `lo..hi`).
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
            "SELECT DISTINCT ON (s.mint, s.wallet, s.slot, s.buy)
                    s.mint, s.wallet, s.slot, s.buy, s.signature, s.evidence
             FROM community_wallet_swaps s
             JOIN UNNEST($1::text[], $2::text[], $3::int8[], $4::bool[]) AS r(mint, wallet, slot, buy)
               ON s.mint = r.mint AND s.wallet = r.wallet AND s.slot = r.slot AND s.buy = r.buy
             WHERE s.at >= $5 AND s.at < $6
             ORDER BY s.mint, s.wallet, s.slot, s.buy, s.signature, s.ix",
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

/// A coin's windows with whether the tape still holds them: a window whose
/// evidence was pruned, or whose graduate is older than the tape keeps, is
/// expired (its swaps are gone), never zero trades.
#[derive(Clone, Debug, PartialEq, Serialize, sqlx::FromRow)]
pub struct WindowCoverage {
    pub kind: String,
    pub state: String,
    pub from_at: DateTime<Utc>,
    pub to_at: DateTime<Utc>,
    pub graduated_at: DateTime<Utc>,
    pub swaps: i32,
    pub unread: i32,
    /// Observed coverage: `done` with every transaction read.
    pub complete: bool,
    pub pruned_at: Option<DateTime<Utc>>,
}

pub async fn windows_of(pg: &PgPool, mint: &str) -> anyhow::Result<Vec<WindowCoverage>> {
    Ok(sqlx::query_as(
        "SELECT kind, state, from_at, to_at, graduated_at, swaps, unread, complete, pruned_at
         FROM community_wallet_windows WHERE mint = $1 ORDER BY kind DESC",
    )
    .bind(mint)
    .fetch_all(pg)
    .await?)
}

/// One coin's ownership-map links and the services its build found.
#[derive(Clone, Debug, PartialEq)]
pub struct Own1Doc {
    pub mint: String,
    pub links: Vec<Value>,
    pub services: Vec<String>,
}

/// The latest ownership map's links of each of `mints`.
pub async fn own1_links(pg: &PgPool, mints: &[String]) -> anyhow::Result<Vec<Own1Doc>> {
    let rows: Vec<(String, Option<Value>, Option<Value>)> = sqlx::query_as(
        "SELECT DISTINCT ON (mint) mint, doc->'links', doc->'services'
         FROM community_ownership_docs WHERE mint = ANY($1)
         ORDER BY mint, slot DESC, id DESC",
    )
    .bind(mints)
    .fetch_all(pg)
    .await?;
    Ok(rows
        .into_iter()
        .map(|(mint, l, s)| Own1Doc {
            mint,
            links: l.and_then(|v| v.as_array().cloned()).unwrap_or_default(),
            services: s
                .and_then(|v| v.as_array().cloned())
                .unwrap_or_default()
                .iter()
                .filter_map(|x| x["wallet"].as_str().map(String::from))
                .collect(),
        })
        .collect())
}

// ---- chain checks ----

/// A lookup table's authority as read.
#[derive(Clone, Debug, PartialEq, sqlx::FromRow)]
pub struct AltRow {
    pub alt: String,
    pub state: String,
    pub authority: Option<String>,
    pub evidence: Option<Vec<u8>>,
    pub read_at: DateTime<Utc>,
}

pub async fn alts(pg: &PgPool, alts: &[String]) -> anyhow::Result<Vec<AltRow>> {
    Ok(sqlx::query_as(
        "SELECT alt, state, authority, evidence, read_at FROM community_wallet_alts WHERE alt = ANY($1)",
    )
    .bind(alts)
    .fetch_all(pg)
    .await?)
}

pub async fn put_alt(pg: &PgPool, a: &AltRow) -> anyhow::Result<()> {
    sqlx::query(
        "INSERT INTO community_wallet_alts (alt, state, authority, evidence, read_at)
         VALUES ($1, $2, $3, $4, $5)
         ON CONFLICT (alt) DO UPDATE SET state = EXCLUDED.state, authority = EXCLUDED.authority,
             evidence = EXCLUDED.evidence, read_at = EXCLUDED.read_at",
    )
    .bind(&a.alt)
    .bind(&a.state)
    .bind(&a.authority)
    .bind(&a.evidence)
    .bind(a.read_at)
    .execute(pg)
    .await?;
    Ok(())
}

/// A wallet read by the relayer rule.
#[derive(Clone, Debug, PartialEq, sqlx::FromRow)]
pub struct ServiceRow {
    pub wallet: String,
    pub service: bool,
    pub transactions: i32,
    pub span_s: Option<i64>,
    pub evidence: Option<Vec<u8>>,
    pub read_at: DateTime<Utc>,
}

/// Every wallet read by the relayer rule in the last 30 days.
pub async fn services(pg: &PgPool) -> anyhow::Result<Vec<ServiceRow>> {
    Ok(sqlx::query_as(
        "SELECT wallet, service, transactions, span_s, evidence, read_at
         FROM community_wallet_services WHERE read_at > now() - interval '30 days'",
    )
    .fetch_all(pg)
    .await?)
}

pub async fn put_service(pg: &PgPool, s: &ServiceRow) -> anyhow::Result<()> {
    sqlx::query(
        "INSERT INTO community_wallet_services (wallet, service, transactions, span_s, evidence, read_at)
         VALUES ($1, $2, $3, $4, $5, $6)
         ON CONFLICT (wallet) DO UPDATE SET service = EXCLUDED.service,
             transactions = EXCLUDED.transactions, span_s = EXCLUDED.span_s,
             evidence = EXCLUDED.evidence, read_at = EXCLUDED.read_at",
    )
    .bind(&s.wallet)
    .bind(s.service)
    .bind(s.transactions)
    .bind(s.span_s)
    .bind(&s.evidence)
    .bind(s.read_at)
    .execute(pg)
    .await?;
    Ok(())
}

/// Which of `addrs` were read (tables or services) since `since`.
pub async fn read_since(
    pg: &PgPool,
    table: &str,
    addrs: &[String],
    since: DateTime<Utc>,
) -> anyhow::Result<Vec<String>> {
    let (t, col) = match table {
        "alts" => ("community_wallet_alts", "alt"),
        _ => ("community_wallet_services", "wallet"),
    };
    Ok(sqlx::query_scalar(sqlx::AssertSqlSafe(format!(
        "SELECT {col} FROM {t} WHERE {col} = ANY($1) AND read_at >= $2"
    )))
    .bind(addrs)
    .bind(since)
    .fetch_all(pg)
    .await?)
}

// ---- runs ----

/// A link to store.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct LinkRow {
    pub a: String,
    pub b: String,
    #[serde(rename = "type")]
    pub kind: String,
    pub channel: String,
    pub family: String,
    pub strength: String,
    pub via: String,
    pub coins: Vec<String>,
    pub txs: Vec<String>,
    pub evidence: Vec<String>,
    pub facts: Value,
}

/// A group to store.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct GroupRow {
    pub gid: String,
    pub kind: String,
    pub strength: String,
    pub size: i32,
    pub core: Vec<String>,
    pub members: Vec<String>,
    pub coins: Vec<String>,
    pub types: Vec<String>,
    pub families: Vec<String>,
    pub robustness: f64,
    pub capped: bool,
    pub facts: Value,
}

/// A tagged wallet to store.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct RoleRow {
    pub wallet: String,
    pub classes: Vec<String>,
    pub facts: Value,
}

/// A run to store.
pub struct NewRun<'a> {
    pub method: &'a str,
    pub built_at: DateTime<Utc>,
    pub from_at: DateTime<Utc>,
    pub to_at: DateTime<Utc>,
    pub coins: i32,
    pub wallets: i32,
    pub alarm: bool,
    pub report: &'a Value,
    pub links: &'a [LinkRow],
    pub groups: &'a [GroupRow],
    pub roles: &'a [RoleRow],
}

/// A stored run.
#[derive(Clone, Debug, PartialEq, Serialize, sqlx::FromRow)]
pub struct Run {
    pub id: i64,
    pub method: String,
    pub built_at: DateTime<Utc>,
    pub from_at: DateTime<Utc>,
    pub to_at: DateTime<Utc>,
    pub coins: i32,
    pub wallets: i32,
    pub links: i32,
    pub groups: i32,
    pub alarm: bool,
    pub report: Value,
}

const RUN_COLS: &str =
    "id, method, built_at, from_at, to_at, coins, wallets, links, groups, alarm, report";

/// Stores a run with everything it found, in one transaction.
pub async fn insert_run(pg: &PgPool, r: &NewRun<'_>) -> anyhow::Result<i64> {
    let mut tx = pg.begin().await?;
    let id: i64 = sqlx::query_scalar(
        "INSERT INTO community_forensics_runs
             (method, built_at, from_at, to_at, coins, wallets, links, groups, alarm, report)
         VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10) RETURNING id",
    )
    .bind(r.method)
    .bind(r.built_at)
    .bind(r.from_at)
    .bind(r.to_at)
    .bind(r.coins)
    .bind(r.wallets)
    .bind(r.links.len() as i32)
    .bind(r.groups.len() as i32)
    .bind(r.alarm)
    .bind(r.report)
    .fetch_one(&mut *tx)
    .await?;
    for chunk in r.links.chunks(2000) {
        let col = |f: &dyn Fn(&LinkRow) -> String| chunk.iter().map(f).collect::<Vec<_>>();
        let arr = |f: &dyn Fn(&LinkRow) -> &Vec<String>| {
            chunk
                .iter()
                .map(|l| serde_json::to_string(f(l)).unwrap_or_else(|_| "[]".into()))
                .collect::<Vec<_>>()
        };
        let facts: Vec<Value> = chunk.iter().map(|l| l.facts.clone()).collect();
        sqlx::query(
            "INSERT INTO community_forensics_links
                 (run_id, a, b, type, channel, family, strength, via, coins, txs, evidence, facts)
             SELECT $1, u.a, u.b, u.t, u.c, u.f, u.s, u.v,
                    ARRAY(SELECT jsonb_array_elements_text(u.coins::jsonb)),
                    ARRAY(SELECT jsonb_array_elements_text(u.txs::jsonb)),
                    ARRAY(SELECT jsonb_array_elements_text(u.ev::jsonb)), u.facts
             FROM UNNEST($2::text[], $3::text[], $4::text[], $5::text[], $6::text[], $7::text[],
                         $8::text[], $9::text[], $10::text[], $11::text[], $12::jsonb[])
                  AS u(a, b, t, c, f, s, v, coins, txs, ev, facts)
             ON CONFLICT DO NOTHING",
        )
        .bind(id)
        .bind(col(&|l| l.a.clone()))
        .bind(col(&|l| l.b.clone()))
        .bind(col(&|l| l.kind.clone()))
        .bind(col(&|l| l.channel.clone()))
        .bind(col(&|l| l.family.clone()))
        .bind(col(&|l| l.strength.clone()))
        .bind(col(&|l| l.via.clone()))
        .bind(arr(&|l| &l.coins))
        .bind(arr(&|l| &l.txs))
        .bind(arr(&|l| &l.evidence))
        .bind(&facts)
        .execute(&mut *tx)
        .await?;
    }
    for g in r.groups {
        sqlx::query(
            "INSERT INTO community_forensics_groups
                 (run_id, gid, kind, strength, size, core, members, coins, types, families,
                  robustness, capped, facts)
             VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11, $12, $13)
             ON CONFLICT DO NOTHING",
        )
        .bind(id)
        .bind(&g.gid)
        .bind(&g.kind)
        .bind(&g.strength)
        .bind(g.size)
        .bind(&g.core)
        .bind(&g.members)
        .bind(&g.coins)
        .bind(&g.types)
        .bind(&g.families)
        .bind(g.robustness)
        .bind(g.capped)
        .bind(&g.facts)
        .execute(&mut *tx)
        .await?;
    }
    for chunk in r.roles.chunks(2000) {
        let wallets: Vec<&str> = chunk.iter().map(|x| x.wallet.as_str()).collect();
        let classes: Vec<String> = chunk.iter().map(|x| x.classes.join(",")).collect();
        let facts: Vec<Value> = chunk.iter().map(|x| x.facts.clone()).collect();
        sqlx::query(
            "INSERT INTO community_forensics_roles (run_id, wallet, classes, facts)
             SELECT $1, u.w, string_to_array(u.c, ','), u.f
             FROM UNNEST($2::text[], $3::text[], $4::jsonb[]) AS u(w, c, f)
             ON CONFLICT DO NOTHING",
        )
        .bind(id)
        .bind(&wallets)
        .bind(&classes)
        .bind(&facts)
        .execute(&mut *tx)
        .await?;
    }
    // The planner's statistics with the rows, in the same transaction: every
    // stored run id is a common value of `run_id`, so until the tables are
    // analyzed a new run reads as about one row, and a join on it can pick a
    // plan that reads the whole run once per group (2026-12-23: 22 s).
    // Autovacuum gets to it only every few runs.
    for t in ["links", "groups", "roles"] {
        sqlx::query(sqlx::AssertSqlSafe(format!(
            "ANALYZE community_forensics_{t}"
        )))
        .execute(&mut *tx)
        .await?;
    }
    tx.commit().await?;
    Ok(id)
}

/// The latest run.
pub async fn latest_run(pg: &PgPool) -> anyhow::Result<Option<Run>> {
    Ok(sqlx::query_as(sqlx::AssertSqlSafe(format!(
        "SELECT {RUN_COLS} FROM community_forensics_runs ORDER BY id DESC LIMIT 1"
    )))
    .fetch_optional(pg)
    .await?)
}

/// A stored link.
#[derive(Clone, Debug, PartialEq, Serialize, sqlx::FromRow)]
pub struct StoredLink {
    pub a: String,
    pub b: String,
    #[sqlx(rename = "type")]
    #[serde(rename = "type")]
    pub kind: String,
    pub channel: String,
    pub family: String,
    pub strength: String,
    pub via: String,
    pub coins: Vec<String>,
    pub txs: Vec<String>,
    pub evidence: Vec<String>,
    pub facts: Value,
}

const LINK_COLS: &str = "a, b, type, channel, family, strength, via, coins, txs, evidence, facts";

/// The (type, strength, family) of every link among `members` in a run:
/// what a group's publication is decided on (all of them, never a page).
pub async fn link_kinds_among(
    pg: &PgPool,
    run: i64,
    members: &[String],
    channel: &str,
) -> anyhow::Result<Vec<(String, String, String)>> {
    Ok(sqlx::query_as(
        "SELECT DISTINCT type, strength, family FROM community_forensics_links
         WHERE run_id = $1 AND a = ANY($2) AND b = ANY($2) AND channel = $3
         ORDER BY type, strength, family",
    )
    .bind(run)
    .bind(members)
    .bind(channel)
    .fetch_all(pg)
    .await?)
}

/// A wallet's links in a run (one channel, or both): paper trails first,
/// then strongest first, then (behavioural links) as the validated pairwise
/// model orders them, when it does (`facts.rank`, never evidence).
pub async fn links_of(
    pg: &PgPool,
    run: i64,
    wallet: &str,
    channel: Option<&str>,
    limit: i64,
) -> anyhow::Result<Vec<StoredLink>> {
    Ok(sqlx::query_as(sqlx::AssertSqlSafe(format!(
        "SELECT {LINK_COLS} FROM community_forensics_links
         WHERE run_id = $1 AND (a = $2 OR b = $2) AND ($3::text IS NULL OR channel = $3)
         ORDER BY channel DESC, CASE WHEN type IN ('co_signed', 'consolidated') THEN 0 ELSE 1 END,
                  CASE strength WHEN 'strong' THEN 0 WHEN 'moderate' THEN 1 ELSE 2 END,
                  (facts->>'rank')::float8 DESC NULLS LAST, type, a, b, via
         LIMIT $4"
    )))
    .bind(run)
    .bind(wallet)
    .bind(channel)
    .bind(limit)
    .fetch_all(pg)
    .await?)
}

/// How many links a wallet has in a run, by channel.
pub async fn link_counts(
    pg: &PgPool,
    run: i64,
    wallet: &str,
) -> anyhow::Result<HashMap<String, i64>> {
    let rows: Vec<(String, i64)> = sqlx::query_as(
        "SELECT channel, count(*) FROM community_forensics_links
         WHERE run_id = $1 AND (a = $2 OR b = $2) GROUP BY channel",
    )
    .bind(run)
    .bind(wallet)
    .fetch_all(pg)
    .await?;
    Ok(rows.into_iter().collect())
}

/// The links between two wallets in a run.
pub async fn links_between(
    pg: &PgPool,
    run: i64,
    x: &str,
    y: &str,
) -> anyhow::Result<Vec<StoredLink>> {
    Ok(sqlx::query_as(sqlx::AssertSqlSafe(format!(
        "SELECT {LINK_COLS} FROM community_forensics_links
         WHERE run_id = $1 AND ((a = $2 AND b = $3) OR (a = $3 AND b = $2))
         ORDER BY CASE WHEN type IN ('co_signed', 'consolidated') THEN 0 ELSE 1 END, channel, type, via"
    )))
    .bind(run)
    .bind(x)
    .bind(y)
    .fetch_all(pg)
    .await?)
}

/// The links among `members` in a run (a group's own links).
pub async fn links_among(
    pg: &PgPool,
    run: i64,
    members: &[String],
    channel: &str,
    limit: i64,
) -> anyhow::Result<Vec<StoredLink>> {
    Ok(sqlx::query_as(sqlx::AssertSqlSafe(format!(
        "SELECT {LINK_COLS} FROM community_forensics_links
         WHERE run_id = $1 AND a = ANY($2) AND b = ANY($2) AND channel = $3
         ORDER BY CASE WHEN type IN ('co_signed', 'consolidated') THEN 0 ELSE 1 END,
                  CASE strength WHEN 'strong' THEN 0 WHEN 'moderate' THEN 1 ELSE 2 END, type, a, b
         LIMIT $4"
    )))
    .bind(run)
    .bind(members)
    .bind(channel)
    .bind(limit)
    .fetch_all(pg)
    .await?)
}

/// A link with the group it was read for ([`links_among_groups`]).
#[derive(sqlx::FromRow)]
struct GroupLink {
    gid: String,
    #[sqlx(flatten)]
    link: StoredLink,
}

/// [`links_among`] for many groups of a run in one query: each group's own
/// links (both ends among its members, in its channel), at most `limit` a
/// group, in [`links_among`]'s order.
pub async fn links_among_groups(
    pg: &PgPool,
    run: i64,
    gids: &[String],
    limit: i64,
) -> anyhow::Result<HashMap<String, Vec<StoredLink>>> {
    if gids.is_empty() {
        return Ok(HashMap::new());
    }
    let rows: Vec<GroupLink> = sqlx::query_as(sqlx::AssertSqlSafe(format!(
        "SELECT gid, {LINK_COLS} FROM (
             SELECT g.gid, l.*, row_number() OVER (
                 PARTITION BY g.gid
                 ORDER BY CASE WHEN l.type IN ('co_signed', 'consolidated') THEN 0 ELSE 1 END,
                          CASE l.strength WHEN 'strong' THEN 0 WHEN 'moderate' THEN 1 ELSE 2 END,
                          l.type, l.a, l.b) AS rn
             FROM community_forensics_groups g
             JOIN community_forensics_links l
               ON l.run_id = $1 AND l.channel = g.kind AND l.a = ANY(g.members) AND l.b = ANY(g.members)
             WHERE g.run_id = $1 AND g.gid = ANY($2)
         ) x
         WHERE rn <= $3
         ORDER BY gid, rn"
    )))
    .bind(run)
    .bind(gids)
    .bind(limit)
    .fetch_all(pg)
    .await?;
    let mut out: HashMap<String, Vec<StoredLink>> = HashMap::new();
    for r in rows {
        out.entry(r.gid).or_default().push(r.link);
    }
    Ok(out)
}

/// A stored group.
#[derive(Clone, Debug, PartialEq, Serialize, sqlx::FromRow)]
pub struct StoredGroup {
    pub gid: String,
    pub kind: String,
    pub strength: String,
    pub size: i32,
    pub core: Vec<String>,
    pub members: Vec<String>,
    pub coins: Vec<String>,
    pub types: Vec<String>,
    pub families: Vec<String>,
    pub robustness: f64,
    pub capped: bool,
    pub facts: Value,
}

const GROUP_COLS: &str =
    "gid, kind, strength, size, core, members, coins, types, families, robustness, capped, facts";

/// The groups a wallet is in (one kind, or both).
pub async fn groups_of_wallet(
    pg: &PgPool,
    run: i64,
    wallet: &str,
    kind: Option<&str>,
) -> anyhow::Result<Vec<StoredGroup>> {
    Ok(sqlx::query_as(sqlx::AssertSqlSafe(format!(
        "SELECT {GROUP_COLS} FROM community_forensics_groups
         WHERE run_id = $1 AND members @> ARRAY[$2]::text[] AND ($3::text IS NULL OR kind = $3)
         ORDER BY kind, size DESC, gid"
    )))
    .bind(run)
    .bind(wallet)
    .bind(kind)
    .fetch_all(pg)
    .await?)
}

/// The groups whose links come from a coin (one kind, or both).
pub async fn groups_of_coin(
    pg: &PgPool,
    run: i64,
    mint: &str,
    kind: Option<&str>,
    limit: i64,
) -> anyhow::Result<Vec<StoredGroup>> {
    Ok(sqlx::query_as(sqlx::AssertSqlSafe(format!(
        "SELECT {GROUP_COLS} FROM community_forensics_groups
         WHERE run_id = $1 AND coins @> ARRAY[$2]::text[] AND ($3::text IS NULL OR kind = $3)
         ORDER BY kind, size DESC, gid LIMIT $4"
    )))
    .bind(run)
    .bind(mint)
    .bind(kind)
    .bind(limit)
    .fetch_all(pg)
    .await?)
}

/// The groups that hold any of `wallets` (one kind).
pub async fn groups_with_any(
    pg: &PgPool,
    run: i64,
    wallets: &[String],
    kind: &str,
) -> anyhow::Result<Vec<StoredGroup>> {
    Ok(sqlx::query_as(sqlx::AssertSqlSafe(format!(
        "SELECT {GROUP_COLS} FROM community_forensics_groups
         WHERE run_id = $1 AND members && $2::text[] AND kind = $3
         ORDER BY size DESC, gid"
    )))
    .bind(run)
    .bind(wallets)
    .bind(kind)
    .fetch_all(pg)
    .await?)
}

/// A wallet's classes in a run.
pub async fn role_of(
    pg: &PgPool,
    run: i64,
    wallet: &str,
) -> anyhow::Result<Option<(Vec<String>, Value)>> {
    Ok(sqlx::query_as(
        "SELECT classes, facts FROM community_forensics_roles WHERE run_id = $1 AND wallet = $2",
    )
    .bind(run)
    .bind(wallet)
    .fetch_optional(pg)
    .await?)
}

/// The classes of `wallets` in a run.
pub async fn roles_of(
    pg: &PgPool,
    run: i64,
    wallets: &[String],
) -> anyhow::Result<HashMap<String, Vec<String>>> {
    let rows: Vec<(String, Vec<String>)> = sqlx::query_as(
        "SELECT wallet, classes FROM community_forensics_roles WHERE run_id = $1 AND wallet = ANY($2)",
    )
    .bind(run)
    .bind(wallets)
    .fetch_all(pg)
    .await?;
    Ok(rows.into_iter().collect())
}

/// Deletes runs built before `before`, always keeping the latest.
pub async fn prune_runs(pg: &PgPool, before: DateTime<Utc>) -> anyhow::Result<u64> {
    Ok(sqlx::query(
        "DELETE FROM community_forensics_runs
         WHERE built_at < $1 AND id < (SELECT max(id) FROM community_forensics_runs)",
    )
    .bind(before)
    .execute(pg)
    .await?
    .rows_affected())
}

// ---- validation ----

/// A measured error rate.
#[derive(Clone, Debug, PartialEq, Serialize, sqlx::FromRow)]
pub struct Measured {
    #[sqlx(rename = "type")]
    #[serde(rename = "type")]
    pub kind: String,
    pub strength: String,
    pub method: String,
    pub precision_rate: f64,
    pub error_rate: f64,
    pub n: i32,
    pub base_rate: Option<f64>,
    pub measured_at: DateTime<Utc>,
}

/// The latest measurement per type and strength.
pub async fn validation(pg: &PgPool) -> anyhow::Result<Vec<Measured>> {
    Ok(sqlx::query_as(
        "SELECT DISTINCT ON (type, strength) type, strength, method, precision_rate, error_rate, n,
                base_rate, measured_at
         FROM community_forensics_validation ORDER BY type, strength, measured_at DESC, id DESC",
    )
    .fetch_all(pg)
    .await?)
}

// ---- what the pages read from the tape ----

/// A wallet's trading on the tape (`done` windows only).
#[derive(Clone, Debug, Default, PartialEq, Serialize, sqlx::FromRow)]
pub struct Activity {
    pub coins: i64,
    pub buys: i64,
    pub sells: i64,
    pub sol_in_raw: i64,
    pub sol_out_raw: i64,
    pub first_at: Option<DateTime<Utc>>,
    pub last_at: Option<DateTime<Utc>>,
    pub paid_by_others: i64,
    pub paid_for_others: i64,
}

/// What a wallet did inside graduates' `done` windows since `since` (by
/// its own index; the fees it paid for others through the fingerprints'
/// payer index).
pub async fn activity(pg: &PgPool, wallet: &str, since: DateTime<Utc>) -> anyhow::Result<Activity> {
    let mut a: Activity = sqlx::query_as(
        "SELECT count(DISTINCT s.mint) AS coins,
                count(*) FILTER (WHERE s.buy) AS buys,
                count(*) FILTER (WHERE NOT s.buy) AS sells,
                coalesce(sum(s.wallet_sol_raw) FILTER (WHERE s.buy), 0)::int8 AS sol_in_raw,
                coalesce(sum(s.wallet_sol_raw) FILTER (WHERE NOT s.buy), 0)::int8 AS sol_out_raw,
                min(s.at) AS first_at, max(s.at) AS last_at,
                count(*) FILTER (WHERE s.fee_payer <> $1) AS paid_by_others,
                0::int8 AS paid_for_others
         FROM community_wallet_swaps s
         JOIN community_wallet_windows w ON w.mint = s.mint AND w.kind = s.window_kind
         WHERE s.wallet = $1 AND s.at >= $2 AND w.complete
           AND s.at >= w.from_at AND s.at < w.to_at",
    )
    .bind(wallet)
    .bind(since)
    .fetch_one(pg)
    .await?;
    a.paid_for_others = sqlx::query_scalar(
        "SELECT count(DISTINCT s.signature)
         FROM community_wallet_swaps s
         JOIN community_wallet_windows w ON w.mint = s.mint AND w.kind = s.window_kind
         WHERE s.fee_payer = $1 AND s.at >= $2 AND s.wallet <> $1 AND w.complete
           AND s.at >= w.from_at AND s.at < w.to_at",
    )
    .bind(wallet)
    .bind(since)
    .fetch_one(pg)
    .await?;
    Ok(a)
}

/// One coin a wallet traded on the tape.
#[derive(Clone, Debug, PartialEq, Serialize, sqlx::FromRow)]
pub struct CoinTrade {
    pub mint: String,
    pub symbol: Option<String>,
    pub graduated_at: DateTime<Utc>,
    pub buys: i64,
    pub sells: i64,
    pub sol_in_raw: i64,
    pub sol_out_raw: i64,
    /// Slots from graduation to its first buy (negative: on the curve).
    pub first_buy_offset: Option<i64>,
    pub first_sell_offset: Option<i64>,
}

/// The coins a wallet traded on the tape since `since`, newest first.
pub async fn coins_of_wallet(
    pg: &PgPool,
    wallet: &str,
    since: DateTime<Utc>,
    limit: i64,
) -> anyhow::Result<Vec<CoinTrade>> {
    Ok(sqlx::query_as(
        "SELECT s.mint, g.symbol, g.graduated_at,
                count(*) FILTER (WHERE s.buy) AS buys, count(*) FILTER (WHERE NOT s.buy) AS sells,
                coalesce(sum(s.wallet_sol_raw) FILTER (WHERE s.buy), 0)::int8 AS sol_in_raw,
                coalesce(sum(s.wallet_sol_raw) FILTER (WHERE NOT s.buy), 0)::int8 AS sol_out_raw,
                min(s.slot) FILTER (WHERE s.buy) - g.slot AS first_buy_offset,
                min(s.slot) FILTER (WHERE NOT s.buy) - g.slot AS first_sell_offset
         FROM community_wallet_swaps s
         JOIN community_wallet_windows w ON w.mint = s.mint AND w.kind = s.window_kind
         JOIN community_graduations g ON g.pool = w.pool
         WHERE s.wallet = $1 AND s.at >= $2 AND w.complete
           AND s.at >= w.from_at AND s.at < w.to_at
         GROUP BY s.mint, g.symbol, g.graduated_at, g.slot
         ORDER BY g.graduated_at DESC, s.mint LIMIT $3",
    )
    .bind(wallet)
    .bind(since)
    .bind(limit)
    .fetch_all(pg)
    .await?)
}

/// A coin's early buyers on the tape (`done` windows): each wallet's buys
/// and SOL, first buy's offset from graduation.
#[derive(Clone, Debug, PartialEq, Serialize, sqlx::FromRow)]
pub struct Buyer {
    pub wallet: String,
    pub buys: i64,
    pub sol_in_raw: i64,
    pub first_offset: i64,
}

pub async fn buyers_of(pg: &PgPool, mint: &str) -> anyhow::Result<Vec<Buyer>> {
    Ok(sqlx::query_as(
        "SELECT s.wallet, count(*) AS buys, coalesce(sum(s.wallet_sol_raw), 0)::int8 AS sol_in_raw,
                min(s.slot) - g.slot AS first_offset
         FROM community_wallet_swaps s
         JOIN community_wallet_windows w ON w.mint = s.mint AND w.kind = s.window_kind
         JOIN community_graduations g ON g.pool = w.pool
         WHERE s.mint = $1 AND s.buy AND w.complete AND s.at >= w.from_at AND s.at < w.to_at
         GROUP BY s.wallet, g.slot
         ORDER BY sol_in_raw DESC, s.wallet",
    )
    .bind(mint)
    .fetch_all(pg)
    .await?)
}

/// A coin's name, pool and graduation, from the graduations.
#[derive(Clone, Debug, PartialEq, Serialize, sqlx::FromRow)]
pub struct CoinInfo {
    pub mint: String,
    pub pool: String,
    pub symbol: Option<String>,
    pub name: Option<String>,
    pub graduated_at: DateTime<Utc>,
    pub slot: i64,
}

/// A graduate by its mint or its pool.
pub async fn coin(pg: &PgPool, mint_or_pool: &str) -> anyhow::Result<Option<CoinInfo>> {
    Ok(sqlx::query_as(
        "SELECT mint, pool, symbol, name, graduated_at, slot FROM community_graduations
         WHERE mint = $1 OR pool = $1 ORDER BY graduated_at DESC LIMIT 1",
    )
    .bind(mint_or_pool)
    .fetch_optional(pg)
    .await?)
}

/// The creator each of `mints`' latest ownership map names.
pub async fn creators_of(pg: &PgPool, mints: &[String]) -> anyhow::Result<HashMap<String, String>> {
    let rows: Vec<(String, Option<String>)> = sqlx::query_as(
        "SELECT DISTINCT ON (mint) mint, doc->'creator'->>'wallet'
         FROM community_ownership_docs WHERE mint = ANY($1)
         ORDER BY mint, slot DESC, id DESC",
    )
    .bind(mints)
    .fetch_all(pg)
    .await?;
    Ok(rows
        .into_iter()
        .filter_map(|(m, c)| Some((m, c?)))
        .collect())
}

// ---- the pictures and the scanner (docs/ownership-2.md §7a) ----

/// One early buyer of a coin (a buy in a complete window), with what it did
/// inside the coin's complete windows.
#[derive(Clone, Debug, PartialEq, Serialize, sqlx::FromRow)]
pub struct BuyerRow {
    pub wallet: String,
    pub buys: i64,
    pub sells: i64,
    pub sol_in_raw: i64,
    pub sol_out_raw: i64,
    /// Seconds from graduation to its first buy, from the swaps' block
    /// times (negative: on the bonding curve).
    pub first_s: Option<f64>,
}

/// A coin's early buyers, the most SOL in first (then by address): the
/// same wallets and SOL as [`buyers_of`], with their sells too.
pub async fn buyer_rows(pg: &PgPool, mint: &str) -> anyhow::Result<Vec<BuyerRow>> {
    Ok(sqlx::query_as(
        "SELECT s.wallet,
                count(*) FILTER (WHERE s.buy) AS buys,
                count(*) FILTER (WHERE NOT s.buy) AS sells,
                coalesce(sum(s.wallet_sol_raw) FILTER (WHERE s.buy), 0)::int8 AS sol_in_raw,
                coalesce(sum(s.wallet_sol_raw) FILTER (WHERE NOT s.buy), 0)::int8 AS sol_out_raw,
                extract(epoch FROM min(s.at) FILTER (WHERE s.buy) - min(g.graduated_at))::float8
                    AS first_s
         FROM community_wallet_swaps s
         JOIN community_wallet_windows w ON w.mint = s.mint AND w.kind = s.window_kind
         JOIN community_graduations g ON g.pool = w.pool
         WHERE s.mint = $1 AND w.complete AND s.at >= w.from_at AND s.at < w.to_at
         GROUP BY s.wallet
         HAVING bool_or(s.buy)
         ORDER BY sol_in_raw DESC, s.wallet",
    )
    .bind(mint)
    .fetch_all(pg)
    .await?)
}

/// One swap on a coin's timeline.
#[derive(Clone, Debug, PartialEq, Serialize, sqlx::FromRow)]
pub struct TradeRow {
    pub wallet: String,
    /// Seconds after graduation (negative: on the bonding curve).
    pub t: f64,
    pub buy: bool,
    pub sol_raw: i64,
}

/// `wallets`' swaps of a coin inside its complete windows, earliest first,
/// at most `limit`.
pub async fn coin_trades(
    pg: &PgPool,
    mint: &str,
    wallets: &[String],
    limit: i64,
) -> anyhow::Result<Vec<TradeRow>> {
    Ok(sqlx::query_as(
        "SELECT s.wallet, extract(epoch FROM s.at - g.graduated_at)::float8 AS t, s.buy,
                s.wallet_sol_raw AS sol_raw
         FROM community_wallet_swaps s
         JOIN community_wallet_windows w ON w.mint = s.mint AND w.kind = s.window_kind
         JOIN community_graduations g ON g.pool = w.pool
         WHERE s.mint = $1 AND s.wallet = ANY($2) AND w.complete
           AND s.at >= w.from_at AND s.at < w.to_at
         ORDER BY s.at, s.slot, s.signature, s.ix
         LIMIT $3",
    )
    .bind(mint)
    .bind(wallets)
    .bind(limit)
    .fetch_all(pg)
    .await?)
}

/// The links of a run with both ends among `wallets` (one channel, or
/// both): the signed tier first, then the other paper trails, then
/// behaviour; strongest first within each.
pub async fn links_within(
    pg: &PgPool,
    run: i64,
    wallets: &[String],
    channel: Option<&str>,
    limit: i64,
) -> anyhow::Result<Vec<StoredLink>> {
    Ok(sqlx::query_as(sqlx::AssertSqlSafe(format!(
        "SELECT {LINK_COLS} FROM community_forensics_links
         WHERE run_id = $1 AND a = ANY($2) AND b = ANY($2) AND ($3::text IS NULL OR channel = $3)
         ORDER BY CASE WHEN type IN ('co_signed', 'consolidated') THEN 0
                       WHEN channel = 'ownership' THEN 1 ELSE 2 END,
                  CASE strength WHEN 'strong' THEN 0 WHEN 'moderate' THEN 1 ELSE 2 END,
                  (facts->>'rank')::float8 DESC NULLS LAST, type, a, b, via
         LIMIT $4"
    )))
    .bind(run)
    .bind(wallets)
    .bind(channel)
    .bind(limit)
    .fetch_all(pg)
    .await?)
}

/// Every distinct (a, b, type, strength, family) among the links of a run
/// with both ends among `wallets` (one channel, or both), with `a <= b`:
/// what each pair's publication is decided on, complete however many links
/// [`links_within`] reads.
pub async fn pair_kinds_within(
    pg: &PgPool,
    run: i64,
    wallets: &[String],
    channel: Option<&str>,
) -> anyhow::Result<Vec<(String, String, String, String, String)>> {
    Ok(sqlx::query_as(
        "SELECT DISTINCT least(a, b), greatest(a, b), type, strength, family
         FROM community_forensics_links
         WHERE run_id = $1 AND a = ANY($2) AND b = ANY($2) AND ($3::text IS NULL OR channel = $3)
         ORDER BY 1, 2, 3, 4, 5",
    )
    .bind(run)
    .bind(wallets)
    .bind(channel)
    .fetch_all(pg)
    .await?)
}

/// One group's coins bought together, as the run job counted them when the
/// run was stored: how many graduates at least two members bought early,
/// and the newest of them (the scanner's `coins` and `recent` orders).
#[derive(Clone, Debug, PartialEq)]
pub struct GroupTogether {
    pub gid: String,
    pub coins: i32,
    pub newest: Option<DateTime<Utc>>,
}

/// Stores a run's [`GroupTogether`] rows (once per group; a repeat is
/// ignored).
pub async fn insert_group_together(
    pg: &PgPool,
    run: i64,
    rows: &[GroupTogether],
) -> anyhow::Result<()> {
    if rows.is_empty() {
        return Ok(());
    }
    let gids: Vec<&str> = rows.iter().map(|r| r.gid.as_str()).collect();
    let coins: Vec<i32> = rows.iter().map(|r| r.coins).collect();
    let newest: Vec<Option<DateTime<Utc>>> = rows.iter().map(|r| r.newest).collect();
    sqlx::query(
        "INSERT INTO community_forensics_group_together (run_id, gid, coins, newest)
         SELECT $1, g, c, n FROM unnest($2::text[], $3::int4[], $4::timestamptz[]) AS u(g, c, n)
         ON CONFLICT (run_id, gid) DO NOTHING",
    )
    .bind(run)
    .bind(&gids)
    .bind(&coins)
    .bind(&newest)
    .execute(pg)
    .await?;
    Ok(())
}

/// A run's [`GroupTogether`] rows by group id (empty when the job hasn't
/// stored them: a run from before they existed).
pub async fn group_together(
    pg: &PgPool,
    run: i64,
) -> anyhow::Result<HashMap<String, (i32, Option<DateTime<Utc>>)>> {
    let rows: Vec<(String, i32, Option<DateTime<Utc>>)> = sqlx::query_as(
        "SELECT gid, coins, newest FROM community_forensics_group_together WHERE run_id = $1",
    )
    .bind(run)
    .fetch_all(pg)
    .await?;
    Ok(rows.into_iter().map(|(g, c, n)| (g, (c, n))).collect())
}

/// What [`activity`] gives a wallet, for many at once (`coins`, buys,
/// sells and the fees paid for others: what a wallet's role reads).
pub async fn activities(
    pg: &PgPool,
    wallets: &[String],
    since: DateTime<Utc>,
) -> anyhow::Result<HashMap<String, Activity>> {
    let rows: Vec<(String, i64, i64, i64)> = sqlx::query_as(
        "SELECT s.wallet, count(DISTINCT s.mint) AS coins,
                count(*) FILTER (WHERE s.buy) AS buys,
                count(*) FILTER (WHERE NOT s.buy) AS sells
         FROM community_wallet_swaps s
         JOIN community_wallet_windows w ON w.mint = s.mint AND w.kind = s.window_kind
         WHERE s.wallet = ANY($1) AND s.at >= $2 AND w.complete
           AND s.at >= w.from_at AND s.at < w.to_at
         GROUP BY s.wallet",
    )
    .bind(wallets)
    .bind(since)
    .fetch_all(pg)
    .await?;
    let mut out: HashMap<String, Activity> = rows
        .into_iter()
        .map(|(w, coins, buys, sells)| {
            (
                w,
                Activity {
                    coins,
                    buys,
                    sells,
                    ..Default::default()
                },
            )
        })
        .collect();
    let paid: Vec<(String, i64)> = sqlx::query_as(
        "SELECT s.fee_payer, count(DISTINCT s.signature)
         FROM community_wallet_swaps s
         JOIN community_wallet_windows w ON w.mint = s.mint AND w.kind = s.window_kind
         WHERE s.fee_payer = ANY($1) AND s.at >= $2 AND s.wallet <> s.fee_payer AND w.complete
           AND s.at >= w.from_at AND s.at < w.to_at
         GROUP BY s.fee_payer",
    )
    .bind(wallets)
    .bind(since)
    .fetch_all(pg)
    .await?;
    for (w, n) in paid {
        out.entry(w).or_default().paid_for_others = n;
    }
    Ok(out)
}

/// How many of each wallet's `recent` newest coins on the tape since
/// `since` its latest ownership map names it the creator of (what a
/// wallet's answer counts, [`coins_of_wallet`] and [`creators_of`]).
pub async fn created_counts(
    pg: &PgPool,
    wallets: &[String],
    since: DateTime<Utc>,
    recent: i64,
) -> anyhow::Result<HashMap<String, i64>> {
    let rows: Vec<(String, i64)> = sqlx::query_as(
        "WITH c AS (
             SELECT s.wallet, s.mint, max(g.graduated_at) AS graduated_at
             FROM community_wallet_swaps s
             JOIN community_wallet_windows w ON w.mint = s.mint AND w.kind = s.window_kind
             JOIN community_graduations g ON g.pool = w.pool
             WHERE s.wallet = ANY($1) AND s.at >= $2 AND w.complete
               AND s.at >= w.from_at AND s.at < w.to_at
             GROUP BY s.wallet, s.mint
         ), r AS (
             SELECT wallet, mint,
                    row_number() OVER (PARTITION BY wallet ORDER BY graduated_at DESC, mint) AS k
             FROM c
         )
         SELECT r.wallet, count(*)::int8 FROM r
         WHERE r.k <= $3
           AND (SELECT d.doc->'creator'->>'wallet' FROM community_ownership_docs d
                WHERE d.mint = r.mint ORDER BY d.slot DESC, d.id DESC LIMIT 1) = r.wallet
         GROUP BY r.wallet",
    )
    .bind(wallets)
    .bind(since)
    .bind(recent)
    .fetch_all(pg)
    .await?;
    Ok(rows.into_iter().collect())
}

/// The classes of `wallets` in a run with the facts that showed them.
pub async fn roles_with_facts(
    pg: &PgPool,
    run: i64,
    wallets: &[String],
) -> anyhow::Result<HashMap<String, (Vec<String>, Value)>> {
    let rows: Vec<(String, Vec<String>, Value)> = sqlx::query_as(
        "SELECT wallet, classes, facts FROM community_forensics_roles
         WHERE run_id = $1 AND wallet = ANY($2)",
    )
    .bind(run)
    .bind(wallets)
    .fetch_all(pg)
    .await?;
    Ok(rows.into_iter().map(|(w, c, f)| (w, (c, f))).collect())
}

/// Every group of a run (one kind, or both).
pub async fn groups_of_run(
    pg: &PgPool,
    run: i64,
    kind: Option<&str>,
) -> anyhow::Result<Vec<StoredGroup>> {
    Ok(sqlx::query_as(sqlx::AssertSqlSafe(format!(
        "SELECT {GROUP_COLS} FROM community_forensics_groups
         WHERE run_id = $1 AND ($2::text IS NULL OR kind = $2)
         ORDER BY kind, size DESC, gid"
    )))
    .bind(run)
    .bind(kind)
    .fetch_all(pg)
    .await?)
}

/// A group of a run by its id.
pub async fn group_by_id(pg: &PgPool, run: i64, gid: &str) -> anyhow::Result<Option<StoredGroup>> {
    Ok(sqlx::query_as(sqlx::AssertSqlSafe(format!(
        "SELECT {GROUP_COLS} FROM community_forensics_groups WHERE run_id = $1 AND gid = $2"
    )))
    .bind(run)
    .bind(gid)
    .fetch_optional(pg)
    .await?)
}

/// [`link_kinds_among`] for many groups of a run at once: each group's
/// links' (type, strength, family) in its own channel. The links are read
/// once and matched to the groups here, never joined to them in SQL: that
/// join's cost hung on the planner's guess at the run's size.
pub async fn link_kinds_of_groups(
    pg: &PgPool,
    run: i64,
    groups: &[StoredGroup],
) -> anyhow::Result<HashMap<String, Vec<(String, String, String)>>> {
    let mut of: HashMap<&str, Vec<usize>> = HashMap::new();
    for (i, g) in groups.iter().enumerate() {
        for m in g.members.iter().collect::<BTreeSet<_>>() {
            of.entry(m).or_default().push(i);
        }
    }
    let wallets: Vec<&str> = of.keys().copied().collect();
    let links: Vec<(String, String, String, String, String, String)> = sqlx::query_as(
        "SELECT DISTINCT a, b, channel, type, strength, family FROM community_forensics_links
         WHERE run_id = $1 AND a = ANY($2) AND b = ANY($2)",
    )
    .bind(run)
    .bind(&wallets)
    .fetch_all(pg)
    .await?;
    let mut kinds: HashMap<usize, BTreeSet<(String, String, String)>> = HashMap::new();
    for (a, b, channel, t, s, f) in links {
        let (Some(ga), Some(gb)) = (of.get(a.as_str()), of.get(b.as_str())) else {
            continue;
        };
        for i in ga.iter().filter(|i| gb.contains(i)) {
            if groups[*i].kind == channel {
                kinds
                    .entry(*i)
                    .or_default()
                    .insert((t.clone(), s.clone(), f.clone()));
            }
        }
    }
    Ok(kinds
        .into_iter()
        .map(|(i, k)| (groups[i].gid.clone(), k.into_iter().collect()))
        .collect())
}

/// One wallet's trading in one graduate's complete windows (it bought).
#[derive(Clone, Debug, PartialEq, Serialize, sqlx::FromRow)]
pub struct EarlyBuy {
    pub wallet: String,
    pub mint: String,
    pub symbol: Option<String>,
    pub graduated_at: DateTime<Utc>,
    pub buys: i64,
    pub sells: i64,
    pub sol_in_raw: i64,
    /// Seconds from graduation to its first buy.
    pub first_s: f64,
}

/// Every graduate `wallets` bought early since `since` (complete windows),
/// one row per wallet and coin.
pub async fn early_buys(
    pg: &PgPool,
    wallets: &[String],
    since: DateTime<Utc>,
) -> anyhow::Result<Vec<EarlyBuy>> {
    Ok(sqlx::query_as(
        "SELECT s.wallet, s.mint, min(g.symbol) AS symbol, min(g.graduated_at) AS graduated_at,
                count(*) FILTER (WHERE s.buy) AS buys,
                count(*) FILTER (WHERE NOT s.buy) AS sells,
                coalesce(sum(s.wallet_sol_raw) FILTER (WHERE s.buy), 0)::int8 AS sol_in_raw,
                extract(epoch FROM min(s.at) FILTER (WHERE s.buy) - min(g.graduated_at))::float8
                    AS first_s
         FROM community_wallet_swaps s
         JOIN community_wallet_windows w ON w.mint = s.mint AND w.kind = s.window_kind
         JOIN community_graduations g ON g.pool = w.pool
         WHERE s.wallet = ANY($1) AND s.at >= $2 AND w.complete
           AND s.at >= w.from_at AND s.at < w.to_at
         GROUP BY s.wallet, s.mint
         HAVING bool_or(s.buy)
         ORDER BY s.mint, s.wallet",
    )
    .bind(wallets)
    .bind(since)
    .fetch_all(pg)
    .await?)
}

// ---- the reports' bubble maps (docs/ownership-2.md §7b, migration 9048) ----

/// A coin on a run's tape; the map fields only for a report.
#[derive(Clone, Debug, PartialEq, sqlx::FromRow)]
pub struct RunCoin {
    pub mint: String,
    pub symbol: Option<String>,
    pub graduated_at: DateTime<Utc>,
    pub buyers: Option<i32>,
    pub full_map: Option<Value>,
    pub paper_map: Option<Value>,
}

/// Stores a run's coins (once each).
pub async fn insert_run_coins(pg: &PgPool, run: i64, rows: &[RunCoin]) -> anyhow::Result<()> {
    sqlx::query(
        "INSERT INTO community_forensics_run_coins
             (run_id, mint, symbol, graduated_at, buyers, full_map, paper_map)
         SELECT $1, u.m, u.s, u.g, u.n, u.f, u.p
         FROM UNNEST($2::text[], $3::text[], $4::timestamptz[], $5::int4[], $6::jsonb[], $7::jsonb[])
              AS u(m, s, g, n, f, p)
         ON CONFLICT (run_id, mint) DO NOTHING",
    )
    .bind(run)
    .bind(rows.iter().map(|r| r.mint.as_str()).collect::<Vec<_>>())
    .bind(rows.iter().map(|r| r.symbol.as_deref()).collect::<Vec<_>>())
    .bind(rows.iter().map(|r| r.graduated_at).collect::<Vec<_>>())
    .bind(rows.iter().map(|r| r.buyers).collect::<Vec<_>>())
    .bind(rows.iter().map(|r| r.full_map.clone()).collect::<Vec<_>>())
    .bind(rows.iter().map(|r| r.paper_map.clone()).collect::<Vec<_>>())
    .execute(pg)
    .await?;
    Ok(())
}

/// The latest run whose coins are stored (a run just inserted is counted a
/// moment later: until then the one before it answers).
pub async fn latest_run_with_coins(pg: &PgPool) -> anyhow::Result<Option<i64>> {
    Ok(
        sqlx::query_scalar("SELECT max(run_id) FROM community_forensics_run_coins")
            .fetch_one(pg)
            .await?,
    )
}

/// A run's reports, newest graduated first.
pub async fn run_reports(pg: &PgPool, run: i64, limit: i64) -> anyhow::Result<Vec<RunCoin>> {
    Ok(sqlx::query_as(
        "SELECT mint, symbol, graduated_at, buyers, full_map, paper_map
         FROM community_forensics_run_coins WHERE run_id = $1 AND full_map IS NOT NULL
         ORDER BY graduated_at DESC, mint LIMIT $2",
    )
    .bind(run)
    .bind(limit)
    .fetch_all(pg)
    .await?)
}

/// Whether a coin was on a run's tape.
pub async fn run_has_coin(pg: &PgPool, run: i64, mint: &str) -> anyhow::Result<bool> {
    Ok(sqlx::query_scalar(
        "SELECT EXISTS (SELECT 1 FROM community_forensics_run_coins WHERE run_id = $1 AND mint = $2)",
    )
    .bind(run)
    .bind(mint)
    .fetch_one(pg)
    .await?)
}

/// The newest `limit` of `mints` whose reading is over with the pool's
/// window complete (none of their windows waits or is part read).
pub async fn settled_coins(
    pg: &PgPool,
    mints: &[String],
    limit: i64,
) -> anyhow::Result<Vec<String>> {
    Ok(sqlx::query_scalar(
        "SELECT mint FROM community_wallet_windows WHERE mint = ANY($1)
         GROUP BY mint
         HAVING bool_or(kind = 'pool_first' AND complete)
            AND NOT bool_or(state IN ('pending', 'reading'))
         ORDER BY min(graduated_at) DESC, mint LIMIT $2",
    )
    .bind(mints)
    .bind(limit)
    .fetch_all(pg)
    .await?)
}

/// Each of `mints`' early buyers (coin, wallet, SOL in), as [`buyer_rows`]
/// counts them, for many coins in one read; `since` is before all of their
/// windows.
pub async fn early_buyers_of(
    pg: &PgPool,
    mints: &[String],
    since: DateTime<Utc>,
) -> anyhow::Result<Vec<(String, String, i64)>> {
    Ok(sqlx::query_as(
        "SELECT s.mint, s.wallet, coalesce(sum(s.wallet_sol_raw), 0)::int8 AS sol_in_raw
         FROM community_wallet_swaps s
         JOIN community_wallet_windows w ON w.mint = s.mint AND w.kind = s.window_kind
         WHERE s.mint = ANY($1) AND s.at >= $2 AND s.buy AND w.complete
           AND s.at >= w.from_at AND s.at < w.to_at
         GROUP BY s.mint, s.wallet
         ORDER BY s.mint, sol_in_raw DESC, s.wallet",
    )
    .bind(mints)
    .bind(since)
    .fetch_all(pg)
    .await?)
}

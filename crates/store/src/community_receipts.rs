//! Community edition: the brain's flags as Proof of Foresight records
//! (migration 9012, "Prove the brain called it").
//! The anchoring job (`crates/brain/src/anchor.rs`) commits them through
//! [`crate::anchors::collect`], after the upstream kinds, as leaves of the
//! fork's kind [`Kind::Community`]; the receipts lookup reads them back with
//! where each was sealed.
//!
//! What a leaf commits to, per flag (its `content`, [`canonical_json`]):
//! - `screen.<id>`: a graduate's check, a `screens` row of a pool in
//!   `community_graduations` made at or after its graduation: `{id, pool,
//!   mint, at, config_hash, pass, rules, facts}` (every rule with its
//!   verdict and reason, and the facts it read with their evidence).
//! - `take.<id>`: a take shown on the Brain Cam: `{id, pool, stage, at,
//!   text, model}`. Takes held back (`shown` false) are never committed: a
//!   proof is public, and those words were not.
//! - `verdict.<id>`: the brain's first checks seconds after a coin graduated
//!   (`community_fast_verdicts`, migrations 9014 and 9018): `{id, pool, mint,
//!   via, slot, chain_at, published_at, pass, failed, checks, facts,
//!   words}`. The first minute's buyers, added to the row later, are left
//!   out: only what was there when it was published is committed.
//!
//! Coin creators (decision A, Proof of Foresight Phase 0): the brain's
//! checks of graduates carry no coin creator's address, in any form. A
//! check (`screen`) holds numbers, rules, plain notes and evidence hashes,
//! never a wallet. A verdict leaf has no creator field at all (neither the
//! row's `creator` nor anything derived from it), and the creator's record
//! in its facts keeps only its counts and words ([`CREATOR_RECORD_KEYS`],
//! an allow-list: the shortened `facts.creator.wallet`, part of the
//! address, and any key not listed are dropped). The chain itself links
//! each coin to its creator: anyone can look the creator up from the mint
//! and pool a leaf names, so nothing the brain anchors needs to say it. No
//! verdict leaf of another shape exists: migration 9036 refuses to run over
//! a database holding any verdict leaf committed before it.
//!
//! Times are RFC 3339 with microseconds, as for the upstream kinds. The
//! committed fields are written once and never changed, so a committed flag
//! keeps matching the database.

use chrono::{DateTime, SecondsFormat, Utc};
use mb_anchor::{Kind, RecordRef, canonical_json};
use serde_json::{Value, json};
use sqlx::postgres::PgRow;
use sqlx::{PgPool, Row};

use crate::anchors::{Current, NewLeaf};

/// One of the brain's flags on a graduate.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Flag {
    /// A check (`screens.id`).
    Screen(i64),
    /// A shown take (`community_takes.id`).
    Take(i64),
    /// A verdict at graduation (`community_fast_verdicts.id`).
    Verdict(i64),
}

impl Flag {
    /// `screen.12` → a check, `take.7` → a take, `verdict.3` → a verdict at
    /// graduation; an id past `i64::MAX` is no row.
    pub fn parse(reference: &str) -> Option<Flag> {
        let (what, n) = reference.split_once('.')?;
        let n: i64 = n.parse().ok().filter(|n| *n >= 0)?;
        match what {
            "screen" => Some(Flag::Screen(n)),
            "take" => Some(Flag::Take(n)),
            "verdict" => Some(Flag::Verdict(n)),
            _ => None,
        }
    }

    /// The leaf's ref: `screen.12`, `take.7`, `verdict.3`.
    pub fn reference(&self) -> String {
        match self {
            Flag::Screen(n) => format!("screen.{n}"),
            Flag::Take(n) => format!("take.{n}"),
            Flag::Verdict(n) => format!("verdict.{n}"),
        }
    }

    /// The record as people name it: `community:screen.12`.
    pub fn record(&self) -> RecordRef {
        RecordRef::new(Kind::Community, self.reference())
    }
}

fn rfc3339(t: DateTime<Utc>) -> String {
    t.to_rfc3339_opts(SecondsFormat::Micros, true)
}

/// A graduate's checks: every screen of a pool the chain watch saw
/// graduate, from its graduation on.
const SCREEN_SQL: &str =
    "SELECT s.id, s.pool, s.mint, s.at, s.config_hash, s.pass, s.rules, s.facts
     FROM screens s JOIN community_graduations g ON g.pool = s.pool AND s.at >= g.graduated_at";
/// The takes shown (never one held back).
const TAKE_SQL: &str =
    "SELECT t.id, t.pool, t.stage, t.at, t.text, t.model FROM community_takes t WHERE t.shown";

/// The verdicts at graduation, as published (never the first minute's
/// buyers added later, nor the creator's address).
const VERDICT_SQL: &str =
    "SELECT v.id, v.pool, v.mint, v.via, v.slot, v.chain_at, v.published_at, v.pass,
            v.failed, v.checks, v.facts, v.words
     FROM community_fast_verdicts v";

/// Not in a batch on `$1` (network) yet.
const SCREEN_NEW: &str = "NOT EXISTS (SELECT 1 FROM anchor_leaves l
     WHERE l.network = $1 AND l.kind = 'community' AND l.ref = 'screen.' || s.id)";
const TAKE_NEW: &str = "NOT EXISTS (SELECT 1 FROM anchor_leaves l
     WHERE l.network = $1 AND l.kind = 'community' AND l.ref = 'take.' || t.id)";
const VERDICT_NEW: &str = "NOT EXISTS (SELECT 1 FROM anchor_leaves l
     WHERE l.network = $1 AND l.kind = 'community' AND l.ref = 'verdict.' || v.id)";

/// What a check commits to.
fn screen_json(r: &PgRow) -> (Flag, Value) {
    let id: i64 = r.get("id");
    let v = json!({
        "id": id,
        "pool": r.get::<String, _>("pool"),
        "mint": r.get::<String, _>("mint"),
        "at": rfc3339(r.get("at")),
        "config_hash": r.get::<String, _>("config_hash"),
        "pass": r.get::<bool, _>("pass"),
        "rules": r.get::<Value, _>("rules"),
        "facts": r.get::<Value, _>("facts"),
    });
    (Flag::Screen(id), v)
}

/// What a take commits to.
fn take_json(r: &PgRow) -> (Flag, Value) {
    let id: i64 = r.get("id");
    let v = json!({
        "id": id,
        "pool": r.get::<String, _>("pool"),
        "stage": r.get::<String, _>("stage"),
        "at": rfc3339(r.get("at")),
        "text": r.get::<String, _>("text"),
        "model": r.get::<String, _>("model"),
    });
    (Flag::Take(id), v)
}

/// The keys of the creator's record in a verdict's facts that are committed
/// (decision A): its counts and words, none of which names the creator.
/// Any other key is dropped: the shortened `wallet`, a `wallet_full`, and
/// whatever a later version of the record adds until it is listed here.
pub const CREATOR_RECORD_KEYS: [&str; 8] = [
    "alive_1h",
    "dead_1h",
    "dying_1h",
    "earlier",
    "known",
    "limit",
    "looked_1h",
    "words",
];

/// The creator's record in a verdict's facts as committed: only
/// [`CREATOR_RECORD_KEYS`] (a record that isn't an object is dropped).
fn creator_record_sealed(facts: &mut Value) {
    match facts.get_mut("creator") {
        Some(Value::Object(c)) => c.retain(|k, _| CREATOR_RECORD_KEYS.contains(&k.as_str())),
        Some(v) if !v.is_null() => *v = Value::Null,
        _ => {}
    }
}

/// What a verdict at graduation commits to: never the creator's address,
/// nor anything in the creator's record but its counts and words
/// (decision A).
fn verdict_json(r: &PgRow) -> (Flag, Value) {
    let id: i64 = r.get("id");
    let mut facts: Value = r.get("facts");
    creator_record_sealed(&mut facts);
    let v = json!({
        "id": id,
        "pool": r.get::<String, _>("pool"),
        "mint": r.get::<String, _>("mint"),
        "via": r.get::<String, _>("via"),
        "slot": r.get::<Option<i64>, _>("slot"),
        "chain_at": rfc3339(r.get("chain_at")),
        "published_at": rfc3339(r.get("published_at")),
        "pass": r.get::<bool, _>("pass"),
        "failed": r.get::<Value, _>("failed"),
        "checks": r.get::<Value, _>("checks"),
        "facts": facts,
        "words": r.get::<String, _>("words"),
    });
    (Flag::Verdict(id), v)
}

fn leaf((flag, v): (Flag, Value)) -> NewLeaf {
    NewLeaf {
        kind: Kind::Community,
        reference: flag.reference(),
        content: canonical_json(&v),
    }
}

/// The flags not in a batch on `network` yet, at most `cap`: checks, then
/// takes, then verdicts at graduation, each by when they were made. Added to
/// the end of the next batch by [`crate::anchors::collect`].
pub async fn collect(pg: &PgPool, network: &str, cap: usize) -> anyhow::Result<Vec<NewLeaf>> {
    let mut out = vec![];
    if cap == 0 {
        return Ok(out);
    }
    let rows = sqlx::query(sqlx::AssertSqlSafe(format!(
        "{SCREEN_SQL} WHERE {SCREEN_NEW} ORDER BY s.at, s.id LIMIT $2"
    )))
    .bind(network)
    .bind(cap as i64)
    .fetch_all(pg)
    .await?;
    out.extend(rows.iter().map(|r| leaf(screen_json(r))));
    let left = cap.saturating_sub(out.len());
    if left == 0 {
        return Ok(out);
    }
    let rows = sqlx::query(sqlx::AssertSqlSafe(format!(
        "{TAKE_SQL} AND {TAKE_NEW} ORDER BY t.at, t.id LIMIT $2"
    )))
    .bind(network)
    .bind(left as i64)
    .fetch_all(pg)
    .await?;
    out.extend(rows.iter().map(|r| leaf(take_json(r))));
    let left = cap.saturating_sub(out.len());
    if left == 0 {
        return Ok(out);
    }
    let rows = sqlx::query(sqlx::AssertSqlSafe(format!(
        "{VERDICT_SQL} WHERE {VERDICT_NEW} ORDER BY v.published_at, v.id LIMIT $2"
    )))
    .bind(network)
    .bind(left as i64)
    .fetch_all(pg)
    .await?;
    out.extend(rows.iter().map(|r| leaf(verdict_json(r))));
    Ok(out)
}

/// Flags not in a batch on `network` yet.
pub async fn unbatched(pg: &PgPool, network: &str) -> anyhow::Result<i64> {
    let sql = format!(
        "SELECT (SELECT count(*) FROM ({SCREEN_SQL} WHERE {SCREEN_NEW}) s)
              + (SELECT count(*) FROM ({TAKE_SQL} AND {TAKE_NEW}) t)
              + (SELECT count(*) FROM ({VERDICT_SQL} WHERE {VERDICT_NEW}) v)"
    );
    Ok(sqlx::query_scalar(sqlx::AssertSqlSafe(sql))
        .bind(network)
        .fetch_one(pg)
        .await?)
}

/// What a flag would commit to now (`Missing` for a take held back, a
/// screen that isn't a graduate's, or no such row). A verdict is rebuilt in
/// decision A's shape only: it is the only shape a verdict leaf can have,
/// since migration 9036 refuses to run over a database holding any verdict
/// leaf committed before it (such a leaf, in the older `{…, creator}` shape,
/// would read as changed here and hold the creator's address).
pub async fn current(pg: &PgPool, r: &RecordRef) -> anyhow::Result<Current> {
    let row = match Flag::parse(&r.reference) {
        None => None,
        Some(Flag::Screen(id)) => {
            sqlx::query(sqlx::AssertSqlSafe(format!("{SCREEN_SQL} WHERE s.id = $1")))
                .bind(id)
                .fetch_optional(pg)
                .await?
                .map(|x| screen_json(&x).1)
        }
        Some(Flag::Take(id)) => {
            sqlx::query(sqlx::AssertSqlSafe(format!("{TAKE_SQL} AND t.id = $1")))
                .bind(id)
                .fetch_optional(pg)
                .await?
                .map(|x| take_json(&x).1)
        }
        Some(Flag::Verdict(id)) => sqlx::query(sqlx::AssertSqlSafe(format!(
            "{VERDICT_SQL} WHERE v.id = $1"
        )))
        .bind(id)
        .fetch_optional(pg)
        .await?
        .map(|x| verdict_json(&x).1),
    };
    Ok(match row {
        None => Current::Missing,
        Some(v) => Current::Bytes(canonical_json(&v)),
    })
}

/// What a flag is, in a few fields, for people and agents reading a proof.
pub async fn about(pg: &PgPool, r: &RecordRef) -> anyhow::Result<Option<Value>> {
    Ok(match Flag::parse(&r.reference) {
        None => None,
        Some(Flag::Screen(id)) => sqlx::query(sqlx::AssertSqlSafe(format!(
            "{SCREEN_SQL} WHERE s.id = $1"
        )))
        .bind(id)
        .fetch_optional(pg)
        .await?
        .map(|x| {
            let failed: Vec<Value> = x
                .get::<Value, _>("rules")
                .as_array()
                .into_iter()
                .flatten()
                .filter(|v| v["pass"] == false)
                .map(|v| v["rule"].clone())
                .collect();
            json!({"what": "the brain's check of a graduate", "pool": x.get::<String, _>("pool"),
                   "mint": x.get::<String, _>("mint"), "at": x.get::<DateTime<Utc>, _>("at"),
                   "pass": x.get::<bool, _>("pass"), "failed": failed})
        }),
        Some(Flag::Take(id)) => sqlx::query(sqlx::AssertSqlSafe(format!(
            "{TAKE_SQL} AND t.id = $1"
        )))
        .bind(id)
        .fetch_optional(pg)
        .await?
        .map(|x| {
            json!({"what": "the brain's take on a graduate", "pool": x.get::<String, _>("pool"),
                       "stage": x.get::<String, _>("stage"), "at": x.get::<DateTime<Utc>, _>("at")})
        }),
        Some(Flag::Verdict(id)) => sqlx::query(sqlx::AssertSqlSafe(format!(
            "{VERDICT_SQL} WHERE v.id = $1"
        )))
        .bind(id)
        .fetch_optional(pg)
        .await?
        .map(|x| {
            json!({"what": "the brain's first checks of a graduate, seconds after it graduated",
                   "pool": x.get::<String, _>("pool"), "mint": x.get::<String, _>("mint"),
                   "at": x.get::<DateTime<Utc>, _>("published_at"), "pass": x.get::<bool, _>("pass"),
                   "failed": x.get::<Value, _>("failed")})
        }),
    })
}

// ---- receipts ----

/// The graduate whose pool is `pool` (as `community_viral` reads
/// graduates).
pub async fn graduate_of_pool(
    pg: &PgPool,
    pool: &str,
) -> anyhow::Result<Option<crate::community_viral::GradRow>> {
    Ok(sqlx::query_as(
        "SELECT pool, mint, symbol, name, graduated_at, signature,
                quote_raw::float8 / 1e9 AS sol_start, base_raw::float8 AS base_raw
         FROM community_graduations WHERE pool = $1",
    )
    .bind(pool)
    .fetch_optional(pg)
    .await?)
}

/// Where a flag was committed: its batch, and on Solana once it landed.
#[derive(Clone, Debug, PartialEq)]
pub struct Seal {
    pub batch: i64,
    /// pending, landed or failed (given up).
    pub state: String,
    pub network: String,
    /// The batch's Memo transaction, once landed.
    pub signature: Option<String>,
    /// Its transaction was sent (a signature recorded): a pending batch
    /// that may already have landed, until the brain looks it up.
    pub sent: bool,
    pub slot: Option<i64>,
    pub block_time: Option<DateTime<Utc>>,
    pub landed_at: Option<DateTime<Utc>>,
}

/// One of a graduate's flags with its seal.
#[derive(Clone, Debug, PartialEq)]
pub struct FlagRow {
    pub flag: Flag,
    pub pool: String,
    pub at: DateTime<Utc>,
    /// A check's verdict and rules.
    pub pass: Option<bool>,
    pub rules: Option<Value>,
    /// A take's look and words.
    pub stage: Option<String>,
    pub text: Option<String>,
    /// None while the flag is in no batch.
    pub seal: Option<Seal>,
}

/// The earliest flags (at most `per_pool` each) of `pools`, each with the
/// batch it is in: on several networks, a landed batch on `prefer` first,
/// then any landed, then pending, then given up (as a proof is shown).
/// Ordered by pool, then time (a check before a take made with it).
pub async fn flags_of(
    pg: &PgPool,
    pools: &[String],
    prefer: &str,
    per_pool: i64,
) -> anyhow::Result<Vec<FlagRow>> {
    let rows = sqlx::query(
        "WITH f AS (
             SELECT 'screen' AS what, s.id, s.pool, s.at, s.pass, s.rules, NULL::text AS stage, NULL::text AS text
             FROM screens s JOIN community_graduations g ON g.pool = s.pool AND s.at >= g.graduated_at
             WHERE s.pool = ANY($1)
           UNION ALL
             SELECT 'take', t.id, t.pool, t.at, NULL, NULL, t.stage, t.text
             FROM community_takes t WHERE t.shown AND t.pool = ANY($1)
         ), ranked AS (
             SELECT f.*, row_number() OVER (PARTITION BY f.pool ORDER BY f.at, f.what, f.id) AS n FROM f
         )
         SELECT r.what, r.id, r.pool, r.at, r.pass, r.rules, r.stage, r.text,
                b.id AS batch, b.state, b.network, b.signature, b.slot, b.block_time, b.landed_at
         FROM ranked r
         LEFT JOIN LATERAL (
             SELECT b.id, b.state, b.network, b.signature, b.slot, b.block_time, b.landed_at
             FROM anchor_leaves l JOIN anchor_batches b ON b.id = l.batch_id
             WHERE l.kind = 'community' AND l.ref = r.what || '.' || r.id
             ORDER BY (b.state = 'landed' AND b.network = $2) DESC, (b.state = 'landed') DESC,
                      (b.state = 'pending') DESC, b.id DESC
             LIMIT 1
         ) b ON true
         WHERE r.n <= $3
         ORDER BY r.pool, r.at, r.what, r.id",
    )
    .bind(pools)
    .bind(prefer)
    .bind(per_pool)
    .fetch_all(pg)
    .await?;
    Ok(rows
        .iter()
        .map(|r| {
            let id: i64 = r.get("id");
            let flag = if r.get::<String, _>("what") == "screen" {
                Flag::Screen(id)
            } else {
                Flag::Take(id)
            };
            let seal = r.get::<Option<i64>, _>("batch").map(|batch| {
                let state: String = r.get("state");
                Seal {
                    batch,
                    sent: r.get::<Option<String>, _>("signature").is_some(),
                    signature: if state == "landed" {
                        r.get("signature")
                    } else {
                        None
                    },
                    state,
                    network: r.get("network"),
                    slot: r.get("slot"),
                    block_time: r.get("block_time"),
                    landed_at: r.get("landed_at"),
                }
            });
            FlagRow {
                flag,
                pool: r.get("pool"),
                at: r.get("at"),
                pass: r.get("pass"),
                rules: r.get("rules"),
                stage: r.get("stage"),
                text: r.get("text"),
                seal,
            }
        })
        .collect())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_flag_reads_back_as_its_record() {
        assert_eq!(Flag::parse("screen.12"), Some(Flag::Screen(12)));
        assert_eq!(Flag::parse("take.7"), Some(Flag::Take(7)));
        assert_eq!(Flag::parse("verdict.3"), Some(Flag::Verdict(3)));
        assert_eq!(Flag::Verdict(3).record().to_string(), "community:verdict.3");
        assert_eq!(
            RecordRef::parse("community:verdict.03").unwrap(),
            Flag::Verdict(3).record()
        );
        for bad in [
            "screen",
            "screen.x",
            "memo.1",
            "take.-1",
            "screen.99999999999999999999",
        ] {
            assert_eq!(Flag::parse(bad), None, "{bad}");
        }
        assert_eq!(Flag::Screen(12).record().to_string(), "community:screen.12");
        assert_eq!(
            RecordRef::parse("community:take.0007").unwrap(),
            Flag::Take(7).record()
        );
    }
}

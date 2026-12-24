//! Proof of foresight (Phase 8): anchor batches and their leaves (migration
//! 0075), and the bytes each kind of record is committed as. The format is
//! `mb-anchor/1` ([`mb_anchor`]); this module decides which records go into
//! the next batch and keeps every leaf, so a proof can be rebuilt at any
//! time.
//!
//! What a leaf commits to, per kind (its `content`):
//! - `journal`: the engine journal frame's payload as the tailer read it
//!   (`journal.raw`); rows copied before Phase 8 have none and are never
//!   anchored.
//! - `policy`: [`canonical_json`] of `{name, version, hash}` (hash as hex).
//! - `model`: [`canonical_json`] of `{hash, name, format, registry_hash}`.
//! - `memo`: [`canonical_json`] of `{id, subject, title, body, grounded,
//!   failures, numbers, author, session, model, agenda_id, supersedes,
//!   created_at}` (times as RFC 3339 with microseconds; a memo's read count
//!   and the policy it fed are left out: they change after it is written).
//! - `proposal`: [`canonical_json`] of `{id, policy_name, policy_hash, body,
//!   author, session, model, memo_id, screen_id, agenda_id, evidence,
//!   checks, sim, warnings, accepted, created_at}`.
//! - `community` (the community edition's flags, after the rest):
//!   [`crate::community_receipts`].
//!
//! A batch's leaves are in order: journal records by seq, then policies,
//! models, memos and proposals each by when they were created. The content
//! is stored with the leaf when the batch is built, so a row changed later
//! shows as a difference ([`current_content`]) instead of changing a proof.
//!
//! Anchoring is per network: a record is in at most one batch on each
//! network (the leaves' `UNIQUE (network, kind, ref)`), and everything the
//! job reads (what's pending, what's not anchored yet) is for its own
//! network, so a batch written for one network is never sent on another.
//! A record anchored on several networks proves from a landed batch on the
//! preferred network (the brain's configured one), else any landed batch,
//! else a pending one, else a failed one.

use chrono::{DateTime, SecondsFormat, Utc};
use mb_anchor::{Hash, Kind, Landing, Proof, RecordRef, canonical_json};
use serde::Serialize;
use serde_json::{Value, json};
use sqlx::postgres::PgRow;
use sqlx::{PgPool, Row};

/// Most leaves in one batch.
pub const MAX_LEAVES: usize = 20_000;

/// A record about to be committed.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NewLeaf {
    pub kind: Kind,
    pub reference: String,
    pub content: Vec<u8>,
}

impl NewLeaf {
    pub fn leaf(&self) -> Hash {
        mb_anchor::leaf(self.kind, &self.reference, &self.content)
    }
}

/// One batch as stored.
#[derive(Clone, Debug, Serialize, PartialEq)]
pub struct Batch {
    pub id: i64,
    /// 64 hex.
    pub root: String,
    pub count: i32,
    /// `{kind: [first ref, last ref]}`.
    pub ranges: Value,
    pub memo: String,
    pub network: String,
    pub anchor_key: Option<String>,
    /// pending, landed or failed.
    pub state: String,
    pub signature: Option<String>,
    /// The last block height the latest attempt's blockhash is valid at.
    pub valid_until: Option<i64>,
    pub slot: Option<i64>,
    pub block_time: Option<DateTime<Utc>>,
    pub attempts: i32,
    pub last_error: Option<String>,
    pub created_at: DateTime<Utc>,
    pub sent_at: Option<DateTime<Utc>>,
    pub landed_at: Option<DateTime<Utc>>,
}

const BATCH_COLS: &str = "id, root, count, ranges, memo, network, anchor_key, state, signature, \
     valid_until, slot, block_time, attempts, last_error, created_at, sent_at, landed_at";

fn batch_row(r: &PgRow) -> Batch {
    Batch {
        id: r.get("id"),
        root: mb_anchor::hex(&r.get::<Vec<u8>, _>("root")),
        count: r.get("count"),
        ranges: r.get("ranges"),
        memo: r.get("memo"),
        network: r.get("network"),
        anchor_key: r.get("anchor_key"),
        state: r.get("state"),
        signature: r.get("signature"),
        valid_until: r.get("valid_until"),
        slot: r.get("slot"),
        block_time: r.get("block_time"),
        attempts: r.get("attempts"),
        last_error: r.get("last_error"),
        created_at: r.get("created_at"),
        sent_at: r.get("sent_at"),
        landed_at: r.get("landed_at"),
    }
}

fn rfc3339(t: DateTime<Utc>) -> String {
    t.to_rfc3339_opts(SecondsFormat::Micros, true)
}

fn hex(b: &[u8]) -> String {
    mb_anchor::hex(b)
}

// ---- what each kind commits to ----

const POLICY_SQL: &str = "SELECT name, version, hash, loaded_at FROM policies p";
const MODEL_SQL: &str = "SELECT hash, name, format, registry_hash, imported_at FROM models p";
const MEMO_SQL: &str = "SELECT id, subject, title, body, grounded, failures, numbers, author, session, \
     model, agenda_id, supersedes, created_at FROM memos p";
const PROPOSAL_SQL: &str = "SELECT id, policy_name, policy_hash, body, author, session, model, memo_id, \
     screen_id, agenda_id, evidence, checks, sim, warnings, accepted, created_at FROM proposals p";

/// (ref, the committed JSON) for a row of `kind` (not journal).
fn row_json(kind: Kind, r: &PgRow) -> (String, Value) {
    match kind {
        Kind::Journal | Kind::Community => unreachable!("not a row read here"),
        Kind::Policy => {
            let h = hex(&r.get::<Vec<u8>, _>("hash"));
            let v = json!({"name": r.get::<String, _>("name"), "version": r.get::<i32, _>("version"), "hash": h});
            (h, v)
        }
        Kind::Model => {
            let h: String = r.get("hash");
            let v = json!({"hash": h, "name": r.get::<String, _>("name"),
                           "format": r.get::<String, _>("format"),
                           "registry_hash": r.get::<String, _>("registry_hash")});
            (h, v)
        }
        Kind::Memo => {
            let id: i64 = r.get("id");
            let v = json!({
                "id": id,
                "subject": r.get::<String, _>("subject"),
                "title": r.get::<String, _>("title"),
                "body": r.get::<Value, _>("body"),
                "grounded": r.get::<bool, _>("grounded"),
                "failures": r.get::<Value, _>("failures"),
                "numbers": r.get::<i32, _>("numbers"),
                "author": r.get::<String, _>("author"),
                "session": r.get::<Option<String>, _>("session"),
                "model": r.get::<Option<String>, _>("model"),
                "agenda_id": r.get::<Option<i64>, _>("agenda_id"),
                "supersedes": r.get::<Option<i64>, _>("supersedes"),
                "created_at": rfc3339(r.get("created_at")),
            });
            (id.to_string(), v)
        }
        Kind::Proposal => {
            let id: i64 = r.get("id");
            let v = json!({
                "id": id,
                "policy_name": r.get::<String, _>("policy_name"),
                "policy_hash": r.get::<Option<String>, _>("policy_hash"),
                "body": r.get::<Value, _>("body"),
                "author": r.get::<String, _>("author"),
                "session": r.get::<Option<String>, _>("session"),
                "model": r.get::<Option<String>, _>("model"),
                "memo_id": r.get::<Option<i64>, _>("memo_id"),
                "screen_id": r.get::<Option<i64>, _>("screen_id"),
                "agenda_id": r.get::<Option<i64>, _>("agenda_id"),
                "evidence": r.get::<Value, _>("evidence"),
                "checks": r.get::<Value, _>("checks"),
                "sim": r.get::<Option<Value>, _>("sim"),
                "warnings": r.get::<Value, _>("warnings"),
                "accepted": r.get::<bool, _>("accepted"),
                "created_at": rfc3339(r.get("created_at")),
            });
            (id.to_string(), v)
        }
    }
}

/// The select, the expression naming a row's ref as text, and the order
/// rows are committed in, for a database-held kind.
fn kind_sql(kind: Kind) -> (&'static str, &'static str, &'static str) {
    match kind {
        Kind::Journal | Kind::Community => unreachable!("not a row read here"),
        Kind::Policy => (
            POLICY_SQL,
            "encode(p.hash, 'hex')",
            "p.loaded_at, p.name, p.version",
        ),
        Kind::Model => (MODEL_SQL, "p.hash", "p.imported_at, p.hash"),
        Kind::Memo => (MEMO_SQL, "p.id::text", "p.created_at, p.id"),
        Kind::Proposal => (PROPOSAL_SQL, "p.id::text", "p.created_at, p.id"),
    }
}

/// A numeric ref (journal seq, memo or proposal id) as the database's
/// bigint: refs past `i64::MAX` parse as records (`RecordRef` takes any
/// u64) but no row can have them.
fn numeric_ref(r: &RecordRef) -> Option<i64> {
    r.reference.parse().ok()
}

/// The condition that finds one row of a database-held kind by its ref
/// (`$1`, text), using the table's key.
fn lookup(kind: Kind) -> &'static str {
    match kind {
        Kind::Journal | Kind::Community => unreachable!("not a row read here"),
        Kind::Policy => "p.hash = decode($1::text, 'hex')",
        Kind::Model => "p.hash = $1::text",
        Kind::Memo | Kind::Proposal => "p.id = ($1::text)::bigint",
    }
}

/// The highest journal seq in any batch on `network` (0 if none).
pub async fn last_journal_seq(pg: &PgPool, network: &str) -> anyhow::Result<i64> {
    Ok(sqlx::query_scalar::<_, Option<i64>>(
        "SELECT max((ranges->'journal'->>1)::bigint) FROM anchor_batches WHERE network = $1",
    )
    .bind(network)
    .fetch_one(pg)
    .await?
    .unwrap_or(0))
}

/// The records the next batch on `network` commits, in order, at most
/// `cap`: journal rows with their bytes above the last seq anchored there,
/// then the policies, models, memos and proposals not in a batch there yet.
pub async fn collect(pg: &PgPool, network: &str, cap: usize) -> anyhow::Result<Vec<NewLeaf>> {
    let mut out = vec![];
    let after = last_journal_seq(pg, network).await?;
    let rows: Vec<(i64, Vec<u8>)> = sqlx::query_as(
        "SELECT seq, raw FROM journal WHERE seq > $1 AND raw IS NOT NULL ORDER BY seq LIMIT $2",
    )
    .bind(after)
    .bind(cap as i64)
    .fetch_all(pg)
    .await?;
    out.extend(rows.into_iter().map(|(seq, raw)| NewLeaf {
        kind: Kind::Journal,
        reference: seq.to_string(),
        content: raw,
    }));
    for kind in [Kind::Policy, Kind::Model, Kind::Memo, Kind::Proposal] {
        let left = cap.saturating_sub(out.len());
        if left == 0 {
            break;
        }
        let (select, reference, order) = kind_sql(kind);
        let sql = format!(
            "{select} WHERE NOT EXISTS (SELECT 1 FROM anchor_leaves l
                 WHERE l.network = $3 AND l.kind = $1 AND l.ref = {reference})
             ORDER BY {order} LIMIT $2"
        );
        let rows = sqlx::query(sqlx::AssertSqlSafe(sql))
            .bind(kind.as_str())
            .bind(left as i64)
            .bind(network)
            .fetch_all(pg)
            .await?;
        out.extend(rows.iter().map(|r| {
            let (reference, v) = row_json(kind, r);
            NewLeaf {
                kind,
                reference,
                content: canonical_json(&v),
            }
        }));
    }
    let left = cap.saturating_sub(out.len());
    out.extend(crate::community_receipts::collect(pg, network, left).await?);
    Ok(out)
}

/// Records not in a batch on `network` yet (what [`collect`] would find
/// without a cap).
pub async fn unbatched(pg: &PgPool, network: &str) -> anyhow::Result<i64> {
    let after = last_journal_seq(pg, network).await?;
    let mut n: i64 =
        sqlx::query_scalar("SELECT count(*) FROM journal WHERE seq > $1 AND raw IS NOT NULL")
            .bind(after)
            .fetch_one(pg)
            .await?;
    for kind in [Kind::Policy, Kind::Model, Kind::Memo, Kind::Proposal] {
        let (_, reference, _) = kind_sql(kind);
        let table = match kind {
            Kind::Policy => "policies",
            Kind::Model => "models",
            Kind::Memo => "memos",
            _ => "proposals",
        };
        let sql = format!(
            "SELECT count(*) FROM {table} p WHERE NOT EXISTS
               (SELECT 1 FROM anchor_leaves l WHERE l.network = $2 AND l.kind = $1 AND l.ref = {reference})"
        );
        let k: i64 = sqlx::query_scalar(sqlx::AssertSqlSafe(sql))
            .bind(kind.as_str())
            .bind(network)
            .fetch_one(pg)
            .await?;
        n += k;
    }
    n += crate::community_receipts::unbatched(pg, network).await?;
    Ok(n)
}

/// Leaves in batches on `network` that haven't landed.
pub async fn unlanded(pg: &PgPool, network: &str) -> anyhow::Result<i64> {
    Ok(sqlx::query_scalar::<_, Option<i64>>(
        "SELECT sum(count)::int8 FROM anchor_batches WHERE state = 'pending' AND network = $1",
    )
    .bind(network)
    .fetch_one(pg)
    .await?
    .unwrap_or(0))
}

/// `{kind: [first ref, last ref]}` over leaves in order.
pub fn ranges(leaves: &[NewLeaf]) -> Value {
    let mut m = serde_json::Map::new();
    for l in leaves {
        let e = m
            .entry(l.kind.as_str())
            .or_insert_with(|| json!([l.reference, l.reference]));
        e[1] = json!(l.reference);
    }
    Value::Object(m)
}

/// Writes a batch and its leaves, `pending`, in one transaction. Fails if
/// any record is already in a batch on `network` (a record is in exactly
/// one per network).
pub async fn create_batch(
    pg: &PgPool,
    leaves: &[NewLeaf],
    network: &str,
    anchor_key: Option<&str>,
) -> anyhow::Result<Batch> {
    anyhow::ensure!(!leaves.is_empty(), "a batch needs at least one record");
    anyhow::ensure!(
        leaves.len() <= MAX_LEAVES,
        "a batch holds at most {MAX_LEAVES} records"
    );
    let hashes: Vec<Hash> = leaves.iter().map(NewLeaf::leaf).collect();
    let root = mb_anchor::root(&hashes).expect("leaves");
    let mut tx = pg.begin().await?;
    let id: i64 =
        sqlx::query_scalar("SELECT nextval(pg_get_serial_sequence('anchor_batches', 'id'))")
            .fetch_one(&mut *tx)
            .await?;
    let memo = mb_anchor::memo_text(&root, id, leaves.len() as u64);
    let row = sqlx::query(sqlx::AssertSqlSafe(format!(
        "INSERT INTO anchor_batches (id, root, count, ranges, memo, network, anchor_key)
         VALUES ($1, $2, $3, $4, $5, $6, $7) RETURNING {BATCH_COLS}"
    )))
    .bind(id)
    .bind(&root[..])
    .bind(leaves.len() as i32)
    .bind(ranges(leaves))
    .bind(&memo)
    .bind(network)
    .bind(anchor_key)
    .fetch_one(&mut *tx)
    .await?;
    let pos: Vec<i32> = (0..leaves.len() as i32).collect();
    let kind: Vec<&str> = leaves.iter().map(|l| l.kind.as_str()).collect();
    let reference: Vec<&str> = leaves.iter().map(|l| l.reference.as_str()).collect();
    let content: Vec<&[u8]> = leaves.iter().map(|l| l.content.as_slice()).collect();
    let leaf: Vec<&[u8]> = hashes.iter().map(|h| &h[..]).collect();
    sqlx::query(
        "INSERT INTO anchor_leaves (batch_id, network, pos, kind, ref, content, leaf)
         SELECT $1, $7, * FROM UNNEST($2::int4[], $3::text[], $4::text[], $5::bytea[], $6::bytea[])",
    )
    .bind(id)
    .bind(&pos)
    .bind(&kind)
    .bind(&reference)
    .bind(&content)
    .bind(&leaf)
    .bind(network)
    .execute(&mut *tx)
    .await?;
    tx.commit().await?;
    Ok(batch_row(&row))
}

/// The oldest batch on `network` that hasn't landed. Another network's
/// pending batches are left alone: they are never sent on this one.
pub async fn pending(pg: &PgPool, network: &str) -> anyhow::Result<Option<Batch>> {
    let r = sqlx::query(sqlx::AssertSqlSafe(format!(
        "SELECT {BATCH_COLS} FROM anchor_batches WHERE state = 'pending' AND network = $1
         ORDER BY id LIMIT 1"
    )))
    .bind(network)
    .fetch_optional(pg)
    .await?;
    Ok(r.as_ref().map(batch_row))
}

pub async fn batch(pg: &PgPool, id: i64) -> anyhow::Result<Option<Batch>> {
    let r = sqlx::query(sqlx::AssertSqlSafe(format!(
        "SELECT {BATCH_COLS} FROM anchor_batches WHERE id = $1"
    )))
    .bind(id)
    .fetch_optional(pg)
    .await?;
    Ok(r.as_ref().map(batch_row))
}

/// Recent batches, newest first.
pub async fn batches(pg: &PgPool, limit: i64) -> anyhow::Result<Vec<Batch>> {
    let rows = sqlx::query(sqlx::AssertSqlSafe(format!(
        "SELECT {BATCH_COLS} FROM anchor_batches ORDER BY id DESC LIMIT $1"
    )))
    .bind(limit)
    .fetch_all(pg)
    .await?;
    Ok(rows.iter().map(batch_row).collect())
}

/// The latest batch on `network`.
pub async fn latest(pg: &PgPool, network: &str) -> anyhow::Result<Option<Batch>> {
    let r = sqlx::query(sqlx::AssertSqlSafe(format!(
        "SELECT {BATCH_COLS} FROM anchor_batches WHERE network = $1 ORDER BY id DESC LIMIT 1"
    )))
    .bind(network)
    .fetch_optional(pg)
    .await?;
    Ok(r.as_ref().map(batch_row))
}

/// The latest landed batch on `network`.
pub async fn last_landed(pg: &PgPool, network: &str) -> anyhow::Result<Option<Batch>> {
    let r = sqlx::query(sqlx::AssertSqlSafe(format!(
        "SELECT {BATCH_COLS} FROM anchor_batches WHERE state = 'landed' AND network = $1
         ORDER BY id DESC LIMIT 1"
    )))
    .bind(network)
    .fetch_optional(pg)
    .await?;
    Ok(r.as_ref().map(batch_row))
}

/// Landed batches on `network` whose block time the node didn't know when
/// they landed, oldest first, at most `limit`.
pub async fn landed_without_time(
    pg: &PgPool,
    network: &str,
    limit: i64,
) -> anyhow::Result<Vec<Batch>> {
    let rows = sqlx::query(sqlx::AssertSqlSafe(format!(
        "SELECT {BATCH_COLS} FROM anchor_batches
         WHERE state = 'landed' AND network = $1 AND block_time IS NULL AND slot IS NOT NULL
         ORDER BY id LIMIT $2"
    )))
    .bind(network)
    .bind(limit)
    .fetch_all(pg)
    .await?;
    Ok(rows.iter().map(batch_row).collect())
}

/// Fills in a landed batch's block time, once (the only change a landed
/// batch allows: NULL → a value). False if it had one already.
pub async fn fill_block_time(
    pg: &PgPool,
    id: i64,
    block_time: DateTime<Utc>,
) -> anyhow::Result<bool> {
    let r = sqlx::query(
        "UPDATE anchor_batches SET block_time = $2
         WHERE id = $1 AND state = 'landed' AND block_time IS NULL",
    )
    .bind(id)
    .bind(block_time)
    .execute(pg)
    .await?;
    Ok(r.rows_affected() > 0)
}

/// Records an attempt before it is sent: its signature and the last block
/// height it can land at, so a restart can look it up.
pub async fn mark_sent(
    pg: &PgPool,
    id: i64,
    signature: &str,
    valid_until: u64,
    anchor_key: &str,
) -> anyhow::Result<()> {
    sqlx::query(
        "UPDATE anchor_batches SET signature = $2, valid_until = $3, anchor_key = $4,
           attempts = attempts + 1, sent_at = now(), last_error = NULL
         WHERE id = $1 AND state = 'pending'",
    )
    .bind(id)
    .bind(signature)
    .bind(valid_until as i64)
    .bind(anchor_key)
    .execute(pg)
    .await?;
    Ok(())
}

/// The batch's transaction `signature` landed.
pub async fn mark_landed(
    pg: &PgPool,
    id: i64,
    signature: &str,
    slot: u64,
    block_time: Option<DateTime<Utc>>,
) -> anyhow::Result<bool> {
    let r = sqlx::query(
        "UPDATE anchor_batches SET state = 'landed', signature = $2, slot = $3, block_time = $4,
           landed_at = now(), last_error = NULL
         WHERE id = $1 AND state = 'pending'",
    )
    .bind(id)
    .bind(signature)
    .bind(slot as i64)
    .bind(block_time)
    .execute(pg)
    .await?;
    Ok(r.rows_affected() > 0)
}

/// Why the latest attempt didn't land (or wasn't made).
pub async fn note_error(pg: &PgPool, id: i64, error: &str) -> anyhow::Result<()> {
    sqlx::query("UPDATE anchor_batches SET last_error = $2 WHERE id = $1")
        .bind(id)
        .bind(error)
        .execute(pg)
        .await?;
    Ok(())
}

/// Where a record was committed: (batch, position, committed bytes). In
/// batches on several networks: a landed one on `prefer` first, then any
/// landed one, then a pending one, then a failed one (newest first within
/// each).
pub async fn leaf_of(
    pg: &PgPool,
    r: &RecordRef,
    prefer: &str,
) -> anyhow::Result<Option<(i64, i32, Vec<u8>)>> {
    Ok(sqlx::query_as(
        "SELECT l.batch_id, l.pos, l.content FROM anchor_leaves l
           JOIN anchor_batches b ON b.id = l.batch_id
         WHERE l.kind = $1 AND l.ref = $2
         ORDER BY (b.state = 'landed' AND b.network = $3) DESC,
                  (b.state = 'landed') DESC,
                  (b.state = 'pending') DESC,
                  b.id DESC
         LIMIT 1",
    )
    .bind(r.kind.as_str())
    .bind(&r.reference)
    .bind(prefer)
    .fetch_optional(pg)
    .await?)
}

/// A batch's leaf hashes, in order.
pub async fn batch_leaves(pg: &PgPool, id: i64) -> anyhow::Result<Vec<Hash>> {
    let rows: Vec<(Vec<u8>,)> =
        sqlx::query_as("SELECT leaf FROM anchor_leaves WHERE batch_id = $1 ORDER BY pos")
            .bind(id)
            .fetch_all(pg)
            .await?;
    rows.into_iter()
        .map(|(l,)| {
            l.try_into()
                .map_err(|_| anyhow::anyhow!("a stored leaf is not 32 bytes"))
        })
        .collect()
}

/// The proof for a committed record and its batch (chosen as [`leaf_of`]
/// says, preferring network `prefer`); `None` if the record is in no batch.
pub async fn proof(
    pg: &PgPool,
    r: &RecordRef,
    prefer: &str,
) -> anyhow::Result<Option<(Proof, Batch)>> {
    let Some((id, pos, content)) = leaf_of(pg, r, prefer).await? else {
        return Ok(None);
    };
    let b = batch(pg, id)
        .await?
        .ok_or_else(|| anyhow::anyhow!("leaf without its batch"))?;
    let leaves = batch_leaves(pg, id).await?;
    let mut p = mb_anchor::prove(&leaves, pos as usize, r, &content, id, &b.network);
    p.anchor_key = b.anchor_key.clone();
    if b.state == "landed"
        && let (Some(signature), Some(slot)) = (&b.signature, b.slot)
    {
        p.landing = Some(Landing {
            signature: signature.clone(),
            slot: slot as u64,
            block_time: b.block_time.map(|t| t.timestamp()),
        });
    }
    Ok(Some((p, b)))
}

/// A record's bytes now, as they would be committed.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Current {
    /// No such record in the database.
    Missing,
    /// A journal row copied before Phase 8: no bytes kept, never anchored.
    NoBytes,
    Bytes(Vec<u8>),
}

/// What `r` would commit to now: compared with a leaf's stored content, it
/// tells whether the database still holds what was anchored. A numeric ref
/// past `i64::MAX` is no row: `Missing`.
pub async fn current_content(pg: &PgPool, r: &RecordRef) -> anyhow::Result<Current> {
    if matches!(r.kind, Kind::Journal | Kind::Memo | Kind::Proposal) && numeric_ref(r).is_none() {
        return Ok(Current::Missing);
    }
    if r.kind == Kind::Community {
        return crate::community_receipts::current(pg, r).await;
    }
    if r.kind == Kind::Journal {
        let seq: i64 = r.reference.parse()?;
        let row: Option<(Option<Vec<u8>>,)> =
            sqlx::query_as("SELECT raw FROM journal WHERE seq = $1")
                .bind(seq)
                .fetch_optional(pg)
                .await?;
        return Ok(match row {
            None => Current::Missing,
            Some((None,)) => Current::NoBytes,
            Some((Some(b),)) => Current::Bytes(b),
        });
    }
    let (select, _, _) = kind_sql(r.kind);
    let row = sqlx::query(sqlx::AssertSqlSafe(format!(
        "{select} WHERE {}",
        lookup(r.kind)
    )))
    .bind(&r.reference)
    .fetch_optional(pg)
    .await?;
    Ok(match row {
        None => Current::Missing,
        Some(row) => Current::Bytes(canonical_json(&row_json(r.kind, &row).1)),
    })
}

/// What a record is, in a few fields, for people and agents reading a
/// proof. For a policy version, also its first intent (the first trade it
/// decided), so "committed before it traded" can be checked.
pub async fn about(pg: &PgPool, r: &RecordRef) -> anyhow::Result<Option<Value>> {
    if matches!(r.kind, Kind::Journal | Kind::Memo | Kind::Proposal) && numeric_ref(r).is_none() {
        return Ok(None);
    }
    Ok(match r.kind {
        Kind::Community => crate::community_receipts::about(pg, r).await?,
        Kind::Journal => {
            let seq: i64 = r.reference.parse()?;
            sqlx::query("SELECT kind, at, policy FROM journal WHERE seq = $1")
                .bind(seq)
                .fetch_optional(pg)
                .await?
                .map(|x| {
                    json!({"kind": x.get::<String, _>("kind"), "at": x.get::<DateTime<Utc>, _>("at"),
                           "policy": x.get::<Option<String>, _>("policy")})
                })
        }
        Kind::Policy => {
            let row = sqlx::query(sqlx::AssertSqlSafe(format!(
                "{POLICY_SQL} WHERE {}",
                lookup(Kind::Policy)
            )))
            .bind(&r.reference)
            .fetch_optional(pg)
            .await?;
            match row {
                None => None,
                Some(x) => {
                    let name: String = x.get("name");
                    let first: Option<(i64, DateTime<Utc>)> = sqlx::query_as(
                        "SELECT seq, at FROM journal WHERE kind = 'intent' AND policy = $1
                           AND record->>'policy_hash' = $2 ORDER BY seq LIMIT 1",
                    )
                    .bind(&name)
                    .bind(&r.reference)
                    .fetch_optional(pg)
                    .await?;
                    Some(json!({
                        "name": name, "version": x.get::<i32, _>("version"),
                        "loaded_at": x.get::<DateTime<Utc>, _>("loaded_at"),
                        "first_intent": first.map(|(seq, at)| json!({"seq": seq, "decided_at": at})),
                    }))
                }
            }
        }
        Kind::Model => sqlx::query(sqlx::AssertSqlSafe(format!(
            "{MODEL_SQL} WHERE {}",
            lookup(Kind::Model)
        )))
        .bind(&r.reference)
        .fetch_optional(pg)
        .await?
        .map(|x| {
            json!({"name": x.get::<String, _>("name"), "format": x.get::<String, _>("format"),
                       "imported_at": x.get::<DateTime<Utc>, _>("imported_at")})
        }),
        Kind::Memo => sqlx::query(sqlx::AssertSqlSafe(format!(
            "{MEMO_SQL} WHERE {}",
            lookup(Kind::Memo)
        )))
        .bind(&r.reference)
        .fetch_optional(pg)
        .await?
        .map(|x| {
            json!({"subject": x.get::<String, _>("subject"), "title": x.get::<String, _>("title"),
                       "author": x.get::<String, _>("author"),
                       "created_at": x.get::<DateTime<Utc>, _>("created_at")})
        }),
        Kind::Proposal => sqlx::query(sqlx::AssertSqlSafe(format!(
            "{PROPOSAL_SQL} WHERE {}",
            lookup(Kind::Proposal)
        )))
        .bind(&r.reference)
        .fetch_optional(pg)
        .await?
        .map(|x| {
            json!({"policy_name": x.get::<String, _>("policy_name"),
                       "author": x.get::<String, _>("author"),
                       "accepted": x.get::<bool, _>("accepted"),
                       "created_at": x.get::<DateTime<Utc>, _>("created_at")})
        }),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ranges_name_the_first_and_last_record_of_each_kind() {
        let l = |k, r: &str| NewLeaf {
            kind: k,
            reference: r.into(),
            content: vec![],
        };
        let r = ranges(&[
            l(Kind::Journal, "7"),
            l(Kind::Journal, "8"),
            l(Kind::Journal, "12"),
            l(Kind::Memo, "3"),
        ]);
        assert_eq!(r, json!({"journal": ["7", "12"], "memo": ["3", "3"]}));
    }
}

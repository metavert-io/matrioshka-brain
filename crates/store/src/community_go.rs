//! "Ask, share, reach" (migration 9026): the owner's pump.fun bounties, who
//! opened each shared answer (keyed hashes only, never an address), and the
//! brain's confirmations to pump.fun's bounties API with every try. The rules
//! live in `mb_service::community::go`; this module only reads and writes.
//! Times and days are passed in (the service's clock).

use chrono::{DateTime, NaiveDate, Utc};
use serde::Serialize;
use serde_json::Value;
use sqlx::PgPool;

// ---- bounties ----

#[derive(Clone, Debug, PartialEq, Serialize, sqlx::FromRow)]
pub struct Bounty {
    pub task_id: String,
    pub visitors: i32,
    pub min_stake: Option<f64>,
    pub since: DateTime<Utc>,
    pub link: Option<String>,
    pub state: String,
    pub added_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
    pub check_state: String,
    pub checked_at: Option<DateTime<Utc>>,
    pub check_status: Option<i32>,
    pub title: Option<String>,
    pub ends_at: Option<DateTime<Utc>>,
    pub details: Option<Value>,
}

const BOUNTY_COLS: &str = "task_id, visitors, min_stake, since, link, state, added_at, updated_at, \
     check_state, checked_at, check_status, title, ends_at, details";

/// A bounty to add.
#[derive(Clone, Debug)]
pub struct NewBounty<'a> {
    pub task_id: &'a str,
    pub visitors: i32,
    pub min_stake: Option<f64>,
    pub since: DateTime<Utc>,
    pub link: Option<&'a str>,
    pub now: DateTime<Utc>,
}

/// What pump.fun said about a bounty when it was looked up.
#[derive(Clone, Debug, Default)]
pub struct Checked {
    /// `found`, `not_found` or `failed`.
    pub state: String,
    pub status: Option<i32>,
    pub title: Option<String>,
    pub ends_at: Option<DateTime<Utc>>,
    pub details: Option<Value>,
    pub evidence: Option<Vec<u8>>,
}

/// Adds a bounty, or (one added before, even removed) sets it again: its
/// count, minimum, start and link, and live.
pub async fn add_bounty(pg: &PgPool, b: &NewBounty<'_>) -> anyhow::Result<Bounty> {
    Ok(sqlx::query_as(sqlx::AssertSqlSafe(format!(
        "INSERT INTO community_go_bounties (task_id, visitors, min_stake, since, link, state, added_at, updated_at)
         VALUES ($1, $2, $3, $4, $5, 'live', $6, $6)
         ON CONFLICT (task_id) DO UPDATE SET visitors = $2, min_stake = $3, since = $4,
             link = coalesce($5, community_go_bounties.link), state = 'live', updated_at = $6
         RETURNING {BOUNTY_COLS}"
    )))
    .bind(b.task_id)
    .bind(b.visitors)
    .bind(b.min_stake)
    .bind(b.since)
    .bind(b.link)
    .bind(b.now)
    .fetch_one(pg)
    .await?)
}

/// Records what pump.fun said about a bounty. A lookup that failed (it
/// couldn't be made now: a 429 or 5xx, no answer, the minute's calls used
/// up) never replaces pump.fun's earlier confirmation: a bounty it found
/// stays found, so re-adding one to change its count never switches it off.
pub async fn set_checked(
    pg: &PgPool,
    task_id: &str,
    c: &Checked,
    now: DateTime<Utc>,
) -> anyhow::Result<()> {
    sqlx::query(
        "UPDATE community_go_bounties SET check_state = $2, check_status = $3, checked_at = $4,
                title = coalesce($5, title), ends_at = coalesce($6, ends_at),
                details = coalesce($7, details), evidence = coalesce($8, evidence)
         WHERE task_id = $1 AND NOT ($2 = 'failed' AND check_state = 'found')",
    )
    .bind(task_id)
    .bind(&c.state)
    .bind(c.status)
    .bind(now)
    .bind(&c.title)
    .bind(c.ends_at)
    .bind(&c.details)
    .bind(&c.evidence)
    .execute(pg)
    .await?;
    Ok(())
}

pub async fn bounty(pg: &PgPool, task_id: &str) -> anyhow::Result<Option<Bounty>> {
    Ok(sqlx::query_as(sqlx::AssertSqlSafe(format!(
        "SELECT {BOUNTY_COLS} FROM community_go_bounties WHERE task_id = $1"
    )))
    .bind(task_id)
    .fetch_optional(pg)
    .await?)
}

/// Bounties, newest first (removed ones only when asked).
pub async fn bounties(pg: &PgPool, removed_too: bool) -> anyhow::Result<Vec<Bounty>> {
    Ok(sqlx::query_as(sqlx::AssertSqlSafe(format!(
        "SELECT {BOUNTY_COLS} FROM community_go_bounties
         WHERE $1 OR state <> 'removed' ORDER BY added_at DESC, task_id"
    )))
    .bind(removed_too)
    .fetch_all(pg)
    .await?)
}

/// Sets a bounty's state (`live`, `paused`, `removed`); false when there is
/// none. Removing one cancels its confirmations not yet sent.
pub async fn set_bounty_state(
    pg: &PgPool,
    task_id: &str,
    state: &str,
    now: DateTime<Utc>,
) -> anyhow::Result<bool> {
    let mut tx = pg.begin().await?;
    let n = sqlx::query(
        "UPDATE community_go_bounties SET state = $2, updated_at = $3 WHERE task_id = $1",
    )
    .bind(task_id)
    .bind(state)
    .bind(now)
    .execute(&mut *tx)
    .await?
    .rows_affected();
    if n > 0 && state == "removed" {
        sqlx::query(
            "UPDATE community_go_attestations SET state = 'cancelled', why = 'bounty_removed',
                    next_at = NULL, updated_at = $2
             WHERE task_id = $1 AND state IN ('waiting', 'pending')",
        )
        .bind(task_id)
        .bind(now)
        .execute(&mut *tx)
        .await?;
    }
    tx.commit().await?;
    Ok(n > 0)
}

// ---- shares and visits ----

/// A share as reach counting reads it.
#[derive(Clone, Debug, PartialEq, sqlx::FromRow)]
pub struct ShareInfo {
    pub id: String,
    pub wallet: String,
    pub created_at: DateTime<Utc>,
    /// An answer from Ask (not a strategy-lab replay).
    pub answer: bool,
}

pub async fn share_info(pg: &PgPool, id: &str) -> anyhow::Result<Option<ShareInfo>> {
    Ok(sqlx::query_as(
        "SELECT id, wallet, created_at,
                (turn IS NOT NULL AND snapshot->>'kind' IS DISTINCT FROM 'lab') AS answer
         FROM community_shares WHERE id = $1",
    )
    .bind(id)
    .fetch_optional(pg)
    .await?)
}

/// Keeps the sharer's own visitor hash for a share.
pub async fn set_sharer(
    pg: &PgPool,
    share: &str,
    visitor: &[u8],
    at: DateTime<Utc>,
) -> anyhow::Result<()> {
    sqlx::query(
        "INSERT INTO community_go_sharers (share, visitor, at)
         SELECT $1, $2, $3 WHERE EXISTS (SELECT 1 FROM community_shares WHERE id = $1)
         ON CONFLICT (share) DO NOTHING",
    )
    .bind(share)
    .bind(visitor)
    .bind(at)
    .execute(pg)
    .await?;
    Ok(())
}

pub async fn sharer(pg: &PgPool, share: &str) -> anyhow::Result<Option<Vec<u8>>> {
    Ok(
        sqlx::query_scalar("SELECT visitor FROM community_go_sharers WHERE share = $1")
            .bind(share)
            .fetch_optional(pg)
            .await?,
    )
}

/// What recording a visit came to.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Visit {
    /// A new person for this share.
    Counted,
    /// This person opened it before.
    Again,
    /// This address counted toward its day's shares already.
    DayCap,
    /// The share isn't there.
    NoShare,
}

/// Records that `visitor` (the share's hash of the address) opened `share`,
/// unless they did before or `day_visitor` (the day's hash of the address)
/// has counted toward `per_day` shares on `day` already. One transaction:
/// the day's count goes up only with a new visit.
pub async fn record_visit(
    pg: &PgPool,
    share: &str,
    visitor: &[u8],
    day: NaiveDate,
    day_visitor: &[u8],
    per_day: i32,
    at: DateTime<Utc>,
) -> anyhow::Result<Visit> {
    let mut tx = pg.begin().await?;
    let exists: bool =
        sqlx::query_scalar("SELECT EXISTS (SELECT 1 FROM community_shares WHERE id = $1)")
            .bind(share)
            .fetch_one(&mut *tx)
            .await?;
    if !exists {
        return Ok(Visit::NoShare);
    }
    let new = sqlx::query(
        "INSERT INTO community_go_visits (share, visitor, at) VALUES ($1, $2, $3)
         ON CONFLICT (share, visitor) DO NOTHING",
    )
    .bind(share)
    .bind(visitor)
    .bind(at)
    .execute(&mut *tx)
    .await?
    .rows_affected()
        > 0;
    if !new {
        return Ok(Visit::Again);
    }
    let counted: Option<i32> = sqlx::query_scalar(
        "INSERT INTO community_go_visitor_days (day, visitor, shares) VALUES ($1, $2, 1)
         ON CONFLICT (day, visitor) DO UPDATE SET shares = community_go_visitor_days.shares + 1
           WHERE community_go_visitor_days.shares < $3
         RETURNING shares",
    )
    .bind(day)
    .bind(day_visitor)
    .bind(per_day)
    .fetch_optional(&mut *tx)
    .await?;
    if counted.is_none() || per_day < 1 {
        // Rolled back: the visit isn't kept.
        return Ok(Visit::DayCap);
    }
    tx.commit().await?;
    Ok(Visit::Counted)
}

/// People who opened `share`.
pub async fn visitors(pg: &PgPool, share: &str) -> anyhow::Result<i64> {
    Ok(
        sqlx::query_scalar("SELECT count(*) FROM community_go_visits WHERE share = $1")
            .bind(share)
            .fetch_one(pg)
            .await?,
    )
}

/// People who opened each of `shares`.
pub async fn visitors_of(pg: &PgPool, shares: &[String]) -> anyhow::Result<Vec<(String, i64)>> {
    Ok(sqlx::query_as(
        "SELECT share, count(*) FROM community_go_visits WHERE share = ANY($1) GROUP BY share",
    )
    .bind(shares)
    .fetch_all(pg)
    .await?)
}

/// Whether share `$share` still counts toward a bounty at `$now`: one that
/// isn't removed, past its end, or one pump.fun said it doesn't have (a
/// paused one may be resumed, an unchecked one confirmed) and that it was
/// made at or after.
const IN_PLAY: &str = "EXISTS (SELECT 1 FROM community_shares s JOIN community_go_bounties b
                ON s.created_at >= b.since AND b.state <> 'removed'
               AND b.check_state <> 'not_found'
               AND (b.ends_at IS NULL OR b.ends_at > $2)
             WHERE s.id = $share)";

/// What [`prune`] deleted.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Pruned {
    pub visits: u64,
    pub days: u64,
    pub sharers: u64,
}

/// Deletes visits and sharers' hashes from before `before`, except those of
/// a share still in play (one that counts toward a bounty not removed or
/// ended: its visits keep anyone being counted twice, its sharer's hash
/// keeps their own visits out), and day counts from before `days_before`.
pub async fn prune(
    pg: &PgPool,
    before: DateTime<Utc>,
    days_before: NaiveDate,
    now: DateTime<Utc>,
) -> anyhow::Result<Pruned> {
    let in_play = |col: &str| IN_PLAY.replace("$share", col);
    let visits = sqlx::query(sqlx::AssertSqlSafe(format!(
        "DELETE FROM community_go_visits v WHERE v.at < $1 AND NOT {}",
        in_play("v.share")
    )))
    .bind(before)
    .bind(now)
    .execute(pg)
    .await?
    .rows_affected();
    let sharers = sqlx::query(sqlx::AssertSqlSafe(format!(
        "DELETE FROM community_go_sharers h WHERE h.at < $1 AND NOT {}",
        in_play("h.share")
    )))
    .bind(before)
    .bind(now)
    .execute(pg)
    .await?
    .rows_affected();
    let days = sqlx::query("DELETE FROM community_go_visitor_days WHERE day < $1")
        .bind(days_before)
        .execute(pg)
        .await?
        .rows_affected();
    Ok(Pruned {
        visits,
        days,
        sharers,
    })
}

/// A share that reached a bounty's count, with no confirmation for it yet.
#[derive(Clone, Debug, PartialEq, sqlx::FromRow)]
pub struct Crossed {
    pub share: String,
    pub wallet: String,
    pub visitors: i64,
}

/// Shares made at or after the bounty's `since` (answers only) that `need`
/// or more people opened, whose wallet has no confirmation for the bounty
/// under way or made, and none for the share itself (one that removing the
/// bounty cancelled doesn't count: [`add_attestation`] brings it back): one
/// per wallet (its oldest), oldest first.
pub async fn crossed(
    pg: &PgPool,
    task_id: &str,
    since: DateTime<Utc>,
    need: i32,
    limit: i64,
) -> anyhow::Result<Vec<Crossed>> {
    Ok(sqlx::query_as(
        "SELECT share, wallet, visitors FROM (
           SELECT DISTINCT ON (s.wallet) s.id AS share, s.wallet, v.n AS visitors, s.created_at
           FROM community_shares s
           JOIN (SELECT share, count(*) AS n FROM community_go_visits GROUP BY share) v ON v.share = s.id
           WHERE s.created_at >= $2 AND v.n >= $3
             AND s.turn IS NOT NULL AND s.snapshot->>'kind' IS DISTINCT FROM 'lab'
             AND NOT EXISTS (SELECT 1 FROM community_go_attestations a
                             WHERE a.task_id = $1 AND a.share = s.id
                               AND NOT (a.state = 'cancelled' AND a.why = 'bounty_removed'))
             AND NOT EXISTS (SELECT 1 FROM community_go_attestations a
                             WHERE a.task_id = $1 AND a.wallet = s.wallet
                               AND a.state IN ('waiting', 'pending', 'sending', 'verified'))
           ORDER BY s.wallet, s.created_at, s.id
         ) x ORDER BY created_at, share LIMIT $4",
    )
    .bind(task_id)
    .bind(since)
    .bind(need)
    .bind(limit)
    .fetch_all(pg)
    .await?)
}

// ---- attestations ----

#[derive(Clone, Debug, PartialEq, Serialize, sqlx::FromRow)]
pub struct Attestation {
    pub id: i64,
    pub task_id: String,
    pub wallet: String,
    pub share: String,
    pub idem: String,
    pub visitors: i32,
    pub state: String,
    pub why: Option<String>,
    pub tries: i32,
    pub next_at: Option<DateTime<Utc>>,
    pub created_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
    pub sent_at: Option<DateTime<Utc>>,
    pub verified_at: Option<DateTime<Utc>>,
    pub already: Option<bool>,
    pub last_status: Option<i32>,
    pub last_error: Option<String>,
}

const ATT_COLS: &str = "id, task_id, wallet, share, idem, visitors, state, why, tries, next_at, \
     created_at, updated_at, sent_at, verified_at, already, last_status, last_error";

/// An attestation to make: `pending` (send at `next_at`) or `waiting` (the
/// wallet looked at again at `next_at`, `why`).
#[derive(Clone, Debug)]
pub struct NewAttestation<'a> {
    pub task_id: &'a str,
    pub wallet: &'a str,
    pub share: &'a str,
    pub idem: &'a str,
    pub visitors: i32,
    pub state: &'a str,
    pub why: Option<&'a str>,
    pub next_at: DateTime<Utc>,
    pub now: DateTime<Utc>,
}

/// Makes an attestation unless the share has one for the bounty, or the
/// wallet one under way or made: its id, or `None`. One that removing the
/// bounty cancelled (the same share, so the same idempotency key) is
/// brought back instead, as new: its tries start again (those made stay in
/// its attempts).
pub async fn add_attestation(pg: &PgPool, a: &NewAttestation<'_>) -> anyhow::Result<Option<i64>> {
    let back: Option<i64> = sqlx::query_scalar(
        "UPDATE community_go_attestations x
            SET wallet = $2, visitors = $5, state = $6, why = $7, next_at = $8, tries = 0,
                updated_at = $9
          WHERE x.idem = $4 AND x.task_id = $1 AND x.share = $3
            AND x.state = 'cancelled' AND x.why = 'bounty_removed'
            AND EXISTS (SELECT 1 FROM community_shares WHERE id = $3)
            AND NOT EXISTS (SELECT 1 FROM community_go_attestations y
                            WHERE y.task_id = $1 AND y.wallet = $2
                              AND y.state IN ('waiting', 'pending', 'sending', 'verified'))
          RETURNING x.id",
    )
    .bind(a.task_id)
    .bind(a.wallet)
    .bind(a.share)
    .bind(a.idem)
    .bind(a.visitors)
    .bind(a.state)
    .bind(a.why)
    .bind(a.next_at)
    .bind(a.now)
    .fetch_optional(pg)
    .await?;
    if back.is_some() {
        return Ok(back);
    }
    Ok(sqlx::query_scalar(
        "INSERT INTO community_go_attestations
             (task_id, wallet, share, idem, visitors, state, why, next_at, created_at, updated_at)
         SELECT $1, $2, $3, $4, $5, $6, $7, $8, $9, $9
         WHERE EXISTS (SELECT 1 FROM community_shares WHERE id = $3)
         ON CONFLICT DO NOTHING RETURNING id",
    )
    .bind(a.task_id)
    .bind(a.wallet)
    .bind(a.share)
    .bind(a.idem)
    .bind(a.visitors)
    .bind(a.state)
    .bind(a.why)
    .bind(a.next_at)
    .bind(a.now)
    .fetch_optional(pg)
    .await?)
}

pub async fn attestation(pg: &PgPool, id: i64) -> anyhow::Result<Option<Attestation>> {
    Ok(sqlx::query_as(sqlx::AssertSqlSafe(format!(
        "SELECT {ATT_COLS} FROM community_go_attestations WHERE id = $1"
    )))
    .bind(id)
    .fetch_optional(pg)
    .await?)
}

/// Attestations, newest first: of one bounty, or all.
pub async fn attestations(
    pg: &PgPool,
    task_id: Option<&str>,
    limit: i64,
) -> anyhow::Result<Vec<Attestation>> {
    Ok(sqlx::query_as(sqlx::AssertSqlSafe(format!(
        "SELECT {ATT_COLS} FROM community_go_attestations
         WHERE $1::text IS NULL OR task_id = $1 ORDER BY id DESC LIMIT $2"
    )))
    .bind(task_id)
    .bind(limit)
    .fetch_all(pg)
    .await?)
}

/// A wallet's attestations (the sharer's own list).
pub async fn attestations_of_wallet(pg: &PgPool, wallet: &str) -> anyhow::Result<Vec<Attestation>> {
    Ok(sqlx::query_as(sqlx::AssertSqlSafe(format!(
        "SELECT {ATT_COLS} FROM community_go_attestations WHERE wallet = $1 ORDER BY id DESC LIMIT 500"
    )))
    .bind(wallet)
    .fetch_all(pg)
    .await?)
}

/// Each bounty's attestations by state.
pub async fn counts_by_state(pg: &PgPool) -> anyhow::Result<Vec<(String, String, i64)>> {
    Ok(sqlx::query_as(
        "SELECT task_id, state, count(*) FROM community_go_attestations GROUP BY task_id, state",
    )
    .fetch_all(pg)
    .await?)
}

/// Shares counting toward each bounty (made since it and opened at least
/// once) and how many reached its count: `(task, shares, reached)`.
pub async fn reach_counts(pg: &PgPool) -> anyhow::Result<Vec<(String, i64, i64)>> {
    Ok(sqlx::query_as(
        "SELECT b.task_id, count(v.share), count(v.share) FILTER (WHERE v.n >= b.visitors)
         FROM community_go_bounties b
         LEFT JOIN (SELECT vv.share, count(*) AS n, min(s.created_at) AS created_at
                    FROM community_go_visits vv JOIN community_shares s ON s.id = vv.share
                    GROUP BY vv.share) v ON v.created_at >= b.since
         GROUP BY b.task_id",
    )
    .fetch_all(pg)
    .await?)
}

/// A bounty `b` that counts at `$1` (`now`), as `go::live` says: live,
/// pump.fun confirmed it exists, not past its end.
const COUNTS_NOW: &str =
    "b.state = 'live' AND b.check_state = 'found' AND (b.ends_at IS NULL OR b.ends_at > $1)";

/// Attestations in `state` due at `now` whose bounty counts now (see
/// [`COUNTS_NOW`]; filtered before the limit, so those of paused or ended
/// bounties never take the places of live ones), oldest first.
async fn due(
    pg: &PgPool,
    state: &str,
    now: DateTime<Utc>,
    limit: i64,
) -> anyhow::Result<Vec<Attestation>> {
    let cols = ATT_COLS
        .split(", ")
        .map(|c| format!("a.{}", c.trim()))
        .collect::<Vec<_>>()
        .join(", ");
    Ok(sqlx::query_as(sqlx::AssertSqlSafe(format!(
        "SELECT {cols} FROM community_go_attestations a
         JOIN community_go_bounties b ON b.task_id = a.task_id AND {COUNTS_NOW}
         WHERE a.state = $3 AND a.next_at <= $1 ORDER BY a.next_at, a.id LIMIT $2"
    )))
    .bind(now)
    .bind(limit)
    .bind(state)
    .fetch_all(pg)
    .await?)
}

/// `waiting` attestations to look at again (due at `now`) whose bounty
/// counts now, oldest first.
pub async fn due_waiting(
    pg: &PgPool,
    now: DateTime<Utc>,
    limit: i64,
) -> anyhow::Result<Vec<Attestation>> {
    due(pg, "waiting", now, limit).await
}

/// `pending` attestations due at `now` whose bounty counts now, oldest
/// first.
pub async fn due_pending(
    pg: &PgPool,
    now: DateTime<Utc>,
    limit: i64,
) -> anyhow::Result<Vec<Attestation>> {
    due(pg, "pending", now, limit).await
}

/// A waiting attestation becomes pending (now), or waits until `next_at`
/// with `why`.
pub async fn set_waiting(
    pg: &PgPool,
    id: i64,
    eligible: bool,
    why: Option<&str>,
    next_at: DateTime<Utc>,
    now: DateTime<Utc>,
) -> anyhow::Result<()> {
    sqlx::query(
        "UPDATE community_go_attestations
            SET state = CASE WHEN $2 THEN 'pending' ELSE 'waiting' END, why = $3, next_at = $4, updated_at = $5
          WHERE id = $1 AND state = 'waiting'",
    )
    .bind(id)
    .bind(eligible)
    .bind(why)
    .bind(next_at)
    .bind(now)
    .execute(pg)
    .await?;
    Ok(())
}

/// Claims a pending attestation for sending, if its share is still there
/// (one taken down meanwhile is cancelled): whether it was claimed.
pub async fn claim(pg: &PgPool, id: i64, now: DateTime<Utc>) -> anyhow::Result<bool> {
    let mut tx = pg.begin().await?;
    // The share's row is locked while it is claimed: a take-down at the same
    // moment waits, then finds it `sending`.
    let there: Option<String> =
        sqlx::query_scalar("SELECT s.id FROM community_go_attestations a JOIN community_shares s ON s.id = a.share WHERE a.id = $1 FOR SHARE OF s")
            .bind(id)
            .fetch_optional(&mut *tx)
            .await?;
    if there.is_none() {
        sqlx::query(
            "UPDATE community_go_attestations SET state = 'cancelled', why = 'taken_down',
                    next_at = NULL, updated_at = $2
             WHERE id = $1 AND state IN ('waiting', 'pending')",
        )
        .bind(id)
        .bind(now)
        .execute(&mut *tx)
        .await?;
        tx.commit().await?;
        return Ok(false);
    }
    let n = sqlx::query(
        "UPDATE community_go_attestations SET state = 'sending', tries = tries + 1, updated_at = $2
         WHERE id = $1 AND state = 'pending'",
    )
    .bind(id)
    .bind(now)
    .execute(&mut *tx)
    .await?
    .rows_affected();
    tx.commit().await?;
    Ok(n > 0)
}

/// How a try ended.
#[derive(Clone, Debug)]
pub struct Outcome<'a> {
    /// `verified`, `pending` (tried again at `next_at`) or `failed`.
    pub state: &'a str,
    pub next_at: Option<DateTime<Utc>>,
    pub verified_at: Option<DateTime<Utc>>,
    pub already: Option<bool>,
    pub status: Option<i32>,
    /// The attempt's outcome word (`verified`, `already`, `rate_limited`, …).
    pub outcome: &'a str,
    pub error: Option<&'a str>,
    pub ms: Option<i32>,
    pub now: DateTime<Utc>,
}

/// Records a try (its attempt row) and the attestation's new state.
pub async fn record_try(pg: &PgPool, id: i64, o: &Outcome<'_>) -> anyhow::Result<()> {
    let mut tx = pg.begin().await?;
    sqlx::query(
        "INSERT INTO community_go_attempts (attestation, at, status, outcome, detail, ms)
         VALUES ($1, $2, $3, $4, $5, $6)",
    )
    .bind(id)
    .bind(o.now)
    .bind(o.status)
    .bind(o.outcome)
    .bind(o.error)
    .bind(o.ms)
    .execute(&mut *tx)
    .await?;
    sqlx::query(
        "UPDATE community_go_attestations
            SET state = $2, next_at = $3, verified_at = coalesce($4, verified_at),
                already = coalesce($5, already), last_status = $6, last_error = $7,
                sent_at = coalesce(sent_at, $8), updated_at = $8,
                why = CASE WHEN $2 = 'verified' THEN NULL ELSE why END
          WHERE id = $1",
    )
    .bind(id)
    .bind(o.state)
    .bind(o.next_at)
    .bind(o.verified_at)
    .bind(o.already)
    .bind(o.status)
    .bind(o.error)
    .bind(o.now)
    .execute(&mut *tx)
    .await?;
    tx.commit().await?;
    Ok(())
}

/// A claimed attestation not sent after all (today's calls used up): back
/// to pending, its try given back.
pub async fn unclaim(pg: &PgPool, id: i64, now: DateTime<Utc>) -> anyhow::Result<()> {
    sqlx::query(
        "UPDATE community_go_attestations SET state = 'pending', tries = greatest(tries - 1, 0),
                updated_at = $2
         WHERE id = $1 AND state = 'sending'",
    )
    .bind(id)
    .bind(now)
    .execute(pg)
    .await?;
    Ok(())
}

/// Attestations left `sending` since before `before` (the brain stopped
/// mid-call) go back to pending: the idempotency key makes a second send
/// safe.
pub async fn recover_sending(
    pg: &PgPool,
    before: DateTime<Utc>,
    now: DateTime<Utc>,
) -> anyhow::Result<u64> {
    Ok(sqlx::query(
        "UPDATE community_go_attestations SET state = 'pending', next_at = $2, updated_at = $2
         WHERE state = 'sending' AND updated_at < $1",
    )
    .bind(before)
    .bind(now)
    .execute(pg)
    .await?
    .rows_affected())
}

/// Confirmations not yet sent whose share is gone are cancelled.
pub async fn cancel_gone(pg: &PgPool, now: DateTime<Utc>) -> anyhow::Result<u64> {
    Ok(sqlx::query(
        "UPDATE community_go_attestations a SET state = 'cancelled', why = 'taken_down',
                next_at = NULL, updated_at = $1
         WHERE a.state IN ('waiting', 'pending')
           AND NOT EXISTS (SELECT 1 FROM community_shares s WHERE s.id = a.share)",
    )
    .bind(now)
    .execute(pg)
    .await?
    .rows_affected())
}

/// The owner's "try again" for a failed attestation: pending now, unless
/// the wallet has another one under way or made for the bounty. Whether it
/// was set.
pub async fn retry(pg: &PgPool, id: i64, now: DateTime<Utc>) -> anyhow::Result<bool> {
    let r = sqlx::query(
        "UPDATE community_go_attestations SET state = 'pending', next_at = $2, tries = 0,
                why = NULL, updated_at = $2
         WHERE id = $1 AND state = 'failed'",
    )
    .bind(id)
    .bind(now)
    .execute(pg)
    .await;
    match r {
        Ok(r) => Ok(r.rows_affected() > 0),
        Err(sqlx::Error::Database(e)) if e.is_unique_violation() => Ok(false),
        Err(e) => Err(e.into()),
    }
}

/// An attestation's tries, newest first.
#[derive(Clone, Debug, PartialEq, Serialize, sqlx::FromRow)]
pub struct Attempt {
    pub id: i64,
    pub attestation: i64,
    pub at: DateTime<Utc>,
    pub status: Option<i32>,
    pub outcome: String,
    pub detail: Option<String>,
    pub ms: Option<i32>,
}

pub async fn attempts(pg: &PgPool, attestations: &[i64]) -> anyhow::Result<Vec<Attempt>> {
    Ok(sqlx::query_as(
        "SELECT id, attestation, at, status, outcome, detail, ms FROM community_go_attempts
         WHERE attestation = ANY($1) ORDER BY at DESC, id DESC LIMIT 1000",
    )
    .bind(attestations)
    .fetch_all(pg)
    .await?)
}

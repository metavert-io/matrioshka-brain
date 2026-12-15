//! Phase 5 (5.15) persistence: the paper tournament's rule-search entrants
//! and the latest standing of each policy it judges. Live results come
//! from the journal (`outcome` records by policy).

use chrono::{DateTime, Utc};
use serde::Serialize;
use serde_json::Value;
use sqlx::PgPool;

#[derive(Clone, Debug, Serialize, sqlx::FromRow)]
pub struct SearchEntrant {
    pub policy_name: String,
    pub search_id: String,
    pub proposal_id: Option<i64>,
    pub author: String,
    pub entered_at: DateTime<Utc>,
    pub left_at: Option<DateTime<Utc>>,
    pub left_reason: Option<String>,
}

const ENTRANT_COLS: &str =
    "policy_name, search_id, proposal_id, author, entered_at, left_at, left_reason";

/// Enters (or re-enters) a rule-search candidate's policy. A policy still
/// in keeps its entry time (a new version is the same entrant); one that
/// had left enters again now.
pub async fn enter_search(
    pg: &PgPool,
    policy: &str,
    search_id: &str,
    proposal: Option<i64>,
    author: &str,
) -> anyhow::Result<SearchEntrant> {
    Ok(sqlx::query_as(sqlx::AssertSqlSafe(format!(
        "INSERT INTO tournament_entrants (policy_name, search_id, proposal_id, author)
         VALUES ($1, $2, $3, $4)
         ON CONFLICT (policy_name) DO UPDATE SET
           entered_at = CASE WHEN tournament_entrants.left_at IS NULL
                             THEN tournament_entrants.entered_at ELSE now() END,
           search_id = EXCLUDED.search_id, proposal_id = EXCLUDED.proposal_id,
           author = EXCLUDED.author, left_at = NULL, left_reason = NULL
         RETURNING {ENTRANT_COLS}"
    )))
    .bind(policy)
    .bind(search_id)
    .bind(proposal)
    .bind(author)
    .fetch_one(pg)
    .await?)
}

/// Marks an entrant as gone.
pub async fn leave_search(pg: &PgPool, policy: &str, reason: &str) -> anyhow::Result<bool> {
    let r = sqlx::query(
        "UPDATE tournament_entrants SET left_at = now(), left_reason = $2
         WHERE policy_name = $1 AND left_at IS NULL",
    )
    .bind(policy)
    .bind(reason)
    .execute(pg)
    .await?;
    Ok(r.rows_affected() > 0)
}

/// Rule-search entrants still in, oldest first.
pub async fn search_entrants(pg: &PgPool) -> anyhow::Result<Vec<SearchEntrant>> {
    Ok(sqlx::query_as(sqlx::AssertSqlSafe(format!(
        "SELECT {ENTRANT_COLS} FROM tournament_entrants WHERE left_at IS NULL
         ORDER BY entered_at, policy_name"
    )))
    .fetch_all(pg)
    .await?)
}

pub async fn search_entrant(pg: &PgPool, policy: &str) -> anyhow::Result<Option<SearchEntrant>> {
    Ok(sqlx::query_as(sqlx::AssertSqlSafe(format!(
        "SELECT {ENTRANT_COLS} FROM tournament_entrants WHERE policy_name = $1"
    )))
    .bind(policy)
    .fetch_optional(pg)
    .await?)
}

/// Where a rule-search entrant stands now.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SearchState {
    /// Never entered, or left.
    Out,
    /// Still in, its policy running (not removed, not expired): it takes a
    /// place, and a new version of it is the same entrant.
    Running,
    /// Still marked in, but its policy was removed or expired (why): it
    /// takes no place, and a re-entry must start afresh.
    Gone(&'static str),
}

/// [`SearchState`] of a policy name at `now_us`, by the same test as
/// [`count_search_in`].
pub async fn search_state(pg: &PgPool, policy: &str, now_us: i64) -> anyhow::Result<SearchState> {
    let row: Option<(bool, Option<String>, Option<i64>)> = sqlx::query_as(
        "SELECT t.left_at IS NULL, i.state, (p.body->>'expires_at')::bigint
         FROM tournament_entrants t
         LEFT JOIN policy_intent i ON i.name = t.policy_name
         LEFT JOIN policies p ON p.hash = i.hash
         WHERE t.policy_name = $1",
    )
    .bind(policy)
    .fetch_optional(pg)
    .await?;
    Ok(match row {
        None | Some((false, _, _)) => SearchState::Out,
        Some((true, state, _)) if state.as_deref().is_none_or(|s| s == "removed") => {
            SearchState::Gone("policy removed")
        }
        Some((true, _, exp)) if exp.unwrap_or(0) <= now_us => SearchState::Gone("policy expired"),
        Some(_) => SearchState::Running,
    })
}

/// Rule-search entrants that take a place: still in, and their policy not
/// removed or expired (at `now_us`).
pub async fn count_search_in(pg: &PgPool, now_us: i64) -> anyhow::Result<i64> {
    Ok(sqlx::query_scalar(
        "SELECT count(*) FROM tournament_entrants t
         JOIN policy_intent i ON i.name = t.policy_name
         JOIN policies p ON p.hash = i.hash
         WHERE t.left_at IS NULL AND i.state <> 'removed'
           AND COALESCE((p.body->>'expires_at')::bigint, 0) > $1",
    )
    .bind(now_us)
    .fetch_one(pg)
    .await?)
}

/// One closed trade from the journal.
#[derive(Clone, Debug, Serialize, sqlx::FromRow)]
pub struct LiveOutcome {
    pub seq: i64,
    pub at: DateTime<Utc>,
    /// Lamports.
    pub pnl_quote: i64,
    /// Micro-USDC (0 when it was judged in SOL).
    pub pnl_usdc: i64,
    pub currency: String,
}

/// A policy's closed trades since `since`, in journal order.
pub async fn live_outcomes(
    pg: &PgPool,
    policy: &str,
    since: DateTime<Utc>,
) -> anyhow::Result<Vec<LiveOutcome>> {
    Ok(sqlx::query_as(
        "SELECT seq, at, COALESCE((record->>'pnl_quote')::bigint, 0) AS pnl_quote,
                COALESCE((record->>'pnl_usdc')::bigint, 0) AS pnl_usdc,
                COALESCE(record->>'currency', 'sol') AS currency
         FROM journal WHERE kind = 'outcome' AND policy = $1 AND at >= $2
         ORDER BY seq",
    )
    .bind(policy)
    .bind(since)
    .fetch_all(pg)
    .await?)
}

/// The engine-wide settings of the latest engine start (`Start.risk`), as
/// JSON: the landing model and costs the live engine runs.
pub async fn latest_risk(pg: &PgPool) -> anyhow::Result<Option<Value>> {
    Ok(sqlx::query_scalar(
        "SELECT record->'risk' FROM journal WHERE kind = 'start' ORDER BY seq DESC LIMIT 1",
    )
    .fetch_optional(pg)
    .await?
    .flatten())
}

/// Every fee calibration in the journal, oldest first (as JSON).
pub async fn pool_params(pg: &PgPool) -> anyhow::Result<Vec<Value>> {
    Ok(
        sqlx::query_scalar("SELECT record FROM journal WHERE kind = 'pool_params' ORDER BY seq")
            .fetch_all(pg)
            .await?,
    )
}

/// The first time a policy name was loaded.
pub async fn first_loaded(pg: &PgPool, name: &str) -> anyhow::Result<Option<DateTime<Utc>>> {
    Ok(
        sqlx::query_scalar("SELECT min(loaded_at) FROM policies WHERE name = $1")
            .bind(name)
            .fetch_one(pg)
            .await?,
    )
}

#[derive(Clone, Debug, Serialize, sqlx::FromRow)]
pub struct Standing {
    pub subject: String,
    pub policies: Vec<String>,
    pub role: String,
    pub kind: String,
    pub model_hash: Option<String>,
    pub from_us: i64,
    pub to_us: i64,
    pub currency: String,
    pub p90_delay_s: f64,
    pub stressed: Option<Value>,
    pub verdict: Option<Value>,
    pub error: Option<String>,
    pub computed_at: DateTime<Utc>,
}

const STANDING_COLS: &str = "subject, policies, role, kind, model_hash, from_us, to_us, currency, \
                             p90_delay_s, stressed, verdict, error, computed_at";

/// Replaces a policy's standing.
pub async fn put_standing(pg: &PgPool, s: &Standing) -> anyhow::Result<()> {
    sqlx::query(
        "INSERT INTO tournament_standings
           (subject, policies, role, kind, model_hash, from_us, to_us, currency, p90_delay_s,
            stressed, verdict, error, computed_at)
         VALUES ($1, $13, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11, $12)
         ON CONFLICT (subject) DO UPDATE SET
           policies = EXCLUDED.policies, role = EXCLUDED.role, kind = EXCLUDED.kind, model_hash = EXCLUDED.model_hash,
           from_us = EXCLUDED.from_us, to_us = EXCLUDED.to_us, currency = EXCLUDED.currency,
           p90_delay_s = EXCLUDED.p90_delay_s, stressed = EXCLUDED.stressed,
           verdict = EXCLUDED.verdict, error = EXCLUDED.error,
           computed_at = EXCLUDED.computed_at",
    )
    .bind(&s.subject)
    .bind(&s.role)
    .bind(&s.kind)
    .bind(&s.model_hash)
    .bind(s.from_us)
    .bind(s.to_us)
    .bind(&s.currency)
    .bind(s.p90_delay_s)
    .bind(&s.stressed)
    .bind(&s.verdict)
    .bind(&s.error)
    .bind(s.computed_at)
    .bind(&s.policies)
    .execute(pg)
    .await?;
    Ok(())
}

/// The latest standings of these subjects.
pub async fn standings(pg: &PgPool, subjects: &[String]) -> anyhow::Result<Vec<Standing>> {
    Ok(sqlx::query_as(sqlx::AssertSqlSafe(format!(
        "SELECT {STANDING_COLS} FROM tournament_standings WHERE subject = ANY($1)
         ORDER BY subject"
    )))
    .bind(subjects)
    .fetch_all(pg)
    .await?)
}

/// Drops the standings of subjects no longer judged.
pub async fn prune_standings(pg: &PgPool, keep: &[String]) -> anyhow::Result<u64> {
    Ok(
        sqlx::query("DELETE FROM tournament_standings WHERE NOT (subject = ANY($1))")
            .bind(keep)
            .execute(pg)
            .await?
            .rows_affected(),
    )
}

/// Entrants whose latest standing passes the promotion rule and that are
/// still entrants now: a model still in trial (not promoted or retired
/// since the pass), a rule-search candidate still in.
pub async fn promotable(pg: &PgPool) -> anyhow::Result<Vec<Standing>> {
    let cols: Vec<String> = STANDING_COLS
        .split(',')
        .map(|c| format!("s.{}", c.trim()))
        .collect();
    Ok(sqlx::query_as(sqlx::AssertSqlSafe(format!(
        "SELECT {} FROM tournament_standings s
         LEFT JOIN models m ON s.subject = 'model:' || m.hash
         LEFT JOIN tournament_entrants t ON s.subject = 'policy:' || t.policy_name
         WHERE s.role = 'entrant' AND (s.verdict->>'passes')::boolean
           AND CASE WHEN s.subject LIKE 'model:%' THEN m.stage = 'trial'
                    ELSE t.policy_name IS NOT NULL AND t.left_at IS NULL END
         ORDER BY s.subject",
        cols.join(", ")
    )))
    .fetch_all(pg)
    .await?)
}

//! The community edition's tables (migration 9000; the Founder Badge's
//! claims, 9002): rounds with their stake snapshot and weights, candidates,
//! holder questions, votes, sign-in nonces and sessions. The rules live in
//! `mb_service::community`; this module only reads and writes. Times are
//! passed in (the service's clock) rather than taken from the database's
//! `now()`, so a round's life can be tested.

use chrono::{DateTime, Utc};
use serde::Serialize;
use serde_json::Value;
use sqlx::{PgConnection, PgPool};

#[derive(Clone, Debug, Serialize, sqlx::FromRow)]
pub struct Round {
    pub id: i64,
    pub opens_at: DateTime<Utc>,
    pub closes_at: DateTime<Utc>,
    pub opened_at: DateTime<Utc>,
    pub settings: Value,
    pub state: String,
    pub closed_at: Option<DateTime<Utc>>,
    pub tally: Option<Value>,
    pub quorum: Option<Value>,
    pub winner_candidate_id: Option<i64>,
    pub research_kind: Option<String>,
    pub research_agenda_id: Option<i64>,
    pub research_state: Option<String>,
    pub research_attempts: i32,
    pub research_next_at: Option<DateTime<Utc>>,
    pub deferred_since: Option<DateTime<Utc>>,
    pub research_started_at: Option<DateTime<Utc>>,
    pub research_done_at: Option<DateTime<Utc>>,
    pub research_conversation_id: Option<i64>,
    pub research_detail: Option<String>,
    pub screen_conversation_id: Option<i64>,
}

const ROUND_COLS: &str = "id, opens_at, closes_at, opened_at, settings, state, closed_at, tally, quorum, \
    winner_candidate_id, research_kind, research_agenda_id, research_state, research_attempts, \
    research_next_at, deferred_since, research_started_at, research_done_at, \
    research_conversation_id, research_detail, screen_conversation_id";

#[derive(Clone, Debug, Serialize, sqlx::FromRow)]
pub struct Snapshot {
    pub round_id: i64,
    pub network: String,
    pub mint: String,
    pub decimals: i32,
    pub slot: i64,
    pub at: DateTime<Utc>,
    pub total_weight: f64,
    pub stakers: i32,
    pub pools: Value,
}

/// A wallet's weight in a snapshot, with the stakes behind it.
#[derive(Clone, Debug, PartialEq)]
pub struct WalletWeight {
    pub wallet: String,
    pub weight: f64,
    pub stakes: Value,
}

/// An agenda item offered as a candidate when the round opens.
#[derive(Clone, Debug)]
pub struct AgendaCandidate {
    pub agenda_id: i64,
    pub title: String,
    pub detail: Option<String>,
    pub subject: Option<String>,
}

/// Everything a round is opened with, written in one transaction.
#[derive(Clone, Debug)]
pub struct NewRound {
    pub opens_at: DateTime<Utc>,
    pub closes_at: DateTime<Utc>,
    pub opened_at: DateTime<Utc>,
    pub settings: Value,
    pub snapshot: NewSnapshot,
    pub weights: Vec<WalletWeight>,
    pub candidates: Vec<AgendaCandidate>,
}

#[derive(Clone, Debug)]
pub struct NewSnapshot {
    pub network: String,
    pub mint: String,
    pub decimals: i32,
    pub slot: i64,
    pub at: DateTime<Utc>,
    pub total_weight: f64,
    pub stakers: i32,
    pub pools: Value,
}

#[derive(Clone, Debug, Serialize, sqlx::FromRow)]
pub struct Candidate {
    pub id: i64,
    pub round_id: i64,
    pub kind: String,
    pub agenda_id: Option<i64>,
    pub question_id: Option<i64>,
    pub title: String,
    pub detail: Option<String>,
    pub subject: Option<String>,
    pub submitted_by: Option<String>,
    pub hidden: bool,
    pub created_at: DateTime<Utc>,
    /// Votes for it now (hidden candidates' votes are not counted).
    pub vote_weight: f64,
    pub voters: i64,
}

const CANDIDATE_SELECT: &str = "SELECT c.id, c.round_id, c.kind, c.agenda_id, c.question_id, c.title, c.detail, \
    c.subject, c.submitted_by, c.hidden, c.created_at, \
    COALESCE(sum(v.weight) FILTER (WHERE NOT c.hidden), 0)::float8 AS vote_weight, \
    count(v.wallet) FILTER (WHERE NOT c.hidden) AS voters \
    FROM community_candidates c LEFT JOIN community_votes v ON v.candidate_id = c.id";

/// Opens a round: the round, its snapshot, weights and agenda candidates in
/// one transaction, with the next id. `None` when a round is already open
/// (another opener won).
pub async fn open_round(pg: &PgPool, r: &NewRound) -> anyhow::Result<Option<i64>> {
    let mut tx = pg.begin().await?;
    sqlx::query("SELECT pg_advisory_xact_lock(9000)")
        .execute(&mut *tx)
        .await?;
    let open: bool =
        sqlx::query_scalar("SELECT EXISTS (SELECT 1 FROM community_rounds WHERE state = 'open')")
            .fetch_one(&mut *tx)
            .await?;
    if open {
        return Ok(None);
    }
    let id: i64 = sqlx::query_scalar("SELECT COALESCE(max(id), 0) + 1 FROM community_rounds")
        .fetch_one(&mut *tx)
        .await?;
    sqlx::query(
        "INSERT INTO community_rounds (id, opens_at, closes_at, opened_at, settings, state)
         VALUES ($1, $2, $3, $4, $5, 'open')",
    )
    .bind(id)
    .bind(r.opens_at)
    .bind(r.closes_at)
    .bind(r.opened_at)
    .bind(&r.settings)
    .execute(&mut *tx)
    .await?;
    let s = &r.snapshot;
    sqlx::query(
        "INSERT INTO community_snapshots (round_id, network, mint, decimals, slot, at, total_weight, stakers, pools)
         VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9)",
    )
    .bind(id)
    .bind(&s.network)
    .bind(&s.mint)
    .bind(s.decimals)
    .bind(s.slot)
    .bind(s.at)
    .bind(s.total_weight)
    .bind(s.stakers)
    .bind(&s.pools)
    .execute(&mut *tx)
    .await?;
    if !r.weights.is_empty() {
        let wallets: Vec<&str> = r.weights.iter().map(|w| w.wallet.as_str()).collect();
        let weights: Vec<f64> = r.weights.iter().map(|w| w.weight).collect();
        let stakes: Vec<Value> = r.weights.iter().map(|w| w.stakes.clone()).collect();
        sqlx::query(
            "INSERT INTO community_weights (round_id, wallet, weight, stakes)
             SELECT $1, w, x, s FROM UNNEST($2::text[], $3::float8[], $4::jsonb[]) AS t(w, x, s)",
        )
        .bind(id)
        .bind(&wallets)
        .bind(&weights)
        .bind(&stakes)
        .execute(&mut *tx)
        .await?;
    }
    for c in &r.candidates {
        sqlx::query(
            "INSERT INTO community_candidates (round_id, kind, agenda_id, title, detail, subject, created_at)
             VALUES ($1, 'agenda', $2, $3, $4, $5, $6) ON CONFLICT (round_id, agenda_id) DO NOTHING",
        )
        .bind(id)
        .bind(c.agenda_id)
        .bind(&c.title)
        .bind(&c.detail)
        .bind(&c.subject)
        .bind(r.opened_at)
        .execute(&mut *tx)
        .await?;
    }
    tx.commit().await?;
    Ok(Some(id))
}

pub async fn open(pg: &PgPool) -> anyhow::Result<Option<Round>> {
    Ok(sqlx::query_as(sqlx::AssertSqlSafe(format!(
        "SELECT {ROUND_COLS} FROM community_rounds WHERE state = 'open'"
    )))
    .fetch_optional(pg)
    .await?)
}

pub async fn round(pg: &PgPool, id: i64) -> anyhow::Result<Option<Round>> {
    Ok(sqlx::query_as(sqlx::AssertSqlSafe(format!(
        "SELECT {ROUND_COLS} FROM community_rounds WHERE id = $1"
    )))
    .bind(id)
    .fetch_optional(pg)
    .await?)
}

/// Newest first.
pub async fn rounds(pg: &PgPool, limit: i64) -> anyhow::Result<Vec<Round>> {
    Ok(sqlx::query_as(sqlx::AssertSqlSafe(format!(
        "SELECT {ROUND_COLS} FROM community_rounds ORDER BY id DESC LIMIT $1"
    )))
    .bind(limit)
    .fetch_all(pg)
    .await?)
}

pub async fn latest(pg: &PgPool) -> anyhow::Result<Option<Round>> {
    Ok(rounds(pg, 1).await?.into_iter().next())
}

/// Open rounds whose close time has passed.
pub async fn due_to_close(pg: &PgPool, now: DateTime<Utc>) -> anyhow::Result<Vec<i64>> {
    Ok(sqlx::query_scalar(
        "SELECT id FROM community_rounds WHERE state = 'open' AND closes_at <= $1 ORDER BY id",
    )
    .bind(now)
    .fetch_all(pg)
    .await?)
}

pub async fn snapshot(pg: &PgPool, round: i64) -> anyhow::Result<Option<Snapshot>> {
    Ok(sqlx::query_as(
        "SELECT round_id, network, mint, decimals, slot, at, total_weight, stakers, pools
         FROM community_snapshots WHERE round_id = $1",
    )
    .bind(round)
    .fetch_optional(pg)
    .await?)
}

/// A wallet's weight in a round's snapshot (0 when it had none).
pub async fn weight(pg: &PgPool, round: i64, wallet: &str) -> anyhow::Result<f64> {
    let w: Option<f64> = sqlx::query_scalar(
        "SELECT weight FROM community_weights WHERE round_id = $1 AND wallet = $2",
    )
    .bind(round)
    .bind(wallet)
    .fetch_optional(pg)
    .await?;
    Ok(w.unwrap_or(0.0))
}

/// The stake entries a wallet's weight in a round's snapshot came from.
pub async fn snapshot_entries(
    pg: &PgPool,
    round: i64,
    wallet: &str,
) -> anyhow::Result<Vec<String>> {
    let stakes: Option<Value> = sqlx::query_scalar(
        "SELECT stakes FROM community_weights WHERE round_id = $1 AND wallet = $2",
    )
    .bind(round)
    .bind(wallet)
    .fetch_optional(pg)
    .await?;
    Ok(stakes
        .as_ref()
        .and_then(Value::as_array)
        .map(|a| {
            a.iter()
                .filter_map(|s| s["entry"].as_str().map(str::to_string))
                .collect()
        })
        .unwrap_or_default())
}

pub async fn weights(pg: &PgPool, round: i64) -> anyhow::Result<Vec<WalletWeight>> {
    let rows: Vec<(String, f64, Value)> = sqlx::query_as(
        "SELECT wallet, weight, stakes FROM community_weights WHERE round_id = $1 ORDER BY weight DESC, wallet",
    )
    .bind(round)
    .fetch_all(pg)
    .await?;
    Ok(rows
        .into_iter()
        .map(|(wallet, weight, stakes)| WalletWeight {
            wallet,
            weight,
            stakes,
        })
        .collect())
}

/// A round's candidates, oldest first, with their votes now.
/// Votes from the wallets in `exclude` (the treasury, the operator's) count
/// for nothing.
pub async fn candidates(
    pg: &PgPool,
    round: i64,
    include_hidden: bool,
    exclude: &[String],
) -> anyhow::Result<Vec<Candidate>> {
    Ok(sqlx::query_as(
        "SELECT c.id, c.round_id, c.kind, c.agenda_id, c.question_id, c.title, c.detail, \
         c.subject, c.submitted_by, c.hidden, c.created_at, \
         COALESCE(sum(v.weight) FILTER (WHERE NOT c.hidden), 0)::float8 AS vote_weight, \
         count(v.wallet) FILTER (WHERE NOT c.hidden) AS voters \
         FROM community_candidates c \
         LEFT JOIN community_votes v ON v.candidate_id = c.id AND v.wallet <> ALL($3) \
         WHERE c.round_id = $1 AND ($2 OR NOT c.hidden) \
         GROUP BY c.id ORDER BY c.created_at, c.id",
    )
    .bind(round)
    .bind(include_hidden)
    .bind(exclude)
    .fetch_all(pg)
    .await?)
}

pub async fn candidate(pg: &PgPool, id: i64) -> anyhow::Result<Option<Candidate>> {
    Ok(sqlx::query_as(sqlx::AssertSqlSafe(format!(
        "{CANDIDATE_SELECT} WHERE c.id = $1 GROUP BY c.id"
    )))
    .bind(id)
    .fetch_optional(pg)
    .await?)
}

/// Hides a candidate (the owner): its votes stop counting and its voters
/// may vote again. A question's row follows. Returns whether it changed.
pub async fn hide_candidate(
    pg: &PgPool,
    id: i64,
    by: &str,
    at: DateTime<Utc>,
) -> anyhow::Result<bool> {
    let mut tx = pg.begin().await?;
    let q: Option<Option<i64>> = sqlx::query_scalar(
        "UPDATE community_candidates SET hidden = true, hidden_at = $2, hidden_by = $3
         WHERE id = $1 AND NOT hidden RETURNING question_id",
    )
    .bind(id)
    .bind(at)
    .bind(by)
    .fetch_optional(&mut *tx)
    .await?;
    let Some(question) = q else {
        return Ok(false);
    };
    if let Some(qid) = question {
        sqlx::query("UPDATE community_questions SET state = 'hidden' WHERE id = $1")
            .bind(qid)
            .execute(&mut *tx)
            .await?;
    }
    tx.commit().await?;
    Ok(true)
}

/// Records (or changes) a wallet's vote in an open round. The round's state
/// is checked in the same statement, so a vote can't land after the close.
pub async fn upsert_vote(
    pg: &PgPool,
    round: i64,
    wallet: &str,
    candidate: i64,
    weight: f64,
    at: DateTime<Utc>,
) -> anyhow::Result<bool> {
    // FOR SHARE conflicts with the close's FOR UPDATE (`lock_open`): a vote
    // either commits before the close locks the round, so the tally counts
    // it, or waits for the close and then finds the round no longer open
    // (the locked row is re-checked after the wait), so it is refused. A
    // plain EXISTS could pass on the old row while the tally ran, and the
    // vote was acknowledged but never counted.
    let n = sqlx::query(
        "INSERT INTO community_votes (round_id, wallet, candidate_id, weight, created_at, updated_at)
         SELECT $1, $2, $3, $4, $5, $5
         WHERE EXISTS (SELECT 1 FROM community_rounds WHERE id = $1 AND state = 'open' FOR SHARE)
         ON CONFLICT (round_id, wallet) DO UPDATE SET candidate_id = EXCLUDED.candidate_id,
           weight = EXCLUDED.weight, updated_at = EXCLUDED.updated_at",
    )
    .bind(round)
    .bind(wallet)
    .bind(candidate)
    .bind(weight)
    .bind(at)
    .execute(pg)
    .await?
    .rows_affected();
    Ok(n > 0)
}

/// The candidate a wallet voted for in a round (a hidden one included).
pub async fn vote_of(pg: &PgPool, round: i64, wallet: &str) -> anyhow::Result<Option<i64>> {
    Ok(sqlx::query_scalar(
        "SELECT candidate_id FROM community_votes WHERE round_id = $1 AND wallet = $2",
    )
    .bind(round)
    .bind(wallet)
    .fetch_optional(pg)
    .await?)
}

/// Questions a wallet used this round: those that reached the model's
/// screen (refused by the rules alone doesn't count).
pub async fn questions_used(pg: &PgPool, round: i64, wallet: &str) -> anyhow::Result<i64> {
    Ok(sqlx::query_scalar(
        "SELECT count(*) FROM community_questions WHERE round_id = $1 AND wallet = $2 AND screened_by <> 'rules'",
    )
    .bind(round)
    .bind(wallet)
    .fetch_one(pg)
    .await?)
}

/// A wallet's latest question in a round: (id, state).
pub async fn question_of(
    pg: &PgPool,
    round: i64,
    wallet: &str,
) -> anyhow::Result<Option<(i64, String)>> {
    Ok(sqlx::query_as(
        "SELECT id, state FROM community_questions WHERE round_id = $1 AND wallet = $2
         ORDER BY id DESC LIMIT 1",
    )
    .bind(round)
    .bind(wallet)
    .fetch_optional(pg)
    .await?)
}

#[derive(Clone, Debug)]
pub struct NewQuestion {
    pub round_id: i64,
    pub wallet: String,
    pub text: String,
    pub screened_by: String,
    pub call_id: Option<i64>,
    pub created_at: DateTime<Utc>,
}

/// Stores a refused question with its reason.
/// How many of a wallet's questions the rules alone refused this round.
pub async fn rules_refusals(pg: &PgPool, round: i64, wallet: &str) -> anyhow::Result<i64> {
    Ok(sqlx::query_scalar(
        "SELECT count(*) FROM community_questions
         WHERE round_id = $1 AND wallet = $2 AND state = 'refused' AND screened_by = 'rules'",
    )
    .bind(round)
    .bind(wallet)
    .fetch_one(pg)
    .await?)
}

pub async fn insert_refused(pg: &PgPool, q: &NewQuestion, reason: &str) -> anyhow::Result<i64> {
    Ok(sqlx::query_scalar(
        "INSERT INTO community_questions (round_id, wallet, text, state, reason, screened_by, call_id, created_at)
         VALUES ($1, $2, $3, 'refused', $4, $5, $6, $7) RETURNING id",
    )
    .bind(q.round_id)
    .bind(&q.wallet)
    .bind(&q.text)
    .bind(reason)
    .bind(&q.screened_by)
    .bind(q.call_id)
    .bind(q.created_at)
    .fetch_one(pg)
    .await?)
}

/// Stores an accepted question and its candidate, if the round is still
/// open and the wallet has a question left (`per_round`); else `None`.
pub async fn insert_candidate_question(
    pg: &PgPool,
    q: &NewQuestion,
    submitted_by: &str,
    per_round: i64,
) -> anyhow::Result<Option<i64>> {
    let mut tx = pg.begin().await?;
    sqlx::query(
        "SELECT pg_advisory_xact_lock(hashtextextended('community_q|' || $1 || '|' || $2, 0))",
    )
    .bind(q.round_id.to_string())
    .bind(&q.wallet)
    .execute(&mut *tx)
    .await?;
    let open: bool = sqlx::query_scalar(
        "SELECT EXISTS (SELECT 1 FROM community_rounds WHERE id = $1 AND state = 'open')",
    )
    .bind(q.round_id)
    .fetch_one(&mut *tx)
    .await?;
    // This question's row is written below: count the wallet's others.
    let used: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM community_questions WHERE round_id = $1 AND wallet = $2 AND screened_by <> 'rules'",
    )
    .bind(q.round_id)
    .bind(&q.wallet)
    .fetch_one(&mut *tx)
    .await?;
    if !open || used >= per_round {
        return Ok(None);
    }
    let qid: i64 = sqlx::query_scalar(
        "INSERT INTO community_questions (round_id, wallet, text, state, screened_by, call_id, created_at)
         VALUES ($1, $2, $3, 'candidate', $4, $5, $6) RETURNING id",
    )
    .bind(q.round_id)
    .bind(&q.wallet)
    .bind(&q.text)
    .bind(&q.screened_by)
    .bind(q.call_id)
    .bind(q.created_at)
    .fetch_one(&mut *tx)
    .await?;
    let cid: i64 = sqlx::query_scalar(
        "INSERT INTO community_candidates (round_id, kind, question_id, title, submitted_by, created_at)
         VALUES ($1, 'question', $2, $3, $4, $5) RETURNING id",
    )
    .bind(q.round_id)
    .bind(qid)
    .bind(&q.text)
    .bind(submitted_by)
    .bind(q.created_at)
    .fetch_one(&mut *tx)
    .await?;
    sqlx::query("UPDATE community_questions SET candidate_id = $2 WHERE id = $1")
        .bind(qid)
        .bind(cid)
        .execute(&mut *tx)
        .await?;
    tx.commit().await?;
    Ok(Some(cid))
}

/// The question behind a candidate: (wallet, text).
pub async fn question(pg: &PgPool, id: i64) -> anyhow::Result<Option<(String, String, String)>> {
    Ok(
        sqlx::query_as("SELECT wallet, text, state FROM community_questions WHERE id = $1")
            .bind(id)
            .fetch_optional(pg)
            .await?,
    )
}

// ---- closing ----

/// Locks an open round for closing; `None` if it isn't open (closed already).
pub async fn lock_open(conn: &mut PgConnection, id: i64) -> anyhow::Result<Option<Round>> {
    Ok(sqlx::query_as(sqlx::AssertSqlSafe(format!(
        "SELECT {ROUND_COLS} FROM community_rounds WHERE id = $1 AND state = 'open' FOR UPDATE"
    )))
    .bind(id)
    .fetch_optional(conn)
    .await?)
}

/// One candidate's tally at close.
#[derive(Clone, Debug, PartialEq, Serialize, sqlx::FromRow)]
pub struct TallyRow {
    pub candidate_id: i64,
    pub kind: String,
    pub agenda_id: Option<i64>,
    pub question_id: Option<i64>,
    pub title: String,
    pub detail: Option<String>,
    pub subject: Option<String>,
    pub created_at: DateTime<Utc>,
    pub weight: f64,
    pub voters: i64,
}

/// Every visible candidate with the weight of its votes (from the
/// snapshot, as recorded with each vote), oldest first. Votes from the
/// wallets in `exclude` count for nothing.
pub async fn tally(
    conn: &mut PgConnection,
    round: i64,
    exclude: &[String],
) -> anyhow::Result<Vec<TallyRow>> {
    Ok(sqlx::query_as(
        "SELECT c.id AS candidate_id, c.kind, c.agenda_id, c.question_id, c.title, c.detail, c.subject,
                c.created_at, COALESCE(sum(v.weight), 0)::float8 AS weight, count(v.wallet) AS voters
         FROM community_candidates c
         LEFT JOIN community_votes v ON v.candidate_id = c.id AND v.wallet <> ALL($2)
         WHERE c.round_id = $1 AND NOT c.hidden
         GROUP BY c.id ORDER BY c.created_at, c.id",
    )
    .bind(round)
    .bind(exclude)
    .fetch_all(conn)
    .await?)
}

/// Opens (or reuses) the agenda item for a winning question. Its subject
/// names the candidate, so each winning question gets its own item.
pub async fn put_question_item(
    conn: &mut PgConnection,
    candidate: i64,
    reason: &str,
    evidence: &Value,
    expires_at: DateTime<Utc>,
) -> anyhow::Result<i64> {
    Ok(sqlx::query_scalar(
        "INSERT INTO agenda (subject, kind, reason, score, evidence, expires_at)
         VALUES ($1, 'community_question', $2, 6.0, $3, $4)
         ON CONFLICT (subject, kind) WHERE state = 'open' DO UPDATE SET reason = EXCLUDED.reason
         RETURNING id",
    )
    .bind(format!("question:{candidate}"))
    .bind(reason)
    .bind(evidence)
    .bind(expires_at)
    .fetch_one(conn)
    .await?)
}

/// What a close decided.
#[derive(Clone, Debug)]
pub struct Closed {
    pub state: String,
    pub closed_at: DateTime<Utc>,
    pub tally: Value,
    pub quorum: Value,
    pub winner_candidate_id: Option<i64>,
    pub research_kind: Option<String>,
    pub research_agenda_id: Option<i64>,
    pub research_state: String,
    pub research_detail: Option<String>,
}

pub async fn finish_close(conn: &mut PgConnection, id: i64, c: &Closed) -> anyhow::Result<bool> {
    Ok(sqlx::query(
        "UPDATE community_rounds SET state = $2, closed_at = $3, tally = $4, quorum = $5,
           winner_candidate_id = $6, research_kind = $7, research_agenda_id = $8,
           research_state = $9, research_detail = $10
         WHERE id = $1 AND state = 'open'",
    )
    .bind(id)
    .bind(&c.state)
    .bind(c.closed_at)
    .bind(&c.tally)
    .bind(&c.quorum)
    .bind(c.winner_candidate_id)
    .bind(&c.research_kind)
    .bind(c.research_agenda_id)
    .bind(&c.research_state)
    .bind(&c.research_detail)
    .execute(conn)
    .await?
    .rows_affected()
        > 0)
}

// ---- research ----

/// Rounds whose research may run now: pending, or deferred and due.
pub async fn research_due(pg: &PgPool, now: DateTime<Utc>) -> anyhow::Result<Vec<i64>> {
    Ok(sqlx::query_scalar(
        "SELECT id FROM community_rounds
         WHERE research_state = 'pending'
            OR (research_state = 'deferred' AND (research_next_at IS NULL OR research_next_at <= $1))
         ORDER BY id",
    )
    .bind(now)
    .fetch_all(pg)
    .await?)
}

/// Takes a round's research to run it: only one caller ever gets it while
/// it is pending or deferred and due.
pub async fn claim_research(
    pg: &PgPool,
    id: i64,
    now: DateTime<Utc>,
) -> anyhow::Result<Option<Round>> {
    Ok(sqlx::query_as(sqlx::AssertSqlSafe(format!(
        "UPDATE community_rounds SET research_state = 'running', research_started_at = $2,
           research_attempts = research_attempts + 1,
           state = CASE WHEN state = 'deferred' THEN 'researching' ELSE state END
         WHERE id = $1 AND (research_state = 'pending'
            OR (research_state = 'deferred' AND (research_next_at IS NULL OR research_next_at <= $2)))
         RETURNING {ROUND_COLS}"
    )))
    .bind(id)
    .bind(now)
    .fetch_optional(pg)
    .await?)
}

/// Rounds whose research was running (the process stopped part way).
pub async fn research_running(pg: &PgPool) -> anyhow::Result<Vec<Round>> {
    Ok(sqlx::query_as(sqlx::AssertSqlSafe(format!(
        "SELECT {ROUND_COLS} FROM community_rounds WHERE research_state = 'running' ORDER BY id"
    )))
    .fetch_all(pg)
    .await?)
}

/// A research outcome. The round's own state follows it unless the round
/// had no quorum (that state stays: it says what was researched).
#[derive(Clone, Debug)]
pub struct ResearchUpdate {
    pub research_state: String,
    pub detail: Option<String>,
    pub next_at: Option<DateTime<Utc>>,
    /// Set the first time research is deferred; kept until it ends.
    pub deferred_since: Option<DateTime<Utc>>,
    pub done_at: Option<DateTime<Utc>>,
}

pub async fn set_research(pg: &PgPool, id: i64, u: &ResearchUpdate) -> anyhow::Result<()> {
    sqlx::query(
        "UPDATE community_rounds SET research_state = $2, research_detail = $3, research_next_at = $4,
           deferred_since = $5, research_done_at = $6,
           state = CASE WHEN state IN ('researching', 'deferred') THEN
                     CASE $2 WHEN 'done' THEN 'done' WHEN 'failed' THEN 'failed'
                             WHEN 'deferred' THEN 'deferred' ELSE 'researching' END
                   ELSE state END
         WHERE id = $1",
    )
    .bind(id)
    .bind(&u.research_state)
    .bind(&u.detail)
    .bind(u.next_at)
    .bind(u.deferred_since)
    .bind(u.done_at)
    .execute(pg)
    .await?;
    Ok(())
}

pub async fn set_research_conversation(pg: &PgPool, id: i64, conv: i64) -> anyhow::Result<()> {
    sqlx::query("UPDATE community_rounds SET research_conversation_id = $2 WHERE id = $1")
        .bind(id)
        .bind(conv)
        .execute(pg)
        .await?;
    Ok(())
}

/// The brain's best open agenda items a holder may vote on, best first:
/// research subjects only (a pool, a token or the market), never the
/// community's own questions, and nothing about the edition's token: not
/// its `mint`, not a pool trading it, nothing naming an address in `own`
/// (the mint, the stake pools, its trading pools).
pub async fn agenda_candidates(
    pg: &PgPool,
    mint: &str,
    own: &[String],
    limit: i64,
) -> anyhow::Result<Vec<AgendaCandidate>> {
    let rows: Vec<(i64, String, String, Option<String>)> = sqlx::query_as(
        "SELECT a.id, a.subject, a.reason, p.name
         FROM agenda a LEFT JOIN pools p ON a.subject = 'pool:' || p.address
         WHERE a.state = 'open' AND a.expires_at > now()
           AND (a.subject LIKE 'pool:%' OR a.subject LIKE 'token:%' OR a.subject = 'market')
           AND a.kind <> 'community_question'
           AND a.subject <> 'token:' || $1
           AND COALESCE(p.base_mint <> $1 AND p.quote_mint <> $1, true)
           AND NOT EXISTS (SELECT 1 FROM unnest($2::text[]) o
                           WHERE o <> '' AND (position(o IN a.subject) > 0 OR position(o IN a.reason) > 0))
         ORDER BY a.score DESC, a.id LIMIT $3",
    )
    .bind(mint)
    .bind(own)
    .bind(limit)
    .fetch_all(pg)
    .await?;
    Ok(rows
        .into_iter()
        .map(|(id, subject, reason, name)| AgendaCandidate {
            agenda_id: id,
            title: name.unwrap_or_else(|| subject.clone()),
            detail: Some(reason),
            subject: Some(subject),
        })
        .collect())
}

/// A memo a conversation wrote (for a round's research).
#[derive(Clone, Debug, Serialize, sqlx::FromRow)]
pub struct RoundMemo {
    pub id: i64,
    pub subject: String,
    pub title: String,
    pub grounded: bool,
    pub body: Value,
    pub created_at: DateTime<Utc>,
}

/// The memos written in a session (`chat:<conversation>`), oldest first.
pub async fn session_memos(pg: &PgPool, session: &str) -> anyhow::Result<Vec<RoundMemo>> {
    Ok(sqlx::query_as(
        "SELECT id, subject, title, grounded, body, created_at FROM memos
         WHERE session = $1 ORDER BY id",
    )
    .bind(session)
    .fetch_all(pg)
    .await?)
}

/// Sets the screening conversation once; returns the one in force.
pub async fn set_screen_conversation(pg: &PgPool, id: i64, conv: i64) -> anyhow::Result<i64> {
    Ok(sqlx::query_scalar(
        "UPDATE community_rounds SET screen_conversation_id = COALESCE(screen_conversation_id, $2)
         WHERE id = $1 RETURNING screen_conversation_id",
    )
    .bind(id)
    .bind(conv)
    .fetch_one(pg)
    .await?)
}

/// The agenda item a round researches, named as candidates are: the pool's
/// name when the subject is a pool the brain knows, else the subject.
#[derive(Clone, Debug, Serialize, sqlx::FromRow)]
pub struct ResearchItem {
    pub id: i64,
    pub kind: String,
    pub subject: String,
    pub title: String,
    pub detail: String,
}

pub async fn research_item(pg: &PgPool, id: i64) -> anyhow::Result<Option<ResearchItem>> {
    Ok(sqlx::query_as(
        "SELECT a.id, a.kind, a.subject, COALESCE(p.name, a.subject) AS title, a.reason AS detail
         FROM agenda a LEFT JOIN pools p ON a.subject = 'pool:' || p.address
         WHERE a.id = $1",
    )
    .bind(id)
    .fetch_optional(pg)
    .await?)
}

// ---- MATRIOSHKA's own pools (never a candidate) ----

/// Pools the brain knows that trade `mint`.
pub async fn pools_of_mint(pg: &PgPool, mint: &str) -> anyhow::Result<Vec<String>> {
    Ok(sqlx::query_scalar(
        "SELECT address FROM pools WHERE base_mint = $1 OR quote_mint = $1 ORDER BY address",
    )
    .bind(mint)
    .fetch_all(pg)
    .await?)
}

// ---- sign-in ----

pub async fn insert_nonce(
    pg: &PgPool,
    nonce: &str,
    wallet: &str,
    message: &str,
    issued_at: DateTime<Utc>,
    expires_at: DateTime<Utc>,
) -> anyhow::Result<()> {
    sqlx::query(
        "INSERT INTO community_nonces (nonce, wallet, message, issued_at, expires_at) VALUES ($1, $2, $3, $4, $5)",
    )
    .bind(nonce)
    .bind(wallet)
    .bind(message)
    .bind(issued_at)
    .bind(expires_at)
    .execute(pg)
    .await?;
    Ok(())
}

/// Sign-in requests still waiting to be signed: not used, not expired.
pub async fn live_nonces(pg: &PgPool, now: DateTime<Utc>) -> anyhow::Result<i64> {
    Ok(sqlx::query_scalar(
        "SELECT count(*) FROM community_nonces WHERE used_at IS NULL AND expires_at > $1",
    )
    .bind(now)
    .fetch_one(pg)
    .await?)
}

/// A sign-in request to issue: `requester` is the HMAC naming the browser
/// that asked for it.
pub struct NonceRequest<'a> {
    pub nonce: &'a str,
    pub wallet: &'a str,
    pub requester: &'a [u8],
    pub message: &'a str,
    pub issued_at: DateTime<Utc>,
    pub expires_at: DateTime<Utc>,
}

/// Issues a sign-in request (one at a time, under a lock): the wallet's
/// expired ones go first, then, once the same requester has `per_requester`
/// waiting for the wallet, its oldest (its newest replaces it; another
/// requester's are never touched); refused (`false`) when `cap` are
/// waiting in all.
pub async fn issue_nonce(
    pg: &PgPool,
    n: &NonceRequest<'_>,
    per_requester: i64,
    cap: i64,
) -> anyhow::Result<bool> {
    let mut tx = pg.begin().await?;
    sqlx::query("SELECT pg_advisory_xact_lock(hashtext('community_nonces'))")
        .execute(&mut *tx)
        .await?;
    sqlx::query(
        "DELETE FROM community_nonces
         WHERE wallet = $1 AND used_at IS NULL
           AND (expires_at <= $2 OR nonce IN (
                SELECT nonce FROM community_nonces
                WHERE wallet = $1 AND requester = $4 AND used_at IS NULL AND expires_at > $2
                ORDER BY issued_at DESC, nonce
                OFFSET greatest($3 - 1, 0)))",
    )
    .bind(n.wallet)
    .bind(n.issued_at)
    .bind(per_requester)
    .bind(n.requester)
    .execute(&mut *tx)
    .await?;
    let waiting: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM community_nonces WHERE used_at IS NULL AND expires_at > $1",
    )
    .bind(n.issued_at)
    .fetch_one(&mut *tx)
    .await?;
    if waiting >= cap {
        return Ok(false);
    }
    sqlx::query(
        "INSERT INTO community_nonces (nonce, wallet, message, issued_at, expires_at, requester)
         VALUES ($1, $2, $3, $4, $5, $6)",
    )
    .bind(n.nonce)
    .bind(n.wallet)
    .bind(n.message)
    .bind(n.issued_at)
    .bind(n.expires_at)
    .bind(n.requester)
    .execute(&mut *tx)
    .await?;
    tx.commit().await?;
    Ok(true)
}

/// A nonce's wallet, message and expiry, if it was issued and not used.
pub async fn nonce(
    pg: &PgPool,
    nonce: &str,
) -> anyhow::Result<Option<(String, String, DateTime<Utc>, Option<DateTime<Utc>>)>> {
    Ok(sqlx::query_as(
        "SELECT wallet, message, expires_at, used_at FROM community_nonces WHERE nonce = $1",
    )
    .bind(nonce)
    .fetch_optional(pg)
    .await?)
}

/// Uses a nonce: true for exactly one caller, before it expires.
pub async fn use_nonce(
    pg: &PgPool,
    nonce: &str,
    wallet: &str,
    now: DateTime<Utc>,
) -> anyhow::Result<bool> {
    Ok(sqlx::query(
        "UPDATE community_nonces SET used_at = $3
         WHERE nonce = $1 AND wallet = $2 AND used_at IS NULL AND expires_at > $3",
    )
    .bind(nonce)
    .bind(wallet)
    .bind(now)
    .execute(pg)
    .await?
    .rows_affected()
        == 1)
}

/// A holder's agreement to the Terms of Service, as their sign-in recorded
/// it: the exact message the wallet signed, its SHA-256 (hex) and the
/// signature (base58).
#[derive(Debug, Clone, PartialEq, sqlx::FromRow)]
pub struct TermsAcceptance {
    pub wallet: String,
    pub terms_url: String,
    pub accepted_at: DateTime<Utc>,
    pub message: String,
    pub message_sha256: String,
    pub signature: String,
    pub nonce: String,
}

/// A login: the session and the agreement it records, both or neither.
pub async fn open_session(
    pg: &PgPool,
    token_hash: &[u8],
    expires_at: DateTime<Utc>,
    a: &TermsAcceptance,
) -> anyhow::Result<()> {
    let mut tx = pg.begin().await?;
    sqlx::query(
        "INSERT INTO community_terms_acceptances
           (wallet, terms_url, accepted_at, message, message_sha256, signature, nonce)
         VALUES ($1, $2, $3, $4, $5, $6, $7)",
    )
    .bind(&a.wallet)
    .bind(&a.terms_url)
    .bind(a.accepted_at)
    .bind(&a.message)
    .bind(&a.message_sha256)
    .bind(&a.signature)
    .bind(&a.nonce)
    .execute(&mut *tx)
    .await?;
    sqlx::query(
        "INSERT INTO community_sessions (token_hash, wallet, created_at, expires_at) VALUES ($1, $2, $3, $4)",
    )
    .bind(token_hash)
    .bind(&a.wallet)
    .bind(a.accepted_at)
    .bind(expires_at)
    .execute(&mut *tx)
    .await?;
    tx.commit().await?;
    Ok(())
}

/// A wallet's recorded agreements, newest first.
pub async fn terms_acceptances(pg: &PgPool, wallet: &str) -> anyhow::Result<Vec<TermsAcceptance>> {
    Ok(sqlx::query_as(
        "SELECT wallet, terms_url, accepted_at, message, message_sha256, signature, nonce
         FROM community_terms_acceptances WHERE wallet = $1 ORDER BY accepted_at DESC, id DESC",
    )
    .bind(wallet)
    .fetch_all(pg)
    .await?)
}

/// The wallet of a live session.
pub async fn session_wallet(
    pg: &PgPool,
    token_hash: &[u8],
    now: DateTime<Utc>,
) -> anyhow::Result<Option<String>> {
    Ok(sqlx::query_scalar(
        "SELECT wallet FROM community_sessions
         WHERE token_hash = $1 AND revoked_at IS NULL AND expires_at > $2",
    )
    .bind(token_hash)
    .bind(now)
    .fetch_optional(pg)
    .await?)
}

pub async fn revoke_session(
    pg: &PgPool,
    token_hash: &[u8],
    now: DateTime<Utc>,
) -> anyhow::Result<bool> {
    Ok(sqlx::query(
        "UPDATE community_sessions SET revoked_at = $2 WHERE token_hash = $1 AND revoked_at IS NULL",
    )
    .bind(token_hash)
    .bind(now)
    .execute(pg)
    .await?
    .rows_affected()
        > 0)
}

/// Drops nonces and sessions that ended more than a day ago.
pub async fn prune(pg: &PgPool, now: DateTime<Utc>) -> anyhow::Result<u64> {
    let cut = now - chrono::Duration::days(1);
    let a = sqlx::query("DELETE FROM community_nonces WHERE expires_at < $1")
        .bind(cut)
        .execute(pg)
        .await?
        .rows_affected();
    let b = sqlx::query("DELETE FROM community_sessions WHERE expires_at < $1")
        .bind(cut)
        .execute(pg)
        .await?
        .rows_affected();
    // Ask the Brain's conversations 90 days after their last turn.
    let c = crate::community_ask::prune(pg, now, 90).await?;
    Ok(a + b + c)
}

// ---- the Founder Badge (migration 9002) ----

/// A landed Founder Badge claim, to record.
#[derive(Clone, Debug)]
pub struct NewBadge {
    pub network: String,
    pub mint: String,
    pub wallet: String,
    pub signature: String,
    pub slot: i64,
    pub block_time: Option<DateTime<Utc>>,
    pub recorded_at: DateTime<Utc>,
}

/// A founder: their number (by slot, then signature), wallet, the claim's
/// signature and slot, and when it landed (its block time, else when it was
/// recorded).
#[derive(Clone, Debug, PartialEq, Serialize, sqlx::FromRow)]
pub struct Founder {
    pub n: i64,
    pub wallet: String,
    pub signature: String,
    pub slot: i64,
    pub at: DateTime<Utc>,
}

/// Records a claim; false when the wallet already has one for this badge
/// (or the signature is already recorded), which is kept as it was.
pub async fn badge_record(pg: &PgPool, b: &NewBadge) -> anyhow::Result<bool> {
    Ok(sqlx::query(
        "INSERT INTO community_badges
           (network, mint, wallet, signature, slot, block_time, recorded_at)
         VALUES ($1, $2, $3, $4, $5, $6, $7)
         ON CONFLICT DO NOTHING",
    )
    .bind(&b.network)
    .bind(&b.mint)
    .bind(&b.wallet)
    .bind(&b.signature)
    .bind(b.slot)
    .bind(b.block_time)
    .bind(b.recorded_at)
    .execute(pg)
    .await?
    .rows_affected()
        > 0)
}

/// Every founder of a badge, numbered from 1 by (slot, signature).
pub async fn badge_founders(
    pg: &PgPool,
    network: &str,
    mint: &str,
) -> anyhow::Result<Vec<Founder>> {
    Ok(sqlx::query_as(
        "SELECT row_number() OVER (ORDER BY slot, signature) AS n,
                wallet, signature, slot, COALESCE(block_time, recorded_at) AS at
         FROM community_badges WHERE network = $1 AND mint = $2
         ORDER BY slot, signature",
    )
    .bind(network)
    .bind(mint)
    .fetch_all(pg)
    .await?)
}

/// One wallet's founder row, with its number.
pub async fn badge_of(
    pg: &PgPool,
    network: &str,
    mint: &str,
    wallet: &str,
) -> anyhow::Result<Option<Founder>> {
    Ok(sqlx::query_as(
        "SELECT n, wallet, signature, slot, at FROM (
             SELECT row_number() OVER (ORDER BY slot, signature) AS n,
                    wallet, signature, slot, COALESCE(block_time, recorded_at) AS at
             FROM community_badges WHERE network = $1 AND mint = $2
         ) f WHERE wallet = $3",
    )
    .bind(network)
    .bind(mint)
    .bind(wallet)
    .fetch_optional(pg)
    .await?)
}

/// Whether a claim's signature is already recorded (any badge).
pub async fn badge_signature_known(pg: &PgPool, signature: &str) -> anyhow::Result<bool> {
    Ok(
        sqlx::query_scalar::<_, i64>("SELECT count(*) FROM community_badges WHERE signature = $1")
            .bind(signature)
            .fetch_one(pg)
            .await?
            > 0,
    )
}

/// Holds `wallet`'s place under the Founder Badge's supply until
/// `expires_at` (a claim signed for it may still land); replaces its
/// earlier hold, and clears holds expired a day ago.
pub async fn badge_hold(
    pg: &PgPool,
    network: &str,
    mint: &str,
    wallet: &str,
    expires_at: DateTime<Utc>,
) -> anyhow::Result<()> {
    sqlx::query("DELETE FROM community_badge_holds WHERE expires_at < $1 - interval '1 day'")
        .bind(expires_at)
        .execute(pg)
        .await?;
    sqlx::query(
        "INSERT INTO community_badge_holds (network, mint, wallet, expires_at)
         VALUES ($1, $2, $3, $4)
         ON CONFLICT (network, mint, wallet) DO UPDATE SET expires_at = EXCLUDED.expires_at",
    )
    .bind(network)
    .bind(mint)
    .bind(wallet)
    .bind(expires_at)
    .execute(pg)
    .await?;
    Ok(())
}

/// The badges recorded, and the live holds (at `now`) of wallets without a
/// recorded badge, leaving out `except`'s own.
pub async fn badge_counts(
    pg: &PgPool,
    network: &str,
    mint: &str,
    except: &str,
    now: DateTime<Utc>,
) -> anyhow::Result<(u64, u64)> {
    let (recorded, held): (i64, i64) = sqlx::query_as(
        "SELECT
           (SELECT count(*) FROM community_badges WHERE network = $1 AND mint = $2),
           (SELECT count(*) FROM community_badge_holds h
             WHERE h.network = $1 AND h.mint = $2 AND h.wallet <> $3 AND h.expires_at > $4
               AND NOT EXISTS (SELECT 1 FROM community_badges b
                               WHERE b.network = h.network AND b.mint = h.mint AND b.wallet = h.wallet))",
    )
    .bind(network)
    .bind(mint)
    .bind(except)
    .bind(now)
    .fetch_one(pg)
    .await?;
    Ok((recorded.max(0) as u64, held.max(0) as u64))
}

// ---- the holders-vs-liquidity study (`mb_service::community::study`) ----

/// A PumpSwap pool the study follows, vaults in CoinGecko's orientation
/// (base = the long-tail token).
#[derive(Debug, Clone, sqlx::FromRow)]
pub struct StudyPool {
    pub address: String,
    pub base_mint: String,
    pub quote_mint: String,
    pub base_vault: Option<String>,
    pub quote_vault: Option<String>,
    pub base_decimals: Option<i16>,
    pub quote_decimals: Option<i16>,
}

/// PumpSwap pools seen since `since`, hot and warm first, then by volume,
/// at most `limit`; a pool with `exclude_mint` on either side is left out.
pub async fn study_pools(
    pg: &PgPool,
    since: DateTime<Utc>,
    exclude_mint: &str,
    limit: i64,
) -> anyhow::Result<Vec<StudyPool>> {
    Ok(sqlx::query_as(
        "SELECT p.address, p.base_mint, p.quote_mint, p.base_vault, p.quote_vault,
                b.decimals AS base_decimals, q.decimals AS quote_decimals
         FROM pools p LEFT JOIN tokens b ON b.mint = p.base_mint LEFT JOIN tokens q ON q.mint = p.quote_mint
         WHERE p.dex = 'pumpswap' AND p.last_seen >= $1 AND p.base_mint <> $2 AND p.quote_mint <> $2
         ORDER BY CASE p.tier WHEN 'hot' THEN 0 WHEN 'warm' THEN 1 ELSE 2 END,
                  p.volume_h24_usd DESC NULLS LAST, p.address
         LIMIT $3",
    )
    .bind(since)
    .bind(exclude_mint)
    .bind(limit)
    .fetch_all(pg)
    .await?)
}

/// One reading of a pool's reserves (raw units, CoinGecko's orientation).
#[derive(Debug, Clone)]
pub struct ReserveReading {
    pub pool: String,
    pub at: DateTime<Utc>,
    pub slot: i64,
    pub base_raw: u64,
    pub quote_raw: u64,
    pub price_quote: Option<f64>,
    pub virtual_quote: i64,
    /// The stored RPC answer the reading came from.
    pub evidence: [u8; 32],
}

/// Appends readings to `pool_reserves` (read once, at `at`: event time and
/// available time are the same).
pub async fn insert_reserve_readings(
    pg: &PgPool,
    rows: &[ReserveReading],
) -> anyhow::Result<usize> {
    if rows.is_empty() {
        return Ok(0);
    }
    let pool: Vec<&str> = rows.iter().map(|r| r.pool.as_str()).collect();
    let at: Vec<DateTime<Utc>> = rows.iter().map(|r| r.at).collect();
    let slot: Vec<i64> = rows.iter().map(|r| r.slot).collect();
    let base: Vec<String> = rows.iter().map(|r| r.base_raw.to_string()).collect();
    let quote: Vec<String> = rows.iter().map(|r| r.quote_raw.to_string()).collect();
    let price: Vec<Option<f64>> = rows.iter().map(|r| r.price_quote).collect();
    let ev: Vec<Vec<u8>> = rows.iter().map(|r| r.evidence.to_vec()).collect();
    let vq: Vec<i64> = rows.iter().map(|r| r.virtual_quote).collect();
    sqlx::query(
        "INSERT INTO pool_reserves (pool, event_time, available_at, slot, base_raw, quote_raw, price_quote, evidence, virtual_quote)
         SELECT p, t, t, sl, br::numeric, qr::numeric, pq, ev, vq
         FROM UNNEST($1::text[], $2::timestamptz[], $3::int8[], $4::text[], $5::text[], $6::float8[], $7::bytea[], $8::int8[])
           AS x(p, t, sl, br, qr, pq, ev, vq)",
    )
    .bind(&pool)
    .bind(&at)
    .bind(&slot)
    .bind(&base)
    .bind(&quote)
    .bind(&price)
    .bind(&ev)
    .bind(&vq)
    .execute(pg)
    .await?;
    Ok(rows.len())
}

/// Tokens of the study's pools (as in [`study_pools`]) whose holder history
/// is missing or was fetched before `stale_before`: never tried first, then
/// the oldest, then by volume; at most `limit`.
pub async fn holders_due(
    pg: &PgPool,
    since: DateTime<Utc>,
    exclude_mint: &str,
    stale_before: DateTime<Utc>,
    limit: i64,
) -> anyhow::Result<Vec<String>> {
    let rows: Vec<(String,)> = sqlx::query_as(
        "SELECT t.mint FROM (
           SELECT p.base_mint AS mint, max(p.volume_h24_usd) AS vol FROM pools p
           WHERE p.dex = 'pumpswap' AND p.last_seen >= $1 AND p.base_mint <> $2 AND p.quote_mint <> $2
           GROUP BY p.base_mint) t
         LEFT JOIN token_extras x ON x.mint = t.mint AND x.kind = 'holders_chart'
         WHERE x.fetched_at IS NULL OR x.fetched_at < $3
         ORDER BY x.fetched_at NULLS FIRST, t.vol DESC NULLS LAST, t.mint
         LIMIT $4",
    )
    .bind(since)
    .bind(exclude_mint)
    .bind(stale_before)
    .bind(limit)
    .fetch_all(pg)
    .await?;
    Ok(rows.into_iter().map(|r| r.0).collect())
}

/// Stores a token's holder history (`[[unix_s, holders], ...]`) as the
/// brain's tracked job does. Without evidence (the fetch failed) it records
/// only that it was tried and keeps any earlier data.
pub async fn put_holders_chart(
    pg: &PgPool,
    mint: &str,
    fetched_at: DateTime<Utc>,
    data: &serde_json::Value,
    evidence: Option<&[u8; 32]>,
) -> anyhow::Result<()> {
    sqlx::query(
        "INSERT INTO token_extras (mint, kind, fetched_at, data, evidence) VALUES ($1, 'holders_chart', $2, $3, $4)
         ON CONFLICT (mint, kind) DO UPDATE SET fetched_at = EXCLUDED.fetched_at,
           data = CASE WHEN EXCLUDED.evidence IS NULL THEN token_extras.data ELSE EXCLUDED.data END,
           evidence = coalesce(EXCLUDED.evidence, token_extras.evidence)",
    )
    .bind(mint)
    .bind(fetched_at)
    .bind(data)
    .bind(evidence.map(|e| e.to_vec()))
    .execute(pg)
    .await?;
    Ok(())
}

/// The pools with `mint` on either side.
pub async fn pools_with_mint(pg: &PgPool, mint: &str) -> anyhow::Result<Vec<String>> {
    let rows: Vec<(String,)> = sqlx::query_as(
        "SELECT address FROM pools WHERE base_mint = $1 OR quote_mint = $1 ORDER BY address",
    )
    .bind(mint)
    .fetch_all(pg)
    .await?;
    Ok(rows.into_iter().map(|r| r.0).collect())
}

// ---- the Brain Cam (GET /api/community/mind) ----

/// A coin on the Brain Cam's shells: a pool and its tier.
#[derive(Clone, Debug, Serialize, sqlx::FromRow)]
pub struct MindCoin {
    pub pool: String,
    pub name: Option<String>,
    pub tier: String,
    pub reason: Option<String>,
}

/// Every hot pool, the `warm` warm ones that became warm most recently and
/// the `cold` cold ones seen most recently.
pub async fn mind_coins(pg: &PgPool, warm: i64, cold: i64) -> anyhow::Result<Vec<MindCoin>> {
    Ok(sqlx::query_as(
        "SELECT pool, name, tier, reason FROM (
           SELECT address AS pool, name, tier, tier_reason AS reason,
                  row_number() OVER (PARTITION BY tier
                    ORDER BY CASE WHEN tier = 'cold' THEN coalesce(last_seen, tier_since) ELSE tier_since END DESC, address) AS n
           FROM pools) p
         WHERE tier = 'hot' OR (tier = 'warm' AND n <= $1) OR (tier = 'cold' AND n <= $2)
         ORDER BY tier, n",
    )
    .bind(warm)
    .bind(cold)
    .fetch_all(pg)
    .await?)
}

/// One thing the brain did, as the Brain Cam's feed reads it. `kind`:
/// found, passed, failed, tier, liquidity, holders, research, the live chain
/// watch's graduated, look, take and move, and System 1's journal records
/// intent, refusal, outcome. `key` is unique per row.
#[derive(Clone, Debug, sqlx::FromRow)]
pub struct MindRow {
    pub kind: String,
    pub key: String,
    pub at: DateTime<Utc>,
    pub pool: Option<String>,
    pub name: Option<String>,
    pub data: Value,
}

/// The Brain Cam's windows: what the brain did in (`since`, `until`],
/// System 1's journal records in (`s1_since`, `s1_until`] (the feed shows
/// those late), and the study's liquidity reads after `liquidity_since` (the
/// newest two minutes only: they come every few minutes, sometimes as more
/// than one batch a minute).
#[derive(Clone, Copy, Debug)]
pub struct MindWindow {
    pub since: DateTime<Utc>,
    pub until: DateTime<Utc>,
    pub s1_since: DateTime<Utc>,
    pub s1_until: DateTime<Utc>,
    pub liquidity_since: DateTime<Utc>,
    pub limit: i64,
}

/// What the brain did in the window, newest first, at most `limit`. A
/// liquidity read is one minute of the study's reserve readings (at least
/// 20 pools; batches in the same minute are one read, at the last batch).
pub async fn mind_events(pg: &PgPool, w: MindWindow) -> anyhow::Result<Vec<MindRow>> {
    Ok(sqlx::query_as(
        "SELECT * FROM (
           SELECT 'found' AS kind, 'f:' || c.pool AS key, c.found_at AS at, c.pool AS pool, p.name AS name,
                  jsonb_build_object('created_at', p.created_at, 'dex', p.dex) AS data
           FROM candidates c LEFT JOIN pools p ON p.address = c.pool
           WHERE c.found_at > $1 AND c.found_at <= $2 AND NOT ('graduation' = ANY(c.found_by))
         UNION ALL
           SELECT 'graduated', 'g:' || g.pool, g.graduated_at, g.pool, p.name,
                  jsonb_build_object('quote_raw', g.quote_raw::text,
                    'nth', (SELECT count(*) FROM community_graduations g2
                            WHERE g2.graduated_at >= date_trunc('day', g.graduated_at) AND g2.graduated_at <= g.graduated_at))
           FROM community_graduations g LEFT JOIN pools p ON p.address = g.pool
           WHERE g.graduated_at > $1 AND g.graduated_at <= $2
         UNION ALL
           SELECT 'look', 'k:' || k.pool || ':' || k.stage, k.at, k.pool, p.name,
                  jsonb_build_object('stage', k.stage, 'facts', k.facts,
                    'path', (SELECT jsonb_agg(jsonb_build_object('stage', k2.stage, 'sol', k2.facts->'sol') ORDER BY k2.at, k2.stage)
                             FROM community_looks k2 WHERE k2.pool = k.pool AND k2.at <= k.at))
           FROM community_looks k LEFT JOIN pools p ON p.address = k.pool
           WHERE k.at > $1 AND k.at <= $2
         UNION ALL
           SELECT 'take', 'a:' || t.pool || ':' || t.stage, t.at, t.pool, p.name,
                  jsonb_build_object('stage', t.stage, 'text', t.text)
           FROM community_takes t LEFT JOIN pools p ON p.address = t.pool
           WHERE t.shown AND t.at > $1 AND t.at <= $2
         UNION ALL
           SELECT 'move', 'm:' || m.id, m.at, m.pool, p.name,
                  jsonb_build_object('move', m.kind, 'sol', m.sol, 'share', m.share, 'before_sol', m.before_sol,
                                     'after_sol', m.after_sol, 'window_s', m.window_s)
           FROM community_moves m LEFT JOIN pools p ON p.address = m.pool
           WHERE m.at > $1 AND m.at <= $2
         UNION ALL
           SELECT CASE WHEN s.pass THEN 'passed' ELSE 'failed' END, 's:' || s.id, s.at, s.pool, p.name,
                  jsonb_build_object('rules', s.rules)
           FROM screens s LEFT JOIN pools p ON p.address = s.pool
           WHERE s.at > $1 AND s.at <= $2
         UNION ALL
           SELECT 'tier', 't:' || a.pool || ':' || (extract(epoch FROM a.at) * 1000000)::bigint, a.at, a.pool, p.name,
                  jsonb_build_object('from', a.tier_from, 'to', a.tier_to, 'reason', a.reason)
           FROM attention_log a LEFT JOIN pools p ON p.address = a.pool
           WHERE a.at > $1 AND a.at <= $2
         UNION ALL
           (SELECT 'liquidity', 'l:' || (extract(epoch FROM date_trunc('minute', r.available_at)) * 1000000)::bigint,
                   max(r.available_at), NULL, NULL, jsonb_build_object('count', count(DISTINCT r.pool))
            FROM pool_reserves r
            WHERE r.available_at > $6 AND r.available_at <= $2
            GROUP BY date_trunc('minute', r.available_at) HAVING count(DISTINCT r.pool) >= 20
            ORDER BY date_trunc('minute', r.available_at) DESC LIMIT 2)
         UNION ALL
           SELECT 'holders', 'h:' || x.mint || ':' || (extract(epoch FROM x.fetched_at) * 1000000)::bigint, x.fetched_at,
                  p.address, p.name, '{}'::jsonb
           FROM token_extras x
           JOIN LATERAL (SELECT address, name FROM pools WHERE base_mint = x.mint
                         ORDER BY volume_h24_usd DESC NULLS LAST, address LIMIT 1) p ON true
           WHERE x.kind = 'holders_chart' AND x.evidence IS NOT NULL
             AND x.fetched_at > $1 AND x.fetched_at <= $2
         UNION ALL
           SELECT 'research', 'r:' || r.id || ':' || e.state, e.at,
                  CASE WHEN a.subject LIKE 'pool:%' THEN substr(a.subject, 6) END, p.name,
                  jsonb_build_object('round', r.id, 'state', e.state,
                                     'title', coalesce(cc.title, a.reason, a.subject),
                                     'holders', coalesce(cc.kind = 'question', false))
           FROM community_rounds r
           CROSS JOIN LATERAL (VALUES ('started', r.research_started_at), ('done', r.research_done_at)) e(state, at)
           LEFT JOIN community_candidates cc ON cc.id = r.winner_candidate_id
           LEFT JOIN agenda a ON a.id = r.research_agenda_id
           LEFT JOIN pools p ON a.subject = 'pool:' || p.address
           WHERE e.at > $1 AND e.at <= $2 AND (e.state = 'started' OR r.research_state = 'done')
         UNION ALL
           SELECT j.kind, 'j:' || j.seq, j.at, p.address, p.name, j.record
           FROM journal j LEFT JOIN pools p ON p.instrument_id = j.instrument
           WHERE j.kind IN ('intent', 'refusal', 'outcome') AND j.at > $3 AND j.at <= $4
         ) e
         ORDER BY at DESC, key LIMIT $5",
    )
    .bind(w.since)
    .bind(w.until)
    .bind(w.s1_since)
    .bind(w.s1_until)
    .bind(w.limit)
    .bind(w.liquidity_since)
    .fetch_all(pg)
    .await?)
}

/// Since `since`: candidates found, screens run and screens passed, the
/// pools in `exclude` left out.
pub async fn mind_today(
    pg: &PgPool,
    since: DateTime<Utc>,
    exclude: &[String],
) -> anyhow::Result<(i64, i64, i64)> {
    Ok(sqlx::query_as(
        "SELECT (SELECT count(*) FROM candidates WHERE found_at >= $1 AND pool <> ALL($2)),
                (SELECT count(*) FROM screens WHERE at >= $1 AND pool <> ALL($2)),
                (SELECT count(*) FROM screens WHERE at >= $1 AND pass AND pool <> ALL($2))",
    )
    .bind(since)
    .bind(exclude)
    .fetch_one(pg)
    .await?)
}

/// The latest round's research the Brain Cam shows: the most recently started.
#[derive(Clone, Debug, sqlx::FromRow)]
pub struct MindResearch {
    pub round: i64,
    pub state: String,
    pub started_at: DateTime<Utc>,
    pub title: String,
    pub subject: Option<String>,
    pub name: Option<String>,
    pub conversation_id: Option<i64>,
    pub detail: Option<String>,
    /// `winner` (the vote reached quorum) or `brain_top` (the brain's own pick).
    pub kind: Option<String>,
    /// The winning candidate's kind: `agenda` (one of the brain's questions) or `question` (a holder's).
    pub winner_kind: Option<String>,
    /// Model calls the research has made so far.
    pub steps: i64,
}

pub async fn mind_research(pg: &PgPool) -> anyhow::Result<Option<MindResearch>> {
    Ok(sqlx::query_as(
        "SELECT r.id AS round, r.research_state AS state, r.research_started_at AS started_at,
                coalesce(cc.title, a.reason, a.subject, 'the brain''s own top question') AS title,
                a.subject, p.name, r.research_conversation_id AS conversation_id, r.research_detail AS detail,
                r.research_kind AS kind, cc.kind AS winner_kind,
                (SELECT count(*) FROM chat_calls k WHERE k.conversation_id = r.research_conversation_id) AS steps
         FROM community_rounds r
         LEFT JOIN community_candidates cc ON cc.id = r.winner_candidate_id
         LEFT JOIN agenda a ON a.id = r.research_agenda_id
         LEFT JOIN pools p ON a.subject = 'pool:' || p.address
         WHERE r.research_started_at IS NOT NULL AND r.research_state IS NOT NULL
         ORDER BY r.research_started_at DESC LIMIT 1",
    )
    .fetch_optional(pg)
    .await?)
}

/// One hour of the Brain Cam's activity strip.
#[derive(Clone, Debug, Serialize, sqlx::FromRow)]
pub struct MindHour {
    pub at: DateTime<Utc>,
    pub graduated: i64,
    pub found: i64,
    pub checked: i64,
    pub passed: i64,
    pub research: i64,
    pub system1: i64,
}

/// Each hour from `since`'s to `until`'s: coins found, checks run and passed,
/// research rounds started and System 1's paper decisions (only those at or
/// before `late`: the feed shows them late). The pools in `exclude` (and
/// their System 1 records) are left out.
pub async fn mind_hours(
    pg: &PgPool,
    since: DateTime<Utc>,
    until: DateTime<Utc>,
    late: DateTime<Utc>,
    exclude: &[String],
) -> anyhow::Result<Vec<MindHour>> {
    Ok(sqlx::query_as(
        "WITH h AS (SELECT generate_series(date_trunc('hour', $1::timestamptz), date_trunc('hour', $2::timestamptz),
                                           interval '1 hour') AS at)
         SELECT h.at,
           (SELECT count(*) FROM community_graduations g WHERE g.graduated_at >= h.at
              AND g.graduated_at < h.at + interval '1 hour' AND g.graduated_at <= $2) AS graduated,
           (SELECT count(*) FROM candidates c WHERE c.found_at >= h.at AND c.found_at < h.at + interval '1 hour'
              AND c.found_at <= $2 AND c.pool <> ALL($4)) AS found,
           (SELECT count(*) FROM screens s WHERE s.at >= h.at AND s.at < h.at + interval '1 hour'
              AND s.at <= $2 AND s.pool <> ALL($4)) AS checked,
           (SELECT count(*) FROM screens s WHERE s.at >= h.at AND s.at < h.at + interval '1 hour'
              AND s.at <= $2 AND s.pass AND s.pool <> ALL($4)) AS passed,
           (SELECT count(*) FROM community_rounds r WHERE r.research_started_at >= h.at
              AND r.research_started_at < h.at + interval '1 hour' AND r.research_started_at <= $2) AS research,
           (SELECT count(*) FROM journal j WHERE j.kind IN ('intent', 'refusal', 'outcome')
              AND j.at >= h.at AND j.at < h.at + interval '1 hour' AND j.at <= $3
              AND NOT EXISTS (SELECT 1 FROM pools p WHERE p.instrument_id = j.instrument AND p.address = ANY($4))) AS system1
         FROM h ORDER BY h.at",
    )
    .bind(since)
    .bind(until)
    .bind(late)
    .bind(exclude)
    .fetch_all(pg)
    .await?)
}

/// The rules of every check failed since `since` (newest first, at most
/// `limit`), the pools in `exclude` left out.
pub async fn mind_failed_rules(
    pg: &PgPool,
    since: DateTime<Utc>,
    exclude: &[String],
    limit: i64,
) -> anyhow::Result<Vec<Value>> {
    let rows: Vec<(Value,)> = sqlx::query_as(
        "SELECT rules FROM screens WHERE at >= $1 AND NOT pass AND pool <> ALL($2) ORDER BY at DESC LIMIT $3",
    )
    .bind(since)
    .bind(exclude)
    .bind(limit)
    .fetch_all(pg)
    .await?;
    Ok(rows.into_iter().map(|r| r.0).collect())
}

/// A busy coin System 1 watches, with its pool's latest market numbers.
#[derive(Clone, Debug, Serialize, sqlx::FromRow)]
pub struct MindHot {
    pub pool: String,
    pub name: Option<String>,
    pub tx_h1: Option<i32>,
    pub reserve_usd: Option<f64>,
}

/// Every hot pool, the busiest first.
pub async fn mind_hot(pg: &PgPool) -> anyhow::Result<Vec<MindHot>> {
    Ok(sqlx::query_as(
        "SELECT address AS pool, name, tx_h1, reserve_usd FROM pools WHERE tier = 'hot'
         ORDER BY tx_h1 DESC NULLS LAST, address",
    )
    .fetch_all(pg)
    .await?)
}

/// One coin as the Brain Cam's coin card shows it.
#[derive(Clone, Debug, Serialize, sqlx::FromRow)]
pub struct MindCoinCard {
    pub pool: String,
    pub name: Option<String>,
    pub dex: Option<String>,
    pub tier: String,
    pub reason: Option<String>,
    pub tier_since: DateTime<Utc>,
    pub created_at: Option<DateTime<Utc>>,
    pub first_seen: DateTime<Utc>,
    pub found_at: Option<DateTime<Utc>>,
    pub reserve_usd: Option<f64>,
    pub tx_h1: Option<i32>,
    pub tx_h24: Option<i32>,
    pub buyers_h24: Option<i32>,
    pub sellers_h24: Option<i32>,
}

pub async fn mind_coin(pg: &PgPool, pool: &str) -> anyhow::Result<Option<MindCoinCard>> {
    Ok(sqlx::query_as(
        "SELECT p.address AS pool, p.name, p.dex, p.tier, p.tier_reason AS reason, p.tier_since, p.created_at,
                p.first_seen, c.found_at, p.reserve_usd, p.tx_h1, p.tx_h24, p.buyers_h24, p.sellers_h24
         FROM pools p LEFT JOIN candidates c ON c.pool = p.address
         WHERE p.address = $1",
    )
    .bind(pool)
    .fetch_optional(pg)
    .await?)
}

/// A coin's latest check: when, whether it passed, and each rule.
pub async fn mind_last_screen(
    pg: &PgPool,
    pool: &str,
) -> anyhow::Result<Option<(DateTime<Utc>, bool, Value)>> {
    Ok(sqlx::query_as(
        "SELECT at, pass, rules FROM screens WHERE pool = $1 ORDER BY at DESC LIMIT 1",
    )
    .bind(pool)
    .fetch_optional(pg)
    .await?)
}

/// The research rounds about a coin (their agenda item's subject is the
/// pool), newest first: round, title, research state.
pub async fn mind_coin_research(
    pg: &PgPool,
    pool: &str,
) -> anyhow::Result<Vec<(i64, String, Option<String>)>> {
    Ok(sqlx::query_as(
        "SELECT r.id, coalesce(cc.title, a.reason, a.subject), r.research_state
         FROM community_rounds r
         JOIN agenda a ON a.id = r.research_agenda_id
         LEFT JOIN community_candidates cc ON cc.id = r.winner_candidate_id
         WHERE a.subject = 'pool:' || $1 AND r.research_started_at IS NOT NULL
         ORDER BY r.id DESC LIMIT 10",
    )
    .bind(pool)
    .fetch_all(pg)
    .await?)
}

/// System 1's paper decisions on a coin at or before `until` (the feed shows
/// them late), newest first, at most `limit`, as feed rows.
pub async fn mind_coin_system1(
    pg: &PgPool,
    pool: &str,
    until: DateTime<Utc>,
    limit: i64,
) -> anyhow::Result<Vec<MindRow>> {
    Ok(sqlx::query_as(
        "SELECT j.kind, 'j:' || j.seq AS key, j.at, p.address AS pool, p.name, j.record AS data
         FROM journal j JOIN pools p ON p.instrument_id = j.instrument
         WHERE p.address = $1 AND j.kind IN ('intent', 'refusal', 'outcome') AND j.at <= $2
         ORDER BY j.at DESC, j.seq DESC LIMIT $3",
    )
    .bind(pool)
    .bind(until)
    .bind(limit)
    .fetch_all(pg)
    .await?)
}

/// A coin found, or a check run, today.
#[derive(Clone, Debug, sqlx::FromRow)]
pub struct MindTodayRow {
    pub at: DateTime<Utc>,
    pub pool: String,
    pub name: Option<String>,
    /// Checks only: whether it passed, and its rules.
    pub pass: Option<bool>,
    pub rules: Option<Value>,
}

/// Since `since`, newest first (at most `limit` each): the coins found and
/// the checks run, the pools in `exclude` left out.
pub async fn mind_today_lists(
    pg: &PgPool,
    since: DateTime<Utc>,
    exclude: &[String],
    limit: i64,
) -> anyhow::Result<(Vec<MindTodayRow>, Vec<MindTodayRow>)> {
    let found = sqlx::query_as(
        "SELECT c.found_at AS at, c.pool, p.name, NULL::boolean AS pass, NULL::jsonb AS rules
         FROM candidates c LEFT JOIN pools p ON p.address = c.pool
         WHERE c.found_at >= $1 AND c.pool <> ALL($2) ORDER BY c.found_at DESC, c.pool LIMIT $3",
    )
    .bind(since)
    .bind(exclude)
    .bind(limit)
    .fetch_all(pg)
    .await?;
    let checks = sqlx::query_as(
        "SELECT s.at, s.pool, p.name, s.pass, s.rules
         FROM screens s LEFT JOIN pools p ON p.address = s.pool
         WHERE s.at >= $1 AND s.pool <> ALL($2) ORDER BY s.at DESC, s.id DESC LIMIT $3",
    )
    .bind(since)
    .bind(exclude)
    .bind(limit)
    .fetch_all(pg)
    .await?;
    Ok((found, checks))
}

// ---- the live chain watch (migration 9004) ----

/// A graduation as read from the transaction that created the coin's
/// canonical PumpSwap pool.
#[derive(Clone, Debug)]
pub struct NewGraduation {
    pub pool: String,
    pub mint: String,
    pub signature: String,
    pub slot: i64,
    pub graduated_at: DateTime<Utc>,
    pub seen_at: DateTime<Utc>,
    pub symbol: Option<String>,
    pub name: Option<String>,
    pub decimals: Option<i16>,
    pub base_raw: u64,
    pub quote_raw: u64,
    pub base_vault: String,
    pub quote_vault: String,
    pub lp_mint: String,
    pub evidence: Option<Vec<u8>>,
    pub mint_facts: Value,
    pub mint_evidence: Option<Vec<u8>>,
}

/// Stores a graduation; false when its pool was already stored.
pub async fn insert_graduation(pg: &PgPool, g: &NewGraduation) -> anyhow::Result<bool> {
    let r = sqlx::query(
        "INSERT INTO community_graduations (pool, mint, signature, slot, graduated_at, seen_at, symbol, name,
            decimals, base_raw, quote_raw, base_vault, quote_vault, lp_mint, evidence, mint_facts, mint_evidence)
         VALUES ($1,$2,$3,$4,$5,$6,$7,$8,$9,$10::numeric,$11::numeric,$12,$13,$14,$15,$16,$17)
         ON CONFLICT DO NOTHING",
    )
    .bind(&g.pool)
    .bind(&g.mint)
    .bind(&g.signature)
    .bind(g.slot)
    .bind(g.graduated_at)
    .bind(g.seen_at)
    .bind(&g.symbol)
    .bind(&g.name)
    .bind(g.decimals)
    .bind(g.base_raw.to_string())
    .bind(g.quote_raw.to_string())
    .bind(&g.base_vault)
    .bind(&g.quote_vault)
    .bind(&g.lp_mint)
    .bind(&g.evidence)
    .bind(&g.mint_facts)
    .bind(&g.mint_evidence)
    .execute(pg)
    .await?;
    Ok(r.rows_affected() == 1)
}

/// A stored graduation, with what it started with.
#[derive(Clone, Debug, Serialize, sqlx::FromRow)]
pub struct Graduation {
    pub pool: String,
    pub mint: String,
    pub signature: String,
    pub graduated_at: DateTime<Utc>,
    pub symbol: Option<String>,
    pub decimals: Option<i16>,
    pub base_raw: f64,
    pub quote_raw: f64,
    pub base_vault: String,
    pub quote_vault: String,
    pub lp_mint: String,
    pub mint_facts: Value,
    pub mint_evidence: Option<Vec<u8>>,
}

const GRAD_COLS: &str =
    "pool, mint, signature, graduated_at, symbol, decimals, base_raw::float8 AS base_raw,
     quote_raw::float8 AS quote_raw, base_vault, quote_vault, lp_mint, mint_facts, mint_evidence";

pub async fn graduation(pg: &PgPool, pool: &str) -> anyhow::Result<Option<Graduation>> {
    Ok(sqlx::query_as(sqlx::AssertSqlSafe(format!(
        "SELECT {GRAD_COLS} FROM community_graduations WHERE pool = $1"
    )))
    .bind(pool)
    .fetch_optional(pg)
    .await?)
}

/// Graduates due a look at `stage`: graduated at least `after` before `now`
/// but no more than `after + grace` (a look long overdue, after downtime, is
/// skipped rather than taken late), not looked at for `stage` yet, and (for
/// `needs`) already looked at for that earlier stage. Oldest first.
pub async fn looks_due(
    pg: &PgPool,
    stage: &str,
    needs: Option<&str>,
    now: DateTime<Utc>,
    after: chrono::Duration,
    grace: chrono::Duration,
    limit: i64,
) -> anyhow::Result<Vec<Graduation>> {
    Ok(sqlx::query_as(sqlx::AssertSqlSafe(format!(
        "SELECT {GRAD_COLS} FROM community_graduations g
         WHERE g.graduated_at <= $2 AND g.graduated_at > $3
           AND NOT EXISTS (SELECT 1 FROM community_looks k WHERE k.pool = g.pool AND k.stage = $1)
           AND ($4::text IS NULL OR EXISTS (SELECT 1 FROM community_looks k WHERE k.pool = g.pool AND k.stage = $4))
         ORDER BY g.graduated_at, g.pool LIMIT $5"
    )))
    .bind(stage)
    .bind(now - after)
    .bind(now - after - grace)
    .bind(needs)
    .bind(limit)
    .fetch_all(pg)
    .await?)
}

/// Stores a look (once per pool and stage); false if it was already there.
pub async fn insert_look(
    pg: &PgPool,
    pool: &str,
    stage: &str,
    at: DateTime<Utc>,
    facts: &Value,
    evidence: &Value,
) -> anyhow::Result<bool> {
    let r = sqlx::query(
        "INSERT INTO community_looks (pool, stage, at, facts, evidence) VALUES ($1,$2,$3,$4,$5)
         ON CONFLICT DO NOTHING",
    )
    .bind(pool)
    .bind(stage)
    .bind(at)
    .bind(facts)
    .bind(evidence)
    .execute(pg)
    .await?;
    Ok(r.rows_affected() == 1)
}

/// A coin's looks, earliest first: (stage, at, facts).
pub async fn looks_for(
    pg: &PgPool,
    pool: &str,
) -> anyhow::Result<Vec<(String, DateTime<Utc>, Value)>> {
    Ok(sqlx::query_as(
        "SELECT stage, at, facts FROM community_looks WHERE pool = $1 ORDER BY at, stage",
    )
    .bind(pool)
    .fetch_all(pg)
    .await?)
}

/// A take the model wrote, shown or kept back.
#[derive(Clone, Debug)]
pub struct NewTake {
    pub pool: String,
    pub stage: String,
    pub at: DateTime<Utc>,
    pub text: String,
    pub model: String,
    pub call_id: Option<i64>,
    pub shown: bool,
    pub why_hidden: Option<String>,
}

pub async fn insert_take(pg: &PgPool, t: &NewTake) -> anyhow::Result<bool> {
    let r = sqlx::query(
        "INSERT INTO community_takes (pool, stage, at, text, model, call_id, shown, why_hidden)
         VALUES ($1,$2,$3,$4,$5,$6,$7,$8) ON CONFLICT DO NOTHING",
    )
    .bind(&t.pool)
    .bind(&t.stage)
    .bind(t.at)
    .bind(&t.text)
    .bind(&t.model)
    .bind(t.call_id)
    .bind(t.shown)
    .bind(&t.why_hidden)
    .execute(pg)
    .await?;
    Ok(r.rows_affected() == 1)
}

/// Takes written since `since` (shown or not): the day's count.
pub async fn takes_since(pg: &PgPool, since: DateTime<Utc>) -> anyhow::Result<i64> {
    Ok(
        sqlx::query_scalar("SELECT count(*) FROM community_takes WHERE at >= $1")
            .bind(since)
            .fetch_one(pg)
            .await?,
    )
}

/// A coin's shown takes, earliest first: (stage, at, text).
pub async fn takes_for(
    pg: &PgPool,
    pool: &str,
) -> anyhow::Result<Vec<(String, DateTime<Utc>, String)>> {
    Ok(sqlx::query_as(
        "SELECT stage, at, text FROM community_takes WHERE pool = $1 AND shown ORDER BY at, stage",
    )
    .bind(pool)
    .fetch_all(pg)
    .await?)
}

/// SOL moving in or out of a watched pool, or a sharp drop.
#[derive(Clone, Debug)]
pub struct NewMove {
    pub pool: String,
    pub kind: String,
    pub at: DateTime<Utc>,
    pub sol: f64,
    pub share: f64,
    pub before_sol: f64,
    pub after_sol: f64,
    pub window_s: i32,
    pub slot: Option<i64>,
    pub evidence: Option<Vec<u8>>,
}

pub async fn insert_move(pg: &PgPool, m: &NewMove) -> anyhow::Result<i64> {
    Ok(sqlx::query_scalar(
        "INSERT INTO community_moves (pool, kind, at, sol, share, before_sol, after_sol, window_s, slot, evidence)
         VALUES ($1,$2,$3,$4,$5,$6,$7,$8,$9,$10) RETURNING id",
    )
    .bind(&m.pool)
    .bind(&m.kind)
    .bind(m.at)
    .bind(m.sol)
    .bind(m.share)
    .bind(m.before_sol)
    .bind(m.after_sol)
    .bind(m.window_s)
    .bind(m.slot)
    .bind(&m.evidence)
    .fetch_one(pg)
    .await?)
}

/// A coin's latest moves, newest first, as feed rows.
pub async fn moves_for(pg: &PgPool, pool: &str, limit: i64) -> anyhow::Result<Vec<MindRow>> {
    Ok(sqlx::query_as(
        "SELECT 'move' AS kind, 'm:' || m.id AS key, m.at, m.pool, p.name,
                jsonb_build_object('move', m.kind, 'sol', m.sol, 'share', m.share, 'before_sol', m.before_sol,
                                   'after_sol', m.after_sol, 'window_s', m.window_s) AS data
         FROM community_moves m LEFT JOIN pools p ON p.address = m.pool
         WHERE m.pool = $1 ORDER BY m.at DESC, m.id DESC LIMIT $2",
    )
    .bind(pool)
    .bind(limit)
    .fetch_all(pg)
    .await?)
}

/// A watched pool: its SOL vault (base orientation: the quote side is SOL).
#[derive(Clone, Debug, sqlx::FromRow)]
pub struct WatchPool {
    pub pool: String,
    pub quote_vault: String,
}

/// The hot PumpSwap/SOL pools whose vaults are known, the pools in
/// `exclude` left out.
pub async fn watch_pools(pg: &PgPool, exclude: &[String]) -> anyhow::Result<Vec<WatchPool>> {
    Ok(sqlx::query_as(
        "SELECT address AS pool, quote_vault FROM pools
         WHERE tier = 'hot' AND dex = 'pumpswap' AND quote_mint = 'So11111111111111111111111111111111111111112'
           AND quote_vault IS NOT NULL AND address <> ALL($1)
         ORDER BY address",
    )
    .bind(exclude)
    .fetch_all(pg)
    .await?)
}

/// Takes `credits` from the day's allowance of `cap`: the day's total
/// after, or `None` (nothing taken) when that would pass the cap.
pub async fn chain_spend(
    pg: &PgPool,
    day: chrono::NaiveDate,
    credits: i64,
    cap: i64,
) -> anyhow::Result<Option<i64>> {
    sqlx::query(
        "INSERT INTO community_chain_days (day, credits) VALUES ($1, 0) ON CONFLICT DO NOTHING",
    )
    .bind(day)
    .execute(pg)
    .await?;
    Ok(sqlx::query_scalar(
        "UPDATE community_chain_days SET credits = credits + $2 WHERE day = $1 AND credits + $2 <= $3
         RETURNING credits",
    )
    .bind(day)
    .bind(credits)
    .bind(cap)
    .fetch_optional(pg)
    .await?)
}

/// The day's credits spent so far.
pub async fn chain_spent(pg: &PgPool, day: chrono::NaiveDate) -> anyhow::Result<i64> {
    Ok(
        sqlx::query_scalar("SELECT credits FROM community_chain_days WHERE day = $1")
            .bind(day)
            .fetch_optional(pg)
            .await?
            .unwrap_or(0),
    )
}

pub async fn cursor(pg: &PgPool, name: &str) -> anyhow::Result<Option<String>> {
    Ok(
        sqlx::query_scalar("SELECT value FROM community_cursors WHERE name = $1")
            .bind(name)
            .fetch_optional(pg)
            .await?,
    )
}

pub async fn set_cursor(pg: &PgPool, name: &str, value: &str) -> anyhow::Result<()> {
    sqlx::query(
        "INSERT INTO community_cursors (name, value, at) VALUES ($1, $2, now())
         ON CONFLICT (name) DO UPDATE SET value = EXCLUDED.value, at = now()",
    )
    .bind(name)
    .bind(value)
    .execute(pg)
    .await?;
    Ok(())
}

/// Graduations since `since`, the pools in `exclude` left out.
pub async fn graduations_since(
    pg: &PgPool,
    since: DateTime<Utc>,
    exclude: &[String],
) -> anyhow::Result<i64> {
    Ok(sqlx::query_scalar(
        "SELECT count(*) FROM community_graduations WHERE graduated_at >= $1 AND pool <> ALL($2)",
    )
    .bind(since)
    .bind(exclude)
    .fetch_one(pg)
    .await?)
}

/// Today's graduations for the list, newest first.
pub async fn graduations_list(
    pg: &PgPool,
    since: DateTime<Utc>,
    exclude: &[String],
    limit: i64,
) -> anyhow::Result<Vec<MindTodayRow>> {
    Ok(sqlx::query_as(
        "SELECT g.graduated_at AS at, g.pool, p.name, NULL::boolean AS pass, NULL::jsonb AS rules
         FROM community_graduations g LEFT JOIN pools p ON p.address = g.pool
         WHERE g.graduated_at >= $1 AND g.pool <> ALL($2) ORDER BY g.graduated_at DESC, g.pool LIMIT $3",
    )
    .bind(since)
    .bind(exclude)
    .bind(limit)
    .fetch_all(pg)
    .await?)
}

/// A graduate still waiting for its first (15-minute) look.
#[derive(Clone, Debug, sqlx::FromRow)]
pub struct WaitingGraduate {
    pub pool: String,
    pub name: Option<String>,
    pub symbol: Option<String>,
    pub graduated_at: DateTime<Utc>,
}

/// Graduates after `since` with no 15-minute look yet, the pools in
/// `exclude` left out, newest first, at most `limit` (the Brain Cam's
/// countdowns).
pub async fn graduates_waiting(
    pg: &PgPool,
    since: DateTime<Utc>,
    exclude: &[String],
    limit: i64,
) -> anyhow::Result<Vec<WaitingGraduate>> {
    Ok(sqlx::query_as(
        "SELECT g.pool, p.name, g.symbol, g.graduated_at
         FROM community_graduations g LEFT JOIN pools p ON p.address = g.pool
         WHERE g.graduated_at > $1 AND g.pool <> ALL($2)
           AND NOT EXISTS (SELECT 1 FROM community_looks k WHERE k.pool = g.pool AND k.stage = '15m')
         ORDER BY g.graduated_at DESC, g.pool LIMIT $3",
    )
    .bind(since)
    .bind(exclude)
    .bind(limit)
    .fetch_all(pg)
    .await?)
}

/// A graduate's latest look: the SOL its pool started with and had then.
#[derive(Clone, Debug, sqlx::FromRow)]
pub struct LatestLook {
    pub pool: String,
    pub name: Option<String>,
    pub symbol: Option<String>,
    pub sol_start: Option<f64>,
    pub sol: Option<f64>,
    pub stage: String,
    pub at: DateTime<Utc>,
}

/// The latest look at each coin that graduated since `since`, the pools in
/// `exclude` left out (the Brain Cam's leaderboard).
pub async fn latest_looks(
    pg: &PgPool,
    since: DateTime<Utc>,
    exclude: &[String],
) -> anyhow::Result<Vec<LatestLook>> {
    Ok(sqlx::query_as(
        "SELECT DISTINCT ON (k.pool) k.pool, p.name, g.symbol,
                (k.facts->>'sol_start')::float8 AS sol_start, (k.facts->>'sol')::float8 AS sol, k.stage, k.at
         FROM community_looks k
         JOIN community_graduations g ON g.pool = k.pool
         LEFT JOIN pools p ON p.address = k.pool
         WHERE g.graduated_at >= $1 AND k.pool <> ALL($2)
         ORDER BY k.pool, k.at DESC, k.stage DESC",
    )
    .bind(since)
    .bind(exclude)
    .fetch_all(pg)
    .await?)
}

/// Graduates since `since` whose latest check passed: the attention pass
/// weighs them for the inner shell (the brain's hook).
pub async fn passed_graduates(pg: &PgPool, since: DateTime<Utc>) -> anyhow::Result<Vec<String>> {
    Ok(sqlx::query_scalar(
        "SELECT g.pool FROM community_graduations g
         WHERE g.graduated_at >= $1
           AND (SELECT s.pass FROM screens s WHERE s.pool = g.pool ORDER BY s.at DESC, s.id DESC LIMIT 1)
         ORDER BY g.pool",
    )
    .bind(since)
    .fetch_all(pg)
    .await?)
}

/// Moves a cold pool to the middle shell, logged like the attention
/// pass's moves; false if it wasn't cold.
pub async fn warm_up(
    pg: &PgPool,
    pool: &str,
    reason: &str,
    at: DateTime<Utc>,
) -> anyhow::Result<bool> {
    let mut tx = pg.begin().await?;
    let r = sqlx::query(
        "UPDATE pools SET tier = 'warm', tier_since = $3, tier_reason = $2 WHERE address = $1 AND tier = 'cold'",
    )
    .bind(pool)
    .bind(reason)
    .bind(at)
    .execute(&mut *tx)
    .await?;
    if r.rows_affected() == 1 {
        sqlx::query(
            "INSERT INTO attention_log (at, pool, tier_from, tier_to, score, reason) VALUES ($3, $1, 'cold', 'warm', 0, $2)",
        )
        .bind(pool)
        .bind(reason)
        .bind(at)
        .execute(&mut *tx)
        .await?;
    }
    tx.commit().await?;
    Ok(r.rows_affected() == 1)
}

/// The latest SOL price in USD: Jupiter's SOL→USDC quote (the brain's
/// quotes job, every 30 s) within `max_age`, else CoinGecko's SOL reference
/// price within it; with when it was read and where from.
pub async fn sol_usd(
    pg: &PgPool,
    now: DateTime<Utc>,
    max_age: chrono::Duration,
) -> anyhow::Result<Option<(f64, DateTime<Utc>, &'static str)>> {
    const WSOL: &str = "So11111111111111111111111111111111111111112";
    const USDC: &str = "EPjFWdd5AufqSSqeM2qN1xzybapC8G4wEGGkZwyTDt1v";
    let q: Option<(f64, DateTime<Utc>)> = sqlx::query_as(
        "SELECT (amount_out::float8 / 1e6) / (amount_in::float8 / 1e9), event_time FROM external_quotes
         WHERE mint_in = $1 AND mint_out = $2 AND amount_in > 0 AND event_time > $3 AND event_time <= $4
         ORDER BY event_time DESC LIMIT 1",
    )
    .bind(WSOL)
    .bind(USDC)
    .bind(now - max_age)
    .bind(now)
    .fetch_optional(pg)
    .await?;
    if let Some((usd, at)) = q.filter(|(u, _)| u.is_finite() && *u > 0.0) {
        return Ok(Some((usd, at, "jupiter")));
    }
    let r: Option<(f64, DateTime<Utc>)> = sqlx::query_as(
        "SELECT usd, event_time FROM price_refs WHERE asset = $1 AND event_time > $2 AND event_time <= $3
         ORDER BY event_time DESC LIMIT 1",
    )
    .bind(WSOL)
    .bind(now - max_age)
    .bind(now)
    .fetch_optional(pg)
    .await?;
    Ok(r.filter(|(u, _)| u.is_finite() && *u > 0.0)
        .map(|(u, at)| (u, at, "coingecko")))
}

/// Keeps the pool row's size and activity current from a look (the
/// attention pass reads them).
pub async fn set_pool_live(
    pg: &PgPool,
    pool: &str,
    reserve_usd: Option<f64>,
    tx_h1: Option<i32>,
) -> anyhow::Result<()> {
    sqlx::query(
        "UPDATE pools SET reserve_usd = COALESCE($2, reserve_usd), tx_h1 = COALESCE($3, tx_h1), last_seen = now()
         WHERE address = $1",
    )
    .bind(pool)
    .bind(reserve_usd)
    .bind(tx_h1)
    .execute(pg)
    .await?;
    Ok(())
}

// ---- "Check a coin" (migration 9005) ----

/// Stores a fresh coin check; its id.
pub async fn insert_check(
    pg: &PgPool,
    mint: &str,
    at: DateTime<Utc>,
    result: &Value,
    evidence: &Value,
    credits: i32,
    took: bool,
) -> anyhow::Result<i64> {
    Ok(sqlx::query_scalar(
        "INSERT INTO community_checks (mint, at, result, evidence, credits, took)
         VALUES ($1, $2, $3, $4, $5, $6) RETURNING id",
    )
    .bind(mint)
    .bind(at)
    .bind(result)
    .bind(evidence)
    .bind(credits)
    .bind(took)
    .fetch_one(pg)
    .await?)
}

/// The latest check of `mint` made at or after `since`: (when, result).
pub async fn recent_check(
    pg: &PgPool,
    mint: &str,
    since: DateTime<Utc>,
) -> anyhow::Result<Option<(DateTime<Utc>, Value)>> {
    Ok(sqlx::query_as(
        "SELECT at, result FROM community_checks WHERE mint = $1 AND at >= $2 ORDER BY at DESC LIMIT 1",
    )
    .bind(mint)
    .bind(since)
    .fetch_optional(pg)
    .await?)
}

/// Fresh checks since `since`, and how many of them asked for a take.
pub async fn checks_since(pg: &PgPool, since: DateTime<Utc>) -> anyhow::Result<(i64, i64)> {
    Ok(sqlx::query_as(
        "SELECT count(*), count(*) FILTER (WHERE took) FROM community_checks WHERE at >= $1",
    )
    .bind(since)
    .fetch_one(pg)
    .await?)
}

/// The checks stored in `day` (UTC), as SQL over its start `$1`: what a
/// day's count of attempts starts from when it has no row yet (the day the
/// attempts began to be counted, checks made earlier that day count).
const CHECKS_IN_DAY: &str = "(SELECT count(*)::int FROM community_checks
    WHERE at >= $1::date::timestamp AT TIME ZONE 'UTC'
      AND at < ($1::date + 1)::timestamp AT TIME ZONE 'UTC')";

/// Counts one attempt at a fresh coin check in `day`, if fewer than `cap`
/// were made: in one statement, so checks at the same time can't pass the
/// cap together. A day's first attempt starts from the checks already
/// stored that day. Whether it was counted.
pub async fn take_check_attempt(
    pg: &PgPool,
    day: chrono::NaiveDate,
    cap: i64,
) -> anyhow::Result<bool> {
    if cap <= 0 {
        return Ok(false);
    }
    let n: Option<i32> = sqlx::query_scalar(sqlx::AssertSqlSafe(format!(
        "INSERT INTO community_check_days (day, attempts)
         SELECT $1, s.n + 1 FROM (SELECT {CHECKS_IN_DAY} AS n) s WHERE s.n < $2
         ON CONFLICT (day) DO UPDATE SET attempts = community_check_days.attempts + 1
             WHERE community_check_days.attempts < $2
         RETURNING attempts"
    )))
    .bind(day)
    .bind(cap.min(i32::MAX as i64) as i32)
    .fetch_optional(pg)
    .await?;
    Ok(n.is_some())
}

/// Fresh coin checks attempted in `day` (found or not); a day without a
/// count yet, the checks stored that day.
pub async fn check_attempts(pg: &PgPool, day: chrono::NaiveDate) -> anyhow::Result<i64> {
    let n: i32 = sqlx::query_scalar(sqlx::AssertSqlSafe(format!(
        "SELECT coalesce((SELECT attempts FROM community_check_days WHERE day = $1), {CHECKS_IN_DAY})"
    )))
    .bind(day)
    .fetch_one(pg)
    .await?;
    Ok(n as i64)
}

/// A pool's base mint, when the brain knows the pool and it trades against
/// SOL.
pub async fn pool_base_mint(pg: &PgPool, address: &str) -> anyhow::Result<Option<String>> {
    Ok(sqlx::query_scalar(
        "SELECT base_mint FROM pools WHERE address = $1 AND quote_mint = 'So11111111111111111111111111111111111111112'",
    )
    .bind(address)
    .fetch_optional(pg)
    .await?)
}

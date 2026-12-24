//! "Ask the Brain" (migration 9006): each wallet's daily allowance, its
//! conversations and turns, and the ledger of what each ask counted and cost
//! (`community_ask_spend`, kept when a conversation is deleted). The rules
//! live in `mb_service::community::ask`; this module only reads and writes.
//! Times and days are passed in (the service's clock).

use chrono::{DateTime, NaiveDate, Utc};
use serde::Serialize;
use serde_json::Value;
use sqlx::PgPool;

use crate::chat::Usage;

/// A wallet's share-based allowance for a day.
#[derive(Clone, Debug, PartialEq, Serialize, sqlx::FromRow)]
pub struct Allowance {
    pub day: NaiveDate,
    pub wallet: String,
    pub held: f64,
    pub staked: f64,
    pub circulating: f64,
    pub share: f64,
    pub allowance: i32,
    pub tester: bool,
    pub why: Option<String>,
    pub at: DateTime<Utc>,
}

pub async fn allowance(
    pg: &PgPool,
    day: NaiveDate,
    wallet: &str,
) -> anyhow::Result<Option<Allowance>> {
    Ok(sqlx::query_as(
        "SELECT day, wallet, held, staked, circulating, share, allowance, tester, why, at
         FROM community_ask_allowances WHERE day = $1 AND wallet = $2",
    )
    .bind(day)
    .bind(wallet)
    .fetch_optional(pg)
    .await?)
}

/// Stores `a` unless the day already has one for the wallet; returns the
/// one in force (the first stored wins).
pub async fn put_allowance(pg: &PgPool, a: &Allowance) -> anyhow::Result<Allowance> {
    sqlx::query(
        "INSERT INTO community_ask_allowances (day, wallet, held, staked, circulating, share, allowance, tester, why, at)
         VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10) ON CONFLICT (day, wallet) DO NOTHING",
    )
    .bind(a.day)
    .bind(&a.wallet)
    .bind(a.held)
    .bind(a.staked)
    .bind(a.circulating)
    .bind(a.share)
    .bind(a.allowance)
    .bind(a.tester)
    .bind(&a.why)
    .bind(a.at)
    .execute(pg)
    .await?;
    allowance(pg, a.day, &a.wallet)
        .await?
        .ok_or_else(|| anyhow::anyhow!("the allowance wasn't stored"))
}

/// Asks the wallet has used in the day.
pub async fn wallet_used(pg: &PgPool, day: NaiveDate, wallet: &str) -> anyhow::Result<i64> {
    Ok(sqlx::query_scalar(
        "SELECT count(*) FROM community_ask_spend WHERE day = $1 AND wallet = $2 AND counted",
    )
    .bind(day)
    .bind(wallet)
    .fetch_one(pg)
    .await?)
}

/// Asks counted site-wide in the day, and what the day's asks cost (USD).
pub async fn site_used(pg: &PgPool, day: NaiveDate) -> anyhow::Result<(i64, f64)> {
    let (n, usd): (i64, f64) = sqlx::query_as(
        "SELECT count(*) FILTER (WHERE counted), coalesce(sum(cost_usd), 0)::float8
         FROM community_ask_spend WHERE day = $1",
    )
    .bind(day)
    .fetch_one(pg)
    .await?;
    Ok((n, usd))
}

/// The conversation a turn goes in: `id` when the wallet owns it (else
/// `None`), or a new one titled `title`.
pub async fn conversation_for(
    pg: &PgPool,
    wallet: &str,
    id: Option<i64>,
    title: &str,
    now: DateTime<Utc>,
) -> anyhow::Result<Option<i64>> {
    match id {
        Some(id) => Ok(sqlx::query_scalar(
            "SELECT id FROM community_ask_conversations WHERE id = $1 AND wallet = $2",
        )
        .bind(id)
        .bind(wallet)
        .fetch_optional(pg)
        .await?),
        None => Ok(Some(
            sqlx::query_scalar(
                "INSERT INTO community_ask_conversations (wallet, title, created_at, updated_at)
                 VALUES ($1, $2, $3, $3) RETURNING id",
            )
            .bind(wallet)
            .bind(title)
            .bind(now)
            .fetch_one(pg)
            .await?,
        )),
    }
}

/// A new turn to reserve.
#[derive(Clone, Debug)]
pub struct NewTurn<'a> {
    pub day: NaiveDate,
    pub wallet: &'a str,
    pub conversation: i64,
    pub question: &'a str,
    pub about: Option<&'a str>,
    pub model: &'a str,
    pub now: DateTime<Utc>,
    /// The wallet's asks for the day, the site's, and the day's spend cap.
    pub allowance: i64,
    pub site_cap: i64,
    pub usd_cap: f64,
}

/// What reserving an ask came to.
#[derive(Clone, Debug, PartialEq)]
pub enum Reserved {
    Turn(i64),
    WalletLimit,
    SiteLimit,
    Budget,
}

/// Counts an ask and opens its turn, if the wallet, the site and the day's
/// budget all have room: checked and written in one transaction, one
/// reservation at a time (an advisory lock), so two asks at once can't both
/// take the last one.
pub async fn reserve(pg: &PgPool, t: &NewTurn<'_>) -> anyhow::Result<Reserved> {
    let mut tx = pg.begin().await?;
    sqlx::query("SELECT pg_advisory_xact_lock(hashtext('community_ask_reserve'))")
        .execute(&mut *tx)
        .await?;
    let used: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM community_ask_spend WHERE day = $1 AND wallet = $2 AND counted",
    )
    .bind(t.day)
    .bind(t.wallet)
    .fetch_one(&mut *tx)
    .await?;
    let (site, usd): (i64, f64) = sqlx::query_as(
        "SELECT count(*) FILTER (WHERE counted), coalesce(sum(cost_usd), 0)::float8
         FROM community_ask_spend WHERE day = $1",
    )
    .bind(t.day)
    .fetch_one(&mut *tx)
    .await?;
    if used >= t.allowance {
        return Ok(Reserved::WalletLimit);
    }
    if site >= t.site_cap {
        return Ok(Reserved::SiteLimit);
    }
    if usd >= t.usd_cap {
        return Ok(Reserved::Budget);
    }
    let turn: i64 = sqlx::query_scalar(
        "INSERT INTO community_ask_turns (conversation, wallet, at, question, about, model, counted)
         VALUES ($1, $2, $3, $4, $5, $6, true) RETURNING id",
    )
    .bind(t.conversation)
    .bind(t.wallet)
    .bind(t.now)
    .bind(t.question)
    .bind(t.about)
    .bind(t.model)
    .fetch_one(&mut *tx)
    .await?;
    sqlx::query("INSERT INTO community_ask_spend (turn, day, wallet, at) VALUES ($1, $2, $3, $4)")
        .bind(turn)
        .bind(t.day)
        .bind(t.wallet)
        .bind(t.now)
        .execute(&mut *tx)
        .await?;
    sqlx::query("UPDATE community_ask_conversations SET updated_at = $2 WHERE id = $1")
        .bind(t.conversation)
        .bind(t.now)
        .execute(&mut *tx)
        .await?;
    tx.commit().await?;
    Ok(Reserved::Turn(turn))
}

/// Gives an ask back (it failed before the model was reached).
pub async fn uncount(pg: &PgPool, turn: i64) -> anyhow::Result<()> {
    sqlx::query("UPDATE community_ask_spend SET counted = false WHERE turn = $1")
        .bind(turn)
        .execute(pg)
        .await?;
    sqlx::query("UPDATE community_ask_turns SET counted = false WHERE id = $1")
        .bind(turn)
        .execute(pg)
        .await?;
    Ok(())
}

/// Adds one model call's tokens and cost to a turn (and the ledger).
pub async fn add_usage(pg: &PgPool, turn: i64, u: &Usage, cost: f64) -> anyhow::Result<()> {
    sqlx::query(
        "UPDATE community_ask_turns SET input_tokens = input_tokens + $2, output_tokens = output_tokens + $3,
            cache_write_tokens = cache_write_tokens + $4, cache_read_tokens = cache_read_tokens + $5,
            cost_usd = cost_usd + $6, rounds = rounds + 1 WHERE id = $1",
    )
    .bind(turn)
    .bind(u.input_tokens)
    .bind(u.output_tokens)
    .bind(u.cache_write_tokens)
    .bind(u.cache_read_tokens)
    .bind(cost)
    .execute(pg)
    .await?;
    sqlx::query("UPDATE community_ask_spend SET cost_usd = cost_usd + $2 WHERE turn = $1")
        .bind(turn)
        .bind(cost)
        .execute(pg)
        .await?;
    Ok(())
}

/// How a turn ended.
#[derive(Clone, Debug, Default)]
pub struct Finish {
    /// `done`, `failed` or `held`.
    pub state: String,
    pub answer: Option<String>,
    pub raw: Option<String>,
    pub evidence: Value,
    pub flagged: Value,
    pub chart: Option<Value>,
    pub held_back: Option<String>,
    pub error: Option<String>,
    pub tool_calls: i32,
    /// The acquisitions its lookups started or joined.
    pub acquisitions: Vec<i64>,
    /// The question it suggests for the research ballot.
    pub suggest_ballot: Option<String>,
    /// The line for a holder who doesn't stake: fetching a new coin needs
    /// staked MATRIOSHKA.
    pub stake_note: Option<String>,
}

pub async fn finish(pg: &PgPool, turn: i64, f: &Finish, now: DateTime<Utc>) -> anyhow::Result<()> {
    let evidence = if f.evidence.is_null() {
        Value::Array(vec![])
    } else {
        f.evidence.clone()
    };
    let flagged = if f.flagged.is_null() {
        Value::Array(vec![])
    } else {
        f.flagged.clone()
    };
    sqlx::query(
        "UPDATE community_ask_turns SET state = $2, answer = $3, raw = $4, evidence = $5, flagged = $6,
            chart = $7, held_back = $8, error = $9, tool_calls = $10, acquisitions = $11, suggest_ballot = $12,
            stake_note = $13
         WHERE id = $1",
    )
    .bind(turn)
    .bind(&f.state)
    .bind(&f.answer)
    .bind(&f.raw)
    .bind(&evidence)
    .bind(&flagged)
    .bind(&f.chart)
    .bind(&f.held_back)
    .bind(&f.error)
    .bind(f.tool_calls)
    .bind(&f.acquisitions)
    .bind(&f.suggest_ballot)
    .bind(&f.stake_note)
    .execute(pg)
    .await?;
    sqlx::query(
        "UPDATE community_ask_conversations SET updated_at = $2
         WHERE id = (SELECT conversation FROM community_ask_turns WHERE id = $1)",
    )
    .bind(turn)
    .bind(now)
    .execute(pg)
    .await?;
    Ok(())
}

/// A conversation in a wallet's list.
#[derive(Clone, Debug, Serialize, sqlx::FromRow)]
pub struct ConversationRow {
    pub id: i64,
    pub title: String,
    pub updated_at: DateTime<Utc>,
    pub turns: i64,
}

/// The wallet's conversations, newest first.
pub async fn conversations(
    pg: &PgPool,
    wallet: &str,
    limit: i64,
) -> anyhow::Result<Vec<ConversationRow>> {
    Ok(sqlx::query_as(
        "SELECT c.id, c.title, c.updated_at, (SELECT count(*) FROM community_ask_turns t WHERE t.conversation = c.id) AS turns
         FROM community_ask_conversations c WHERE c.wallet = $1 ORDER BY c.updated_at DESC, c.id DESC LIMIT $2",
    )
    .bind(wallet)
    .bind(limit)
    .fetch_all(pg)
    .await?)
}

/// One conversation, when `wallet` owns it.
pub async fn conversation(
    pg: &PgPool,
    id: i64,
    wallet: &str,
) -> anyhow::Result<Option<ConversationRow>> {
    Ok(sqlx::query_as(
        "SELECT c.id, c.title, c.updated_at, (SELECT count(*) FROM community_ask_turns t WHERE t.conversation = c.id) AS turns
         FROM community_ask_conversations c WHERE c.id = $1 AND c.wallet = $2",
    )
    .bind(id)
    .bind(wallet)
    .fetch_optional(pg)
    .await?)
}

/// A turn as the holder sees it (never `raw`).
#[derive(Clone, Debug, Serialize, sqlx::FromRow)]
pub struct TurnRow {
    pub id: i64,
    pub at: DateTime<Utc>,
    pub question: String,
    pub about: Option<String>,
    pub answer: Option<String>,
    pub state: String,
    pub evidence: Value,
    pub flagged: Value,
    pub chart: Option<Value>,
    pub held_back: Option<String>,
    pub error: Option<String>,
    pub acquisitions: Vec<i64>,
    pub suggest_ballot: Option<String>,
    pub stake_note: Option<String>,
}

/// A conversation's turns, oldest first (only the owner's: the caller
/// checked with [`conversation`]).
pub async fn turns(pg: &PgPool, conversation: i64, wallet: &str) -> anyhow::Result<Vec<TurnRow>> {
    Ok(sqlx::query_as(
        "SELECT id, at, question, about, answer, state, evidence, flagged, chart, held_back, error,
                acquisitions, suggest_ballot, stake_note
         FROM community_ask_turns WHERE conversation = $1 AND wallet = $2 ORDER BY id",
    )
    .bind(conversation)
    .bind(wallet)
    .fetch_all(pg)
    .await?)
}

/// The latest finished turns before `before` (question, answer), oldest
/// first, for a follow-up's context.
pub async fn context(
    pg: &PgPool,
    conversation: i64,
    before: i64,
    n: i64,
) -> anyhow::Result<Vec<(String, String)>> {
    let mut v: Vec<(String, String)> = sqlx::query_as(
        "SELECT question, answer FROM community_ask_turns
         WHERE conversation = $1 AND id < $2 AND state = 'done' AND answer IS NOT NULL
         ORDER BY id DESC LIMIT $3",
    )
    .bind(conversation)
    .bind(before)
    .bind(n)
    .fetch_all(pg)
    .await?;
    v.reverse();
    Ok(v)
}

/// Deletes a conversation and its turns, when `wallet` owns it. The ledger
/// keeps what its asks counted and cost.
pub async fn delete_conversation(pg: &PgPool, id: i64, wallet: &str) -> anyhow::Result<bool> {
    Ok(
        sqlx::query("DELETE FROM community_ask_conversations WHERE id = $1 AND wallet = $2")
            .bind(id)
            .bind(wallet)
            .execute(pg)
            .await?
            .rows_affected()
            == 1,
    )
}

/// What deleting a holder's conversation did.
#[derive(Debug, PartialEq, Eq)]
pub enum Deleted {
    Yes,
    /// Not theirs, or gone.
    NotFound,
    /// A question in it is still being answered (started within ten
    /// minutes: an older one is a turn whose run ended without finishing).
    Answering,
}

/// Deletes a holder's conversation unless one of its questions is still
/// being answered; checked and deleted in one statement.
pub async fn delete_own_conversation(
    pg: &PgPool,
    id: i64,
    wallet: &str,
    now: DateTime<Utc>,
) -> anyhow::Result<Deleted> {
    let gone = sqlx::query(
        "DELETE FROM community_ask_conversations c WHERE c.id = $1 AND c.wallet = $2
           AND NOT EXISTS (SELECT 1 FROM community_ask_turns t WHERE t.conversation = c.id
                           AND t.state = 'running' AND t.at > $3)",
    )
    .bind(id)
    .bind(wallet)
    .bind(now - chrono::Duration::minutes(10))
    .execute(pg)
    .await?
    .rows_affected();
    if gone == 1 {
        return Ok(Deleted::Yes);
    }
    Ok(if conversation(pg, id, wallet).await?.is_some() {
        Deleted::Answering
    } else {
        Deleted::NotFound
    })
}

/// Conversations with no turn for `keep_days`, and allowances and ledger
/// rows older than that; the number of rows removed.
pub async fn prune(pg: &PgPool, now: DateTime<Utc>, keep_days: i64) -> anyhow::Result<u64> {
    let cut = now - chrono::Duration::days(keep_days);
    let a = sqlx::query("DELETE FROM community_ask_conversations WHERE updated_at < $1")
        .bind(cut)
        .execute(pg)
        .await?
        .rows_affected();
    let b = sqlx::query("DELETE FROM community_ask_allowances WHERE day < $1")
        .bind(cut.date_naive())
        .execute(pg)
        .await?
        .rows_affected();
    let c = sqlx::query("DELETE FROM community_ask_spend WHERE day < $1")
        .bind(cut.date_naive())
        .execute(pg)
        .await?
        .rows_affected();
    let d = sqlx::query("DELETE FROM community_ask_lookups WHERE at < $1")
        .bind(cut)
        .execute(pg)
        .await?
        .rows_affected();
    let e = sqlx::query("DELETE FROM community_ask_acquisitions WHERE requested_at < $1")
        .bind(cut)
        .execute(pg)
        .await?
        .rows_affected();
    // The major tokens' prices are kept two weeks (lookups read one).
    let f = sqlx::query("DELETE FROM community_token_prices WHERE at < $1")
        .bind(now - chrono::Duration::days(TOKEN_PRICE_DAYS))
        .execute(pg)
        .await?
        .rows_affected();
    Ok(a + b + c + d + e + f)
}

/// How long the major tokens' prices are kept.
pub const TOKEN_PRICE_DAYS: i64 = 14;

/// A coin found by symbol or address.
#[derive(Clone, Debug, Serialize, sqlx::FromRow)]
pub struct FoundCoin {
    pub pool: String,
    pub mint: String,
    pub symbol: Option<String>,
    pub at: Option<DateTime<Utc>>,
    /// `graduated` (seen by the chain watch), else the pool's shell.
    pub source: String,
    /// The coin's name, when known (anyone's text: clean it).
    pub name: Option<String>,
}

/// Coins whose pool or mint is `address`, or whose symbol is `symbol`
/// (case aside; with `prefix`, starts with it), newest first; `ours` and
/// `mint` (the edition's own) left out.
pub async fn find_coins(
    pg: &PgPool,
    address: Option<&str>,
    symbol: Option<&str>,
    prefix: bool,
    ours: &[String],
    own_mint: &str,
    limit: i64,
) -> anyhow::Result<Vec<FoundCoin>> {
    let pattern = symbol.map(|s| {
        let s = s
            .replace('\\', "\\\\")
            .replace('%', "\\%")
            .replace('_', "\\_");
        if prefix { format!("{s}%") } else { s }
    });
    Ok(sqlx::query_as(
        "SELECT DISTINCT ON (pool) pool, mint, symbol, at, source, name FROM (
           SELECT g.pool, g.mint, g.symbol, g.graduated_at AS at, 'graduated' AS source, 0 AS rank, g.name
             FROM community_graduations g
            WHERE g.pool = $1 OR g.mint = $1 OR upper(g.symbol) LIKE upper($2) ESCAPE '\\'
           UNION ALL
           SELECT p.address, p.base_mint, nullif(split_part(p.name, ' / ', 1), ''), coalesce(p.created_at, p.first_seen), p.tier, 1,
                  (SELECT t.name FROM tokens t WHERE t.mint = p.base_mint)
             FROM pools p
            WHERE p.address = $1 OR p.base_mint = $1 OR upper(split_part(p.name, ' / ', 1)) LIKE upper($2) ESCAPE '\\'
         ) x
         WHERE NOT (pool = ANY($3)) AND mint <> $4
         ORDER BY pool, rank",
    )
    .bind(address)
    .bind(pattern)
    .bind(ours)
    .bind(own_mint)
    .fetch_all(pg)
    .await
    .map(|mut v: Vec<FoundCoin>| {
        v.sort_by(|a, b| b.at.cmp(&a.at).then(a.pool.cmp(&b.pool)));
        v.truncate(limit.max(0) as usize);
        v
    })?)
}

/// The newest graduation, look and check (when the data was last fed).
pub async fn freshness(
    pg: &PgPool,
) -> anyhow::Result<(
    Option<DateTime<Utc>>,
    Option<DateTime<Utc>>,
    Option<DateTime<Utc>>,
)> {
    Ok(sqlx::query_as(
        "SELECT (SELECT max(graduated_at) FROM community_graduations),
                (SELECT max(at) FROM community_looks),
                (SELECT max(at) FROM screens)",
    )
    .fetch_one(pg)
    .await?)
}

/// The pool of a coin the chain watch saw graduate, by its mint.
pub async fn graduated_pool_of(pg: &PgPool, mint: &str) -> anyhow::Result<Option<String>> {
    Ok(sqlx::query_scalar(
        "SELECT pool FROM community_graduations WHERE mint = $1 ORDER BY graduated_at DESC LIMIT 1",
    )
    .bind(mint)
    .fetch_optional(pg)
    .await?)
}

const WSOL: &str = "So11111111111111111111111111111111111111112";
const USDC: &str = "EPjFWdd5AufqSSqeM2qN1xzybapC8G4wEGGkZwyTDt1v";

/// One candle: its bucket's start, the first, highest, lowest and last value
/// in it, and its volume (USD) when the source has one.
#[derive(Clone, Debug, PartialEq, sqlx::FromRow)]
pub struct Candle {
    pub t: DateTime<Utc>,
    pub open: f64,
    pub high: f64,
    pub low: f64,
    pub close: f64,
    pub volume: Option<f64>,
}

/// SOL's price in USD from the brain's own Jupiter quotes (SOL → USDC), in
/// buckets of `bucket_s` seconds over (`since`, `until`].
pub async fn sol_candles(
    pg: &PgPool,
    since: DateTime<Utc>,
    until: DateTime<Utc>,
    bucket_s: i64,
) -> anyhow::Result<Vec<Candle>> {
    Ok(sqlx::query_as(
        "SELECT time_bucket(make_interval(secs => $3::float8), event_time) AS t,
                first(p, event_time) AS open, max(p) AS high, min(p) AS low, last(p, event_time) AS close,
                NULL::float8 AS volume
         FROM (SELECT event_time, (amount_out::float8 / 1e6) / (amount_in::float8 / 1e9) AS p
               FROM external_quotes
               WHERE mint_in = $4 AND mint_out = $5 AND amount_in > 0 AND amount_out > 0
                 AND event_time > $1 AND event_time <= $2 AND available_at <= $2) q
         GROUP BY 1 ORDER BY 1",
    )
    .bind(since)
    .bind(until)
    .bind(bucket_s)
    .bind(WSOL)
    .bind(USDC)
    .fetch_all(pg)
    .await?)
}

/// A pool's CoinGecko candles (its token's price in USD, volume in USD),
/// regrouped into buckets of `bucket_s` seconds over (`since`, `until`].
pub async fn pool_candles(
    pg: &PgPool,
    pool: &str,
    since: DateTime<Utc>,
    until: DateTime<Utc>,
    bucket_s: i64,
) -> anyhow::Result<Vec<Candle>> {
    Ok(sqlx::query_as(
        "SELECT time_bucket(make_interval(secs => $3::float8), bucket) AS t,
                first(open, bucket) AS open, max(high) AS high, min(low) AS low, last(close, bucket) AS close,
                sum(volume_usd) AS volume
         FROM ohlcv_1m
         WHERE pool = $4 AND bucket > $1 AND bucket <= $2 AND available_at <= $2
           AND open > 0 AND high > 0 AND low > 0 AND close > 0
         GROUP BY 1 ORDER BY 1",
    )
    .bind(since)
    .bind(until)
    .bind(bucket_s)
    .bind(pool)
    .fetch_all(pg)
    .await?)
}

/// A pool's reserves read from Solana, as candles of the raw ratio quote ÷
/// base (scale by 10^(decimals − 9) for SOL per token), in buckets of
/// `bucket_s` seconds over (`since`, `until`]. No volume.
pub async fn reserve_candles(
    pg: &PgPool,
    pool: &str,
    since: DateTime<Utc>,
    until: DateTime<Utc>,
    bucket_s: i64,
) -> anyhow::Result<Vec<Candle>> {
    Ok(sqlx::query_as(
        "SELECT time_bucket(make_interval(secs => $3::float8), event_time) AS t,
                first(p, event_time) AS open, max(p) AS high, min(p) AS low, last(p, event_time) AS close,
                NULL::float8 AS volume
         FROM (SELECT event_time, quote_raw::float8 / base_raw::float8 AS p
               FROM pool_reserves
               WHERE pool = $4 AND event_time > $1 AND event_time <= $2 AND available_at <= $2
                 AND base_raw > 0 AND quote_raw > 0) q
         GROUP BY 1 ORDER BY 1",
    )
    .bind(since)
    .bind(until)
    .bind(bucket_s)
    .bind(pool)
    .fetch_all(pg)
    .await?)
}

/// What it takes to price a coin: its mint, symbol and decimals, its supply
/// (raw), its pool's quote mint, and for a graduate the pool at graduation;
/// CoinGecko's latest fully diluted value and price for its pool.
#[derive(Clone, Debug, Default, PartialEq, sqlx::FromRow)]
pub struct CoinMarket {
    pub pool: String,
    pub mint: Option<String>,
    pub symbol: Option<String>,
    pub decimals: Option<i16>,
    pub supply_raw: Option<f64>,
    pub quote_mint: Option<String>,
    pub graduated_at: Option<DateTime<Utc>>,
    pub grad_base_raw: Option<f64>,
    pub grad_quote_raw: Option<f64>,
    pub fdv_usd: Option<f64>,
    pub price_usd: Option<f64>,
}

pub async fn coin_market(pg: &PgPool, pool: &str) -> anyhow::Result<Option<CoinMarket>> {
    Ok(sqlx::query_as(
        "SELECT x.pool, coalesce(g.mint, p.base_mint) AS mint,
                coalesce(g.symbol, nullif(split_part(p.name, ' / ', 1), '')) AS symbol,
                coalesce(g.decimals, t.decimals) AS decimals,
                coalesce(nullif(g.mint_facts->>'supply', '')::float8,
                         (SELECT nullif(l.facts->>'supply', '')::float8 FROM community_looks l
                           WHERE l.pool = x.pool AND l.facts->>'supply' IS NOT NULL ORDER BY l.at DESC LIMIT 1)) AS supply_raw,
                CASE WHEN g.pool IS NOT NULL THEN $2 ELSE p.quote_mint END AS quote_mint,
                g.graduated_at, g.base_raw::float8 AS grad_base_raw, g.quote_raw::float8 AS grad_quote_raw,
                s.fdv_usd, s.price_usd
         FROM (SELECT $1::text AS pool) x
         LEFT JOIN community_graduations g ON g.pool = x.pool
         LEFT JOIN pools p ON p.address = x.pool
         LEFT JOIN tokens t ON t.mint = coalesce(g.mint, p.base_mint)
         LEFT JOIN LATERAL (SELECT fdv_usd, price_usd FROM pool_stats WHERE pool = x.pool AND price_usd > 0
                            ORDER BY event_time DESC LIMIT 1) s ON true
         WHERE g.pool IS NOT NULL OR p.address IS NOT NULL",
    )
    .bind(pool)
    .bind(WSOL)
    .fetch_optional(pg)
    .await?)
}

/// A graduate's looks in time order: when, and the facts read then.
pub async fn look_points(pg: &PgPool, pool: &str) -> anyhow::Result<Vec<(DateTime<Utc>, Value)>> {
    Ok(
        sqlx::query_as(
            "SELECT at, facts FROM (SELECT at, facts FROM community_looks WHERE pool = $1
                                    UNION ALL SELECT at, facts FROM community_long_looks WHERE pool = $1) x
             ORDER BY at",
        )
            .bind(pool)
            .fetch_all(pg)
            .await?,
    )
}

/// One kind of data the brain holds: how many records, over how many coins
/// (when it is per coin), and since when.
#[derive(Clone, Debug, PartialEq)]
pub struct Holding {
    pub kind: &'static str,
    pub records: i64,
    pub coins: Option<i64>,
    pub since: Option<DateTime<Utc>>,
}

/// What the brain holds, by kind (the kinds are named in `HOLDINGS`).
pub async fn holdings(pg: &PgPool) -> anyhow::Result<Vec<Holding>> {
    let mut out = vec![];
    // Read only, and no count may run long.
    let mut tx = pg.begin().await?;
    sqlx::query("SET TRANSACTION READ ONLY")
        .execute(&mut *tx)
        .await?;
    sqlx::query("SET LOCAL statement_timeout = '10s'")
        .execute(&mut *tx)
        .await?;
    for (kind, sql) in HOLDINGS {
        let (records, coins, since): (i64, Option<i64>, Option<DateTime<Utc>>) =
            sqlx::query_as(*sql)
                .bind(WSOL)
                .bind(USDC)
                .fetch_one(&mut *tx)
                .await?;
        out.push(Holding {
            kind,
            records,
            coins,
            since,
        });
    }
    tx.rollback().await?;
    Ok(out)
}

/// Each kind the brain holds and how it is counted. Every kind here must
/// have a lookup that reads it (the service's tests check).
pub const HOLDINGS: &[(&str, &str)] = &[
    (
        "sol_price",
        "SELECT count(*), NULL::bigint, min(event_time) FROM external_quotes
         WHERE mint_in = $1 AND mint_out = $2 AND amount_in > 0 AND amount_out > 0",
    ),
    (
        "coin_candles",
        "SELECT count(*), count(DISTINCT pool), min(bucket) FROM ohlcv_1m WHERE $1::text IS NOT NULL AND $2::text IS NOT NULL",
    ),
    (
        "coin_reserves",
        "SELECT count(*), count(DISTINCT pool), min(event_time) FROM pool_reserves WHERE $1::text IS NOT NULL AND $2::text IS NOT NULL",
    ),
    (
        "graduations",
        "SELECT count(*), count(*), min(graduated_at) FROM community_graduations WHERE $1::text IS NOT NULL AND $2::text IS NOT NULL",
    ),
    (
        "looks",
        "SELECT count(*), count(DISTINCT pool), min(at) FROM community_looks WHERE $1::text IS NOT NULL AND $2::text IS NOT NULL",
    ),
    (
        "checks",
        "SELECT count(*), count(DISTINCT pool), min(at) FROM screens WHERE $1::text IS NOT NULL AND $2::text IS NOT NULL",
    ),
    (
        "moves",
        "SELECT count(*), count(DISTINCT pool), min(at) FROM community_moves WHERE $1::text IS NOT NULL AND $2::text IS NOT NULL",
    ),
    (
        "research",
        "SELECT count(*), NULL::bigint, min(opened_at) FROM community_rounds WHERE $1::text IS NOT NULL AND $2::text IS NOT NULL",
    ),
    (
        "token_prices",
        "SELECT count(*), count(DISTINCT mint), min(at) FROM community_token_prices WHERE $1::text IS NOT NULL AND $2::text IS NOT NULL",
    ),
    (
        "long_looks",
        "SELECT count(*), count(DISTINCT pool), min(at) FROM community_long_looks WHERE $1::text IS NOT NULL AND $2::text IS NOT NULL",
    ),
];

// ---- learning from asks (migration 9009) ----

/// One lookup an ask made and what came of it.
#[derive(Clone, Debug)]
pub struct NewLookup<'a> {
    pub turn: i64,
    pub at: DateTime<Utc>,
    pub tool: &'a str,
    pub coin: Option<&'a str>,
    /// `found`, `empty`, `too_little`, `refused` or `error`.
    pub outcome: &'a str,
    pub detail: Option<&'a str>,
}

pub async fn add_lookup(pg: &PgPool, l: &NewLookup<'_>) -> anyhow::Result<()> {
    sqlx::query(
        "INSERT INTO community_ask_lookups (turn, at, tool, coin, outcome, detail) VALUES ($1, $2, $3, $4, $5, $6)",
    )
    .bind(l.turn)
    .bind(l.at)
    .bind(l.tool)
    .bind(l.coin)
    .bind(l.outcome)
    .bind(l.detail)
    .execute(pg)
    .await?;
    Ok(())
}

/// A lookup as the insights read it.
#[derive(Clone, Debug, PartialEq, sqlx::FromRow)]
pub struct LookupRow {
    pub turn: i64,
    pub tool: String,
    pub coin: Option<String>,
    pub outcome: String,
}

pub async fn lookups_since(pg: &PgPool, since: DateTime<Utc>) -> anyhow::Result<Vec<LookupRow>> {
    Ok(sqlx::query_as(
        "SELECT turn, tool, coin, outcome FROM community_ask_lookups WHERE at >= $1 ORDER BY id",
    )
    .bind(since)
    .fetch_all(pg)
    .await?)
}

/// A turn as the insights read it (its question, never its wallet).
#[derive(Clone, Debug, PartialEq, sqlx::FromRow)]
pub struct InsightTurn {
    pub id: i64,
    pub at: DateTime<Utc>,
    pub question: String,
    pub state: String,
    pub answer: Option<String>,
    pub suggest_ballot: Option<String>,
}

/// The turns asked since `since` (at most `limit`, newest first).
pub async fn turns_since(
    pg: &PgPool,
    since: DateTime<Utc>,
    limit: i64,
) -> anyhow::Result<Vec<InsightTurn>> {
    Ok(sqlx::query_as(
        "SELECT id, at, question, state, answer, suggest_ballot FROM community_ask_turns
         WHERE at >= $1 ORDER BY at DESC, id DESC LIMIT $2",
    )
    .bind(since)
    .bind(limit)
    .fetch_all(pg)
    .await?)
}

/// What the ledger says since `since`: asks counted, distinct wallets, cost.
pub async fn ledger_since(pg: &PgPool, since: DateTime<Utc>) -> anyhow::Result<(i64, i64, f64)> {
    Ok(sqlx::query_as(
        "SELECT count(*) FILTER (WHERE counted), count(DISTINCT wallet) FILTER (WHERE counted),
                coalesce(sum(cost_usd), 0)::float8
         FROM community_ask_spend WHERE at >= $1",
    )
    .bind(since)
    .fetch_one(pg)
    .await?)
}

/// The symbols of coins (pools or mints) the brain knows.
pub async fn symbols_of(
    pg: &PgPool,
    coins: &[String],
) -> anyhow::Result<std::collections::HashMap<String, String>> {
    let rows: Vec<(String, Option<String>)> = sqlx::query_as(
        "SELECT c, coalesce(
             (SELECT g.symbol FROM community_graduations g WHERE g.pool = c OR g.mint = c LIMIT 1),
             (SELECT nullif(split_part(p.name, ' / ', 1), '') FROM pools p WHERE p.address = c OR p.base_mint = c LIMIT 1),
             (SELECT t.symbol FROM tokens t WHERE t.mint = c))
         FROM unnest($1::text[]) AS c",
    )
    .bind(coins)
    .fetch_all(pg)
    .await?;
    Ok(rows
        .into_iter()
        .filter_map(|(c, s)| s.map(|s| (c, s)))
        .collect())
}

/// A coin the brain started collecting for an ask.
#[derive(Clone, Debug, PartialEq, Serialize, sqlx::FromRow)]
pub struct Acquisition {
    pub id: i64,
    pub coin: String,
    pub pool: Option<String>,
    pub symbol: Option<String>,
    pub requested_at: DateTime<Utc>,
    pub state: String,
    pub reason: Option<String>,
    pub ready_at: Option<DateTime<Utc>>,
    pub asks: i32,
    pub credits: i32,
    /// When it went running (its wait for data counts from then).
    pub started_at: Option<DateTime<Utc>>,
    /// The paid lookups already done (never paid for twice).
    pub steps: Vec<String>,
}

const ACQ_COLS: &str = "id, coin, pool, symbol, requested_at, state, reason, ready_at, asks, credits, started_at, steps";

/// What asking to collect a coin came to.
#[derive(Clone, Debug, PartialEq)]
pub enum Queued {
    /// Started now.
    New(Acquisition),
    /// Already asked for within the de-duplication window: counted again.
    Again(Acquisition),
    /// The site has started its most today.
    SiteCap,
    /// This wallet has started its most today.
    WalletCap,
}

/// A request to collect a coin's data.
#[derive(Clone, Debug)]
pub struct AcquireRequest<'a> {
    pub coin: &'a str,
    /// The pool, when the brain already knows it.
    pub pool: Option<&'a str>,
    pub symbol: Option<&'a str>,
    pub wallet: &'a str,
    /// The Ask turn that asked (none when asked from a coin's chart).
    pub turn: Option<i64>,
    pub now: DateTime<Utc>,
    /// One per coin in this window.
    pub dedup: chrono::Duration,
    pub per_day: i64,
    pub per_wallet: i64,
}

/// Queues a coin unless it was asked for within the window (then it is
/// counted again), the site's or the wallet's daily cap is reached: checked
/// and written in one transaction, one at a time (an advisory lock).
pub async fn queue_acquisition(pg: &PgPool, r: &AcquireRequest<'_>) -> anyhow::Result<Queued> {
    let mut tx = pg.begin().await?;
    sqlx::query("SELECT pg_advisory_xact_lock(hashtext('community_ask_acquire'))")
        .execute(&mut *tx)
        .await?;
    let keys: Vec<&str> = std::iter::once(r.coin).chain(r.pool).collect();
    let seen: Option<i64> = sqlx::query_scalar(
        "SELECT id FROM community_ask_acquisitions
         WHERE (coin = ANY($1) OR pool = ANY($1)) AND requested_at > $2
         ORDER BY requested_at DESC LIMIT 1",
    )
    .bind(&keys)
    .bind(r.now - r.dedup)
    .fetch_optional(&mut *tx)
    .await?;
    if let Some(id) = seen {
        let a: Acquisition = sqlx::query_as(sqlx::AssertSqlSafe(format!(
            "UPDATE community_ask_acquisitions SET asks = asks + 1, last_turn = coalesce($2, last_turn), updated_at = $3
             WHERE id = $1 RETURNING {ACQ_COLS}"
        )))
        .bind(id)
        .bind(r.turn)
        .bind(r.now)
        .fetch_one(&mut *tx)
        .await?;
        tx.commit().await?;
        return Ok(Queued::Again(a));
    }
    let day = r
        .now
        .date_naive()
        .and_hms_opt(0, 0, 0)
        .map(|d| d.and_utc())
        .unwrap_or(r.now);
    let (site, mine): (i64, i64) = sqlx::query_as(
        "SELECT count(*), count(*) FILTER (WHERE wallet = $2)
         FROM community_ask_acquisitions WHERE requested_at >= $1",
    )
    .bind(day)
    .bind(r.wallet)
    .fetch_one(&mut *tx)
    .await?;
    if site >= r.per_day {
        return Ok(Queued::SiteCap);
    }
    if mine >= r.per_wallet {
        return Ok(Queued::WalletCap);
    }
    let a: Acquisition = sqlx::query_as(sqlx::AssertSqlSafe(format!(
        "INSERT INTO community_ask_acquisitions (coin, pool, symbol, wallet, requested_at, first_turn, last_turn, updated_at)
         VALUES ($1, $2, $3, $4, $5, $6, $6, $5) RETURNING {ACQ_COLS}"
    )))
    .bind(r.coin)
    .bind(r.pool)
    .bind(r.symbol)
    .bind(r.wallet)
    .bind(r.now)
    .bind(r.turn)
    .fetch_one(&mut *tx)
    .await?;
    tx.commit().await?;
    Ok(Queued::New(a))
}

pub async fn acquisitions_by_id(pg: &PgPool, ids: &[i64]) -> anyhow::Result<Vec<Acquisition>> {
    if ids.is_empty() {
        return Ok(vec![]);
    }
    Ok(sqlx::query_as(sqlx::AssertSqlSafe(format!(
        "SELECT {ACQ_COLS} FROM community_ask_acquisitions WHERE id = ANY($1) ORDER BY id"
    )))
    .bind(ids)
    .fetch_all(pg)
    .await?)
}

/// The acquisitions still open (pending or running), oldest first.
pub async fn acquisitions_open(pg: &PgPool, limit: i64) -> anyhow::Result<Vec<Acquisition>> {
    Ok(sqlx::query_as(sqlx::AssertSqlSafe(format!(
        "SELECT {ACQ_COLS} FROM community_ask_acquisitions WHERE state IN ('pending', 'running')
         ORDER BY requested_at, id LIMIT $1"
    )))
    .bind(limit)
    .fetch_all(pg)
    .await?)
}

/// The acquisitions requested since `since`, newest first.
pub async fn acquisitions_since(
    pg: &PgPool,
    since: DateTime<Utc>,
    limit: i64,
) -> anyhow::Result<Vec<Acquisition>> {
    Ok(sqlx::query_as(sqlx::AssertSqlSafe(format!(
        "SELECT {ACQ_COLS} FROM community_ask_acquisitions WHERE requested_at >= $1
         ORDER BY requested_at DESC, id DESC LIMIT $2"
    )))
    .bind(since)
    .bind(limit)
    .fetch_all(pg)
    .await?)
}

/// An acquisition's progress.
#[derive(Clone, Debug, Default)]
pub struct AcquireUpdate<'a> {
    pub state: &'a str,
    pub reason: Option<&'a str>,
    pub pool: Option<&'a str>,
    pub symbol: Option<&'a str>,
    pub ready_at: Option<DateTime<Utc>>,
    /// Credits spent since the last update (added to its total).
    pub credits: i32,
    /// Paid lookups done since the last update (added to its steps).
    pub steps: &'a [&'a str],
}

/// Records an acquisition's progress; going `running` the first time sets
/// `started_at`, and going back to `pending` (a wait for CoinGecko's
/// budget) clears it, so its wait for data starts again when it does.
pub async fn update_acquisition(
    pg: &PgPool,
    id: i64,
    u: &AcquireUpdate<'_>,
    now: DateTime<Utc>,
) -> anyhow::Result<()> {
    sqlx::query(
        "UPDATE community_ask_acquisitions SET state = $2, reason = $3, pool = coalesce($4, pool),
            symbol = coalesce($5, symbol), ready_at = coalesce($6, ready_at), credits = credits + $7,
            started_at = CASE WHEN $2 = 'running' THEN coalesce(started_at, $8)
                              WHEN $2 = 'pending' THEN NULL ELSE started_at END,
            steps = ARRAY(SELECT DISTINCT unnest(steps || $9::text[]) ORDER BY 1),
            updated_at = $8
         WHERE id = $1",
    )
    .bind(id)
    .bind(u.state)
    .bind(u.reason)
    .bind(u.pool)
    .bind(u.symbol)
    .bind(u.ready_at)
    .bind(u.credits)
    .bind(now)
    .bind(u.steps)
    .execute(pg)
    .await?;
    Ok(())
}

/// The pools trading `mint` as their base token (never as the quote: USDC
/// is the quote of thousands of pools), deepest first.
pub async fn pools_of_base_mint(pg: &PgPool, mint: &str) -> anyhow::Result<Vec<String>> {
    Ok(sqlx::query_scalar(
        "SELECT address FROM pools WHERE base_mint = $1
         ORDER BY reserve_usd DESC NULLS LAST, volume_h24_usd DESC NULLS LAST, address",
    )
    .bind(mint)
    .fetch_all(pg)
    .await?)
}

/// Whether the brain knows `pool` as a pool (watched or seen graduating).
pub async fn is_pool(pg: &PgPool, pool: &str) -> anyhow::Result<bool> {
    Ok(sqlx::query_scalar(
        "SELECT EXISTS (SELECT 1 FROM pools WHERE address = $1)
             OR EXISTS (SELECT 1 FROM community_graduations WHERE pool = $1)",
    )
    .bind(pool)
    .fetch_one(pg)
    .await?)
}

/// A pool's base mint, as the brain knows it.
pub async fn base_mint_of(pg: &PgPool, pool: &str) -> anyhow::Result<Option<String>> {
    Ok(sqlx::query_scalar(
        "SELECT coalesce((SELECT mint FROM community_graduations WHERE pool = $1),
                         (SELECT base_mint FROM pools WHERE address = $1))",
    )
    .bind(pool)
    .fetch_one(pg)
    .await?)
}

/// How many price readings the brain has for `pool` since `since`: CoinGecko
/// minute bars and pool reserves read on Solana.
pub async fn price_readings(
    pg: &PgPool,
    pool: &str,
    since: DateTime<Utc>,
) -> anyhow::Result<(i64, i64)> {
    Ok(sqlx::query_as(
        "SELECT (SELECT count(*) FROM ohlcv_1m WHERE pool = $1 AND bucket > $2),
                (SELECT count(*) FROM pool_reserves WHERE pool = $1 AND event_time > $2)",
    )
    .bind(pool)
    .bind(since)
    .fetch_one(pg)
    .await?)
}

/// One minute bar from CoinGecko: open time, open, high, low, close, volume (USD).
pub type MinuteBar = (DateTime<Utc>, f64, f64, f64, f64, f64);

/// Stores minute bars fetched for an ask, as the brain's writer stores them
/// (a later reading of the same minute replaces an earlier one). Straight to
/// the database, not through the event log, so a replay doesn't see them.
pub async fn insert_minute_bars(
    pg: &PgPool,
    pool: &str,
    bars: &[MinuteBar],
    available_at: DateTime<Utc>,
    evidence: &[u8; 32],
) -> anyhow::Result<u64> {
    if bars.is_empty() {
        return Ok(0);
    }
    let t: Vec<DateTime<Utc>> = bars.iter().map(|b| b.0).collect();
    let col = |f: fn(&MinuteBar) -> f64| bars.iter().map(f).collect::<Vec<f64>>();
    Ok(sqlx::query(
        "INSERT INTO ohlcv_1m (pool, bucket, available_at, open, high, low, close, volume_usd, source, evidence)
         SELECT $1, b, $2, o, h, l, c, v, 'coingecko_rest', $8
           FROM UNNEST($3::timestamptz[], $4::float8[], $5::float8[], $6::float8[], $7::float8[], $9::float8[]) AS x(b, o, h, l, c, v)
         ON CONFLICT (pool, bucket) DO UPDATE SET available_at = EXCLUDED.available_at, open = EXCLUDED.open,
           high = EXCLUDED.high, low = EXCLUDED.low, close = EXCLUDED.close, volume_usd = EXCLUDED.volume_usd,
           source = EXCLUDED.source, evidence = EXCLUDED.evidence
         WHERE ohlcv_1m.available_at < EXCLUDED.available_at",
    )
    .bind(pool)
    .bind(available_at)
    .bind(&t)
    .bind(col(|b| b.1))
    .bind(col(|b| b.2))
    .bind(col(|b| b.3))
    .bind(col(|b| b.4))
    .bind(evidence.as_slice())
    .bind(col(|b| b.5))
    .execute(pg)
    .await?
    .rows_affected())
}

/// One trade fetched for an ask.
#[derive(Clone, Debug, PartialEq)]
pub struct NewTrade {
    pub id: String,
    pub at: DateTime<Utc>,
    /// 1 buy, -1 sell.
    pub side: i16,
    pub base_amount: f64,
    pub quote_amount: f64,
    pub price_usd: Option<f64>,
    pub volume_usd: Option<f64>,
    pub trader: Option<String>,
    pub block: Option<i64>,
}

/// Stores trades fetched for an ask, once each (the brain's ids).
pub async fn insert_trades(
    pg: &PgPool,
    pool: &str,
    trades: &[NewTrade],
    available_at: DateTime<Utc>,
    evidence: &[u8; 32],
) -> anyhow::Result<u64> {
    if trades.is_empty() {
        return Ok(0);
    }
    let ids: Vec<&str> = trades.iter().map(|t| t.id.as_str()).collect();
    let at: Vec<DateTime<Utc>> = trades.iter().map(|t| t.at).collect();
    let side: Vec<i16> = trades.iter().map(|t| t.side).collect();
    let base: Vec<f64> = trades.iter().map(|t| t.base_amount).collect();
    let quote: Vec<f64> = trades.iter().map(|t| t.quote_amount).collect();
    let price: Vec<Option<f64>> = trades.iter().map(|t| t.price_usd).collect();
    let vol: Vec<Option<f64>> = trades.iter().map(|t| t.volume_usd).collect();
    let trader: Vec<Option<&str>> = trades.iter().map(|t| t.trader.as_deref()).collect();
    let block: Vec<Option<i64>> = trades.iter().map(|t| t.block).collect();
    Ok(sqlx::query(
        "INSERT INTO trades (pool, trade_id, event_time, available_at, side, base_amount, quote_amount, price_usd,
            volume_usd, trader, block, source, evidence)
         SELECT $1, i, e, $2, s, b, q, p, v, tr, bl, 'coingecko_rest', $12
           FROM UNNEST($3::text[], $4::timestamptz[], $5::int2[], $6::float8[], $7::float8[], $8::float8[],
                       $9::float8[], $10::text[], $11::int8[]) AS x(i, e, s, b, q, p, v, tr, bl)
         ON CONFLICT DO NOTHING",
    )
    .bind(pool)
    .bind(available_at)
    .bind(&ids)
    .bind(&at)
    .bind(&side)
    .bind(&base)
    .bind(&quote)
    .bind(&price)
    .bind(&vol)
    .bind(&trader)
    .bind(&block)
    .bind(evidence.as_slice())
    .execute(pg)
    .await?
    .rows_affected())
}

/// A pool's trading over a window, from the trades the brain holds.
#[derive(Clone, Debug, Default, PartialEq, sqlx::FromRow)]
pub struct Flow {
    pub buys: i64,
    pub sells: i64,
    pub buy_quote: f64,
    pub sell_quote: f64,
    pub buy_usd: f64,
    pub sell_usd: f64,
    pub wallets: i64,
    /// Wallets whose first trade in this pool the brain holds is in the window.
    pub new_wallets: i64,
    pub first: Option<DateTime<Utc>>,
    pub last: Option<DateTime<Utc>>,
    /// The earliest trade the brain holds for the pool at all.
    pub earliest: Option<DateTime<Utc>>,
}

pub async fn trade_flow(
    pg: &PgPool,
    pool: &str,
    since: DateTime<Utc>,
    until: DateTime<Utc>,
) -> anyhow::Result<Flow> {
    Ok(sqlx::query_as(
        "WITH w AS (SELECT side, quote_amount, volume_usd, trader, event_time FROM trades
                    WHERE pool = $1 AND event_time > $2 AND event_time <= $3 AND available_at <= $3)
         SELECT count(*) FILTER (WHERE side = 1) AS buys, count(*) FILTER (WHERE side = -1) AS sells,
                coalesce(sum(quote_amount) FILTER (WHERE side = 1), 0)::float8 AS buy_quote,
                coalesce(sum(quote_amount) FILTER (WHERE side = -1), 0)::float8 AS sell_quote,
                coalesce(sum(volume_usd) FILTER (WHERE side = 1), 0)::float8 AS buy_usd,
                coalesce(sum(volume_usd) FILTER (WHERE side = -1), 0)::float8 AS sell_usd,
                count(DISTINCT trader) AS wallets,
                (SELECT count(*) FROM (SELECT trader FROM trades WHERE pool = $1 AND trader IS NOT NULL
                                         AND event_time <= $3 AND available_at <= $3
                                       GROUP BY trader HAVING min(event_time) > $2) n) AS new_wallets,
                min(event_time) AS first, max(event_time) AS last,
                (SELECT min(event_time) FROM trades WHERE pool = $1 AND available_at <= $3) AS earliest
         FROM w",
    )
    .bind(pool)
    .bind(since)
    .bind(until)
    .fetch_one(pg)
    .await?)
}

/// The largest buys in a window: when, SOL (quote) and USD. No wallets.
pub async fn largest_buys(
    pg: &PgPool,
    pool: &str,
    since: DateTime<Utc>,
    until: DateTime<Utc>,
    n: i64,
) -> anyhow::Result<Vec<(DateTime<Utc>, f64, Option<f64>)>> {
    Ok(sqlx::query_as(
        "SELECT event_time, quote_amount, volume_usd FROM trades
         WHERE pool = $1 AND side = 1 AND event_time > $2 AND event_time <= $3 AND available_at <= $3
         ORDER BY quote_amount DESC NULLS LAST, event_time DESC LIMIT $4",
    )
    .bind(pool)
    .bind(since)
    .bind(until)
    .bind(n)
    .fetch_all(pg)
    .await?)
}

/// A pool's quote mint, as the brain knows it.
pub async fn quote_mint_of(pg: &PgPool, pool: &str) -> anyhow::Result<Option<String>> {
    Ok(sqlx::query_scalar(
        "SELECT coalesce((SELECT $2::text FROM community_graduations WHERE pool = $1),
                         (SELECT quote_mint FROM pools WHERE address = $1))",
    )
    .bind(pool)
    .bind(WSOL)
    .fetch_one(pg)
    .await?)
}

/// A major token's price read from Jupiter.
#[derive(Clone, Debug, PartialEq)]
pub struct TokenPrice {
    pub mint: String,
    pub symbol: String,
    pub usd: f64,
}

pub async fn insert_token_prices(
    pg: &PgPool,
    prices: &[TokenPrice],
    at: DateTime<Utc>,
    evidence: &[u8; 32],
) -> anyhow::Result<u64> {
    if prices.is_empty() {
        return Ok(0);
    }
    let mints: Vec<&str> = prices.iter().map(|p| p.mint.as_str()).collect();
    let syms: Vec<&str> = prices.iter().map(|p| p.symbol.as_str()).collect();
    let usd: Vec<f64> = prices.iter().map(|p| p.usd).collect();
    Ok(sqlx::query(
        "INSERT INTO community_token_prices (mint, symbol, at, usd, source, evidence)
         SELECT m, s, $1, u, 'jupiter_price', $5 FROM UNNEST($2::text[], $3::text[], $4::float8[]) AS x(m, s, u)
         ON CONFLICT DO NOTHING",
    )
    .bind(at)
    .bind(&mints)
    .bind(&syms)
    .bind(&usd)
    .bind(evidence.as_slice())
    .execute(pg)
    .await?
    .rows_affected())
}

/// A token's latest price at or before `until`, within `since`.
pub async fn latest_token_price(
    pg: &PgPool,
    mint: &str,
    since: DateTime<Utc>,
    until: DateTime<Utc>,
) -> anyhow::Result<Option<(f64, DateTime<Utc>)>> {
    Ok(sqlx::query_as(
        "SELECT usd, at FROM community_token_prices WHERE mint = $1 AND at > $2 AND at <= $3
         ORDER BY at DESC LIMIT 1",
    )
    .bind(mint)
    .bind(since)
    .bind(until)
    .fetch_optional(pg)
    .await?)
}

/// A token's prices as candles of `bucket_s` seconds over (`since`, `until`].
pub async fn token_candles(
    pg: &PgPool,
    mint: &str,
    since: DateTime<Utc>,
    until: DateTime<Utc>,
    bucket_s: i64,
) -> anyhow::Result<Vec<Candle>> {
    Ok(sqlx::query_as(
        "SELECT time_bucket(make_interval(secs => $3::float8), at) AS t,
                first(usd, at) AS open, max(usd) AS high, min(usd) AS low, last(usd, at) AS close,
                NULL::float8 AS volume
         FROM community_token_prices WHERE mint = $4 AND at > $1 AND at <= $2
         GROUP BY 1 ORDER BY 1",
    )
    .bind(since)
    .bind(until)
    .bind(bucket_s)
    .bind(mint)
    .fetch_all(pg)
    .await?)
}

const GRAD_COLS: &str =
    "g.pool, g.mint, g.signature, g.graduated_at, g.symbol, g.decimals, g.base_raw::float8 AS base_raw,
     g.quote_raw::float8 AS quote_raw, g.base_vault, g.quote_vault, g.lp_mint, g.mint_facts, g.mint_evidence";

/// Graduates due a longer look at `stage`: graduated at least `after` before
/// `now` but no more than `after + grace`, not looked at for `stage` yet, and
/// alive at the look before it (`needs`: in `community_looks` for `6h`, else
/// in the longer looks): that look saw at least `alive_share` of the SOL the
/// pool started with. Oldest first. MATRIOSHKA's own (`kept_out`) never.
#[allow(clippy::too_many_arguments)]
pub async fn long_looks_due(
    pg: &PgPool,
    stage: &str,
    needs: &str,
    now: DateTime<Utc>,
    after: chrono::Duration,
    grace: chrono::Duration,
    alive_share: f64,
    kept_out: &[String],
    limit: i64,
) -> anyhow::Result<Vec<crate::community::Graduation>> {
    Ok(sqlx::query_as(sqlx::AssertSqlSafe(format!(
        "SELECT {GRAD_COLS} FROM community_graduations g
         WHERE g.graduated_at <= $2 AND g.graduated_at > $3 AND g.quote_raw > 0
           AND NOT (g.pool = ANY($7))
           AND NOT EXISTS (SELECT 1 FROM community_long_looks k WHERE k.pool = g.pool AND k.stage = $1)
           AND EXISTS (SELECT 1 FROM (SELECT pool, stage, facts FROM community_looks
                                      UNION ALL SELECT pool, stage, facts FROM community_long_looks) k
                       WHERE k.pool = g.pool AND k.stage = $4
                         AND (k.facts->>'sol')::float8 >= $5 * g.quote_raw::float8 / 1e9)
         ORDER BY g.graduated_at, g.pool LIMIT $6"
    )))
    .bind(stage)
    .bind(now - after)
    .bind(now - after - grace)
    .bind(needs)
    .bind(alive_share)
    .bind(limit)
    .bind(kept_out)
    .fetch_all(pg)
    .await?)
}

/// Stores a longer look (once per pool and stage); false if it was there.
pub async fn insert_long_look(
    pg: &PgPool,
    pool: &str,
    stage: &str,
    at: DateTime<Utc>,
    facts: &Value,
    evidence: &Value,
) -> anyhow::Result<bool> {
    Ok(sqlx::query(
        "INSERT INTO community_long_looks (pool, stage, at, facts, evidence) VALUES ($1, $2, $3, $4, $5)
         ON CONFLICT DO NOTHING",
    )
    .bind(pool)
    .bind(stage)
    .bind(at)
    .bind(facts)
    .bind(evidence)
    .execute(pg)
    .await?
    .rows_affected()
        == 1)
}

/// The coins (pools) holders asked about since `since`, for the attention
/// signal: per pool, how many distinct eligible wallets asked (a wallet whose
/// share-based allowance that day was above zero, so excluded wallets and
/// testers without tokens never count, and with at least `min_staked`
/// staked that day: held tokens alone don't count) and each one's latest
/// ask, once per wallet. Only pools the brain knows, never `kept_out`.
pub async fn asked_pools(
    pg: &PgPool,
    since: DateTime<Utc>,
    kept_out: &[String],
    min_staked: f64,
) -> anyhow::Result<Vec<(String, DateTime<Utc>)>> {
    Ok(sqlx::query_as(
        "SELECT l.coin, max(l.at) FROM community_ask_lookups l
         JOIN community_ask_turns t ON t.id = l.turn
         JOIN community_ask_allowances a ON a.wallet = t.wallet AND a.day = (t.at AT TIME ZONE 'UTC')::date
         WHERE l.at > $1 AND l.coin IS NOT NULL AND a.allowance > 0
           AND a.staked > 0 AND a.staked >= $3
           AND l.outcome IN ('found', 'empty', 'too_little')
           AND NOT (l.coin = ANY($2))
           AND EXISTS (SELECT 1 FROM pools p WHERE p.address = l.coin)
         GROUP BY l.coin, t.wallet
         ORDER BY l.coin",
    )
    .bind(since)
    .bind(kept_out)
    .bind(min_staked)
    .fetch_all(pg)
    .await?)
}

/// Which of `addresses` the brain knows as a coin (a pool, a pool's base
/// mint, a graduate or a token): anything else may be a wallet.
pub async fn known_coins(
    pg: &PgPool,
    addresses: &[String],
) -> anyhow::Result<std::collections::HashSet<String>> {
    let v: Vec<String> = sqlx::query_scalar(
        "SELECT a FROM unnest($1::text[]) AS a
         WHERE EXISTS (SELECT 1 FROM pools p WHERE p.address = a OR p.base_mint = a)
            OR EXISTS (SELECT 1 FROM community_graduations g WHERE g.pool = a OR g.mint = a)
            OR EXISTS (SELECT 1 FROM tokens t WHERE t.mint = a)",
    )
    .bind(addresses)
    .fetch_all(pg)
    .await?;
    Ok(v.into_iter().collect())
}

//! Creator and wallet records.
//!
//! - Who created a coin: the creator pump.fun names when the coin graduates
//!   (PumpSwap's `CreatePoolEvent.coin_creator`, which is the bonding
//!   curve's creator), recorded as each graduation is stored and filled in
//!   for older graduations from their stored transactions (no Solana read);
//!   else the creator in the coin's bonding curve account (read by "Check a
//!   coin", or here in one capped read, `community.facts.creator_reads_per_day`);
//!   else the payer of the curve's first transaction (a coin whose first
//!   buyers Ask traced). Kept in `community_coin_creators` (migration 9015).
//! - A creator's record: the coins the brain saw it create (graduations,
//!   checks and traced coins: launches that never graduated are mostly not
//!   seen, and the answer says so), how many graduated and what happened to
//!   them ("this creator's last 6 graduates: 5 emptied within an hour"), and
//!   wallets that bought in the first minute of several of its coins.
//! - A wallet's record (public facts only): the coins it created, the coins
//!   whose first buyers the brain traced where it bought in the first minute
//!   (as a sniper or not), the wallets it keeps buying alongside, and the
//!   early buyers it sent their first SOL to.
//!
//! Never "scammer", never who someone is: what the chain shows. Wallets are
//! shortened in the words; full addresses only as chain links.

use std::collections::{BTreeMap, HashMap, HashSet};

use chrono::{DateTime, Duration, Utc};
use mb_store::community_facts::{self as store, CreatorRow, Traced};
use mb_store::community_viral as vstore;
use serde_json::{Value, json};

use super::{FactsError, FactsSettings, coin_name};
use crate::Service;
use crate::community::ask::tools::{self, Ctx, Miss, Out};
use crate::community::ask::viral::{self, Coin, short};
use crate::community::live::{self, ReadError};
use crate::community::{Community, check, is_address};

/// The all-zero key: no creator.
pub const NO_KEY: &str = "11111111111111111111111111111111";
/// A creator's coins listed at most.
pub const MAX_COINS: i64 = 50;
/// From this many coins in a creator's counts, its words say it may be a
/// launch service (TM-57): one key launching for many people reads as one
/// person's history otherwise.
pub const SERVICE_COINS: usize = 20;
/// Traced coins read for co-buyers at most.
pub const TRACED_READ: i64 = 2000;
/// Graduations this far back get their creator filled in at start.
pub const BACKFILL_DAYS: i64 = 30;
const BACKFILL_LIMIT: i64 = 5000;
/// Buys in a coin's first slots are a sniper's (as `coin_origins` counts them).
pub const SNIPER_SLOTS: u64 = crate::community::ask::origins::SNIPER_SLOTS;

fn real(k: &str) -> bool {
    k != NO_KEY && is_address(k)
}

/// The creator a pump.fun bonding curve's account names (offset 49, after
/// the reserves, the supply and `complete`); `None` for an older account
/// without one, or anything that isn't a curve.
pub fn curve_creator(data: &[u8]) -> Option<String> {
    check::decode_curve(data)?;
    let k = data.get(49..81)?;
    let s = bs58::encode(k).into_string();
    real(&s).then_some(s)
}

/// Records the creator a graduation names (the hook in `graduations`):
/// `at` the graduation's time on the chain, `now` when the brain recorded it.
pub async fn at_graduation(
    pg: &sqlx::PgPool,
    cp: &live::CreatePool,
    evidence: Option<&[u8]>,
    at: DateTime<Utc>,
    now: DateTime<Utc>,
) {
    if !real(&cp.coin_creator) {
        return;
    }
    if let Err(e) = store::put_creator(
        pg,
        &cp.base_mint,
        &cp.coin_creator,
        Some(&cp.pool),
        "graduation",
        at,
        evidence,
        now,
    )
    .await
    {
        tracing::warn!(error = %e, "facts: a graduation's creator wasn't recorded");
    }
}

/// Records the creator a coin's bonding curve names (the hook in "Check a
/// coin", which reads the curve anyway).
pub async fn from_curve(pg: &sqlx::PgPool, mint: &str, data: &[u8], at: DateTime<Utc>) {
    let Some(creator) = curve_creator(data) else {
        return;
    };
    if let Err(e) = store::put_creator(pg, mint, &creator, None, "curve", at, None, at).await {
        tracing::warn!(error = %e, "facts: a curve's creator wasn't recorded");
    }
}

/// The creator a stored graduation transaction names.
async fn from_stored(svc: &Service, hash: &[u8]) -> Option<live::CreatePool> {
    let h: [u8; 32] = hash.try_into().ok()?;
    let bytes = svc.store.evidence.read(&h).await.ok()?;
    let v: Value = serde_json::from_slice(&bytes).ok()?;
    live::graduation_in(&v["result"])
}

/// Fills in creators: graduations of the last [`BACKFILL_DAYS`] from their
/// stored transactions, then coins whose first buyers were traced. Nothing
/// is read from Solana. How many of each were recorded.
pub async fn backfill(svc: &Service, now: DateTime<Utc>) -> anyhow::Result<(usize, usize)> {
    let pg = &svc.store.pg;
    let rows =
        store::graduations_without_creator(pg, now - Duration::days(BACKFILL_DAYS), BACKFILL_LIMIT)
            .await?;
    let mut graduated = 0;
    for r in rows {
        let Some(h) = r.evidence.as_deref() else {
            continue;
        };
        if let Some(cp) = from_stored(svc, h).await
            && cp.base_mint == r.mint
            && real(&cp.coin_creator)
            && store::put_creator(
                pg,
                &r.mint,
                &cp.coin_creator,
                Some(&r.pool),
                "graduation",
                r.graduated_at,
                Some(h),
                now,
            )
            .await?
        {
            graduated += 1;
        }
    }
    let mut traced = 0;
    for (mint, creator, at) in store::origins_without_creator(pg, BACKFILL_LIMIT).await? {
        if real(&creator)
            && store::put_creator(pg, &mint, &creator, None, "origins", at, None, now).await?
        {
            traced += 1;
        }
    }
    Ok((graduated, traced))
}

/// [`backfill`], logged (the hook at the chain watch's start).
pub async fn backfill_logged(svc: &Service, now: DateTime<Utc>) {
    match backfill(svc, now).await {
        Ok((g, t)) if g + t > 0 => {
            tracing::info!(graduations = g, traced = t, "facts: creators filled in")
        }
        Ok(_) => {}
        Err(e) => tracing::warn!(error = %e, "facts: creators not filled in"),
    }
}

/// The creator of `mint`: recorded, else from its stored graduation, else
/// from its bonding curve read now (one call, within the day's caps; `Ok(None)`
/// when it isn't a pump.fun coin). `Err(Limit)` past a cap.
pub async fn creator_for(
    svc: &Service,
    c: &Community,
    mint: &str,
    now: DateTime<Utc>,
) -> Result<Option<CreatorRow>, FactsError> {
    let pg = &svc.store.pg;
    if let Some(r) = store::creator_of(pg, mint).await? {
        return Ok(Some(r));
    }
    // A graduate recorded before creators were: from its stored transaction.
    if let Some((pool, m)) = store::graduate_by(pg, mint).await?
        && m == mint
    {
        let ev: Option<Option<Vec<u8>>> =
            sqlx::query_scalar("SELECT evidence FROM community_graduations WHERE pool = $1")
                .bind(&pool)
                .fetch_optional(pg)
                .await
                .map_err(anyhow::Error::from)?;
        if let Some(h) = ev.flatten()
            && let Some(cp) = from_stored(svc, &h).await
            && cp.base_mint == mint
            && real(&cp.coin_creator)
        {
            store::put_creator(
                pg,
                mint,
                &cp.coin_creator,
                Some(&pool),
                "graduation",
                now,
                Some(&h),
                now,
            )
            .await?;
            return Ok(store::creator_of(pg, mint).await?);
        }
    }
    let Some(curve) = check::bonding_curve(mint) else {
        return Ok(None);
    };
    // An address read lately that named no creator isn't read again soon,
    // and one visitor starts only a few live reads (SEC-G4).
    if c.facts.creator_missed(mint) {
        return Ok(None);
    }
    let Some(r) = c.check.reader() else {
        return Err(FactsError::Off);
    };
    if let Err(wait) = c.facts.allow_creator_read(std::time::Instant::now()) {
        return Err(FactsError::Limit(
            "You've asked for many coins' creators in a few minutes; try again shortly.".into(),
            Some(now + chrono::Duration::from_std(wait).unwrap_or(chrono::Duration::minutes(10))),
        ));
    }
    let st = FactsSettings::load(pg).await?;
    let resets = Some(crate::community::mind::next_utc_midnight(now));
    if !store::take_read(pg, now.date_naive(), "creator", st.creator_reads_per_day).await? {
        return Err(FactsError::Limit(
            "The brain has read as many coins' creators from Solana as it may today; it starts again at 00:00 UTC.".into(),
            resets,
        ));
    }
    let params = json!([curve, {"encoding": "base64", "commitment": "confirmed"}]);
    let res = match r.call("getAccountInfo", params.clone(), now).await {
        Ok(x) => x,
        Err(ReadError::Paused) => {
            return Err(FactsError::Limit(
                "Today's allowance for reading Solana is used up; it starts again at 00:00 UTC."
                    .into(),
                resets,
            ));
        }
        Err(ReadError::Failed(e)) => return Err(FactsError::Failed(e)),
    };
    let evidence = live::keep(svc, "getAccountInfo", &params, &res, now).await;
    let data = res.result["value"]["data"][0]
        .as_str()
        .and_then(|b| {
            use base64::Engine;
            base64::engine::general_purpose::STANDARD.decode(b).ok()
        })
        .unwrap_or_default();
    let creator = (res.result["value"]["owner"] == check::PUMP_PROGRAM)
        .then(|| curve_creator(&data))
        .flatten();
    let Some(creator) = creator else {
        c.facts.creator_miss(mint);
        return Ok(None);
    };
    store::put_creator(
        pg,
        mint,
        &creator,
        None,
        "curve",
        now,
        evidence.as_deref(),
        now,
    )
    .await?;
    Ok(store::creator_of(pg, mint).await?)
}

/// The graduates among `mints`, with their looks, first checks and outflows
/// (as the viral lookups build them).
pub async fn graduates(
    pg: &sqlx::PgPool,
    mints: &[String],
    ours: &[String],
) -> anyhow::Result<Vec<Coin>> {
    if mints.is_empty() {
        return Ok(vec![]);
    }
    let mut gs = vstore::graduates_of_mints(pg, mints, ours).await?;
    let missing: Vec<String> = gs
        .iter()
        .filter(|g| g.symbol.is_none())
        .map(|g| g.pool.clone())
        .collect();
    if !missing.is_empty() {
        let names = vstore::pool_symbols(pg, &missing).await?;
        for g in gs.iter_mut() {
            if g.symbol.is_none() {
                g.symbol = names.get(&g.pool).cloned();
            }
        }
    }
    let pools: Vec<String> = gs.iter().map(|g| g.pool.clone()).collect();
    let looks = vstore::looks_of(pg, &pools).await?;
    let screens = vstore::first_screens(pg, &pools).await?;
    let moves = vstore::outflows_of(pg, &pools).await?;
    Ok(Coin::assemble(gs, looks, screens, moves))
}

fn display(c: &Coin) -> String {
    coin_name(c.g.symbol.as_deref(), &c.g.pool)
}

/// One coin of a record: when, whether it graduated, and how it did.
fn coin_line(
    mint: &str,
    seen: DateTime<Utc>,
    source: &str,
    g: Option<&Coin>,
    focus: bool,
) -> Value {
    let mut v = match g {
        Some(c) => {
            let latest = c.latest().and_then(|l| {
                let k = c.kept(l)?;
                let words = viral::STAGES.iter().find(|s| s.0 == l.stage)?.2;
                Some(json!({"look": words, "kept_pct": (k * 10.0).round() / 10.0, "state": viral::state_of(k)}))
            });
            json!({"coin": display(c), "mint": short(mint), "graduated": true,
                   "graduated_at": c.g.graduated_at.timestamp_millis(),
                   "emptied_within_an_hour": c.emptied_within_hour().is_some(),
                   "latest_look": latest,
                   "check": c.passed().map(|p| if p { "passed" } else { "failed" })})
        }
        None => json!({"coin": short(mint), "mint": short(mint), "graduated": false,
                       "seen_at": seen.timestamp_millis(),
                       "seen_by": match source { "origins" => "its first buyers traced", _ => "a coin check" }}),
    };
    if focus {
        v["this_coin"] = json!(true);
    }
    v
}

/// Counts over a creator's coins.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Tally {
    pub coins: usize,
    pub graduated: usize,
    pub emptied_hour: usize,
    pub alive: usize,
    pub dying: usize,
    pub dead: usize,
    pub passed: usize,
}

pub fn tally<'a>(mints: impl Iterator<Item = &'a str>, grads: &HashMap<String, &Coin>) -> Tally {
    let mut t = Tally::default();
    for m in mints {
        t.coins += 1;
        let Some(c) = grads.get(m) else { continue };
        t.graduated += 1;
        if c.emptied_within_hour().is_some() {
            t.emptied_hour += 1;
        }
        if c.passed() == Some(true) {
            t.passed += 1;
        }
        match c.latest().and_then(|l| c.kept(l)).map(viral::state_of) {
            Some("alive") => t.alive += 1,
            Some("dying") => t.dying += 1,
            Some(_) => t.dead += 1,
            None => {}
        }
    }
    t
}

fn plural(n: usize, one: &str, many: &str) -> String {
    format!(
        "{} {}",
        crate::community::mind::thousands(n as f64),
        if n == 1 { one } else { many }
    )
}

/// The record in words with what it leaves out (TM-57): `payer_only` coins
/// where the wallet only paid the first transaction aren't counted (that
/// payer is often a launch service), and from [`SERVICE_COINS`] coins the
/// words say the wallet may be one.
pub fn record_words(t: &Tally, focus: bool, payer_only: usize) -> String {
    let mut s = tally_words(t, focus);
    if t.coins >= SERVICE_COINS {
        s = format!(
            "A wallet named creator of {} coins the brain saw: it may be a launch service, not one person. {s}",
            crate::community::mind::thousands(t.coins as f64)
        );
    }
    if payer_only > 0 {
        s.push_str(&format!(
            " {} where this wallet only paid the first transaction {} counted: that payer is often a launch service.",
            plural(payer_only, "more coin", "more coins"),
            if payer_only == 1 { "isn't" } else { "aren't" }
        ));
    }
    s
}

/// The record in words, from its counts: about the creator's other coins
/// when the record is for one of its coins (`focus`), else all of them.
pub fn tally_words(t: &Tally, focus: bool) -> String {
    let (lead, other) = if focus {
        (
            "Besides this coin, the brain saw this creator make",
            "other ",
        )
    } else {
        ("The brain saw this wallet create", "")
    };
    if t.coins == 0 {
        return if focus {
            "The brain hasn't seen this creator make any other coin.".into()
        } else {
            "The brain hasn't seen this wallet create any coin.".into()
        };
    }
    let mut s = format!(
        "{lead} {}",
        plural(t.coins, &format!("{other}coin"), &format!("{other}coins"))
    );
    if t.graduated == 0 {
        s.push_str(if t.coins == 1 {
            "; it didn't graduate while the brain watched."
        } else {
            "; none of them graduated while the brain watched."
        });
        return s;
    }
    const UNDER: &str = "(under 10% of the SOL it graduated with by the 1-hour look)";
    if t.graduated == 1 {
        s.push_str(if t.emptied_hour == 1 {
            "; 1 graduated, and it emptied within an hour "
        } else {
            "; 1 graduated, and it didn't empty within an hour "
        });
        s.push_str(UNDER);
        s.push('.');
    } else {
        s.push_str(&format!(
            "; {} graduated, and {} of those emptied within an hour {UNDER}.",
            crate::community::mind::thousands(t.graduated as f64),
            crate::community::mind::thousands(t.emptied_hour as f64),
        ));
    }
    let latest = t.alive + t.dying + t.dead;
    if latest > 0 {
        s.push_str(&format!(
            " At their latest look: {} alive, {} dying, {} dead.",
            t.alive, t.dying, t.dead
        ));
    }
    s
}

/// The early buyers of a traced coin: (wallet, bought %, slots after its
/// creation, funded by), and its creator.
/// An early buyer: (wallet, bought %, slots after creation, funded by).
type EarlyBuyer = (String, f64, u64, Option<String>);

fn buyers_of(t: &Traced) -> (Vec<EarlyBuyer>, Option<String>) {
    let v = t.result["top_buyers"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|b| {
            Some((
                b["wallet"].as_str().filter(|w| is_address(w))?.to_string(),
                b["bought_pct"].as_f64().unwrap_or(0.0),
                b["slots_after_creation"].as_u64().unwrap_or(u64::MAX),
                b["funded_by"]
                    .as_str()
                    .filter(|w| is_address(w))
                    .map(String::from),
            ))
        })
        .collect();
    (v, t.result["creator"].as_str().map(String::from))
}

/// Wallets among the first buyers of at least two of `coins` (traced):
/// (wallet, how many), most first, at most `max`.
pub fn repeat_buyers(coins: &[&Traced], max: usize) -> Vec<(String, usize)> {
    let mut n: BTreeMap<String, usize> = BTreeMap::new();
    for t in coins {
        let (b, creator) = buyers_of(t);
        let mut seen = HashSet::new();
        for (w, ..) in b {
            if Some(&w) == creator.as_ref() || !seen.insert(w.clone()) {
                continue;
            }
            *n.entry(w).or_default() += 1;
        }
    }
    let mut v: Vec<(String, usize)> = n.into_iter().filter(|(_, k)| *k >= 2).collect();
    v.sort_by(|a, b| b.1.cmp(&a.1).then(a.0.cmp(&b.0)));
    v.truncate(max);
    v
}

/// Other traced coins sharing at least two of `focus`'s first buyers:
/// (mint, how many shared), most first.
pub fn shared_buyers(focus: &Traced, others: &[Traced], max: usize) -> Vec<(String, usize)> {
    let (mine, creator) = buyers_of(focus);
    let mine: HashSet<String> = mine
        .into_iter()
        .map(|b| b.0)
        .filter(|w| Some(w) != creator.as_ref())
        .collect();
    let mut v: Vec<(String, usize)> = others
        .iter()
        .filter(|o| o.mint != focus.mint)
        .filter_map(|o| {
            let theirs: HashSet<String> = buyers_of(o).0.into_iter().map(|b| b.0).collect();
            let k = mine.intersection(&theirs).count();
            (k >= 2).then(|| (o.mint.clone(), k))
        })
        .collect();
    v.sort_by(|a, b| b.1.cmp(&a.1).then(a.0.cmp(&b.0)));
    v.truncate(max);
    v
}

/// Names for mints: a graduate's symbol, else the mint shortened.
async fn names_of(pg: &sqlx::PgPool, mints: &[String]) -> anyhow::Result<HashMap<String, String>> {
    let mut out: HashMap<String, String> = mints.iter().map(|m| (m.clone(), short(m))).collect();
    for (mint, pool, symbol, _) in store::graduates_among(pg, mints).await? {
        out.insert(mint, coin_name(symbol.as_deref(), &pool));
    }
    Ok(out)
}

/// An answer and the chain links under it.
pub struct Answer {
    pub body: Value,
    pub links: Value,
    pub pool: Option<String>,
    pub found: bool,
}

/// A creator's record in brief, from the database alone (no traced
/// buyers, no Solana read): the counts over its coins other than `focus`
/// and their words. For a verdict seconds after a graduation (item 1).
pub async fn brief(
    svc: &Service,
    c: &Community,
    creator: &str,
    focus: Option<&str>,
) -> anyhow::Result<(Tally, String)> {
    let pg = &svc.store.pg;
    let ours = super::ours(svc, c).await?;
    let rows: Vec<CreatorRow> = store::coins_by_creator(pg, creator, MAX_COINS)
        .await?
        .into_iter()
        .filter(|r| !ours.contains(&r.mint) && Some(r.mint.as_str()) != focus)
        .collect();
    // TM-57: a coin where this wallet only paid the first transaction isn't
    // counted as one it created.
    let payer_only = rows.iter().filter(|r| r.source == "origins").count();
    let mints: Vec<String> = rows
        .into_iter()
        .filter(|r| r.source != "origins")
        .map(|r| r.mint)
        .collect();
    let grads = graduates(pg, &mints, &ours).await?;
    let by: HashMap<String, &Coin> = grads.iter().map(|g| (g.g.mint.clone(), g)).collect();
    let t = tally(mints.iter().map(String::as_str), &by);
    Ok((t, record_words(&t, focus.is_some(), payer_only)))
}

/// A creator's record; `focus` the coin it was asked about.
pub async fn creator_record(
    svc: &Service,
    c: &Community,
    creator: &str,
    focus: Option<&str>,
    source: Option<&str>,
) -> anyhow::Result<Answer> {
    let pg = &svc.store.pg;
    let ours = super::ours(svc, c).await?;
    let rows: Vec<CreatorRow> = store::coins_by_creator(pg, creator, MAX_COINS)
        .await?
        .into_iter()
        .filter(|r| !ours.contains(&r.mint))
        .collect();
    let total = store::creator_count(pg, creator).await? as usize;
    let mints: Vec<String> = rows.iter().map(|r| r.mint.clone()).collect();
    let grads = graduates(pg, &mints, &ours).await?;
    let by: HashMap<String, &Coin> = grads.iter().map(|g| (g.g.mint.clone(), g)).collect();
    let lines: Vec<Value> = rows
        .iter()
        .map(|r| {
            coin_line(
                &r.mint,
                r.at,
                &r.source,
                by.get(&r.mint).copied(),
                Some(r.mint.as_str()) == focus,
            )
        })
        .collect();
    // TM-57: coins where this wallet only paid the first transaction are
    // listed, never counted as ones it created.
    let t = tally(
        rows.iter()
            .filter(|r| r.source != "origins")
            .map(|r| r.mint.as_str())
            .filter(|m| Some(*m) != focus),
        &by,
    );
    let payer_only = rows
        .iter()
        .filter(|r| r.source == "origins" && Some(r.mint.as_str()) != focus)
        .count();
    let mut words = record_words(&t, focus.is_some(), payer_only);
    if total > rows.len() {
        words.push_str(&format!(
            " (The latest {} of {} are listed.)",
            rows.len(),
            total
        ));
    }
    // Wallets that bought in the first minute of several of its coins, and
    // the asked-about coin's first buyers seen in other traced coins.
    let traced = store::traced(pg, TRACED_READ).await?;
    let mine: Vec<&Traced> = traced.iter().filter(|x| mints.contains(&x.mint)).collect();
    let repeat = repeat_buyers(&mine, 8);
    let focus_traced = focus.and_then(|m| traced.iter().find(|x| x.mint == m));
    let shared = focus_traced
        .map(|f| shared_buyers(f, &traced, 5))
        .unwrap_or_default();
    let names = names_of(pg, &shared.iter().map(|s| s.0.clone()).collect::<Vec<_>>()).await?;
    let mut buyers = vec![];
    if mine.len() >= 2 {
        buyers.push(if repeat.is_empty() {
            format!(
                "The brain traced the first buyers of {} of its coins; no wallet was among the first buyers of more than one.",
                mine.len()
            )
        } else {
            format!(
                "{} bought in the first minute of 2 or more of its coins (of {} whose first buyers the brain traced).",
                plural(repeat.len(), "wallet", "wallets"),
                mine.len()
            )
        });
    }
    match (focus, focus_traced) {
        (Some(_), Some(_)) if !shared.is_empty() => buyers.push(format!(
            "Its first buyers also bought together in the first minute of {} other {} the brain traced: {}.",
            shared.len(),
            if shared.len() == 1 { "coin" } else { "coins" },
            shared
                .iter()
                .map(|(m, k)| format!("{} ({k} of the same wallets)", names.get(m).cloned().unwrap_or_else(|| short(m))))
                .collect::<Vec<_>>()
                .join(", ")
        )),
        (Some(_), Some(_)) => buyers.push(
            "None of its first buyers bought together in the first minute of another coin the brain traced.".into(),
        ),
        (Some(_), None) => buyers.push(
            "Its first buyers haven't been traced yet: asking Ask who's behind this coin traces them.".into(),
        ),
        _ => {}
    }
    let focus_coin = focus.and_then(|m| by.get(m).copied());
    let mut links = vec![];
    if let (Some(m), Some(g)) = (focus, focus_coin) {
        links.push(json!({"label": display(g), "pool": g.g.pool, "mint": m}));
    } else if let Some(m) = focus {
        links.push(json!({"label": short(m), "mint": m}));
    }
    links.push(json!({"label": format!("Creator {}", short(creator)), "wallet": creator}));
    for g in grads
        .iter()
        .filter(|g| Some(g.g.mint.as_str()) != focus)
        .take(6)
    {
        links.push(json!({"label": display(g), "pool": g.g.pool, "mint": g.g.mint}));
    }
    let body = json!({
        "found": true,
        "creator": short(creator),
        "creator_from": source.map(|s| match s {
            "graduation" => "named in its graduation to PumpSwap",
            "curve" => "named in its pump.fun bonding curve",
            _ => "the payer of its bonding curve's first transaction",
        }),
        "words": words,
        "coins_seen": total,
        "payer_only_not_counted": payer_only,
        "other_coins": {"coins": t.coins, "graduated": t.graduated, "emptied_within_an_hour": t.emptied_hour,
                        "alive": t.alive, "dying": t.dying, "dead": t.dead, "passed_check": t.passed},
        "coins": lines,
        "first_buyers": buyers,
        "repeat_buyers": repeat.iter().map(|(w, k)| json!({"wallet": short(w), "coins": k})).collect::<Vec<_>>(),
        "definitions": viral::DEFINITIONS,
        "note": "The brain sees a coin when it graduates, when someone checks it, or when Ask traces its first buyers: a creator's launches that never graduated are mostly not seen. Chain facts only: never call anyone a scammer or say who they are.",
    });
    Ok(Answer {
        body,
        links: json!(links),
        pool: focus_coin.map(|g| g.g.pool.clone()),
        found: true,
    })
}

/// A wallet's record. `public` (the open route `/facts/wallet/{w}`, which
/// anyone can point at any wallet, a staker's included): the early buyers
/// it funded are left out (threat model TM-58); Ask's lookup, answered to
/// the asking holder, keeps them.
pub async fn wallet_record(
    svc: &Service,
    c: &Community,
    wallet: &str,
    public: bool,
) -> anyhow::Result<Answer> {
    let pg = &svc.store.pg;
    let ours = super::ours(svc, c).await?;
    let created = creator_record(svc, c, wallet, None, None).await?;
    let traced = store::traced(pg, TRACED_READ).await?;
    // Its first-minute buys in traced coins.
    let mut early = vec![];
    let mut early_mints = vec![];
    for t in traced.iter().filter(|t| !ours.contains(&t.mint)) {
        let (b, creator) = buyers_of(t);
        if let Some((_, pct, slots, funded)) = b.iter().find(|x| x.0 == wallet) {
            early_mints.push(t.mint.clone());
            early.push((
                t.mint.clone(),
                *pct,
                *slots,
                funded.clone(),
                creator.as_deref() == Some(wallet),
            ));
        }
    }
    // Wallets among the first buyers of the same coins, twice or more.
    let mut together: BTreeMap<String, usize> = BTreeMap::new();
    for t in traced.iter().filter(|t| early_mints.contains(&t.mint)) {
        for (w, ..) in buyers_of(t).0 {
            if w != wallet {
                *together.entry(w).or_default() += 1;
            }
        }
    }
    let mut together: Vec<(String, usize)> = together.into_iter().filter(|x| x.1 >= 2).collect();
    together.sort_by(|a, b| b.1.cmp(&a.1).then(a.0.cmp(&b.0)));
    together.truncate(10);
    // Early buyers it sent their first SOL to (each wallet once).
    let mut funded = vec![];
    let mut funded_wallets: HashSet<String> = HashSet::new();
    for t in traced.iter().filter(|t| !public && !ours.contains(&t.mint)) {
        let got: Vec<String> = buyers_of(t)
            .0
            .into_iter()
            .filter(|b| b.3.as_deref() == Some(wallet))
            .map(|b| b.0)
            .collect();
        if !got.is_empty() {
            funded.push((t.mint.clone(), got.len()));
            funded_wallets.extend(got);
        }
    }
    let mut all: Vec<String> = early_mints.clone();
    all.extend(funded.iter().map(|f| f.0.clone()));
    let names = names_of(pg, &all).await?;
    let grads = graduates(pg, &early_mints, &ours).await?;
    let by: HashMap<String, &Coin> = grads.iter().map(|g| (g.g.mint.clone(), g)).collect();
    let early_json: Vec<Value> = early
        .iter()
        .take(20)
        .map(|(m, pct, slots, f, own)| {
            let g = by.get(m).copied();
            json!({"coin": names.get(m).cloned().unwrap_or_else(|| short(m)),
            "bought_pct": pct, "slots_after_creation": slots,
            "sniper": !own && *slots < SNIPER_SLOTS,
            "its_own_coin": own,
            "funded_by": f.as_deref().map(short),
            "emptied_within_an_hour": g.map(|c| c.emptied_within_hour().is_some()),
            "latest_look": g.and_then(|c| c.latest().and_then(|l| {
                 let k = c.kept(l)?;
                 Some(json!({"look": viral::STAGES.iter().find(|s| s.0 == l.stage)?.2,
                             "kept_pct": (k * 10.0).round() / 10.0, "state": viral::state_of(k)}))
            }))})
        })
        .collect();
    let snipes = early.iter().filter(|e| !e.4 && e.2 < SNIPER_SLOTS).count();
    let mut words = vec![created.body["words"].as_str().unwrap_or("").to_string()];
    if early.is_empty() {
        words.push(format!(
            "It isn't among the first buyers of any of the {} coins whose first buyers the brain traced.",
            crate::community::mind::thousands(traced.len() as f64)
        ));
    } else {
        let mut s = format!(
            "It bought in the first minute of {} whose first buyers the brain traced",
            plural(early.len(), "coin", "coins")
        );
        if snipes > 0 {
            s.push_str(&format!(
                ", {} of them in the first {SNIPER_SLOTS} slots (a sniper's buy)",
                snipes
            ));
        }
        s.push('.');
        words.push(s);
    }
    if !together.is_empty() {
        words.push(format!(
            "{} bought in the first minute of 2 or more of the same coins.",
            plural(together.len(), "other wallet", "other wallets")
        ));
    }
    if !funded.is_empty() {
        let n = funded_wallets.len();
        words.push(format!(
            "It sent the first SOL to {} among the first buyers of {}.",
            plural(n, "wallet", "wallets"),
            plural(funded.len(), "traced coin", "traced coins")
        ));
    }
    let found = created.body["coins_seen"].as_u64().unwrap_or(0) > 0
        || !early.is_empty()
        || !funded.is_empty();
    let mut links = vec![json!({"label": short(wallet), "wallet": wallet})];
    for g in grads.iter().take(6) {
        links.push(json!({"label": display(g), "pool": g.g.pool, "mint": g.g.mint}));
    }
    let mut body = json!({
        "found": found,
        "wallet": short(wallet),
        "words": words.join(" "),
        "created": {"coins": created.body["coins_seen"], "record": created.body["other_coins"],
                    "list": created.body["coins"]},
        "first_minute_buys": early_json,
        "first_minute_buys_total": early.len(),
        "snipes": snipes,
        "bought_alongside": together.iter().map(|(w, k)| json!({"wallet": short(w), "coins": k})).collect::<Vec<_>>(),
        "funded_first_buyers": funded.iter().map(|(m, n)| json!({"coin": names.get(m).cloned().unwrap_or_else(|| short(m)), "wallets": n})).collect::<Vec<_>>(),
        "traced_coins": traced.len(),
        "definitions": viral::DEFINITIONS,
        "note": "Public chain facts as the brain saw them: coins it created that the brain saw, and its first-minute buys in coins whose first buyers Ask traced (the top 15 buyers of each). A shared funder or buying together is a fact about the chain, not proof of who anyone is. Never call anyone a scammer.",
    });
    if public && let Some(o) = body.as_object_mut() {
        o.remove("funded_first_buyers");
    }
    Ok(Answer {
        body,
        links: json!(links),
        pool: None,
        found,
    })
}

/// What an address stands for in a creator record: a coin (its mint and
/// creator) or a creator's wallet.
pub enum Subject {
    Coin {
        mint: String,
        creator: Option<CreatorRow>,
    },
    Creator(String),
}

/// Works out whether `a` is a coin (graduate, recorded, or a pump.fun coin
/// whose curve is read now) or a creator's wallet.
pub async fn subject(
    svc: &Service,
    c: &Community,
    a: &str,
    now: DateTime<Utc>,
) -> Result<Subject, FactsError> {
    let pg = &svc.store.pg;
    if let Some((_, mint)) = store::graduate_by(pg, a).await? {
        let creator = creator_for(svc, c, &mint, now).await?;
        return Ok(Subject::Coin { mint, creator });
    }
    if let Some(r) = store::creator_of(pg, a).await? {
        return Ok(Subject::Coin {
            mint: a.to_string(),
            creator: Some(r),
        });
    }
    if store::creator_count(pg, a).await? > 0 {
        return Ok(Subject::Creator(a.to_string()));
    }
    match creator_for(svc, c, a, now).await? {
        Some(r) => Ok(Subject::Coin {
            mint: a.to_string(),
            creator: Some(r),
        }),
        None => Ok(Subject::Creator(a.to_string())),
    }
}

/// The creator record for an address (a coin, or a creator's wallet).
pub async fn creator_answer(
    svc: &Service,
    c: &Community,
    a: &str,
    now: DateTime<Utc>,
) -> Result<Answer, FactsError> {
    let a = super::checked(svc, c, a).await?;
    match subject(svc, c, &a, now).await? {
        Subject::Coin {
            mint,
            creator: Some(r),
        } => {
            if r.creator == c.cfg.mint {
                return Err(FactsError::Own);
            }
            Ok(creator_record(svc, c, &r.creator, Some(&mint), Some(&r.source)).await?)
        }
        Subject::Coin {
            mint,
            creator: None,
        } => Err(FactsError::Nothing(format!(
            "The brain doesn't know who created {}: its graduation and bonding curve don't name a creator.",
            short(&mint)
        ))),
        Subject::Creator(w) => {
            let mut ans = creator_record(svc, c, &w, None, None).await?;
            if ans.body["coins_seen"] == 0 {
                return Err(FactsError::Nothing(
                    "That address isn't a pump.fun coin, and the brain hasn't seen it create any coin.".into(),
                ));
            }
            ans.body["asked_about"] = json!("a creator's wallet");
            Ok(ans)
        }
    }
}

fn out(cx: &Ctx<'_>, a: Answer, label: String, kind: &'static str) -> Out {
    let mut body = a.body;
    tools::humanize(&mut body, cx.now);
    Out {
        outcome: if a.found { tools::FOUND } else { tools::EMPTY },
        body,
        kind,
        reference: a.pool.clone(),
        label,
        series: Some(json!({"links": a.links})),
        coins: a.pool.into_iter().collect(),
    }
}

pub async fn creator_lookup(cx: &mut Ctx<'_>, input: &Value) -> Result<Out, Miss> {
    let asked = input["coin"]
        .as_str()
        .or(input["mint"].as_str())
        .or(input["pool"].as_str())
        .or(input["wallet"].as_str())
        .unwrap_or("")
        .trim()
        .to_string();
    let a = creator_answer(cx.svc, cx.c, &asked, cx.now)
        .await
        .map_err(FactsError::miss)?;
    let label = match a.body["coins"]
        .as_array()
        .and_then(|l| l.iter().find(|x| x["this_coin"] == true))
    {
        Some(x) => format!("Who created {}", x["coin"].as_str().unwrap_or("the coin")),
        None => format!(
            "Coins created by {}",
            a.body["creator"].as_str().unwrap_or("the wallet")
        ),
    };
    Ok(out(cx, a, label, "coin"))
}

pub async fn wallet_lookup(cx: &mut Ctx<'_>, input: &Value) -> Result<Out, Miss> {
    let asked = input["wallet"]
        .as_str()
        .or(input["coin"].as_str())
        .unwrap_or("");
    let w = super::checked(cx.svc, cx.c, asked)
        .await
        .map_err(FactsError::miss)?;
    if store::graduate_by(&cx.svc.store.pg, &w)
        .await
        .map_err(tools::internal)?
        .is_some()
    {
        return Err(Miss::from(
            "That's a coin, not a wallet: creator_record says who created it.",
        ));
    }
    let a = wallet_record(cx.svc, cx.c, &w, false)
        .await
        .map_err(tools::internal)?;
    let label = format!("Wallet {}", short(&w));
    Ok(out(cx, a, label, "wallet_record"))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn traced(mint: &str, creator: &str, buyers: &[(&str, u64)]) -> Traced {
        Traced {
            mint: mint.into(),
            done_at: None,
            result: json!({"found": true, "creator": creator,
                "top_buyers": buyers.iter().map(|(w, s)| json!({"wallet": w, "bought_pct": 1.0, "slots_after_creation": s})).collect::<Vec<_>>()}),
        }
    }

    fn a(n: u8) -> String {
        bs58::encode([n; 32]).into_string()
    }

    #[test]
    fn wallets_that_keep_buying_together_are_counted_across_coins() {
        let (w1, w2, w3, cr) = (a(1), a(2), a(3), a(9));
        let t1 = traced("m1", &cr, &[(&w1, 0), (&w2, 1), (&cr, 0)]);
        let t2 = traced("m2", &cr, &[(&w1, 0), (&w2, 5), (&w3, 9)]);
        let t3 = traced("m3", &a(8), &[(&w1, 0), (&w2, 0)]);
        let r = repeat_buyers(&[&t1, &t2], 8);
        assert_eq!(r, vec![(w1.clone(), 2), (w2.clone(), 2)]);
        let s = shared_buyers(&t1, &[t1.clone(), t2.clone(), t3.clone()], 5);
        assert_eq!(s, vec![("m2".to_string(), 2), ("m3".to_string(), 2)]);
    }

    #[test]
    fn the_record_reads_as_counts_never_judgements() {
        let t = Tally {
            coins: 6,
            graduated: 6,
            emptied_hour: 5,
            alive: 1,
            dying: 0,
            dead: 5,
            passed: 0,
        };
        let w = tally_words(&t, true);
        assert_eq!(
            w,
            "Besides this coin, the brain saw this creator make 6 other coins; 6 graduated, and 5 of those emptied within an hour (under 10% of the SOL it graduated with by the 1-hour look). At their latest look: 1 alive, 0 dying, 5 dead."
        );
        assert!(!w.to_lowercase().contains("scam"));
        assert_eq!(
            tally_words(&Tally::default(), true),
            "The brain hasn't seen this creator make any other coin."
        );
        let none = Tally {
            coins: 2,
            ..Tally::default()
        };
        assert!(
            tally_words(&none, false).ends_with("none of them graduated while the brain watched.")
        );
        let one = Tally {
            coins: 1,
            graduated: 1,
            emptied_hour: 1,
            dead: 1,
            ..Tally::default()
        };
        let w = tally_words(&one, false);
        assert!(w.starts_with("The brain saw this wallet create 1 coin; 1 graduated, and it emptied within an hour"), "{w}");
    }

    /// TM-57: a first payer isn't a creator, and many coins may be a
    /// launch service; both are said, never counted as one person's.
    #[test]
    fn launch_services_and_first_payers_are_said_not_counted() {
        let many = Tally {
            coins: 34,
            graduated: 3,
            emptied_hour: 3,
            ..Tally::default()
        };
        let w = record_words(&many, false, 0);
        assert!(
            w.starts_with("A wallet named creator of 34 coins the brain saw: it may be a launch service, not one person. The brain saw this wallet create 34 coins"),
            "{w}"
        );
        let few = Tally {
            coins: 2,
            ..Tally::default()
        };
        let w = record_words(&few, true, 3);
        assert!(!w.contains("launch service, not one person"), "{w}");
        assert!(
            w.ends_with("3 more coins where this wallet only paid the first transaction aren't counted: that payer is often a launch service."),
            "{w}"
        );
        assert_eq!(record_words(&few, true, 0), tally_words(&few, true));
    }

    #[test]
    fn a_curve_names_its_creator_and_the_zero_key_is_no_one() {
        let path = format!(
            "{}/tests/fixtures/community/check-curve-curve.json",
            env!("CARGO_MANIFEST_DIR")
        );
        let v: Value = serde_json::from_str(&std::fs::read_to_string(path).unwrap()).unwrap();
        let data = {
            use base64::Engine;
            base64::engine::general_purpose::STANDARD
                .decode(v["result"]["value"]["data"][0].as_str().unwrap())
                .unwrap()
        };
        assert_eq!(
            curve_creator(&data).as_deref(),
            Some("72xrwt9zRyvmo2Kwf4snMRSQjDgW5gHqgFFKsrhcbkvd")
        );
        let mut zero = data.clone();
        zero[49..81].fill(0);
        assert_eq!(curve_creator(&zero), None);
        assert_eq!(curve_creator(&data[..60]), None);
        assert!(!real(NO_KEY));
    }

    #[test]
    fn a_real_graduation_names_its_creator() {
        let path = format!(
            "{}/tests/fixtures/community/graduation-tx.json",
            env!("CARGO_MANIFEST_DIR")
        );
        let v: Value = serde_json::from_str(&std::fs::read_to_string(path).unwrap()).unwrap();
        let g = live::graduation_in(&v["result"]).unwrap();
        assert!(real(&g.coin_creator), "{}", g.coin_creator);
        assert_ne!(g.coin_creator, g.creator, "not the pool authority");
    }
}

//! Graduations (see `live`): every coin pump.fun moves to PumpSwap, read
//! from the chain seconds after it happens, and the brain's looks at it.
//!
//! - Every `grad_every`, the migration account's newest signatures since the
//!   last one seen (`community_cursors`; after downtime at most
//!   [`MAX_PAGES`] pages back, the first run only the newest [`FIRST_RUN`]).
//!   Each successful one's transaction is read; PumpSwap's `CreatePoolEvent`
//!   in it, for a coin against SOL whose pool creator is pump.fun's pool
//!   authority for that coin, is a graduation. Then the coin's mint (name,
//!   symbol, decimals, authorities, what can block a sale; Metaplex's account
//!   for a classic mint's name). Stored: the graduation with both answers as
//!   evidence, the pool and token (cold, the outer shell), and a candidate
//!   found by `graduation`.
//! - Looks, 15 minutes, 1 hour and 6 hours after (the later two only for a
//!   coin looked at first; a look missed by far, after downtime, is skipped):
//!   the pool's vaults, the mint's and LP mint's supply (one call for many
//!   pools), the largest holders and the pool's latest 1,000 signatures.
//!   Facts: SOL in the pool then and at graduation, its size in dollars
//!   (twice the SOL side, at the latest SOL price), the top 10 and top
//!   holder's shares (the pool's vault left out), trades since graduation
//!   and in the last hour (successful transactions; when all 1,000 are taken
//!   the successful ones are a floor, said so). The pool row's size and trades follow.
//! - At 15 minutes, the brain's screen rules (the same settings as its own
//!   screen) on those facts: authorities and sale blockers from the mint read
//!   at graduation, the top 10, the size, the age, PumpSwap, LP tokens
//!   outstanding, canonical; CoinGecko's honeypot, trust score and locked
//!   share are not known here, which those rules accept. The screen row and
//!   its claim are stored as the brain's screen stores them; a coin that
//!   passes moves in to the middle shell.
//! - A coin that passed gets the brain's take at each look (`takes`).

use std::collections::HashMap;
use std::sync::{Arc, Mutex};

use chrono::{DateTime, Duration as Span, TimeZone, Utc};
use mb_perceive::solana::{read_u64, rpc::parse_multiple_accounts, token_account_amount};
use mb_store::community::{self as store, Graduation, NewGraduation};
use mb_store::mind::{self, NewCandidate, NewClaim};
use mb_store::universe::{self as uni, PoolUpsert, TokenUpsert};
use mb_types::MAX_TX_VERSION;
use serde_json::{Value, json};

use super::Community;
use super::live::{self, LiveConfig, ReadError, Reader};
use crate::Service;
use crate::screen::{self, Fact, Facts};

const CURSOR: &str = "graduations";
/// Signatures per page, and pages read back after downtime.
pub const PAGE: usize = 100;
pub const MAX_PAGES: usize = 5;
/// The first run starts with this many of the newest.
pub const FIRST_RUN: usize = 20;
/// A signature whose transaction can't be read is tried this many times.
const TRIES: u32 = 3;
/// Pools per getMultipleAccounts (four accounts each, 100 keys a call).
pub const PER_CALL: usize = 25;
/// Looks per stage per pass.
const LOOK_BATCH: i64 = 40;
/// Signatures read per look (the RPC's limit).
pub const TRADES_LIMIT: usize = 1000;

/// The looks: stage, when after graduating, how late it may still be taken,
/// and the look it needs first.
pub const STAGES: [(&str, i64, i64, Option<&str>); 3] = [
    ("15m", 15, 45, None),
    ("1h", 60, 120, Some("15m")),
    ("6h", 360, 360, Some("15m")),
];

/// Signatures whose transaction couldn't be read yet, and how often.
#[derive(Default)]
pub struct Retries(Mutex<HashMap<String, u32>>);

pub fn start(svc: &Service, c: &Arc<Community>, r: &Reader, cfg: &LiveConfig) {
    if cfg.grad_every.is_zero() {
        return;
    }
    let (svc, c, r, cfg) = (svc.clone(), c.clone(), r.clone(), cfg.clone());
    tokio::spawn(async move {
        tokio::time::sleep(std::time::Duration::from_secs(25)).await;
        match backfill_split(&svc, c.now()).await {
            Ok(n) if n > 0 => tracing::info!(looks = n, "community: split-supply facts filled in"),
            Ok(_) => {}
            Err(e) => tracing::warn!(error = %e, "community: split-supply facts not filled in"),
        }
        super::facts::creators::backfill_logged(&svc, c.now()).await;
        let retries = Retries::default();
        let mut tick = tokio::time::interval(cfg.grad_every);
        tick.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
        let mut paused_until: Option<DateTime<Utc>> = None;
        let mut polled: Option<std::time::Instant> = None;
        loop {
            tick.tick().await;
            let now = c.now();
            if paused_until.is_some_and(|t| now < t) {
                continue;
            }
            // While the migrations socket is live (`fast::socket`) the poll
            // only runs as its safety net; it takes over when the socket drops.
            let poll = if c.fast.poll_due(polled) {
                polled = Some(std::time::Instant::now());
                poll(&svc, &c, &r, &retries).await
            } else {
                Ok(0)
            };
            let looks = looks_pass(&svc, &c, &r, &cfg).await;
            let long = super::ask::looks::pass(&svc, &c, &r).await.map(|_| ());
            for res in [poll.map(|_| ()), looks, long] {
                match res {
                    Err(ReadError::Paused) => {
                        let t = super::mind::next_utc_midnight(now);
                        if paused_until != Some(t) {
                            tracing::info!(until = %t, "community graduations paused: daily credits used");
                        }
                        paused_until = Some(t);
                    }
                    Err(ReadError::Failed(e)) => {
                        tracing::warn!(error = %e, "community graduations: a read failed")
                    }
                    Ok(()) => {}
                }
            }
        }
    });
}

/// One poll: the new graduations since the last, stored. Returns how many.
pub async fn poll(
    svc: &Service,
    c: &Community,
    r: &Reader,
    retries: &Retries,
) -> Result<usize, ReadError> {
    let pg = &svc.store.pg;
    let now = c.now();
    let until = store::cursor(pg, CURSOR).await.map_err(ReadError::Failed)?;
    let mut sigs: Vec<Value> = vec![];
    let mut before: Option<String> = None;
    for _ in 0..MAX_PAGES {
        let mut opts = json!({"limit": PAGE, "commitment": "confirmed"});
        if let Some(u) = &until {
            opts["until"] = json!(u);
        }
        if let Some(b) = &before {
            opts["before"] = json!(b);
        }
        let res = r
            .call(
                "getSignaturesForAddress",
                json!([live::MIGRATION_ACCOUNT, opts]),
                now,
            )
            .await?;
        let page = res.result.as_array().cloned().unwrap_or_default();
        let full = page.len() >= PAGE;
        before = page
            .last()
            .and_then(|s| s["signature"].as_str())
            .map(String::from);
        sigs.extend(page);
        if until.is_none() || !full {
            break;
        }
    }
    if until.is_none() {
        sigs.truncate(FIRST_RUN);
    }
    let Some(newest) = sigs
        .first()
        .and_then(|s| s["signature"].as_str())
        .map(String::from)
    else {
        return Ok(0);
    };
    // Oldest first; stop at a transaction that can't be read yet, so the
    // next poll starts from it (up to `TRIES` times, then it is skipped).
    let mut done: Option<String> = until.clone();
    let mut n = 0;
    for s in sigs.iter().rev() {
        let Some(sig) = s["signature"].as_str() else {
            continue;
        };
        if s["err"].is_null() {
            match graduate(svc, c, r, sig, now).await {
                Ok(Some(true)) => n += 1,
                Ok(Some(false)) => {}
                Ok(None) | Err(ReadError::Failed(_)) => {
                    let again = {
                        let mut t = retries.0.lock().unwrap_or_else(|e| e.into_inner());
                        let k = t.entry(sig.to_string()).or_insert(0);
                        *k += 1;
                        let again = *k < TRIES;
                        if !again {
                            t.remove(sig);
                        }
                        again
                    };
                    if again {
                        if let Some(d) = &done {
                            store::set_cursor(pg, CURSOR, d)
                                .await
                                .map_err(ReadError::Failed)?;
                        }
                        return Ok(n);
                    }
                    tracing::warn!(
                        signature = sig,
                        "community graduations: skipped an unreadable migration"
                    );
                }
                Err(ReadError::Paused) => {
                    if let Some(d) = &done {
                        store::set_cursor(pg, CURSOR, d)
                            .await
                            .map_err(ReadError::Failed)?;
                    }
                    return Err(ReadError::Paused);
                }
            }
        }
        done = Some(sig.to_string());
    }
    store::set_cursor(pg, CURSOR, &newest)
        .await
        .map_err(ReadError::Failed)?;
    Ok(n)
}

/// Reads one migration: `Some(true)` a graduation stored, `Some(false)`
/// not a graduation (or already stored, or ours), `None` the transaction
/// isn't readable yet.
pub async fn graduate(
    svc: &Service,
    c: &Community,
    r: &Reader,
    sig: &str,
    now: DateTime<Utc>,
) -> Result<Option<bool>, ReadError> {
    graduate_via(svc, c, r, sig, now, super::fast::Arrival::poll(now)).await
}

/// [`graduate`], saying when and how the brain heard of it (the poll, or
/// the migrations socket): the verdict's latency stamps start there.
pub async fn graduate_via(
    svc: &Service,
    c: &Community,
    r: &Reader,
    sig: &str,
    now: DateTime<Utc>,
    arrival: super::fast::Arrival,
) -> Result<Option<bool>, ReadError> {
    if super::fast::known(svc, c, sig).await {
        return Ok(Some(false));
    }
    let pg = &svc.store.pg;
    let params = json!([sig, {"encoding": "json", "maxSupportedTransactionVersion": MAX_TX_VERSION, "commitment": "confirmed"}]);
    let res = r.call("getTransaction", params.clone(), now).await?;
    if res.result.is_null() {
        return Ok(None);
    }
    let Some(cp) = live::graduation_in(&res.result) else {
        return Ok(Some(false));
    };
    if cp.base_mint == c.cfg.mint {
        return Ok(Some(false));
    }
    if store::graduation(pg, &cp.pool)
        .await
        .map_err(ReadError::Failed)?
        .is_some()
    {
        return Ok(Some(false));
    }
    let evidence = live::keep(svc, "getTransaction", &params, &res, now).await;
    let mp = json!([cp.base_mint, {"encoding": "jsonParsed", "commitment": "confirmed"}]);
    let m = r.call("getAccountInfo", mp.clone(), now).await?;
    let mint_evidence = live::keep(svc, "getAccountInfo", &mp, &m, now).await;
    let facts = live::mint_facts(&m.result["value"]);
    let token_program = facts
        .as_ref()
        .map(|f| f.token_program.clone())
        .unwrap_or_else(|| live::TOKEN_PROGRAM.to_string());
    let (mut name, mut symbol) = facts
        .as_ref()
        .map(|f| (f.name.clone(), f.symbol.clone()))
        .unwrap_or_default();
    // A classic mint keeps its name in Metaplex's account.
    if name.is_none()
        && symbol.is_none()
        && token_program == live::TOKEN_PROGRAM
        && let Some(md) = live::metadata_account(&cp.base_mint)
    {
        let p = json!([md, {"encoding": "base64", "commitment": "confirmed"}]);
        if let Ok(a) = r.call("getAccountInfo", p, now).await {
            let data = a.result["value"]["data"][0]
                .as_str()
                .and_then(|b| {
                    use base64::Engine;
                    base64::engine::general_purpose::STANDARD.decode(b).ok()
                })
                .unwrap_or_default();
            (name, symbol) = live::metaplex_names(&data);
        }
    }
    let (Some(base_vault), Some(quote_vault)) = (
        live::ata(&cp.pool, &token_program, &cp.base_mint),
        live::ata(&cp.pool, live::TOKEN_PROGRAM, live::WSOL),
    ) else {
        return Ok(Some(false));
    };
    let at = res.result["blockTime"]
        .as_i64()
        .unwrap_or(cp.timestamp)
        .min(now.timestamp());
    let graduated_at = Utc.timestamp_opt(at, 0).single().unwrap_or(now);
    let decimals = facts
        .as_ref()
        .map(|f| f.decimals)
        .unwrap_or(cp.base_decimals);
    let mint_json = facts.as_ref().map_or(json!({}), |f| {
        json!({"token_program": f.token_program, "supply": f.supply.to_string(),
               "mint_authority": f.mint_authority, "freeze_authority": f.freeze_authority,
               "sell_blockers": f.sell_blockers})
    });
    let sol_usd = store::sol_usd(pg, now, Span::hours(2))
        .await
        .map_err(ReadError::Failed)?
        .map(|x| x.0);
    let fail = ReadError::Failed;
    uni::upsert_tokens(
        pg,
        &[
            TokenUpsert {
                mint: cp.base_mint.clone(),
                symbol: symbol.clone(),
                name: name.clone(),
                decimals: Some(decimals as i16),
                coingecko_id: None,
                image_url: None,
            },
            TokenUpsert {
                mint: live::WSOL.into(),
                symbol: Some("SOL".into()),
                name: Some("Wrapped SOL".into()),
                decimals: Some(9),
                coingecko_id: None,
                image_url: None,
            },
        ],
    )
    .await
    .map_err(fail)?;
    uni::upsert_pools(
        pg,
        &[PoolUpsert {
            address: cp.pool.clone(),
            dex: Some("pumpswap".into()),
            name: symbol.as_ref().map(|s| format!("{s} / SOL")),
            base_mint: cp.base_mint.clone(),
            quote_mint: live::WSOL.into(),
            created_at: Some(graduated_at),
            reserve_usd: sol_usd.map(|u| 2.0 * live::sol(cp.pool_quote) * u),
            volume_h24_usd: None,
            tx_h1: None,
        }],
    )
    .await
    .map_err(ReadError::Failed)?;
    uni::set_vaults(pg, &cp.pool, &base_vault, &quote_vault)
        .await
        .map_err(ReadError::Failed)?;
    let stored = store::insert_graduation(
        pg,
        &NewGraduation {
            pool: cp.pool.clone(),
            mint: cp.base_mint.clone(),
            signature: sig.to_string(),
            slot: res.result["slot"].as_i64().unwrap_or(0),
            graduated_at,
            seen_at: now,
            symbol,
            name,
            decimals: Some(decimals as i16),
            base_raw: cp.pool_base,
            quote_raw: cp.pool_quote,
            base_vault,
            quote_vault,
            lp_mint: cp.lp_mint.clone(),
            evidence: evidence.clone(),
            mint_facts: mint_json,
            mint_evidence,
        },
    )
    .await
    .map_err(ReadError::Failed)?;
    if stored {
        super::facts::creators::at_graduation(pg, &cp, evidence.as_deref(), graduated_at, now)
            .await;
        let ev = evidence
            .as_deref()
            .map(hex)
            .map_or(json!([]), |h| json!([{"hash": h}]));
        mind::add_candidates(
            pg,
            &[NewCandidate {
                pool: cp.pool.clone(),
                mint: cp.base_mint.clone(),
                found_by: "graduation".into(),
                evidence: ev,
            }],
        )
        .await
        .map_err(ReadError::Failed)?;
        tracing::info!(pool = %cp.pool, mint = %cp.base_mint, "community: graduation");
        let slot = res.result["slot"].as_i64();
        super::fast::graduated(svc, c, r, &cp, slot, graduated_at, arrival).await;
    }
    Ok(Some(stored))
}

pub fn hex(b: &[u8]) -> String {
    b.iter().map(|x| format!("{x:02x}")).collect()
}

/// The looks due now, each stage in turn.
pub async fn looks_pass(
    svc: &Service,
    c: &Community,
    r: &Reader,
    cfg: &LiveConfig,
) -> Result<(), ReadError> {
    let pg = &svc.store.pg;
    let now = c.now();
    for (stage, after, grace, needs) in STAGES {
        let due = store::looks_due(
            pg,
            stage,
            needs,
            now,
            Span::minutes(after),
            Span::minutes(grace),
            LOOK_BATCH,
        )
        .await
        .map_err(ReadError::Failed)?;
        for chunk in due.chunks(PER_CALL) {
            let read = read_pools(svc, r, chunk, now).await?;
            for (g, acc) in chunk.iter().zip(read.accounts) {
                look(svc, c, r, cfg, stage, g, acc, &read.evidence, now).await?;
            }
        }
    }
    Ok(())
}

/// One getMultipleAccounts answer for some pools: per pool its base and
/// quote vault amounts and its mint's and LP mint's supply (raw), and the
/// answer's evidence.
pub struct PoolsRead {
    pub accounts: Vec<[Option<u64>; 4]>,
    pub evidence: Option<String>,
    pub slot: u64,
}

pub async fn read_pools(
    svc: &Service,
    r: &Reader,
    gs: &[Graduation],
    now: DateTime<Utc>,
) -> Result<PoolsRead, ReadError> {
    let keys: Vec<String> = gs
        .iter()
        .flat_map(|g| {
            [
                g.base_vault.clone(),
                g.quote_vault.clone(),
                g.mint.clone(),
                g.lp_mint.clone(),
            ]
        })
        .collect();
    let params = json!([keys, {"encoding": "base64", "commitment": "confirmed"}]);
    let res = r.call("getMultipleAccounts", params.clone(), now).await?;
    let evidence = live::keep(svc, "getMultipleAccounts", &params, &res, now)
        .await
        .map(|h| hex(&h));
    let (slot, accts) = parse_multiple_accounts(&res.result);
    let data = |i: usize| accts.get(i).cloned().flatten().map(|a| a.data);
    let accounts = (0..gs.len())
        .map(|p| {
            let b = 4 * p;
            [
                data(b).and_then(|d| token_account_amount(&d)),
                data(b + 1).and_then(|d| token_account_amount(&d)),
                data(b + 2).and_then(|d| read_u64(&d, 36)),
                data(b + 3).and_then(|d| read_u64(&d, 36)),
            ]
        })
        .collect();
    Ok(PoolsRead {
        accounts,
        evidence,
        slot,
    })
}

/// Takes one look: reads holders and trades, stores the facts, and at the
/// first look runs the checks.
#[allow(clippy::too_many_arguments)]
async fn look(
    svc: &Service,
    c: &Community,
    r: &Reader,
    cfg: &LiveConfig,
    stage: &str,
    g: &Graduation,
    acc: [Option<u64>; 4],
    accounts_ev: &Option<String>,
    now: DateTime<Utc>,
) -> Result<(), ReadError> {
    let pg = &svc.store.pg;
    let [base, quote, supply, lp] = acc;
    let lp_params = json!([g.mint, {"commitment": "confirmed"}]);
    let largest = r
        .call("getTokenLargestAccounts", lp_params.clone(), now)
        .await;
    let largest = match largest {
        Ok(x) => Some(x),
        Err(ReadError::Paused) => return Err(ReadError::Paused),
        Err(ReadError::Failed(e)) => {
            tracing::warn!(pool = %g.pool, error = %e, "community look: holders unread");
            None
        }
    };
    let sp = json!([g.pool, {"limit": TRADES_LIMIT, "commitment": "confirmed"}]);
    let sigs = r.call("getSignaturesForAddress", sp.clone(), now).await?;
    let mut evidence: Vec<Value> = vec![];
    if let Some(h) = accounts_ev {
        evidence.push(json!({"hash": h, "what": "the pool's vaults and supplies"}));
    }
    let mut shares = None;
    let mut split = None;
    if let Some(l) = &largest {
        if let Some(h) = live::keep(svc, "getTokenLargestAccounts", &lp_params, l, now).await {
            evidence.push(json!({"hash": hex(&h), "what": "the largest holders"}));
        }
        shares = supply
            .and_then(|s| live::holder_shares(&l.result["value"], s, &[g.base_vault.as_str()]));
        split = supply
            .and_then(|s| live::split_supply(&l.result["value"], s, &[g.base_vault.as_str()]));
    }
    if let Some(h) = live::keep(svc, "getSignaturesForAddress", &sp, &sigs, now).await {
        evidence.push(json!({"hash": hex(&h), "what": "the pool's latest transactions"}));
    }
    let (trades, more) = live::trades_in(&sigs.result, TRADES_LIMIT);
    let hour_ago = (now - Span::hours(1)).timestamp();
    let tx_h1 = sigs
        .result
        .as_array()
        .map(|a| {
            a.iter()
                .filter(|s| {
                    s["err"].is_null() && s["blockTime"].as_i64().is_some_and(|t| t > hour_ago)
                })
                .count() as i64
        })
        .unwrap_or(0);
    let price = store::sol_usd(pg, now, Span::hours(2))
        .await
        .map_err(ReadError::Failed)?;
    let sol_now = quote.map(live::sol);
    let reserve_usd = sol_now.zip(price.map(|p| p.0)).map(|(s, u)| 2.0 * s * u);
    let minutes = (now - g.graduated_at).num_minutes();
    let facts = json!({
        "minutes": minutes,
        "sol_start": round2(live::sol(g.quote_raw as u64)),
        "sol": sol_now.map(round2),
        "base_raw": base.map(|b| b.to_string()),
        "sol_usd": price.map(|p| round2(p.0)),
        "sol_usd_source": price.map(|p| p.2),
        "reserve_usd": reserve_usd.map(|v| v.round()),
        "top10_pct": shares.map(|s| s.0),
        "top1_pct": shares.map(|s| s.1),
        "trades": trades,
        "trades_more": more,
        "trades_h1": tx_h1,
        "lp_outstanding": lp.map(|v| v.to_string()),
        "supply": supply.map(|v| v.to_string()),
    });
    let mut facts = facts;
    if shares.is_some() {
        split_facts(&mut facts, split);
    }
    if !store::insert_look(
        pg,
        &g.pool,
        stage,
        now,
        &facts,
        &Value::Array(evidence.clone()),
    )
    .await
    .map_err(ReadError::Failed)?
    {
        return Ok(());
    }
    store::set_pool_live(
        pg,
        &g.pool,
        reserve_usd,
        Some(tx_h1.min(i32::MAX as i64) as i32),
    )
    .await
    .map_err(ReadError::Failed)?;
    let passed = if stage == "15m" {
        check(svc, g, &facts, &evidence, now)
            .await
            .map_err(ReadError::Failed)?
    } else {
        mind::latest_verdicts(pg, std::slice::from_ref(&g.pool))
            .await
            .map_err(ReadError::Failed)?
            .get(&g.pool)
            .copied()
            .unwrap_or(false)
    };
    if passed {
        super::takes::write(svc, c, cfg, g, stage, &facts, now).await;
    }
    Ok(())
}

/// The brain screener's agenda score (`mb_brain::screener::candidate_score`,
/// which this crate can't reach), so graduates rank with its candidates.
fn candidate_score(reserve_usd: f64, tx_h1: f64) -> f64 {
    (1.0 + tx_h1.max(0.0)).ln() + (1.0 + reserve_usd.max(0.0) / 1000.0).ln()
}

/// Dollars in a few characters: $850, $45k, $1.2M.
fn usd_words(v: f64) -> String {
    if v >= 1e6 {
        format!("${:.1}M", v / 1e6)
    } else if v >= 1e3 {
        format!("${:.0}k", v / 1e3)
    } else {
        format!("${:.0}", v.max(0.0))
    }
}

fn round2(v: f64) -> f64 {
    (v * 100.0).round() / 100.0
}

/// A look's split-supply facts (`live::split_supply`): about how many
/// near-identical accounts hold the coin and their share of its supply
/// (null without the pattern), and that the holders were read for it.
pub fn split_facts(facts: &mut Value, split: Option<live::Split>) {
    facts["split_accounts"] = json!(split.map(|s| s.accounts));
    facts["split_pct"] = json!(split.map(|s| s.pct));
    facts["split_each_pct"] = json!(split.map(|s| s.each_pct));
    facts["split_checked"] = json!(true);
}

fn num(v: &Value) -> f64 {
    v.as_f64()
        .or_else(|| v.as_str().and_then(|s| s.parse().ok()))
        .unwrap_or(f64::NAN)
}

fn fact(value: f64, evidence: Vec<Value>, note: impl Into<String>) -> Fact {
    Fact {
        value,
        evidence,
        note: note.into(),
        missing: None,
    }
}

/// The screen's facts for a graduate at its first look, read from the chain.
pub fn chain_facts(g: &Graduation, look: &Value, look_ev: &[Value], now: DateTime<Utc>) -> Facts {
    let mut f = Facts::new();
    let m = &g.mint_facts;
    let mint_ev: Vec<Value> = g
        .mint_evidence
        .as_deref()
        .map(|h| vec![json!({"hash": hex(h), "path": "/result/value"})])
        .unwrap_or_default();
    let flag = |v: &Value| v.as_bool().map_or(f64::NAN, |b| b as u8 as f64);
    let at = g.graduated_at.to_rfc3339();
    f.insert(
        "mint_authority".into(),
        fact(
            flag(&m["mint_authority"]),
            mint_ev.clone(),
            format!("the coin's mint on Solana, read at graduation ({at})"),
        ),
    );
    f.insert(
        "freeze_authority".into(),
        fact(
            flag(&m["freeze_authority"]),
            mint_ev.clone(),
            format!("the coin's mint on Solana, read at graduation ({at})"),
        ),
    );
    for k in ["honeypot", "gt_score", "lp_locked_pct"] {
        f.insert(
            k.into(),
            fact(
                f64::NAN,
                vec![],
                "not read for graduations (a CoinGecko fact)",
            ),
        );
    }
    let ev_of = |what: &str| -> Vec<Value> {
        look_ev
            .iter()
            .filter(|e| e["what"].as_str().is_some_and(|w| w.contains(what)))
            .map(|e| json!({"hash": e["hash"]}))
            .collect()
    };
    f.insert(
        "top10_ex_pool_pct".into(),
        fact(num(&look["top10_pct"]), ev_of("holders"), "the 10 largest token accounts' share of the supply, the pool's vault left out (Solana)"),
    );
    let note = match look["sol_usd_source"].as_str() {
        Some(s) => format!("twice the pool's SOL (Solana) at the latest SOL price ({s})"),
        None => "twice the pool's SOL; no SOL price known".into(),
    };
    f.insert(
        "reserve_usd".into(),
        fact(num(&look["reserve_usd"]), ev_of("vaults"), note),
    );
    f.insert(
        "pool_age_h".into(),
        fact(
            (now - g.graduated_at).num_seconds() as f64 / 3600.0,
            vec![],
            format!(
                "graduated to PumpSwap {at} (Solana, transaction {})",
                g.signature
            ),
        ),
    );
    f.insert("pumpswap".into(), fact(1.0, vec![], "dex: pumpswap"));
    f.insert(
        "lp_outstanding".into(),
        fact(
            num(&look["lp_outstanding"]),
            ev_of("vaults"),
            "the pool's LP mint supply in raw units (Solana)",
        ),
    );
    f.insert(
        "canonical".into(),
        fact(
            1.0,
            vec![],
            "pump.fun's own pool for the coin (created by its pool authority)",
        ),
    );
    let blocked = match m["sell_blockers"].as_array() {
        Some(a) if a.is_empty() => 0.0,
        Some(_) => 1.0,
        None => f64::NAN,
    };
    f.insert(
        "sell_blocked".into(),
        fact(
            blocked,
            mint_ev,
            match m["sell_blockers"].as_array() {
                Some(a) if a.is_empty() => "the mint has nothing that can block a sale".to_string(),
                Some(a) => format!(
                    "the mint can block or skim a sale: {}",
                    a.iter()
                        .filter_map(Value::as_str)
                        .collect::<Vec<_>>()
                        .join(", ")
                ),
                None => "the mint couldn't be read".to_string(),
            },
        ),
    );
    f
}

/// Looks this far back get their split-supply facts filled in at start.
pub const BACKFILL_DAYS: i64 = 8;
const BACKFILL_LIMIT: i64 = 5000;

/// Fills in the split-supply facts of looks taken before they were recorded,
/// from each look's stored answer of its largest holders (the evidence store
/// on this machine; nothing is read from Solana). A look whose answer can't
/// be read is marked so (`split_checked: false`), not tried again. How
/// many looks were filled in.
pub async fn backfill_split(svc: &Service, now: DateTime<Utc>) -> anyhow::Result<usize> {
    let pg = &svc.store.pg;
    let since = now - Span::days(BACKFILL_DAYS);
    let rows = mb_store::community_viral::looks_unsplit(pg, since, BACKFILL_LIMIT).await?;
    let mut n = 0;
    for r in rows {
        let hash = r.evidence.as_array().into_iter().flatten().find_map(|e| {
            e["what"]
                .as_str()
                .is_some_and(|w| w.contains("holders"))
                .then(|| e["hash"].as_str().and_then(mb_contracts::hex32::decode))
                .flatten()
        });
        let supply = r.facts["supply"]
            .as_str()
            .and_then(|s| s.parse::<u64>().ok());
        // `false`: the holders' answer couldn't be read (so not known).
        let mut patch = json!({"split_checked": false});
        if let (Some(h), Some(supply)) = (hash, supply)
            && let Ok(bytes) = svc.store.evidence.read(&h).await
            && let Ok(v) = serde_json::from_slice::<Value>(&bytes)
        {
            let value = &v["result"]["value"];
            if value.is_array() {
                let split = live::split_supply(value, supply, &[r.base_vault.as_str()]);
                split_facts(&mut patch, split);
                n += 1;
            }
        }
        mb_store::community_viral::patch_look(pg, &r.pool, &r.stage, &patch).await?;
    }
    Ok(n)
}

/// A split supply fails the graduate screen at this share (percent of the
/// supply in near-identical accounts).
pub const SPLIT_FAIL_PCT: f64 = 50.0;
/// "Filled by few": the pool's SOL at least this many times what it
/// graduated with by the first look...
pub const FILLED_TIMES: f64 = 10.0;
/// ...on fewer than this many trades.
pub const FILLED_MAX_TRADES: i64 = 100;

/// "About 2,000 wallets hold exactly the same amount: 99.7% of the coin".
pub fn split_words(accounts: i64, pct: f64) -> String {
    format!(
        "about {} wallets hold exactly the same amount: {}% of the coin",
        super::mind::thousands(accounts as f64),
        pct_words(pct)
    )
}

/// 99.65 → "99.7", 12 → "12".
pub fn pct_words(v: f64) -> String {
    let r = (v * 10.0).round() / 10.0;
    if r.fract() == 0.0 {
        format!("{r:.0}")
    } else {
        format!("{r:.1}")
    }
}

/// Whether a first look shows a pool filled by few: its SOL at least
/// [`FILLED_TIMES`] what it graduated with, on fewer than
/// [`FILLED_MAX_TRADES`] trades (a count that is a floor never shows it).
/// `None` when the look lacks the figures.
pub fn filled_by_few(look: &Value) -> Option<bool> {
    let (a, b) = (look["sol_start"].as_f64()?, look["sol"].as_f64()?);
    let trades = look["trades"].as_i64()?;
    if a <= 0.0 {
        return None;
    }
    Some(b >= FILLED_TIMES * a && trades < FILLED_MAX_TRADES && look["trades_more"] != true)
}

/// The graduate screen's own checks beside the brain's rules, from the
/// first look: the split-supply check (fails at [`SPLIT_FAIL_PCT`] of the
/// supply in near-identical accounts; unknown passes, as the holders rule
/// already fails on unknown holders) and the "filled by few" fact. Adds both
/// facts and the check's verdict; returns whether the check passed.
pub fn graduate_checks(
    look: &Value,
    look_ev: &[Value],
    f: &mut Facts,
    verdicts: &mut Vec<screen::Verdict>,
) -> bool {
    let holders_ev: Vec<Value> = look_ev
        .iter()
        .filter(|e| e["what"].as_str().is_some_and(|w| w.contains("holders")))
        .map(|e| json!({"hash": e["hash"]}))
        .collect();
    let checked = look["split_checked"] == true;
    let pct = look["split_pct"].as_f64();
    let accounts = look["split_accounts"].as_i64();
    let value = match (checked, pct) {
        (_, Some(p)) => p,
        (true, None) => 0.0,
        (false, None) => f64::NAN,
    };
    let note = match (pct, accounts) {
        (Some(p), Some(n)) => format!(
            "{} (the largest token accounts on Solana, the pool's vault left out)",
            split_words(n, p)
        ),
        _ if checked => {
            "no group of 10 or more accounts holding the same amount among the largest (Solana)"
                .into()
        }
        _ => "the largest holders couldn't be read".into(),
    };
    f.insert("split_pct".into(), fact(value, holders_ev.clone(), note));
    let filled = filled_by_few(look);
    let filled_note = match (
        look["sol_start"].as_f64(),
        look["sol"].as_f64(),
        look["trades"].as_i64(),
    ) {
        (Some(a), Some(b), Some(t)) => format!(
            "the pool's SOL went from {} to {} by the first look ({} minutes), on {}{} trades",
            super::mind::sol_words(a),
            super::mind::sol_words(b),
            look["minutes"].as_i64().unwrap_or(15),
            if look["trades_more"] == true {
                "at least "
            } else {
                ""
            },
            super::mind::thousands(t as f64)
        ),
        _ => "the pool's SOL or trades weren't read".into(),
    };
    let vaults_ev: Vec<Value> = look_ev
        .iter()
        .filter(|e| {
            e["what"]
                .as_str()
                .is_some_and(|w| w.contains("vaults") || w.contains("transactions"))
        })
        .map(|e| json!({"hash": e["hash"]}))
        .collect();
    f.insert(
        "filled_by_few".into(),
        fact(
            filled.map_or(f64::NAN, |b| b as u8 as f64),
            vaults_ev,
            filled_note,
        ),
    );
    // Unknown (NaN) passes.
    let pass = value.is_nan() || value < SPLIT_FAIL_PCT;
    verdicts.push(screen::Verdict {
        rule: "split_supply".into(),
        pass,
        expr: format!("split_pct < {SPLIT_FAIL_PCT}"),
        reason: (!pass).then(|| split_words(accounts.unwrap_or(0), value)),
        read: [("split_pct".to_string(), value.is_finite().then_some(value))]
            .into_iter()
            .collect(),
    });
    pass
}

/// The first look's checks: stored as the brain's screen stores them.
/// Returns whether the coin passed (and if so moves it in a shell).
pub async fn check(
    svc: &Service,
    g: &Graduation,
    look: &Value,
    look_ev: &[Value],
    now: DateTime<Utc>,
) -> anyhow::Result<bool> {
    let pg = &svc.store.pg;
    let settings = crate::settings::load(pg).await?;
    let cfg = settings.screen();
    let mut facts = chain_facts(g, look, look_ev, now);
    let (pass, mut verdicts) = screen::evaluate(&cfg, &facts)?;
    let pass = graduate_checks(look, look_ev, &mut facts, &mut verdicts) && pass;
    let hash = cfg.hash();
    let id = mind::insert_screen(
        pg,
        &g.pool,
        &g.mint,
        &hash,
        pass,
        &serde_json::to_value(&verdicts)?,
        &serde_json::to_value(&facts)?,
    )
    .await?;
    mind::mark_screened(pg, &g.pool).await?;
    let failed: Vec<&str> = verdicts
        .iter()
        .filter(|v| !v.pass)
        .map(|v| v.rule.as_str())
        .collect();
    let mut evidence: Vec<Value> = facts.values().flat_map(|f| f.evidence.clone()).collect();
    evidence.sort_by_key(|v| v.to_string());
    evidence.dedup();
    if !evidence.is_empty() {
        mind::insert_claim(
            pg,
            &NewClaim {
                subject: format!("pool:{}", g.pool),
                key: "screen".into(),
                kind: "computed".into(),
                value: json!({"pass": pass, "config": hash, "failed": failed, "screen_id": id, "found_by": "graduation"}),
                valid_from: now,
                valid_to: None,
                confidence: 1.0,
                evidence: Value::Array(evidence),
                author: "brain".into(),
                session: None,
                model: None,
                source: "screen".into(),
            },
        )
        .await?;
    }
    if pass {
        // Never "passed" (TM-7): what ran, and that it isn't a rating.
        let ran = verdicts.iter().filter(|v| v.pass).count();
        let none_failed = super::claims::none_failed(ran, false);
        store::warm_up(
            pg,
            &g.pool,
            &format!(
                "{none_failed} 15 minutes after graduating ({})",
                super::claims::NOT_A_RATING
            ),
            now,
        )
        .await?;
        // A research subject, as the brain's own screener adds one for a pool
        // that passes: a round without quorum researches the brain's top open
        // item, and holders vote on them. Without this, on days the market
        // data runs out early, the agenda stayed empty and rounds researched
        // nothing. Kept for a round, so the next close still finds it.
        let reserve = facts.get("reserve_usd").map(|f| f.value).unwrap_or(0.0);
        let trades = look["trades"].as_f64().unwrap_or(0.0);
        let more = if look["trades_more"].as_bool() == Some(true) {
            "at least "
        } else {
            ""
        };
        let round_s = super::Params::from_settings(&settings).round_hours * 3600;
        mind::agenda_put(
            pg,
            &format!("pool:{}", g.pool),
            "candidate",
            // Holders read it on the ballot: plain words, no config hash (the
            // screen row in the evidence has it).
            &format!(
                "{} 15 minutes after graduating from pump.fun ({}): a {} pool, {more}{trades:.0} trades so far.",
                super::claims::none_failed_cap(ran, false),
                super::claims::NOT_A_RATING,
                usd_words(reserve)
            ),
            candidate_score(reserve, look["trades_h1"].as_f64().unwrap_or(trades)),
            &json!([{ "screen": id }]),
            round_s,
        )
        .await?;
    }
    tracing::info!(pool = %g.pool, pass, failed = ?failed, "community: graduate checked");
    Ok(pass)
}

//! `receipts {mint?, hours?, day?, limit?}` ("Prove
//! the brain called it"): the brain's flags on graduates as receipts, built
//! here in code, never by the model.
//!
//! A flag is a record the brain kept when it happened: a graduate's check
//! (15 minutes after it graduated: pass or fail, and the reasons it failed)
//! or a take shown on the Brain Cam. Each is a leaf of the fork's kind
//! `community` in the Proof of Foresight batches
//! (`mb_store::community_receipts`): when anchoring is on, the batch's root
//! goes on Solana in one Memo transaction, so anyone can check on the Proofs
//! page that the flag existed, unchanged, by that block's time. Until it is,
//! a receipt says "recorded at 02:32 UTC; not yet sealed on Solana".
//!
//! - With a mint (or a graduate's pool): that coin's earliest flags, each
//!   with its receipt, its batch (the transaction, slot and block time once
//!   it landed) and whether the seal came before the pool died; then what
//!   happened since, from its looks and moves (`viral::Coin`, the same
//!   definitions as the other viral lookups).
//! - Without: the brain's calls in a window: graduates its check failed
//!   whose pool then died (under 10% of its graduation SOL after the
//!   check), the most SOL lost first, with how many it failed and passed and
//!   how each group ended up, so the answer can't pick only the hits.
//!
//! The chain links under the answer carry each coin's proof page
//! (`community:screen.<id>`) and, once sealed on mainnet, the transaction
//! that sealed it.

use chrono::{DateTime, Datelike, Duration, Utc};
use mb_anchor::{Kind, RecordRef};
use mb_store::community_receipts::{self as store, Flag, FlagRow, Seal};
use serde_json::{Value, json};

use super::tools::{self, Ctx, Miss, Out};
use super::viral::{self, Coin, DEAD_PCT, STAGES};
use crate::community::mind;
use crate::status::AnchorStatus;

/// Flags shown for one coin at most (its check and the takes after it).
pub const MAX_FLAGS: i64 = 4;
/// Calls listed at most.
pub const MAX_CALLS: usize = 5;
/// A take's words, cut to this.
const MAX_TAKE: usize = 240;
/// A check counts as before the pool died only when the pool was still
/// above the line a minute after it (the first look and the check are a
/// second apart).
const SAME_TIME_S: i64 = 60;

/// The words for a flag recorded but not on Solana yet (the spec's).
pub const NOT_SEALED: &str = "not yet sealed on Solana";

/// What a call is, as every list result says.
pub const CALL: &str = "a call = the brain's check (15 minutes after graduating) failed the coin, and its pool's SOL later fell under 10% of what it graduated with (dead)";

/// The record a flag's proof page shows, as `RecordRef` names it
/// (`community:screen.12`), if `s` is one.
pub fn proof_record(s: &str) -> Option<String> {
    let r = RecordRef::parse(s).ok()?;
    (r.kind == Kind::Community).then(|| r.to_string())
}

/// "02:32 UTC", or "02:32 UTC on Dec 18" on another day than `now`'s.
pub fn clock(t: DateTime<Utc>, now: DateTime<Utc>) -> String {
    if t.date_naive() == now.date_naive() {
        t.format("%H:%M UTC").to_string()
    } else if t.year() == now.year() {
        t.format("%H:%M UTC on %b %-d").to_string()
    } else {
        t.format("%H:%M UTC on %b %-d, %Y").to_string()
    }
}

/// Where a flag stands: `sealed` (its batch landed on Solana), `sealing`
/// (in a batch on its way), `not_sealed` (in no batch yet) or `given_up`
/// (its batch was given up before it landed).
pub fn seal_state(seal: Option<&Seal>) -> &'static str {
    match seal.map(|s| s.state.as_str()) {
        Some("landed") => "sealed",
        Some("failed") => "given_up",
        Some(_) => "sealing",
        None => "not_sealed",
    }
}

/// The receipt line for a flag recorded at `at`: "recorded at 02:32 UTC;
/// not yet sealed on Solana" while anchoring is off; "…; sealed on Solana at
/// 02:40 UTC (slot 312,345,678)" once its batch landed.
pub fn receipt(
    at: DateTime<Utc>,
    seal: Option<&Seal>,
    anchoring_on: bool,
    now: DateTime<Utc>,
) -> String {
    let rec = format!("recorded at {}", clock(at, now));
    match seal {
        Some(s) if s.state == "landed" => {
            let net = if s.network == "mainnet" {
                String::new()
            } else {
                format!(" {}", s.network)
            };
            let when = s
                .block_time
                .map(|t| format!(" at {}", clock(t, now)))
                .unwrap_or_default();
            let slot = s
                .slot
                .map(|n| format!(" (slot {})", mind::thousands(n as f64)))
                .unwrap_or_default();
            format!("{rec}; sealed on Solana{net}{when}{slot}")
        }
        Some(s) if s.state == "failed" => {
            format!("{rec}; not sealed on Solana: its batch was given up")
        }
        Some(_) => format!("{rec}; {NOT_SEALED}: its batch is on its way"),
        None if anchoring_on => format!("{rec}; {NOT_SEALED}: the next anchoring run commits it"),
        None => format!("{rec}; {NOT_SEALED}"),
    }
}

/// Whether a landed seal's block time came before `dead_at` (None when
/// either isn't known).
pub fn sealed_before(seal: Option<&Seal>, dead_at: Option<DateTime<Utc>>) -> Option<bool> {
    let s = seal.filter(|s| s.state == "landed")?;
    Some(s.block_time? < dead_at?)
}

/// What anchoring does on this site now, in words.
pub fn anchoring_words(a: &AnchorStatus, every_min: i64) -> String {
    if a.state == "off" {
        "Anchoring is off on this site for now: the brain records every flag with its time, but none is sealed on Solana yet, so a receipt shows only when the brain recorded it.".into()
    } else {
        format!(
            "Anchoring is on: about every {every_min} minutes the brain commits its new records to Solana {} in one transaction, so anyone can check on the Proofs page that a sealed flag existed, unchanged, by that transaction's time.",
            a.network
        )
    }
}

fn round1(v: f64) -> f64 {
    (v * 10.0).round() / 10.0
}

fn round2(v: f64) -> f64 {
    (v * 100.0).round() / 100.0
}

fn look_words(stage: &str) -> &'static str {
    STAGES
        .iter()
        .find(|(s, _, _)| *s == stage)
        .map_or("a look", |s| s.2)
}

fn minutes_words(m: i64) -> String {
    match m {
        1 => "1 minute".into(),
        m if m < 120 => format!("{m} minutes"),
        m if m < 2880 => format!("about {} hours", (m as f64 / 60.0).round() as i64),
        m => format!("about {} days", (m as f64 / 1440.0).round() as i64),
    }
}

/// When its pool died after `flag_at` (under [`DEAD_PCT`]% of its
/// graduation SOL more than a minute after it), and its SOL then.
pub fn died_after(c: &Coin, flag_at: DateTime<Utc>) -> Option<(DateTime<Utc>, f64)> {
    c.first_dead()
        .filter(|(t, _)| *t > flag_at + Duration::seconds(SAME_TIME_S))
}

/// What happened to the coin since a flag, in a line built from its looks
/// and moves.
pub fn outcome_line(c: &Coin, flag_at: DateTime<Utc>, now: DateTime<Utc>) -> String {
    if let Some((t, sol)) = died_after(c, flag_at) {
        return format!(
            "Its pool's SOL fell under {DEAD_PCT:.0}% of what it graduated with {} after the check: {} SOL at {}.",
            minutes_words((t - flag_at).num_minutes().max(1)),
            mind::sol_words(sol),
            clock(t, now)
        );
    }
    if c.first_dead().is_some() {
        return format!(
            "Its pool already held under {DEAD_PCT:.0}% of what it graduated with when the brain checked it."
        );
    }
    match c.latest().and_then(|l| Some((l, c.kept(l)?))) {
        Some((l, k)) => format!(
            "At its latest look ({}) its pool still held {}% of what it graduated with: {}.",
            look_words(&l.stage),
            viral_pct(k),
            viral::state_of(k)
        ),
        None => "The brain hasn't looked at it again yet.".into(),
    }
}

fn viral_pct(k: f64) -> String {
    crate::community::graduations::pct_words(k)
}

/// One flag in a result.
fn flag_json(
    f: &FlagRow,
    c: &Coin,
    on: bool,
    dead_at: Option<DateTime<Utc>>,
    now: DateTime<Utc>,
) -> Value {
    let seal = f.seal.as_ref();
    let mut v = json!({
        "record": f.flag.record().to_string(),
        "recorded_at": f.at.timestamp_millis(),
        "minutes_after_graduation": (f.at - c.g.graduated_at).num_minutes().max(0),
        "receipt": receipt(f.at, seal, on, now),
        "sealed": seal_state(seal),
    });
    match f.flag {
        Flag::Screen(_) => {
            v["flag"] = json!("check");
            v["verdict"] = json!(if f.pass == Some(true) {
                "passed"
            } else {
                "failed"
            });
            let failed: Vec<String> = f
                .rules
                .as_ref()
                .and_then(Value::as_array)
                .into_iter()
                .flatten()
                .filter(|r| r["pass"] == false)
                .map(mind::failed_words)
                .collect();
            if !failed.is_empty() {
                v["failed"] = json!(failed);
            }
        }
        Flag::Take(_) => {
            v["flag"] = json!("take");
            v["look"] = json!(look_words(f.stage.as_deref().unwrap_or("")));
            v["words"] = json!(super::clean(f.text.as_deref().unwrap_or(""), MAX_TAKE));
        }
        // `flags_of` reads checks and takes only (the verdicts at graduation
        // are on the record page, `community::lab::record`).
        Flag::Verdict(_) => {
            v["flag"] = json!("verdict");
            v["verdict"] = json!(if f.pass == Some(true) {
                "passed"
            } else {
                "failed"
            });
        }
    }
    if let Some(s) = seal.filter(|s| s.state == "landed") {
        v["seal"] = json!({"batch": s.batch, "network": s.network, "transaction": s.signature,
                           "slot": s.slot, "sealed_at": s.block_time.map(|t| t.timestamp_millis())});
        if let Some(b) = sealed_before(seal, dead_at) {
            v["sealed_before_it_died"] = json!(b);
        }
    }
    v
}

/// The chain links for a coin under the answer: its card, pool, token,
/// graduation, and its first flag's proof page (and the transaction that
/// sealed it, once on mainnet).
fn links(c: &Coin, first: Option<&FlagRow>) -> Value {
    let mut l = c.links();
    if let Some(f) = first {
        l["proof"] = json!(f.flag.record().to_string());
        if let Some(s) = f
            .seal
            .as_ref()
            .filter(|s| s.state == "landed" && s.network == "mainnet")
        {
            l["seal"] = json!(s.signature);
        }
    }
    l
}

/// The pool at each look, for the outcome.
fn looks_json(c: &Coin) -> Vec<Value> {
    c.looks
        .iter()
        .filter_map(|l| {
            let sol = Coin::sol_of(l)?;
            let k = c.kept(l)?;
            Some(
                json!({"look": look_words(&l.stage), "sol": round2(sol), "kept_pct": round1(k),
                        "state": viral::state_of(k)}),
            )
        })
        .collect()
}

/// Keeps `key`'s list short enough for the model's preview, and says how
/// many are listed of how many.
fn fit(body: &mut Value, key: &str, of: usize) {
    let fits = |b: &Value| {
        serde_json::to_string(b).map_or(0, |s| s.chars().count()) <= super::engine::PREVIEW - 80
    };
    while !fits(body) {
        match body[key].as_array_mut() {
            Some(a) if a.len() > 1 => {
                a.pop();
            }
            _ => break,
        }
    }
    let n = body[key].as_array().map_or(0, Vec::len);
    if n < of {
        body["listed"] = json!(format!("{n} of {of}"));
    }
}

/// The pool's SOL minute by minute up to when it died, where its reserves
/// were read (a hot pool), for the sharper fall `viral::pattern` tells.
async fn sol_minutes(cx: &Ctx<'_>, c: &Coin) -> Result<Vec<(DateTime<Utc>, f64, f64, f64)>, Miss> {
    match c.first_dead() {
        Some((t, _)) => mb_store::community_viral::pool_sol_minutes(
            &cx.svc.store.pg,
            &c.g.pool,
            c.g.graduated_at,
            t,
        )
        .await
        .map_err(tools::internal),
        None => Ok(vec![]),
    }
}

fn anchoring(cx: &Ctx<'_>) -> AnchorStatus {
    cx.svc.status.read().unwrap().anchor.clone()
}

async fn every_min(cx: &Ctx<'_>) -> i64 {
    crate::settings::load(&cx.svc.store.pg)
        .await
        .map(|s| s.i64("anchor.every_min"))
        .unwrap_or(10)
}

/// Runs the lookup.
pub async fn lookup(cx: &mut Ctx<'_>, input: &Value) -> Result<Out, Miss> {
    match input["mint"]
        .as_str()
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        Some(asked) => {
            let asked = asked.to_string();
            coin(cx, &asked).await
        }
        None => calls(cx, input).await,
    }
}

/// One coin's receipts.
async fn coin(cx: &mut Ctx<'_>, asked: &str) -> Result<Out, Miss> {
    let pg = &cx.svc.store.pg;
    if !crate::community::is_address(asked) {
        return Err("That isn't a Solana address; use find_coin with the symbol first.".into());
    }
    if cx.own(asked) {
        return Err(crate::community::facts::own().into());
    }
    if let Some(t) = super::majors::find(asked) {
        return Err(Miss::from(format!(
            "That's {}, one of the major tokens: it didn't graduate from pump.fun, so the brain has no flags on it.",
            t.symbol
        )));
    }
    let g = match store::graduate_of_pool(pg, asked)
        .await
        .map_err(tools::internal)?
    {
        Some(g) => Some(g),
        None => mb_store::community_viral::graduate_of_mint(pg, asked)
            .await
            .map_err(tools::internal)?,
    };
    let Some(g) = g else {
        return Err(Miss::empty(
            "The brain didn't see that coin graduate from pump.fun to PumpSwap, so it has no flags on it: it flags graduates only (its check 15 minutes after graduating, and its takes).",
        ));
    };
    if cx.own(&g.mint) || cx.own(&g.pool) {
        return Err(crate::community::facts::own().into());
    }
    let pool = g.pool.clone();
    let Some(c) = viral::with_records(cx, vec![g]).await?.into_iter().next() else {
        return Err(crate::community::facts::own().into());
    };
    let a = anchoring(cx);
    let on = a.state != "off";
    let flags = store::flags_of(pg, std::slice::from_ref(&pool), &a.network, MAX_FLAGS)
        .await
        .map_err(tools::internal)?;
    let now = cx.now;
    let first = flags.first();
    let dead_at = first.and_then(|f| died_after(&c, f.at)).map(|d| d.0);
    let minutes = sol_minutes(cx, &c).await?;
    let mut body = json!({
        "coin": c.name(), "mint": viral::short(&c.g.mint), "pool": viral::short(&c.g.pool),
        "graduated_at": c.g.graduated_at.timestamp_millis(),
        "sol_at_graduation": round2(c.g.sol_start),
        "anchoring": anchoring_words(&a, every_min(cx).await),
        "flags": flags.iter().map(|f| flag_json(f, &c, on, dead_at, now)).collect::<Vec<_>>(),
        "definitions": viral::DEFINITIONS,
        "proof_page": "Each flag's proof page is linked under the answer: it shows what was recorded and, once sealed, checks it against Solana in the browser.",
    });
    match first {
        Some(f) => {
            body["since_the_first_flag"] = json!({
                "outcome": outcome_line(&c, f.at, now),
                "pattern": viral::pattern(&c, viral::fall(&c, &minutes)),
                "looks": looks_json(&c),
                "died_at": dead_at.map(|t| t.timestamp_millis()),
                "minutes_from_first_flag_to_dead": dead_at.map(|t| (t - f.at).num_minutes().max(1)),
                "emptied_within_an_hour": c.emptied_within_hour().is_some(),
            });
        }
        None => {
            body["note"] = json!(if now < c.g.graduated_at + Duration::minutes(15) {
                "The brain checks a graduate 15 minutes after it graduates; this one isn't that old yet, so there are no flags on it."
            } else {
                "The brain recorded no flags on this coin (no check and no take was stored for it)."
            });
        }
    }
    tools::humanize(&mut body, now);
    fit(&mut body, "flags", flags.len());
    Ok(Out {
        outcome: if flags.is_empty() {
            tools::EMPTY
        } else {
            tools::FOUND
        },
        body,
        kind: "receipts",
        reference: first.map(|f| f.flag.record().to_string()),
        label: format!("{}'s receipts", c.name()),
        series: Some(json!({"kind": "receipts", "links": [links(&c, first)]})),
        coins: vec![pool],
    })
}

/// The recent calls: graduates the check failed whose pool then died.
async fn calls(cx: &mut Ctx<'_>, input: &Value) -> Result<Out, Miss> {
    let w = viral::window(input, cx.now, viral::MAX_HOURS)?;
    let limit = input["limit"]
        .as_u64()
        .unwrap_or(MAX_CALLS as u64)
        .clamp(1, MAX_CALLS as u64) as usize;
    let all = viral::coins(cx, w.from, w.to).await?;
    let now = cx.now;
    let checked: Vec<&Coin> = all.iter().filter(|c| c.screen.is_some()).collect();
    let (failed, passed): (Vec<&Coin>, Vec<&Coin>) =
        checked.iter().partition(|c| c.passed() == Some(false));
    let check_at = |c: &Coin| c.screen.as_ref().map(|s| s.at).unwrap_or(c.g.graduated_at);
    let mut hits: Vec<&Coin> = failed
        .iter()
        .copied()
        .filter(|c| died_after(c, check_at(c)).is_some())
        .collect();
    let dead_before = failed
        .iter()
        .filter(|c| c.first_dead().is_some() && died_after(c, check_at(c)).is_none())
        .count();
    let passed_dead = passed.iter().filter(|c| c.first_dead().is_some()).count();
    // The most SOL lost from its peak first.
    hits.sort_by(|a, b| {
        let lost = |c: &Coin| c.peak().0 - c.first_dead().map_or(c.peak().0, |d| d.1);
        lost(b).total_cmp(&lost(a)).then(a.g.pool.cmp(&b.g.pool))
    });
    let n = hits.len();
    let shown: Vec<&Coin> = hits.into_iter().take(limit).collect();
    let pools: Vec<String> = shown.iter().map(|c| c.g.pool.clone()).collect();
    let a = anchoring(cx);
    let on = a.state != "off";
    let flags = if pools.is_empty() {
        vec![]
    } else {
        store::flags_of(&cx.svc.store.pg, &pools, &a.network, MAX_FLAGS)
            .await
            .map_err(tools::internal)?
    };
    let mut rows = vec![];
    let mut link_rows = vec![];
    for c in &shown {
        // The call is the coin's first check.
        let check = flags
            .iter()
            .find(|f| f.pool == c.g.pool && matches!(f.flag, Flag::Screen(_)));
        let at = check.map(|f| f.at).unwrap_or_else(|| check_at(c));
        let died = died_after(c, at);
        let minutes = sol_minutes(cx, c).await?;
        let mut row = json!({
            "coin": c.name(), "mint": viral::short(&c.g.mint),
            "graduated_at": c.g.graduated_at.timestamp_millis(),
            "sol_at_graduation": round2(c.g.sol_start),
            "failed": c.failed().into_iter().map(|(_, w)| w).collect::<Vec<_>>(),
            "outcome": outcome_line(c, at, now),
            "pattern": viral::pattern(c, viral::fall(c, &minutes)),
            "minutes_from_check_to_dead": died.map(|d| (d.0 - at).num_minutes().max(1)),
        });
        match check {
            Some(f) => {
                let fj = flag_json(f, c, on, died.map(|d| d.0), now);
                for k in [
                    "record",
                    "receipt",
                    "sealed",
                    "seal",
                    "sealed_before_it_died",
                ] {
                    if !fj[k].is_null() {
                        row[k] = fj[k].clone();
                    }
                }
            }
            None => row["receipt"] = json!(format!("recorded at {}", clock(at, now))),
        }
        rows.push(row);
        link_rows.push(links(c, check));
    }
    let mut body = json!({
        "window": w.words, "graduates": all.len(), "checked": checked.len(),
        "call": CALL,
        "failed_check": {"n": failed.len(), "then_dead": n, "dead_before_the_check": dead_before,
                         "not_dead": failed.len() - n - dead_before},
        "passed_check": {"n": passed.len(), "then_dead": passed_dead, "not_dead": passed.len() - passed_dead},
        "calls": rows,
        "order": "the most SOL lost from its peak first",
        "anchoring": anchoring_words(&a, every_min(cx).await),
        "definitions": viral::DEFINITIONS,
        "note": "Report the counts beside the calls: how many coins the check failed that didn't die, and how many it passed that died.",
    });
    tools::humanize(&mut body, now);
    fit(&mut body, "calls", n);
    Ok(Out {
        outcome: if all.is_empty() {
            tools::EMPTY
        } else {
            tools::FOUND
        },
        body,
        kind: "receipts",
        reference: None,
        label: format!("The brain's calls, {}", w.words),
        series: (!link_rows.is_empty()).then(|| json!({"kind": "receipts", "links": link_rows})),
        coins: vec![],
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::TimeZone;

    fn at(d: u32, h: u32, m: u32) -> DateTime<Utc> {
        Utc.with_ymd_and_hms(2026, 12, d, h, m, 0).unwrap()
    }

    fn seal(state: &str, network: &str) -> Seal {
        Seal {
            batch: 7,
            state: state.into(),
            network: network.into(),
            signature: (state == "landed").then(|| "5sig".into()),
            sent: state == "landed",
            slot: (state == "landed").then_some(391_234_567),
            block_time: (state == "landed").then(|| at(19, 2, 40)),
            landed_at: None,
        }
    }

    #[test]
    fn a_receipt_says_not_yet_sealed_until_its_batch_lands() {
        let now = at(19, 14, 0);
        let t = at(19, 2, 32);
        // Anchoring off on this site: the spec's words exactly.
        assert_eq!(
            receipt(t, None, false, now),
            "recorded at 02:32 UTC; not yet sealed on Solana"
        );
        assert_eq!(
            receipt(t, None, true, now),
            "recorded at 02:32 UTC; not yet sealed on Solana: the next anchoring run commits it"
        );
        assert_eq!(
            receipt(t, Some(&seal("pending", "mainnet")), true, now),
            "recorded at 02:32 UTC; not yet sealed on Solana: its batch is on its way"
        );
        assert_eq!(
            receipt(t, Some(&seal("failed", "mainnet")), true, now),
            "recorded at 02:32 UTC; not sealed on Solana: its batch was given up"
        );
        assert_eq!(
            receipt(t, Some(&seal("landed", "mainnet")), true, now),
            "recorded at 02:32 UTC; sealed on Solana at 02:40 UTC (slot 391,234,567)"
        );
        assert_eq!(
            receipt(t, Some(&seal("landed", "devnet")), true, now),
            "recorded at 02:32 UTC; sealed on Solana devnet at 02:40 UTC (slot 391,234,567)"
        );
        // Another day says which.
        assert_eq!(
            receipt(t, None, false, at(20, 1, 0)),
            "recorded at 02:32 UTC on Dec 19; not yet sealed on Solana"
        );
        assert_eq!(seal_state(Some(&seal("pending", "mainnet"))), "sealing");
        assert_eq!(seal_state(None), "not_sealed");
    }

    #[test]
    fn a_seal_counts_before_the_death_only_when_it_landed_first() {
        let s = seal("landed", "mainnet");
        assert_eq!(sealed_before(Some(&s), Some(at(19, 3, 17))), Some(true));
        assert_eq!(sealed_before(Some(&s), Some(at(19, 2, 35))), Some(false));
        assert_eq!(sealed_before(Some(&s), None), None);
        assert_eq!(
            sealed_before(Some(&seal("pending", "mainnet")), Some(at(19, 3, 0))),
            None
        );
        assert_eq!(sealed_before(None, Some(at(19, 3, 0))), None);
    }

    #[test]
    fn only_community_records_are_proof_links() {
        assert_eq!(
            proof_record("community:screen.0012").as_deref(),
            Some("community:screen.12")
        );
        assert_eq!(proof_record("memo:12"), None);
        assert_eq!(proof_record("community:screen.x"), None);
        assert_eq!(proof_record("javascript:alert(1)"), None);
    }

    #[test]
    fn anchoring_says_when_it_is_off() {
        let off = AnchorStatus::default();
        assert!(anchoring_words(&off, 10).starts_with("Anchoring is off on this site"));
        let on = AnchorStatus {
            state: "waiting".into(),
            ..AnchorStatus::default()
        };
        assert!(anchoring_words(&on, 10).contains("every 10 minutes"));
    }
}

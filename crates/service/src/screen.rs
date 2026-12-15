//! Screening: a deterministic verdict on each discovered pool before any
//! agent spends attention on it. The rules are expressions in the policy
//! language over named facts; each fact carries the evidence it came from.
//! A screen result names the config hash that produced it, so a changed rule
//! is visible in every result after it.

use std::collections::BTreeMap;

use chrono::{DateTime, Utc};
use mb_models::expr;
use mb_store::mind::ScreenInputs;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

/// The facts a screen can read, in the order rules see them.
pub const FACTS: &[&str] = &[
    "mint_authority",
    "freeze_authority",
    "honeypot",
    "gt_score",
    "top10_ex_pool_pct",
    "reserve_usd",
    "pool_age_h",
    "pumpswap",
    "lp_outstanding",
    "canonical",
    "lp_locked_pct",
    "sell_blocked",
];

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Rule {
    pub name: String,
    /// Holds for a pool that passes (rules language over [`FACTS`]).
    pub expr: String,
    /// What a failure means, in plain words.
    pub fail: String,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Config {
    pub rules: Vec<Rule>,
}

fn rule(name: &str, expr: &str, fail: &str) -> Rule {
    Rule {
        name: name.into(),
        expr: expr.into(),
        fail: fail.into(),
    }
}

impl Default for Config {
    /// The starting screen (2026-12-03). Thresholds are first guesses from
    /// the tokens recorded so far; consolidation reports which screened-out
    /// and passed tokens later rugged, so they can be tuned on evidence.
    fn default() -> Self {
        Config {
            rules: vec![
                rule(
                    "authorities",
                    "mint_authority == 0 and freeze_authority == 0",
                    "the mint or freeze authority is live (or unknown)",
                ),
                // CoinGecko has reported no honeypot verdict for any token so
                // far, so a missing verdict passes; a positive one fails.
                rule(
                    "honeypot",
                    "coalesce(honeypot, 0) == 0",
                    "flagged as a honeypot",
                ),
                rule(
                    "holders",
                    "top10_ex_pool_pct <= 50",
                    "the top 10 holders (not counting the pool) hold over 50% (or unknown)",
                ),
                rule(
                    "gt_score",
                    "missing(gt_score) or gt_score >= 20",
                    "GeckoTerminal's trust score is below 20",
                ),
                rule(
                    "liquidity",
                    "reserve_usd >= 20000",
                    "less than $20k in the pool (or unknown)",
                ),
                rule(
                    "age",
                    "pool_age_h >= 0.25",
                    "younger than 15 minutes (or unknown)",
                ),
                // Pools that graduated from pump.fun have every LP token
                // burned (LP mint supply 0). LP tokens that exist can be
                // redeemed to pull the liquidity: the Blindsight rug.
                rule(
                    "lp_burned",
                    "pumpswap == 0 or lp_outstanding == 0",
                    "LP tokens exist, so whoever holds them can withdraw the liquidity (or unknown)",
                ),
                rule(
                    "canonical",
                    "canonical == 1",
                    "neither the token's deepest nor its most traded pool",
                ),
                // Where CoinGecko reports how much of a pool's liquidity is
                // locked or burned (any venue), most of it must be: liquidity
                // its owners can withdraw at will is how a rug empties a pool.
                rule(
                    "lp_locked",
                    "missing(lp_locked_pct) or lp_locked_pct >= 90",
                    "CoinGecko reports under 90% of the liquidity locked or burned",
                ),
                // A token can be bought and then not sold: Token-2022 mints
                // can carry a transfer hook, be non-transferable, freeze new
                // accounts, have a permanent delegate, be paused, or charge
                // a transfer fee over 10%. Unknown (no RPC) passes.
                rule(
                    "sellable",
                    "coalesce(sell_blocked, 0) == 0",
                    "the token's mint can block or skim a sale (Token-2022 extension)",
                ),
            ],
        }
    }
}

impl Config {
    /// Content hash of the rules (hex, 16 chars).
    pub fn hash(&self) -> String {
        let bytes = serde_json::to_vec(self).unwrap_or_default();
        blake3::hash(&bytes).to_hex()[..16].to_string()
    }

    /// Compiles every rule; the first error names its rule.
    pub fn compile(&self) -> anyhow::Result<Vec<expr::Program>> {
        let resolve = |n: &str| FACTS.iter().position(|f| *f == n);
        self.rules
            .iter()
            .map(|r| {
                expr::compile(&r.expr, &resolve)
                    .map_err(|e| anyhow::anyhow!("rule {}: {}", r.name, e.render(&r.expr)))
            })
            .collect()
    }
}

/// One fact: its value (NaN when unknown) and the evidence behind it.
#[derive(Clone, Debug, Serialize)]
pub struct Fact {
    #[serde(serialize_with = "nan_as_null")]
    pub value: f64,
    pub evidence: Vec<Value>,
    pub note: String,
    /// Why this brain couldn't learn the fact, when the cause is on this
    /// side (a key isn't set) rather than the pool's. A rule that fails on
    /// it says this instead of blaming the pool.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub missing: Option<String>,
}

fn nan_as_null<S: serde::Serializer>(v: &f64, s: S) -> Result<S::Ok, S::Error> {
    if v.is_finite() {
        s.serialize_f64(*v)
    } else {
        s.serialize_none()
    }
}

pub type Facts = BTreeMap<String, Fact>;

fn ev(hash: &Option<Vec<u8>>) -> Vec<Value> {
    hash.as_ref()
        .filter(|h| h.len() == 32)
        .map(|h| {
            let mut a = [0u8; 32];
            a.copy_from_slice(h);
            vec![json!({ "hash": mb_contracts::hex32::encode(&a) })]
        })
        .unwrap_or_default()
}

fn b(x: Option<bool>) -> f64 {
    x.map(|v| v as u8 as f64).unwrap_or(f64::NAN)
}

/// Facts the screen gets without spending credits or RPC calls (from the
/// discovery response and the pools table).
pub const CHEAP: &[&str] = &[
    "reserve_usd",
    "pool_age_h",
    "pumpswap",
    "canonical",
    "lp_locked_pct",
];

/// The rules that read only [`CHEAP`] facts and fail on these facts. A pool
/// failing one of them is refused before anything is spent on it.
pub fn cheap_failures(cfg: &Config, f: &Facts) -> anyhow::Result<Vec<String>> {
    let (_, verdicts) = evaluate(cfg, f)?;
    Ok(verdicts
        .into_iter()
        .filter(|v| !v.pass && v.read.keys().all(|k| CHEAP.contains(&k.as_str())))
        .map(|v| v.rule)
        .collect())
}

/// Facts read from Solana: the LP check (PumpSwap pools) and the mint check.
pub const SOLANA_FACTS: &[&str] = &["lp_outstanding", "sell_blocked"];

/// For a brain without a Solana RPC: the Solana facts its checks would
/// have filled are marked as needing one, so the screen says the pool
/// wasn't checked rather than that it failed.
pub fn without_solana(f: &mut Facts) {
    let pumpswap = f.get("pumpswap").is_some_and(|x| x.value == 1.0);
    for k in SOLANA_FACTS {
        if *k == "lp_outstanding" && !pumpswap {
            continue; // only PumpSwap pools get the LP check
        }
        if let Some(x) = f.get_mut(*k)
            && x.value.is_nan()
        {
            x.note = format!("not checked: {}", crate::status::NEEDS_SOLANA);
            x.missing = Some(crate::status::NEEDS_SOLANA.into());
        }
    }
}

/// The LP check's result for a PumpSwap pool: the LP mint's supply (raw
/// units) read from Solana, and the responses it came from.
#[derive(Clone, Debug)]
pub struct LpCheck {
    pub outstanding: f64,
    pub evidence: Vec<Value>,
}

/// The token's mint, read on chain: the extensions that can stop a holder
/// from selling (empty: none).
#[derive(Clone, Debug)]
pub struct SellCheck {
    pub blockers: Vec<String>,
    pub evidence: Vec<Value>,
}

/// The Token-2022 program; mints owned by the original Token program have
/// no extensions and can always be sold.
pub const TOKEN_2022: &str = "TokenzQdBNbLqP5VEhdkAS6EPFLC1PHnBqCXEpPxuEb";

/// What in a mint account (getAccountInfo, jsonParsed `value`) can stop a
/// holder selling: a transfer hook, non-transferable, frozen new accounts,
/// a permanent delegate, paused, or a transfer fee over 10%. None if the
/// account doesn't parse as a mint.
pub fn sell_blockers(value: &Value) -> Option<Vec<String>> {
    let owner = value["owner"].as_str()?;
    let info = &value["data"]["parsed"]["info"];
    if !info.is_object() {
        return None;
    }
    if owner != TOKEN_2022 {
        return Some(vec![]);
    }
    let mut out = vec![];
    for x in info["extensions"].as_array().into_iter().flatten() {
        let st = &x["state"];
        let set = |k: &str| st[k].as_str().is_some_and(|v| !v.is_empty());
        let blocked = match x["extension"].as_str().unwrap_or("") {
            "transferHook" => set("programId"),
            "nonTransferable" => true,
            "defaultAccountState" => st["accountState"] == "frozen",
            "permanentDelegate" => set("delegate"),
            "pausableConfig" => st["paused"] == true,
            "transferFeeConfig" => ["newerTransferFee", "olderTransferFee"]
                .iter()
                .any(|k| st[*k]["transferFeeBasisPoints"].as_u64().unwrap_or(0) > 1000),
            _ => false,
        };
        if blocked {
            out.push(x["extension"].as_str().unwrap_or("?").to_string());
        }
    }
    Some(out)
}

/// Builds the facts for `pool` from what the store knows and the LP check.
pub fn facts(
    pool: &str,
    i: &ScreenInputs,
    lp: Option<&LpCheck>,
    sell: Option<&SellCheck>,
    now: DateTime<Utc>,
) -> Facts {
    let mut f = Facts::new();
    let mut put = |k: &str, value: f64, evidence: Vec<Value>, note: String| {
        f.insert(
            k.to_string(),
            Fact {
                value,
                evidence,
                note,
                missing: None,
            },
        );
    };
    match &i.info {
        Some(t) => {
            let e = ev(&t.evidence);
            let at = t.event_time.to_rfc3339();
            put(
                "mint_authority",
                b(t.mint_authority),
                e.clone(),
                format!("CoinGecko token info, {at}"),
            );
            put(
                "freeze_authority",
                b(t.freeze_authority),
                e.clone(),
                format!("CoinGecko token info, {at}"),
            );
            put(
                "honeypot",
                b(t.honeypot),
                e.clone(),
                format!("CoinGecko token info, {at}"),
            );
            put(
                "gt_score",
                t.gt_score.unwrap_or(f64::NAN),
                e,
                format!("GeckoTerminal trust score, {at}"),
            );
        }
        None => {
            for k in ["mint_authority", "freeze_authority", "honeypot", "gt_score"] {
                put(k, f64::NAN, vec![], "no token info yet".into());
            }
        }
    }
    match &i.holders {
        Some((top, e, at)) => {
            let v = top10_ex_pool(top, pool);
            put(
                "top10_ex_pool_pct",
                v,
                ev(e),
                format!(
                    "sum of the 10 largest holders' shares, pool and LP accounts left out, {}",
                    at.to_rfc3339()
                ),
            );
        }
        None => put(
            "top10_ex_pool_pct",
            f64::NAN,
            vec![],
            "no holder list yet".into(),
        ),
    }
    let found: Vec<Value> = i.found_evidence.as_array().cloned().unwrap_or_default();
    match (&i.reserve_usd, i.pool_reserve_usd) {
        (Some((r, e, at)), _) => put(
            "reserve_usd",
            *r,
            ev(e),
            format!("CoinGecko pool stats, {}", at.to_rfc3339()),
        ),
        (None, Some(r)) => put(
            "reserve_usd",
            r,
            found.clone(),
            "CoinGecko discovery response that found the pool".into(),
        ),
        (None, None) => put("reserve_usd", f64::NAN, vec![], "no pool stats yet".into()),
    }
    match i.created_at {
        Some(c) => put(
            "pool_age_h",
            (now - c).num_seconds() as f64 / 3600.0,
            found.clone(),
            format!("created {} (CoinGecko pool data)", c.to_rfc3339()),
        ),
        None => put(
            "pool_age_h",
            f64::NAN,
            vec![],
            "creation time unknown".into(),
        ),
    }
    let pumpswap = i.dex.as_deref() == Some("pumpswap");
    put(
        "pumpswap",
        pumpswap as u8 as f64,
        vec![],
        format!("dex: {}", i.dex.as_deref().unwrap_or("unknown")),
    );
    match lp {
        Some(l) => put(
            "lp_outstanding",
            l.outstanding,
            l.evidence.clone(),
            "the pool's LP mint supply in raw units (Solana getTokenSupply)".into(),
        ),
        None => put(
            "lp_outstanding",
            f64::NAN,
            vec![],
            if pumpswap {
                "LP check not available".into()
            } else {
                "only checked for PumpSwap pools".into()
            },
        ),
    }
    match sell {
        Some(c) => put(
            "sell_blocked",
            if c.blockers.is_empty() { 0.0 } else { 1.0 },
            c.evidence.clone(),
            if c.blockers.is_empty() {
                "the mint has nothing that can block a sale".into()
            } else {
                format!("the mint has {}", c.blockers.join(", "))
            },
        ),
        None => put("sell_blocked", f64::NAN, vec![], "mint not checked".into()),
    }
    let mine = i
        .siblings
        .iter()
        .find(|s| s.0 == pool)
        .and_then(|s| s.1)
        .or(i.reserve_usd.as_ref().map(|r| r.0));
    let best = |v: &[(String, Option<f64>)]| {
        v.iter()
            .filter_map(|s| s.1.map(|r| (r, s.0.clone())))
            .max_by(|a, b| a.0.total_cmp(&b.0).then_with(|| b.1.cmp(&a.1)))
    };
    let deepest = best(&i.siblings);
    let busiest = best(&i.sibling_volumes);
    let canonical = match (mine, &deepest) {
        (_, Some((_, d))) if d == pool => 1.0,
        _ if busiest.as_ref().is_some_and(|b| b.1 == pool) => 1.0,
        (Some(_), Some(_)) => 0.0,
        (Some(_), None) => 1.0,
        _ => f64::NAN,
    };
    put(
        "canonical",
        canonical,
        vec![],
        format!(
            "of the token's {} known pools, deepest: {}; most traded (24 h): {}",
            i.siblings.len().max(1),
            deepest.as_ref().map(|d| d.1.as_str()).unwrap_or(pool),
            busiest.as_ref().map(|d| d.1.as_str()).unwrap_or("unknown")
        ),
    );
    match &i.locked_pct {
        Some((v, e, at)) => put(
            "lp_locked_pct",
            *v,
            ev(e),
            format!(
                "share of the liquidity locked or burned (CoinGecko pool data), {}",
                at.to_rfc3339()
            ),
        ),
        None => put(
            "lp_locked_pct",
            f64::NAN,
            vec![],
            "CoinGecko hasn't reported locked liquidity for this pool".into(),
        ),
    }
    f
}

/// Sum of the ten largest holders' shares, leaving out the pool itself and
/// accounts the provider labels as LP.
pub fn top10_ex_pool(top: &Value, pool: &str) -> f64 {
    let Some(arr) = top.as_array() else {
        return f64::NAN;
    };
    let mut n = 0;
    let mut sum = 0.0;
    for h in arr {
        let label = h["label"].as_str().unwrap_or("").to_ascii_lowercase();
        let addr = h["address"].as_str().unwrap_or("");
        if addr == pool
            || label
                .split(|c: char| !c.is_alphanumeric())
                .any(|w| w == "lp")
        {
            continue;
        }
        let Some(p) = h["pct"].as_f64() else {
            return f64::NAN;
        };
        sum += p;
        n += 1;
        if n == 10 {
            break;
        }
    }
    if arr.is_empty() { f64::NAN } else { sum }
}

/// One rule's verdict.
#[derive(Clone, Debug, Serialize)]
pub struct Verdict {
    pub rule: String,
    pub pass: bool,
    pub expr: String,
    /// Why, when it failed.
    pub reason: Option<String>,
    /// The facts it read and their values.
    pub read: BTreeMap<String, Option<f64>>,
}

/// Whether `p` could hold if the inputs at `offsets` (facts this brain
/// couldn't learn) had some value, the others as they are. Each is tried
/// as unknown, 0, ±1, very large and very small, and at each number the
/// rule uses and just either side of it, in every combination. Too many
/// combinations to try counts as "could" (the rule isn't blamed on facts
/// that weren't learned).
fn could_pass_with(p: &expr::Program, x: &[f64], offsets: &[usize]) -> bool {
    let mut vals = vec![f64::NAN, 0.0, 1.0, -1.0, 1e15, -1e15];
    for c in p.constants() {
        let d = (c.abs() * 1e-6).max(1e-9);
        vals.extend([c, c - d, c + d]);
    }
    vals.sort_by(|a, b| a.total_cmp(b));
    vals.dedup_by(|a, b| a.to_bits() == b.to_bits());
    let n = vals.len();
    if n.checked_pow(offsets.len() as u32)
        .is_none_or(|k| k > 100_000)
    {
        return true;
    }
    let mut x = x.to_vec();
    let mut pick = vec![0usize; offsets.len()];
    loop {
        for (j, o) in offsets.iter().enumerate() {
            if let Some(slot) = x.get_mut(*o) {
                *slot = vals[pick[j]];
            }
        }
        let v = p.eval(&x);
        if v != 0.0 && !v.is_nan() {
            return true;
        }
        // The next combination (an odometer over `pick`).
        let mut j = 0;
        loop {
            if j == pick.len() {
                return false;
            }
            pick[j] += 1;
            if pick[j] < n {
                break;
            }
            pick[j] = 0;
            j += 1;
        }
    }
}

/// Runs every rule over the facts. A pool passes when every rule holds;
/// unknown facts are NaN, so a rule that needs them fails.
pub fn evaluate(cfg: &Config, f: &Facts) -> anyhow::Result<(bool, Vec<Verdict>)> {
    let progs = cfg.compile()?;
    let x: Vec<f64> = FACTS
        .iter()
        .map(|k| f.get(*k).map(|v| v.value).unwrap_or(f64::NAN))
        .collect();
    let mut all = true;
    let mut out = vec![];
    for (r, p) in cfg.rules.iter().zip(&progs) {
        let v = p.eval(&x);
        let pass = v != 0.0 && !v.is_nan();
        all &= pass;
        out.push(Verdict {
            rule: r.name.clone(),
            pass,
            expr: r.expr.clone(),
            reason: (!pass).then(|| {
                // A fact this brain couldn't learn: say why, not that the
                // pool failed, but only when the outcome hangs on it (the
                // rule could pass with it); a rule that fails on the facts
                // that were learned keeps its own reason.
                let missing: Vec<(usize, &str)> = p
                    .names()
                    .iter()
                    .zip(p.offsets())
                    .filter_map(|(n, o)| {
                        f.get(n).and_then(|x| x.missing.as_deref()).map(|w| (*o, w))
                    })
                    .collect();
                let offsets: Vec<usize> = missing.iter().map(|m| m.0).collect();
                match missing.first() {
                    Some((_, why)) if could_pass_with(p, &x, &offsets) => {
                        format!("not checked: {why}")
                    }
                    _ => r.fail.clone(),
                }
            }),
            read: p
                .names()
                .iter()
                .map(|n| {
                    let v = f.get(n).map(|v| v.value).filter(|v| v.is_finite());
                    (n.clone(), v)
                })
                .collect(),
        });
    }
    Ok((all, out))
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::TimeZone;
    use mb_store::mind::TokenInfoRow;

    const POOL: &str = "Poo1111111111111111111111111111111111111111";

    fn now() -> DateTime<Utc> {
        Utc.with_ymd_and_hms(2026, 12, 3, 12, 0, 0).unwrap()
    }

    /// A pool that passes every rule.
    fn good() -> (ScreenInputs, LpCheck) {
        let i = ScreenInputs {
            dex: Some("pumpswap".into()),
            base_mint: Some("Tok".into()),
            quote_mint: Some("So11111111111111111111111111111111111111112".into()),
            created_at: Some(now() - chrono::Duration::hours(3)),
            reserve_usd: Some((80_000.0, Some(vec![7; 32]), now())),
            info: Some(TokenInfoRow {
                gt_score: Some(45.0),
                top10_pct: Some(90.0),
                mint_authority: Some(false),
                freeze_authority: Some(false),
                honeypot: None,
                evidence: Some(vec![1; 32]),
                event_time: now(),
            }),
            holders: Some((
                json!([
                    {"address": POOL, "label": "LP", "pct": 60.0},
                    {"address": "a", "pct": 4.0},
                    {"address": "b", "pct": 3.0},
                ]),
                Some(vec![2; 32]),
                now(),
            )),
            siblings: vec![(POOL.into(), Some(80_000.0)), ("other".into(), Some(500.0))],
            ..Default::default()
        };
        let lp = LpCheck {
            outstanding: 0.0,
            evidence: vec![json!({"hash": "ab"})],
        };
        (i, lp)
    }

    fn run(i: &ScreenInputs, lp: Option<&LpCheck>) -> (bool, Vec<Verdict>) {
        evaluate(&Config::default(), &facts(POOL, i, lp, None, now())).unwrap()
    }

    fn failed(v: &[Verdict]) -> Vec<&str> {
        v.iter()
            .filter(|v| !v.pass)
            .map(|v| v.rule.as_str())
            .collect()
    }

    #[test]
    fn a_clean_pool_passes_every_rule() {
        let (i, lp) = good();
        let (pass, v) = run(&i, Some(&lp));
        assert!(pass, "{:?}", failed(&v));
        assert_eq!(v.len(), Config::default().rules.len());
    }

    #[test]
    fn each_rule_fails_on_its_own_bad_fact() {
        type Spoil = fn(&mut ScreenInputs, &mut Option<LpCheck>);
        let cases: Vec<(&str, Spoil)> = vec![
            ("authorities", |i, _| {
                i.info.as_mut().unwrap().mint_authority = Some(true)
            }),
            ("authorities", |i, _| {
                i.info.as_mut().unwrap().freeze_authority = None
            }),
            ("honeypot", |i, _| {
                i.info.as_mut().unwrap().honeypot = Some(true)
            }),
            (
                "holders",
                |i, _| {
                    i.holders.as_mut().unwrap().0 =
                        json!([{"address": "w", "pct": 70.0}, {"address": POOL, "pct": 10.0}])
                },
            ),
            ("holders", |i, _| i.holders = None),
            ("gt_score", |i, _| {
                i.info.as_mut().unwrap().gt_score = Some(5.0)
            }),
            ("liquidity", |i, _| {
                i.reserve_usd.as_mut().unwrap().0 = 5_000.0;
                i.siblings[0].1 = Some(5_000.0);
                i.siblings[1].1 = Some(100.0);
            }),
            ("age", |i, _| {
                i.created_at = Some(now() - chrono::Duration::minutes(5))
            }),
            ("lp_burned", |_, lp| lp.as_mut().unwrap().outstanding = 1.0),
            ("lp_burned", |_, lp| *lp = None),
            ("canonical", |i, _| i.siblings[1].1 = Some(1_000_000.0)),
            ("lp_locked", |i, _| {
                i.locked_pct = Some((40.0, Some(vec![3; 32]), now()))
            }),
        ];
        for (want, spoil) in cases {
            let (mut i, lp) = good();
            let mut lp = Some(lp);
            spoil(&mut i, &mut lp);
            let (pass, v) = run(&i, lp.as_ref());
            assert!(!pass, "{want} should fail");
            assert_eq!(failed(&v), vec![want], "spoiling {want}");
            let bad = v.iter().find(|v| v.rule == want).unwrap();
            assert!(bad.reason.is_some());
        }
    }

    /// A token's chosen pool is its deepest or its most traded one.
    #[test]
    fn the_most_traded_pool_is_canonical_too() {
        let (mut i, lp) = good();
        i.siblings[1].1 = Some(1_000_000.0);
        i.sibling_volumes = vec![(POOL.into(), Some(900_000.0)), ("other".into(), Some(5.0))];
        let (pass, v) = run(&i, Some(&lp));
        assert!(pass, "{:?}", failed(&v));
        // Neither deepest nor busiest: not canonical.
        i.sibling_volumes[1].1 = Some(2_000_000.0);
        let (pass, v) = run(&i, Some(&lp));
        assert!(!pass);
        assert_eq!(failed(&v), vec!["canonical"]);
    }

    /// Locked liquidity counts only where CoinGecko reports it, and a
    /// low share fails before anything is spent.
    #[test]
    fn reported_locked_liquidity_is_screened_cheaply() {
        let (mut i, lp) = good();
        i.locked_pct = Some((100.0, Some(vec![3; 32]), now()));
        assert!(run(&i, Some(&lp)).0);
        i.locked_pct = Some((12.5, Some(vec![3; 32]), now()));
        let f = facts(POOL, &i, None, None, now());
        assert_eq!(f["lp_locked_pct"].evidence.len(), 1);
        assert_eq!(
            cheap_failures(&Config::default(), &f).unwrap(),
            vec!["lp_locked"]
        );
    }

    #[test]
    fn missing_gt_score_and_honeypot_pass_non_pumpswap_skips_lp() {
        let (mut i, _) = good();
        i.info.as_mut().unwrap().gt_score = None;
        i.info.as_mut().unwrap().honeypot = None;
        i.dex = Some("raydium".into());
        let (pass, v) = run(&i, None);
        assert!(pass, "{:?}", failed(&v));
    }

    /// Without a Solana RPC key the LP check can't run: the screen says so
    /// (in the rule's reason and the fact's note) instead of blaming the pool.
    #[test]
    fn without_solana_the_lp_rule_says_it_needs_a_solana_key() {
        let (i, _) = good();
        let mut f = facts(POOL, &i, None, None, now());
        // Before: the generic reason, which reads as the pool's fault.
        let (_, v) = evaluate(&Config::default(), &f).unwrap();
        let lp = v.iter().find(|x| x.rule == "lp_burned").unwrap();
        assert!(lp.reason.as_deref().unwrap().starts_with("LP tokens exist"));

        without_solana(&mut f);
        let (pass, v) = evaluate(&Config::default(), &f).unwrap();
        assert!(!pass, "an unchecked pool still doesn't pass");
        assert_eq!(failed(&v), vec!["lp_burned"]);
        let lp = v.iter().find(|x| x.rule == "lp_burned").unwrap();
        assert_eq!(
            lp.reason.as_deref(),
            Some("not checked: needs a Solana RPC key: set HELIUS_API_KEY")
        );
        assert!(f["lp_outstanding"].note.contains("HELIUS_API_KEY"));
        assert!(f["sell_blocked"].note.contains("HELIUS_API_KEY"));
        let json = serde_json::to_value(&f).unwrap();
        assert_eq!(
            json["lp_outstanding"]["missing"],
            "needs a Solana RPC key: set HELIUS_API_KEY"
        );
        // Facts that were learned keep no such mark.
        assert!(json["reserve_usd"].get("missing").is_none());

        // A non-PumpSwap pool gets no LP check either way: nothing to flag.
        let (mut i, _) = good();
        i.dex = Some("raydium".into());
        let mut f = facts(POOL, &i, None, None, now());
        without_solana(&mut f);
        assert!(f["lp_outstanding"].missing.is_none());
        assert!(evaluate(&Config::default(), &f).unwrap().0);
    }

    /// Review 20261208-114631 (F7): a rule that fails on a fact that was
    /// learned keeps its own reason, even though it also reads a fact
    /// this brain couldn't learn; one whose outcome hangs on the missing
    /// fact still says "not checked".
    #[test]
    fn a_rule_failing_on_learned_facts_is_not_blamed_on_missing_ones() {
        let (mut i, _) = good();
        i.reserve_usd = Some((10_000.0, Some(vec![7; 32]), now()));
        let mut f = facts(POOL, &i, None, None, now());
        without_solana(&mut f);
        assert!(f["lp_outstanding"].missing.is_some());
        let cfg = Config {
            rules: vec![
                rule(
                    "deep_and_burned",
                    "lp_outstanding == 0 and reserve_usd > 50000",
                    "LP tokens exist or under $50k in the pool",
                ),
                rule(
                    "burned_or_deep",
                    "lp_outstanding == 0 or reserve_usd > 50000",
                    "LP tokens exist and under $50k in the pool",
                ),
                rule("exact", "lp_outstanding == 42", "not 42"),
            ],
        };
        let (pass, v) = evaluate(&cfg, &f).unwrap();
        assert!(!pass);
        // $10k fails `reserve_usd > 50000` whatever the LP supply is.
        assert_eq!(
            v[0].reason.as_deref(),
            Some("LP tokens exist or under $50k in the pool")
        );
        // Here the LP supply decides: not checked.
        assert_eq!(
            v[1].reason.as_deref(),
            Some("not checked: needs a Solana RPC key: set HELIUS_API_KEY")
        );
        // The rule's own numbers are tried.
        assert!(v[2].reason.as_deref().unwrap().starts_with("not checked"));
    }

    /// The pool behind the production sim's −100% trade (Blindsight/SOL,
    /// 72cbfK…wc2hY). Checked on mainnet 2026-12-03: at slot 476948065
    /// (11:06:30 UTC) its creator ran a PumpSwap Withdraw, redeeming the
    /// 26,457,513,110,545 raw LP units it held, which emptied both vaults.
    /// With those LP tokens outstanding, the screen refuses the pool.
    #[test]
    fn the_blindsight_rug_fails_the_screen() {
        let (i, _) = good();
        let lp = LpCheck {
            outstanding: 26_457_513_110_545.0,
            evidence: vec![],
        };
        let (pass, v) = run(&i, Some(&lp));
        assert!(!pass);
        assert_eq!(failed(&v), vec!["lp_burned"]);
    }

    #[test]
    fn cheap_rules_refuse_before_any_spend() {
        let (mut i, _) = good();
        i.info = None;
        i.holders = None;
        let f = facts(POOL, &i, None, None, now());
        // Unknown token facts are not cheap failures: they are fetched next.
        assert!(cheap_failures(&Config::default(), &f).unwrap().is_empty());
        i.reserve_usd.as_mut().unwrap().0 = 900.0;
        i.siblings[0].1 = Some(900.0);
        i.siblings[1].1 = Some(10.0);
        let f = facts(POOL, &i, None, None, now());
        assert_eq!(
            cheap_failures(&Config::default(), &f).unwrap(),
            vec!["liquidity"]
        );
    }

    #[test]
    fn the_config_hash_follows_the_rules() {
        let a = Config::default();
        let mut b = a.clone();
        assert_eq!(a.hash(), b.hash());
        b.rules[4].expr = "reserve_usd >= 25000".into();
        assert_ne!(a.hash(), b.hash());
        assert!(b.compile().is_ok());
        b.rules[0].expr = "no_such_fact > 1".into();
        assert!(b.compile().unwrap_err().to_string().contains("authorities"));
    }

    #[test]
    fn top10_leaves_out_the_pool_and_lp_labels() {
        let top = json!([
            {"address": POOL, "pct": 50.0},
            {"address": "x", "label": "Raydium LP", "pct": 20.0},
            {"address": "y", "label": "lpfarmer", "pct": 2.0},
            {"address": "z", "pct": 1.5},
        ]);
        assert_eq!(top10_ex_pool(&top, POOL), 3.5);
        assert!(top10_ex_pool(&json!([]), POOL).is_nan());
        assert!(top10_ex_pool(&json!([{"address": "q"}]), POOL).is_nan());
    }

    fn mint(owner: &str, extensions: Value) -> Value {
        json!({"owner": owner, "data": {"parsed": {"type": "mint", "info": {
            "decimals": 6, "supply": "1000", "extensions": extensions
        }}}})
    }

    #[test]
    fn a_mint_that_can_block_a_sale_fails_the_screen() {
        let classic = "TokenkegQfeZyiNwAJbNbGKPFXCWuBvf9Ss623VQ5DA";
        assert_eq!(sell_blockers(&mint(classic, json!(null))), Some(vec![]));
        let hook = mint(
            TOKEN_2022,
            json!([
                {"extension": "metadataPointer", "state": {}},
                {"extension": "transferHook", "state": {"programId": "Hook111", "authority": null}}
            ]),
        );
        assert_eq!(sell_blockers(&hook), Some(vec!["transferHook".to_string()]));
        // A hook with no program, a small fee: nothing blocks.
        let fine = mint(
            TOKEN_2022,
            json!([
                {"extension": "transferHook", "state": {"programId": null}},
                {"extension": "transferFeeConfig", "state": {
                    "newerTransferFee": {"transferFeeBasisPoints": 100},
                    "olderTransferFee": {"transferFeeBasisPoints": 100}}}
            ]),
        );
        assert_eq!(sell_blockers(&fine), Some(vec![]));
        let frozen = mint(
            TOKEN_2022,
            json!([{"extension": "defaultAccountState", "state": {"accountState": "frozen"}},
                   {"extension": "nonTransferable", "state": {}}]),
        );
        assert_eq!(sell_blockers(&frozen).unwrap().len(), 2);
        assert_eq!(
            sell_blockers(&json!({"owner": TOKEN_2022})),
            None,
            "not a mint"
        );

        // In the screen: the hook fails "sellable", with the evidence.
        let (i, lp) = good();
        let check = SellCheck {
            blockers: sell_blockers(&hook).unwrap(),
            evidence: vec![json!({"hash": "ab", "path": "/result/value"})],
        };
        let f = facts(POOL, &i, Some(&lp), Some(&check), now());
        let (_, v) = evaluate(&Config::default(), &f).unwrap();
        let sellable = v.iter().find(|x| x.rule == "sellable").unwrap();
        assert!(!sellable.pass);
        assert_eq!(f["sell_blocked"].evidence.len(), 1);
        // Unchecked passes.
        let f = facts(POOL, &i, Some(&lp), None, now());
        let (_, v) = evaluate(&Config::default(), &f).unwrap();
        assert!(v.iter().find(|x| x.rule == "sellable").unwrap().pass);
    }
}

//! Each wallet's daily asks: its share of MATRIOSHKA (held + staked over the
//! circulating supply) of the site's daily asks, at least one for a holder
//! with `community.min_hold_to_watch`, fixed the first time it is worked out
//! in a UTC day; testers get at least `community.ask.tester_asks` (applied
//! when read, so a wallet added to the test list during the day has them at
//! once). The site's daily asks and dollar caps stop everyone.
//!
//! The circulating supply is the mint's supply (burned tokens are already
//! out of it) less what sits in MATRIOSHKA's canonical PumpSwap pool, the
//! treasury and the other wallets left out of the vote; read through the
//! community RPC, reused for an hour.

use std::time::Instant;

use chrono::{DateTime, Utc};
use mb_store::community_ask::{self as store, Allowance};
use serde_json::{Value, json};

use super::{AskSettings, CIRCULATING_TTL, day_of};
use crate::community::stakes::{QUICK, whole};
use crate::community::{Community, Params, check, mind};
use crate::{Service, ServiceError, settings};

/// The circulating supply and what was left out of it (whole tokens).
#[derive(Clone, Debug, PartialEq)]
pub struct Circulating {
    pub supply: f64,
    pub pool: f64,
    pub treasury: f64,
    pub excluded: f64,
    pub circulating: f64,
}

/// The circulating supply, from the cache when read in the last hour.
pub async fn circulating(c: &Community) -> anyhow::Result<Circulating> {
    if let Some((at, v)) = c
        .ask
        .circulating
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .clone()
        && at.elapsed() < CIRCULATING_TTL
    {
        return Ok(v);
    }
    let mint = c.cfg.mint.clone();
    let r = c
        .rpc
        .call_with(
            "getTokenSupply",
            json!([mint, {"commitment": "confirmed"}]),
            QUICK,
        )
        .await?;
    let v = &r.result["value"];
    let raw: u64 = v["amount"]
        .as_str()
        .and_then(|s| s.parse().ok())
        .ok_or_else(|| anyhow::anyhow!("getTokenSupply: no amount"))?;
    let decimals = v["decimals"].as_u64().unwrap_or(6).min(18) as u8;
    let supply = whole(raw, decimals);
    let pool = match check::canonical_pool(&mint) {
        Some(p) => whole(c.raw_holding(&p).await?, decimals),
        None => 0.0,
    };
    let mut treasury = 0.0;
    let mut excluded = 0.0;
    for e in &c.cfg.exclude {
        let h = whole(c.raw_holding(&e.wallet).await?, decimals);
        if e.reason == "treasury" {
            treasury += h;
        } else {
            excluded += h;
        }
    }
    let out = Circulating {
        supply,
        pool,
        treasury,
        excluded,
        circulating: (supply - pool - treasury - excluded).max(1.0),
    };
    *c.ask.circulating.lock().unwrap_or_else(|e| e.into_inner()) =
        Some((Instant::now(), out.clone()));
    Ok(out)
}

/// A wallet's share-based asks for a day, its share, and why it has none.
pub fn computed(
    held: f64,
    staked: f64,
    circulating: f64,
    daily_asks: i64,
    min_hold: f64,
    excluded: bool,
) -> (i32, f64, Option<String>) {
    let mine = (held.max(0.0) + staked.max(0.0)).max(0.0);
    let share = if circulating > 0.0 {
        (mine / circulating).clamp(0.0, 1.0)
    } else {
        0.0
    };
    if excluded {
        return (
            0,
            share,
            Some(
                "This wallet is the site's own (the treasury or the operator's), so it can't ask."
                    .into(),
            ),
        );
    }
    if mine < min_hold || mine <= 0.0 {
        return (
            0,
            share,
            Some(crate::community::site::tformat!(
                "Ask the Brain needs at least {} MATRIOSHKA held or staked in this wallet; it has {}.",
                mind::thousands(min_hold),
                mind::thousands(mine)
            )),
        );
    }
    let n = ((share * daily_asks as f64).floor() as i64).clamp(1, i32::MAX as i64) as i32;
    (n, share, None)
}

/// The asks a wallet has today: its fixed share-based number, raised to the
/// testers' number while it is on the test list.
pub fn effective(stored: i32, tester_now: bool, tester_asks: i64) -> i64 {
    let n = stored.max(0) as i64;
    if tester_now { n.max(tester_asks) } else { n }
}

/// Why the wallet can't ask, in plain words, or a refusal `code`.
pub struct Why {
    pub code: &'static str,
    pub words: String,
}

/// The wallet's allowance for today: the stored one, else worked out now
/// from its holding read live (and stored).
pub async fn ensure(
    svc: &Service,
    c: &Community,
    st: &AskSettings,
    wallet: &str,
    now: DateTime<Utc>,
) -> Result<Allowance, ServiceError> {
    let pg = &svc.store.pg;
    let day = day_of(now);
    if let Some(a) = store::allowance(pg, day, wallet).await? {
        return Ok(a);
    }
    if !c.has_token() {
        // The owner of their own copy: every ask the day's budget has.
        return Ok(store::put_allowance(
            pg,
            &Allowance {
                day,
                wallet: wallet.to_string(),
                held: 0.0,
                staked: 0.0,
                circulating: 0.0,
                share: 1.0,
                allowance: st.daily_asks.clamp(0, i32::MAX as i64) as i32,
                tester: false,
                why: None,
                at: now,
            },
        )
        .await?);
    }
    let unreadable = |e: anyhow::Error| {
        tracing::warn!(error = %e, "ask: reading a wallet's share failed");
        ServiceError::Conflict(crate::community::site::tok(
            "The brain couldn't read your MATRIOSHKA from Solana just now; try again in a minute.",
        ))
    };
    let params = Params::from_settings(&settings::load(pg).await?);
    let v = c.wallet_view(wallet, &params).await.map_err(unreadable)?;
    let circ = circulating(c).await.map_err(unreadable)?;
    let excluded = c.exclusion(wallet).is_some();
    let (n, share, why) = computed(
        v.holding,
        v.staked,
        circ.circulating,
        st.daily_asks,
        st.min_hold,
        excluded,
    );
    Ok(store::put_allowance(
        pg,
        &Allowance {
            day,
            wallet: wallet.to_string(),
            held: v.holding,
            staked: v.staked,
            circulating: circ.circulating,
            share,
            allowance: n,
            tester: st.is_tester(wallet),
            why,
            at: now,
        },
    )
    .await?)
}

/// The site's line: asks today, what's left, whether the budget holds.
pub async fn site(svc: &Service, st: &AskSettings, now: DateTime<Utc>) -> anyhow::Result<Value> {
    let (used, usd) = store::site_used(&svc.store.pg, day_of(now)).await?;
    Ok(json!({
        "asks_cap": st.daily_asks,
        "asks_used": used,
        "asks_left": (st.daily_asks - used).max(0),
        "budget_left": usd < st.daily_usd,
        "resets_at": mind::next_utc_midnight(now).timestamp_millis(),
    }))
}

/// The wallet's line, from its allowance.
pub async fn you(
    svc: &Service,
    st: &AskSettings,
    a: &Allowance,
    now: DateTime<Utc>,
) -> anyhow::Result<Value> {
    let tester = st.is_tester(&a.wallet);
    let allowance = effective(a.allowance, tester, st.tester_asks);
    let used = store::wallet_used(&svc.store.pg, day_of(now), &a.wallet).await?;
    let why = if allowance > 0 { None } else { a.why.clone() };
    Ok(json!({
        "allowance": allowance,
        "used": used,
        "left": (allowance - used).max(0),
        "share_pct": (a.share * 10_000.0).round() / 100.0,
        "held": a.held,
        "staked": a.staked,
        "eligible": allowance > 0,
        "tester": tester,
        "why": why,
        "fixed_at": a.at.timestamp_millis(),
    }))
}

/// The wallet's line before anything is read for it: the mode keeps it out.
pub fn closed_you(wallet_tester: bool, why: &str) -> Value {
    json!({
        "allowance": 0, "used": 0, "left": 0, "share_pct": null, "held": null, "staked": null,
        "eligible": false, "tester": wallet_tester, "why": why, "fixed_at": null,
    })
}

/// The words for a mode that keeps a wallet out, if it does.
pub fn mode_why(st: &AskSettings, wallet: &str) -> Option<Why> {
    match st.mode {
        super::Mode::Off => Some(Why {
            code: "off",
            words: "Ask the Brain is switched off right now.".into(),
        }),
        super::Mode::Testers if crate::community::site::has_token() && !st.is_tester(wallet) => {
            Some(Why {
                code: "not_open",
                words: "Ask the Brain is in a closed test for now; it opens to every holder soon."
                    .into(),
            })
        }
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_wallets_asks_follow_its_share_with_a_floor_of_one() {
        // 1% of the circulating supply of 400 asks: 4.
        let (n, share, why) = computed(9_000_000.0, 1_000_000.0, 1e9, 400, 100_000.0, false);
        assert_eq!((n, why), (4, None));
        assert!((share - 0.01).abs() < 1e-12);
        // A small holder still gets one.
        assert_eq!(computed(150_000.0, 0.0, 1e9, 400, 100_000.0, false).0, 1);
        // Staked counts as held.
        assert_eq!(computed(0.0, 150_000.0, 1e9, 400, 100_000.0, false).0, 1);
        // Under the minimum: none, with the reason in words.
        let (n, _, why) = computed(50_000.0, 0.0, 1e9, 400, 100_000.0, false);
        assert_eq!(n, 0);
        assert_eq!(
            why.as_deref(),
            Some(
                "Ask the Brain needs at least 100,000 MATRIOSHKA held or staked in this wallet; it has 50,000."
            )
        );
        // The treasury or an operator wallet: none, however much it holds.
        let (n, _, why) = computed(2e8, 0.0, 1e9, 400, 100_000.0, false);
        assert_eq!(n, 80);
        assert_eq!(computed(2e8, 0.0, 1e9, 400, 100_000.0, true).0, 0);
        assert!(why.is_none());
        // No minimum and nothing held: still none.
        assert_eq!(computed(0.0, 0.0, 1e9, 400, 0.0, false).0, 0);
        // A share past the whole supply is capped.
        assert_eq!(computed(5e9, 0.0, 1e9, 400, 0.0, false).0, 400);
    }

    #[test]
    fn testers_get_at_least_their_number() {
        assert_eq!(effective(0, true, 20), 20);
        assert_eq!(effective(50, true, 20), 50);
        assert_eq!(effective(3, false, 20), 3);
        assert_eq!(effective(-1, false, 20), 0);
    }
}

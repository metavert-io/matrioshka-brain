//! `my_bags` ("Roast my bags"): the coins the
//! signed-in wallet holds, and only that wallet's (the lookup takes no
//! wallet, ever), matched against the graduations the brain recorded: per
//! coin its pool's kept share, its price since graduation and whether it
//! emptied within an hour, and a summary ("you hold 7 coins that
//! graduated; 4 emptied within an hour").
//!
//! - Read with getTokenAccountsByOwner for Token and Token-2022 (two calls,
//!   one read) through the chain watch's reader, inside its daily credit
//!   cap; kept [`FRESH_MIN`] minutes; at most
//!   `community.ask.bags_reads_per_wallet` reads a wallet a UTC day and
//!   `community.ask.bags_reads_per_day` for the site (one transaction under
//!   a lock, so asks at the same time can't pass them). Past a cap the last
//!   read is used, with when it was taken.
//! - Only mints are kept (never amounts), forgotten after [`KEEP_DAYS`].
//!   The chain's answers are NOT stored as evidence: the evidence store is
//!   public (`GET /api/evidence` lists the latest reads with their params and
//!   `/api/evidence/<hash>` serves the bytes), and both would name the wallet.
//!   The wallet never appears in what the model reads or in the evidence the
//!   holder sees (kind `bags`, no reference), so a shared answer can show the
//!   coins and nothing else.
//! - MATRIOSHKA is left out.

use std::collections::BTreeSet;

use chrono::{DateTime, Duration, Utc};
use mb_store::community_viral::{self as store, BagsTake};
use serde_json::{Value, json};

use super::tools::{self, Ctx, Miss, Out};
use super::viral::{self, Coin, DEFINITIONS, STAGES};
use crate::community::live::{self, ReadError};

/// A read is reused this long (minutes).
pub const FRESH_MIN: i64 = 10;
/// A wallet's coins are forgotten after this long (days).
pub const KEEP_DAYS: i64 = 2;
/// The token programs a wallet's coins sit under.
pub const PROGRAMS: [&str; 2] = [live::TOKEN_PROGRAM, crate::community::TOKEN_2022];

/// The mints a getTokenAccountsByOwner answer holds a balance of.
pub fn mints_in(result: &Value) -> Vec<String> {
    result["value"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|a| {
            let info = &a["account"]["data"]["parsed"]["info"];
            let amount: u128 = info["tokenAmount"]["amount"].as_str()?.parse().ok()?;
            let mint = info["mint"].as_str()?;
            (amount > 0 && crate::community::is_address(mint)).then(|| mint.to_string())
        })
        .collect()
}

/// What the lookup says about one coin the wallet holds.
fn row(c: &Coin) -> Value {
    let latest = c.latest();
    let kept = latest.and_then(|l| c.kept(l));
    json!({
        "coin": c.name(), "mint": viral::short(&c.g.mint),
        "graduated_at": c.g.graduated_at.timestamp_millis(),
        "latest_look": latest.and_then(|l| STAGES.iter().find(|(s, _, _)| *s == l.stage)).map(|s| s.2),
        "kept_pct": kept.map(|k| (k * 10.0).round() / 10.0),
        "now": kept.map(viral::state_of),
        "price_since_graduation_pct": latest.and_then(|l| c.price_change(l)).map(|p| (p * 10.0).round() / 10.0),
        "emptied_within_an_hour": c.emptied_within_hour().is_some(),
    })
}

/// "you hold 7 coins that graduated; 4 emptied within an hour".
pub fn summary(graduated: usize, emptied: usize, dead: usize) -> String {
    let coins = |n: usize| if n == 1 { "coin" } else { "coins" };
    if graduated == 0 {
        return "none of the coins you hold graduated while the brain watched".into();
    }
    let mut s = format!(
        "you hold {graduated} {} that graduated; {emptied} emptied within an hour",
        coins(graduated)
    );
    if dead > 0 {
        s.push_str(&format!(
            " and {dead} {} dead now",
            if dead == 1 { "is" } else { "are" }
        ));
    }
    s
}

/// Reads the wallet's coins from Solana: the mints. Nothing is kept as public
/// evidence (see the module's notes), so the second part stays empty.
async fn read(cx: &Ctx<'_>, now: DateTime<Utc>) -> Result<(Vec<String>, Vec<Value>), Miss> {
    let Some(r) = cx.c.check.reader() else {
        return Err(Miss::error(
            "The brain isn't reading Solana right now, so it can't see the coins in your wallet.",
        ));
    };
    let mut mints = BTreeSet::new();
    let evidence = vec![];
    for p in PROGRAMS {
        let params = json!([cx.wallet, {"programId": p}, {"encoding": "jsonParsed", "commitment": "confirmed"}]);
        let res = r
            .call("getTokenAccountsByOwner", params, now)
            .await
            .map_err(|e| match e {
                ReadError::Paused => Miss::from(
                    "Today's allowance for reading Solana is used up, so your wallet can't be read until 00:00 UTC.",
                ),
                ReadError::Failed(e) => tools::internal(e),
            })?;
        mints.extend(mints_in(&res.result));
    }
    Ok((mints.into_iter().collect(), evidence))
}

pub async fn lookup(cx: &mut Ctx<'_>) -> Result<Out, Miss> {
    let pg = &cx.svc.store.pg;
    let now = cx.now;
    if cx.wallet == crate::community::access::OWNER {
        return Err(crate::community::access::NO_WALLET.into());
    }
    if !crate::community::is_address(cx.wallet) {
        return Err("This needs a signed-in wallet.".into());
    }
    let settings = crate::settings::load(pg).await.map_err(tools::internal)?;
    let per_wallet = settings
        .i64("community.ask.bags_reads_per_wallet")
        .clamp(0, 100) as i32;
    let per_day = settings.i64("community.ask.bags_reads_per_day").max(0);
    let _ = store::prune_bags(pg, now - Duration::days(KEEP_DAYS)).await;
    let known = store::bags(pg, cx.wallet).await.map_err(tools::internal)?;
    let last = known.as_ref().and_then(|b| b.at.map(|t| (t, b)));
    let mut stale = None;
    let (mints, at): (Vec<String>, DateTime<Utc>) = match last {
        Some((t, b)) if now - t < Duration::minutes(FRESH_MIN) => (strings(&b.mints), t),
        _ => match store::take_bags_read(pg, cx.wallet, now.date_naive(), per_wallet, per_day)
            .await
            .map_err(tools::internal)?
        {
            BagsTake::Taken(_) => {
                let (m, ev) = read(cx, now).await?;
                store::put_bags(pg, cx.wallet, now, &json!(m), &json!(ev))
                    .await
                    .map_err(tools::internal)?;
                (m, now)
            }
            cap => {
                let why = if cap == BagsTake::WalletFull {
                    format!(
                        "A wallet's coins are read from Solana at most {per_wallet} times a UTC day"
                    )
                } else {
                    "Today's reads of wallets' coins for the whole site are used".to_string()
                };
                match last {
                    Some((t, b)) => {
                        stale = Some(format!(
                            "{why}, so this is the last read, from {}.",
                            tools::ago(now, t)
                        ));
                        (strings(&b.mints), t)
                    }
                    None => return Err(Miss::from(format!("{why}; it resets at 00:00 UTC."))),
                }
            }
        },
    };
    let held: Vec<String> = mints.into_iter().filter(|m| !cx.own(m)).collect();
    let ours = cx.ours_vec();
    let gs = store::graduates_of_mints(pg, &held, &ours)
        .await
        .map_err(tools::internal)?;
    let coins = viral::with_records(cx, gs).await?;
    let emptied = coins
        .iter()
        .filter(|c| c.emptied_within_hour().is_some())
        .count();
    let dead = coins
        .iter()
        .filter(|c| {
            c.latest()
                .and_then(|l| c.kept(l))
                .is_some_and(|k| viral::state_of(k) == "dead")
        })
        .count();
    let mut rows: Vec<&Coin> = coins.iter().collect();
    // The worst first: emptied ones, then by the share kept.
    rows.sort_by(|a, b| {
        let k = |c: &Coin| c.latest().and_then(|l| c.kept(l)).unwrap_or(f64::MAX);
        k(a).total_cmp(&k(b))
    });
    let mut body = json!({
        "coins_held": held.len(),
        "graduated": coins.len(),
        "emptied_within_an_hour": emptied,
        "dead_now": dead,
        "summary": summary(coins.len(), emptied, dead),
        "coins": rows.iter().map(|c| row(c)).collect::<Vec<_>>(),
        "read_at": at.timestamp_millis(),
        "definitions": DEFINITIONS,
        "note": "Only the coins the signed-in wallet holds now, matched to graduations the brain saw; amounts aren't read out and the wallet isn't named. Playful words are fine; never say to sell or hold.",
    });
    if let Some(s) = stale {
        body["stale"] = json!(s);
    }
    tools::humanize(&mut body, now);
    let fits = |b: &Value| {
        serde_json::to_string(b).map_or(0, |s| s.chars().count()) <= super::engine::PREVIEW - 80
    };
    while !fits(&body) {
        match body["coins"].as_array_mut() {
            Some(a) if !a.is_empty() => {
                a.pop();
            }
            _ => break,
        }
    }
    let listed = body["coins"].as_array().map_or(0, Vec::len);
    body["listed"] = json!(format!("{listed} of {}", coins.len()));
    Ok(Out {
        outcome: if held.is_empty() {
            tools::EMPTY
        } else {
            tools::FOUND
        },
        body,
        kind: "bags",
        reference: None,
        label: "The coins in your wallet".into(),
        series: Some(
            json!({"links": rows.iter().take(viral::MAX_LINKS).map(|c| c.links()).collect::<Vec<_>>()}),
        ),
        coins: vec![],
    })
}

fn strings(v: &Value) -> Vec<String> {
    v.as_array()
        .into_iter()
        .flatten()
        .filter_map(|x| x.as_str().map(String::from))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_wallets_answer_gives_its_mints_with_a_balance() {
        let mint = "31Y7i844YXjtiSkMz74NubPHTcfVVFLXSCStbhvvpump";
        let acct = |m: &str, amount: &str| json!({"pubkey": "x", "account": {"data": {"parsed": {"info": {"mint": m, "tokenAmount": {"amount": amount, "decimals": 6}}}}}});
        let r = json!({"value": [acct(mint, "12"), acct("EDyXAMp9qZGSJqbGy8pC42zeDjBVXx93QeMkerEhpump", "0"), acct("nope", "5")]});
        assert_eq!(mints_in(&r), vec![mint.to_string()]);
        assert_eq!(mints_in(&json!({})), Vec::<String>::new());
    }

    #[test]
    fn the_summary_reads_plainly() {
        assert_eq!(
            summary(7, 4, 5),
            "you hold 7 coins that graduated; 4 emptied within an hour and 5 are dead now"
        );
        assert_eq!(
            summary(1, 0, 0),
            "you hold 1 coin that graduated; 0 emptied within an hour"
        );
        assert_eq!(
            summary(0, 0, 0),
            "none of the coins you hold graduated while the brain watched"
        );
    }
}

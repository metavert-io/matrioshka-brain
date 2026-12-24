//! Live alerts: a pool that loses at least
//! [`LOSS_SHARE`] of its SOL within [`WINDOW_S`] seconds, from at least
//! [`MIN_SOL`], seen in the moves watch's own reads (`moves::pass` hands
//! them over: one call every 15 seconds for the hot pools, which also reads
//! the SOL vaults of pools that graduated in the last [`GRADUATES_H`] hours,
//! up to [`MAX_READ`] accounts in all, so it costs no more credits). One
//! alert a pool per UTC day, at most [`PER_HOUR`] an hour site-wide, each
//! with the stored read that showed it. Words in code: "$USQR's pool lost
//! 99% of its SOL in 4 minutes: 5,066 → 0.4 SOL". Shown on the Brain Cam;
//! posted to the configured channels (`post`) with the site's link.

use std::collections::{HashMap, HashSet, VecDeque};

use chrono::{DateTime, Duration, NaiveDate, Utc};
use mb_perceive::solana::rpc::RawResponse;
use mb_store::community::WatchPool;
use mb_store::community_share::{self as store, AlertRow, NewAlert, Recorded};
use serde_json::{Value, json};

use super::cards::group;
use crate::Service;
use crate::community::{Community, live};

pub const LOSS_SHARE: f64 = 0.80;
pub const WINDOW_S: i64 = 300;
pub const MIN_SOL: f64 = 50.0;
pub const PER_HOUR: i64 = 6;
/// How long after graduating a pool's SOL is read for the alerts.
pub const GRADUATES_H: i64 = 2;
/// The most accounts one read takes (the moves watch's own limit).
pub const MAX_READ: usize = 100;

/// A pool's fall: from its highest read in the window to now.
#[derive(Clone, Debug, PartialEq)]
pub struct Fall {
    pub from: f64,
    pub to: f64,
    pub window_s: i64,
}

impl Fall {
    pub fn lost(&self) -> f64 {
        if self.from > 0.0 {
            (self.from - self.to) / self.from
        } else {
            0.0
        }
    }
}

/// The reads the alerts remember: each pool's last [`WINDOW_S`] seconds, and
/// the pools alerted today (so the database is asked once).
#[derive(Default, Debug)]
pub struct Watch {
    reads: HashMap<String, VecDeque<(DateTime<Utc>, f64)>>,
    alerted: HashSet<(String, NaiveDate)>,
}

impl Watch {
    /// Takes a read: the fall it shows, if it is one.
    pub fn read(&mut self, pool: &str, at: DateTime<Utc>, sol: f64) -> Option<Fall> {
        let q = self.reads.entry(pool.to_string()).or_default();
        while q
            .front()
            .is_some_and(|(t, _)| (at - *t).num_seconds() > WINDOW_S)
        {
            q.pop_front();
        }
        let hi = q
            .iter()
            .filter(|(t, _)| *t < at)
            .max_by(|a, b| a.1.total_cmp(&b.1))
            .copied();
        q.push_back((at, sol));
        let (t_hi, hi) = hi?;
        (hi >= MIN_SOL && (hi - sol) / hi >= LOSS_SHARE - 1e-9).then(|| Fall {
            from: hi,
            to: sol.max(0.0),
            window_s: (at - t_hi).num_seconds().max(1),
        })
    }

    /// Forgets pools no longer read.
    pub fn keep_only(&mut self, pools: &HashSet<&str>) {
        self.reads.retain(|p, _| pools.contains(p.as_str()));
    }

    fn seen(&self, pool: &str, day: NaiveDate) -> bool {
        self.alerted.contains(&(pool.to_string(), day))
    }

    fn mark(&mut self, pool: &str, day: NaiveDate) {
        self.alerted.retain(|(_, d)| *d >= day);
        self.alerted.insert((pool.to_string(), day));
    }
}

/// SOL as alerts write it: "5,066", "512", "51.2", "5.07", "0.46", "0".
pub fn sol_words(x: f64) -> String {
    let a = x.abs();
    if a >= 100.0 {
        group(x)
    } else if a >= 10.0 {
        trim(format!("{x:.1}"))
    } else if a >= 0.01 || a == 0.0 {
        trim(format!("{x:.2}"))
    } else {
        "less than 0.01".into()
    }
}

fn trim(s: String) -> String {
    if s.contains('.') {
        s.trim_end_matches('0').trim_end_matches('.').to_string()
    } else {
        s
    }
}

/// How a coin is named in an alert: `$SYMBOL` (letters and digits, at most
/// 12), else its pool shortened.
pub fn coin_words(symbol: Option<&str>, pool: &str) -> String {
    match symbol
        .and_then(crate::community::ask::plain_symbol)
        .filter(|s| !crate::community::names::blocked(s))
    {
        Some(s) => format!("${s}"),
        None => format!("The pool {}", crate::community::short_wallet(pool)),
    }
}

/// The alert's words: "$USQR's pool lost 99% of its SOL in 4 minutes: 5,066
/// → 0.4 SOL". The share is rounded down (never "100%" for 99.6%).
pub fn words(symbol: Option<&str>, pool: &str, f: &Fall) -> String {
    let who = coin_words(symbol, pool);
    let whose = if who.starts_with('$') {
        format!("{who}'s pool")
    } else {
        who
    };
    let pct = ((f.lost() * 100.0).floor() as i64).clamp(0, 100);
    format!(
        "{whose} lost {pct}% of its SOL in {}: {} → {} SOL",
        crate::community::moves::window_words(f.window_s),
        sol_words(f.from),
        sol_words(f.to)
    )
}

/// The moves watch's hook, before its read: pools that graduated in the
/// last [`GRADUATES_H`] hours and aren't hot, to read in the same call
/// (only while there are hot pools: the watch never makes a call for these
/// alone).
pub async fn graduates_to_read(
    svc: &Service,
    hot: &[WatchPool],
    ours: &[String],
    now: DateTime<Utc>,
) -> Vec<WatchPool> {
    if hot.is_empty() || hot.len() >= MAX_READ {
        return vec![];
    }
    let mut skip: Vec<String> = ours.to_vec();
    skip.extend(hot.iter().map(|w| w.pool.clone()));
    match store::graduate_vaults(
        &svc.store.pg,
        now - Duration::hours(GRADUATES_H),
        &skip,
        (MAX_READ - hot.len()) as i64,
    )
    .await
    {
        Ok(v) => v
            .into_iter()
            .map(|g| WatchPool {
                pool: g.pool,
                quote_vault: g.quote_vault,
            })
            .collect(),
        Err(e) => {
            tracing::warn!(error = %e, "alerts: reading the recent graduates failed");
            vec![]
        }
    }
}

/// The moves watch's hook, after its read: each pool's SOL now (hot pools
/// and recent graduates). A fall makes an alert (stored with the read as
/// evidence) and posts it to the configured channels in the background.
/// Never an error: the watch carries on whatever happens here.
#[allow(clippy::too_many_arguments)]
pub async fn after_read(
    svc: &Service,
    c: &Community,
    reads: &[(String, f64)],
    now: DateTime<Utc>,
    slot: u64,
    params: &Value,
    res: &RawResponse,
) {
    let day = now.date_naive();
    let falls: Vec<(String, Fall)> = {
        let mut w = c.social.watch.lock().unwrap_or_else(|e| e.into_inner());
        let pools: HashSet<&str> = reads.iter().map(|(p, _)| p.as_str()).collect();
        w.keep_only(&pools);
        reads
            .iter()
            .filter_map(|(p, sol)| {
                let f = w.read(p, now, *sol)?;
                (!w.seen(p, day)).then(|| (p.clone(), f))
            })
            .collect()
    };
    if falls.is_empty() {
        return;
    }
    let pg = &svc.store.pg;
    let evidence = live::keep(svc, "getMultipleAccounts", params, res, now).await;
    for (pool, f) in falls {
        let coin = match store::pool_coin(pg, &pool).await {
            Ok(c) => c,
            Err(e) => {
                tracing::warn!(error = %e, "alerts: reading a pool's coin failed");
                continue;
            }
        };
        let symbol = coin
            .symbol
            .as_deref()
            .map(|s| crate::community::ask::clean(s, 24));
        let a = NewAlert {
            pool: pool.clone(),
            mint: coin.mint.clone(),
            symbol: symbol.clone(),
            at: now,
            from_sol: f.from,
            to_sol: f.to,
            lost_pct: (f.lost() * 1000.0).round() / 10.0,
            window_s: f.window_s.min(i32::MAX as i64) as i32,
            graduated: coin.graduated,
            words: words(symbol.as_deref(), &pool, &f),
            slot: Some(slot as i64),
            evidence: evidence.clone(),
        };
        match store::record_alert(pg, &a, PER_HOUR).await {
            Ok(Recorded::New(id)) => {
                c.social
                    .watch
                    .lock()
                    .unwrap_or_else(|e| e.into_inner())
                    .mark(&pool, day);
                tracing::info!(alert = id, pool = %pool, "community: an alert");
                let ch = c.social.channels();
                if ch.any() {
                    let (svc, text) = (svc.clone(), post_text(c, &a));
                    let tagged = [a.mint.clone().unwrap_or_default(), pool.clone()];
                    tokio::spawn(async move {
                        let text = crate::community::narratives_ui::attach::post_with_tags(
                            &svc,
                            text,
                            &[tagged[0].as_str(), tagged[1].as_str()],
                        )
                        .await;
                        super::post::post_all(
                            &svc,
                            &ch,
                            "alert",
                            &id.to_string(),
                            &text,
                            None,
                            now,
                        )
                        .await;
                    });
                }
            }
            Ok(Recorded::Already) => {
                c.social
                    .watch
                    .lock()
                    .unwrap_or_else(|e| e.into_inner())
                    .mark(&pool, day);
            }
            Ok(Recorded::Capped) => {
                tracing::info!(pool = %pool, "community: an alert left out (the hour's alerts are made)");
            }
            Err(e) => tracing::warn!(error = %e, "alerts: recording an alert failed"),
        }
    }
}

/// An alert's post: its words and the coin's page on the site (the coin
/// check), else the pool on Solscan.
pub fn post_text(c: &Community, a: &NewAlert) -> String {
    let link = match a
        .mint
        .as_deref()
        .filter(|m| crate::community::is_address(m))
    {
        Some(m) => format!("{}/#/check/{m}", super::site_url(c)),
        None => format!("https://solscan.io/account/{}", a.pool),
    };
    format!("{}. Facts from Solana, not advice. {link}", a.words)
}

/// An alert as pages show it.
pub fn alert_json(a: &AlertRow) -> Value {
    json!({
        "id": a.id, "pool": a.pool, "mint": a.mint, "symbol": a.symbol,
        "at": a.at.timestamp_millis(), "from_sol": a.from_sol, "to_sol": a.to_sol,
        "lost_pct": a.lost_pct, "window_s": a.window_s, "graduated": a.graduated,
        "words": a.words, "slot": a.slot,
        "links": {
            "pool": format!("https://solscan.io/account/{}", a.pool),
            "check": a.mint.as_deref().filter(|m| crate::community::is_address(m)).map(|m| format!("#/check/{m}")),
        },
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn t(s: i64) -> DateTime<Utc> {
        DateTime::from_timestamp(1_797_600_000 + s, 0).unwrap()
    }

    #[test]
    fn a_pool_that_empties_within_five_minutes_falls() {
        let mut w = Watch::default();
        assert_eq!(w.read("p", t(0), 5066.0), None);
        assert_eq!(w.read("p", t(15), 4000.0), None);
        let f = w.read("p", t(240), 0.4).expect("a fall");
        assert_eq!((f.from, f.to, f.window_s), (5066.0, 0.4, 240));
        assert!(f.lost() > 0.999);
        assert_eq!(
            words(Some("USQR"), "p", &f),
            "$USQR's pool lost 99% of its SOL in 4 minutes: 5,066 → 0.4 SOL"
        );
    }

    #[test]
    fn slow_small_or_partial_losses_are_not_falls() {
        // Slower than five minutes: the high is forgotten.
        let mut w = Watch::default();
        w.read("p", t(0), 400.0);
        assert_eq!(w.read("p", t(301), 10.0), None);
        // From under 50 SOL.
        let mut w = Watch::default();
        w.read("p", t(0), 49.0);
        assert_eq!(w.read("p", t(15), 1.0), None);
        // 79% is not 80%.
        let mut w = Watch::default();
        w.read("p", t(0), 100.0);
        assert_eq!(w.read("p", t(15), 21.0), None);
        let f = w.read("p", t(30), 20.0).unwrap();
        assert!((f.lost() - 0.8).abs() < 1e-9);
        // Rising is never a fall; each pool is its own.
        let mut w = Watch::default();
        w.read("a", t(0), 100.0);
        assert_eq!(w.read("b", t(15), 1.0), None);
        assert_eq!(w.read("a", t(15), 500.0), None);
    }

    #[test]
    fn alerts_are_written_plainly() {
        assert_eq!(sol_words(5066.4), "5,066");
        assert_eq!(sol_words(85.11), "85.1");
        assert_eq!(sol_words(5.068), "5.07");
        assert_eq!(sol_words(0.46), "0.46");
        assert_eq!(sol_words(0.0), "0");
        assert_eq!(sol_words(0.004), "less than 0.01");
        let f = Fall {
            from: 120.0,
            to: 3.0,
            window_s: 45,
        };
        assert_eq!(
            words(
                Some("<script>"),
                "51BDEhAbcdefghijklmnopqrstuvwxyz12345678",
                &f
            ),
            "The pool 51BD…78 lost 97% of its SOL in 45 seconds: 120 → 3 SOL"
        );
        assert!(
            words(None, "51BDEhAbcdefghijklmnopqrstuvwxyz12345678", &f)
                .starts_with("The pool 51BD…78 lost")
        );
        // Never rounded up to all of it.
        let f = Fall {
            from: 1000.0,
            to: 4.0,
            window_s: 60,
        };
        assert!(words(Some("A"), "p", &f).contains("lost 99%"));
    }
}

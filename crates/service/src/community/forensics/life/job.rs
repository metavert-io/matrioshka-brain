//! Makes the whole-life reports (docs/ownership-2.md §7c), one coin at a
//! time: the community's own coin first and again every
//! `community.wallets.life_hours`, then coins holders asked for, then the
//! latest run's coins most wallets bought early, [`SETTLED_H`] hours or more
//! after they graduated. Every call is paid for from
//! `community.wallets.life_credits`, the tape's day and the chain watch's;
//! a report is only started when the day has room for a whole one.

use std::collections::BTreeMap;
use std::sync::Arc;
use std::time::Duration as StdDuration;

use chrono::{DateTime, Duration, NaiveDate, Utc};
use mb_perceive::solana::meter::rpc_credits;
use mb_store::community_forensics_life as store;
use mb_store::community_forensics_paths::{self as ps, ReadRow};
use mb_store::community_narr_views::outside_refund;
use mb_store::community_narratives::{outside_count, outside_spend};
use serde_json::{Value, json};

use super::read::{self, Ask, Coin};
use super::signals::Launch;
use crate::community::forensics::paths::Flow;
use crate::community::live::{ReadError, Reader};
use crate::community::wallets::{self, CREDITS_KIND, REQUEST_DAYS, REQUESTED_KIND};
use crate::community::{Community, check};
use crate::{Service, settings};

pub const LIFE_KIND: &str = "wallets.life";
const FIRST_KIND: &str = "life_first";
/// Hours after graduation before a coin's whole life is worth reading.
pub const SETTLED_H: i64 = 6;
/// Hours before a coin that couldn't be read is tried again.
const RETRY_H: i64 = 2;
/// What a report may take: none is started with less left.
pub const ROOM: i64 = 2_500;
const EVERY: StdDuration = StdDuration::from_secs(300);
const FAIL_STREAK: usize = 5;

pub fn start(svc: &Service, c: &Arc<Community>) {
    let (svc, c) = (svc.clone(), c.clone());
    tokio::spawn(async move {
        tokio::time::sleep(StdDuration::from_secs(60)).await;
        loop {
            match pass(&svc, &c, c.now()).await {
                Ok(Some(m)) => tracing::info!(mint = %m, "forensics: a whole-life report"),
                Ok(None) => {}
                Err(e) => {
                    tracing::warn!(error = %format!("{e:#}"), "forensics: a whole-life report failed");
                }
            }
            tokio::time::sleep(EVERY).await;
        }
    });
}

struct Todo {
    coin: Coin,
    /// May use what is kept for requests.
    reserve: bool,
}

/// The coin to read now, if any.
async fn todo(
    svc: &Service,
    c: &Community,
    st: &settings::Settings,
    now: DateTime<Utc>,
) -> anyhow::Result<Option<Todo>> {
    let pg = &svc.store.pg;
    let own = &c.cfg.mint;
    let retry = now - Duration::hours(RETRY_H);
    let before = |r: Option<&store::LifeRow>| {
        let r = r?;
        let s = r.report.as_ref()?["signals"].as_array()?;
        let p = s.iter().find(|s| s["key"] == "powers")?;
        Some((r.built_at?.timestamp(), p["data"].clone()))
    };
    let again = now - Duration::hours(st.i64("community.wallets.life_hours").max(1));
    let had = store::get(pg, own).await?;
    let due = had.as_ref().is_none_or(|r| {
        // A report from before the five questions is due at once.
        let old = r.report.as_ref().is_some_and(|v| v["signals"].is_null());
        (old || r.built_at.is_none_or(|t| t < again)) && (r.error.is_none() || r.tried_at < retry)
    });
    // An own copy has no coin of its own to read.
    if c.has_token()
        && due
        && let Some(pool) = check::canonical_pool(own)
    {
        return Ok(Some(Todo {
            coin: Coin {
                mint: own.clone(),
                symbol: Some(c.site.symbol.clone()),
                pool,
                project: project(c, st),
                before: before(had.as_ref()),
            },
            reserve: true,
        }));
    }
    let run = mb_store::community_forensics::latest_run_with_coins(pg).await?;
    let since = now - Duration::days(REQUEST_DAYS);
    let settled = now - Duration::hours(SETTLED_H);
    Ok(store::next(pg, own, run, since, settled, retry)
        .await?
        .map(|n| Todo {
            coin: Coin {
                symbol: crate::community::forensics::scan::symbol(n.symbol.as_deref())
                    .as_str()
                    .map(String::from),
                mint: n.mint,
                pool: n.pool,
                project: BTreeMap::new(),
                before: None,
            },
            reserve: n.asked,
        }))
}

/// The project's own addresses, in words.
fn project(c: &Community, st: &settings::Settings) -> BTreeMap<String, String> {
    let mut out: BTreeMap<String, String> = st
        .get("community.wallets.project_wallets")
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|w| Some((w.as_str()?.to_string(), "The project’s wallet".to_string())))
        .collect();
    if let Some(t) = &c.cfg.treasury {
        out.insert(t.clone(), "The project’s treasury".into());
    }
    for t in &c.cfg.tiers {
        out.insert(
            t.address.clone(),
            format!("{} {}-day staking pool", c.site.symbol, t.days),
        );
    }
    out
}

/// One report at most: the coin read, if one was.
pub async fn pass(
    svc: &Service,
    c: &Community,
    now: DateTime<Utc>,
) -> anyhow::Result<Option<String>> {
    let pg = &svc.store.pg;
    let st = settings::load(pg).await?;
    let cfg = wallets::Cfg::from_settings(&st);
    let cap = st.i64("community.wallets.life_credits").max(0);
    let Some(r) = c.check.extras().filter(|_| cfg.on && cap > 0) else {
        return Ok(None);
    };
    let Some(t) = todo(svc, c, &st, now).await? else {
        return Ok(None);
    };
    let day = now.date_naive();
    let count = |kind: &'static str| outside_count(pg, day, kind);
    let spent = count(CREDITS_KIND).await?;
    let left = if t.reserve {
        cfg.daily_credits - spent
    } else {
        cfg.daily_credits - cfg.request_credits - (spent - count(REQUESTED_KIND).await?)
    };
    if left.min(cap - count(LIFE_KIND).await?) < ROOM.min(cap) {
        return Ok(None);
    }
    let mut a = Paid {
        svc,
        r,
        cfg,
        cap,
        reserve: t.reserve,
        now,
        day,
        credits: 0,
        streak: 0,
        stopped: None,
        last: (String::new(), 0),
    };
    let got = read::build(&mut a, &t.coin).await;
    let (mint, symbol) = (&t.coin.mint, t.coin.symbol.as_deref());
    match (got, a.stopped) {
        (Ok(l), None) => {
            store::put(pg, mint, symbol, &l.doc, a.credits, now).await?;
            Ok(Some(t.coin.mint))
        }
        // Cut short, it would show less than there is.
        (_, Some(why)) => {
            store::failed(pg, mint, symbol, why, now).await?;
            anyhow::bail!("{mint}: {why}")
        }
        (Err(why), None) => {
            store::failed(pg, mint, symbol, &why, now).await?;
            anyhow::bail!("{mint}: {why}")
        }
    }
}

/// The brain's reads: paid for, their answers kept as evidence.
struct Paid<'a> {
    svc: &'a Service,
    r: &'a Reader,
    cfg: wallets::Cfg,
    cap: i64,
    reserve: bool,
    now: DateTime<Utc>,
    day: NaiveDate,
    credits: i64,
    /// Failed calls in a row.
    streak: usize,
    stopped: Option<&'static str>,
    /// The last answer's evidence and price.
    last: (String, i64),
}

impl Paid<'_> {
    async fn spend(&self, n: i64) -> anyhow::Result<bool> {
        let pg = &self.svc.store.pg;
        if outside_spend(pg, self.day, LIFE_KIND, n, self.cap)
            .await?
            .is_none()
        {
            return Ok(false);
        }
        let ok = if self.reserve {
            outside_spend(pg, self.day, CREDITS_KIND, n, self.cfg.daily_credits)
                .await?
                .is_some()
        } else {
            wallets::spend_automatic(pg, &self.cfg, self.day, n).await?
        };
        if !ok {
            outside_refund(pg, self.day, LIFE_KIND, n).await?;
        } else if self.reserve {
            outside_spend(pg, self.day, REQUESTED_KIND, n, i64::MAX).await?;
        }
        Ok(ok)
    }

    async fn refund(&self, n: i64) {
        for kind in [LIFE_KIND, CREDITS_KIND, REQUESTED_KIND] {
            if kind != REQUESTED_KIND || self.reserve {
                let _ = outside_refund(&self.svc.store.pg, self.day, kind, n).await;
            }
        }
    }
}

impl Ask for Paid<'_> {
    async fn ask(&mut self, method: &'static str, params: Value) -> Option<Value> {
        if self.stopped.is_some() {
            return None;
        }
        let n = rpc_credits(method) as i64;
        match self.spend(n).await {
            Ok(true) => {}
            Ok(false) => {
                self.stopped = Some("the day's credits for it are used up");
                return None;
            }
            Err(e) => {
                tracing::warn!(error = %format!("{e:#}"), "forensics: whole-life allowance");
                self.stopped = Some("the allowance couldn't be read");
                return None;
            }
        }
        let raw = match self.r.call(method, params.clone(), self.now).await {
            Ok(x) => x,
            Err(ReadError::Paused) => {
                self.refund(n).await;
                self.stopped = Some("today's Solana reading allowance is used up");
                return None;
            }
            Err(ReadError::Failed(e)) => {
                tracing::debug!(error = %format!("{e:#}"), method, "forensics: a whole-life read failed");
                self.credits += n;
                self.streak += 1;
                if self.streak >= FAIL_STREAK {
                    self.stopped = Some("Solana reads kept failing");
                }
                return None;
            }
        };
        self.streak = 0;
        self.credits += n;
        let ev = crate::community::live::keep(self.svc, method, &params, &raw, self.now)
            .await
            .map(|h| h.iter().map(|b| format!("{b:02x}")).collect())
            .unwrap_or_default();
        self.last = (ev, n);
        Some(raw.result)
    }

    fn stopped(&self) -> bool {
        self.stopped.is_some()
    }

    async fn kept(&mut self, w: &str) -> Option<Option<Flow>> {
        let v = ps::reads_of(&self.svc.store.pg, FIRST_KIND, &[w.to_string()])
            .await
            .ok()?;
        v.first().map(|r| Flow::from_compact(&r.facts["first"]))
    }

    async fn launches(&mut self, w: &str) -> Option<Vec<Launch>> {
        match store::launches(&self.svc.store.pg, w).await {
            Ok(v) => Some(
                v.into_iter()
                    .map(|r| Launch {
                        symbol: crate::community::forensics::scan::symbol(r.symbol.as_deref())
                            .as_str()
                            .map(String::from),
                        mint: r.mint,
                        at: r.graduated_at.timestamp(),
                    })
                    .collect(),
            ),
            Err(e) => {
                tracing::warn!(error = %format!("{e:#}"), "forensics: a creator's coins");
                None
            }
        }
    }

    async fn creators(&mut self, ws: &[String]) -> BTreeMap<String, usize> {
        store::creator_counts(&self.svc.store.pg, ws)
            .await
            .unwrap_or_else(|e| {
                tracing::warn!(error = %format!("{e:#}"), "forensics: creators among payers");
                vec![]
            })
            .into_iter()
            .map(|(w, n)| (w, n as usize))
            .collect()
    }

    async fn keep(&mut self, w: &str, rows: &[Flow], first: Option<&Flow>, more: bool) {
        // Nothing found among more rows than were read isn't an answer.
        if first.is_none() && more {
            return;
        }
        let (ev, credits) = self.last.clone();
        let row = ReadRow {
            address: w.to_string(),
            kind: FIRST_KIND.into(),
            key: String::new(),
            state: if first.is_some() { "ok" } else { "none" }.into(),
            rows: Value::Array(rows.iter().map(Flow::compact).collect()),
            facts: json!({"first": first.map(Flow::compact), "more": more}),
            evidence: Some(ev).filter(|e| !e.is_empty()).into_iter().collect(),
            credits: credits as i32,
            read_at: self.now,
        };
        if let Err(e) = ps::put_read(&self.svc.store.pg, &row).await {
            tracing::warn!(error = %format!("{e:#}"), "forensics: keeping a first SOL failed");
        }
    }
}

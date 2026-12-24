//! "Generate a report" (docs/ownership-2.md §7b): a holder (or the owner)
//! asks for a coin's early windows to be read before all others, and where
//! that stands ([`status`], [`ask`]). A coin already read, or already asked
//! for that day, costs nothing; otherwise it takes one of the wallet's
//! `community.wallets.requests_per_wallet` new coins a UTC day (the owner
//! has no such limit). The reading is `wallets::job`'s, inside the day's
//! credits (`community.wallets.request_credits` of them kept for this); the
//! next run is started early once the coin is read (`job::next_run`).

use chrono::{DateTime, Duration, Utc};
use mb_store::community_forensics as store;
use mb_store::community_narratives::outside_count;
use mb_store::community_wallets::{self as windows, NewRequest, POOL_FIRST, Requested};
use serde_json::{Value, json};

use super::FORMAT;
use super::scan::symbol;
use crate::community::wallets::job::{READY_S, windows_for};
use crate::community::wallets::scan::MAX_REQUEST_CREDITS;
use crate::community::wallets::{self, CREDITS_KIND, REQUEST_DAYS};
use crate::community::{Community, is_address};
use crate::{Service, settings};

/// A coin whose windows were read this long before the latest run was made
/// was there for it, on its tape or cut from it: no later run will add it.
const SEEN_BY_RUN_S: i64 = 600;

/// Who asks.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Asker {
    Owner,
    Wallet(String),
    /// A key or an agent's token: it reads, and can't ask.
    Reader,
}

impl Asker {
    fn name(&self) -> &str {
        match self {
            Asker::Owner => "owner",
            Asker::Wallet(w) => w,
            Asker::Reader => "",
        }
    }
}

/// Why a request is refused.
#[derive(Debug)]
pub enum Refused {
    BadAddress,
    OwnCoin,
    NotGraduated,
    TooOld,
    Daily(i64),
    Reserve,
    Off,
    /// A key can't ask; a signed-in wallet or the owner can.
    NeedsWallet,
    Failed(anyhow::Error),
}

impl From<anyhow::Error> for Refused {
    fn from(e: anyhow::Error) -> Self {
        Refused::Failed(e)
    }
}

impl Refused {
    /// Status, code and plain words.
    pub fn say(&self) -> (u16, &'static str, String) {
        match self {
            Refused::BadAddress => (400, "bad_request", "That isn't a Solana address.".into()),
            Refused::OwnCoin => (
                403,
                "own_coin",
                crate::community::site::tok(super::life::serve::OWN_COIN),
            ),
            Refused::NotGraduated => (
                404,
                "not_graduated",
                "The brain doesn't know a pump.fun coin with that address that has graduated. Reports are made for coins the brain saw graduate to PumpSwap.".into(),
            ),
            Refused::TooOld => (
                409,
                "too_old",
                format!("This coin graduated more than {REQUEST_DAYS} days ago and its first minutes were never read. A report can only be made for newer graduates."),
            ),
            Refused::Daily(0) => (
                429,
                "daily_limit",
                "Asking for new reports is closed to holders right now. Reports already made stay open.".into(),
            ),
            Refused::Daily(n) => (
                429,
                "daily_limit",
                format!(
                    "This wallet has asked for {n} new report{} today, as many as one wallet may. It resets at 00:00 UTC.",
                    if *n == 1 { "" } else { "s" }
                ),
            ),
            Refused::Reserve => (
                429,
                "reserve_spent",
                "The site has used today's allowance for reading new coins. It resets at 00:00 UTC.".into(),
            ),
            Refused::Off => (404, "off", "Reading new coins is off on this brain.".into()),
            Refused::NeedsWallet => (
                403,
                "needs_wallet",
                "Asking for a report takes a signed-in wallet on the site; a key can only read reports.".into(),
            ),
            Refused::Failed(_) => (
                500,
                "failed",
                "Wallet Forensics couldn't do this just now; try again in a minute.".into(),
            ),
        }
    }
}

/// What the asker has left today: `{"left_today", "per_day"}` (`left_today`
/// null: no limit), or null for one who can't ask (a key, or while nothing
/// is read).
pub async fn left(
    pg: &sqlx::PgPool,
    who: &Asker,
    cfg: &wallets::Cfg,
    now: DateTime<Utc>,
) -> anyhow::Result<Value> {
    if !cfg.on {
        return Ok(Value::Null);
    }
    let per_day = cfg.requests_per_wallet;
    Ok(match who {
        Asker::Reader => Value::Null,
        Asker::Owner => json!({"left_today": null, "per_day": per_day}),
        Asker::Wallet(w) => {
            let used = windows::requests_of(pg, w, now.date_naive()).await?;
            json!({"left_today": (per_day - used).max(0), "per_day": per_day})
        }
    })
}

/// Where a coin's report stands.
struct Standing {
    state: &'static str,
    words: String,
    position: Option<i64>,
}

fn plain(state: &'static str, words: impl Into<String>) -> Standing {
    Standing {
        state,
        words: words.into(),
        position: None,
    }
}

async fn standing(
    pg: &sqlx::PgPool,
    coin: &store::CoinInfo,
    cfg: &wallets::Cfg,
    now: DateTime<Utc>,
) -> anyhow::Result<Standing> {
    let mut ws = vec![];
    for kind in [POOL_FIRST, windows::CURVE_LAST] {
        ws.extend(windows::window(pg, &coin.mint, kind).await?);
    }
    let Some(pool) = ws.iter().find(|w| w.kind == POOL_FIRST) else {
        return Ok(plain(
            "none",
            "This coin's first minutes of trading haven't been read.",
        ));
    };
    let open = |s: &str| matches!(s, "pending" | "reading");
    let unread = ws.iter().any(|w| open(&w.state));
    // The pool's first minutes make the report; the curve's last minutes
    // are waited for, and done without when they couldn't be read.
    if pool.complete && !unread {
        let read_at = ws.iter().filter_map(|w| w.done_at).max();
        let latest = store::latest_run(pg).await?;
        let seen = latest.as_ref().is_some_and(|r| {
            coin.graduated_at < r.from_at
                || read_at.is_some_and(|t| t + Duration::seconds(SEEN_BY_RUN_S) <= r.built_at)
        });
        let on_tape = match store::latest_run_with_coins(pg).await? {
            Some(r) => store::run_has_coin(pg, r, &coin.mint).await?,
            None => false,
        };
        return Ok(if seen || on_tape {
            plain("ready", "This coin's report is ready.")
        } else {
            plain(
                "linking",
                "This coin's first minutes of trading are read. The brain works out which of its buyers are linked in its next run.",
            )
        });
    }
    let since = now - Duration::days(REQUEST_DAYS);
    let asked = windows::asked_at(pg, &coin.mint, since).await?;
    if unread {
        let spent = outside_count(pg, now.date_naive(), CREDITS_KIND).await?;
        let used_up = cfg.daily_credits - spent < MAX_REQUEST_CREDITS;
        if ws.iter().any(|w| w.state == "reading" || w.state == "done") {
            return Ok(plain(
                "reading",
                if used_up {
                    "This coin's first minutes of trading are partly read, and today's allowance for reading is used: the brain goes on after 00:00 UTC."
                } else {
                    "The brain is reading this coin's first minutes of trading now."
                },
            ));
        }
        let Some(at) = asked else {
            return Ok(plain(
                "none",
                "This coin's first minutes of trading haven't been read. The brain may get to it by itself, but only if today's allowance reaches it.",
            ));
        };
        let ready_at = pool.to_at + Duration::seconds(READY_S);
        if ready_at > now {
            return Ok(plain(
                "queued",
                format!(
                    "This coin's first {} minutes of trading aren't over yet: the brain can read them from {} UTC.",
                    (pool.to_at - pool.from_at).num_minutes(),
                    ready_at.format("%H:%M")
                ),
            ));
        }
        let ahead = windows::requests_ahead(pg, &coin.mint, at, now, READY_S, since).await?;
        let words = if used_up {
            "This coin is in line, and today's allowance for reading is used: the brain goes on after 00:00 UTC.".to_string()
        } else {
            match ahead {
                0 => "This coin is next to be read.".to_string(),
                1 => "This coin is in line: one coin is read before it.".to_string(),
                n => format!("This coin is in line: {n} coins are read before it."),
            }
        };
        return Ok(Standing {
            state: "queued",
            words,
            position: Some(ahead + 1),
        });
    }
    Ok(match (pool.state.as_str(), asked) {
        ("done", _) => plain(
            "failed",
            "This coin's first minutes were read, but some of its transactions couldn't be read in full, so there is no report.",
        ),
        (_, None) => plain(
            "none",
            "This coin's first minutes of trading haven't been read.",
        ),
        ("skipped", _) => plain(
            "failed",
            "This coin got too old before it could be read, so there is no report.",
        ),
        _ => plain(
            "failed",
            "The brain couldn't read this coin's first minutes of trading. It tries again in a few hours.",
        ),
    })
}

async fn answer(
    pg: &sqlx::PgPool,
    mint: &str,
    symbol_of: Option<&str>,
    s: Standing,
    who: &Asker,
    cfg: &wallets::Cfg,
    now: DateTime<Utc>,
) -> anyhow::Result<Value> {
    let you = match left(pg, who, cfg, now).await? {
        // Always an object here: one who can't ask has none left.
        Value::Null => json!({"left_today": 0, "per_day": cfg.requests_per_wallet}),
        v => v,
    };
    Ok(json!({
        "format": FORMAT,
        "kind": "report_request",
        "mint": mint,
        "symbol": symbol(symbol_of),
        "state": s.state,
        "words": s.words,
        "position": s.position,
        "you": you,
    }))
}

/// The coin asked about (by its mint or its pool), checked.
async fn coin(
    pg: &sqlx::PgPool,
    c: &Community,
    asked: &str,
) -> Result<Option<store::CoinInfo>, Refused> {
    if !is_address(asked) {
        return Err(Refused::BadAddress);
    }
    if super::serve::own_coin(c, pg, asked).await {
        return Err(Refused::OwnCoin);
    }
    Ok(store::coin(pg, asked).await?)
}

/// Where the report on `asked` stands. A coin the brain doesn't know as a
/// graduate is `none`, in words that say so.
pub async fn status(
    pg: &sqlx::PgPool,
    c: &Community,
    asked: &str,
    who: &Asker,
    now: DateTime<Utc>,
) -> Result<Value, Refused> {
    let asked = asked.trim();
    let cfg = wallets::Cfg::load(pg).await?;
    let Some(coin) = coin(pg, c, asked).await? else {
        let s = plain("none", Refused::NotGraduated.say().2);
        return Ok(answer(pg, asked, None, s, who, &cfg, now).await?);
    };
    let s = standing(pg, &coin, &cfg, now).await?;
    Ok(answer(pg, &coin.mint, coin.symbol.as_deref(), s, who, &cfg, now).await?)
}

/// Asks for the report on `asked`, and where it stands then.
pub async fn ask(
    svc: &Service,
    c: &Community,
    asked: &str,
    who: &Asker,
    now: DateTime<Utc>,
) -> Result<Value, Refused> {
    let pg = &svc.store.pg;
    if *who == Asker::Reader {
        return Err(Refused::NeedsWallet);
    }
    let cfg = wallets::Cfg::from_settings(&settings::load(pg).await?);
    let asked = asked.trim();
    let coin = coin(pg, c, asked).await?.ok_or(Refused::NotGraduated)?;
    let mut s = standing(pg, &coin, &cfg, now).await?;
    // Nothing to ask for once the pool's window is read to its end (ready,
    // waiting for a run, or not readable in full), unless the curve's waits.
    let going = matches!(s.state, "queued" | "reading");
    let read = windows::window(pg, &coin.mint, POOL_FIRST)
        .await?
        .is_some_and(|w| w.state == "done");
    if going || !read {
        if !cfg.on {
            return Err(Refused::Off);
        }
        let since = now - Duration::days(REQUEST_DAYS);
        if coin.graduated_at < since {
            return Err(Refused::TooOld);
        }
        let asked_before = windows::asked_today(pg, &coin.mint, now.date_naive()).await?
            || (going && windows::asked_at(pg, &coin.mint, since).await?.is_some());
        if !asked_before {
            let spent = outside_count(pg, now.date_naive(), CREDITS_KIND).await?;
            if cfg.daily_credits - spent < MAX_REQUEST_CREDITS {
                return Err(Refused::Reserve);
            }
            let new = windows_for(
                &windows::Graduate {
                    mint: coin.mint.clone(),
                    pool: coin.pool.clone(),
                    graduated_at: coin.graduated_at,
                },
                &cfg,
            );
            let per_day = match who {
                Asker::Owner => None,
                _ => Some(cfg.requests_per_wallet),
            };
            let got = windows::request(
                pg,
                &NewRequest {
                    mint: &coin.mint,
                    who: who.name(),
                    per_day,
                    windows: &new,
                    since,
                    now,
                },
            )
            .await?;
            if got == Requested::Limit {
                return Err(Refused::Daily(cfg.requests_per_wallet));
            }
            c.wallets.wake.notify_one();
            s = standing(pg, &coin, &cfg, now).await?;
        }
    }
    Ok(answer(pg, &coin.mint, coin.symbol.as_deref(), s, who, &cfg, now).await?)
}

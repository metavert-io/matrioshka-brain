//! The demo bot in the official Telegram chat (`TELEGRAM_CHAT_ID`): every
//! `community.telegram.demo_every_m` minutes it asks the brain the next
//! question from `community.telegram.demo_questions` (asked as the brain,
//! [`WALLET`]: no holder's quota, never a holder in any count), and posts
//! the answer's share card with its headline, the answer's link and an "ask
//! your own" link.
//!
//! - Only an answer that passed every check is posted (none held back, no
//!   flagged figure), that names no coin and carries none of the words a
//!   post never says ([`screen`]: endorsement, promotion, calls to act,
//!   insults; threat model TM-62); otherwise the run is recorded as held and
//!   nothing goes out. Its share card is drawn through the name filter
//!   (TM-61), and taking its post down deletes the share too.
//! - Within `community.telegram.demo_usd` a UTC day: a run starts only with
//!   [`RESERVE_USD`] of it left, and the ask's model calls are held against
//!   what is left (its spend cap is the site's spend now plus the demo's
//!   left), so it can't pass it. It also counts as one of the site's asks
//!   and inside `community.ask.daily_usd`, like any ask.
//! - At most `community.telegram.demo_per_day` a UTC day, and within the
//!   channel's own caps (6 posts an hour, 40 a day, shared with alerts and
//!   the brief). Every post is a `community_posts` row (kind `demo`), so the
//!   owner can take it down (`mb alerts`, the owner page); its share card is
//!   a share of [`WALLET`]'s the owner can delete.
//! - Off unless `community.social.post`, `community.telegram.demo` and both
//!   Telegram keys are set, and Ask is on.

use std::sync::Arc;
use std::time::Duration;

use chrono::{DateTime, Duration as Span, Utc};
use mb_store::community as cstore;
use mb_store::community_ask as astore;
use mb_store::community_share as sstore;
use mb_store::community_watch as store;
use tokio::sync::mpsc;

use super::TelegramSettings;
use crate::Service;
use crate::community::Community;
use crate::community::ask::engine::{self, Event, Turn};
use crate::community::ask::{AskSettings, Mode};
use crate::community::social::{self, cards, post, share};

/// Who the demo's asks are asked as (not an address: never a holder).
pub const WALLET: &str = "brain:demo";
/// What must be left of the day's demo budget for a run to start.
pub const RESERVE_USD: f64 = 0.10;
/// The longest an answer is waited for.
pub const WAIT: Duration = Duration::from_secs(240);

/// What one run came to.
#[derive(Clone, Debug, PartialEq)]
pub enum Outcome {
    /// Off, and why.
    Off(&'static str),
    /// Not time yet, or the day's runs are made.
    NotDue,
    /// Skipped, and why (nothing asked).
    Skipped(String),
    /// Asked, but not posted (run id, why).
    Held(i64, String),
    Failed(i64, String),
    /// Posted (run id, share id).
    Posted(i64, String),
}

pub fn start(svc: &Service, c: &Arc<Community>) {
    let (svc, c) = (svc.clone(), c.clone());
    tokio::spawn(async move {
        tokio::time::sleep(Duration::from_secs(90)).await;
        let mut tick = tokio::time::interval(Duration::from_secs(60));
        tick.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
        loop {
            tick.tick().await;
            match run_once(&svc, &c, c.now()).await {
                Ok(Outcome::Posted(id, share)) => {
                    tracing::info!(run = id, share = %share, "telegram demo: posted")
                }
                Ok(Outcome::Held(id, why) | Outcome::Failed(id, why)) => {
                    tracing::info!(run = id, why = %why, "telegram demo: not posted")
                }
                Ok(_) => {}
                Err(e) => tracing::warn!(error = %format!("{e:#}"), "telegram demo: a run failed"),
            }
        }
    });
}

/// `s` cut to `n` characters (an ellipsis when cut).
fn fit(s: &str, n: usize) -> String {
    let s = s.trim();
    if s.chars().count() <= n {
        return s.to_string();
    }
    let mut out: String = s.chars().take(n.saturating_sub(1)).collect();
    out = out.trim_end().to_string();
    out.push('…');
    out
}

/// Words and phrases a demo post never carries (TM-62): endorsement and
/// promotion ("safe", "legit", "gem", "moon"), calls to act ("join",
/// "follow"), insults, and links written out. Matched as whole words.
pub const NEVER: &[&str] = &[
    "safe",
    "safer",
    "safest",
    "legit",
    "gem",
    "gems",
    "moon",
    "mooning",
    "moonshot",
    "10x",
    "100x",
    "1000x",
    "best",
    "guaranteed",
    "guarantee",
    "can't lose",
    "cant lose",
    "don't miss",
    "dont miss",
    "ape",
    "aping",
    "official",
    "endorsed",
    "backed by",
    "partner",
    "partnered",
    "airdrop",
    "presale",
    "giveaway",
    "join",
    "follow",
    "scam",
    "scams",
    "scammer",
    "scammers",
    "idiot",
    "idiots",
    "stupid",
    "moron",
    "morons",
    "loser",
    "losers",
    "dumb",
    "trash",
    "garbage",
    "pathetic",
    "clown",
    "clowns",
    "t.me",
    "t dot me",
    "dot com",
];

/// Whether `text` names a coin: a `$TICKER` or an address.
pub fn names_a_coin(text: &str) -> bool {
    let ticker = text.char_indices().any(|(i, c)| {
        c == '$'
            && text[i + 1..]
                .chars()
                .next()
                .is_some_and(|n| n.is_ascii_alphabetic())
    });
    ticker
        || text
            .split(|c: char| !c.is_ascii_alphanumeric())
            .any(crate::community::is_address)
}

/// Why a demo answer isn't posted, or `None` (TM-62): it names a coin (a
/// `$TICKER`, an address, or a lookup about one coin), or carries a word
/// on [`NEVER`]. `snap` is the share snapshot (question, answer, headline,
/// evidence), read after the name filter.
pub fn screen(snap: &serde_json::Value) -> Option<String> {
    let text = format!(
        "{}\n{}",
        snap["answer"].as_str().unwrap_or(""),
        snap["headline"]["line"].as_str().unwrap_or("")
    );
    let about_one_coin = snap["evidence"]
        .as_array()
        .into_iter()
        .flatten()
        .any(|e| e["ref"].as_str().is_some_and(crate::community::is_address));
    if names_a_coin(&text) || about_one_coin {
        return Some("the answer names a coin".into());
    }
    let lower = text.to_lowercase();
    let words: Vec<&str> = lower
        .split(|c: char| !(c.is_alphanumeric() || c == '\'' || c == '.' || c == '@'))
        .map(|w| w.trim_matches(|c: char| c == '.' || c == '\''))
        .filter(|w| !w.is_empty())
        .collect();
    if let Some(w) = words.iter().find(|w| w.starts_with('@') && w.len() > 1) {
        return Some(format!("the answer has a handle ({w})"));
    }
    let joined = format!(" {} ", words.join(" "));
    NEVER
        .iter()
        .find(|n| joined.contains(&format!(" {n} ")))
        .map(|n| format!("the answer says \"{n}\""))
}

/// Deletes the share card of a demo post `p` (kind `demo`) and forgets its
/// picture: whether one was deleted, or `None` for another kind of post.
pub async fn take_down_share(
    svc: &Service,
    c: &Community,
    p: &mb_store::community_share::PostRow,
) -> Option<bool> {
    if p.kind != "demo" {
        return None;
    }
    let pg = &svc.store.pg;
    let run: i64 = p.reference.parse().ok()?;
    let id = match store::demo_share(pg, run).await {
        Ok(Some(id)) => id,
        Ok(None) => return Some(false),
        Err(e) => {
            tracing::warn!(error = %format!("{e:#}"), "telegram demo: reading a post's share failed");
            return Some(false);
        }
    };
    match sstore::delete_share(pg, &id, Some(WALLET)).await {
        Ok(gone) => {
            c.social.forget_image(&format!("share:{id}"));
            Some(gone)
        }
        Err(e) => {
            tracing::warn!(error = %format!("{e:#}"), "telegram demo: deleting a share failed");
            Some(false)
        }
    }
}

/// The post's words: the question, the answer's headline, the links, all
/// within one post's length (the links never cut).
pub fn post_text(question: &str, line: &str, answer_url: &str, ask_url: &str) -> String {
    let tail = format!("\nThe answer: {answer_url}\nAsk your own: {ask_url}\nFacts, not advice.");
    let room = post::MAX_POST.saturating_sub(tail.chars().count() + 1);
    let q = fit(question, (room / 2).max(20));
    let l = fit(line, room.saturating_sub(q.chars().count()));
    if l.is_empty() {
        format!("{q}{tail}")
    } else {
        format!("{q}\n{l}{tail}")
    }
}

/// One run at `now`, when one is due.
pub async fn run_once(
    svc: &Service,
    c: &Arc<Community>,
    now: DateTime<Utc>,
) -> anyhow::Result<Outcome> {
    let pg = &svc.store.pg;
    let st = TelegramSettings::load(svc).await;
    if !st.demo_on() {
        return Ok(Outcome::Off("the demo is off"));
    }
    let ch = c.social.channels();
    if ch.telegram.is_none() {
        return Ok(Outcome::Off("Telegram's keys aren't set"));
    }
    let ask = AskSettings::from_settings(&crate::settings::load(pg).await?);
    if ask.mode == Mode::Off {
        return Ok(Outcome::Off("Ask the Brain is off"));
    }
    if !svc.chat.configured() {
        return Ok(Outcome::Off("the model isn't configured"));
    }
    if st.demo_questions.is_empty() || st.demo_per_day <= 0 {
        return Ok(Outcome::Off("no questions or no runs a day"));
    }
    let (made, last) = store::demo_day(pg, now).await?;
    if made >= st.demo_per_day
        || super::until(last, Span::minutes(st.demo_every_m), now) > Span::zero()
    {
        return Ok(Outcome::NotDue);
    }
    let day = now.date_naive();
    let start = day.and_hms_opt(0, 0, 0).map(|d| d.and_utc()).unwrap_or(now);
    let spent = store::ask_spend(pg, WALLET, start).await?;
    let left = st.demo_usd - spent;
    if left < RESERVE_USD {
        return Ok(Outcome::Skipped(format!(
            "today's demo budget is used (${spent:.2} of ${:.2})",
            st.demo_usd
        )));
    }
    let Some(busy) = c.ask.take(WALLET) else {
        return Ok(Outcome::NotDue);
    };
    // The next question in turn.
    let at: usize = cstore::cursor(pg, "telegram.demo.next")
        .await?
        .and_then(|v| v.parse().ok())
        .unwrap_or(0);
    let question = st.demo_questions[at % st.demo_questions.len()].clone();
    cstore::set_cursor(pg, "telegram.demo.next", &(at + 1).to_string()).await?;
    let id = store::demo_start(pg, now, &question).await?;
    let fail = |why: String| async move {
        store::demo_finish(pg, id, "failed", None, None, Some(&why), 0.0).await?;
        Ok::<_, anyhow::Error>(Outcome::Failed(id, why))
    };
    let title = crate::community::ask::clean(&question, 60);
    let Some(conversation) = astore::conversation_for(pg, WALLET, None, &title, now).await? else {
        return fail("no conversation".into()).await;
    };
    let reserved = astore::reserve(
        pg,
        &astore::NewTurn {
            day,
            wallet: WALLET,
            conversation,
            question: &question,
            about: None,
            model: &ask.model,
            now,
            allowance: st.demo_per_day,
            site_cap: ask.daily_asks,
            usd_cap: ask.daily_usd - c.spend.held(crate::community::spend::Budget::Ask),
        },
    )
    .await?;
    let turn = match reserved {
        astore::Reserved::Turn(t) => t,
        other => {
            let _ = astore::delete_conversation(pg, conversation, WALLET).await;
            return fail(format!("Ask refused it: {other:?}")).await;
        }
    };
    // Every model call held against what the demo has left today, too.
    let (_, site_spent) = astore::site_used(pg, day).await?;
    let mut settings = ask.clone();
    settings.daily_usd = ask.daily_usd.min(site_spent + left);
    let t = Turn {
        wallet: WALLET.into(),
        conversation,
        turn,
        title,
        question: question.clone(),
        about: None,
        ip: "telegram:demo".into(),
        settings,
        // Asked as no wallet: no MATRIOSHKA, so never Wallet Forensics.
        held: 0.0,
        staked: 0.0,
    };
    let (tx, mut rx) = mpsc::channel::<Event>(256);
    tokio::spawn(engine::run(svc.clone(), c.clone(), t, tx, busy));
    let answer = tokio::time::timeout(WAIT, async {
        // Read to the stream's end, so the turn's spend is recorded before
        // it is measured below.
        let mut out = None;
        while let Some(e) = rx.recv().await {
            match e {
                Event::Answer(v) if out.is_none() => out = Some(Ok(v)),
                Event::Error { message, .. } if out.is_none() => out = Some(Err(message)),
                _ => {}
            }
        }
        out.unwrap_or_else(|| Err("the ask ended without an answer".to_string()))
    })
    .await;
    let cost = (store::ask_spend(pg, WALLET, start).await? - spent).max(0.0);
    let held = |why: String| async move {
        store::demo_finish(pg, id, "held", Some(turn), None, Some(&why), cost).await?;
        Ok::<_, anyhow::Error>(Outcome::Held(id, why))
    };
    let v = match answer {
        Ok(Ok(v)) => v,
        Ok(Err(why)) => return held(why).await,
        Err(_) => return held("no answer within 4 minutes".into()).await,
    };
    if v["held_back"].as_str().is_some_and(|h| !h.is_empty()) {
        return held("the answer was held back by its checks".into()).await;
    }
    if v["flagged"].as_array().is_some_and(|f| !f.is_empty()) {
        return held("some figures in the answer were flagged".into()).await;
    }
    if v["text"].as_str().is_none_or(|t| t.trim().is_empty()) {
        return held("the answer was empty".into()).await;
    }
    // Its share card: the same snapshot a holder's share makes.
    let Some(tt) = sstore::turn_to_share(pg, turn, WALLET).await? else {
        return held("the answer wasn't stored".into()).await;
    };
    let mut snap = match share::snapshot(&tt, WALLET, false) {
        Ok(s) => s,
        Err(r) => return held(r.words().to_string()).await,
    };
    // Drawn and stored through the name filter, as a holder's share is (TM-61).
    crate::community::names::scrub_json(&mut snap);
    if let Some(why) = screen(&snap) {
        return held(why).await;
    }
    let bytes = serde_json::to_vec(&snap)
        .map(|b| b.len())
        .unwrap_or(usize::MAX);
    let share_id = share::new_id();
    let row = match sstore::make_share(
        pg,
        &sstore::NewShare {
            id: &share_id,
            wallet: WALLET,
            turn,
            now,
            snapshot: &snap,
            bytes: bytes.min(i32::MAX as usize) as i32,
            cap: st.demo_per_day + 5,
        },
    )
    .await?
    {
        sstore::Made::New(r) | sstore::Made::Existing(r) => r,
        sstore::Made::Limit => return held("the demo's shares for today are made".into()).await,
    };
    let card = share::card_of(&row, &social::site_host(c));
    let png = {
        let _permit = c.social.drawing.acquire().await?;
        tokio::task::spawn_blocking(move || cards::share_png(&card)).await??
    };
    let png = Arc::new(png);
    c.social
        .keep_image(&format!("share:{}", row.id), png.clone());
    let site = social::site_url(c);
    let text = post_text(
        snap["question"].as_str().unwrap_or(&question),
        snap["headline"]["line"].as_str().unwrap_or(""),
        &format!("{site}/s/{}", row.id),
        &format!("{site}/#/ask"),
    );
    let text = crate::community::narratives_ui::attach::with_tags_before(
        text,
        "\nThe answer: ",
        &snap["tags"],
        post::MAX_POST,
    );
    let outcomes = post::post_all(
        svc,
        &ch.telegram_only(),
        "demo",
        &id.to_string(),
        &text,
        Some(png.as_slice()),
        now,
    )
    .await;
    match outcomes.iter().find(|o| o.channel == "telegram") {
        Some(o) if o.state == "sent" => {
            store::demo_finish(pg, id, "posted", Some(turn), Some(&row.id), None, cost).await?;
            Ok(Outcome::Posted(id, row.id))
        }
        o => {
            let why = o
                .map(|o| format!("{}: {}", o.state, o.detail.clone().unwrap_or_default()))
                .unwrap_or_else(|| "Telegram isn't set up".into());
            store::demo_finish(
                pg,
                id,
                "failed",
                Some(turn),
                Some(&row.id),
                Some(&why),
                cost,
            )
            .await?;
            Ok(Outcome::Failed(id, why))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// TM-62: an answer that names a coin, or says a word a post never
    /// says, is held; a coin-free factual answer passes.
    #[test]
    fn the_screen_holds_coins_promotion_and_insults() {
        let snap = |answer: &str| {
            serde_json::json!({"answer": answer, "headline": {"line": answer},
                               "evidence": [{"id": "e1", "kind": "graduates", "ref": null}]})
        };
        let ok = "Of 212 coins that graduated today, 141 (67%) are dead at an hour.";
        assert_eq!(screen(&snap(ok)), None);
        for bad in [
            "Of 212 graduates, $ROCK kept the most of its pool.",
            "The pool DyNSwFxkV2XroiAEvNC2CcXTCFCsofsRCT7YgZePJUXu kept 90%.",
            "Only 3 of today's graduates look safe.",
            "These are legit: 141 of 212 are alive.",
            "A real gem: it went 100x.",
            "Join @pumpcalls for more.",
            "Follow the brain for the best calls.",
            "Only an idiot would hold these.",
            "141 of them were a scam.",
            "More at t dot me slash calls.",
            "Its the OFFICIAL coin of the day.",
        ] {
            assert!(screen(&snap(bad)).is_some(), "{bad}");
        }
        // A lookup about one coin makes it a coin's answer.
        let mut one = snap(ok);
        one["evidence"][0]["ref"] =
            serde_json::json!("DyNSwFxkV2XroiAEvNC2CcXTCFCsofsRCT7YgZePJUXu");
        assert_eq!(screen(&one).as_deref(), Some("the answer names a coin"));
        // The owner's questions are coin-free too (the setting refuses others).
        assert!(names_a_coin("What happened to $WIF?"));
        assert!(names_a_coin(
            "Is DyNSwFxkV2XroiAEvNC2CcXTCFCsofsRCT7YgZePJUXu dead?"
        ));
        assert!(!names_a_coin("How many graduates cost $5 or less?"));
        let st = crate::settings::Settings::defaults();
        for q in st.strings("community.telegram.demo_questions") {
            assert!(!names_a_coin(&q), "{q}");
        }
        let k = "community.telegram.demo_questions";
        assert!(crate::settings::validate(k, &serde_json::json!(["What about $WIF?"])).is_err());
        assert!(crate::settings::validate(k, &serde_json::json!(["How many died today?"])).is_ok());
        // Ordinary words that contain a listed one pass.
        assert_eq!(
            screen(&snap(
                "Unsafeguarded pools joined later: 12 of 40 followed."
            )),
            None
        );
    }

    #[test]
    fn a_post_fits_with_its_links_whole() {
        let a = "https://pump-matrioshka.metavert.io/s/AbCdEfGhIjKlMnOpQrStUv";
        let k = "https://pump-matrioshka.metavert.io/#/ask";
        let t = post_text(
            "How many of today's PumpSwap graduates are already dead?",
            "Of 212 coins that graduated today, 141 (67%) are dead at an hour: under 10% of their starting SOL.",
            a,
            k,
        );
        assert!(
            t.chars().count() <= post::MAX_POST,
            "{} {t}",
            t.chars().count()
        );
        assert!(t.contains(a) && t.contains(k), "{t}");
        assert!(
            t.starts_with("How many of today's PumpSwap graduates are already dead?\n"),
            "{t}"
        );
        assert!(t.ends_with("Facts, not advice."));
        // A very long question and line are cut, never the links.
        let long = "word ".repeat(100);
        let t = post_text(&long, &long, a, k);
        assert!(t.chars().count() <= post::MAX_POST);
        assert!(t.contains(a) && t.contains(k));
        assert!(t.contains('…'));
        assert_eq!(fit("abc", 3), "abc");
        assert_eq!(fit("abcdef", 4), "abc…");
    }
}

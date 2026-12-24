//! The Telegram bot (migration 9016), on the
//! sharing's Telegram adapter (`social::post::Telegram`: the same key, the
//! same fixed host, the key never logged or put in an error).
//!
//! - `bot`: long polling (getUpdates; no inbound webhook). Commands `/check
//!   <mint>`, `/ask <question>` (a linked wallet's own Ask quota and answer
//!   checks), `/watch <mint>`, `/unwatch`, `/watches`, `/link <code>`,
//!   `/unlink`, `/help`. In groups only `/check` and `/help`. Every chat at
//!   most `community.telegram.chat_per_min` commands a minute.
//! - `link`: the site → bot linking flow: a signed-in wallet makes a code on
//!   the site (ten minutes, one use, kept only as a keyed hash) and sends
//!   `/link <code>` (or opens the bot's link with it) from a private chat.
//! - `deliver`: watchlist alerts by DM to linked chats.
//! - `demo`: the demo bot in the official channel (`TELEGRAM_CHAT_ID`): a
//!   real Ask answer asked as the brain every `community.telegram.demo_every_m`
//!   minutes, with its share card and an "ask your own" link, inside
//!   `community.telegram.demo_usd` a day; every post recorded (kind `demo`)
//!   so the owner can take it down. Live alerts and the Brain Brief go to the
//!   same channel through `social` already.
//! - `http`: the link page's routes.
//!
//! Off unless the owner turned posting on (`community.social.post`) AND the
//! bot's key exists (`TELEGRAM_BOT_TOKEN`; the demo also `TELEGRAM_CHAT_ID`)
//! AND the kind's own switch is on (`community.telegram.bot`,
//! `community.telegram.demo`; both off by default). Tests point the adapter
//! at a local fake (`MB_TELEGRAM_URL`), never the real API.

pub mod bot;
pub mod demo;
pub mod http;
pub mod link;
pub mod text;

use std::collections::{HashMap, VecDeque};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, RwLock};
use std::time::{Duration, Instant};

use chrono::{DateTime, Duration as Span, Utc};
use mb_store::community_watch as store;
use serde_json::{Value, json};

use super::Community;
use super::social::post::{BotError, Telegram};
use crate::Service;
use crate::settings::Settings;

pub const FORMAT: &str = "mb-telegram/1";
/// Messages sent at most this often across all chats (Telegram allows about
/// 30 a second).
pub const SEND_GAP: Duration = Duration::from_millis(40);
/// DMs sent in one pass at most.
pub const DMS_PER_PASS: i64 = 40;

/// The settings the bot runs under.
#[derive(Clone, Debug, PartialEq)]
pub struct TelegramSettings {
    /// `community.social.post`: the owner's switch for all posting.
    pub post: bool,
    pub bot: bool,
    pub chat_per_min: usize,
    /// Answers a minute in the official group, in all (TM-63).
    pub group_per_min: usize,
    pub demo: bool,
    pub demo_every_m: i64,
    pub demo_usd: f64,
    pub demo_per_day: i64,
    pub demo_questions: Vec<String>,
}

impl TelegramSettings {
    pub fn from_settings(st: &Settings) -> TelegramSettings {
        let on = |k: &str| st.get(k).as_bool() == Some(true);
        let usd = st.f64("community.telegram.demo_usd");
        TelegramSettings {
            post: on("community.social.post"),
            bot: on("community.telegram.bot"),
            chat_per_min: st.i64("community.telegram.chat_per_min").clamp(1, 60) as usize,
            group_per_min: st.i64("community.telegram.group_per_min").clamp(1, 60) as usize,
            demo: on("community.telegram.demo"),
            demo_every_m: st.i64("community.telegram.demo_every_m").max(15),
            demo_usd: if usd.is_finite() { usd.max(0.0) } else { 0.0 },
            demo_per_day: st.i64("community.telegram.demo_per_day").max(0),
            demo_questions: st.strings("community.telegram.demo_questions"),
        }
    }

    /// The settings now; off when they can't be read.
    pub async fn load(svc: &Service) -> TelegramSettings {
        match crate::settings::load(&svc.store.pg).await {
            Ok(st) => TelegramSettings::from_settings(&st),
            Err(e) => {
                tracing::warn!(error = %format!("{e:#}"), "telegram: reading the settings failed; off");
                TelegramSettings::from_settings(&Settings::defaults())
            }
        }
    }

    pub fn bot_on(&self) -> bool {
        self.post && self.bot
    }

    pub fn demo_on(&self) -> bool {
        self.post && self.demo
    }
}

/// What the bot keeps in memory: its own username (from getMe), each
/// person's and group's recent commands, when the last message went out,
/// whether it polls now and its last problem, the handlers running, and the
/// `/link` codes tried wrong.
pub struct State {
    pub(crate) username: RwLock<Option<String>>,
    chats: Mutex<HashMap<i64, VecDeque<Instant>>>,
    warned: Mutex<HashMap<i64, Instant>>,
    sent_at: tokio::sync::Mutex<Option<Instant>>,
    pub(crate) polling: AtomicBool,
    /// When, Telegram's status code (0: no answer) and its words.
    pub(crate) last_error: Mutex<Option<(DateTime<Utc>, u16, String)>>,
    /// Handlers running at once ([`bot::HANDLERS`]).
    pub(crate) handlers: Arc<tokio::sync::Semaphore>,
    /// Wrong `/link` codes: per chat, and in all ([`link::Tries`]).
    pub(crate) link_tries: Mutex<link::Tries>,
}

impl Default for State {
    fn default() -> State {
        State {
            username: RwLock::default(),
            chats: Mutex::default(),
            warned: Mutex::default(),
            sent_at: tokio::sync::Mutex::default(),
            polling: AtomicBool::default(),
            last_error: Mutex::default(),
            handlers: Arc::new(tokio::sync::Semaphore::new(bot::HANDLERS)),
            link_tries: Mutex::default(),
        }
    }
}

/// The most chats whose rates are remembered.
const CHATS_KEPT: usize = 20_000;

impl State {
    pub fn username(&self) -> Option<String> {
        self.username
            .read()
            .unwrap_or_else(|e| e.into_inner())
            .clone()
    }

    /// Counts a command from `chat` unless it sent `per_min` in the last
    /// minute.
    pub fn allow(&self, chat: i64, per_min: usize, now: Instant) -> bool {
        let mut m = self.chats.lock().unwrap_or_else(|e| e.into_inner());
        if m.len() >= CHATS_KEPT && !m.contains_key(&chat) {
            m.retain(|_, q| {
                q.back()
                    .is_some_and(|t| now.duration_since(*t) < Duration::from_secs(60))
            });
            if m.len() >= CHATS_KEPT {
                return false;
            }
        }
        let q = m.entry(chat).or_default();
        while q
            .front()
            .is_some_and(|t| now.duration_since(*t) >= Duration::from_secs(60))
        {
            q.pop_front();
        }
        if q.len() >= per_min {
            return false;
        }
        q.push_back(now);
        true
    }

    /// Whether to tell `chat` it is going too fast (once a minute at most).
    pub fn warn_once(&self, chat: i64, now: Instant) -> bool {
        let mut m = self.warned.lock().unwrap_or_else(|e| e.into_inner());
        m.retain(|_, t| now.duration_since(*t) < Duration::from_secs(60));
        if m.contains_key(&chat) {
            return false;
        }
        m.insert(chat, now);
        true
    }

    /// Waits for the next send's turn ([`SEND_GAP`] after the last).
    pub async fn pace(&self) {
        let mut last = self.sent_at.lock().await;
        if let Some(t) = *last {
            let wait = SEND_GAP.saturating_sub(t.elapsed());
            if !wait.is_zero() {
                tokio::time::sleep(wait).await;
            }
        }
        *last = Some(Instant::now());
    }

    pub(crate) fn set_error(&self, now: DateTime<Utc>, e: Option<String>) {
        *self.last_error.lock().unwrap_or_else(|e| e.into_inner()) = e.map(|e| (now, 0, e));
    }

    /// A failed poll: Telegram's status code and words.
    pub fn set_failure(&self, now: DateTime<Utc>, status: u16, words: &str) {
        *self.last_error.lock().unwrap_or_else(|e| e.into_inner()) =
            Some((now, status, words.to_string()));
    }

    /// The bot's state for the owner (threat model TM-64): whether it polls
    /// in this process, and its last problem with what it may mean (a 401
    /// is a refused key; a 409 is someone else reading the bot's updates).
    pub fn status(&self) -> Value {
        let last = self
            .last_error
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .clone();
        json!({
            "polling": self.polling.load(Ordering::Relaxed),
            "last_error": last.map(|(at, status, words)| json!({
                "at": at.timestamp_millis(),
                "status": status,
                "words": crate::community::ask::clean(&words, 200),
                "flag": flag(status),
            })),
        })
    }

    /// Tests: forget the rates and the username.
    #[doc(hidden)]
    pub fn forget(&self) {
        self.chats.lock().unwrap_or_else(|e| e.into_inner()).clear();
        self.warned
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .clear();
        *self.username.write().unwrap_or_else(|e| e.into_inner()) = None;
    }
}

/// What a polling failure's status may mean, for the owner (TM-64).
pub fn flag(status: u16) -> Option<&'static str> {
    match status {
        401 => Some(
            "Telegram refused the bot's key: it was revoked or is wrong. Make a new one with BotFather (/revoke), then set TELEGRAM_BOT_TOKEN again.",
        ),
        409 => Some(
            "Telegram says something else is reading the bot's messages (a webhook or another copy of the bot). If it isn't yours, the key may be in someone else's hands: revoke it with BotFather.",
        ),
        _ => None,
    }
}

/// Sends `text` to `chat` (plain text, link previews off): the message id.
pub async fn send(
    c: &Community,
    tg: &Telegram,
    http: &reqwest::Client,
    chat: i64,
    text: &str,
    reply_to: Option<i64>,
) -> Result<i64, BotError> {
    // Nothing the name filter hides goes out (decision H).
    let text: String = crate::community::names::scrub(text)
        .chars()
        .take(text::MAX_MESSAGE)
        .collect();
    let mut body = json!({"chat_id": chat, "text": text,
                          "link_preview_options": {"is_disabled": true}});
    if let Some(id) = reply_to {
        body["reply_parameters"] = json!({"message_id": id, "allow_sending_without_reply": true});
    }
    c.telegram.pace().await;
    let v = tg
        .call(http, "sendMessage", &body, Duration::from_secs(20))
        .await?;
    Ok(v["message_id"].as_i64().unwrap_or(0))
}

/// The bot as the site shows it: on or off (in words), its username and
/// link. Never a key.
pub async fn bot_info(svc: &Service, c: &Community) -> Value {
    let st = TelegramSettings::load(svc).await;
    let configured = c.social.channels().telegram.is_some();
    let on = st.bot_on() && configured;
    let username = c.telegram.username();
    json!({
        "on": on,
        "username": username,
        "link": username.as_ref().map(|u| format!("https://t.me/{u}")),
        "why": (!on).then_some("The Telegram bot is off for now."),
    })
}

/// Sends the watchlist alerts made in the last hour by DM to linked chats:
/// how many went out. Alerts of a wallet with no link, or while the bot is
/// off, are marked as not sent; a refusal (the holder blocked the bot)
/// pauses that chat's DMs until the holder writes to the bot again.
pub async fn deliver(svc: &Service, c: &Community, now: DateTime<Utc>) -> usize {
    let pg = &svc.store.pg;
    let due = match store::dm_due(pg, now - super::watch::job::DM_FRESH, DMS_PER_PASS).await {
        Ok(d) => d,
        Err(e) => {
            tracing::warn!(error = %format!("{e:#}"), "telegram: reading the DMs due failed");
            return 0;
        }
    };
    if due.is_empty() {
        return 0;
    }
    let st = TelegramSettings::load(svc).await;
    let ch = c.social.channels();
    let tg = ch.telegram.clone().filter(|_| st.bot_on());
    let site = super::social::site_url(c);
    let mut sent = 0;
    for d in due {
        let state = match (&tg, d.chat_id) {
            (_, None) => "unlinked",
            (None, Some(_)) => "off",
            (Some(_), Some(_)) if d.paused => "off",
            (Some(tg), Some(chat)) => {
                let msg = text::dm(&d.words, &d.mint, &site);
                match send(c, tg, ch.http(), chat, &msg, None).await {
                    Ok(_) => {
                        sent += 1;
                        "sent"
                    }
                    Err(e) if e.status == 429 => {
                        // Telegram asked to wait: the rest go next pass.
                        tracing::info!(retry_after = ?e.retry_after, "telegram: DMs slowed down");
                        break;
                    }
                    Err(e) => {
                        if e.status == 403 || e.status == 400 {
                            let _ = store::pause_dm(pg, chat, &e.words, now).await;
                        }
                        tracing::info!(why = %e.words, "telegram: a DM wasn't sent");
                        "failed"
                    }
                }
            }
        };
        if let Err(e) = store::set_dm(pg, d.id, state, now).await {
            tracing::warn!(error = %format!("{e:#}"), "telegram: recording a DM failed");
        }
    }
    sent
}

/// The brain's hook (`spawn_jobs`): the bot's polling and the demo bot.
pub fn start(svc: &Service, c: &Arc<Community>) {
    bot::start(svc, c);
    demo::start(svc, c);
}

/// How long until `t` plus `every` (zero when past).
pub fn until(t: Option<DateTime<Utc>>, every: Span, now: DateTime<Utc>) -> Span {
    match t {
        Some(t) if t + every > now => t + every - now,
        _ => Span::zero(),
    }
}

/// Whether the bot polls in this process now (the owner's status).
pub fn polling(c: &Community) -> bool {
    c.telegram.polling.load(Ordering::Relaxed)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn off_until_posting_and_its_own_switch_are_on() {
        let mut st = Settings::defaults();
        let t = TelegramSettings::from_settings(&st);
        assert!(!t.bot_on() && !t.demo_on());
        assert_eq!(t.demo_every_m, 90);
        assert_eq!(t.demo_per_day, 16);
        assert_eq!(t.chat_per_min, 6);
        assert_eq!(t.group_per_min, 1);
        assert_eq!(t.demo_questions.len(), 8);
        st.values
            .insert("community.telegram.bot".into(), json!(true));
        assert!(!TelegramSettings::from_settings(&st).bot_on());
        st.values
            .insert("community.social.post".into(), json!(true));
        let t = TelegramSettings::from_settings(&st);
        assert!(t.bot_on() && !t.demo_on());
    }

    #[test]
    fn a_chat_gets_its_commands_a_minute() {
        let s = State::default();
        let t0 = Instant::now();
        for _ in 0..3 {
            assert!(s.allow(7, 3, t0));
        }
        assert!(!s.allow(7, 3, t0));
        // Another chat is its own.
        assert!(s.allow(8, 3, t0));
        // A minute on, again.
        assert!(s.allow(7, 3, t0 + Duration::from_secs(61)));
        assert!(s.warn_once(7, t0));
        assert!(!s.warn_once(7, t0 + Duration::from_secs(10)));
        assert!(s.warn_once(7, t0 + Duration::from_secs(61)));
    }

    /// TM-64: the owner sees whether the bot polls and its last problem,
    /// with a 401 and a 409 said in words.
    #[test]
    fn the_owner_status_flags_a_refused_or_stolen_key() {
        let s = State::default();
        let now = DateTime::from_timestamp(1_797_600_000, 0).unwrap();
        assert_eq!(s.status(), json!({"polling": false, "last_error": null}));
        s.polling.store(true, Ordering::Relaxed);
        s.set_failure(now, 409, "Conflict: terminated by other getUpdates request");
        let v = s.status();
        assert_eq!(v["polling"], true);
        assert_eq!(v["last_error"]["status"], 409);
        assert!(
            v["last_error"]["flag"]
                .as_str()
                .unwrap()
                .contains("someone else")
        );
        s.set_failure(now, 401, "Unauthorized");
        assert!(
            s.status()["last_error"]["flag"]
                .as_str()
                .unwrap()
                .contains("revoked")
        );
        s.set_failure(now, 502, "Bad Gateway");
        assert!(s.status()["last_error"]["flag"].is_null());
        s.set_error(now, None);
        assert!(s.status()["last_error"].is_null());
    }

    /// TM-63: handlers run at most HANDLERS at once.
    #[tokio::test]
    async fn handlers_are_bounded() {
        let s = State::default();
        let mut held = vec![];
        for _ in 0..bot::HANDLERS {
            held.push(s.handlers.clone().try_acquire_owned().unwrap());
        }
        assert!(s.handlers.clone().try_acquire_owned().is_err());
        held.pop();
        assert!(s.handlers.clone().try_acquire_owned().is_ok());
    }

    #[test]
    fn waits_are_counted_from_the_last_run() {
        let now = DateTime::from_timestamp(1_797_600_000, 0).unwrap();
        assert_eq!(until(None, Span::minutes(90), now), Span::zero());
        assert_eq!(
            until(Some(now - Span::minutes(30)), Span::minutes(90), now),
            Span::minutes(60)
        );
        assert_eq!(
            until(Some(now - Span::minutes(100)), Span::minutes(90), now),
            Span::zero()
        );
    }
}

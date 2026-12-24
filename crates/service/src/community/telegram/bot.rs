//! The bot's long polling and its commands. One getUpdates at a time
//! (Telegram holds it open up to [`POLL_S`] seconds); the offset is stored
//! before a message is handled, so a restart never handles one twice. Each
//! command runs in its own task (an ask takes a while), at most
//! [`HANDLERS`] at once. Messages older than [`STALE`] (the bot was off) are
//! skipped without an answer. Messages from bots, edits and channel posts
//! are never read.
//!
//! Floods (threat model TM-63): in groups the bot answers only in the
//! official chat (`TELEGRAM_CHAT_ID`); each person may send
//! `community.telegram.chat_per_min` commands a minute wherever they write,
//! and the official chat gets at most `community.telegram.group_per_min`
//! answers a minute in all. Those counts are taken in memory before any database work.

use std::sync::Arc;
use std::sync::atomic::Ordering;
use std::time::{Duration, Instant};

use chrono::{DateTime, Duration as Span};
use mb_store::community as cstore;
use mb_store::community_watch as store;
use serde_json::{Value, json};
use tokio::sync::mpsc;

use super::{TelegramSettings, link, send, text};
use crate::Service;
use crate::community::ask::engine::{self, Event};
use crate::community::social::post::{BotError, Telegram};
use crate::community::{Community, check, watch};

/// How long Telegram holds a getUpdates open.
pub const POLL_S: u64 = 25;
/// Messages older than this when read are skipped.
pub const STALE: Span = Span::minutes(15);
/// The longest an ask's answer is waited for.
pub const ASK_WAIT: Duration = Duration::from_secs(240);
/// Messages handled at once at most.
pub const HANDLERS: usize = 8;

pub fn start(svc: &Service, c: &Arc<Community>) {
    let (svc, c) = (svc.clone(), c.clone());
    tokio::spawn(async move {
        tokio::time::sleep(Duration::from_secs(20)).await;
        let mut backoff = Duration::from_secs(5);
        loop {
            let st = TelegramSettings::load(&svc).await;
            let ch = c.social.channels();
            let tg = match ch.telegram.clone() {
                Some(t) if st.bot_on() => t,
                _ => {
                    c.telegram.polling.store(false, Ordering::Relaxed);
                    tokio::time::sleep(Duration::from_secs(30)).await;
                    continue;
                }
            };
            c.telegram.polling.store(true, Ordering::Relaxed);
            match poll(&svc, &c, &tg, ch.http(), POLL_S, true).await {
                Ok(_) => {
                    backoff = Duration::from_secs(5);
                    c.telegram.set_error(c.now(), None);
                }
                Err(e) => {
                    tracing::warn!(why = %e.words, status = e.status, "telegram: polling failed");
                    c.telegram.set_failure(c.now(), e.status, &e.words);
                    let wait = e
                        .retry_after
                        .map(Duration::from_secs)
                        .unwrap_or(backoff)
                        .min(Duration::from_secs(300));
                    tokio::time::sleep(wait).await;
                    backoff = (backoff * 2).min(Duration::from_secs(300));
                }
            }
        }
    });
}

/// One getUpdates (held open `timeout_s`) and its messages handled: how many
/// updates came. With `spawn` each command runs in its own task; without
/// (tests) they run in turn before this returns.
pub async fn poll(
    svc: &Service,
    c: &Arc<Community>,
    tg: &Telegram,
    http: &reqwest::Client,
    timeout_s: u64,
    spawn: bool,
) -> Result<usize, BotError> {
    let pg = &svc.store.pg;
    if c.telegram.username().is_none() {
        let me = tg
            .call(http, "getMe", &json!({}), Duration::from_secs(20))
            .await?;
        if let Some(u) = me["username"].as_str() {
            let u = crate::community::ask::clean(u, 40);
            *c.telegram
                .username
                .write()
                .unwrap_or_else(|e| e.into_inner()) = Some(u);
        }
    }
    let offset: Option<i64> = cstore::cursor(pg, "telegram.offset")
        .await
        .ok()
        .flatten()
        .and_then(|v| v.parse().ok());
    let mut body = json!({"timeout": timeout_s, "allowed_updates": ["message"], "limit": 50});
    if let Some(o) = offset {
        body["offset"] = json!(o);
    }
    let updates = tg
        .call(
            http,
            "getUpdates",
            &body,
            Duration::from_secs(timeout_s + 15),
        )
        .await?;
    let list = updates.as_array().cloned().unwrap_or_default();
    // The settings once a poll, so a message's rate is counted before any
    // database work.
    let st = TelegramSettings::load(svc).await;
    for u in &list {
        let Some(id) = u["update_id"].as_i64() else {
            continue;
        };
        if let Err(e) = cstore::set_cursor(pg, "telegram.offset", &(id + 1).to_string()).await {
            tracing::warn!(error = %format!("{e:#}"), "telegram: storing the offset failed");
            return Err(BotError {
                status: 0,
                words: "the brain couldn't store where it read up to".into(),
                retry_after: None,
            });
        }
        let Some(m) = Message::of(&u["message"]) else {
            continue;
        };
        let job = handle(
            svc.clone(),
            c.clone(),
            tg.clone(),
            http.clone(),
            st.clone(),
            m,
        );
        if spawn {
            // At most HANDLERS at once: past that, reading waits.
            let Ok(permit) = c.telegram.handlers.clone().acquire_owned().await else {
                continue;
            };
            tokio::spawn(async move {
                job.await;
                drop(permit);
            });
        } else {
            job.await;
        }
    }
    Ok(list.len())
}

/// A message the bot reads.
#[derive(Clone, Debug, PartialEq)]
pub struct Message {
    pub id: i64,
    pub chat: i64,
    /// Who wrote it (Telegram's user id).
    pub from: i64,
    pub private: bool,
    pub username: Option<String>,
    /// The group's public @name, if it has one.
    pub chat_username: Option<String>,
    pub date: i64,
    pub text: String,
}

impl Message {
    /// A text message from a person in a private chat or a group (never a
    /// bot's, never a channel post).
    pub fn of(m: &Value) -> Option<Message> {
        if m["from"]["is_bot"] == true || m["from"].is_null() {
            return None;
        }
        let kind = m["chat"]["type"].as_str()?;
        if !matches!(kind, "private" | "group" | "supergroup") {
            return None;
        }
        Some(Message {
            id: m["message_id"].as_i64()?,
            chat: m["chat"]["id"].as_i64()?,
            from: m["from"]["id"].as_i64()?,
            private: kind == "private",
            username: m["from"]["username"].as_str().map(String::from),
            chat_username: m["chat"]["username"].as_str().map(String::from),
            date: m["date"].as_i64().unwrap_or(0),
            text: m["text"].as_str()?.to_string(),
        })
    }

    /// Whether this is the official chat (`TELEGRAM_CHAT_ID`: its numeric
    /// id, or its @name).
    pub fn in_chat(&self, official: &str) -> bool {
        let official = official.trim();
        match official.parse::<i64>() {
            Ok(id) => id == self.chat,
            Err(_) => {
                let name = official.trim_start_matches('@');
                !name.is_empty()
                    && self
                        .chat_username
                        .as_deref()
                        .is_some_and(|u| u.eq_ignore_ascii_case(name))
            }
        }
    }
}

/// A command, its argument and whether it named this bot: `/check@MyBot
/// abc` → ("check", "abc", true). `None` when the text isn't a command, or
/// names another bot.
pub fn command(text: &str, me: Option<&str>) -> Option<(String, String, bool)> {
    let t = text.trim();
    let rest = t.strip_prefix('/')?;
    let (head, arg) = match rest.split_once(char::is_whitespace) {
        Some((h, a)) => (h, a.trim()),
        None => (rest, ""),
    };
    let (name, to) = match head.split_once('@') {
        Some((n, b)) => (n, Some(b)),
        None => (head, None),
    };
    if let (Some(to), Some(me)) = (to, me)
        && !to.eq_ignore_ascii_case(me)
    {
        return None;
    }
    if name.is_empty()
        || name.len() > 32
        || !name.chars().all(|c| c.is_ascii_alphanumeric() || c == '_')
    {
        return None;
    }
    Some((name.to_ascii_lowercase(), arg.to_string(), to.is_some()))
}

/// What one message comes to. Everything before the rate counts is read
/// from the message and memory only (TM-63).
async fn handle(
    svc: Service,
    c: Arc<Community>,
    tg: Telegram,
    http: reqwest::Client,
    st: TelegramSettings,
    m: Message,
) {
    let pg = &svc.store.pg;
    let now = c.now();
    if DateTime::from_timestamp(m.date, 0).is_some_and(|t| now - t > STALE) {
        return;
    }
    let me = c.telegram.username();
    let reply = |t: String| {
        let (c, tg, http) = (c.clone(), tg.clone(), http.clone());
        async move {
            if let Err(e) = send(&c, &tg, &http, m.chat, &t, Some(m.id)).await {
                tracing::info!(why = %e.words, "telegram: a reply wasn't sent");
            }
        }
    };
    let parsed = command(&m.text, me.as_deref());
    if !m.private {
        // In groups: only the official chat, and in it only /check and
        // /help or a command that names this bot (other bots may answer to
        // the same words).
        let Some((cmd, _, named)) = &parsed else {
            return;
        };
        if !m.in_chat(tg.chat()) || (!named && !matches!(cmd.as_str(), "check" | "help")) {
            return;
        }
    }
    let t = Instant::now();
    if !c.telegram.allow(m.from, st.chat_per_min, t) {
        if c.telegram.warn_once(m.from, t) && m.private {
            reply(text::TOO_FAST.into()).await;
        }
        return;
    }
    if !m.private && !c.telegram.allow(m.chat, st.group_per_min, t) {
        return;
    }
    if m.private {
        // Writing to the bot again resumes DMs Telegram refused before.
        let _ = store::resume_dm(pg, m.chat).await;
    }
    let site = crate::community::social::site_url(&c);
    let Some((cmd, arg, _)) = parsed else {
        reply(text::NOT_COMMAND.into()).await;
        return;
    };
    let private_cmd = matches!(
        cmd.as_str(),
        "ask" | "watch" | "unwatch" | "watches" | "link" | "unlink" | "private"
    );
    if private_cmd && !m.private {
        reply(text::private_only(me.as_deref())).await;
        return;
    }
    let out: String = match cmd.as_str() {
        // A code links only a private chat (never a group: its alerts would go there).
        "start" if m.private && link::normalize(&arg).is_some() => {
            do_link(&svc, &c, &tg, &http, &m, &arg, &site).await
        }
        "start" | "help" => crate::community::site::tok(&text::help(m.private, &site)),
        "check" => do_check(&svc, &c, &m, &arg, &site).await,
        "ask" => {
            do_ask(&svc, &c, &tg, &http, &m, &arg, &site).await;
            return;
        }
        "watch" => do_watch(&svc, &c, &m, &arg, &site).await,
        "unwatch" => do_unwatch(&svc, &m, &arg, &site).await,
        "watches" => do_watches(&svc, &m, &site).await,
        "link" => do_link(&svc, &c, &tg, &http, &m, &arg, &site).await,
        "unlink" => match store::unlink_chat(pg, m.chat).await {
            Ok(Some(_)) => {
                let _ = link::set_private_reads(&svc, m.chat, None).await;
                text::UNLINKED.into()
            }
            Ok(None) => text::NOT_LINKED.into(),
            Err(e) => internal(e),
        },
        "private" => do_private(&svc, &m, &arg, &site).await,
        _ => text::UNKNOWN.into(),
    };
    reply(out).await;
}

fn internal(e: anyhow::Error) -> String {
    tracing::warn!(error = %format!("{e:#}"), "telegram: a command failed");
    "Something went wrong inside the brain. Try again in a minute.".into()
}

/// The wallet linked to this chat.
async fn wallet_of(svc: &Service, m: &Message) -> anyhow::Result<Option<String>> {
    Ok(store::link_of_chat(&svc.store.pg, m.chat)
        .await?
        .map(|l| l.wallet))
}

async fn do_link(
    svc: &Service,
    c: &Community,
    tg: &Telegram,
    http: &reqwest::Client,
    m: &Message,
    arg: &str,
    site: &str,
) -> String {
    match link::redeem(svc, c, arg, m.chat, m.username.as_deref()).await {
        Ok(link::Redeemed::Linked { wallet, replaced }) => {
            // The chat it was linked to before is told (TM-65).
            if let Some(old) = replaced {
                let words = text::link_replaced(&wallet, m.username.as_deref(), site);
                if let Err(e) = send(c, tg, http, old, &words, None).await {
                    tracing::info!(why = %e.words, "telegram: a replaced link's chat wasn't told");
                }
            }
            text::linked(&wallet)
        }
        Ok(link::Redeemed::Wrong) => text::bad_code(site),
        Ok(link::Redeemed::Locked) => text::LINK_LOCKED.into(),
        Err(e) => internal(e),
    }
}

/// `/private on|off`: whether this chat's asks may read the linked wallet's
/// own coins, trades and holding (off until turned on; TM-65).
async fn do_private(svc: &Service, m: &Message, arg: &str, site: &str) -> String {
    let wallet = match wallet_of(svc, m).await {
        Ok(Some(w)) => w,
        Ok(None) => return text::link_first(site),
        Err(e) => return internal(e),
    };
    let on = match arg.trim().to_ascii_lowercase().as_str() {
        "on" => true,
        "off" => false,
        _ => {
            let now = link::private_reads(svc, m.chat, &wallet).await;
            return text::private_state(now);
        }
    };
    match link::set_private_reads(svc, m.chat, on.then_some(wallet.as_str())).await {
        Ok(()) => text::private_state(on),
        Err(e) => internal(e),
    }
}

async fn do_check(svc: &Service, c: &Community, m: &Message, arg: &str, site: &str) -> String {
    let arg = arg.split_whitespace().next().unwrap_or("");
    if arg.is_empty() {
        return "Send /check followed by the coin's mint address.".into();
    }
    // Each chat counts as one visitor for the checks' own limits.
    match check::check(svc, c, &format!("telegram:{}", m.chat), arg, None).await {
        Ok(mut v) => {
            crate::community::substance::views::coin_class(svc, &mut v).await;
            text::check(&v, site)
        }
        Err(e) => e.words().to_string(),
    }
}

async fn do_watch(svc: &Service, c: &Community, m: &Message, arg: &str, site: &str) -> String {
    let wallet = match wallet_of(svc, m).await {
        Ok(Some(w)) => w,
        Ok(None) => return text::link_first(site),
        Err(e) => return internal(e),
    };
    let arg = arg.split_whitespace().next().unwrap_or("");
    if arg.is_empty() {
        return "Send /watch followed by the coin's mint address.".into();
    }
    match watch::add(svc, c, &wallet, arg).await {
        Ok((coin, new)) => {
            let name = text::coin(coin.symbol.as_deref(), &coin.mint);
            let n = store::watchlist(&svc.store.pg, &wallet)
                .await
                .map(|l| l.len())
                .unwrap_or(0);
            if new {
                format!(
                    "Watching {name} ({n} on your watchlist). Alerts about it will come here.\n{site}/#/watch"
                )
            } else {
                format!("{name} is on your watchlist already.")
            }
        }
        Err(r) => r.words.replace("#/check", &format!("{site}/#/check")),
    }
}

async fn do_unwatch(svc: &Service, m: &Message, arg: &str, site: &str) -> String {
    let pg = &svc.store.pg;
    let wallet = match wallet_of(svc, m).await {
        Ok(Some(w)) => w,
        Ok(None) => return text::link_first(site),
        Err(e) => return internal(e),
    };
    let arg = arg.split_whitespace().next().unwrap_or("");
    let list = match store::watchlist(pg, &wallet).await {
        Ok(l) => l,
        Err(e) => return internal(e),
    };
    // A number from /watches, or the coin's address.
    let target = match arg.parse::<usize>() {
        Ok(n) if n >= 1 && n <= list.len() => list[n - 1].mint.clone(),
        Ok(_) => return "There's no coin with that number. Send /watches to see them.".into(),
        Err(_) if arg.is_empty() => {
            return "Send /unwatch followed by the coin's mint, or its number from /watches."
                .into();
        }
        Err(_) => arg.to_string(),
    };
    match store::remove_watch(pg, &wallet, &target).await {
        Ok(Some(mint)) => {
            let sym = list
                .iter()
                .find(|w| w.mint == mint)
                .and_then(|w| w.symbol.clone());
            format!("Stopped watching {}.", text::coin(sym.as_deref(), &mint))
        }
        Ok(None) => "That coin isn't on your watchlist.".into(),
        Err(e) => internal(e),
    }
}

async fn do_watches(svc: &Service, m: &Message, site: &str) -> String {
    let wallet = match wallet_of(svc, m).await {
        Ok(Some(w)) => w,
        Ok(None) => return text::link_first(site),
        Err(e) => return internal(e),
    };
    let coins = match watch::list(svc, &wallet).await {
        Ok(c) => c,
        Err(e) => return internal(e),
    };
    if coins.is_empty() {
        return format!(
            "Your watchlist is empty. Add a coin with /watch <mint>, or at {site}/#/watch."
        );
    }
    let mut out = vec!["Your watchlist:".to_string()];
    for (i, w) in coins.iter().enumerate() {
        let name = text::coin(w["symbol"].as_str(), w["mint"].as_str().unwrap_or(""));
        let kept = match (
            w["latest"]["kept_pct"].as_f64(),
            w["latest"]["stage"].as_str(),
        ) {
            (Some(k), Some(s)) => format!(" · kept {k}% of its pool's SOL at the {s} look"),
            _ => String::new(),
        };
        out.push(format!("{}. {name}{kept}", i + 1));
    }
    out.push(format!(
        "\n/unwatch <number> takes one off. All of it: {site}/#/watch"
    ));
    out.join("\n")
}

/// `/ask`: the linked wallet asks, through every check the site's asks go
/// through; the answer comes back as a reply when it's done.
async fn do_ask(
    svc: &Service,
    c: &Arc<Community>,
    tg: &Telegram,
    http: &reqwest::Client,
    m: &Message,
    question: &str,
    site: &str,
) {
    let say = |t: String| async move {
        if let Err(e) = send(c, tg, http, m.chat, &t, Some(m.id)).await {
            tracing::info!(why = %e.words, "telegram: a reply wasn't sent");
        }
    };
    let wallet = match wallet_of(svc, m).await {
        Ok(Some(w)) => w,
        Ok(None) => return say(text::link_first(site)).await,
        Err(e) => return say(internal(e)).await,
    };
    if question.trim().is_empty() {
        return say("Send /ask followed by your question.".into()).await;
    }
    let (t, busy) = match crate::community::ask::http::begin(
        svc,
        c,
        wallet,
        question,
        None,
        None,
        format!("telegram:{}", m.chat),
    )
    .await
    {
        Ok(v) => v,
        Err(r) => return say(r.words).await,
    };
    let _ = tg
        .call(
            http,
            "sendChatAction",
            &json!({"chat_id": m.chat, "action": "typing"}),
            Duration::from_secs(10),
        )
        .await;
    let (tx, mut rx) = mpsc::channel::<Event>(256);
    tokio::spawn(engine::run(svc.clone(), c.clone(), t, tx, busy));
    let out = tokio::time::timeout(ASK_WAIT, async {
        // Read to the stream's end: the turn is recorded and the wallet's
        // ask freed by then, so a next /ask isn't told one is running.
        let mut out = None;
        while let Some(e) = rx.recv().await {
            match e {
                Event::Answer(v) if out.is_none() => out = Some(text::answer(&v, site)),
                Event::Error { message, .. } if out.is_none() => out = Some(message),
                _ => {}
            }
        }
        out
    })
    .await;
    let reply = match out {
        Ok(Some(t)) => t,
        Ok(None) => text::ASK_TIMEOUT.to_string(),
        Err(_) => text::ASK_TIMEOUT.to_string(),
    };
    say(reply).await;
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn commands_are_read_and_others_bots_left_alone() {
        assert_eq!(
            command("/check abc", Some("MatBot")),
            Some(("check".into(), "abc".into(), false))
        );
        assert_eq!(
            command("/Check@matbot  abc  ", Some("MatBot")),
            Some(("check".into(), "abc".into(), true))
        );
        assert_eq!(command("/check@OtherBot abc", Some("MatBot")), None);
        assert_eq!(command("hello", Some("MatBot")), None);
        assert_eq!(command("/", None), None);
        assert_eq!(command("/a-b", None), None);
        assert_eq!(
            command("/ask what's up\nwith this?", None),
            Some(("ask".into(), "what's up\nwith this?".into(), false))
        );
        assert_eq!(
            command("/watches", None),
            Some(("watches".into(), "".into(), false))
        );
    }

    #[test]
    fn only_people_s_text_in_chats_and_groups_is_read() {
        let m = json!({"message_id": 5, "date": 1, "text": "/help",
                       "chat": {"id": 42, "type": "private"}, "from": {"id": 42, "is_bot": false, "username": "jo"}});
        let got = Message::of(&m).unwrap();
        assert_eq!(
            (got.chat, got.private, got.username.as_deref()),
            (42, true, Some("jo"))
        );
        let mut bot = m.clone();
        bot["from"]["is_bot"] = json!(true);
        assert_eq!(Message::of(&bot), None);
        let mut chan = m.clone();
        chan["chat"]["type"] = json!("channel");
        assert_eq!(Message::of(&chan), None);
        let mut group = m.clone();
        group["chat"] = json!({"id": -100, "type": "supergroup", "username": "Matrioshka_Brain"});
        group["from"]["id"] = json!(77);
        let g = Message::of(&group).unwrap();
        assert!(!g.private);
        assert_eq!((g.chat, g.from), (-100, 77));
        // The official chat, by its id or its @name; never another group.
        assert!(g.in_chat("-100") && g.in_chat("@matrioshka_brain"));
        assert!(!g.in_chat("-101") && !g.in_chat("@other") && !g.in_chat("@") && !g.in_chat(""));
        let mut photo = m.clone();
        photo.as_object_mut().unwrap().remove("text");
        assert_eq!(Message::of(&photo), None);
    }
}

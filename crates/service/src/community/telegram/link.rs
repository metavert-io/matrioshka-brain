//! Linking a wallet to a Telegram chat: the signed-in wallet makes a code
//! on the site (POST /api/community/telegram/code), then sends `/link
//! <code>` to the bot from a private chat (or opens the bot's link, which
//! sends `/start <code>`). A code is [`LEN`] characters from an alphabet
//! with no look-alikes (32 letters and digits: about 10¹² codes), valid for
//! [`TTL`], used once, at most [`PER_DAY`] made a wallet a UTC day, and
//! stored only as an HMAC of the community secret, so the database never
//! holds one that works. One wallet ↔ one chat: linking again replaces the
//! old link, and the chat it replaced is told; `/unlink` (or the site)
//! removes it.
//!
//! Codes are bearer secrets (threat model TM-65), so wrong ones are
//! counted: a chat gets [`WRONG_PER_CHAT`] an hour, all chats together
//! [`WRONG_IN_ALL`]; past either, codes aren't tried until the hour has
//! passed. A linked chat's asks don't read the wallet's own coins, trades or
//! holding (`my_bags`, `my_trades`, `exit_math` with `pct`) until the holder
//! turns that on in the chat (`/private on`, [`private_reads`]).

use std::collections::{HashMap, VecDeque};
use std::time::{Duration, Instant};

use chrono::{DateTime, Duration as Span, Utc};
use hmac::{Hmac, Mac};
use mb_store::community as cstore;
use mb_store::community_watch as store;
use serde_json::Value;
use sha2::Sha256;

use crate::Service;
use crate::community::Community;

/// Wrong codes a chat may send an hour.
pub const WRONG_PER_CHAT: usize = 5;
/// Wrong codes all chats together may send an hour.
pub const WRONG_IN_ALL: usize = 200;
const HOUR: Duration = Duration::from_secs(3600);

/// Wrong codes in the last hour: per chat, and in all.
#[derive(Default)]
pub struct Tries {
    chats: HashMap<i64, VecDeque<Instant>>,
    all: VecDeque<Instant>,
}

impl Tries {
    fn prune(&mut self, now: Instant) {
        let old = |t: &Instant| now.duration_since(*t) >= HOUR;
        while self.all.front().is_some_and(old) {
            self.all.pop_front();
        }
        self.chats.retain(|_, q| {
            while q.front().is_some_and(old) {
                q.pop_front();
            }
            !q.is_empty()
        });
    }

    /// Whether `chat` may try a code now.
    pub fn may_try(&mut self, chat: i64, now: Instant) -> bool {
        self.prune(now);
        self.all.len() < WRONG_IN_ALL
            && self
                .chats
                .get(&chat)
                .is_none_or(|q| q.len() < WRONG_PER_CHAT)
    }

    /// Counts a wrong code from `chat`.
    pub fn wrong(&mut self, chat: i64, now: Instant) {
        self.all.push_back(now);
        self.chats.entry(chat).or_default().push_back(now);
    }
}

/// The lookups that read the asking wallet's own coins, trades or holding.
pub fn private_lookup(name: &str, input: &Value) -> bool {
    matches!(name, "my_bags" | "my_trades") || (name == "exit_math" && !input["pct"].is_null())
}

fn private_key(chat: i64) -> String {
    format!("telegram.private.{chat}")
}

/// Whether the holder turned on wallet lookups in `chat` for `wallet` (the
/// wallet linked when they did; a new link turns them off).
pub async fn private_reads(svc: &Service, chat: i64, wallet: &str) -> bool {
    cstore::cursor(&svc.store.pg, &private_key(chat))
        .await
        .ok()
        .flatten()
        .is_some_and(|w| !w.is_empty() && w == wallet)
}

/// Turns wallet lookups on or off in `chat` for `wallet`.
pub async fn set_private_reads(
    svc: &Service,
    chat: i64,
    wallet: Option<&str>,
) -> anyhow::Result<()> {
    cstore::set_cursor(&svc.store.pg, &private_key(chat), wallet.unwrap_or("")).await
}

/// A lookup an ask from Telegram may not run: wallet lookups in a chat that
/// hasn't turned them on (`ip` is the ask's `telegram:<chat>`). The words
/// say how to turn them on.
pub async fn private_refused(
    svc: &Service,
    ip: &str,
    wallet: &str,
    name: &str,
    input: &Value,
) -> Option<String> {
    let chat = ip.strip_prefix("telegram:")?;
    if !private_lookup(name, input) {
        return None;
    }
    let on = match chat.parse::<i64>() {
        Ok(chat) => private_reads(svc, chat, wallet).await,
        Err(_) => false,
    };
    (!on).then(|| {
        "Asked from Telegram, the brain doesn't read this wallet's own coins, trades or holding unless the holder sends /private on in the chat. Say so, and answer without them.".to_string()
    })
}

pub const LEN: usize = 8;
pub const ALPHABET: &[u8] = b"ABCDEFGHJKLMNPQRSTUVWXYZ23456789";
pub const TTL: Span = Span::minutes(10);
pub const PER_DAY: i64 = 10;

/// A new random code.
pub fn new_code() -> String {
    (0..LEN)
        .map(|_| ALPHABET[(rand::random::<u8>() as usize) % ALPHABET.len()] as char)
        .collect()
}

/// A code as typed (any case, spaces or a dash between its halves) in its
/// one form, or `None` when it can't be one.
pub fn normalize(s: &str) -> Option<String> {
    let c: String = s
        .chars()
        .filter(|c| !c.is_whitespace() && *c != '-')
        .flat_map(|c| c.to_uppercase())
        .collect();
    (c.len() == LEN && c.bytes().all(|b| ALPHABET.contains(&b))).then_some(c)
}

/// A code as the site shows it: "ABCD-EFGH".
pub fn shown(code: &str) -> String {
    if code.len() == LEN {
        format!("{}-{}", &code[..LEN / 2], &code[LEN / 2..])
    } else {
        code.to_string()
    }
}

/// The stored form of a code: HMAC-SHA256 under the community secret.
pub fn hash(secret: &[u8], code: &str) -> Vec<u8> {
    let mut mac = Hmac::<Sha256>::new_from_slice(secret).expect("any key length");
    mac.update(b"telegram-link:");
    mac.update(code.as_bytes());
    mac.finalize().into_bytes().to_vec()
}

/// A new code for `wallet`, stored: (the code, when it expires), or `None`
/// when the wallet made [`PER_DAY`] today.
pub async fn make(
    svc: &Service,
    c: &Community,
    wallet: &str,
) -> anyhow::Result<Option<(String, DateTime<Utc>)>> {
    let now = c.now();
    let code = new_code();
    let expires = now + TTL;
    let ok = store::put_code(
        &svc.store.pg,
        &hash(&c.cfg.secret, &code),
        wallet,
        now,
        expires,
        PER_DAY,
    )
    .await?;
    Ok(ok.then_some((code, expires)))
}

/// What a code came to.
#[derive(Clone, Debug, PartialEq)]
pub enum Redeemed {
    /// Linked: the wallet, and the chat its earlier link (now replaced) was
    /// with, if another.
    Linked {
        wallet: String,
        replaced: Option<i64>,
    },
    /// Not a code that works (wrong, expired or used).
    Wrong,
    /// Too many wrong codes this hour, from this chat or from all.
    Locked,
}

/// Uses `typed` for `chat`, counting wrong codes ([`Tries`]).
pub async fn redeem(
    svc: &Service,
    c: &Community,
    typed: &str,
    chat: i64,
    username: Option<&str>,
) -> anyhow::Result<Redeemed> {
    let tries = &c.telegram.link_tries;
    let wrong = || {
        tries
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .wrong(chat, Instant::now());
        Ok(Redeemed::Wrong)
    };
    if !tries
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .may_try(chat, Instant::now())
    {
        return Ok(Redeemed::Locked);
    }
    let Some(code) = normalize(typed) else {
        return wrong();
    };
    let pg = &svc.store.pg;
    let now = c.now();
    let Some(wallet) = store::use_code(pg, &hash(&c.cfg.secret, &code), chat, now).await? else {
        return wrong();
    };
    // The Telegram @username isn't kept: the chat id is all the link needs
    // (threat model TM-59).
    let _ = username;
    let before = store::link_of_wallet(pg, &wallet).await?;
    store::link(pg, &wallet, chat, None, now).await?;
    // A new link starts with wallet lookups off, here and in the old chat.
    set_private_reads(svc, chat, None).await?;
    let replaced = before.map(|l| l.chat_id).filter(|c| *c != chat);
    if let Some(old) = replaced {
        set_private_reads(svc, old, None).await?;
    }
    Ok(Redeemed::Linked { wallet, replaced })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// TM-65: wrong codes lock a chat out for the hour, and all chats
    /// together past their cap.
    #[test]
    fn wrong_codes_are_capped_per_chat_and_in_all() {
        let mut t = Tries::default();
        let t0 = Instant::now();
        for _ in 0..WRONG_PER_CHAT {
            assert!(t.may_try(1, t0));
            t.wrong(1, t0);
        }
        assert!(!t.may_try(1, t0));
        assert!(t.may_try(2, t0));
        assert!(t.may_try(1, t0 + HOUR));
        let mut t = Tries::default();
        for i in 0..WRONG_IN_ALL as i64 {
            assert!(t.may_try(i, t0));
            t.wrong(i, t0);
        }
        assert!(!t.may_try(99_999, t0));
        assert!(t.may_try(99_999, t0 + HOUR));
        assert!(t.chats.is_empty() || t.chats.len() <= WRONG_IN_ALL);
    }

    #[test]
    fn wallet_lookups_are_the_private_ones() {
        assert!(private_lookup("my_bags", &serde_json::json!({})));
        assert!(private_lookup("my_trades", &serde_json::json!({})));
        assert!(private_lookup(
            "exit_math",
            &serde_json::json!({"mint": "x", "pct": 50})
        ));
        assert!(!private_lookup(
            "exit_math",
            &serde_json::json!({"mint": "x", "tokens": 5})
        ));
        assert!(!private_lookup("coin", &serde_json::json!({})));
    }

    #[test]
    fn codes_are_typed_loosely_and_stored_keyed() {
        let c = new_code();
        assert_eq!(c.len(), LEN);
        assert!(c.bytes().all(|b| ALPHABET.contains(&b)));
        assert_ne!(new_code(), new_code());
        assert_eq!(normalize("abcd-efgh").as_deref(), Some("ABCDEFGH"));
        assert_eq!(normalize(" ABCD EFGH ").as_deref(), Some("ABCDEFGH"));
        // Look-alikes aren't in the alphabet; wrong lengths aren't codes.
        assert_eq!(normalize("ABCD0FGH"), None);
        assert_eq!(normalize("ABCDEFG"), None);
        assert_eq!(normalize("ABCDEFGHJ"), None);
        assert_eq!(shown("ABCDEFGH"), "ABCD-EFGH");
        let k = b"0123456789abcdef0123456789abcdef";
        assert_eq!(hash(k, "ABCDEFGH"), hash(k, "ABCDEFGH"));
        assert_ne!(hash(k, "ABCDEFGH"), hash(k, "ABCDEFGJ"));
        assert_ne!(hash(k, "ABCDEFGH"), hash(b"another key", "ABCDEFGH"));
        assert_eq!(hash(k, "ABCDEFGH").len(), 32);
    }
}

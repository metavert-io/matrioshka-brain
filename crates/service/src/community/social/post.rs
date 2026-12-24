//! Posting alerts and the Brain Brief to Telegram and X. Each adapter is off
//! until its keys exist in the environment (Fly secrets, from the Keychain's
//! `pump-matrioshka/TELEGRAM_BOT_TOKEN` and `TELEGRAM_CHAT_ID`; X's four:
//! `X_API_KEY`, `X_API_SECRET`, `X_ACCESS_TOKEN`, `X_ACCESS_TOKEN_SECRET`).
//! Only these fixed hosts are called (`MB_TELEGRAM_URL` / `MB_X_URL` point
//! them at local fakes in tests); keys are never logged or put in errors
//! (Telegram's sits in its URL, so request errors are recorded without it).
//!
//! Caps per channel: [`PER_HOUR`] in any hour and [`PER_DAY`] a UTC day,
//! counting every try (a failing channel is never hammered). Every post is a
//! `community_posts` row with the channel's own id, so the owner can take it
//! down (`take_down`: Telegram's deleteMessage, X's DELETE /2/tweets/{id}).
//! A take-down while the post is still being sent (no id yet) is recorded
//! and done as soon as the channel answers; until then, and for a post cut
//! off while sending, the owner is told it may have gone out.
//! Posts are plain text (no markup), with the site's link.

use std::fmt::Write as _;

use chrono::{DateTime, Utc};
use hmac::{Hmac, Mac};
use mb_store::community_share as store;
use serde_json::{Value, json};

use crate::Service;

pub const PER_HOUR: i64 = 6;
pub const PER_DAY: i64 = 40;
/// The longest post (X's limit, a little under).
pub const MAX_POST: usize = 270;

#[derive(Clone)]
pub struct Telegram {
    token: String,
    chat: String,
    base: String,
}

/// X's four keys (OAuth 1.0a, user context).
#[derive(Clone)]
pub struct XKeys {
    pub api_key: String,
    pub api_secret: String,
    pub access_token: String,
    pub access_secret: String,
}

#[derive(Clone)]
pub struct X {
    keys: XKeys,
    base: String,
}

impl Telegram {
    pub fn new(token: &str, chat: &str, base: &str) -> Telegram {
        Telegram {
            token: token.into(),
            chat: chat.into(),
            base: base.trim_end_matches('/').into(),
        }
    }
}

/// A Bot API call that didn't go through: the HTTP status (0 when Telegram
/// didn't answer), why in words (never the URL, which holds the key), and
/// how many seconds Telegram asked to wait (a 429).
#[derive(Clone, Debug, PartialEq)]
pub struct BotError {
    pub status: u16,
    pub words: String,
    pub retry_after: Option<u64>,
}

impl std::fmt::Display for BotError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.words)
    }
}

/// The Telegram bot (`community::telegram`) uses the same adapter: any Bot
/// API method by name, and pictures to any chat.
impl Telegram {
    /// The official channel's chat (`TELEGRAM_CHAT_ID`).
    pub fn chat(&self) -> &str {
        &self.chat
    }

    /// Calls a Bot API `method` (letters only) with a JSON body, within
    /// `timeout`: its `result`, or why not.
    pub async fn call(
        &self,
        http: &reqwest::Client,
        method: &str,
        body: &Value,
        timeout: std::time::Duration,
    ) -> Result<Value, BotError> {
        if method.is_empty() || !method.chars().all(|c| c.is_ascii_alphabetic()) {
            return Err(BotError {
                status: 0,
                words: "not a Bot API method".into(),
                retry_after: None,
            });
        }
        let r = http
            .post(format!("{}/bot{}/{method}", self.base, self.token))
            .timeout(timeout)
            .json(body)
            .send()
            .await;
        bot_answer(r).await
    }

    /// Sends `png` with `caption` to `chat`: the message's id.
    pub async fn send_photo_to(
        &self,
        http: &reqwest::Client,
        chat: &str,
        caption: &str,
        png: &[u8],
    ) -> Result<i64, BotError> {
        // Nothing the name filter hides goes out (decision H).
        let caption = crate::community::names::scrub(caption);
        let (ctype, body) = multipart(
            &[("chat_id", chat), ("caption", &caption)],
            Some(("photo", "answer.png", "image/png", png)),
        );
        let r = http
            .post(format!("{}/bot{}/sendPhoto", self.base, self.token))
            .header("content-type", ctype)
            .body(body)
            .send()
            .await;
        let v = bot_answer(r).await?;
        v["message_id"].as_i64().ok_or_else(|| BotError {
            status: 200,
            words: "Telegram didn't say which message it sent".into(),
            retry_after: None,
        })
    }
}

/// A Bot API answer: its `result` when `ok`, else Telegram's own words.
async fn bot_answer(r: Result<reqwest::Response, reqwest::Error>) -> Result<Value, BotError> {
    let r = r.map_err(|e| BotError {
        status: 0,
        words: failed(e),
        retry_after: None,
    })?;
    let status = r.status().as_u16();
    let body: Value = r.json().await.unwrap_or(Value::Null);
    if (200..300).contains(&status) && body["ok"] == true {
        return Ok(body["result"].clone());
    }
    Err(BotError {
        status,
        words: refused(status, &body),
        retry_after: body["parameters"]["retry_after"].as_u64(),
    })
}

impl X {
    pub fn new(keys: XKeys, base: &str) -> X {
        X {
            keys,
            base: base.trim_end_matches('/').into(),
        }
    }
}

/// The configured channels (none by default).
#[derive(Clone, Default)]
pub struct Channels {
    pub telegram: Option<Telegram>,
    pub x: Option<X>,
    http: reqwest::Client,
}

impl std::fmt::Debug for Channels {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Channels")
            .field("telegram", &self.telegram.is_some())
            .field("x", &self.x.is_some())
            .finish()
    }
}

fn env(k: &str) -> Option<String> {
    std::env::var(k)
        .ok()
        .map(|v| v.trim().to_string())
        .filter(|v| !v.is_empty())
}

/// A channel's name and the variables it needs.
pub const TELEGRAM_KEYS: [&str; 2] = ["TELEGRAM_BOT_TOKEN", "TELEGRAM_CHAT_ID"];
pub const X_KEYS: [&str; 4] = [
    "X_API_KEY",
    "X_API_SECRET",
    "X_ACCESS_TOKEN",
    "X_ACCESS_TOKEN_SECRET",
];

impl Channels {
    pub fn new(telegram: Option<Telegram>, x: Option<X>) -> Channels {
        Channels {
            telegram,
            x,
            http: reqwest::Client::builder()
                .timeout(std::time::Duration::from_secs(20))
                .build()
                .unwrap_or_default(),
        }
    }

    /// From the environment: each channel only when all its keys are set.
    pub fn from_env() -> Channels {
        let telegram = match (env(TELEGRAM_KEYS[0]), env(TELEGRAM_KEYS[1])) {
            (Some(t), Some(c)) => Some(Telegram::new(
                &t,
                &c,
                &env("MB_TELEGRAM_URL").unwrap_or_else(|| "https://api.telegram.org".into()),
            )),
            _ => None,
        };
        let x = match X_KEYS.map(env) {
            [Some(a), Some(b), Some(c), Some(d)] => Some(X::new(
                XKeys {
                    api_key: a,
                    api_secret: b,
                    access_token: c,
                    access_secret: d,
                },
                &env("MB_X_URL").unwrap_or_else(|| "https://api.x.com".into()),
            )),
            _ => None,
        };
        Channels::new(telegram, x)
    }

    /// Each channel and whether it is on, in words (never a key).
    pub fn describe(&self) -> Vec<(String, String)> {
        let off = |keys: &[&str]| format!("off: needs {}", keys.join(", "));
        vec![
            (
                "telegram".into(),
                if self.telegram.is_some() {
                    "on".into()
                } else {
                    off(&TELEGRAM_KEYS)
                },
            ),
            (
                "x".into(),
                if self.x.is_some() {
                    "on".into()
                } else {
                    off(&X_KEYS)
                },
            ),
        ]
    }

    pub fn any(&self) -> bool {
        self.telegram.is_some() || self.x.is_some()
    }

    /// The channels' HTTP client (the Telegram bot shares it).
    pub fn http(&self) -> &reqwest::Client {
        &self.http
    }

    /// These channels with Telegram alone (the demo bot posts only there).
    pub fn telegram_only(&self) -> Channels {
        Channels {
            telegram: self.telegram.clone(),
            x: None,
            http: self.http.clone(),
        }
    }

    /// The configured channels' names.
    pub fn names(&self) -> Vec<&'static str> {
        let mut v = vec![];
        if self.telegram.is_some() {
            v.push("telegram");
        }
        if self.x.is_some() {
            v.push("x");
        }
        v
    }

    /// Posts `text` (with `png` as its picture) to one channel: the
    /// channel's id for it, or why not.
    async fn send(&self, channel: &str, text: &str, png: Option<&[u8]>) -> Result<String, String> {
        match channel {
            "telegram" => match &self.telegram {
                Some(t) => telegram_send(&self.http, t, text, png).await,
                None => Err("Telegram isn't set up".into()),
            },
            "x" => match &self.x {
                Some(x) => x_send(&self.http, x, text, png).await,
                None => Err("X isn't set up".into()),
            },
            _ => Err("no such channel".into()),
        }
    }

    async fn delete(&self, channel: &str, remote: &str) -> Result<(), String> {
        match channel {
            "telegram" => match &self.telegram {
                Some(t) => telegram_delete(&self.http, t, remote).await,
                None => {
                    Err("Telegram's keys aren't set, so the post can't be deleted from here".into())
                }
            },
            "x" => match &self.x {
                Some(x) => x_delete(&self.http, x, remote).await,
                None => Err("X's keys aren't set, so the post can't be deleted from here".into()),
            },
            _ => Err("no such channel".into()),
        }
    }
}

/// A request's failure in words, without its URL (Telegram's key is in it).
fn failed(e: reqwest::Error) -> String {
    let e = e.without_url();
    if e.is_timeout() {
        "the channel didn't answer in time".into()
    } else if e.is_connect() {
        "couldn't reach the channel".into()
    } else {
        format!("the request failed: {e}")
    }
}

/// The channel's own words for a refusal, cleaned and short.
fn refused(status: u16, body: &Value) -> String {
    let why = body["description"]
        .as_str()
        .or_else(|| body["detail"].as_str())
        .or_else(|| body["title"].as_str())
        .or_else(|| body["errors"][0]["message"].as_str())
        .unwrap_or("");
    let why = crate::community::ask::clean(why, 160);
    if why.is_empty() {
        format!("refused (HTTP {status})")
    } else {
        format!("refused (HTTP {status}): {why}")
    }
}

async fn answer(r: Result<reqwest::Response, reqwest::Error>) -> Result<Value, String> {
    let r = r.map_err(failed)?;
    let status = r.status().as_u16();
    let body: Value = r.json().await.unwrap_or(Value::Null);
    if !(200..300).contains(&status) {
        return Err(refused(status, &body));
    }
    Ok(body)
}

/// A multipart/form-data body: text fields, then at most one file.
fn multipart(
    fields: &[(&str, &str)],
    file: Option<(&str, &str, &str, &[u8])>,
) -> (String, Vec<u8>) {
    let boundary = format!("mb-{:032x}", rand::random::<u128>());
    let mut out: Vec<u8> = vec![];
    for (k, v) in fields {
        let _ = write!(
            Bytes(&mut out),
            "--{boundary}\r\nContent-Disposition: form-data; name=\"{k}\"\r\n\r\n{v}\r\n"
        );
    }
    if let Some((name, filename, ctype, data)) = file {
        let _ = write!(
            Bytes(&mut out),
            "--{boundary}\r\nContent-Disposition: form-data; name=\"{name}\"; filename=\"{filename}\"\r\nContent-Type: {ctype}\r\n\r\n"
        );
        out.extend_from_slice(data);
        out.extend_from_slice(b"\r\n");
    }
    let _ = write!(Bytes(&mut out), "--{boundary}--\r\n");
    (format!("multipart/form-data; boundary={boundary}"), out)
}

struct Bytes<'a>(&'a mut Vec<u8>);
impl std::fmt::Write for Bytes<'_> {
    fn write_str(&mut self, s: &str) -> std::fmt::Result {
        self.0.extend_from_slice(s.as_bytes());
        Ok(())
    }
}

async fn telegram_send(
    http: &reqwest::Client,
    t: &Telegram,
    text: &str,
    png: Option<&[u8]>,
) -> Result<String, String> {
    let v = match png {
        None => {
            answer(
                http.post(format!("{}/bot{}/sendMessage", t.base, t.token))
                    .json(&json!({"chat_id": t.chat, "text": text}))
                    .send()
                    .await,
            )
            .await?
        }
        Some(png) => {
            let (ctype, body) = multipart(
                &[("chat_id", t.chat.as_str()), ("caption", text)],
                Some(("photo", "brain-brief.png", "image/png", png)),
            );
            answer(
                http.post(format!("{}/bot{}/sendPhoto", t.base, t.token))
                    .header("content-type", ctype)
                    .body(body)
                    .send()
                    .await,
            )
            .await?
        }
    };
    v["result"]["message_id"]
        .as_i64()
        .map(|id| id.to_string())
        .ok_or_else(|| "Telegram didn't say which message it sent".into())
}

async fn telegram_delete(http: &reqwest::Client, t: &Telegram, id: &str) -> Result<(), String> {
    let id: i64 = id
        .parse()
        .map_err(|_| "not a Telegram message id".to_string())?;
    let v = answer(
        http.post(format!("{}/bot{}/deleteMessage", t.base, t.token))
            .json(&json!({"chat_id": t.chat, "message_id": id}))
            .send()
            .await,
    )
    .await?;
    if v["ok"] == true {
        Ok(())
    } else {
        Err(refused(200, &v))
    }
}

/// RFC 3986 percent-encoding (unreserved characters kept), as OAuth 1.0a
/// signs.
pub fn pct(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for b in s.bytes() {
        if b.is_ascii_alphanumeric() || b"-._~".contains(&b) {
            out.push(b as char);
        } else {
            let _ = write!(out, "%{b:02X}");
        }
    }
    out
}

/// The OAuth 1.0a `Authorization` header for a request (HMAC-SHA1): the
/// signature covers the method, the URL without its query, and the oauth
/// parameters with `params` (query or form fields; a JSON or multipart body
/// isn't signed).
pub fn oauth_header(
    keys: &XKeys,
    method: &str,
    url: &str,
    params: &[(&str, &str)],
    nonce: &str,
    timestamp: i64,
) -> String {
    let ts = timestamp.to_string();
    let oauth: Vec<(&str, &str)> = vec![
        ("oauth_consumer_key", keys.api_key.as_str()),
        ("oauth_nonce", nonce),
        ("oauth_signature_method", "HMAC-SHA1"),
        ("oauth_timestamp", ts.as_str()),
        ("oauth_token", keys.access_token.as_str()),
        ("oauth_version", "1.0"),
    ];
    let mut all: Vec<(String, String)> = oauth
        .iter()
        .chain(params.iter())
        .map(|(k, v)| (pct(k), pct(v)))
        .collect();
    all.sort();
    let param_string = all
        .iter()
        .map(|(k, v)| format!("{k}={v}"))
        .collect::<Vec<_>>()
        .join("&");
    let base = format!(
        "{}&{}&{}",
        method.to_uppercase(),
        pct(url),
        pct(&param_string)
    );
    let key = format!("{}&{}", pct(&keys.api_secret), pct(&keys.access_secret));
    let mut mac = Hmac::<sha1::Sha1>::new_from_slice(key.as_bytes()).expect("any key length");
    mac.update(base.as_bytes());
    use base64::Engine as _;
    let sig = base64::engine::general_purpose::STANDARD.encode(mac.finalize().into_bytes());
    let mut fields: Vec<(&str, String)> = oauth.iter().map(|(k, v)| (*k, v.to_string())).collect();
    fields.push(("oauth_signature", sig));
    fields.sort();
    format!(
        "OAuth {}",
        fields
            .iter()
            .map(|(k, v)| format!("{}=\"{}\"", pct(k), pct(v)))
            .collect::<Vec<_>>()
            .join(", ")
    )
}

fn x_auth(x: &X, method: &str, url: &str) -> String {
    let nonce = format!("{:032x}", rand::random::<u128>());
    oauth_header(&x.keys, method, url, &[], &nonce, Utc::now().timestamp())
}

async fn x_send(
    http: &reqwest::Client,
    x: &X,
    text: &str,
    png: Option<&[u8]>,
) -> Result<String, String> {
    let mut body = json!({"text": text});
    if let Some(png) = png {
        let url = format!("{}/2/media/upload", x.base);
        let (ctype, data) = multipart(
            &[
                ("media_category", "tweet_image"),
                ("media_type", "image/png"),
            ],
            Some(("media", "brain-brief.png", "image/png", png)),
        );
        let v = answer(
            http.post(&url)
                .header("authorization", x_auth(x, "POST", &url))
                .header("content-type", ctype)
                .body(data)
                .send()
                .await,
        )
        .await?;
        let id = v["data"]["id"]
            .as_str()
            .map(String::from)
            .or_else(|| v["data"]["id"].as_i64().map(|n| n.to_string()))
            .ok_or_else(|| "X didn't say which picture it took".to_string())?;
        body["media"] = json!({"media_ids": [id]});
    }
    let url = format!("{}/2/tweets", x.base);
    let v = answer(
        http.post(&url)
            .header("authorization", x_auth(x, "POST", &url))
            .json(&body)
            .send()
            .await,
    )
    .await?;
    v["data"]["id"]
        .as_str()
        .map(String::from)
        .ok_or_else(|| "X didn't say which post it made".into())
}

async fn x_delete(http: &reqwest::Client, x: &X, id: &str) -> Result<(), String> {
    if id.is_empty() || !id.chars().all(|c| c.is_ascii_digit()) {
        return Err("not an X post id".into());
    }
    let url = format!("{}/2/tweets/{id}", x.base);
    let v = answer(
        http.delete(&url)
            .header("authorization", x_auth(x, "DELETE", &url))
            .send()
            .await,
    )
    .await?;
    if v["data"]["deleted"] == true {
        Ok(())
    } else {
        Err("X didn't say it deleted the post".into())
    }
}

/// What posting one thing came to, per channel.
#[derive(Clone, Debug, PartialEq)]
pub struct Outcome {
    pub channel: &'static str,
    /// `sent`, `failed`, `capped`, `already`, `off` (posting not turned on),
    /// `removed` (the owner took it down while it was being sent: deleted
    /// as soon as it landed).
    pub state: &'static str,
    pub detail: Option<String>,
}

/// Whether the owner turned posting on (`community.social.post`; off by
/// default, and when the settings can't be read): keys alone never post.
pub async fn posting_on(svc: &Service) -> bool {
    crate::settings::load(&svc.store.pg)
        .await
        .map(|st| st.get("community.social.post").as_bool() == Some(true))
        .unwrap_or(false)
}

/// What posting being off says, with how to turn it on.
pub const POSTING_OFF: &str = "off: posting is turned off (owner setting community.social.post); turn it on with `mb settings set community.social.post true`";

/// Posts `text` (and `png`) to every configured channel, each within its
/// caps and at most once per channel for (`kind`, `reference`).
pub async fn post_all(
    svc: &Service,
    ch: &Channels,
    kind: &str,
    reference: &str,
    text: &str,
    png: Option<&[u8]>,
    now: DateTime<Utc>,
) -> Vec<Outcome> {
    let pg = &svc.store.pg;
    // Off unless the owner turned posting on: keys alone never post.
    if !posting_on(svc).await {
        return ch
            .names()
            .into_iter()
            .map(|name| Outcome {
                channel: name,
                state: "off",
                detail: Some("posting is off (owner setting community.social.post)".into()),
            })
            .collect();
    }
    // Nothing the name filter hides goes out (decision H).
    let text: String = crate::community::names::scrub(text)
        .chars()
        .take(MAX_POST)
        .collect();
    let mut out = vec![];
    for name in ch.names() {
        let claim =
            store::claim_post(pg, name, kind, reference, &text, now, PER_HOUR, PER_DAY).await;
        let o = match claim {
            Ok(store::Claim::Go(id)) => {
                let r = ch.send(name, &text, png).await;
                let (remote, err) = match &r {
                    Ok(id) => (Some(id.as_str()), None),
                    Err(e) => (None, Some(e.as_str())),
                };
                let take_down_asked = match store::finish_post(pg, id, remote, err).await {
                    Ok(asked) => asked,
                    Err(e) => {
                        tracing::warn!(error = %e, channel = name, "posting: recording a post failed");
                        false
                    }
                };
                match r {
                    // Taken down while it was being sent: deleted now it's out.
                    Ok(remote) if take_down_asked => {
                        let d = ch.delete(name, &remote).await;
                        let why = d.as_ref().err().map(String::as_str);
                        if let Err(e) = store::post_removed(pg, id, d.is_ok(), why, now).await {
                            tracing::warn!(error = %e, "posting: recording a take-down failed");
                        }
                        match d {
                            Ok(()) => Outcome {
                                channel: name,
                                state: "removed",
                                detail: Some("taken down as soon as it went out".into()),
                            },
                            Err(e) => Outcome {
                                channel: name,
                                state: "sent",
                                detail: Some(format!(
                                    "went out after it was taken down, and couldn't be deleted: {e}"
                                )),
                            },
                        }
                    }
                    Ok(_) => Outcome {
                        channel: name,
                        state: "sent",
                        detail: None,
                    },
                    Err(e) => {
                        tracing::warn!(channel = name, why = %e, "posting: a post failed");
                        Outcome {
                            channel: name,
                            state: "failed",
                            detail: Some(e),
                        }
                    }
                }
            }
            Ok(store::Claim::Exists) => Outcome {
                channel: name,
                state: "already",
                detail: None,
            },
            Ok(store::Claim::Capped(w)) => Outcome {
                channel: name,
                state: "capped",
                detail: Some(format!(
                    "this channel's posts for the {w} are used ({PER_HOUR} an hour, {PER_DAY} a day)"
                )),
            },
            Err(e) => {
                tracing::warn!(error = %e, channel = name, "posting: claiming a post failed");
                Outcome {
                    channel: name,
                    state: "failed",
                    detail: Some("the brain couldn't record the post".into()),
                }
            }
        };
        out.push(o);
    }
    out
}

/// What a take-down of a post still being sent says (it has no channel id
/// to delete yet).
pub const STILL_SENDING: &str = "It was still being sent, so there was nothing to delete yet: the brain deletes it as soon as the channel answers. If sending was cut off (the brain restarted), it may have gone out: check the channel.";

/// Takes one recorded post down where the channel allows it, and records
/// the result: `Ok` when it's gone (or never went out), else why not. A
/// post still being sent is never reported gone: its take-down is recorded
/// ([`store::request_removal`]) and done when the channel answers
/// ([`post_all`]), and the owner is told it may have gone out.
pub async fn take_down(
    svc: &Service,
    ch: &Channels,
    p: &store::PostRow,
    now: DateTime<Utc>,
) -> Result<(), String> {
    let pg = &svc.store.pg;
    let gone = |id: i64| async move {
        if let Err(e) = store::post_removed(pg, id, true, None, now).await {
            tracing::warn!(error = %e, "posting: recording a take-down failed");
        }
        Ok::<(), String>(())
    };
    if p.state == "removed" {
        return Ok(());
    }
    let p = match &p.remote_id {
        Some(_) => p.clone(),
        // Never went out: nothing to delete.
        None if p.state == "failed" => return gone(p.id).await,
        None => match store::request_removal(pg, p.id, STILL_SENDING, now).await {
            Ok(true) => return Err(STILL_SENDING.into()),
            // It landed or failed meanwhile: as it is now.
            Ok(false) => match store::post(pg, p.id).await {
                Ok(Some(q)) if q.state == "removed" => return Ok(()),
                Ok(Some(q)) if q.remote_id.is_some() => q,
                Ok(Some(q)) if q.state == "failed" => return gone(q.id).await,
                Ok(_) => return Err(STILL_SENDING.into()),
                Err(e) => {
                    tracing::warn!(error = %e, "posting: reading a post failed");
                    return Err("the brain couldn't read the post; try again".into());
                }
            },
            Err(e) => {
                tracing::warn!(error = %e, "posting: recording a take-down failed");
                return Err("the brain couldn't record the take-down; try again".into());
            }
        },
    };
    let r = match p.remote_id.as_deref() {
        Some(id) => ch.delete(&p.channel, id).await,
        None => Err(STILL_SENDING.into()),
    };
    let r = r.map_err(|e| telegram_too_old(&p.channel, p.at, now, e));
    let err = r.as_ref().err().map(String::as_str);
    if let Err(e) = store::post_removed(pg, p.id, r.is_ok(), err, now).await {
        tracing::warn!(error = %e, "posting: recording a take-down failed");
    }
    r
}

/// Telegram lets a bot delete its own messages in a group only within 48
/// hours: past that, a refused take-down says so (the owner deletes it by
/// hand in the chat).
pub const TELEGRAM_DELETE_H: i64 = 48;

fn telegram_too_old(channel: &str, at: DateTime<Utc>, now: DateTime<Utc>, e: String) -> String {
    if channel == "telegram" && (now - at).num_hours() >= TELEGRAM_DELETE_H {
        format!(
            "{e}. Telegram lets the bot delete its own messages only within {TELEGRAM_DELETE_H} hours: delete this one by hand in the chat."
        )
    } else {
        e
    }
}

/// A post as the owner sees it.
pub fn post_json(p: &store::PostRow) -> Value {
    json!({"id": p.id, "channel": p.channel, "kind": p.kind, "ref": p.reference,
           "at": p.at.timestamp_millis(), "text": p.text, "state": p.state,
           "remote_id": p.remote_id, "error": p.error,
           "removed_at": p.removed_at.map(|t| t.timestamp_millis())})
}

#[cfg(test)]
mod tests {
    use super::*;

    /// X's documented example ("Creating a signature"): these keys, this
    /// request, this signature.
    #[test]
    fn the_oauth_signature_matches_x_s_documented_example() {
        let keys = XKeys {
            api_key: "xvz1evFS4wEEPTGEFPHBog".into(),
            api_secret: "kAcSOqF21Fu85e7zjz7ZN2U4ZRhfV3WpwPAoE3Z7kBw".into(),
            access_token: "370773112-GmHxMAgYyLbNEtIKZeRNFsMKPR9EyMZeS9weJAEb".into(),
            access_secret: "LswwdoUaIvS8ltyTt5jkRh4J50vUPVVHtR2YPi5kE".into(),
        };
        let h = oauth_header(
            &keys,
            "POST",
            "https://api.twitter.com/1.1/statuses/update.json",
            &[
                ("include_entities", "true"),
                (
                    "status",
                    "Hello Ladies + Gentlemen, a signed OAuth request!",
                ),
            ],
            "kYjzVBB8Y0ZFabxSWbWovY3uYSQ2pTgmZeNu2VS4cg",
            1318622958,
        );
        assert!(
            h.contains(r#"oauth_signature="hCtSmYh%2BiHYCEqBWrE7C7hYmtUk%3D""#),
            "{h}"
        );
        assert!(h.starts_with("OAuth oauth_consumer_key=\"xvz1evFS4wEEPTGEFPHBog\""));
    }

    #[test]
    fn percent_encoding_keeps_only_unreserved() {
        assert_eq!(pct("Ladies + Gentlemen"), "Ladies%20%2B%20Gentlemen");
        assert_eq!(pct("a-b._~"), "a-b._~");
        assert_eq!(pct("☃"), "%E2%98%83");
    }

    #[test]
    fn channels_are_off_without_their_keys_and_never_show_them() {
        let ch = Channels::default();
        assert!(!ch.any());
        assert_eq!(
            ch.describe(),
            vec![
                (
                    "telegram".into(),
                    "off: needs TELEGRAM_BOT_TOKEN, TELEGRAM_CHAT_ID".into()
                ),
                (
                    "x".into(),
                    "off: needs X_API_KEY, X_API_SECRET, X_ACCESS_TOKEN, X_ACCESS_TOKEN_SECRET"
                        .into()
                ),
            ]
        );
        let on = Channels::new(Some(Telegram::new("123:SECRET", "-100", "http://x")), None);
        let dbg = format!("{on:?}");
        assert!(!dbg.contains("SECRET"), "{dbg}");
        assert_eq!(on.describe()[0].1, "on");
    }

    #[test]
    fn an_old_telegram_post_s_refused_take_down_says_to_delete_it_by_hand() {
        let at = DateTime::from_timestamp(1_797_600_000, 0).unwrap();
        let e = || "refused (HTTP 400): Bad Request: message can't be deleted".to_string();
        let soon = at + chrono::Duration::hours(2);
        assert_eq!(telegram_too_old("telegram", at, soon, e()), e());
        let late = at + chrono::Duration::hours(49);
        let w = telegram_too_old("telegram", at, late, e());
        assert!(w.starts_with(&e()), "{w}");
        assert!(
            w.contains("only within 48 hours: delete this one by hand"),
            "{w}"
        );
        assert_eq!(telegram_too_old("x", at, late, e()), e());
    }

    #[test]
    fn a_multipart_body_holds_its_fields_and_file() {
        let (ctype, body) = multipart(
            &[("chat_id", "-100")],
            Some(("photo", "a.png", "image/png", b"PNGDATA")),
        );
        let b = String::from_utf8_lossy(&body);
        let boundary = ctype.split("boundary=").nth(1).unwrap();
        assert!(b.starts_with(&format!("--{boundary}\r\n")));
        assert!(b.contains("name=\"chat_id\"\r\n\r\n-100\r\n"));
        assert!(b.contains("filename=\"a.png\"\r\nContent-Type: image/png\r\n\r\nPNGDATA\r\n"));
        assert!(b.ends_with(&format!("--{boundary}--\r\n")));
    }
}

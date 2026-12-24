//! pump.fun's bounties integration API ("Go"), from their integration guide:
//!
//! - `GET {BASE}/bounties/{taskId}`: a bounty's public details. Its shape
//!   isn't documented: [`bounty_info`] reads what it can (a title, an end, a
//!   link on pump.fun) from the answer or an object inside it, and the whole
//!   answer is kept as evidence.
//! - `POST {BASE}/verifications` `{"taskId", "subject": {"address"},
//!   "idempotencyKey"}` → `{"taskId", "subjectAddress", "verifiedAt",
//!   "alreadyVerified"}`: an attestation that the wallet completed the task
//!   (the holder still submits on pump.fun). Idempotent per bounty and
//!   wallet; 120 requests a minute per key.
//!
//! Every call carries `Authorization: Bearer <PUMP_GO_API_KEY>` and the
//! integration's `Origin`, goes through the allow-listed fetcher to
//! [`HOST`] only (https, public addresses, no redirects, size and time
//! caps) and counts against `community.go.calls_per_day` (kind [`KIND`]).
//! The key is never logged, stored or put in an error.

use std::time::Duration;

use chrono::{DateTime, TimeZone, Utc};
use serde_json::{Value, json};

use crate::community::fetch::{FetchError, Fetched, Fetcher, Request, Rules};

pub const HOST: &str = "livestream-api.pump.fun";
pub const BASE: &str = "https://livestream-api.pump.fun/bounties/integrations/v1";
/// The daily count's kind in `community_outside_reads`.
pub const KIND: &str = "go";

/// What a call to pump.fun may be.
pub fn rules() -> Rules {
    Rules {
        hosts: vec![HOST.to_string()],
        max_bytes: 64 * 1024,
        timeout: Duration::from_secs(15),
        types: vec!["application/json".to_string()],
        max_redirects: 0,
    }
}

fn headers(key: &str, origin: &str) -> Vec<(String, String)> {
    vec![
        ("Authorization".into(), format!("Bearer {key}")),
        ("Origin".into(), origin.to_string()),
    ]
}

/// The request for a bounty's details.
pub fn bounty_request(task: &str, key: &str, origin: &str) -> Request {
    Request::get(format!("{BASE}/bounties/{task}"), headers(key, origin))
}

/// The request confirming `wallet` for `task`.
pub fn verify_request(task: &str, wallet: &str, idem: &str, key: &str, origin: &str) -> Request {
    Request {
        url: format!("{BASE}/verifications"),
        headers: headers(key, origin),
        json: Some(json!({"taskId": task, "subject": {"address": wallet}, "idempotencyKey": idem})),
        ..Default::default()
    }
}

/// Sends `req` under [`rules`] within today's calls (`cap`).
pub async fn send(
    f: &Fetcher,
    pg: &sqlx::PgPool,
    cap: i64,
    now: DateTime<Utc>,
    req: &Request,
) -> Result<Fetched, FetchError> {
    f.send_within(pg, KIND, cap, now, req, &rules()).await
}

/// The idempotency key of a share's confirmation for a bounty.
pub fn idempotency_key(share: &str, task: &str) -> String {
    format!("share:{share}:{task}")
}

/// pump.fun's answer to a verification.
#[derive(Clone, Debug, PartialEq)]
pub struct Verified {
    pub task_id: Option<String>,
    pub subject: Option<String>,
    pub verified_at: Option<DateTime<Utc>>,
    pub already: Option<bool>,
}

/// Reads a verification's answer (none when it isn't a JSON object).
pub fn verified(bytes: &[u8]) -> Option<Verified> {
    let v: Value = serde_json::from_slice(bytes).ok()?;
    let o = inner(&v, &["taskId", "verifiedAt", "subjectAddress"])?;
    let s = |k: &str| {
        o.get(k)
            .and_then(Value::as_str)
            .map(|x| x.chars().take(100).collect::<String>())
    };
    Some(Verified {
        task_id: s("taskId"),
        subject: s("subjectAddress"),
        verified_at: o.get("verifiedAt").and_then(time),
        already: o.get("alreadyVerified").and_then(Value::as_bool),
    })
}

/// The object holding `keys`: the answer itself, or one under `data`,
/// `bounty`, `result` or `task`.
fn inner<'a>(v: &'a Value, keys: &[&str]) -> Option<&'a serde_json::Map<String, Value>> {
    let o = v.as_object()?;
    if keys.iter().any(|k| o.contains_key(*k)) {
        return Some(o);
    }
    for k in ["data", "bounty", "result", "task"] {
        if let Some(i) = o.get(k).and_then(Value::as_object)
            && keys.iter().any(|k| i.contains_key(*k))
        {
            return Some(i);
        }
    }
    Some(o)
}

/// A time as an RFC 3339 string, or a number of seconds or milliseconds.
pub fn time(v: &Value) -> Option<DateTime<Utc>> {
    match v {
        Value::String(s) => DateTime::parse_from_rfc3339(s.trim())
            .ok()
            .map(|t| t.with_timezone(&Utc))
            .or_else(|| s.trim().parse::<i64>().ok().and_then(epoch)),
        Value::Number(n) => n.as_i64().and_then(epoch),
        _ => None,
    }
}

fn epoch(n: i64) -> Option<DateTime<Utc>> {
    // Past 1e11 it is milliseconds (1e11 seconds is the year 5138).
    let t = if n.abs() >= 100_000_000_000 {
        Utc.timestamp_millis_opt(n).single()
    } else {
        Utc.timestamp_opt(n, 0).single()
    };
    t.filter(|t| (2020..2200).contains(&chrono::Datelike::year(t)))
}

/// What a bounty's details say, as far as they can be read.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct BountyInfo {
    pub title: Option<String>,
    pub ends_at: Option<DateTime<Utc>>,
    /// A link to the bounty on pump.fun (https, pump.fun or a name under it).
    pub link: Option<String>,
    pub status: Option<String>,
}

const TITLE_KEYS: &[&str] = &["title", "name", "headline", "summary"];
const END_KEYS: &[&str] = &[
    "endsAt",
    "endAt",
    "endTime",
    "ends_at",
    "end_at",
    "endDate",
    "deadline",
    "expiresAt",
    "expiry",
    "expiresOn",
    "closesAt",
];
const LINK_KEYS: &[&str] = &["url", "link", "shareUrl", "webUrl", "pageUrl", "permalink"];
const STATUS_KEYS: &[&str] = &["status", "state"];

/// Reads a bounty's details defensively (see the module doc). Text is cut
/// to one line; the title is filtered like every public name.
pub fn bounty_info(bytes: &[u8]) -> (Option<Value>, BountyInfo) {
    let Ok(v) = serde_json::from_slice::<Value>(bytes) else {
        return (None, BountyInfo::default());
    };
    let Some(o) = inner(&v, TITLE_KEYS) else {
        return (Some(v), BountyInfo::default());
    };
    let first = |keys: &[&str]| keys.iter().find_map(|k| o.get(*k).filter(|x| !x.is_null()));
    let title = first(TITLE_KEYS).and_then(Value::as_str).map(|t| {
        crate::community::names::scrub(&crate::community::ask::clean(&untagged(t), 160))
            .into_owned()
    });
    let ends_at = first(END_KEYS).and_then(time);
    let link = first(LINK_KEYS)
        .and_then(Value::as_str)
        .and_then(super::bounty_link);
    let status = first(STATUS_KEYS)
        .and_then(Value::as_str)
        .map(|s| crate::community::ask::clean(s, 40));
    (
        Some(v.clone()),
        BountyInfo {
            title: title.filter(|t| !t.is_empty()),
            ends_at,
            link,
            status,
        },
    )
}

/// `s` without anything between `<` and `>` (markup in outside text).
fn untagged(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut inside = false;
    for c in s.chars() {
        match c {
            '<' => inside = true,
            '>' if inside => inside = false,
            c if !inside => out.push(c),
            _ => {}
        }
    }
    out
}

/// What a failed call means for a confirmation.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Next {
    /// Tried again later (5xx, a timeout, no answer).
    Again,
    /// pump.fun asked us to slow down (429): later, and no more calls now.
    Slow,
    /// Refused for good (4xx): given up until the owner tries again.
    Refused,
    /// Nothing can be sent now (the key was refused, today's calls are
    /// used up, the call isn't allowed): stop this run, try later.
    Stop,
}

/// The outcome word recorded for a failed call, and what follows.
pub fn after(e: &FetchError) -> (&'static str, Next) {
    match e {
        FetchError::Status(429) => ("rate_limited", Next::Slow),
        FetchError::Status(401) => ("key_refused", Next::Stop),
        FetchError::Status(408) => ("timeout", Next::Again),
        FetchError::Status(s) if *s >= 500 => ("server_error", Next::Again),
        FetchError::Status(_) => ("refused", Next::Refused),
        FetchError::Timeout => ("timeout", Next::Again),
        FetchError::Network | FetchError::NoPublicAddress => ("unreachable", Next::Again),
        FetchError::TooLarge | FetchError::WrongType(_) => ("bad_answer", Next::Again),
        FetchError::DailyCap => ("daily_cap", Next::Stop),
        FetchError::NotAllowed(_) | FetchError::TooManyRedirects => ("not_allowed", Next::Stop),
    }
}

/// The HTTP status a failed call carried, if any.
pub fn status_of(e: &FetchError) -> Option<i32> {
    match e {
        FetchError::Status(s) => Some(*s as i32),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn requests_carry_the_key_origin_and_body_to_the_host_only() {
        let r = verify_request("t-1", "W1", "share:a:t-1", "k3y", "https://o.example");
        assert_eq!(r.url, format!("{BASE}/verifications"));
        assert!(r.url.starts_with(&format!("https://{HOST}/")));
        assert_eq!(
            r.json,
            Some(
                json!({"taskId": "t-1", "subject": {"address": "W1"}, "idempotencyKey": "share:a:t-1"})
            )
        );
        assert!(
            r.headers
                .contains(&("Authorization".into(), "Bearer k3y".into()))
        );
        assert!(
            r.headers
                .contains(&("Origin".into(), "https://o.example".into()))
        );
        let g = bounty_request("t-1", "k3y", "https://o.example");
        assert_eq!(g.url, format!("{BASE}/bounties/t-1"));
        assert!(g.json.is_none() && !g.post);
        assert_eq!(rules().hosts, vec![HOST.to_string()]);
        assert_eq!(rules().max_redirects, 0);
        assert_eq!(idempotency_key("abc", "t-1"), "share:abc:t-1");
    }

    #[test]
    fn verifications_and_bounties_are_read_defensively() {
        let v = verified(br#"{"taskId":"t","subjectAddress":"W","verifiedAt":"2026-12-20T10:00:00.000Z","alreadyVerified":false}"#).unwrap();
        assert_eq!(
            v.verified_at,
            Some(Utc.with_ymd_and_hms(2026, 12, 20, 10, 0, 0).unwrap())
        );
        assert_eq!((v.already, v.subject.as_deref()), (Some(false), Some("W")));
        let v = verified(
            br#"{"data":{"taskId":"t","verifiedAt":1797760800000,"alreadyVerified":true}}"#,
        )
        .unwrap();
        assert_eq!(v.already, Some(true));
        assert_eq!(v.verified_at.map(|t| t.timestamp()), Some(1_797_760_800));
        assert!(verified(b"not json").is_none());
        assert_eq!(verified(b"{}").unwrap().verified_at, None);

        let (raw, b) = bounty_info(
            br#"{"bounty":{"title":"Share the brain <b>now</b>","endsAt":"2026-12-31T00:00:00Z","url":"https://go.pump.fun/b/1","status":"open"}}"#,
        );
        assert!(raw.is_some());
        assert_eq!(b.title.as_deref(), Some("Share the brain now"));
        assert_eq!(
            b.ends_at,
            Some(Utc.with_ymd_and_hms(2026, 12, 31, 0, 0, 0).unwrap())
        );
        assert_eq!(b.link.as_deref(), Some("https://go.pump.fun/b/1"));
        assert_eq!(b.status.as_deref(), Some("open"));
        // An unknown shape gives nothing but is kept; a link off pump.fun is dropped.
        let (raw, b) =
            bounty_info(br#"{"weird":[1,2],"url":"https://evil.example/x","deadline":"soon"}"#);
        assert!(raw.is_some());
        assert_eq!(b, BountyInfo::default());
        assert_eq!(bounty_info(b"<html>"), (None, BountyInfo::default()));
        assert_eq!(
            time(&json!(1_797_760_800)).map(|t| t.timestamp()),
            Some(1_797_760_800)
        );
        assert_eq!(time(&json!(5)), None);
    }

    #[test]
    fn failures_say_what_follows() {
        assert_eq!(
            after(&FetchError::Status(429)),
            ("rate_limited", Next::Slow)
        );
        assert_eq!(after(&FetchError::Status(503)).1, Next::Again);
        assert_eq!(after(&FetchError::Status(400)).1, Next::Refused);
        assert_eq!(after(&FetchError::Status(403)).1, Next::Refused);
        assert_eq!(after(&FetchError::Status(401)).1, Next::Stop);
        assert_eq!(after(&FetchError::Timeout).1, Next::Again);
        assert_eq!(after(&FetchError::Network).1, Next::Again);
        assert_eq!(after(&FetchError::DailyCap).1, Next::Stop);
        assert_eq!(status_of(&FetchError::Status(502)), Some(502));
        assert_eq!(status_of(&FetchError::Timeout), None);
    }
}

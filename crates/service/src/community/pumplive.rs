//! Whether the community coin is live on pump.fun right now, for the Brain
//! Cam's "Also live on pump.fun" line: pump.fun's public livestream status
//! (`GET https://livestream-api.pump.fun/livestream?mintId=<mint>`, which
//! answers `{"mintId": …, "isLive": true, "numParticipants": 6, …}`).
//!
//! It is read in the background, at most once every [`EVERY`] and only while
//! someone is watching the feed, so the feed never waits on pump.fun. Any
//! failure (an error, a timeout after [`TIMEOUT`], an answer about another
//! coin, an answer without `isLive`) reads as unknown, and the page hides the
//! line. On for a mainnet edition; `MB_COMMUNITY_PUMP_LIVE=off` turns it off,
//! and `MB_COMMUNITY_PUMP_LIVE_URL` points it elsewhere (a test server).

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use serde_json::{Value, json};

use super::{Community, Network};

/// How often pump.fun is asked, at most.
pub const EVERY: Duration = Duration::from_secs(60);
/// How long one answer may take.
pub const TIMEOUT: Duration = Duration::from_secs(5);
/// pump.fun's public livestream status.
pub const DEFAULT_URL: &str = "https://livestream-api.pump.fun/livestream";

/// The coin's page on pump.fun, where its livestream plays.
pub fn coin_url(mint: &str) -> String {
    format!("https://pump.fun/coin/{mint}")
}

/// pump.fun's answer about `mint`: live or not, or `None` when it can't be
/// read as an answer about this coin.
pub fn parse(body: &[u8], mint: &str) -> Option<bool> {
    let v: Value = serde_json::from_slice(body).ok()?;
    if let Some(m) = v.get("mintId").and_then(Value::as_str)
        && m != mint
    {
        return None;
    }
    v.get("isLive")?.as_bool()
}

/// Whether the setting turns the check off ("off", "0", "false", "no").
pub fn turned_off(setting: Option<&str>) -> bool {
    setting.is_some_and(|s| {
        matches!(
            s.trim().to_ascii_lowercase().as_str(),
            "off" | "0" | "false" | "no"
        )
    })
}

/// The check: the last answer and when it was asked for.
pub struct PumpLive {
    url: String,
    mint: String,
    http: reqwest::Client,
    /// When the last read finished, and its answer (`None`: unknown).
    last: Mutex<Option<(Instant, Option<bool>)>>,
    /// A read is under way.
    busy: AtomicBool,
}

impl PumpLive {
    pub fn new(url: &str, mint: &str) -> PumpLive {
        PumpLive {
            url: url.to_string(),
            mint: mint.to_string(),
            http: reqwest::Client::builder()
                .timeout(TIMEOUT)
                .user_agent(super::site::user_agent())
                .build()
                .unwrap_or_default(),
            last: Mutex::new(None),
            busy: AtomicBool::new(false),
        }
    }

    /// The feed's `stream`: `{live, url}` once pump.fun has answered, else
    /// null. Starts a read in the background when the last one finished
    /// [`EVERY`] ago or more (or there hasn't been one); never waits for it.
    pub fn feed(self: &Arc<Self>) -> Value {
        let (due, answer) = {
            let g = self.last.lock().unwrap_or_else(|e| e.into_inner());
            (
                g.as_ref().is_none_or(|(at, _)| at.elapsed() >= EVERY),
                g.as_ref().and_then(|(_, a)| *a),
            )
        };
        if due && !self.busy.swap(true, Ordering::AcqRel) {
            let me = self.clone();
            tokio::spawn(async move {
                let a = me.read().await;
                *me.last.lock().unwrap_or_else(|e| e.into_inner()) = Some((Instant::now(), a));
                me.busy.store(false, Ordering::Release);
            });
        }
        match answer {
            Some(live) => json!({"live": live, "url": coin_url(&self.mint)}),
            None => Value::Null,
        }
    }

    /// One read of pump.fun's status; `None` on any failure.
    async fn read(&self) -> Option<bool> {
        let r = self
            .http
            .get(&self.url)
            .query(&[("mintId", self.mint.as_str())])
            .send()
            .await
            .ok()?;
        if !r.status().is_success() {
            return None;
        }
        parse(&r.bytes().await.ok()?, &self.mint)
    }
}

/// Turns the check on for a mainnet edition unless `MB_COMMUNITY_PUMP_LIVE`
/// says off (the startup hook, next to the badge's).
pub fn from_env(mut c: Community) -> Community {
    let var = |k: &str| std::env::var(k).ok().filter(|v| !v.trim().is_empty());
    if c.cfg.network != Network::Mainnet || turned_off(var("MB_COMMUNITY_PUMP_LIVE").as_deref()) {
        return c;
    }
    let url = var("MB_COMMUNITY_PUMP_LIVE_URL").unwrap_or_else(|| DEFAULT_URL.into());
    tracing::info!(url = %url, "community: pump.fun live check on");
    c.pump_live = Some(Arc::new(PumpLive::new(url.trim(), &c.cfg.mint)));
    c
}

#[cfg(test)]
mod tests {
    use super::*;

    const MINT: &str = "9HPjA1uhgKdtGet6DRQaKX7LRNGRKpTEH7M9bcNEpump";

    #[test]
    fn reads_pump_funs_answer() {
        let live = br#"{"id":2665366,"mintId":"9HPjA1uhgKdtGet6DRQaKX7LRNGRKpTEH7M9bcNEpump","creatorAddress":"DScqBTTK81zVTyHBmpAcyrhgfngPa4gtKL86sQjFckxn","streamStartTimestamp":1797629639144,"numParticipants":5,"maxParticipants":0,"isLive":true,"downrankScore":0,"title":"BrainCam","mode":"view-only"}"#;
        assert_eq!(parse(live, MINT), Some(true));
        assert_eq!(
            parse(
                br#"{"mintId":"9HPjA1uhgKdtGet6DRQaKX7LRNGRKpTEH7M9bcNEpump","isLive":false}"#,
                MINT
            ),
            Some(false)
        );
        // Without a mint in the answer, its isLive still counts.
        assert_eq!(parse(br#"{"isLive":true}"#, MINT), Some(true));
        // Another coin's answer, no isLive, not JSON, null: unknown.
        assert_eq!(parse(br#"{"mintId":"other","isLive":true}"#, MINT), None);
        assert_eq!(
            parse(
                br#"{"mintId":"9HPjA1uhgKdtGet6DRQaKX7LRNGRKpTEH7M9bcNEpump"}"#,
                MINT
            ),
            None
        );
        assert_eq!(parse(br#"{"isLive":"yes"}"#, MINT), None);
        assert_eq!(parse(b"<html>", MINT), None);
        assert_eq!(parse(b"null", MINT), None);
        assert_eq!(
            coin_url(MINT),
            "https://pump.fun/coin/9HPjA1uhgKdtGet6DRQaKX7LRNGRKpTEH7M9bcNEpump"
        );
    }

    #[test]
    fn the_setting_turns_it_off() {
        for s in ["off", "OFF", " 0 ", "false", "no"] {
            assert!(turned_off(Some(s)), "{s}");
        }
        for s in [None, Some("on"), Some("1"), Some("yes")] {
            assert!(!turned_off(s), "{s:?}");
        }
    }

    #[tokio::test]
    async fn unknown_until_it_answers_and_after_a_failure() {
        // Nothing listens on port 1: the read fails, and the feed stays null.
        let p = Arc::new(PumpLive::new("http://127.0.0.1:1/livestream", MINT));
        assert_eq!(p.feed(), Value::Null);
        for _ in 0..100 {
            if !p.busy.load(Ordering::Acquire) && p.last.lock().unwrap().is_some() {
                break;
            }
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
        assert_eq!(
            *p.last.lock().unwrap().as_ref().map(|(_, a)| a).unwrap(),
            None
        );
        assert_eq!(p.feed(), Value::Null);
        // A fresh answer is shown, and no new read starts within EVERY.
        *p.last.lock().unwrap() = Some((Instant::now(), Some(true)));
        assert_eq!(p.feed(), json!({"live": true, "url": coin_url(MINT)}));
        assert!(!p.busy.load(Ordering::Acquire));
    }
}

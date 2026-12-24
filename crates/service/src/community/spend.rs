//! Holds on the community's daily model budgets. Before a model call, the
//! most it can cost is held against the day's cap, together with what the
//! day has spent and what the calls under way already hold, one hold at a
//! time; after the call its real cost is recorded where it always is and
//! the hold is let go (when the [`Hold`] drops). So calls made at the same
//! time can never spend past the cap together, and one that could cost more
//! than is left never starts.
//!
//! Two budgets: Ask the Brain's own (`community.ask.daily_usd`, spent in
//! `community_ask_spend`) and the chat's (`chat.daily_usd`, spent in
//! `chat_calls`): the Brain Cam's takes, the coin checks' takes, the
//! screening of holders' questions and the research runs. Every community
//! model call is made in this one process, so the holds are kept in memory;
//! a call cut off by a restart has recorded what it cost by then.

use std::collections::HashMap;
use std::future::Future;
use std::sync::{Arc, Mutex};

use serde_json::Value;

use crate::chat::Price;

/// A daily model budget.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Budget {
    /// `community.ask.daily_usd`.
    Ask,
    /// `chat.daily_usd`.
    Chat,
}

/// What the calls under way hold, per budget.
#[derive(Clone, Default)]
pub struct Holds(Arc<Inner>);

#[derive(Default)]
struct Inner {
    /// One hold is weighed at a time.
    turn: tokio::sync::Mutex<()>,
    held: Mutex<HashMap<Budget, f64>>,
}

/// Dollars held for one call under way, let go when it drops: drop it once
/// the call's real cost is recorded.
#[must_use = "the hold is let go when dropped"]
pub struct Hold {
    holds: Holds,
    budget: Budget,
    usd: f64,
}

impl Hold {
    pub fn usd(&self) -> f64 {
        self.usd
    }
}

impl Drop for Hold {
    fn drop(&mut self) {
        let mut h = self.holds.0.held.lock().unwrap_or_else(|e| e.into_inner());
        let v = h.entry(self.budget).or_insert(0.0);
        *v = (*v - self.usd).max(0.0);
    }
}

impl Holds {
    /// What the calls under way hold on `b` now.
    pub fn held(&self, b: Budget) -> f64 {
        self.0
            .held
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .get(&b)
            .copied()
            .unwrap_or(0.0)
    }

    /// Holds `worst` dollars on `budget` when what the day has spent
    /// (`spent`, read while no other hold is weighed), what is held and
    /// `worst` together fit within `cap`; `None` when they don't, and then
    /// no call may start.
    pub async fn hold<F, Fut>(
        &self,
        budget: Budget,
        cap: f64,
        worst: f64,
        spent: F,
    ) -> anyhow::Result<Option<Hold>>
    where
        F: FnOnce() -> Fut,
        Fut: Future<Output = anyhow::Result<f64>>,
    {
        if !cap.is_finite() || !worst.is_finite() || worst < 0.0 {
            return Ok(None);
        }
        let _turn = self.0.turn.lock().await;
        let spent = spent().await?;
        let mut h = self.0.held.lock().unwrap_or_else(|e| e.into_inner());
        let held = h.get(&budget).copied().unwrap_or(0.0);
        if !spent.is_finite() || spent + held + worst > cap {
            return Ok(None);
        }
        *h.entry(budget).or_insert(0.0) += worst;
        Ok(Some(Hold {
            holds: self.clone(),
            budget,
            usd: worst,
        }))
    }
}

/// Tokens the API adds around a request (its own framing of the system
/// prompt, tools and turns), at most.
const FRAMING_TOKENS: f64 = 2_000.0;

/// The most a call can cost at `p`: every byte of its request (`body` as
/// sent) counted as a token written to the cache (a token is never shorter
/// than a byte, and a cache write is the dearest way to read one), the API's
/// framing, and `max_tokens` written out (thinking included).
pub fn worst_usd(p: &Price, body: &Value, max_tokens: u64) -> f64 {
    worst_usd_with(p, body, 0, max_tokens)
}

/// [`worst_usd`] for a request that may yet grow by up to `extra_bytes`
/// (data still to be looked up before it is sent).
pub fn worst_usd_with(p: &Price, body: &Value, extra_bytes: usize, max_tokens: u64) -> f64 {
    let bytes = (serde_json::to_vec(body).map(|b| b.len()).unwrap_or(0) + extra_bytes) as f64;
    ((bytes + FRAMING_TOKENS) * p.input.max(p.cache_write) + max_tokens as f64 * p.output) / 1e6
}

/// The dearest price a call to `model` may be billed at: its own, or a
/// dearer model's when the API may hand a refused reply to another
/// (`chat::PRICES`: an unknown model is priced as the dearest).
pub fn dearest(model: &str) -> Price {
    let own = crate::chat::price(model);
    crate::chat::PRICES
        .iter()
        .copied()
        .filter(|p| p.output >= own.output)
        .max_by(|a, b| a.output.total_cmp(&b.output))
        .unwrap_or(own)
}

/// Holds `worst` on the chat's budget for a background stream (the
/// narratives' reading, the substance check, the culture radar, the strategy
/// lab): as [`hold_chat`], but never into the last
/// `community.chat_reserve_usd` of the day's `chat.daily_usd`, kept for the
/// Brain Cam's takes, the coin checks' takes, the screening of holders'
/// questions and the research runs (TM-49). Held under the same key as
/// theirs, so the two can't pass the cap together.
pub async fn hold_chat_background(
    svc: &crate::Service,
    holds: &Holds,
    worst: f64,
) -> anyhow::Result<Option<Hold>> {
    let pg = &svc.store.pg;
    let st = crate::settings::load(pg)
        .await
        .map_err(|e| anyhow::anyhow!("{e:?}"))?;
    let cap = st.f64("chat.daily_usd") - st.f64("community.chat_reserve_usd").max(0.0);
    holds
        .hold(Budget::Chat, cap, worst, || async {
            mb_store::chat::spent_today(pg).await
        })
        .await
}

/// Holds `worst` on the chat's budget (`chat.daily_usd`) against what the
/// day's chat calls have cost.
pub async fn hold_chat(
    svc: &crate::Service,
    holds: &Holds,
    worst: f64,
) -> anyhow::Result<Option<Hold>> {
    let pg = &svc.store.pg;
    let cap = crate::settings::load(pg)
        .await
        .map_err(|e| anyhow::anyhow!("{e:?}"))?
        .f64("chat.daily_usd");
    holds
        .hold(Budget::Chat, cap, worst, || async {
            mb_store::chat::spent_today(pg).await
        })
        .await
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[tokio::test]
    async fn calls_at_once_never_pass_the_cap() {
        // $9.95 of $10 spent; each call may cost up to $0.02 and costs $0.01.
        let holds = Holds::default();
        let spent = Arc::new(Mutex::new(9.95f64));
        let peak = Arc::new(Mutex::new(0.0f64));
        let mut runs = vec![];
        for _ in 0..40 {
            let (holds, spent, peak) = (holds.clone(), spent.clone(), peak.clone());
            runs.push(tokio::spawn(async move {
                let s = spent.clone();
                let h = holds
                    .hold(
                        Budget::Ask,
                        10.0,
                        0.02,
                        || async move { Ok(*s.lock().unwrap()) },
                    )
                    .await
                    .unwrap();
                let Some(h) = h else { return false };
                {
                    let now = *spent.lock().unwrap() + holds.held(Budget::Ask);
                    let mut p = peak.lock().unwrap();
                    *p = p.max(now);
                }
                tokio::task::yield_now().await;
                // The call's real cost recorded, then the hold let go.
                *spent.lock().unwrap() += 0.01;
                drop(h);
                true
            }));
        }
        let mut made = 0;
        for r in runs {
            made += r.await.unwrap() as usize;
        }
        let spent = *spent.lock().unwrap();
        assert!(spent <= 10.0 + 1e-9, "{spent}");
        assert!(*peak.lock().unwrap() <= 10.0 + 1e-9);
        assert!((1..=5).contains(&made), "{made}");
        assert_eq!(holds.held(Budget::Ask), 0.0, "every hold let go");
        // The other budget is apart.
        assert!(
            holds
                .hold(Budget::Chat, 1.0, 0.5, || async { Ok(0.0) })
                .await
                .unwrap()
                .is_some()
        );
    }

    #[test]
    fn the_worst_a_call_can_cost_bounds_what_it_does_cost() {
        let p = crate::chat::price("claude-sonnet-5-5");
        let body = json!({"system": "x".repeat(10_000), "messages": [{"role": "user", "content": "y".repeat(5_000)}]});
        let w = worst_usd(&p, &body, 4000);
        // About 17,000 tokens at the cache-write price and 4,000 out.
        assert!(
            (w - (17_100.0 * 2.5 + 4000.0 * 10.0) / 1e6).abs() < 0.001,
            "{w}"
        );
        assert_eq!(dearest("claude-sonnet-5-5").model, "claude-fable-5-2");
        assert_eq!(dearest("claude-fable-5-2").model, "claude-fable-5-2");
    }
}

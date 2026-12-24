//! The confirmation job (every minute; one run at a time):
//!
//! 1. Confirmations left `sending` for 10 minutes (the brain stopped mid
//!    call) go back to pending; any whose share is gone are cancelled;
//!    visits and sharers' hashes older than `keep_days` are pruned, except
//!    those of a share that still counts toward a bounty.
//! 2. Without the key, or with `community.go.on` false, nothing else
//!    happens: nothing is sent and no confirmation is made.
//! 3. Bounties pump.fun hasn't confirmed yet are looked up (a few a run).
//! 4. For each live bounty, shares that reached its count (made since it,
//!    one per wallet) become confirmations: `pending` when the wallet holds
//!    or stakes enough (and isn't one of the site's own), else `waiting`,
//!    looked at again every hour (in 5 minutes when the chain couldn't be
//!    read).
//! 5. Due pending confirmations of bounties that count now (live, confirmed
//!    by pump.fun, not ended; checked again just before each is sent) are
//!    sent, oldest first, within the minute's and the day's calls. A 2xx is
//!    a confirmation only when it is pump.fun's verification of this wallet
//!    for this bounty ([`answered`]); one about another wallet or bounty is
//!    given up. A 429 stops the run and waits a minute; 5xx, no answer and a
//!    2xx that isn't a verification are tried again with backoff (1, 2, 4…
//!    minutes, at most an hour; given up after [`MAX_TRIES`]); another 4xx
//!    is given up at once (the owner can try it again); a refused key or the
//!    day's cap stops the run.

use std::time::{Duration, Instant};

use chrono::{DateTime, Duration as Span, Utc};
use mb_store::community_go::{self as store, Bounty, Checked};
use serde::Serialize;

use super::api::{self, Next};
use super::{Cfg, NotYet, eligible, live};
use crate::Service;
use crate::community::Community;
use crate::community::fetch::{self, FetchError, Fetched};

/// Tries before a confirmation is given up.
pub const MAX_TRIES: i32 = 8;
/// Bounties looked up a run at most.
pub const CHECKS_PER_RUN: usize = 3;
/// How long a bounty that couldn't be looked up waits for the next try.
pub const RECHECK: Span = Span::minutes(10);
/// How long a waiting confirmation waits before the wallet is read again.
pub const WAIT: Span = Span::hours(1);
/// … when the chain couldn't be read at all.
pub const UNREAD_WAIT: Span = Span::minutes(5);

/// When a wallet that can't be confirmed yet is looked at again.
fn wait_for(n: &NotYet) -> Span {
    match n {
        NotYet::Unread => UNREAD_WAIT,
        _ => WAIT,
    }
}
/// A confirmation `sending` longer than this was cut off.
pub const STUCK: Span = Span::minutes(10);

/// What a run did (for logs and tests).
#[derive(Clone, Debug, Default, PartialEq, Serialize)]
pub struct Pass {
    /// Why nothing was sent, when nothing could be.
    pub idle: Option<&'static str>,
    pub checked: usize,
    pub made: usize,
    pub waiting: usize,
    pub sent: usize,
    pub verified: usize,
    pub retry: usize,
    pub failed: usize,
    pub cancelled: u64,
    /// Why sending stopped early.
    pub stopped: Option<&'static str>,
}

/// What a 2xx answer to a verification came to.
#[derive(Clone, Debug, PartialEq)]
pub enum Answer {
    /// pump.fun's verification of this wallet for this bounty, and when.
    Verified {
        at: DateTime<Utc>,
        already: Option<bool>,
    },
    /// About another wallet or bounty.
    Other,
    /// Not a verification (why, in words).
    Unclear(&'static str),
}

/// Reads a 2xx answer: a confirmation only when it has the verification's
/// fields (`taskId` and `subjectAddress` naming this bounty and wallet,
/// `verifiedAt`), or names them and says `alreadyVerified: true` without a
/// time (confirmed as of `now`).
pub fn answered(bytes: &[u8], task: &str, wallet: &str, now: DateTime<Utc>) -> Answer {
    let Some(v) = api::verified(bytes) else {
        return Answer::Unclear("pump.fun's answer wasn't JSON");
    };
    if v.subject.as_deref().is_some_and(|s| s != wallet)
        || v.task_id
            .as_deref()
            .is_some_and(|t| !t.eq_ignore_ascii_case(task))
    {
        return Answer::Other;
    }
    match (&v.task_id, &v.subject, v.verified_at) {
        (None, ..) => Answer::Unclear("pump.fun's answer had no taskId"),
        (_, None, _) => Answer::Unclear("pump.fun's answer had no subjectAddress"),
        // pump.fun says this wallet was verified for this bounty already.
        (.., None) if v.already == Some(true) => Answer::Verified {
            at: now,
            already: Some(true),
        },
        (.., None) => Answer::Unclear("pump.fun's answer had no verifiedAt"),
        (Some(_), Some(_), Some(at)) => Answer::Verified {
            at,
            already: v.already,
        },
    }
}

/// The backoff after `tries` failed tries: 1, 2, 4… minutes, at most an hour.
pub fn backoff(tries: i32) -> Span {
    let m = 1i64 << (tries.clamp(1, 7) - 1);
    Span::minutes(m.min(60))
}

/// A call to pump.fun within the minute's calls: `None` when none is left
/// this minute (or pump.fun asked us to wait).
async fn call(
    svc: &Service,
    c: &Community,
    cfg: &Cfg,
    now: DateTime<Utc>,
    req: &fetch::Request,
) -> Option<(Result<Fetched, FetchError>, u64)> {
    if !c.go.take_call(cfg.per_minute, Instant::now()) {
        return None;
    }
    let started = Instant::now();
    let r = api::send(&c.go.fetcher(), &svc.store.pg, cfg.calls_per_day, now, req).await;
    if matches!(r, Err(FetchError::Status(429))) {
        c.go.cool_down(Duration::from_secs(60));
    }
    Some((r, started.elapsed().as_millis() as u64))
}

/// What looking a bounty up came to.
#[derive(Clone, Debug, PartialEq)]
pub enum Looked {
    /// pump.fun has it (stored with its details).
    Found,
    /// pump.fun has no such bounty (404).
    NotFound,
    /// pump.fun refused (another 4xx): its status.
    Refused(u16),
    /// Couldn't be looked up now (no key, a 429 or 5xx, no answer, the
    /// minute's or day's calls): why, in words.
    Later(String),
}

/// What pump.fun said about a bounty: what it came to, what to store, and a
/// link to its page on pump.fun when the answer had one. Writes nothing.
pub async fn fetch_bounty(
    svc: &Service,
    c: &Community,
    cfg: &Cfg,
    task: &str,
) -> (Looked, Checked, Option<String>) {
    let now = c.now();
    let later = |why: &str| {
        (
            Looked::Later(why.to_string()),
            Checked {
                state: "failed".into(),
                ..Default::default()
            },
            None,
        )
    };
    let Some(key) = c.go.key() else {
        return later("pump.fun's key isn't set (PUMP_GO_API_KEY)");
    };
    let req = api::bounty_request(task, &key, &cfg.origin);
    let Some((r, _)) = call(svc, c, cfg, now, &req).await else {
        return later("the minute's calls to pump.fun are used up");
    };
    match r {
        Ok(f) => {
            let (details, info) = api::bounty_info(&f.bytes);
            let evidence = fetch::keep(svc, "go.bounty", &f, now).await;
            (
                Looked::Found,
                Checked {
                    state: "found".into(),
                    status: Some(f.status as i32),
                    title: info.title,
                    ends_at: info.ends_at,
                    details,
                    evidence: evidence.map(|h| h.to_vec()),
                },
                info.link,
            )
        }
        Err(FetchError::Status(404)) => (
            Looked::NotFound,
            Checked {
                state: "not_found".into(),
                status: Some(404),
                ..Default::default()
            },
            None,
        ),
        Err(e) => {
            let looked = match (api::after(&e).1, &e) {
                (Next::Refused, FetchError::Status(s)) => Looked::Refused(*s),
                _ => Looked::Later(format!("pump.fun: {e}")),
            };
            (
                looked,
                Checked {
                    state: "failed".into(),
                    status: api::status_of(&e),
                    ..Default::default()
                },
                None,
            )
        }
    }
}

/// Stores what pump.fun said about a bounty (and its link, when the owner
/// gave none).
pub async fn record_check(
    svc: &Service,
    c: &Community,
    task: &str,
    checked: &Checked,
    link: Option<&str>,
) -> anyhow::Result<()> {
    let pg = &svc.store.pg;
    store::set_checked(pg, task, checked, c.now()).await?;
    if let Some(l) = link {
        sqlx::query(
            "UPDATE community_go_bounties SET link = $2 WHERE task_id = $1 AND link IS NULL",
        )
        .bind(task)
        .bind(l)
        .execute(pg)
        .await?;
    }
    Ok(())
}

/// Looks a bounty up on pump.fun and records what it said.
pub async fn look_up(
    svc: &Service,
    c: &Community,
    cfg: &Cfg,
    b: &Bounty,
) -> anyhow::Result<Looked> {
    let (looked, checked, link) = fetch_bounty(svc, c, cfg, &b.task_id).await;
    record_check(svc, c, &b.task_id, &checked, link.as_deref()).await?;
    Ok(looked)
}

/// One run (see the module doc).
pub async fn run(svc: &Service, c: &Community) -> anyhow::Result<Pass> {
    let Ok(_one) = c.go.running.try_lock() else {
        return Ok(Pass {
            idle: Some("running"),
            ..Default::default()
        });
    };
    let pg = &svc.store.pg;
    let now = c.now();
    let st = crate::settings::load(pg).await?;
    let cfg = Cfg::from_settings(&st);
    let mut pass = Pass::default();
    store::recover_sending(pg, now - STUCK, now).await?;
    pass.cancelled += store::cancel_gone(pg, now).await?;
    store::prune(
        pg,
        now - Span::days(cfg.keep_days),
        now.date_naive() - Span::days(2),
        now,
    )
    .await?;
    if !cfg.on {
        pass.idle = Some("off");
        return Ok(pass);
    }
    if !c.go.has_key() {
        pass.idle = Some("no_key");
        return Ok(pass);
    }

    // Bounties pump.fun hasn't confirmed yet.
    let bounties = store::bounties(pg, false).await?;
    for b in bounties
        .iter()
        .filter(|b| {
            b.state != "removed" && matches!(b.check_state.as_str(), "unchecked" | "failed")
        })
        .filter(|b| b.checked_at.is_none_or(|t| now - t >= RECHECK))
        .take(CHECKS_PER_RUN)
    {
        look_up(svc, c, &cfg, b).await?;
        pass.checked += 1;
    }
    let bounties = store::bounties(pg, false).await?;

    // Shares that reached a live bounty's count.
    for b in bounties.iter().filter(|b| live(b, now)) {
        for x in store::crossed(pg, &b.task_id, b.since, b.visitors, 200).await? {
            let ok = eligible(c, &st, &cfg, b, &x.wallet).await;
            let why = ok.as_ref().err().map(NotYet::code);
            let id = store::add_attestation(
                pg,
                &store::NewAttestation {
                    task_id: &b.task_id,
                    wallet: &x.wallet,
                    share: &x.share,
                    idem: &api::idempotency_key(&x.share, &b.task_id),
                    visitors: x.visitors.min(i32::MAX as i64) as i32,
                    state: if ok.is_ok() { "pending" } else { "waiting" },
                    why: why.as_deref(),
                    next_at: ok.as_ref().err().map_or(now, |n| now + wait_for(n)),
                    now,
                },
            )
            .await?;
            if id.is_some() {
                pass.made += 1;
                if ok.is_err() {
                    pass.waiting += 1;
                }
            }
        }
    }

    // Waiting ones whose wallet may have enough now.
    for a in store::due_waiting(pg, now, 100).await? {
        let Some(b) = bounties.iter().find(|b| b.task_id == a.task_id) else {
            continue;
        };
        if !live(b, now) {
            continue;
        }
        let ok = eligible(c, &st, &cfg, b, &a.wallet).await;
        let why = ok.as_ref().err().map(NotYet::code);
        store::set_waiting(
            pg,
            a.id,
            ok.is_ok(),
            why.as_deref(),
            ok.as_ref().err().map_or(now, |n| now + wait_for(n)),
            now,
        )
        .await?;
    }

    // Send.
    let Some(key) = c.go.key() else {
        return Ok(pass);
    };
    for a in store::due_pending(pg, now, cfg.per_minute as i64).await? {
        // The bounty as it is now (paused, removed or ended since the
        // list was read: not sent).
        if !store::bounty(pg, &a.task_id)
            .await?
            .is_some_and(|b| live(&b, now))
        {
            continue;
        }
        if !store::claim(pg, a.id, now).await? {
            pass.cancelled += 1;
            continue;
        }
        let req = api::verify_request(&a.task_id, &a.wallet, &a.idem, &key, &cfg.origin);
        let Some((r, ms)) = call(svc, c, &cfg, now, &req).await else {
            store::unclaim(pg, a.id, now).await?;
            pass.stopped = Some("per_minute");
            break;
        };
        pass.sent += 1;
        let tries = a.tries + 1;
        let ms = Some(ms.min(i32::MAX as u64) as i32);
        match r {
            Ok(f) => match answered(&f.bytes, &a.task_id, &a.wallet, now) {
                Answer::Verified { at, already } => {
                    store::record_try(
                        pg,
                        a.id,
                        &store::Outcome {
                            state: "verified",
                            next_at: None,
                            verified_at: Some(at),
                            already,
                            status: Some(f.status as i32),
                            outcome: if already == Some(true) {
                                "already"
                            } else {
                                "verified"
                            },
                            error: None,
                            ms,
                            now,
                        },
                    )
                    .await?;
                    pass.verified += 1;
                }
                // About another wallet or bounty: given up, for the owner
                // to look at.
                Answer::Other => {
                    store::record_try(
                        pg,
                        a.id,
                        &store::Outcome {
                            state: "failed",
                            next_at: None,
                            verified_at: None,
                            already: None,
                            status: Some(f.status as i32),
                            outcome: "mismatch",
                            error: Some("pump.fun's answer named another wallet or bounty"),
                            ms,
                            now,
                        },
                    )
                    .await?;
                    pass.failed += 1;
                }
                // Not a verification (no JSON, `{}`, a pending status, a
                // field missing): tried again as a server error is, given
                // up after MAX_TRIES (the owner can try it again).
                Answer::Unclear(why) => {
                    let give_up = tries >= MAX_TRIES;
                    store::record_try(
                        pg,
                        a.id,
                        &store::Outcome {
                            state: if give_up { "failed" } else { "pending" },
                            next_at: (!give_up).then(|| now + backoff(tries)),
                            verified_at: None,
                            already: None,
                            status: Some(f.status as i32),
                            outcome: "bad_answer",
                            error: Some(why),
                            ms,
                            now,
                        },
                    )
                    .await?;
                    if give_up {
                        pass.failed += 1;
                    } else {
                        pass.retry += 1;
                    }
                }
            },
            Err(FetchError::DailyCap) => {
                // Not sent: the try isn't counted.
                store::unclaim(pg, a.id, now).await?;
                pass.sent -= 1;
                pass.stopped = Some("daily_cap");
                break;
            }
            Err(e) => {
                let (outcome, next) = api::after(&e);
                let give_up = next == Next::Refused || tries >= MAX_TRIES;
                let state = if give_up { "failed" } else { "pending" };
                let wait = match next {
                    Next::Slow => backoff(tries).max(Span::minutes(1)),
                    _ => backoff(tries),
                };
                let words = format!("{e}");
                store::record_try(
                    pg,
                    a.id,
                    &store::Outcome {
                        state,
                        next_at: (!give_up).then_some(now + wait),
                        verified_at: None,
                        already: None,
                        status: api::status_of(&e),
                        outcome,
                        error: Some(&words),
                        ms,
                        now,
                    },
                )
                .await?;
                if give_up {
                    pass.failed += 1;
                } else {
                    pass.retry += 1;
                }
                match next {
                    Next::Slow => {
                        pass.stopped = Some("rate_limited");
                        break;
                    }
                    Next::Stop => {
                        pass.stopped = Some(outcome);
                        break;
                    }
                    _ => {}
                }
            }
        }
    }
    if pass.made + pass.sent + pass.checked > 0 {
        tracing::info!(
            made = pass.made,
            sent = pass.sent,
            verified = pass.verified,
            retry = pass.retry,
            failed = pass.failed,
            "go: confirmations"
        );
    }
    Ok(pass)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_verification_of_this_wallet_and_bounty_confirms() {
        const T: &str = "3f2504e0-4f89-11d3-9a0c-0305e82c3301";
        const W: &str = "W1";
        let at = chrono::TimeZone::with_ymd_and_hms(&Utc, 2026, 12, 20, 10, 0, 0).unwrap();
        let now = chrono::TimeZone::with_ymd_and_hms(&Utc, 2026, 12, 20, 12, 0, 0).unwrap();
        let read = |v: serde_json::Value| answered(v.to_string().as_bytes(), T, W, now);
        assert_eq!(
            read(serde_json::json!({"taskId": T, "subjectAddress": W,
                                    "verifiedAt": "2026-12-20T10:00:00Z", "alreadyVerified": true})),
            Answer::Verified {
                at,
                already: Some(true)
            }
        );
        // Upper-case task ids are the same bounty.
        assert!(matches!(
            read(
                serde_json::json!({"data": {"taskId": T.to_uppercase(), "subjectAddress": W,
                                             "verifiedAt": 1_797_760_800}})
            ),
            Answer::Verified { .. }
        ));
        for v in [
            serde_json::json!({}),
            serde_json::json!({"status": "pending"}),
            serde_json::json!({"error": "try later"}),
            serde_json::json!({"taskId": T, "subjectAddress": W}),
            serde_json::json!({"taskId": T, "verifiedAt": "2026-12-20T10:00:00Z"}),
            serde_json::json!({"subjectAddress": W, "verifiedAt": "2026-12-20T10:00:00Z"}),
            serde_json::json!({"taskId": T, "subjectAddress": W, "verifiedAt": "soon"}),
        ] {
            assert!(matches!(read(v.clone()), Answer::Unclear(_)), "{v}");
        }
        assert!(matches!(
            answered(b"not json", T, W, now),
            Answer::Unclear(_)
        ));
        // Already verified, without a time (review F6): confirmed as of now;
        // without its say-so, still unclear.
        assert_eq!(
            read(serde_json::json!({"taskId": T, "subjectAddress": W, "alreadyVerified": true})),
            Answer::Verified {
                at: now,
                already: Some(true)
            }
        );
        assert!(matches!(
            read(serde_json::json!({"taskId": T, "subjectAddress": W, "alreadyVerified": false})),
            Answer::Unclear(_)
        ));
        assert_eq!(
            read(serde_json::json!({"taskId": T, "subjectAddress": "W2", "alreadyVerified": true})),
            Answer::Other
        );
        assert_eq!(
            read(serde_json::json!({"taskId": T, "subjectAddress": "W2",
                                    "verifiedAt": "2026-12-20T10:00:00Z"})),
            Answer::Other
        );
        assert_eq!(
            read(serde_json::json!({"taskId": "other", "subjectAddress": W})),
            Answer::Other
        );
    }

    #[test]
    fn backoff_doubles_to_an_hour() {
        let m = |t| backoff(t).num_minutes();
        assert_eq!((m(1), m(2), m(3), m(4)), (1, 2, 4, 8));
        assert_eq!(m(7), 60);
        assert_eq!(m(50), 60);
        assert_eq!(m(0), 1);
    }
}

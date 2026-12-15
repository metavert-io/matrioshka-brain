//! Reconciliation (6.5): the core's live positions against the chain.

use std::collections::{BTreeSet, HashMap, HashSet};
use std::sync::atomic::Ordering;

use anyhow::{Context, Result};
use base64::Engine as _;
use mb_chain::programs::NATIVE_MINT;
use mb_chain::{Address, Signature};
use mb_contracts::exec::{Intent, LiveBalance, LiveFill, LiveStatus};
use mb_contracts::legacy::exec_v4::UNKNOWN_ASSET;
use mb_types::{Pubkey, now_us};
use serde_json::json;

use crate::run::{Ctx, count, log, not_landed};
use crate::state::SigRecord;
use crate::{Out, Snapshot};

const TOKEN_PROGRAMS: [Address; 2] = [
    Address::from_str_const("TokenkegQfeZyiNwAJbNbGKPFXCWuBvf9Ss623VQ5DA"),
    Address::from_str_const("TokenzQdBNbLqP5VEhdkAS6EPFLC1PHnBqCXEpPxuEb"),
];

/// One pass. Returns false when it should run again soon (the core hasn't
/// applied every result yet, or something moved while it looked).
pub(crate) async fn reconcile(ctx: &Ctx, snap: Snapshot, e0: u64) -> bool {
    if snap.applied < e0 {
        return false;
    }
    let mut unresolved = 0u32;
    // Results this pass emits itself (step 2 tells them from others).
    let mut own = 0u64;

    // 1. Live intents with no result that nothing here is working on.
    for h in &snap.positions {
        let Some(it) = &h.pending else { continue };
        let rec = {
            // Holding the in-flight lock, as `Ctx::start` does: an intent
            // either started before this look (in flight, skipped) or is
            // reported never sent here and refused if it arrives later.
            let inflight = ctx.inflight.lock().unwrap();
            let mut finished = ctx.finished.lock().unwrap();
            if inflight.contains_key(&it.id) || finished.contains(&it.id) {
                continue;
            }
            let rec = ctx.state.lock().unwrap().get(it.id).cloned();
            if rec.is_none() {
                finished.insert(it.id);
            }
            rec
        };
        let lf = match rec {
            // Never signed, so never sent (and now never will be).
            None => Some(not_landed(it, "", "never sent")),
            Some(r) if r.position != it.position => {
                log(&format!(
                    "intent {}: the state file names position {}, the core {}",
                    it.id, r.position, it.position
                ));
                None
            }
            Some(r) => resolve(ctx, it, &r).await,
        };
        match lf {
            Some(lf) => {
                let status = lf.status;
                log(&format!("intent {}: reconciled as {status:?}", it.id));
                ctx.finished.lock().unwrap().insert(it.id);
                ctx.update_status(|s| count(s, status));
                ctx.emit(Out::Fill(lf));
                own += 1;
            }
            None => unresolved += 1,
        }
    }
    // Those results touch only tokens with a transaction pending, which
    // the balance check skips. Anything else emitted since the snapshot
    // (counted against `e0`, the count when it was taken, not now: a
    // transaction that landed during step 1 isn't in the snapshot either)
    // means the snapshot is behind: look again.

    // 2. The wallet's balances against the positions. The signer is asked
    // again each time: the owner may have changed the mandate.
    ctx.forget_authority();
    let owner = match ctx.authority().await {
        Ok(a) => a.owner(),
        Err(e) => {
            ctx.trouble(Some(e));
            ctx.update_status(|s| s.unresolved = unresolved);
            return true;
        }
    };
    let busy: HashSet<Pubkey> = ctx
        .inflight
        .lock()
        .unwrap()
        .values()
        .copied()
        .chain(
            snap.positions
                .iter()
                .filter(|h| h.pending.is_some())
                .map(|h| h.asset),
        )
        .collect();
    let mut tokens: BTreeSet<Pubkey> = ctx.state.lock().unwrap().assets().clone();
    tokens.extend(snap.positions.iter().map(|h| h.asset));
    tokens.retain(|t| *t != UNKNOWN_ASSET && *t != mb_chain::pubkey(&NATIVE_MINT));
    tokens.retain(|t| !busy.contains(t));
    let before: HashSet<u64> = ctx.inflight.lock().unwrap().keys().copied().collect();
    let found = match balances(ctx, owner).await {
        Ok(b) => b,
        Err(e) => {
            ctx.trouble(Some(format!("token balances: {e:#}")));
            ctx.update_status(|s| s.unresolved = unresolved);
            return true;
        }
    };
    let started = ctx
        .inflight
        .lock()
        .unwrap()
        .iter()
        .any(|(id, a)| !before.contains(id) && tokens.contains(a));
    if behind(e0, own, ctx.emitted.load(Ordering::SeqCst)) || started {
        // A result arrived, or a transaction in one of these tokens
        // started, while we read: look again once things settle.
        ctx.update_status(|s| s.unresolved = unresolved);
        return false;
    }
    for t in tokens {
        let expected: u64 = snap
            .positions
            .iter()
            .filter(|h| h.asset == t)
            .map(|h| h.base)
            .sum();
        let got = found.get(&t).copied().unwrap_or(0);
        let before = ctx.flagged.lock().unwrap().get(&t).copied();
        let report = if got != expected {
            if before != Some((expected, got)) {
                log(&format!(
                    "token {t}: the wallet holds {got}, the positions {expected}: blocked"
                ));
                ctx.flagged.lock().unwrap().insert(t, (expected, got));
                true
            } else {
                false
            }
        } else if before.is_some() {
            log(&format!("token {t}: agrees again ({got})"));
            ctx.flagged.lock().unwrap().remove(&t);
            true
        } else {
            false
        };
        if report {
            ctx.trouble(None);
            ctx.update_status(|_| {});
            ctx.emit(Out::Balance(LiveBalance {
                asset: t,
                expected,
                found: got,
                at: now_us(),
            }));
        }
    }
    ctx.trouble(None);
    ctx.update_status(|s| {
        s.unresolved = unresolved;
        s.reconciled_at = now_us();
    });
    true
}

/// Whether results went out since the snapshot (taken when `e0` had been
/// emitted) other than the `own` this pass emitted: the snapshot doesn't
/// have them, so its balances can't be compared yet.
fn behind(e0: u64, own: u64, now: u64) -> bool {
    now != e0 + own
}

/// What became of a signed transaction: its fill if it landed, not landed
/// if its blockhash expired without it; None while that isn't known.
async fn resolve(ctx: &Ctx, it: &Intent, r: &SigRecord) -> Option<LiveFill> {
    let sig: Signature = r.signature.parse().ok()?;
    let landed = |s: &Option<mb_chain::rpc::SigStatus>| {
        s.as_ref().is_some_and(|s| s.confirmation != "processed")
    };
    match ctx.rpc.signature_status(&sig).await {
        Ok(s) if landed(&s) => {
            let f = ctx.read_fill(&sig, it).await?;
            debug_assert!(f.status != LiveStatus::Unknown);
            Some(f)
        }
        Ok(None) => {
            let h = ctx.rpc.block_height().await.ok()?;
            if h <= r.last_valid_block_height {
                return None;
            }
            // Expired; one last look, in case it landed in between.
            match ctx.rpc.signature_status(&sig).await {
                Ok(None) => Some(not_landed(it, &r.signature, "blockhash expired")),
                _ => None,
            }
        }
        Ok(Some(_)) => None,
        Err(e) => {
            ctx.trouble(Some(format!("signature status: {e:#}")));
            None
        }
    }
}

/// The owner's token balances by mint (Token and Token-2022 accounts).
async fn balances(ctx: &Ctx, owner: Address) -> Result<HashMap<Pubkey, u64>> {
    let mut out: HashMap<Pubkey, u64> = HashMap::new();
    for p in TOKEN_PROGRAMS {
        let v = ctx
            .rpc
            .call(
                "getTokenAccountsByOwner",
                json!([owner.to_string(), { "programId": p.to_string() },
                       { "encoding": "base64", "commitment": "confirmed" }]),
            )
            .await?;
        for a in v["value"].as_array().context("token accounts")? {
            let d = base64::engine::general_purpose::STANDARD
                .decode(a["account"]["data"][0].as_str().context("account data")?)?;
            anyhow::ensure!(d.len() >= 72, "a token account too short");
            let mint = Pubkey(d[..32].try_into().unwrap());
            let amount = u64::from_le_bytes(d[64..72].try_into().unwrap());
            *out.entry(mint).or_default() += amount;
        }
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::behind;

    /// A fill that went out while step 1 ran (before this pass's own
    /// results) is counted against the snapshot's count, not missed.
    #[test]
    fn results_since_the_snapshot_mean_look_again() {
        assert!(!behind(5, 0, 5));
        assert!(!behind(5, 2, 7), "only this pass's own");
        assert!(behind(5, 0, 6), "one landed during step 1");
        assert!(behind(5, 2, 8), "one besides this pass's own");
    }
}

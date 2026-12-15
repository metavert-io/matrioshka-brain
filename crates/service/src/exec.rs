//! Policies, the kill switch and the Execution view. Everything here is
//! paper trading. Reading is public; changing anything is owner-only.

use chrono::{Duration, Utc};
use mb_contracts::ToEngine;
use mb_contracts::exec::PolicyCmd;
use mb_contracts::policy::Policy;
use mb_store::exec as sx;
use serde_json::{Value, json};

use crate::{Caller, Result, Service, ServiceError};

fn hex(b: &[u8]) -> String {
    b.iter().map(|x| format!("{x:02x}")).collect()
}

/// Held while a policy is stored or its intent changes, by the owner or an
/// agent, so a check of what is running (provenance, the count of agent
/// policies, the next version) still holds when the write lands. Held only
/// for the check and the write, never across a replay, so the owner never
/// waits long. One brain serves a database.
pub(crate) static POLICY_WRITES: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());

impl Service {
    /// Queues a policy load, a policy command or the kill switch for the
    /// engine, in order. It never waits (policy writes hold
    /// [`POLICY_WRITES`]) and never drops: the queue is unbounded, which is
    /// safe because only owner and agent actions put anything in it. While
    /// the engine is away the messages wait; the engine link's sync on
    /// connect applies the stored intent too, and since the queue keeps
    /// every change in order, its last message for a policy is the stored
    /// intent either way. Returns whether the engine is connected now.
    pub(crate) fn to_engine(&self, m: ToEngine) -> Result<bool> {
        let Some(tx) = &self.engine_ctl else {
            return Ok(false);
        };
        let connected = self.status.read().unwrap().engine.connected;
        tx.send(m)
            .map_err(|_| ServiceError::Internal(anyhow::anyhow!("engine link stopped")))?;
        Ok(connected)
    }

    /// Checks a policy (structure, hash, every condition, its model, and
    /// that its take-profit clears its costs) and returns its hash.
    pub fn check_policy(&self, p: &Policy) -> std::result::Result<[u8; 32], String> {
        let hash = *blake3::hash(&p.canonical_bytes()).as_bytes();
        mb_engine::core::compile(p.clone(), hash, Some(&self.models_dir()))?;
        mb_engine::core::cost_guard(p, &mb_contracts::exec::CostModel::PESSIMISTIC)?;
        Ok(hash)
    }

    pub(crate) fn models_dir(&self) -> std::path::PathBuf {
        std::env::var("MB_MODELS_DIR")
            .map(Into::into)
            .unwrap_or_else(|_| self.data_dir.join("models"))
    }

    /// Loads (or replaces) a policy: checked, stored, sent to the engine.
    pub async fn policy_load(&self, caller: Caller, body: Value) -> Result<Value> {
        if caller != Caller::Owner {
            return Err(ServiceError::Forbidden);
        }
        let p: Policy = serde_json::from_value(body)
            .map_err(|e| ServiceError::BadRequest(format!("not a policy: {e}")))?;
        // Real money only through the calibration command and its gates.
        if p.mode == mb_contracts::policy::Mode::Live {
            return Err(ServiceError::BadRequest(
                "live policies load only through `mb calibrate live` (POST /api/calibrate), after its gates pass".into(),
            ));
        }
        self.load_checked(p).await
    }

    /// Checks, stores and sends a policy (any mode; callers gate live ones).
    pub(crate) async fn load_checked(&self, p: Policy) -> Result<Value> {
        let _w = POLICY_WRITES.lock().await;
        let hash = self.check_policy(&p).map_err(ServiceError::BadRequest)?;
        if let Some(h) = sx::version_hash(&self.store.pg, &p.name, p.version as i32).await?
            && h != hash
        {
            return Err(ServiceError::BadRequest(format!(
                "{} v{} is already stored with different content: raise the version",
                p.name, p.version
            )));
        }
        let name = p.name.clone();
        let out = self.store_and_send(p, hash).await?;
        // The owner's own policy is no rule-search entrant any more: loading
        // one is how the owner promotes it.
        mb_store::tournament::leave_search(&self.store.pg, &name, "loaded by the owner").await?;
        Ok(out)
    }

    /// Stores a checked policy and sends it to the engine.
    pub(crate) async fn store_and_send(&self, p: Policy, hash: [u8; 32]) -> Result<Value> {
        let stored = serde_json::to_value(&p).map_err(|e| ServiceError::Internal(e.into()))?;
        sx::put_policy(&self.store.pg, &p.name, p.version as i32, &hash, &stored).await?;
        let sent = self.to_engine(ToEngine::Policy {
            hash,
            policy: Box::new(p.clone()),
        })?;
        Ok(json!({
            "name": p.name, "version": p.version, "hash": hex(&hash),
            "mode": p.mode, "sent_to_engine": sent,
        }))
    }

    pub async fn policy_cmd(&self, caller: Caller, name: &str, cmd: PolicyCmd) -> Result<Value> {
        if caller != Caller::Owner {
            return Err(ServiceError::Forbidden);
        }
        let _w = POLICY_WRITES.lock().await;
        self.policy_cmd_locked(name, cmd).await
    }

    /// [`Self::policy_cmd`] for a caller already holding [`POLICY_WRITES`].
    pub(crate) async fn policy_cmd_locked(&self, name: &str, cmd: PolicyCmd) -> Result<Value> {
        let (state, reason) = match &cmd {
            PolicyCmd::Suspend { reason } => ("suspended", reason.as_str()),
            PolicyCmd::Resume => ("active", "resumed by the owner"),
            PolicyCmd::Remove => ("removed", "removed by the owner"),
        };
        if !sx::set_intent(&self.store.pg, name, state, reason).await? {
            return Err(ServiceError::NotFound(format!("no policy named {name}")));
        }
        if state == "removed" {
            // A removed rule-search entrant leaves the tournament now (not
            // at the next pass), so a re-entry starts afresh.
            mb_store::tournament::leave_search(&self.store.pg, name, "policy removed").await?;
        }
        let sent = self.to_engine(ToEngine::PolicyCmd {
            name: name.to_string(),
            cmd,
        })?;
        Ok(json!({ "name": name, "state": state, "sent_to_engine": sent }))
    }

    pub async fn kill(&self, caller: Caller, engaged: bool, flatten: bool) -> Result<Value> {
        if caller != Caller::Owner {
            return Err(ServiceError::Forbidden);
        }
        self.kill_by(engaged, flatten, "owner").await
    }

    /// The kill switch, recorded as set by `by` (the caller checked it is
    /// the owner's, or an approved request's).
    pub(crate) async fn kill_by(&self, engaged: bool, flatten: bool, by: &str) -> Result<Value> {
        let sent = self.to_engine(ToEngine::Kill {
            engaged,
            flatten,
            by: by.into(),
        })?;
        Ok(json!({ "engaged": engaged, "flatten": flatten, "sent_to_engine": sent }))
    }

    pub async fn policies(&self) -> Result<Value> {
        let rows = sx::policies(&self.store.pg).await?;
        let live = self.status.read().unwrap().engine.policies.clone();
        let list: Vec<Value> = rows
            .into_iter()
            .map(|r| {
                let e = live.iter().find(|s| s.name == r.name);
                json!({
                    "name": r.name, "version": r.version, "hash": r.hash,
                    "loaded_at": r.loaded_at, "policy": r.body,
                    "owner_state": r.intent_state, "owner_reason": r.intent_reason,
                    "engine": e.map(|s| json!({
                        "state": s.state.as_str(), "reason": s.reason,
                        "since": s.since, "version": s.version, "hash": hex(&s.hash),
                        "open_positions": s.open_positions,
                        "entries_last_hour": s.entries_last_hour,
                        "realized_pnl_today_sol": s.realized_pnl_today,
                    })),
                })
            })
            .collect();
        Ok(json!({ "mode": "paper", "policies": list }))
    }

    /// Everything the Execution view shows, in one call.
    pub async fn execution(&self) -> Result<Value> {
        let pg = &self.store.pg;
        let now = Utc::now();
        let day = now.date_naive().and_hms_opt(0, 0, 0).unwrap().and_utc();
        let (stats, connected) = {
            let s = self.status.read().unwrap();
            (s.engine.stats.clone(), s.engine.connected)
        };
        let positions: Vec<Value> = sx::open_positions(pg)
            .await?
            .into_iter()
            .map(|(i, f)| json!({ "intent": i, "fill": f }))
            .collect();
        let tail = sx::journal_recent(
            pg,
            &[
                "intent",
                "fill",
                "outcome",
                "refusal",
                "policy_state",
                "kill",
            ],
            None,
            100,
        )
        .await?;
        let fills: Vec<Value> = sx::fills_with_intents(pg, 50)
            .await?
            .into_iter()
            .map(|(f, i)| {
                json!({ "seq": f.seq, "at": f.at, "policy": f.policy,
                "instrument": f.instrument, "record": f.record, "intent": i })
            })
            .collect();
        let outcomes = sx::journal_recent(pg, &["outcome"], None, 50).await?;
        let refusals = sx::refusal_counts(pg, now - Duration::hours(24)).await?;
        let (pnl_day, n_day, w_day) = sx::pnl_since(pg, day).await?;
        let (pnl_all, n_all, w_all) = sx::pnl_since(pg, now - Duration::days(3650)).await?;
        Ok(json!({
            "mode": "paper",
            "engine_connected": connected,
            "engine": stats.map(|s| json!({
                "decide_ns": s.decide_ns,
                "chain_to_receipt_us": s.chain_to_receipt_us,
                "receipt_to_decision_us": s.receipt_to_decision_us,
                "apply_ns": s.apply_ns,
                "latency_stream_us": s.latency_stream_us,
                "feed": s.feed,
                "policies_active": s.policies_active,
                "open_positions": s.open_positions,
                "kill_engaged": s.kill_engaged,
                "journal_seq": s.journal_seq,
                "journal_durable_seq": s.journal_durable_seq,
                "wake_us": s.wake_us,
                "warm": {"on": s.warm_on, "runs": s.warm_runs, "us": s.warm_us},
            })),
            "positions": positions,
            "fills": fills,
            "outcomes": outcomes,
            "refusals_24h": refusals.into_iter().map(|(c, n)| json!({"check": c, "count": n})).collect::<Vec<_>>(),
            "pnl": {
                "today_sol": pnl_day as f64 / 1e9, "trades_today": n_day, "wins_today": w_day,
                "all_sol": pnl_all as f64 / 1e9, "trades_all": n_all, "wins_all": w_all,
            },
            "journal": tail,
        }))
    }
}

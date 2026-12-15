//! Approvals for consequential actions (Phase 7, 7.2).
//!
//! Four actions need the owner: starting the calibration trades (the only
//! way a live policy loads), promoting a model, turning the kill switch off
//! and changing a mandate limit. The owner does them at once. An agent key
//! with the propose scope that asks for one gets back
//! `{"status": "awaiting_approval", "approval": id, "expires_at": …}` and a
//! row in `approvals`; keys below propose are refused as before.
//!
//! The owner approves or declines (`mb approvals`, `/api/approvals…`, the
//! Agents view, or `approval.decide` over MCP with the owner key). On
//! approval the brain re-runs every check the action has against the state
//! of that moment (the calibration gates, the model's stage, the setting's
//! value when it was asked for) and acts only if they pass; otherwise the
//! request ends `failed` with the reason. A request is never acted on
//! stale. Requests expire after `approvals.expiry_hours` (default 24) and
//! can't be approved after that. The agent that asked follows its own
//! requests with `approval.status`.
//!
//! A change to the on-chain mandate (Swig limits) needs the owner's wallet:
//! approving one builds the unsigned transaction and records its summary;
//! the owner signs the same change in the Live view's mandate panel.

use chrono::{Duration, Utc};
use mb_store::approvals::{self as sa, Approval};
use serde_json::{Value, json};

use crate::agent::{Actor, Scope};
use crate::{Caller, Result, Service, ServiceError, settings};

/// The actions that wait for the owner when an agent asks.
pub const GATED: &[&str] = &[
    "calibrate.live",
    "model.promote",
    "kill.off",
    "mandate.change",
];

/// Settings a `mandate.change` may set: the mandate's limits and the
/// signer's own.
fn mandate_key(k: &str) -> bool {
    k.starts_with("mandate.") || k.starts_with("signer.")
}

fn bad(m: impl Into<String>) -> ServiceError {
    ServiceError::BadRequest(m.into())
}

/// A service error as text for an outcome (internal errors stay vague).
fn error_text(e: ServiceError) -> String {
    crate::mcp::error_text(e)
}

fn why(a: &Value) -> Option<String> {
    a.get("reason")
        .or_else(|| a.get("why"))
        .and_then(|v| v.as_str())
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(|s| s.chars().take(500).collect())
}

fn sol(x: f64) -> String {
    let s = format!("{x:.4}");
    let s = s.trim_end_matches('0').trim_end_matches('.');
    format!("{s} SOL")
}

fn show(v: &Value) -> String {
    match v {
        Value::Null => "its default".into(),
        Value::String(s) => s.clone(),
        v => v.to_string(),
    }
}

/// One request as the owner and the agent read it.
fn view(a: &Approval) -> Value {
    json!({
        "id": a.id, "action": a.action, "summary": a.summary,
        "requested_by": a.requested_by, "created_at": a.created_at,
        "expires_at": a.expires_at, "status": a.status,
        "decided_by": a.decided_by, "decided_at": a.decided_at,
        "reason": a.reason, "outcome": a.outcome, "done_at": a.done_at,
        "request": a.request,
    })
}

impl Service {
    /// For a gated action: `None` when the caller acts now (the owner),
    /// the queued request when an agent with the propose scope asked.
    /// Lower scopes never get here (`run` checks the action's scope first).
    pub(crate) async fn queue_if_agent(
        &self,
        actor: &Actor,
        action: &str,
        args: &Value,
    ) -> Result<Option<Value>> {
        if !GATED.contains(&action) || *actor == Actor::Owner {
            return Ok(None);
        }
        actor.need(Scope::Propose, action)?;
        self.request_approval(&actor.who(), action, args)
            .await
            .map(Some)
    }

    /// Records a request for the owner: validated now, so the owner only
    /// sees requests that could be carried out. `requested_by` is the
    /// asker as records name it (`agent:<name>`; the built-in chat's
    /// tools ask as `agent:chat.<id>`).
    pub async fn request_approval(
        &self,
        requested_by: &str,
        action: &str,
        args: &Value,
    ) -> Result<Value> {
        let (request, summary) = self.shape_request(action, args).await?;
        let hours = settings::load(&self.store.pg)
            .await?
            .f64("approvals.expiry_hours");
        let hours = if hours.is_finite() && hours > 0.0 {
            hours
        } else {
            24.0
        };
        let expires = Utc::now() + Duration::seconds((hours * 3600.0) as i64);
        let row = sa::insert(
            &self.store.pg,
            action,
            &request,
            &summary,
            requested_by,
            expires,
        )
        .await?;
        Ok(json!({
            "status": "awaiting_approval",
            "approval": row.id,
            "expires_at": row.expires_at,
            "what": summary,
            "next": format!("The owner approves or declines it; nothing happens until then. Follow it with run approval.status {{\"id\": {}}}.", row.id),
        }))
    }

    /// The request as stored, and what it would do in plain words.
    async fn shape_request(&self, action: &str, a: &Value) -> Result<(Value, String)> {
        let reason = why(a);
        let (mut req, summary) = match action {
            "calibrate.live" => {
                let mut body = crate::calibrate::without_reason(a);
                if let Some(o) = body.as_object_mut() {
                    o.remove("confirm");
                }
                let c: crate::calibrate::CalibrateIn =
                    serde_json::from_value(body).map_err(|e| bad(format!("calibration: {e}")))?;
                crate::calibrate::check_input(&c)?;
                let pools: Vec<String> = c.pools.iter().map(|p| p.to_string()).collect();
                (
                    json!({"pools": c.pools, "trades": c.trades, "size_sol": c.size_sol, "hours": c.hours}),
                    format!(
                        "Start the calibration trades with real money: up to {} round trips of {} on pool {} over {} h, each beside a paper twin. The calibration gates are checked again when you approve.",
                        c.trades,
                        sol(c.size_sol),
                        pools.join(", "),
                        c.hours
                    ),
                )
            }
            "model.promote" => {
                let hash = a
                    .get("hash")
                    .and_then(|v| v.as_str())
                    .ok_or_else(|| bad("`hash` (a string) is required"))?;
                let Some(r) = reason.clone() else {
                    return Err(bad("a reason is required"));
                };
                let row = self.model_row(hash).await?;
                if row.stage != "trial" {
                    return Err(ServiceError::Conflict(format!(
                        "model {} is {}; only a model in trial can be promoted",
                        row.hash, row.stage
                    )));
                }
                (
                    json!({"hash": row.hash}),
                    format!(
                        "Promote the model {} ({}…) from the paper tournament: {r}",
                        row.name,
                        &row.hash[..12]
                    ),
                )
            }
            "kill.off" => {
                // When the switch was last turned on, as the request saw it:
                // turned on again after this, the request is stale.
                let last = mb_store::exec::last_kill_on(&self.store.pg).await?;
                (
                    json!({"kill_on_seq": last.map(|l| l.0), "kill_on_at": last.map(|l| l.1)}),
                    "Turn the kill switch off, so policies may enter trades again.".to_string(),
                )
            }
            "mandate.change" => {
                if let Some(limits) = a.get("limits") {
                    let l: crate::mandate::Limits = serde_json::from_value(limits.clone())
                        .map_err(|e| bad(format!("limits: {e}")))?;
                    if !(l.sol_per_window.is_finite() && l.sol_per_window >= 0.0) {
                        return Err(bad("limits: sol_per_window must be a number of SOL"));
                    }
                    let tokens: Vec<String> = l
                        .tokens
                        .iter()
                        .map(|t| {
                            format!(
                                "{} {}",
                                t.amount,
                                t.symbol.clone().unwrap_or(t.mint.clone())
                            )
                        })
                        .collect();
                    (
                        json!({"limits": limits}),
                        format!(
                            "Change the on-chain mandate: {} may leave the wallet every {} h{}. Your wallet signs this change in the Live view.",
                            sol(l.sol_per_window),
                            l.window_hours.unwrap_or(24.0),
                            if tokens.is_empty() {
                                String::new()
                            } else {
                                format!(", and per window at most {}", tokens.join(", "))
                            }
                        ),
                    )
                } else {
                    let key = a
                        .get("key")
                        .and_then(|v| v.as_str())
                        .ok_or_else(|| bad("give key and value (a mandate or signer setting), or limits (the on-chain mandate)"))?;
                    if !mandate_key(key) {
                        return Err(bad(format!(
                            "{key} isn't a mandate limit: mandate.change sets mandate.* and signer.* settings"
                        )));
                    }
                    let value = a.get("value").cloned().unwrap_or(Value::Null);
                    settings::validate(key, &value).map_err(ServiceError::BadRequest)?;
                    let from = settings::load(&self.store.pg).await?.get(key).clone();
                    if from == value {
                        return Err(bad(format!("{key} is already {}", show(&value))));
                    }
                    let about = settings::key(key).map(|k| k.about).unwrap_or("");
                    (
                        json!({"key": key, "value": value, "from": from}),
                        format!(
                            "Change {key} from {} to {} ({about})",
                            show(&from),
                            show(&value)
                        ),
                    )
                }
            }
            _ => return Err(bad(format!("{action} doesn't go through approvals"))),
        };
        if let Some(r) = &reason {
            req["reason"] = json!(r);
        }
        Ok((req, summary))
    }

    /// Pending requests (with `all`, every request), newest first (owner).
    pub async fn approvals_list(&self, actor: &Actor, all: bool, limit: i64) -> Result<Value> {
        actor.need(Scope::Owner, "the approvals list")?;
        sa::expire(&self.store.pg).await?;
        let rows = sa::list(&self.store.pg, all, None, limit.clamp(1, 500)).await?;
        Ok(json!({
            "approvals": rows.iter().map(view).collect::<Vec<_>>(),
            "pending": rows.iter().filter(|r| r.status == "pending").count(),
        }))
    }

    /// One request (owner).
    pub async fn approval_show(&self, actor: &Actor, id: i64) -> Result<Value> {
        actor.need(Scope::Owner, "an approval")?;
        sa::expire(&self.store.pg).await?;
        let row = sa::get(&self.store.pg, id)
            .await?
            .ok_or_else(|| ServiceError::NotFound(format!("no approval {id}")))?;
        Ok(view(&row))
    }

    /// The asker's own requests (the owner sees every one): one by id, or
    /// the latest.
    pub async fn approval_status(&self, actor: &Actor, id: Option<i64>) -> Result<Value> {
        actor.need(Scope::Read, "approval.status")?;
        sa::expire(&self.store.pg).await?;
        let mine = (*actor != Actor::Owner).then(|| actor.who());
        match id {
            Some(id) => {
                let row = sa::get(&self.store.pg, id)
                    .await?
                    .filter(|r| mine.as_ref().is_none_or(|w| *w == r.requested_by))
                    .ok_or_else(|| ServiceError::NotFound(format!("no approval {id} of yours")))?;
                Ok(view(&row))
            }
            None => {
                let rows = sa::list(&self.store.pg, true, mine.as_deref(), 20).await?;
                Ok(json!({"approvals": rows.iter().map(view).collect::<Vec<_>>()}))
            }
        }
    }

    /// The owner's decision. Approving re-runs the action's checks now and
    /// acts only if they pass; the request ends `approved` with what
    /// happened, or `failed` with why not.
    pub async fn approval_decide(
        &self,
        actor: &Actor,
        id: i64,
        approve: bool,
        reason: Option<&str>,
    ) -> Result<Value> {
        actor.need(Scope::Owner, "deciding an approval")?;
        let pg = &self.store.pg;
        sa::expire(pg).await?;
        let reason = reason.map(str::trim).filter(|s| !s.is_empty());
        let status = if approve { "approved" } else { "declined" };
        let Some(row) = sa::decide(pg, id, status, &actor.who(), reason).await? else {
            return match sa::get(pg, id).await? {
                None => Err(ServiceError::NotFound(format!("no approval {id}"))),
                Some(r) => Err(ServiceError::Conflict(format!(
                    "approval {id} is {}; only a pending request can be decided",
                    r.status
                ))),
            };
        };
        if !approve {
            return Ok(view(&row));
        }
        let (failed, outcome) = self.carry_out(&row).await;
        let done = sa::finish(pg, id, failed, &outcome).await?;
        Ok(view(&done))
    }

    /// Re-checks and does an approved request: (failed, outcome).
    async fn carry_out(&self, a: &Approval) -> (bool, Value) {
        let r = &a.request;
        let note = format!("approval {} (asked by {})", a.id, a.requested_by);
        let reason = r["reason"].as_str().unwrap_or("").to_string();
        let res: Result<(bool, Value)> = async {
            match a.action.as_str() {
                "calibrate.live" => {
                    let mut body = crate::calibrate::without_reason(r);
                    body["confirm"] = json!(true);
                    let v = self.calibrate_live(Caller::Owner, body).await?;
                    if v["loaded"] == json!(true) {
                        Ok((
                            false,
                            json!({"done": "the calibration policies loaded (the paper twin first)",
                                    "policies": v["policies"].as_array().map(|p| p.iter().map(|x| x["name"].clone()).collect::<Vec<_>>()),
                                    "gates": v["gates"]}),
                        ))
                    } else {
                        Ok((
                            true,
                            json!({"refused": "a calibration gate doesn't pass now, so nothing loaded",
                                    "gates": v["gates"], "token_limits_to_add": v["token_limits_to_add"]}),
                        ))
                    }
                }
                "model.promote" => {
                    let hash = r["hash"].as_str().unwrap_or("");
                    let why = if reason.is_empty() {
                        note.clone()
                    } else {
                        format!("{reason} ({note})")
                    };
                    let v = self
                        .model_stage(&Actor::Owner, hash, "promoted", &why)
                        .await?;
                    Ok((false, json!({"done": "promoted", "model": v})))
                }
                "kill.off" => {
                    let then = r["kill_on_seq"].as_i64();
                    if let Some((seq, at)) = mb_store::exec::last_kill_on(&self.store.pg).await?
                        && then.is_none_or(|t| seq > t)
                    {
                        return Ok((
                            true,
                            json!({"refused": format!(
                                "the kill switch was turned on again ({}) after this request was made, so it stays on. Ask again if it should come off now.",
                                at.format("%Y-%m-%d %H:%M UTC"))}),
                        ));
                    }
                    let v = self.kill_by(false, false, &format!("owner, {note}")).await?;
                    Ok((
                        false,
                        json!({"done": "the kill switch is off", "sent_to_engine": v["sent_to_engine"]}),
                    ))
                }
                "mandate.change" if r.get("limits").is_some() => {
                    let v = self.mandate_limits_tx(&r["limits"]).await?;
                    Ok((false, v))
                }
                "mandate.change" => {
                    let key = r["key"].as_str().unwrap_or("");
                    let now = settings::load(&self.store.pg).await?.get(key).clone();
                    if now != r["from"] {
                        return Ok((
                            true,
                            json!({"refused": format!(
                                "{key} changed since the request: it was {} and is {} now. Ask again from the current value.",
                                show(&r["from"]), show(&now))}),
                        ));
                    }
                    let v = self
                        .settings_set(key, r["value"].clone(), &format!("owner, {note}"))
                        .await?;
                    Ok((false, json!({"done": format!("{key} set to {}", show(&r["value"])), "setting": v})))
                }
                other => Err(bad(format!("{other} doesn't go through approvals"))),
            }
        }
        .await;
        match res {
            Ok(x) => x,
            Err(e) => (true, json!({"refused": error_text(e)})),
        }
    }

    /// An on-chain mandate change for the owner's wallet to sign: the
    /// unsigned transaction and its summary. Nothing changes on chain until
    /// the owner signs it.
    pub(crate) async fn mandate_limits_tx(&self, limits: &Value) -> Result<Value> {
        let l: crate::mandate::Limits =
            serde_json::from_value(limits.clone()).map_err(|e| bad(format!("limits: {e}")))?;
        let view = self.mandate_view().await?;
        if view["configured"] != json!(true) {
            return Err(ServiceError::Conflict(format!(
                "the mandate panel isn't running here ({}), so there is no on-chain mandate to change",
                view["reason"].as_str().unwrap_or("not set up")
            )));
        }
        let owner = view["owner"].as_str().ok_or_else(|| {
            ServiceError::Conflict(
                "no Swig wallet has been created yet: create it in the Live view first".into(),
            )
        })?;
        let tx = self
            .mandate_tx(
                Caller::Owner,
                crate::mandate::TxRequest {
                    action: "update".into(),
                    owner: owner.to_string(),
                    limits: Some(l),
                    lamports: None,
                },
            )
            .await?;
        Ok(json!({
            "unsigned": true,
            "summary": tx["summary"], "lines": tx["lines"], "network": tx["network"],
            "tx": tx["tx"],
            "note": "Approved, but nothing has changed on chain yet: only your wallet can sign a mandate change. In the Live view's mandate panel, change the limits to these numbers and sign.",
        }))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mandate_keys_are_the_mandate_and_signer_settings() {
        for k in settings::KEYS {
            let want = k.key.starts_with("mandate.") || k.key.starts_with("signer.");
            assert_eq!(mandate_key(k.key), want, "{}", k.key);
        }
        assert!(!mandate_key("approvals.expiry_hours"));
        assert!(!mandate_key("screen.rules"));
    }

    #[test]
    fn reasons_and_amounts_read_plainly() {
        assert_eq!(
            why(&json!({"reason": "  beat it  "})).as_deref(),
            Some("beat it")
        );
        assert_eq!(why(&json!({"why": "x"})).as_deref(), Some("x"));
        assert_eq!(why(&json!({"reason": " "})), None);
        assert_eq!(sol(0.02), "0.02 SOL");
        assert_eq!(sol(1.0), "1 SOL");
        assert_eq!(show(&Value::Null), "its default");
        assert_eq!(show(&json!(0.06)), "0.06");
    }

    #[test]
    fn the_gated_actions_are_agent_actions() {
        for g in GATED {
            let a = crate::agent::ACTIONS
                .iter()
                .find(|x| x.name == *g)
                .unwrap_or_else(|| panic!("{g} is not an action"));
            assert_eq!(a.scope, Scope::Propose, "{g}");
            assert!(a.about.contains("approv"), "{g}");
        }
    }
}

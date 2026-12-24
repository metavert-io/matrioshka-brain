//! Proof of foresight (Phase 8, 8.4): the anchors on Solana and a record's
//! inclusion proof, for the API (`GET /api/anchors`, `GET
//! /api/proofs/{record}`, both public), the CLI (`mb anchors`, `mb verify`)
//! and agents (`find anchors`, `describe proof`). The brain's anchoring
//! job (`crates/brain/src/anchor.rs`) writes the batches; the format is
//! `mb-anchor/1` (`crates/anchor`).
//!
//! A proof view (`mb-proof-view/1`):
//! `{format, record, state, proof, current_matches, explorer, detail}`.
//! - `state`: `landed` (the proof is complete; check it against the
//!   transaction), `pending` (in a batch whose transaction hasn't landed;
//!   the proof has no `landing` yet), `failed` (in a batch the owner gave
//!   up on before it landed: it never will), `not_batched` (the record
//!   exists but isn't in a batch yet, or never will be), `not_found`.
//! - A record anchored on several networks (anchoring is per network) is
//!   shown from a landed batch on the brain's anchor network if there is
//!   one, else any landed batch, else a pending one, else a failed one.
//! - `current_matches`: whether the record's bytes now (the journal row's
//!   payload; the database row's canonical JSON for the others) equal what
//!   was committed. `null` when nothing was committed.

use mb_anchor::{Kind, RecordRef};
use mb_store::anchors::{self as sa, Batch, Current};
use serde_json::{Value, json};

use crate::{Result, Service, ServiceError};

pub const ANCHORS_FORMAT: &str = "mb-anchors/1";
pub const PROOF_VIEW_FORMAT: &str = "mb-proof-view/1";

/// Solana Explorer's page for a transaction on `network`.
pub fn explorer(signature: &str, network: &str) -> String {
    let base = format!("https://explorer.solana.com/tx/{signature}");
    match network {
        "mainnet" => base,
        "devnet" => format!("{base}?cluster=devnet"),
        // A local validator: Explorer's custom cluster (localhost:8899).
        _ => format!("{base}?cluster=custom"),
    }
}

/// One batch as the API shows it.
pub fn batch_view(b: &Batch) -> Value {
    json!({
        "id": b.id,
        "root": b.root,
        "count": b.count,
        "ranges": b.ranges,
        "memo": b.memo,
        "network": b.network,
        "state": b.state,
        "signature": if b.state == "landed" { b.signature.clone() } else { None },
        "slot": b.slot,
        "block_time": b.block_time,
        "attempts": b.attempts,
        "last_error": b.last_error,
        "created_at": b.created_at,
        "landed_at": b.landed_at,
        "explorer": match (&b.signature, b.state.as_str()) {
            (Some(s), "landed") => Some(explorer(s, &b.network)),
            _ => None,
        },
    })
}

fn kind_name(k: Kind) -> &'static str {
    match k {
        Kind::Journal => "journal record",
        Kind::Policy => "policy version",
        Kind::Model => "model",
        Kind::Memo => "memo",
        Kind::Proposal => "proposal",
        Kind::Community => "the brain's flag",
    }
}

impl Service {
    /// Recent anchor batches, newest first, with the job's state.
    pub async fn anchors(&self, limit: i64) -> Result<Value> {
        let st = self.status.read().unwrap().anchor.clone();
        let batches = sa::batches(&self.store.pg, limit.clamp(1, 500)).await?;
        // The pinned key (MB_ANCHOR_PUBKEY_PINNED) when set and an address:
        // the only one the job anchors with.
        let pin = st.valid_pin().map(str::to_string);
        let key = pin
            .clone()
            .or_else(|| st.anchor_key.clone())
            .or_else(|| batches.first().and_then(|b| b.anchor_key.clone()));
        Ok(json!({
            "format": ANCHORS_FORMAT,
            "network": st.network,
            "anchor_key": key,
            "anchor_key_pinned": pin.is_some(),
            "state": st,
            "pending_leaves": st.pending_leaves,
            "batches": batches.iter().map(batch_view).collect::<Vec<_>>(),
        }))
    }

    /// A record's proof and where it stands (`mb-proof-view/1`).
    pub async fn proof_view(&self, record: &str) -> Result<Value> {
        let r = RecordRef::parse(record).map_err(|e| ServiceError::BadRequest(e.to_string()))?;
        let pg = &self.store.pg;
        let name = format!("{} {}", kind_name(r.kind), r.reference);
        let current = sa::current_content(pg, &r).await?;
        let view = |state: &str,
                    proof: Value,
                    matches: Option<bool>,
                    explorer: Option<String>,
                    detail: String| {
            json!({
                "format": PROOF_VIEW_FORMAT,
                "record": r.to_string(),
                "state": state,
                "proof": proof,
                "current_matches": matches,
                "explorer": explorer,
                "detail": detail,
            })
        };
        let prefer = self.status.read().unwrap().anchor.network.clone();
        let Some((proof, batch)) = sa::proof(pg, &r, &prefer).await? else {
            return Ok(match current {
                Current::Missing => view(
                    "not_found",
                    Value::Null,
                    None,
                    None,
                    if r.kind == Kind::Journal {
                        format!(
                            "no {name} is stored (the engine's input batches, instrument and feed records are not copied or anchored)"
                        )
                    } else {
                        format!("no {name} is stored")
                    },
                ),
                Current::NoBytes => view(
                    "not_batched",
                    Value::Null,
                    None,
                    None,
                    format!(
                        "{name} was copied before proof of foresight began, without its journal bytes, so it is never anchored"
                    ),
                ),
                Current::Bytes(_) => view(
                    "not_batched",
                    Value::Null,
                    None,
                    None,
                    if self.status.read().unwrap().anchor.state == "off" {
                        format!(
                            "{name} is not in a batch yet: anchoring is off here for now, so it is not on Solana"
                        )
                    } else {
                        format!("{name} is not in a batch yet: the next anchoring run commits it")
                    },
                ),
            });
        };
        let committed = proof.content_bytes().unwrap_or_default();
        let matches = match &current {
            Current::Bytes(now) => *now == committed,
            Current::Missing | Current::NoBytes => false,
        };
        let changed = if matches {
            String::new()
        } else if current == Current::Missing {
            "; the record is no longer in the database".into()
        } else {
            "; the database's copy has changed since it was committed, so it no longer matches the proof".into()
        };
        let landed = proof.landing.clone();
        let state = if landed.is_some() {
            "landed"
        } else if batch.state == "failed" {
            "failed"
        } else {
            "pending"
        };
        let explorer_url = landed
            .as_ref()
            .map(|l| explorer(&l.signature, &batch.network));
        let detail = match &landed {
            Some(l) => format!(
                "{name} was committed in batch {} ({} records), on Solana {} at slot {}{}{changed}",
                batch.id,
                batch.count,
                batch.network,
                l.slot,
                batch
                    .block_time
                    .map(|t| format!(", {}", t.format("%Y-%m-%d %H:%M:%S UTC")))
                    .unwrap_or_default()
            ),
            None if batch.state == "failed" => format!(
                "{name} is in batch {}, which was given up before it landed on Solana {}, so it is not on Solana{changed}",
                batch.id, batch.network
            ),
            None => format!(
                "{name} is in batch {} ({} records), not on Solana yet{}{changed}",
                batch.id,
                batch.count,
                batch
                    .last_error
                    .as_deref()
                    .map(|e| format!(" (last attempt: {e})"))
                    .unwrap_or_default()
            ),
        };
        let proof = serde_json::to_value(&proof).map_err(|e| ServiceError::Internal(e.into()))?;
        Ok(view(state, proof, Some(matches), explorer_url, detail))
    }

    /// `describe proof`: the proof view with what the record is (for a
    /// policy version, also its first intent).
    pub async fn describe_proof(&self, record: &str) -> Result<Value> {
        let mut v = self.proof_view(record).await?;
        if let Ok(r) = RecordRef::parse(record) {
            v["about"] = sa::about(&self.store.pg, &r).await?.unwrap_or(Value::Null);
        }
        v["how_to_check"] = json!(
            "Proof::check: the content hashes to the leaf, the path leads to the root, the memo names the root, batch and count; then the transaction (explorer, or getTransaction on any Solana RPC) must have succeeded, be signed by anchor_key, carry the memo and have landed at the proof's slot (and block time). The landing time here is the brain's claim until checked that way. `mb verify <record> [--anchor-key <key you trust>]` and scripts/verify_anchor.py do both. State failed: the batch was given up and is not on Solana."
        );
        Ok(v)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn explorer_links_name_the_cluster_off_mainnet() {
        assert_eq!(
            explorer("abc", "mainnet"),
            "https://explorer.solana.com/tx/abc"
        );
        assert_eq!(
            explorer("abc", "devnet"),
            "https://explorer.solana.com/tx/abc?cluster=devnet"
        );
        assert!(explorer("abc", "localnet").ends_with("?cluster=custom"));
    }
}

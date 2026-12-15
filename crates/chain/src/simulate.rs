//! A `simulateTransaction` result (Phase 6, 6.9): whether the transaction
//! would succeed, why not, the compute units it used, the accounts asked
//! for as they would be after it, and the PumpSwap swap events in its
//! inner instructions (the program's own amounts and fees).
//!
//! Inner instructions are asked for with `innerInstructions: true`; a
//! program the node can't parse comes back with its data in base58 (base64
//! is accepted too).

use anyhow::{Context, Result};
use serde_json::Value;

use crate::pumpswap::SwapEvent;
use crate::rpc::{AccountInfo, parse_account};

#[derive(Clone, Debug, PartialEq)]
pub struct Simulation {
    /// The slot the node simulated at.
    pub slot: u64,
    /// The transaction's error (JSON); None if it would succeed.
    pub err: Option<Value>,
    pub logs: Vec<String>,
    pub units_consumed: Option<u64>,
    /// The accounts asked for, after the transaction (None where absent).
    pub accounts: Vec<Option<AccountInfo>>,
    /// PumpSwap buy and sell events, in order.
    pub events: Vec<SwapEvent>,
}

impl Simulation {
    pub fn ok(&self) -> bool {
        self.err.is_none()
    }

    /// Why it would fail, short: the program's own error name when an
    /// Anchor program logged one (e.g. `ExceededSlippage`), a lamport or
    /// token shortfall, else the runtime's error (`InsufficientFundsForFee`,
    /// `custom:6004`, …). None if it would succeed.
    pub fn failure_reason(&self) -> Option<String> {
        let err = self.err.as_ref()?;
        Some(failure_reason(err, &self.logs))
    }
}

/// See [`Simulation::failure_reason`].
pub fn failure_reason(err: &Value, logs: &[String]) -> String {
    for l in logs.iter().rev() {
        if let Some(i) = l.find("Error Code: ") {
            let rest = &l[i + "Error Code: ".len()..];
            let name: String = rest
                .chars()
                .take_while(|c| c.is_ascii_alphanumeric() || *c == '_')
                .collect();
            if !name.is_empty() {
                return name;
            }
        }
    }
    if logs.iter().any(|l| l.contains("insufficient lamports")) {
        return "insufficient_lamports".into();
    }
    if logs.iter().any(|l| l.contains("Error: insufficient funds")) {
        return "insufficient_funds".into();
    }
    match err {
        Value::String(s) => s.clone(),
        Value::Object(m) => match m.iter().next() {
            Some((k, v)) if k == "InstructionError" => match &v[1] {
                Value::String(s) => s.clone(),
                Value::Object(o) => match o.iter().next() {
                    Some((k, n)) if k == "Custom" => format!("custom:{n}"),
                    Some((k, _)) => k.clone(),
                    None => "InstructionError".into(),
                },
                _ => "InstructionError".into(),
            },
            Some((k, _)) => k.clone(),
            None => "unknown".into(),
        },
        other => other.to_string(),
    }
}

fn decode_data(s: &str) -> Option<Vec<u8>> {
    use base64::Engine as _;
    bs58::decode(s)
        .into_vec()
        .ok()
        .or_else(|| base64::engine::general_purpose::STANDARD.decode(s).ok())
}

/// Reads a `simulateTransaction` result; `n_accounts` is how many accounts
/// were asked for.
pub fn parse_simulation(v: &Value, n_accounts: usize) -> Result<Simulation> {
    let value = &v["value"];
    anyhow::ensure!(value.is_object(), "simulateTransaction: no value");
    let accounts = match value["accounts"].as_array() {
        Some(list) => list.iter().map(parse_account).collect::<Result<Vec<_>>>()?,
        None => vec![None; n_accounts],
    };
    anyhow::ensure!(
        accounts.len() == n_accounts,
        "simulateTransaction: wrong account count"
    );
    let events = value["innerInstructions"]
        .as_array()
        .into_iter()
        .flatten()
        .flat_map(|g| g["instructions"].as_array().into_iter().flatten())
        .filter_map(|ix| decode_data(ix["data"].as_str()?))
        .filter_map(|d| SwapEvent::decode(&d))
        .collect();
    Ok(Simulation {
        slot: v["context"]["slot"].as_u64().context("context slot")?,
        err: Some(value["err"].clone()).filter(|e| !e.is_null()),
        logs: value["logs"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(|l| l.as_str().map(String::from))
            .collect(),
        units_consumed: value["unitsConsumed"].as_u64(),
        accounts,
        events,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn logs(l: &[&str]) -> Vec<String> {
        l.iter().map(|s| s.to_string()).collect()
    }

    #[test]
    fn the_reason_is_the_programs_own_error_name_when_logged() {
        let err = json!({"InstructionError": [3, {"Custom": 6004}]});
        let l = logs(&[
            "Program pAMMBay6oceH9fJKBRHGP5D4bD4sWpmSwMn52FMfXEA invoke [1]",
            "Program log: AnchorError thrown in programs/pump-amm/src/instructions/sell.rs:120. Error Code: ExceededSlippage. Error Number: 6004. Error Message: Slippage tolerance exceeded.",
        ]);
        assert_eq!(failure_reason(&err, &l), "ExceededSlippage");
        assert_eq!(failure_reason(&err, &[]), "custom:6004");
        assert_eq!(
            failure_reason(&json!("InsufficientFundsForFee"), &[]),
            "InsufficientFundsForFee"
        );
        assert_eq!(
            failure_reason(
                &json!({"InstructionError": [2, {"Custom": 1}]}),
                &logs(&["Transfer: insufficient lamports 5, need 20000000"])
            ),
            "insufficient_lamports"
        );
        assert_eq!(
            failure_reason(
                &json!({"InstructionError": [4, {"Custom": 1}]}),
                &logs(&["Program log: Error: insufficient funds"])
            ),
            "insufficient_funds"
        );
        assert_eq!(
            failure_reason(&json!({"InstructionError": [0, "InvalidAccountData"]}), &[]),
            "InvalidAccountData"
        );
    }

    #[test]
    fn a_result_reads_its_accounts_units_and_events() {
        use base64::Engine as _;
        let ev = {
            // A sell event: tag, discriminator, then fields (zeros but base).
            let mut d = vec![0xe4, 0x45, 0xa5, 0x2e, 0x51, 0xcb, 0x9a, 0x1d];
            d.extend([62, 47, 55, 10, 165, 3, 220, 42]);
            let mut body = vec![0u8; 400];
            body[8..16].copy_from_slice(&7u64.to_le_bytes());
            d.extend(body);
            d
        };
        let v = json!({
            "context": {"slot": 77},
            "value": {
                "err": null,
                "logs": ["a", "b"],
                "unitsConsumed": 90_123,
                "accounts": [
                    {"owner": "TokenkegQfeZyiNwAJbNbGKPFXCWuBvf9Ss623VQ5DA", "lamports": 5,
                     "data": [base64::engine::general_purpose::STANDARD.encode([1u8, 2]), "base64"]},
                    null
                ],
                "innerInstructions": [{"index": 3, "instructions": [
                    {"programId": "x", "accounts": [], "data": "3Bxs4h24hBtQy9rw"},
                    {"programId": "y", "accounts": [], "data": bs58::encode(&ev).into_string()}
                ]}]
            }
        });
        let s = parse_simulation(&v, 2).unwrap();
        assert!(s.ok() && s.failure_reason().is_none());
        assert_eq!((s.slot, s.units_consumed), (77, Some(90_123)));
        assert_eq!(s.accounts[0].as_ref().unwrap().data, vec![1, 2]);
        assert!(s.accounts[1].is_none());
        assert_eq!(s.events.len(), 1);
        assert!(!s.events[0].buy);
        assert_eq!(s.events[0].base_amount, 7);
        // The wrong number of accounts is refused.
        assert!(parse_simulation(&v, 1).is_err());
        // No accounts asked for, none returned.
        let mut w = v.clone();
        w["value"]["accounts"] = Value::Null;
        assert_eq!(parse_simulation(&w, 0).unwrap().accounts.len(), 0);
    }
}

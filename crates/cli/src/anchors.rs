//! Proof of foresight: `mb anchors` (recent batches on Solana and the
//! anchoring job's state) and `mb verify <record>` (a record's proof,
//! checked here and against the transaction read from Solana).
//!
//! `mb verify` trusts neither the brain nor its RPC: it fetches the proof
//! from the brain, checks it (`mb_anchor::Proof::check`: the content hashes
//! to the leaf, the path leads to the root, the memo names that root),
//! reads the transaction from a Solana RPC of your choice (`--rpc`; by
//! default the public one for the proof's network) and checks that too
//! (`check_chain`: it succeeded, the anchor key signed it, it carries the
//! memo, it landed at the slot and time the proof says). The slot and time
//! it shows are the chain's, not the brain's. The anchor key comes from the
//! brain unless you pin one you trust (`--anchor-key`): then a proof under
//! another key fails `signer`. Exit code 0 only when everything verifies.

use anyhow::Context;
use mb_anchor::{ChainTx, Proof};
use serde_json::{Value, json};

use crate::{Api, print};

pub async fn anchors(api: &Api, json: bool, limit: i64) -> anyhow::Result<()> {
    let v = api.get(&format!("/anchors?limit={limit}")).await?;
    print(json, &v, print_anchors);
    Ok(())
}

fn print_anchors(v: &Value) {
    let s = &v["state"];
    println!(
        "PROOF OF FORESIGHT on Solana {}  anchor key {}",
        v["network"].as_str().unwrap_or("?"),
        v["anchor_key"].as_str().unwrap_or("none")
    );
    println!(
        "  job {}: {}",
        s["state"].as_str().unwrap_or("?"),
        s["detail"].as_str().unwrap_or("")
    );
    println!(
        "  records waiting {}  wallet {}",
        v["pending_leaves"],
        s["balance_lamports"]
            .as_u64()
            .map(|l| format!("{:.6} SOL", l as f64 / 1e9))
            .unwrap_or_else(|| "unknown".into())
    );
    let b = v["batches"].as_array().cloned().unwrap_or_default();
    if b.is_empty() {
        println!("  no batches yet");
        return;
    }
    println!(
        "  {:>6} {:<8} {:>6}  {:<20} {:<16} records",
        "batch", "state", "count", "on chain", "root"
    );
    for x in b {
        let ranges = x["ranges"]
            .as_object()
            .map(|m| {
                m.iter()
                    .map(|(k, r)| {
                        format!(
                            "{k} {}..{}",
                            short(r[0].as_str().unwrap_or("")),
                            short(r[1].as_str().unwrap_or(""))
                        )
                    })
                    .collect::<Vec<_>>()
                    .join(", ")
            })
            .unwrap_or_default();
        println!(
            "  {:>6} {:<8} {:>6}  {:<20} {:<16} {ranges}",
            x["id"],
            x["state"].as_str().unwrap_or("?"),
            x["count"],
            x["block_time"]
                .as_str()
                .map(|t| t.chars().take(19).collect::<String>())
                .unwrap_or_else(|| "-".into()),
            short(x["root"].as_str().unwrap_or("")),
        );
        if let Some(e) = x["explorer"].as_str() {
            println!("         {e}");
        } else if let Some(e) = x["last_error"].as_str() {
            println!("         last attempt: {e}");
        }
    }
}

fn short(s: &str) -> String {
    if s.len() > 16 {
        format!("{}…", &s[..12])
    } else {
        s.to_string()
    }
}

/// The public RPC for a network (no key; rate-limited but enough for one
/// lookup); for localnet, a local validator's default address (the same
/// default as scripts/verify_anchor.py and the web app).
pub fn public_rpc(network: &str) -> Option<&'static str> {
    match network {
        "mainnet" => Some("https://api.mainnet-beta.solana.com"),
        "devnet" => Some("https://api.devnet.solana.com"),
        "localnet" => Some("http://127.0.0.1:8899"),
        _ => None,
    }
}

/// What a verification found.
struct Verdict {
    verified: bool,
    /// A stable code when it isn't verified (`leaf`, `path`, `not_landed`,
    /// `chain_memo`, `changed`, `rpc`, …).
    code: Option<String>,
    reason: String,
}

/// `mb verify`: prints the proof and one last line, `verified` or `NOT
/// verified: <reason>`. Returns whether it verified.
pub async fn verify(
    api: &Api,
    json: bool,
    record: &str,
    rpc: Option<String>,
    anchor_key: Option<String>,
) -> anyhow::Result<bool> {
    let view = api
        .get(&format!("/proofs/{}", record.trim()))
        .await
        .context("asking the brain for the proof")?;
    let pin = anchor_key
        .as_deref()
        .map(str::trim)
        .filter(|k| !k.is_empty());
    let (verdict, chain) = check(&view, rpc, pin).await;
    if json {
        let out = json!({
            "record": view["record"],
            "verified": verdict.verified,
            "code": verdict.code,
            "reason": verdict.reason,
            "state": view["state"],
            "current_matches": view["current_matches"],
            "anchor_key": view["proof"]["anchor_key"],
            "anchor_key_pinned": pin.is_some(),
            "proof": view["proof"],
            "chain": chain,
            "explorer": view["explorer"],
        });
        println!("{}", serde_json::to_string_pretty(&out)?);
    } else {
        print_view(&view, &chain, pin);
        if verdict.verified {
            println!("verified");
        } else {
            println!("NOT verified: {}", verdict.reason);
        }
    }
    Ok(verdict.verified)
}

fn print_view(view: &Value, chain: &Value, pin: Option<&str>) {
    println!("record   {}", view["record"].as_str().unwrap_or("?"));
    println!("state    {}", view["state"].as_str().unwrap_or("?"));
    println!("         {}", view["detail"].as_str().unwrap_or(""));
    let p = &view["proof"];
    if p.is_object() {
        println!(
            "leaf     {} (index {} of {})",
            p["leaf"].as_str().unwrap_or("?"),
            p["index"],
            p["count"]
        );
        println!(
            "path     {} steps",
            p["path"].as_array().map_or(0, |a| a.len())
        );
        for s in p["path"].as_array().into_iter().flatten() {
            println!(
                "  {:<5} {}",
                s["side"].as_str().unwrap_or("?"),
                s["hash"].as_str().unwrap_or("?")
            );
        }
        println!("root     {}", p["root"].as_str().unwrap_or("?"));
        println!("batch    {}", p["batch"]);
        println!("memo     {}", p["memo"].as_str().unwrap_or("?"));
        match (p["anchor_key"].as_str(), pin) {
            (Some(k), Some(_)) => println!("key      {k} (pinned)"),
            (Some(k), None) => println!(
                "key      {k} (as the brain gave it; pin a key you trust with --anchor-key <key>)"
            ),
            (None, _) => println!("key      none in the proof"),
        }
        if let Some(l) = p["landing"].as_object() {
            println!("tx       {}", l["signature"].as_str().unwrap_or("?"));
        }
    }
    if let Some(e) = view["explorer"].as_str() {
        println!("explorer {e}");
    }
    if chain.is_object() {
        println!(
            "chain    slot {}{}  succeeded {}  signers {}  memos {}",
            chain["slot"],
            chain["block_time"]
                .as_i64()
                .and_then(chrono_like)
                .map(|t| format!(", {t}"))
                .unwrap_or_default(),
            chain["succeeded"],
            chain["signers"],
            chain["memos"]
        );
    }
}

/// Unix seconds as `YYYY-MM-DD HH:MM:SS UTC`, without a time crate.
fn chrono_like(t: i64) -> Option<String> {
    let days = t.div_euclid(86_400);
    let secs = t.rem_euclid(86_400);
    // Civil from days (Howard Hinnant's algorithm).
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let y = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = if m <= 2 { y + 1 } else { y };
    Some(format!(
        "{y:04}-{m:02}-{d:02} {:02}:{:02}:{:02} UTC",
        secs / 3600,
        secs % 3600 / 60,
        secs % 60
    ))
}

fn no(code: &str, reason: impl Into<String>) -> Verdict {
    Verdict {
        verified: false,
        code: Some(code.into()),
        reason: reason.into(),
    }
}

/// Checks a proof view: the proof itself, then the transaction from the
/// chain. Returns the verdict and what the chain said.
async fn check(view: &Value, rpc: Option<String>, pin: Option<&str>) -> (Verdict, Value) {
    let state = view["state"].as_str().unwrap_or("");
    if state == "not_found" || state == "not_batched" || state == "failed" {
        return (
            no(state, view["detail"].as_str().unwrap_or(state)),
            Value::Null,
        );
    }
    let proof: Proof = match serde_json::from_value(view["proof"].clone()) {
        Ok(p) => p,
        Err(_) => {
            return (
                no("format", "the brain's answer carries no proof"),
                Value::Null,
            );
        }
    };
    if let Err(e) = proof.check() {
        return (no(e.code(), e.to_string()), Value::Null);
    }
    if let Some(k) = pin
        && let Err(e) = proof.check_key(k)
    {
        return (
            no(
                e.code(),
                format!(
                    "{e}: the proof names {}, not the key you pinned",
                    proof.anchor_key.as_deref().unwrap_or("no key")
                ),
            ),
            Value::Null,
        );
    }
    let Some(landing) = &proof.landing else {
        let e = mb_anchor::VerifyError::NotLanded;
        return (no(e.code(), e.to_string()), Value::Null);
    };
    let Some(url) = rpc.or_else(|| public_rpc(&proof.network).map(String::from)) else {
        return (
            no(
                "rpc",
                format!("no public RPC for {}: pass --rpc", proof.network),
            ),
            Value::Null,
        );
    };
    let tx = match chain_tx(&url, &landing.signature).await {
        Ok(Some(tx)) => tx,
        Ok(None) => {
            return (
                no(
                    "rpc",
                    "the RPC doesn't have the transaction (try another with --rpc)",
                ),
                Value::Null,
            );
        }
        Err(e) => {
            return (
                no("rpc", format!("couldn't read the transaction: {e:#}")),
                Value::Null,
            );
        }
    };
    let chain = json!({"succeeded": tx.succeeded, "signers": tx.signers, "memos": tx.memos,
                       "slot": tx.slot, "block_time": tx.block_time});
    if let Err(e) = proof.check_chain(&tx) {
        return (no(e.code(), e.to_string()), chain);
    }
    if view["current_matches"] == Value::Bool(false) {
        return (
            no(
                "changed",
                "the proof holds for what was committed, but the database's copy of the record has changed since",
            ),
            chain,
        );
    }
    (
        Verdict {
            verified: true,
            code: None,
            reason: "verified".into(),
        },
        chain,
    )
}

/// The transaction as the chain has it: its memos, whether it succeeded,
/// its signers, its slot and block time. `None` if the RPC doesn't have it.
async fn chain_tx(url: &str, signature: &str) -> anyhow::Result<Option<ChainTx>> {
    let sig: mb_chain::Signature = signature
        .parse()
        .map_err(|_| anyhow::anyhow!("the proof's signature is not base58"))?;
    let t = mb_chain::ChainRpc::new(url, None)
        .transaction_memos(&sig)
        .await
        .map_err(|e| anyhow::anyhow!(mb_chain::strip_urls(&e.to_string())))?;
    Ok(t.map(|t| t.chain_tx()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn unix_seconds_read_as_utc() {
        assert_eq!(chrono_like(0).unwrap(), "1970-01-01 00:00:00 UTC");
        assert_eq!(
            chrono_like(1_765_000_000).unwrap(),
            "2025-12-06 05:46:40 UTC"
        );
    }

    #[test]
    fn public_rpcs_by_network() {
        assert_eq!(
            public_rpc("mainnet"),
            Some("https://api.mainnet-beta.solana.com")
        );
        assert_eq!(public_rpc("devnet"), Some("https://api.devnet.solana.com"));
        assert_eq!(public_rpc("localnet"), Some("http://127.0.0.1:8899"));
        assert_eq!(public_rpc("testnet"), None);
    }
}

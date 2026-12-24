//! Removes the Founder Badge mint's authority once its supply is reached
//! (once, by hand), so no badge can ever be minted again, by anyone:
//!
//! ```text
//! secret exec TREASURY_KEY=<project>/TREASURY_KEY \
//!             BADGE_KEY=<project>/MB_COMMUNITY_BADGE_KEY -- \
//!   cargo run -p mb-service --example close_badge_minting -- <mint> [--send]
//! ```
//!
//! One Token-2022 `SetAuthority` (MintTokens → none), signed by the badge
//! key (the mint authority); the treasury pays the fee. It refuses unless
//! the RPC is mainnet's, the treasury key is
//! MB_COMMUNITY_TREASURY, the mint's authority is the
//! badge key, and the mint's supply has reached `MB_COMMUNITY_BADGE_SUPPLY`
//! (required). Without `--send` it only simulates. Keys are never
//! printed; the RPC is `MB_COMMUNITY_RPC_URL` when set, else Solana's public
//! mainnet RPC, and its URL is never printed.

use std::str::FromStr;
use std::time::Duration;

use anyhow::{Context, anyhow, bail};
use base64::Engine;
use mb_chain::programs::{set_compute_unit_limit, set_compute_unit_price};
use mb_chain::{Address, Hash, Signature, VersionedTransaction};
use mb_service::community::badge::{self, CLAIM_CU_PRICE};
use mb_service::community::stakes::Rpc;
use serde_json::json;
use solana_keypair::Keypair;
use solana_message::{VersionedMessage, v0};
use solana_signer::Signer;

const MAINNET_GENESIS: &str = "5eykt4UsFv8P8NJdTREpY1vzqKqZKvdpKuc147dw2N9d";
const PUBLIC_RPC: &str = "https://api.mainnet-beta.solana.com";
const CU_LIMIT: u32 = 10_000;

fn key(var: &str) -> anyhow::Result<Keypair> {
    let v = std::env::var(var).map_err(|_| anyhow!("{var} is not set (use secret exec)"))?;
    badge::parse_key(&v).map_err(|e| anyhow!("{var}: {e}"))
}

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let send = args.iter().any(|a| a == "--send");
    let rest: Vec<&String> = args.iter().filter(|a| *a != "--send").collect();
    let [mint] = rest.as_slice() else {
        bail!("usage: close_badge_minting <mint> [--send]");
    };
    let mint = Address::from_str(mint).map_err(|_| anyhow!("{mint:?} is not an address"))?;
    let supply_cap = badge::supply_from_env().map_err(|e| anyhow!(e))?;
    let treasury = key("TREASURY_KEY")?;
    let badge_key = key("BADGE_KEY")?;
    let expected = std::env::var("MB_COMMUNITY_TREASURY")
        .map_err(|_| anyhow!("MB_COMMUNITY_TREASURY is not set (the treasury's address)"))?;
    let expected = expected.trim();
    if treasury.pubkey().to_string() != expected {
        bail!("TREASURY_KEY isn't MB_COMMUNITY_TREASURY's key ({expected}); refusing");
    }
    let (rpc, rpc_name) = match std::env::var("MB_COMMUNITY_RPC_URL") {
        Ok(u) if !u.trim().is_empty() => (
            Rpc::new(u.trim(), Duration::from_millis(500)),
            "MB_COMMUNITY_RPC_URL",
        ),
        _ => (
            Rpc::new(PUBLIC_RPC, Duration::from_millis(500)),
            "Solana's public mainnet RPC",
        ),
    };
    println!("RPC: {rpc_name}");
    let genesis = rpc.call_with("getGenesisHash", json!([]), 3).await?.result;
    if genesis.as_str() != Some(MAINNET_GENESIS) {
        bail!("the RPC isn't mainnet's (genesis {genesis}); refusing");
    }
    let acct = rpc
        .call_with(
            "getAccountInfo",
            json!([mint.to_string(), {"encoding": "base64", "commitment": "confirmed"}]),
            3,
        )
        .await?
        .result;
    let v = &acct["value"];
    let owner = v["owner"].as_str().unwrap_or_default();
    let data = v["data"][0]
        .as_str()
        .and_then(|b| base64::engine::general_purpose::STANDARD.decode(b).ok())
        .context("the mint isn't on chain")?;
    let (authority, decimals, supply) =
        badge::read_mint(owner, &data).context("not a Token-2022 mint")?;
    println!("Badge mint:     {mint}");
    println!("Supply:         {supply} of {supply_cap}");
    println!(
        "Mint authority: {}",
        authority.as_deref().unwrap_or("none (already removed)")
    );
    if decimals != 0 {
        bail!("this mint has {decimals} decimals: not the badge; refusing");
    }
    match authority {
        None => bail!("minting is already closed; nothing to do"),
        Some(a) if a != badge_key.pubkey().to_string() => {
            bail!("the mint's authority isn't BADGE_KEY; refusing")
        }
        _ => {}
    }
    if supply < supply_cap {
        bail!(
            "only {supply} of {supply_cap} badges are minted; refusing (minting stays open until the supply is reached)"
        );
    }

    let bh = rpc
        .call_with(
            "getLatestBlockhash",
            json!([{"commitment": "confirmed"}]),
            3,
        )
        .await?
        .result;
    let blockhash = bh["value"]["blockhash"]
        .as_str()
        .and_then(|s| Hash::from_str(s).ok())
        .context("getLatestBlockhash: no blockhash")?;
    let last_valid = bh["value"]["lastValidBlockHeight"]
        .as_u64()
        .context("getLatestBlockhash: no height")?;
    let ixs = vec![
        set_compute_unit_limit(CU_LIMIT),
        set_compute_unit_price(CLAIM_CU_PRICE),
        badge::remove_mint_authority(&mint, &badge_key.pubkey()),
    ];
    let m = v0::Message::try_compile(&treasury.pubkey(), &ixs, &[], blockhash)
        .map_err(|e| anyhow!("compiling: {e}"))?;
    let n = m.header.num_required_signatures as usize;
    let message = VersionedMessage::V0(m);
    let bytes = message.serialize();
    let signers = [&treasury, &badge_key];
    let signatures = message.static_account_keys()[..n]
        .iter()
        .map(|k| {
            signers
                .iter()
                .find(|s| s.pubkey() == *k)
                .map(|s| s.sign_message(&bytes))
                .ok_or_else(|| anyhow!("no key for signer {k}"))
        })
        .collect::<anyhow::Result<Vec<Signature>>>()?;
    let tx = VersionedTransaction {
        signatures,
        message,
    };
    let wire = mb_chain::tx_base64(&tx);
    let sim = rpc
        .call_with(
            "simulateTransaction",
            json!([wire, {"encoding": "base64", "sigVerify": true, "commitment": "confirmed"}]),
            3,
        )
        .await?
        .result;
    let v = &sim["value"];
    for l in v["logs"].as_array().into_iter().flatten() {
        println!("  {}", l.as_str().unwrap_or_default());
    }
    if !v["err"].is_null() {
        bail!("the simulation failed: {}", v["err"]);
    }
    println!("Simulated: ok");
    if !send {
        println!("Not sent (simulation only). Run again with --send to close minting for good.");
        return Ok(());
    }
    let sig = rpc
        .call_with("sendTransaction", json!([wire, {"encoding": "base64", "preflightCommitment": "confirmed", "maxRetries": 5}]), 1)
        .await?
        .result;
    let sig = sig
        .as_str()
        .context("sendTransaction: no signature")?
        .to_string();
    println!("Sent: {sig}");
    for _ in 0..60 {
        tokio::time::sleep(Duration::from_secs(2)).await;
        let st = rpc
            .call_with("getSignatureStatuses", json!([[sig]]), 3)
            .await?
            .result;
        let s = &st["value"][0];
        if !s.is_null() {
            if !s["err"].is_null() {
                bail!("landed with an error: {}", s["err"]);
            }
            if matches!(
                s["confirmationStatus"].as_str(),
                Some("confirmed" | "finalized")
            ) {
                println!("Minting closed: no Founder Badge can be minted again. Signature: {sig}");
                return Ok(());
            }
        }
        let height = rpc
            .call_with("getBlockHeight", json!([{"commitment": "confirmed"}]), 3)
            .await?
            .result
            .as_u64()
            .unwrap_or(0);
        if height > last_valid {
            bail!("not landed before its blockhash expired; nothing changed (run again)");
        }
    }
    bail!("not confirmed yet; look the signature up before running again: {sig}")
}

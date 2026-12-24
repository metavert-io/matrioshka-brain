//! Creates the Founder Badge's mint on mainnet (once, by hand):
//!
//! ```text
//! secret exec TREASURY_KEY=<project>/TREASURY_KEY \
//!             BADGE_KEY=<project>/MB_COMMUNITY_BADGE_KEY -- \
//!   cargo run -p mb-service --example create_badge_mint [-- --send]
//! ```
//!
//! A fresh mint address; decimals 0, NonTransferable, a MetadataPointer at
//! itself and its TokenMetadata (name, symbol, uri from
//! `MB_COMMUNITY_BADGE_NAME`, `_SYMBOL`, `_URI`, `_IMAGE`); the badge key as mint authority, no freeze
//! authority, the treasury as the metadata's update authority. The treasury
//! pays the rent and the fee.
//!
//! Both keys come from the environment (base58 or a JSON array) and are
//! never printed. It refuses unless the treasury key is
//! MB_COMMUNITY_TREASURY, the badge key is another
//! key, and the RPC's genesis hash is mainnet's. Without `--send` it only
//! simulates (signatures checked); with it, it sends once and waits for
//! confirmation. It prints the mint's address (for
//! `MB_COMMUNITY_BADGE_MINT`) and the signature. The RPC is
//! `MB_COMMUNITY_RPC_URL` when set, else Solana's public mainnet RPC; its
//! URL is never printed.

use std::str::FromStr;
use std::time::Duration;

use anyhow::{Context, anyhow, bail};
use mb_chain::programs::{set_compute_unit_limit, set_compute_unit_price};
use mb_chain::{Hash, Signature, VersionedTransaction};
use mb_service::community::badge::{self, CLAIM_CU_PRICE, CREATE_CU_LIMIT};
use mb_service::community::stakes::Rpc;
use serde_json::json;
use solana_keypair::Keypair;
use solana_message::{VersionedMessage, v0};
use solana_signer::Signer;

const MAINNET_GENESIS: &str = "5eykt4UsFv8P8NJdTREpY1vzqKqZKvdpKuc147dw2N9d";
const PUBLIC_RPC: &str = "https://api.mainnet-beta.solana.com";

fn key(var: &str) -> anyhow::Result<Keypair> {
    let v = std::env::var(var).map_err(|_| anyhow!("{var} is not set (use secret exec)"))?;
    badge::parse_key(&v).map_err(|e| anyhow!("{var}: {e}"))
}

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if let Some(a) = args.iter().find(|a| *a != "--send") {
        bail!("unknown argument {a:?}; the only one is --send");
    }
    let send = args.iter().any(|a| a == "--send");
    let treasury = key("TREASURY_KEY")?;
    let badge_key = key("BADGE_KEY")?;
    let expected = std::env::var("MB_COMMUNITY_TREASURY")
        .map_err(|_| anyhow!("MB_COMMUNITY_TREASURY is not set (the treasury's address)"))?;
    let expected = expected.trim();
    if treasury.pubkey().to_string() != expected {
        bail!("TREASURY_KEY isn't MB_COMMUNITY_TREASURY's key ({expected}); refusing");
    }
    if badge_key.pubkey() == treasury.pubkey() {
        bail!("BADGE_KEY must be a key of its own, not the treasury's; refusing");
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

    let mint = Keypair::new();
    let meta = badge::BadgeMeta::from_env().map_err(|e| anyhow!(e))?;
    let space = badge::badge_mint_total_space(&meta);
    let rent = rpc
        .call_with("getMinimumBalanceForRentExemption", json!([space]), 3)
        .await?
        .result
        .as_u64()
        .context("getMinimumBalanceForRentExemption: not a number")?;
    let balance = rpc
        .call_with(
            "getBalance",
            json!([expected, {"commitment": "confirmed"}]),
            3,
        )
        .await?
        .result["value"]
        .as_u64()
        .context("getBalance: not a number")?;
    let fee = 3 * 5_000 + CREATE_CU_LIMIT as u64 * CLAIM_CU_PRICE / 1_000_000;
    println!("Badge mint:      {}", mint.pubkey());
    println!("Mint authority:  {} (the badge key)", badge_key.pubkey());
    println!("Update authority and payer: {expected} (the treasury)");
    println!(
        "Metadata:        {} / {} / {}",
        meta.name, meta.symbol, meta.uri
    );
    println!(
        "Cost:            {:.6} SOL rent ({space} bytes) + about {:.6} SOL fees; the treasury holds {:.6} SOL",
        rent as f64 / 1e9,
        fee as f64 / 1e9,
        balance as f64 / 1e9
    );
    if balance < rent + fee {
        bail!("the treasury can't pay for it");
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
    let mut ixs = vec![
        set_compute_unit_limit(CREATE_CU_LIMIT),
        set_compute_unit_price(CLAIM_CU_PRICE),
    ];
    ixs.extend(badge::create_mint_ixs(
        &treasury.pubkey(),
        &mint.pubkey(),
        &badge_key.pubkey(),
        &treasury.pubkey(),
        rent,
        &meta,
    ));
    let m = v0::Message::try_compile(&treasury.pubkey(), &ixs, &[], blockhash)
        .map_err(|e| anyhow!("compiling: {e}"))?;
    let n = m.header.num_required_signatures as usize;
    let message = VersionedMessage::V0(m);
    let bytes = message.serialize();
    let signers = [&treasury, &mint, &badge_key];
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
    println!(
        "Simulated: ok, {} compute units",
        v["unitsConsumed"].as_u64().unwrap_or(0)
    );
    if !send {
        println!(
            "Not sent (simulation only). Run again with --send to create a mint (a new address each run)."
        );
        return Ok(());
    }

    let sig = rpc
        .call_with(
            "sendTransaction",
            json!([wire, {"encoding": "base64", "preflightCommitment": "confirmed", "maxRetries": 5}]),
            1,
        )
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
                println!("Created. Set MB_COMMUNITY_BADGE_MINT={}", mint.pubkey());
                println!("Signature: {sig}");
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
            bail!(
                "not landed before its blockhash expired; nothing was created (run again for a new mint)"
            );
        }
    }
    bail!("not confirmed yet; look the signature up before running again: {sig}")
}

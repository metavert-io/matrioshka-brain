//! The devnet run (6.8): the live path on a real cluster with free SOL,
//! after the owner has created and funded the mandate on devnet from their
//! own wallet (the Live view, `MB_MANDATE_NETWORK=devnet`).
//!
//! Steps, each recorded with what it found:
//! 1. **signer**: `mb-signer` runs, and its mandate is the devnet Swig
//!    wallet and role granted to its session key.
//! 2. **fees**: the session key (which pays fees) has devnet SOL, from the
//!    faucet (`requestAirdrop`) if not.
//! 3. **wallet**: the Swig wallet holds enough to wrap.
//! 4. **round trip**: a transaction built as the live executor builds a
//!    buy's wrapping (create the wallet's wSOL account, wrap 0.005 SOL,
//!    close it back), run through the Swig role, signed by `mb-signer`
//!    against its mandate, sent and confirmed.
//! 5. **expiry**: the same transaction on a blockhash already past its last
//!    valid height: refused by the cluster, reported not landed.
//! 6. **reconciliation**: the wallet holds what it held before (the wrap
//!    came back) and has no wSOL account left.
//!
//! PumpSwap trading itself is the twin's (6.1): devnet has the program but
//! not mainnet's pools. On success the round trip's signature is recorded
//! as `calibration.devnet_signature`, the calibration trades' devnet gate.

use std::time::{Duration, Instant};

use mb_chain::programs::{self, NATIVE_MINT};
use mb_chain::pumpswap::ix::{ata, create_ata_idempotent};
use mb_chain::{Address, Confirmation, Hash, Instruction, Signature, VersionedTransaction};
use mb_swig::ix::{SwigWallet, wallet_address};
use mb_swig::mandate::{Mandate, Mode};
use serde::Serialize;
use serde_json::{Value, json};
use solana_message::{VersionedMessage, v0};

use crate::mandate::{Mandates, Network, ask_signer};

pub const FORMAT: &str = "mb-devnet/1";
/// What the round trip wraps and unwraps.
pub const WRAP_LAMPORTS: u64 = 5_000_000;
/// The wallet needs the wrap and the wSOL account's rent (back on close).
const WALLET_MIN: u64 = WRAP_LAMPORTS + 2_039_280;
/// Below this the session key asks the faucet for one SOL.
const FEES_MIN: u64 = 20_000_000;
const AIRDROP: u64 = 1_000_000_000;
const TOKEN_PROGRAM: Address =
    Address::from_str_const("TokenkegQfeZyiNwAJbNbGKPFXCWuBvf9Ss623VQ5DA");

#[derive(Clone, Debug, Serialize)]
pub struct Step {
    pub step: &'static str,
    pub pass: bool,
    pub detail: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub signature: Option<String>,
}

fn step(step: &'static str, pass: bool, detail: impl Into<String>) -> Step {
    Step {
        step,
        pass,
        detail: detail.into(),
        signature: None,
    }
}

fn report(steps: Vec<Step>, started: Instant) -> Value {
    let pass = !steps.is_empty() && steps.iter().all(|s| s.pass) && steps.len() == 6;
    let signature = steps
        .iter()
        .find(|s| s.step == "round_trip")
        .and_then(|s| s.signature.clone())
        .filter(|_| pass);
    json!({
        "format": FORMAT,
        "network": "devnet",
        "pass": pass,
        "signature": signature,
        "steps": steps,
        "secs": started.elapsed().as_secs_f64(),
    })
}

fn sol(l: u64) -> String {
    format!("{} SOL", l as f64 / 1e9)
}

/// The run. Never errors: a step that fails ends it, with why.
pub async fn run(m: &Mandates) -> Value {
    let started = Instant::now();
    let mut steps = vec![];
    macro_rules! fail {
        ($name:expr, $why:expr) => {{
            steps.push(step($name, false, $why));
            return report(steps, started);
        }};
    }
    if m.network() != Network::Devnet {
        fail!(
            "signer",
            "the mandate panel is on mainnet: the devnet run needs MB_MANDATE_NETWORK=devnet"
        );
    }
    let rpc = m.rpc();
    // 1. The signer and its mandate.
    let sock = m.signer_socket();
    let key = match ask_signer(sock, &json!({"op": "pubkey"})).await {
        Ok(v) => match v["pubkey"].as_str().and_then(|s| s.parse::<Address>().ok()) {
            Some(k) => k,
            None => fail!("signer", "the signer's answer has no key"),
        },
        Err(e) => fail!("signer", format!("no signer: {e}")),
    };
    let mandate = match ask_signer(sock, &json!({"op": "mandate"})).await {
        Ok(v) => match Mandate::from_json(&v["mandate"].to_string()) {
            Ok(x) => x,
            Err(e) => fail!("signer", format!("the signer's mandate: {e}")),
        },
        Err(e) => fail!("signer", format!("the signer's mandate: {e}")),
    };
    let (Mode::Swig, Some(config), Some(wallet), Some(role)) =
        (mandate.mode, mandate.swig, mandate.wallet, mandate.role_id)
    else {
        fail!(
            "signer",
            "the signer has no Swig mandate yet: create it on devnet in the Live view first"
        );
    };
    if mandate.session_key != Some(key) {
        fail!("signer", "the mandate was granted to another session key");
    }
    let (w, wallet_bump) = wallet_address(&config);
    if w != wallet {
        fail!("signer", "the mandate's wallet is not its Swig config's");
    }
    let swig = SwigWallet {
        id: [0; 32],
        config,
        config_bump: 0,
        wallet,
        wallet_bump,
    };
    steps.push(step(
        "signer",
        true,
        format!("session key {key}, Swig wallet {wallet}, role {role}"),
    ));

    // 2. Fees: the session key's devnet SOL.
    let lamports = |a: Address| async move {
        rpc.account_infos(&[a])
            .await
            .map(|v| v.first().cloned().flatten().map_or(0, |i| i.lamports))
    };
    let mut fees = match lamports(key).await {
        Ok(l) => l,
        Err(e) => fail!("fees", format!("reading the session key: {e:#}")),
    };
    if fees < FEES_MIN {
        let _ = rpc
            .call("requestAirdrop", json!([key.to_string(), AIRDROP]))
            .await;
        let until = Instant::now() + Duration::from_secs(40);
        while Instant::now() < until {
            tokio::time::sleep(Duration::from_secs(2)).await;
            if let Ok(l) = lamports(key).await
                && l >= FEES_MIN
            {
                fees = l;
                break;
            }
        }
    }
    if fees < FEES_MIN {
        fail!(
            "fees",
            format!(
                "the session key has {} and the faucet didn't top it up: send it devnet SOL (faucet.solana.com) at {key}",
                sol(fees)
            )
        );
    }
    steps.push(step(
        "fees",
        true,
        format!("the session key has {}", sol(fees)),
    ));

    // 3. The wallet.
    let before = match lamports(wallet).await {
        Ok(l) => l,
        Err(e) => fail!("wallet", format!("reading the wallet: {e:#}")),
    };
    if before < WALLET_MIN {
        fail!(
            "wallet",
            format!(
                "the wallet has {}, needs {}: fund it from the Live view (devnet)",
                sol(before),
                sol(WALLET_MIN)
            )
        );
    }
    steps.push(step(
        "wallet",
        true,
        format!("the wallet has {}", sol(before)),
    ));

    // 4. The round trip.
    let wsol = ata(&wallet, &TOKEN_PROGRAM, &NATIVE_MINT);
    let ixs = round_trip(&swig, role, &key, &wallet, &wsol);
    let bh = match rpc.latest_blockhash().await {
        Ok(b) => b,
        Err(e) => fail!("round_trip", format!("a blockhash: {e:#}")),
    };
    let tx = match sign(sock, &key, &ixs, bh.hash, "devnet round trip").await {
        Ok(t) => t,
        Err(e) => fail!("round_trip", e),
    };
    let sig = tx.signatures[0];
    if let Err(e) = rpc.send(&tx).await {
        tracing::info!(error = %format!("{e:#}"), "devnet run: send (confirming anyway)");
    }
    let deadline = Instant::now() + Duration::from_secs(60);
    match rpc
        .confirm(
            &sig,
            bh.last_valid_block_height,
            deadline,
            Duration::from_millis(800),
        )
        .await
    {
        Confirmation::Landed { err: None, slot } => {
            let mut s = step(
                "round_trip",
                true,
                format!(
                    "landed in slot {slot}: wrapped and unwrapped {} through the Swig role",
                    sol(WRAP_LAMPORTS)
                ),
            );
            s.signature = Some(sig.to_string());
            steps.push(s);
        }
        Confirmation::Landed { err: Some(e), .. } => {
            fail!("round_trip", format!("landed and failed ({sig}): {e}"))
        }
        Confirmation::NotLanded => fail!("round_trip", format!("not landed ({sig})")),
        Confirmation::Unknown => fail!("round_trip", format!("unconfirmed after 60 s ({sig})")),
    }

    // 5. Expiry: a blockhash already past its last valid height.
    match expired_blockhash(rpc).await {
        Err(e) => fail!("expiry", format!("finding an expired blockhash: {e:#}")),
        Ok((hash, last_valid)) => {
            let tx = match sign(sock, &key, &ixs, hash, "devnet expiry check").await {
                Ok(t) => t,
                Err(e) => fail!("expiry", e),
            };
            let refused = rpc.send(&tx).await.is_err();
            let c = rpc
                .confirm(
                    &tx.signatures[0],
                    last_valid,
                    Instant::now() + Duration::from_secs(15),
                    Duration::from_millis(800),
                )
                .await;
            if c != Confirmation::NotLanded {
                fail!("expiry", format!("an expired transaction came back {c:?}"));
            }
            steps.push(step(
                "expiry",
                true,
                format!(
                    "an expired blockhash: {}reported not landed",
                    if refused {
                        "refused by the cluster, "
                    } else {
                        ""
                    }
                ),
            ));
        }
    }

    // 6. Reconciliation.
    let after = match lamports(wallet).await {
        Ok(l) => l,
        Err(e) => fail!("reconciliation", format!("reading the wallet: {e:#}")),
    };
    let left = match rpc.account_infos(&[wsol]).await {
        Ok(v) => v.first().cloned().flatten().is_some(),
        Err(e) => fail!("reconciliation", format!("reading the wSOL account: {e:#}")),
    };
    if after != before || left {
        fail!(
            "reconciliation",
            format!(
                "the wallet had {} and has {}{}",
                sol(before),
                sol(after),
                if left {
                    ", and a wSOL account is left"
                } else {
                    ""
                }
            )
        );
    }
    steps.push(step(
        "reconciliation",
        true,
        format!(
            "the wallet holds {} as before, no wSOL account left",
            sol(after)
        ),
    ));
    report(steps, started)
}

/// A buy's wrapping, as `mb_chain::build` does it, with no swap between:
/// the wallet's wSOL account created, `WRAP_LAMPORTS` wrapped, closed back
/// to the wallet. The owner's instructions run through the Swig role; the
/// session key pays.
fn round_trip(
    swig: &SwigWallet,
    role: u32,
    session: &Address,
    wallet: &Address,
    wsol: &Address,
) -> Vec<Instruction> {
    let owner = vec![
        create_ata_idempotent(wallet, wallet, &NATIVE_MINT, &TOKEN_PROGRAM),
        programs::transfer(wallet, wsol, WRAP_LAMPORTS),
        programs::sync_native(&TOKEN_PROGRAM, wsol),
        programs::close_account(&TOKEN_PROGRAM, wsol, wallet, wallet),
    ];
    let mut ixs = vec![
        programs::set_compute_unit_limit(120_000),
        programs::set_compute_unit_price(10_000),
    ];
    ixs.extend(mb_swig::ix::wrap(swig, role, session, owner));
    ixs
}

/// The unsigned transaction, signed by `mb-signer` (against its mandate).
async fn sign(
    sock: &std::path::Path,
    payer: &Address,
    ixs: &[Instruction],
    hash: Hash,
    purpose: &str,
) -> Result<VersionedTransaction, String> {
    let msg = v0::Message::try_compile(payer, ixs, &[], hash).map_err(|e| format!("{e:?}"))?;
    let tx = VersionedTransaction {
        signatures: vec![Signature::default(); msg.header.num_required_signatures as usize],
        message: VersionedMessage::V0(msg),
    };
    let v = ask_signer(
        sock,
        &json!({"op": "sign", "tx": mb_chain::tx_base64(&tx), "purpose": purpose}),
    )
    .await?;
    if v["ok"] != true {
        return Err(format!(
            "the signer refused: {}",
            v["refused"].as_str().or(v["error"].as_str()).unwrap_or("?")
        ));
    }
    let signed = v["tx"]
        .as_str()
        .ok_or("the signer's answer has no transaction")?;
    mb_chain::tx_from_base64(signed).map_err(|e| format!("the signed transaction: {e:#}"))
}

/// A blockhash whose last valid height has passed: a block about 300 slots
/// back (skipped slots are tried past).
async fn expired_blockhash(rpc: &mb_chain::ChainRpc) -> anyhow::Result<(Hash, u64)> {
    let now = rpc.slot().await?;
    for back in 300..320u64 {
        let v = rpc
            .call(
                "getBlock",
                json!([now.saturating_sub(back), {"transactionDetails": "none", "rewards": false,
                    "maxSupportedTransactionVersion": mb_types::MAX_TX_VERSION,
                    "commitment": "finalized"}]),
            )
            .await;
        let Ok(v) = v else { continue };
        let (Some(h), Some(height)) = (
            v["blockhash"].as_str().and_then(|s| s.parse::<Hash>().ok()),
            v["blockHeight"].as_u64(),
        ) else {
            continue;
        };
        let last_valid = height + 150;
        if rpc.block_height().await? > last_valid {
            return Ok((h, last_valid));
        }
    }
    anyhow::bail!("no block about 300 slots back")
}

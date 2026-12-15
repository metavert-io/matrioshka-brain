//! Jupiter hop legs: the instructions for a swap, from the same service the
//! brain quotes (`GET /swap/v1/quote`, then `POST /swap/v1/swap-instructions`
//! for that quote), fetched at build time for the leg's amount, and the
//! address lookup tables the route needs.
//!
//! `build` takes the client as a trait object so tests use a fake.

use std::future::Future;
use std::pin::Pin;
use std::sync::Arc;
use std::time::Duration;

use anyhow::{Context, Result, anyhow, ensure};
use base64::Engine as _;
use serde_json::{Value, json};
use solana_address::Address;
use solana_instruction::{AccountMeta, Instruction};
use solana_message::AddressLookupTableAccount;

use crate::rpc::ChainRpc;

pub type BoxFuture<'a, T> = Pin<Box<dyn Future<Output = T> + Send + 'a>>;

/// One hop: swap exactly `amount_in` of `mint_in` for `mint_out`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct HopRequest {
    pub mint_in: Address,
    pub mint_out: Address,
    pub amount_in: u64,
    pub slippage_bps: u16,
    /// The token owner (Jupiter's `userPublicKey`).
    pub user: Address,
}

/// A hop's instructions, in the order the transaction runs them.
#[derive(Clone, Debug)]
pub struct JupiterSwap {
    pub setup: Vec<Instruction>,
    pub swap: Instruction,
    pub cleanup: Option<Instruction>,
    pub lookup_tables: Vec<AddressLookupTableAccount>,
    /// What the quote expects out, and the least the swap accepts.
    pub out_amount: u64,
    pub min_out: u64,
    /// Jupiter's quote response, for the caller to keep as evidence.
    pub quote: Value,
}

impl JupiterSwap {
    pub fn instructions(&self) -> Vec<Instruction> {
        let mut v = self.setup.clone();
        v.push(self.swap.clone());
        v.extend(self.cleanup.clone());
        v
    }
}

pub trait JupiterSwaps: Send + Sync {
    fn swap(&self, req: HopRequest) -> BoxFuture<'_, Result<JupiterSwap>>;
}

/// Parses one instruction of a swap-instructions response.
pub fn parse_instruction(v: &Value) -> Result<Instruction> {
    let program_id: Address = v["programId"]
        .as_str()
        .context("programId")?
        .parse()
        .map_err(|_| anyhow!("bad programId"))?;
    let accounts = v["accounts"]
        .as_array()
        .context("accounts")?
        .iter()
        .map(|a| {
            let k: Address = a["pubkey"]
                .as_str()
                .context("pubkey")?
                .parse()
                .map_err(|_| anyhow!("bad pubkey"))?;
            Ok(AccountMeta {
                pubkey: k,
                is_signer: a["isSigner"].as_bool().unwrap_or(false),
                is_writable: a["isWritable"].as_bool().unwrap_or(false),
            })
        })
        .collect::<Result<Vec<_>>>()?;
    let data = base64::engine::general_purpose::STANDARD
        .decode(v["data"].as_str().context("data")?)
        .context("data is not base64")?;
    Ok(Instruction {
        program_id,
        accounts,
        data,
    })
}

/// Setup, swap and cleanup instructions, and lookup table addresses.
pub type SwapInstructions = (
    Vec<Instruction>,
    Instruction,
    Option<Instruction>,
    Vec<Address>,
);

/// The instructions of a swap-instructions response, and the lookup table
/// addresses it names. Compute-budget instructions are left out (`build`
/// sets the transaction's own), and so are `otherInstructions`.
pub fn parse_swap_instructions(v: &Value) -> Result<SwapInstructions> {
    if let Some(e) = v["error"].as_str() {
        return Err(anyhow!("Jupiter: {e}"));
    }
    let setup = v["setupInstructions"]
        .as_array()
        .into_iter()
        .flatten()
        .map(parse_instruction)
        .collect::<Result<Vec<_>>>()?;
    let swap = parse_instruction(&v["swapInstruction"]).context("swapInstruction")?;
    let cleanup = match &v["cleanupInstruction"] {
        Value::Null => None,
        c => Some(parse_instruction(c).context("cleanupInstruction")?),
    };
    let alts = v["addressLookupTableAddresses"]
        .as_array()
        .into_iter()
        .flatten()
        .map(|a| {
            a.as_str()
                .and_then(|s| s.parse().ok())
                .ok_or_else(|| anyhow!("bad lookup table address"))
        })
        .collect::<Result<Vec<Address>>>()?;
    Ok((setup, swap, cleanup, alts))
}

fn u64_of(v: &Value) -> Option<u64> {
    match v {
        Value::String(s) => s.parse().ok(),
        Value::Number(n) => n.as_u64(),
        _ => None,
    }
}

/// Jupiter over HTTP, with lookup tables read through the RPC.
#[derive(Clone)]
pub struct JupiterHttp {
    http: reqwest::Client,
    base: Arc<str>,
    key: Option<Arc<str>>,
    rpc: ChainRpc,
}

impl std::fmt::Debug for JupiterHttp {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("JupiterHttp").finish_non_exhaustive()
    }
}

pub const BASE: &str = "https://api.jup.ag";

impl JupiterHttp {
    /// `base`: None for Jupiter itself (tests point it at a fake).
    pub fn new(base: Option<&str>, key: Option<&str>, rpc: ChainRpc) -> Self {
        Self {
            http: reqwest::Client::builder()
                .timeout(Duration::from_secs(10))
                .user_agent("matrioshka-brain/0.1")
                .build()
                .expect("http client"),
            base: base.unwrap_or(BASE).trim_end_matches('/').into(),
            key: key.filter(|k| !k.is_empty()).map(Into::into),
            rpc,
        }
    }

    async fn get_json(&self, req: reqwest::RequestBuilder, what: &str) -> Result<Value> {
        let req = match &self.key {
            Some(k) => req.header("x-api-key", &**k),
            None => req,
        };
        let res = req
            .send()
            .await
            .map_err(|e| anyhow!("Jupiter {what}: {}", e.without_url()))?;
        let status = res.status();
        let body = res
            .bytes()
            .await
            .map_err(|e| anyhow!("Jupiter {what}: {}", e.without_url()))?;
        ensure!(
            status.is_success(),
            "Jupiter {what}: HTTP {status}: {}",
            String::from_utf8_lossy(&body)
                .chars()
                .take(200)
                .collect::<String>()
        );
        Ok(serde_json::from_slice(&body)?)
    }

    async fn run(&self, r: HopRequest) -> Result<JupiterSwap> {
        let query = [
            ("inputMint", r.mint_in.to_string()),
            ("outputMint", r.mint_out.to_string()),
            ("amount", r.amount_in.to_string()),
            ("slippageBps", r.slippage_bps.to_string()),
            ("restrictIntermediateTokens", "true".to_string()),
        ];
        let quote = self
            .get_json(
                self.http
                    .get(format!("{}/swap/v1/quote", self.base))
                    .query(&query),
                "quote",
            )
            .await?;
        ensure!(
            u64_of(&quote["inAmount"]) == Some(r.amount_in)
                && quote["inputMint"].as_str() == Some(&r.mint_in.to_string())
                && quote["outputMint"].as_str() == Some(&r.mint_out.to_string()),
            "Jupiter quoted another swap than the one asked for"
        );
        let out_amount = u64_of(&quote["outAmount"]).context("outAmount")?;
        let min_out = u64_of(&quote["otherAmountThreshold"]).context("otherAmountThreshold")?;
        let body = json!({
            "quoteResponse": quote,
            "userPublicKey": r.user.to_string(),
            "wrapAndUnwrapSol": true,
            "dynamicComputeUnitLimit": false,
        });
        let v = self
            .get_json(
                self.http
                    .post(format!("{}/swap/v1/swap-instructions", self.base))
                    .json(&body),
                "swap-instructions",
            )
            .await?;
        let (setup, swap, cleanup, alts) = parse_swap_instructions(&v)?;
        let lookup_tables = self.rpc.lookup_tables(&alts).await?;
        Ok(JupiterSwap {
            setup,
            swap,
            cleanup,
            lookup_tables,
            out_amount,
            min_out,
            quote,
        })
    }
}

impl JupiterSwaps for JupiterHttp {
    fn swap(&self, req: HopRequest) -> BoxFuture<'_, Result<JupiterSwap>> {
        Box::pin(self.run(req))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_a_swap_instructions_response() {
        let k = solana_signer::Signer::pubkey(&solana_keypair::Keypair::new());
        let ix = |data: &str| {
            json!({"programId": k.to_string(),
                   "accounts": [{"pubkey": k.to_string(), "isSigner": true, "isWritable": false}],
                   "data": data})
        };
        let v = json!({
            "computeBudgetInstructions": [ix("AsBcAA==")],
            "setupInstructions": [ix("AQ==")],
            "swapInstruction": ix("AgM="),
            "cleanupInstruction": null,
            "otherInstructions": [],
            "addressLookupTableAddresses": [k.to_string()],
        });
        let (setup, swap, cleanup, alts) = parse_swap_instructions(&v).unwrap();
        assert_eq!(setup.len(), 1);
        assert_eq!(setup[0].data, [1]);
        assert_eq!(swap.data, [2, 3]);
        assert!(swap.accounts[0].is_signer && !swap.accounts[0].is_writable);
        assert!(cleanup.is_none());
        assert_eq!(alts, [k]);
        assert!(parse_swap_instructions(&json!({"error": "no route"})).is_err());
        assert!(parse_instruction(&json!({"programId": "x"})).is_err());
    }
}

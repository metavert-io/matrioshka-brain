//! Solana JSON-RPC for the live adapter: blockhash, send, confirm, and the
//! landed transaction read back into a fill.
//!
//! Sends go to Helius's sender when one is configured (it requires a tip
//! and a compute-unit price, and takes no retries), the rest to the RPC.
//! Both URLs can carry an API key, so neither is ever logged, printed by
//! `Debug` or put in an error.

use std::sync::Arc;
use std::time::{Duration, Instant};

use anyhow::{Context, Result, anyhow, bail, ensure};
use base64::Engine as _;
use mb_contracts::exec::Intent;
use serde_json::{Value, json};
use solana_address::Address;
use solana_hash::Hash;
use solana_message::AddressLookupTableAccount;
use solana_signature::Signature;
use solana_transaction::versioned::VersionedTransaction;

use crate::fill::{FillCtx, LiveFill, parse_fill};
use crate::programs::{ADDRESS_LOOKUP_TABLE_PROGRAM_ID, decode_lookup_table};

/// Counts a request to the metered RPC by its method (the brain passes
/// its Helius `UsageMeter`, so sends, confirmations, simulations and account
/// fetches show in the usage panel).
pub type Meter = Arc<dyn Fn(&str) + Send + Sync>;

#[derive(Clone)]
pub struct ChainRpc {
    http: reqwest::Client,
    url: Arc<str>,
    sender: Option<Arc<str>>,
    meter: Option<Meter>,
}

impl std::fmt::Debug for ChainRpc {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ChainRpc")
            .field("sender", &self.sender.is_some())
            .field("metered", &self.meter.is_some())
            .finish_non_exhaustive()
    }
}

/// An account as the RPC reports it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AccountInfo {
    pub owner: Address,
    pub lamports: u64,
    pub data: Vec<u8>,
}

/// One of a mint's largest token accounts (`getTokenLargestAccounts`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TokenHolding {
    pub account: Address,
    pub amount: u64,
}

/// A recent blockhash and the last block height a transaction using it can
/// land at.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Blockhash {
    pub hash: Hash,
    pub last_valid_block_height: u64,
}

/// A signature's status as the RPC reports it.
#[derive(Clone, Debug, PartialEq)]
pub struct SigStatus {
    pub slot: u64,
    /// The transaction's error, as JSON text; None if it succeeded.
    pub err: Option<String>,
    /// "processed", "confirmed" or "finalized".
    pub confirmation: String,
}

/// How a sent transaction ended.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Confirmation {
    /// Landed (confirmed) at `slot`; `err` is set when it landed and failed
    /// (fees paid, nothing traded).
    Landed { slot: u64, err: Option<String> },
    /// Its blockhash expired without it landing: it never will.
    NotLanded,
    /// The deadline passed (or the RPC kept failing) before either was
    /// known: reconcile later.
    Unknown,
}

impl ChainRpc {
    /// `url`: the JSON-RPC endpoint. `sender`: where to send transactions
    /// instead (Helius's sender), if set.
    pub fn new(url: &str, sender: Option<&str>) -> Self {
        Self {
            http: reqwest::Client::builder()
                .timeout(Duration::from_secs(10))
                .build()
                .expect("http client"),
            url: url.into(),
            sender: sender.filter(|s| !s.is_empty()).map(Into::into),
            meter: None,
        }
    }

    /// Counts every request to the RPC with `meter` (not those to the
    /// sender: Helius's sender spends no credits). A request refused with
    /// 429 isn't counted (it isn't billed).
    pub fn with_meter(mut self, meter: Meter) -> Self {
        self.meter = Some(meter);
        self
    }

    async fn call_at(&self, url: &str, method: &str, params: Value) -> Result<Value> {
        let body = json!({ "jsonrpc": "2.0", "id": 1, "method": method, "params": params });
        let res = self
            .http
            .post(url)
            .json(&body)
            .send()
            .await
            .map_err(|e| anyhow!("{method}: {}", e.without_url()))?;
        let status = res.status();
        if status.as_u16() != 429
            && *url == *self.url
            && let Some(m) = &self.meter
        {
            m(method);
        }
        let v: Value = res
            .json()
            .await
            .map_err(|e| anyhow!("{method}: HTTP {status}: {}", e.without_url()))?;
        if let Some(e) = v.get("error").filter(|e| !e.is_null()) {
            bail!("{method}: {}", e["message"].as_str().unwrap_or("RPC error"));
        }
        ensure!(status.is_success(), "{method}: HTTP {status}");
        Ok(v["result"].clone())
    }

    pub async fn call(&self, method: &str, params: Value) -> Result<Value> {
        self.call_at(&self.url, method, params).await
    }

    pub async fn latest_blockhash(&self) -> Result<Blockhash> {
        let v = self
            .call("getLatestBlockhash", json!([{ "commitment": "confirmed" }]))
            .await?;
        let hash: Hash = v["value"]["blockhash"]
            .as_str()
            .context("blockhash")?
            .parse()
            .map_err(|_| anyhow!("bad blockhash"))?;
        Ok(Blockhash {
            hash,
            last_valid_block_height: v["value"]["lastValidBlockHeight"]
                .as_u64()
                .context("lastValidBlockHeight")?,
        })
    }

    pub async fn block_height(&self) -> Result<u64> {
        self.call("getBlockHeight", json!([{ "commitment": "confirmed" }]))
            .await?
            .as_u64()
            .context("block height")
    }

    /// Sends a signed transaction (no preflight: the confirmation tells).
    /// Returns its signature, checked against the one the node reports.
    pub async fn send(&self, tx: &VersionedTransaction) -> Result<Signature> {
        let sig = *tx.signatures.first().context("unsigned transaction")?;
        ensure!(sig != Signature::default(), "unsigned transaction");
        let mut opts = json!({ "encoding": "base64", "skipPreflight": true });
        let url = match &self.sender {
            Some(s) => {
                opts["maxRetries"] = json!(0);
                s.clone()
            }
            None => self.url.clone(),
        };
        let v = self
            .call_at(&url, "sendTransaction", json!([crate::tx_base64(tx), opts]))
            .await?;
        ensure!(
            v.as_str() == Some(sig.to_string().as_str()),
            "the node reported another signature"
        );
        Ok(sig)
    }

    pub async fn signature_status(&self, sig: &Signature) -> Result<Option<SigStatus>> {
        let v = self
            .call(
                "getSignatureStatuses",
                json!([[sig.to_string()], { "searchTransactionHistory": true }]),
            )
            .await?;
        let s = &v["value"][0];
        if s.is_null() {
            return Ok(None);
        }
        Ok(Some(SigStatus {
            slot: s["slot"].as_u64().context("slot")?,
            err: (!s["err"].is_null()).then(|| s["err"].to_string()),
            confirmation: s["confirmationStatus"]
                .as_str()
                .unwrap_or("processed")
                .to_string(),
        }))
    }

    /// Waits for `sig` to be confirmed, polling every `poll`, until its
    /// blockhash expires (past `last_valid_block_height`: not landed) or
    /// `deadline` passes (unknown).
    pub async fn confirm(
        &self,
        sig: &Signature,
        last_valid_block_height: u64,
        deadline: Instant,
        poll: Duration,
    ) -> Confirmation {
        loop {
            match self.signature_status(sig).await {
                Ok(Some(s)) if s.confirmation != "processed" => {
                    return Confirmation::Landed {
                        slot: s.slot,
                        err: s.err,
                    };
                }
                Ok(None) => {
                    if let Ok(h) = self.block_height().await
                        && h > last_valid_block_height
                    {
                        // Expired; one last look, in case it landed between
                        // the two reads.
                        return match self.signature_status(sig).await {
                            Ok(Some(s)) if s.confirmation != "processed" => Confirmation::Landed {
                                slot: s.slot,
                                err: s.err,
                            },
                            Ok(None) => Confirmation::NotLanded,
                            _ => Confirmation::Unknown,
                        };
                    }
                }
                Ok(Some(_)) => {}
                Err(e) => tracing::debug!(error = %e, "signature status"),
            }
            if Instant::now() + poll > deadline {
                return Confirmation::Unknown;
            }
            tokio::time::sleep(poll).await;
        }
    }

    /// The landed transaction (`getTransaction`, JSON encoding, any version
    /// up to [`mb_types::MAX_TX_VERSION`]), or None if the node doesn't
    /// have it.
    pub async fn transaction(&self, sig: &Signature) -> Result<Option<Value>> {
        let v = self
            .call(
                "getTransaction",
                json!([sig.to_string(), {
                    "encoding": "json",
                    "commitment": "confirmed",
                    "maxSupportedTransactionVersion": mb_types::MAX_TX_VERSION,
                }]),
            )
            .await?;
        Ok((!v.is_null()).then_some(v))
    }

    /// What the landed transaction did for `intent`: amounts, fees, slot
    /// (see [`parse_fill`]). None if the node doesn't have it.
    pub async fn fill_from_chain(
        &self,
        sig: &Signature,
        intent: &Intent,
        ctx: &FillCtx,
    ) -> Result<Option<LiveFill>> {
        match self.transaction(sig).await? {
            Some(v) => parse_fill(&v, intent, ctx).map(Some),
            None => Ok(None),
        }
    }

    /// The memos a landed transaction carries, with whether it succeeded,
    /// its signers, slot and block time (see [`crate::anchor::TxMemos`]).
    /// None if the node doesn't have it.
    pub async fn transaction_memos(
        &self,
        sig: &Signature,
    ) -> Result<Option<crate::anchor::TxMemos>> {
        match self.transaction(sig).await? {
            Some(v) => crate::anchor::parse_tx_memos(&v).map(Some),
            None => Ok(None),
        }
    }

    /// Accounts' owner and data, in order (None where absent).
    pub async fn accounts(&self, keys: &[Address]) -> Result<Vec<Option<(Address, Vec<u8>)>>> {
        Ok(self
            .account_infos(keys)
            .await?
            .into_iter()
            .map(|a| a.map(|a| (a.owner, a.data)))
            .collect())
    }

    /// Accounts in order (None where absent), up to 100 per call.
    pub async fn account_infos(&self, keys: &[Address]) -> Result<Vec<Option<AccountInfo>>> {
        if keys.is_empty() {
            return Ok(vec![]);
        }
        let ks: Vec<String> = keys.iter().map(|k| k.to_string()).collect();
        let v = self
            .call(
                "getMultipleAccounts",
                json!([ks, { "encoding": "base64", "commitment": "confirmed" }]),
            )
            .await?;
        let list = v["value"].as_array().context("accounts")?;
        ensure!(list.len() == keys.len(), "getMultipleAccounts: wrong count");
        list.iter().map(parse_account).collect()
    }

    /// A mint's largest token accounts (up to 20), largest first.
    pub async fn token_largest_accounts(&self, mint: &Address) -> Result<Vec<TokenHolding>> {
        let v = self
            .call(
                "getTokenLargestAccounts",
                json!([mint.to_string(), { "commitment": "confirmed" }]),
            )
            .await?;
        v["value"]
            .as_array()
            .context("largest accounts")?
            .iter()
            .map(|a| {
                Ok(TokenHolding {
                    account: a["address"]
                        .as_str()
                        .context("address")?
                        .parse()
                        .map_err(|_| anyhow!("bad address"))?,
                    amount: a["amount"]
                        .as_str()
                        .context("amount")?
                        .parse()
                        .context("amount")?,
                })
            })
            .collect()
    }

    /// Simulates `tx` (see [`crate::simulate`]); nothing is signed or
    /// sent. Signatures aren't verified and the blockhash is replaced with
    /// a recent one, so an unsigned transaction built on any blockhash
    /// simulates. `accounts` come back as they would be after it.
    pub async fn simulate(
        &self,
        tx: &VersionedTransaction,
        accounts: &[Address],
    ) -> Result<crate::simulate::Simulation> {
        let ks: Vec<String> = accounts.iter().map(|k| k.to_string()).collect();
        let v = self
            .call(
                "simulateTransaction",
                json!([crate::tx_base64(tx), {
                    "encoding": "base64",
                    "commitment": "confirmed",
                    "sigVerify": false,
                    "replaceRecentBlockhash": true,
                    "innerInstructions": true,
                    "accounts": { "encoding": "base64", "addresses": ks },
                }]),
            )
            .await?;
        crate::simulate::parse_simulation(&v, accounts.len())
    }

    /// The current slot (`getSlot`, confirmed).
    pub async fn slot(&self) -> Result<u64> {
        self.call("getSlot", json!([{ "commitment": "confirmed" }]))
            .await?
            .as_u64()
            .context("slot")
    }

    /// `getHealth`: Ok when the node says "ok".
    pub async fn health(&self) -> Result<()> {
        let v = self.call("getHealth", json!([])).await?;
        ensure!(v.as_str() == Some("ok"), "getHealth: not ok");
        Ok(())
    }

    /// Address lookup tables by address; every one must exist.
    pub async fn lookup_tables(&self, keys: &[Address]) -> Result<Vec<AddressLookupTableAccount>> {
        let got = self.accounts(keys).await?;
        keys.iter()
            .zip(got)
            .map(|(k, a)| {
                let (owner, data) = a.with_context(|| format!("lookup table {k} not found"))?;
                ensure!(
                    owner == ADDRESS_LOOKUP_TABLE_PROGRAM_ID,
                    "{k} is not a lookup table"
                );
                Ok(AddressLookupTableAccount {
                    key: *k,
                    addresses: decode_lookup_table(&data)
                        .with_context(|| format!("lookup table {k}: bad data"))?,
                })
            })
            .collect()
    }
}

/// An account in a JSON-RPC result (base64 data); None for null.
pub(crate) fn parse_account(a: &Value) -> Result<Option<AccountInfo>> {
    if a.is_null() {
        return Ok(None);
    }
    let owner: Address = a["owner"]
        .as_str()
        .context("owner")?
        .parse()
        .map_err(|_| anyhow!("bad owner"))?;
    let data =
        base64::engine::general_purpose::STANDARD.decode(a["data"][0].as_str().context("data")?)?;
    Ok(Some(AccountInfo {
        owner,
        lamports: a["lamports"].as_u64().unwrap_or(0),
        data,
    }))
}

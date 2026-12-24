//! A small JSON-RPC client for the twin: the handful of Solana methods its
//! actors need, plus Surfpool's `surfnet_setAccount` cheatcode. Errors
//! never carry the URL (a forked datasource's URL can hold an API key).

use std::time::{Duration, Instant};

use anyhow::{Context, Result, anyhow};
use base64::Engine as _;
use serde_json::{Value, json};
use solana_account::Account;
use solana_address::Address;
use solana_hash::Hash;
use solana_transaction::Transaction;

/// An error the node answered with (as opposed to a transport failure).
#[derive(Clone, Debug, PartialEq)]
pub struct RpcError {
    pub code: i64,
    pub message: String,
    pub data: Value,
}

impl std::fmt::Display for RpcError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "rpc error {}: {}", self.code, self.message)
    }
}

impl std::error::Error for RpcError {}

impl RpcError {
    /// The node refused the transaction because it doesn't know its
    /// blockhash (too old, or never issued).
    pub fn is_blockhash_not_found(&self) -> bool {
        let s = format!("{} {}", self.message, self.data).to_lowercase();
        s.contains("blockhash not found") || s.contains("blockhashnotfound")
    }
}

/// How a transaction ended, as `getSignatureStatuses` reports it.
#[derive(Clone, Debug, PartialEq)]
pub enum Landing {
    /// It landed; `err` is the program's error if it failed on chain.
    Landed { slot: u64, err: Option<Value> },
    /// The node doesn't know it (dropped, never sent, or not yet seen).
    Unknown,
}

impl Landing {
    pub fn succeeded(&self) -> bool {
        matches!(self, Landing::Landed { err: None, .. })
    }
}

#[derive(Clone)]
pub struct Rpc {
    url: String,
    http: reqwest::Client,
}

impl std::fmt::Debug for Rpc {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        // The URL can carry a key: never shown.
        f.write_str("Rpc { .. }")
    }
}

/// Serializes a legacy transaction in its wire format.
pub fn wire(tx: &Transaction) -> Vec<u8> {
    wincode::serialize(tx).expect("transaction serializes")
}

/// Parses a legacy transaction from its wire format.
pub fn parse_wire(b: &[u8]) -> Option<Transaction> {
    wincode::deserialize(b).ok()
}

impl Rpc {
    pub fn new(url: impl Into<String>) -> Self {
        Self {
            url: url.into(),
            http: reqwest::Client::builder()
                .timeout(Duration::from_secs(60))
                .build()
                .expect("http client"),
        }
    }

    /// The whole response object (`result` or `error`).
    pub async fn call_raw(&self, method: &str, params: Value) -> Result<Value> {
        let body = json!({"jsonrpc": "2.0", "id": 1, "method": method, "params": params});
        let resp = self
            .http
            .post(&self.url)
            .json(&body)
            .send()
            .await
            .map_err(|e| anyhow!("{method}: request failed: {}", e.without_url()))?;
        let status = resp.status();
        resp.json()
            .await
            .map_err(|e| anyhow!("{method}: bad response ({status}): {}", e.without_url()))
    }

    /// `result`, or the node's error as an [`RpcError`] inside the
    /// `anyhow::Error` (downcast to inspect it).
    pub async fn call(&self, method: &str, params: Value) -> Result<Value> {
        let v = self.call_raw(method, params).await?;
        if let Some(e) = v.get("error") {
            return Err(RpcError {
                code: e["code"].as_i64().unwrap_or(0),
                message: e["message"].as_str().unwrap_or("").to_string(),
                data: e.get("data").cloned().unwrap_or(Value::Null),
            }
            .into());
        }
        Ok(v["result"].clone())
    }

    pub async fn slot(&self) -> Result<u64> {
        self.call("getSlot", json!([{"commitment": "processed"}]))
            .await?
            .as_u64()
            .context("slot")
    }

    pub async fn account(&self, a: &Address) -> Result<Option<Account>> {
        let r = self
            .call(
                "getAccountInfo",
                json!([a.to_string(), {"encoding": "base64", "commitment": "processed"}]),
            )
            .await?;
        account_from_json(&r["value"])
    }

    pub async fn accounts(&self, keys: &[Address]) -> Result<Vec<Option<Account>>> {
        let ks: Vec<String> = keys.iter().map(|k| k.to_string()).collect();
        let r = self
            .call(
                "getMultipleAccounts",
                json!([ks, {"encoding": "base64", "commitment": "processed"}]),
            )
            .await?;
        r["value"]
            .as_array()
            .context("value")?
            .iter()
            .map(account_from_json)
            .collect()
    }

    /// A token account's raw amount; 0 when it doesn't exist.
    pub async fn token_amount(&self, a: &Address) -> Result<u64> {
        Ok(self
            .account(a)
            .await?
            .and_then(|x| mb_venue_check::pumpswap::token_amount(&x.data))
            .unwrap_or(0))
    }

    pub async fn balance(&self, a: &Address) -> Result<u64> {
        self.call(
            "getBalance",
            json!([a.to_string(), {"commitment": "processed"}]),
        )
        .await?["value"]
            .as_u64()
            .context("balance")
    }

    /// The latest blockhash and the last block height it's valid for.
    pub async fn latest_blockhash(&self) -> Result<(Hash, u64)> {
        let r = self
            .call("getLatestBlockhash", json!([{"commitment": "processed"}]))
            .await?;
        let h: Hash = r["value"]["blockhash"]
            .as_str()
            .context("blockhash")?
            .parse()
            .map_err(|_| anyhow!("bad blockhash"))?;
        Ok((h, r["value"]["lastValidBlockHeight"].as_u64().unwrap_or(0)))
    }

    /// Sends a signed transaction; returns the signature the node reports.
    /// Preflight is skipped, so a failing swap lands (and fails) on chain as
    /// it would through a real sender.
    pub async fn send(&self, tx: &Transaction) -> Result<String> {
        let b64 = base64::engine::general_purpose::STANDARD.encode(wire(tx));
        let r = self
            .call(
                "sendTransaction",
                json!([b64, {"encoding": "base64", "skipPreflight": true, "maxRetries": 0}]),
            )
            .await?;
        Ok(r.as_str().context("signature")?.to_string())
    }

    pub async fn status(&self, sig: &str) -> Result<Landing> {
        let r = self
            .call(
                "getSignatureStatuses",
                json!([[sig], {"searchTransactionHistory": true}]),
            )
            .await?;
        let s = &r["value"][0];
        if s.is_null() {
            return Ok(Landing::Unknown);
        }
        Ok(Landing::Landed {
            slot: s["slot"].as_u64().unwrap_or(0),
            err: s.get("err").filter(|e| !e.is_null()).cloned(),
        })
    }

    /// Polls the signature's status until it lands or `timeout` passes.
    pub async fn confirm(&self, sig: &str, timeout: Duration) -> Result<Landing> {
        let start = Instant::now();
        loop {
            let s = self.status(sig).await?;
            if s != Landing::Unknown || start.elapsed() >= timeout {
                return Ok(s);
            }
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
    }

    /// The transaction's log messages (for diagnosing a failure).
    pub async fn logs(&self, sig: &str) -> Result<Vec<String>> {
        let r = self
            .call(
                "getTransaction",
                json!([sig, {"encoding": "json", "commitment": "confirmed",
                              "maxSupportedTransactionVersion": mb_types::MAX_TX_VERSION}]),
            )
            .await?;
        Ok(r["meta"]["logMessages"]
            .as_array()
            .map(|a| {
                a.iter()
                    .filter_map(|l| l.as_str().map(String::from))
                    .collect()
            })
            .unwrap_or_default())
    }

    pub async fn airdrop(&self, to: &Address, lamports: u64) -> Result<()> {
        let sig = self
            .call("requestAirdrop", json!([to.to_string(), lamports]))
            .await?;
        let sig = sig.as_str().context("airdrop signature")?.to_string();
        match self.confirm(&sig, Duration::from_secs(30)).await? {
            Landing::Landed { err: None, .. } => Ok(()),
            other => Err(anyhow!("airdrop did not land: {other:?}")),
        }
    }

    /// Surfpool's `surfnet_setAccount`: replaces an account outright.
    pub async fn set_account(&self, a: &Address, acc: &Account) -> Result<()> {
        self.call(
            "surfnet_setAccount",
            json!([a.to_string(), {
                "lamports": acc.lamports,
                "data": hex(&acc.data),
                "owner": acc.owner.to_string(),
                "executable": acc.executable,
            }]),
        )
        .await?;
        Ok(())
    }
}

fn account_from_json(v: &Value) -> Result<Option<Account>> {
    if v.is_null() {
        return Ok(None);
    }
    Ok(Some(Account {
        lamports: v["lamports"].as_u64().context("lamports")?,
        data: base64::engine::general_purpose::STANDARD
            .decode(v["data"][0].as_str().context("data")?)?,
        owner: v["owner"]
            .as_str()
            .context("owner")?
            .parse()
            .map_err(|_| anyhow!("bad owner"))?,
        executable: v["executable"].as_bool().unwrap_or(false),
        rent_epoch: u64::MAX,
    }))
}

pub fn hex(b: &[u8]) -> String {
    let mut s = String::with_capacity(b.len() * 2);
    for x in b {
        s.push_str(&format!("{x:02x}"));
    }
    s
}

#[cfg(test)]
mod tests {
    use super::*;
    use solana_keypair::Keypair;
    use solana_signer::Signer;

    #[test]
    fn wire_round_trip() {
        let k = Keypair::new_from_array([3; 32]);
        let ix = solana_instruction::Instruction {
            program_id: Address::new_from_array([9; 32]),
            accounts: vec![solana_instruction::AccountMeta::new(k.pubkey(), true)],
            data: vec![1, 2, 3],
        };
        let tx = Transaction::new_signed_with_payer(
            &[ix],
            Some(&k.pubkey()),
            &[&k],
            Hash::new_from_array([5; 32]),
        );
        let b = wire(&tx);
        // One signature: a one-byte count, then the signature.
        assert_eq!(b[0], 1);
        assert_eq!(&b[1..65], tx.signatures[0].as_ref());
        assert_eq!(parse_wire(&b).unwrap(), tx);
    }

    #[test]
    fn blockhash_errors_are_recognised() {
        let e = RpcError {
            code: -32002,
            message: "Transaction simulation failed: Blockhash not found".into(),
            data: Value::Null,
        };
        assert!(e.is_blockhash_not_found());
        assert_eq!(hex(&[0, 255, 16]), "00ff10");
    }
}

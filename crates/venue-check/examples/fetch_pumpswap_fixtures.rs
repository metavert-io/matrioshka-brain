//! Regenerates `fixtures/pumpswap/`: the PumpSwap and Pump Fees program
//! binaries and every account a swap in the fixture pools touches, read
//! from mainnet.
//!
//! ```sh
//! HELIUS_API_KEY=<key> \
//!   cargo run -p mb-venue-check --example fetch_pumpswap_fixtures [POOL...]
//! ```
//!
//! It takes the Helius key from `HELIUS_API_KEY` (or a full URL from
//! `MB_FIXTURE_RPC_URL`) and never prints either. Four RPC calls: one
//! `getMultipleAccounts` for the programs and pools, one for everything the
//! swaps need (pools and vaults again, so they share a slot), and one
//! `getAccountInfo` per program binary. After a refresh, update
//! `fixtures/pumpswap/README.md` and the expected numbers in the tests.

use std::path::PathBuf;

use anyhow::{Context, Result, anyhow, bail};
use base64::Engine as _;
use mb_venue_check::fixtures::{AccountFixture, AccountsFile, ProgramFixture};
use mb_venue_check::pumpswap::{self, PoolState, ix};
use serde_json::{Value, json};
use solana_address::Address;

/// Default pools: the pool from PumpSwap's own docs (an ordinary canonical
/// pool with a coin creator) and the Jellykit pool the brain's other
/// fixtures use (a canonical pool with a creator and boost reserves).
const DEFAULT_POOLS: [&str; 2] = [
    "GseMAnNDvntR5uFePZ51yZBXzNSn7GdFPkfHwfr6d77J",
    "uGJxymSRLaYrFMk2PKM4x9Q2oCFmYt3cKaQDvtcjwBU",
];

struct Rpc {
    url: String,
    http: reqwest::Client,
    calls: u32,
}

impl Rpc {
    async fn call(&mut self, method: &str, params: Value) -> Result<Value> {
        self.calls += 1;
        let body = json!({"jsonrpc": "2.0", "id": 1, "method": method, "params": params});
        // Errors are reported without the URL: it carries the key.
        let resp = self
            .http
            .post(&self.url)
            .json(&body)
            .send()
            .await
            .map_err(|e| anyhow!("{method}: request failed: {}", e.without_url()))?;
        let status = resp.status();
        let v: Value = resp
            .json()
            .await
            .map_err(|e| anyhow!("{method}: bad response ({status}): {}", e.without_url()))?;
        if let Some(err) = v.get("error") {
            bail!("{method}: {err}");
        }
        Ok(v["result"].clone())
    }

    /// Accounts at one slot, in order; `None` for missing accounts.
    async fn accounts(&mut self, keys: &[Address]) -> Result<(u64, Vec<Option<AccountFixture>>)> {
        let keys_s: Vec<String> = keys.iter().map(|k| k.to_string()).collect();
        let r = self
            .call(
                "getMultipleAccounts",
                json!([keys_s, {"encoding": "base64", "commitment": "confirmed"}]),
            )
            .await?;
        let slot = r["context"]["slot"].as_u64().context("slot")?;
        let list = r["value"].as_array().context("value")?;
        let mut out = Vec::new();
        for (k, a) in keys_s.iter().zip(list) {
            out.push(if a.is_null() {
                None
            } else {
                Some(account_from_json(k, a)?)
            });
        }
        Ok((slot, out))
    }
}

fn account_from_json(address: &str, a: &Value) -> Result<AccountFixture> {
    Ok(AccountFixture {
        address: address.to_string(),
        lamports: a["lamports"].as_u64().context("lamports")?,
        owner: a["owner"].as_str().context("owner")?.to_string(),
        executable: a["executable"].as_bool().unwrap_or(false),
        data: a["data"][0].as_str().context("data")?.to_string(),
    })
}

fn decode(a: &AccountFixture) -> Result<Vec<u8>> {
    Ok(base64::engine::general_purpose::STANDARD.decode(&a.data)?)
}

#[tokio::main]
async fn main() -> Result<()> {
    if std::env::args().nth(1).as_deref() == Some("--retrim") {
        return retrim();
    }
    let url = match (
        std::env::var("MB_FIXTURE_RPC_URL"),
        std::env::var("HELIUS_API_KEY"),
    ) {
        (Ok(u), _) => u,
        (_, Ok(k)) => format!("https://mainnet.helius-rpc.com/?api-key={k}"),
        _ => bail!("set HELIUS_API_KEY (in the environment) or MB_FIXTURE_RPC_URL"),
    };
    let pools: Vec<Address> = {
        let args: Vec<String> = std::env::args().skip(1).collect();
        let list: Vec<&str> = if args.is_empty() {
            DEFAULT_POOLS.to_vec()
        } else {
            args.iter().map(String::as_str).collect()
        };
        list.iter()
            .map(|s| s.parse().map_err(|_| anyhow!("bad pool address {s}")))
            .collect::<Result<_>>()?
    };
    let mut rpc = Rpc {
        url,
        http: reqwest::Client::new(),
        calls: 0,
    };

    // 1. Programs, global config and pools: what to fetch next.
    let mut first = vec![ix::PROGRAM_ID, ix::FEE_PROGRAM_ID, ix::global_config()];
    first.extend(&pools);
    let (_, got) = rpc.accounts(&first).await?;
    let got: Vec<AccountFixture> = got
        .into_iter()
        .zip(&first)
        .map(|(a, k)| a.ok_or_else(|| anyhow!("{k} not found")))
        .collect::<Result<_>>()?;
    let programdata: Vec<Address> = got[..2]
        .iter()
        .map(|a| {
            let d = decode(a)?;
            Ok(Address::new_from_array(d[4..36].try_into()?))
        })
        .collect::<Result<_>>()?;
    let global = pumpswap::GlobalConfig::decode(&decode(&got[2])?).context("global config")?;
    let protocol_recipient = global.protocol_fee_recipients[0];
    let buyback_recipient = global.buyback_fee_recipients[0];

    // 2. Everything the swaps touch, pools and vaults at one slot.
    let mut keys = vec![
        ix::global_config(),
        ix::fee_config(),
        ix::global_volume_accumulator(),
        ix::NATIVE_MINT,
        protocol_recipient,
        buyback_recipient,
    ];
    for (i, pool) in pools.iter().enumerate() {
        let p = PoolState::decode(&decode(&got[3 + i])?).context("pool")?;
        if p.is_mayhem_mode || p.is_cashback_coin {
            bail!("{pool}: mayhem and cashback pools are not supported by the harness");
        }
        let quote_tp = ix::TOKEN_PROGRAM_ID; // wSOL and USDC are SPL Token mints
        keys.extend([
            *pool,
            p.base_mint,
            p.quote_mint,
            p.pool_base_token_account,
            p.pool_quote_token_account,
            ix::ata(&protocol_recipient, &quote_tp, &p.quote_mint),
            ix::ata(&buyback_recipient, &quote_tp, &p.quote_mint),
            ix::pool_v2(&p.base_mint),
        ]);
        if p.coin_creator != Address::default() {
            let auth = ix::coin_creator_vault_authority(&p.coin_creator);
            keys.extend([auth, ix::ata(&auth, &quote_tp, &p.quote_mint)]);
        }
    }
    keys.sort();
    keys.dedup();
    let (slot, got2) = rpc.accounts(&keys).await?;
    let mut accounts = Vec::new();
    let mut missing = Vec::new();
    for (k, a) in keys.iter().zip(got2) {
        match a {
            Some(a) => accounts.push(a),
            None => missing.push(k.to_string()),
        }
    }

    // 3. The program binaries: ProgramData less its 45-byte header.
    let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("fixtures/pumpswap");
    std::fs::create_dir_all(&dir)?;
    let mut programs = Vec::new();
    for (program, (pd, file)) in [ix::PROGRAM_ID, ix::FEE_PROGRAM_ID]
        .iter()
        .zip(programdata.iter().zip(["pump_amm.so", "pump_fees.so"]))
    {
        let r = rpc
            .call(
                "getAccountInfo",
                json!([pd.to_string(), {"encoding": "base64", "commitment": "confirmed"}]),
            )
            .await?;
        let a = account_from_json(&pd.to_string(), &r["value"])?;
        let d = decode(&a)?;
        if d.get(..4) != Some(&[3, 0, 0, 0]) || d.len() < 45 {
            bail!("{pd}: not a ProgramData account");
        }
        let deployed_slot = u64::from_le_bytes(d[4..12].try_into()?);
        // The account is allocated larger than the binary; drop the padding.
        let elf = &d[45..];
        let elf = &elf[..elf_len(elf)?];
        std::fs::write(dir.join(file), elf)?;
        programs.push(ProgramFixture {
            program: program.to_string(),
            programdata: pd.to_string(),
            deployed_slot,
            file: file.to_string(),
            blake3: blake3_hex(elf),
            read_at_slot: r["context"]["slot"].as_u64().unwrap_or(0),
        });
    }

    let fetched_unix = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)?
        .as_secs() as i64;
    let file = AccountsFile {
        slot,
        fetched_unix,
        method: "getMultipleAccounts (base64, commitment confirmed), Helius mainnet".into(),
        pools: pools.iter().map(|p| p.to_string()).collect(),
        protocol_fee_recipient: protocol_recipient.to_string(),
        buyback_fee_recipient: buyback_recipient.to_string(),
        missing,
        programs,
        accounts,
    };
    std::fs::write(
        dir.join("accounts.json"),
        serde_json::to_string_pretty(&file)? + "\n",
    )?;
    eprintln!(
        "wrote {} accounts at slot {slot}, {} programs; {} RPC calls",
        file.accounts.len(),
        file.programs.len(),
        rpc.calls
    );
    Ok(())
}

fn blake3_hex(b: &[u8]) -> String {
    mb_venue_check::fixtures::blake3_hex(b)
}

fn elf_len(elf: &[u8]) -> Result<usize> {
    mb_venue_check::fixtures::elf_len(elf).context("not an ELF binary")
}

/// `--retrim`: no network; trims the committed binaries to their ELF length
/// and records their hashes again.
fn retrim() -> Result<()> {
    let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("fixtures/pumpswap");
    let mut file = AccountsFile::load(&dir)?;
    for p in &mut file.programs {
        let b = std::fs::read(dir.join(&p.file))?;
        let b = &b[..elf_len(&b)?];
        std::fs::write(dir.join(&p.file), b)?;
        p.blake3 = blake3_hex(b);
    }
    std::fs::write(
        dir.join("accounts.json"),
        serde_json::to_string_pretty(&file)? + "\n",
    )?;
    Ok(())
}

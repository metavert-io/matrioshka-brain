//! Fetches the Swig program binary from mainnet into `fixtures/swig/`.
//!
//! ```sh
//! HELIUS_API_KEY=<key> \
//!   cargo run -p mb-swig --example fetch_swig_program
//! ```
//!
//! It takes the Helius key from `HELIUS_API_KEY` (or a full URL from
//! `MB_FIXTURE_RPC_URL`) and never prints either. Two RPC calls: the
//! program account (for its ProgramData address), then the ProgramData
//! account. The binary is the ProgramData less its 45-byte header, trimmed
//! to the ELF image. Its SHA-256 with trailing zero bytes removed is the
//! "executable hash" `solana-verify` and OtterSec publish; the fetch
//! records it and says whether it matches the hash of the verified build
//! of Swig's source (`EXPECTED_EXECUTABLE_HASH`).

use std::path::PathBuf;

use anyhow::{Context, Result, anyhow, bail};
use base64::Engine as _;
use serde_json::{Value, json};
use sha2::{Digest, Sha256};

/// Swig's release `upgrade-11-c64127837995` (2026-11-05): source
/// c64127837995818ef5d1e161bbc367391a1b5765, verified by OtterSec.
const EXPECTED_EXECUTABLE_HASH: &str =
    "067f0e9f206869a4df8a3bb8fd9a81cc6d32c33b1741acca657230d5439dd27f";

async fn call(http: &reqwest::Client, url: &str, method: &str, params: Value) -> Result<Value> {
    let body = json!({"jsonrpc": "2.0", "id": 1, "method": method, "params": params});
    // Errors are reported without the URL: it carries the key.
    let resp = http
        .post(url)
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

fn account_data(r: &Value) -> Result<Vec<u8>> {
    let s = r["value"]["data"][0].as_str().context("account data")?;
    Ok(base64::engine::general_purpose::STANDARD.decode(s)?)
}

#[tokio::main]
async fn main() -> Result<()> {
    let url = match (
        std::env::var("MB_FIXTURE_RPC_URL"),
        std::env::var("HELIUS_API_KEY"),
    ) {
        (Ok(u), _) => u,
        (_, Ok(k)) => format!("https://mainnet.helius-rpc.com/?api-key={k}"),
        _ => bail!("set HELIUS_API_KEY (in the environment) or MB_FIXTURE_RPC_URL"),
    };
    let http = reqwest::Client::new();
    let program = mb_swig::PROGRAM_ID.to_string();
    let cfg = json!({"encoding": "base64", "commitment": "confirmed"});

    let r = call(&http, &url, "getAccountInfo", json!([program, cfg])).await?;
    let d = account_data(&r)?;
    if d.get(..4) != Some(&[2, 0, 0, 0]) || d.len() < 36 {
        bail!("{program}: not an upgradeable program account");
    }
    let programdata = solana_address::Address::new_from_array(d[4..36].try_into()?).to_string();

    let r = call(&http, &url, "getAccountInfo", json!([programdata, cfg])).await?;
    let read_at_slot = r["context"]["slot"].as_u64().unwrap_or(0);
    let d = account_data(&r)?;
    if d.get(..4) != Some(&[3, 0, 0, 0]) || d.len() < 45 {
        bail!("{programdata}: not a ProgramData account");
    }
    let deployed_slot = u64::from_le_bytes(d[4..12].try_into()?);
    let body = &d[45..];
    let zero_trimmed = &body[..body.iter().rposition(|&b| b != 0).map_or(0, |i| i + 1)];
    let executable_hash = hex(&Sha256::digest(zero_trimmed));
    let elf = &body[..mb_venue_check::fixtures::elf_len(body).context("not an ELF binary")?];

    let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("fixtures/swig");
    std::fs::create_dir_all(&dir)?;
    std::fs::write(dir.join("swig.so"), elf)?;
    let fetched_unix = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)?
        .as_secs();
    let record = json!({
        "program": program,
        "programdata": programdata,
        "deployed_slot": deployed_slot,
        "read_at_slot": read_at_slot,
        "fetched_unix": fetched_unix,
        "method": "getAccountInfo (base64, commitment confirmed), Helius mainnet",
        "file": "swig.so",
        "blake3": blake3::hash(elf).to_hex().to_string(),
        "executable_hash": executable_hash,
        "expected_executable_hash": EXPECTED_EXECUTABLE_HASH,
        "source": "anagrambuild/swig-wallet c64127837995818ef5d1e161bbc367391a1b5765 (release upgrade-11-c64127837995)",
    });
    std::fs::write(
        dir.join("program.json"),
        serde_json::to_string_pretty(&record)? + "\n",
    )?;
    eprintln!(
        "wrote swig.so ({} bytes), deployed at slot {deployed_slot}, read at {read_at_slot}; executable hash {} the verified build; 2 RPC calls",
        elf.len(),
        if executable_hash == EXPECTED_EXECUTABLE_HASH {
            "matches"
        } else {
            "DOES NOT match"
        }
    );
    Ok(())
}

fn hex(b: &[u8]) -> String {
    b.iter().map(|x| format!("{x:02x}")).collect()
}

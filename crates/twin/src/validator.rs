//! The local chain: Surfpool, on localhost only, with mainnet's PumpSwap
//! state. Two sources:
//!
//! - [`Source::Fixtures`] (the default): offline, preloaded from
//!   `crates/venue-check/fixtures/pumpswap` (the programs and every account a
//!   swap in the fixture pools touches, copied from mainnet with provenance).
//!   No network, no key, the same state every run.
//! - [`Source::Fork`]: Surfpool forks mainnet through an RPC URL and pulls
//!   accounts on demand. The URL goes to Surfpool in its environment
//!   (`SURFPOOL_DATASOURCE_RPC_URL`), never on its command line or in output;
//!   put the [`crate::proxy`] in front of it to count the calls it makes.
//!
//! The process is killed when the [`Validator`] is dropped.

use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::time::{Duration, Instant};

use anyhow::{Context, Result, anyhow, bail};
use base64::Engine as _;
use mb_venue_check::fixtures::{self, AccountsFile};
use serde_json::{Map, Value, json};
use solana_address::Address;
use tokio::process::{Child, Command};

use crate::rpc::Rpc;

pub const UPGRADEABLE_LOADER: &str = "BPFLoaderUpgradeab1e11111111111111111111111";

#[derive(Clone)]
pub enum Source {
    Fixtures,
    /// Fork from this RPC URL (may carry a key; never printed).
    Fork {
        url: String,
    },
}

impl std::fmt::Debug for Source {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Source::Fixtures => f.write_str("Fixtures"),
            Source::Fork { .. } => f.write_str("Fork { .. }"),
        }
    }
}

pub struct Validator {
    child: Child,
    pub rpc_url: String,
    pub ws_url: String,
    pub rpc: Rpc,
    dir: tempfile::TempDir,
}

/// The Surfpool binary: `MB_TWIN_SURFPOOL`, else `surfpool` on `PATH`,
/// else `~/.local/bin/surfpool`.
pub fn surfpool_bin() -> Option<PathBuf> {
    if let Ok(p) = std::env::var("MB_TWIN_SURFPOOL") {
        return Some(PathBuf::from(p));
    }
    if let Some(path) = std::env::var_os("PATH") {
        for d in std::env::split_paths(&path) {
            let p = d.join("surfpool");
            if p.is_file() {
                return Some(p);
            }
        }
    }
    let p = PathBuf::from(std::env::var_os("HOME")?).join(".local/bin/surfpool");
    p.is_file().then_some(p)
}

/// A free localhost port (bound and released; good enough for tests).
pub fn free_port() -> Result<u16> {
    Ok(std::net::TcpListener::bind("127.0.0.1:0")?
        .local_addr()?
        .port())
}

/// The ProgramData address of an upgradeable program.
pub fn programdata_address(program: &Address) -> Address {
    Address::find_program_address(&[program.as_ref()], &UPGRADEABLE_LOADER.parse().unwrap()).0
}

/// The two accounts of an upgradeable program holding `elf`, deployed at
/// `slot` with no upgrade authority: the program account (tag 2 and its
/// ProgramData address) and the ProgramData account (tag 3, the slot, an
/// absent authority, padding to the 45-byte header, then the ELF).
pub fn upgradeable_program_accounts(
    program: &Address,
    elf: &[u8],
    slot: u64,
) -> [(Address, Vec<u8>); 2] {
    let pd = programdata_address(program);
    let mut p = 2u32.to_le_bytes().to_vec();
    p.extend_from_slice(pd.as_ref());
    let mut d = 3u32.to_le_bytes().to_vec();
    d.extend(slot.to_le_bytes());
    d.resize(45, 0);
    d.extend_from_slice(elf);
    [(*program, p), (pd, d)]
}

/// The snapshot Surfpool preloads in fixtures mode (`--snapshot`, the
/// format of `surfnet_exportSnapshot`): the fixture programs and accounts.
pub fn fixture_snapshot(dir: &Path) -> Result<Value> {
    let file = AccountsFile::load(dir)?;
    let mut m = Map::new();
    let b64 = |d: &[u8]| base64::engine::general_purpose::STANDARD.encode(d);
    for p in &file.programs {
        let elf = file.program_bytes(dir, &p.program)?;
        let addr: Address = p.program.parse().map_err(|_| anyhow!("bad program"))?;
        let [(pa, pdata), (da, ddata)] = upgradeable_program_accounts(&addr, &elf, p.deployed_slot);
        anyhow::ensure!(
            da.to_string() == p.programdata,
            "{}: ProgramData address differs from the fixture's",
            p.program
        );
        m.insert(
            pa.to_string(),
            json!({"lamports": 1_141_440u64, "owner": UPGRADEABLE_LOADER, "executable": true,
                   "rentEpoch": 0, "data": b64(&pdata)}),
        );
        m.insert(
            da.to_string(),
            json!({"lamports": 10_000_000_000u64, "owner": UPGRADEABLE_LOADER, "executable": false,
                   "rentEpoch": 0, "data": b64(&ddata)}),
        );
    }
    for a in &file.accounts {
        m.insert(
            a.address.clone(),
            json!({"lamports": a.lamports, "owner": a.owner, "executable": a.executable,
                   "rentEpoch": 0, "data": a.data}),
        );
    }
    Ok(Value::Object(m))
}

impl Validator {
    /// Starts Surfpool on free localhost ports and waits until it answers.
    pub async fn start(source: Source) -> Result<Self> {
        let bin = surfpool_bin().context(
            "surfpool not found: install Surfpool 1.9 or later (github.com/txtx/surfpool releases) on PATH or in ~/.local/bin, or set MB_TWIN_SURFPOOL",
        )?;
        let dir = tempfile::tempdir()?;
        let (port, ws) = (free_port()?, free_port()?);
        let log = std::fs::File::create(dir.path().join("surfpool.log"))?;
        let mut cmd = Command::new(bin);
        cmd.current_dir(dir.path())
            .args(["start", "--no-tui", "--no-studio", "--no-deploy", "--yes"])
            .args(["--host", "127.0.0.1"])
            .args(["--port", &port.to_string(), "--ws-port", &ws.to_string()])
            .args(["--tpu-quic-port", "0", "--airdrop-amount", "0"])
            .args(["--studio-port", &free_port()?.to_string()])
            .arg("--log-path")
            .arg(dir.path().join("logs"))
            .env_remove("SURFPOOL_DATASOURCE_RPC_URL")
            .stdin(Stdio::null())
            .stdout(Stdio::from(log.try_clone()?))
            .stderr(Stdio::from(log))
            .kill_on_drop(true);
        match &source {
            Source::Fixtures => {
                let snap = dir.path().join("snapshot.json");
                std::fs::write(
                    &snap,
                    serde_json::to_vec(&fixture_snapshot(&fixtures::dir())?)?,
                )?;
                cmd.arg("--offline")
                    .arg("--snapshot")
                    .arg(&snap)
                    .arg("--strict-snapshot");
            }
            Source::Fork { url } => {
                cmd.env("SURFPOOL_DATASOURCE_RPC_URL", url);
            }
        }
        let child = cmd.spawn().context("starting surfpool")?;
        let rpc_url = format!("http://127.0.0.1:{port}");
        let mut v = Self {
            child,
            rpc: Rpc::new(&rpc_url),
            rpc_url,
            ws_url: format!("ws://127.0.0.1:{ws}"),
            dir,
        };
        v.wait_ready(Duration::from_secs(60)).await?;
        Ok(v)
    }

    async fn wait_ready(&mut self, timeout: Duration) -> Result<()> {
        let start = Instant::now();
        loop {
            if let Some(st) = self.child.try_wait()? {
                bail!("surfpool exited ({st}):\n{}", self.log_tail(40));
            }
            if self.rpc.slot().await.is_ok() {
                return Ok(());
            }
            if start.elapsed() > timeout {
                bail!(
                    "surfpool not ready after {timeout:?}:\n{}",
                    self.log_tail(40)
                );
            }
            tokio::time::sleep(Duration::from_millis(200)).await;
        }
    }

    /// The end of Surfpool's own output (for diagnosing a failed start).
    pub fn log_tail(&self, lines: usize) -> String {
        let s = std::fs::read_to_string(self.dir.path().join("surfpool.log")).unwrap_or_default();
        let v: Vec<&str> = s.lines().collect();
        v[v.len().saturating_sub(lines)..].join("\n")
    }

    pub fn dir(&self) -> &Path {
        self.dir.path()
    }

    pub async fn stop(mut self) {
        let _ = self.child.kill().await;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The fixture snapshot lays the programs out as the upgradeable loader
    /// does, at the ProgramData addresses mainnet uses.
    #[test]
    fn fixture_snapshot_has_programs_and_accounts() {
        let dir = fixtures::dir();
        let file = AccountsFile::load(&dir).unwrap();
        let s = fixture_snapshot(&dir).unwrap();
        let m = s.as_object().unwrap();
        assert_eq!(m.len(), file.accounts.len() + 2 * file.programs.len());
        for p in &file.programs {
            let prog = &m[&p.program];
            assert_eq!(prog["executable"], true);
            let d = base64::engine::general_purpose::STANDARD
                .decode(prog["data"].as_str().unwrap())
                .unwrap();
            assert_eq!(d.len(), 36);
            assert_eq!(d[..4], 2u32.to_le_bytes());
            let pd: Address = p.programdata.parse().unwrap();
            assert_eq!(&d[4..], pd.as_ref());
            let pdd = base64::engine::general_purpose::STANDARD
                .decode(m[&p.programdata]["data"].as_str().unwrap())
                .unwrap();
            assert_eq!(&pdd[45..49], b"\x7fELF");
            assert_eq!(pdd[4..12], p.deployed_slot.to_le_bytes());
        }
    }
}

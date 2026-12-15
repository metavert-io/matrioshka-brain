//! Mainnet accounts and program binaries committed under `fixtures/`, and
//! the format `examples/fetch_pumpswap_fixtures.rs` writes them in.

use std::path::{Path, PathBuf};

use anyhow::{Context, Result};
use base64::Engine as _;
use serde::{Deserialize, Serialize};
use solana_account::Account;
use solana_address::Address;

/// One account as `getMultipleAccounts` returned it.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct AccountFixture {
    pub address: String,
    pub lamports: u64,
    pub owner: String,
    pub executable: bool,
    /// Account data, base64.
    pub data: String,
}

impl AccountFixture {
    pub fn address(&self) -> Result<Address> {
        self.address
            .parse()
            .map_err(|_| anyhow::anyhow!("bad address {}", self.address))
    }

    pub fn to_account(&self) -> Result<Account> {
        Ok(Account {
            lamports: self.lamports,
            data: base64::engine::general_purpose::STANDARD.decode(&self.data)?,
            owner: self
                .owner
                .parse()
                .map_err(|_| anyhow::anyhow!("bad owner {}", self.owner))?,
            executable: self.executable,
            rent_epoch: u64::MAX,
        })
    }
}

/// A program binary: its ProgramData account less the 45-byte header.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct ProgramFixture {
    pub program: String,
    pub programdata: String,
    /// The slot the binary was deployed at (from the ProgramData header).
    pub deployed_slot: u64,
    /// File name under the fixture directory.
    pub file: String,
    pub blake3: String,
    pub read_at_slot: u64,
}

/// `fixtures/pumpswap/accounts.json`.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct AccountsFile {
    /// The slot every account was read at.
    pub slot: u64,
    /// When they were read (Unix seconds); the harness's clock.
    pub fetched_unix: i64,
    pub method: String,
    pub pools: Vec<String>,
    pub protocol_fee_recipient: String,
    pub buyback_fee_recipient: String,
    /// Accounts asked for that don't exist on mainnet (PDAs the program may
    /// create, or only check the address of).
    pub missing: Vec<String>,
    pub programs: Vec<ProgramFixture>,
    pub accounts: Vec<AccountFixture>,
}

pub fn dir() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("fixtures/pumpswap")
}

impl AccountsFile {
    pub fn load(dir: &Path) -> Result<Self> {
        let p = dir.join("accounts.json");
        let s = std::fs::read_to_string(&p).with_context(|| p.display().to_string())?;
        Ok(serde_json::from_str(&s)?)
    }

    /// A program's binary, checked against its recorded hash.
    pub fn program_bytes(&self, dir: &Path, program: &str) -> Result<Vec<u8>> {
        let f = self
            .programs
            .iter()
            .find(|p| p.program == program)
            .with_context(|| format!("no fixture for program {program}"))?;
        let b = std::fs::read(dir.join(&f.file))?;
        anyhow::ensure!(blake3_hex(&b) == f.blake3, "{}: hash mismatch", f.file);
        Ok(b)
    }
}

pub fn blake3_hex(b: &[u8]) -> String {
    blake3::hash(b).to_hex().to_string()
}

/// The length of a 64-bit little-endian ELF image: the end of its section
/// header table or of its furthest section, whichever is later. ProgramData
/// accounts are allocated larger than the binary they hold.
pub fn elf_len(b: &[u8]) -> Option<usize> {
    if b.get(..4)? != b"\x7fELF" {
        return None;
    }
    let u16_at = |o: usize| Some(u16::from_le_bytes(b.get(o..o + 2)?.try_into().ok()?) as usize);
    let u64_at = |o: usize| Some(u64::from_le_bytes(b.get(o..o + 8)?.try_into().ok()?) as usize);
    let shoff = u64_at(0x28)?;
    let (shentsize, shnum) = (u16_at(0x3a)?, u16_at(0x3c)?);
    let mut end = shoff + shentsize * shnum;
    const SHT_NOBITS: u32 = 8;
    for i in 0..shnum {
        let o = shoff + i * shentsize;
        if u32::from_le_bytes(b.get(o + 4..o + 8)?.try_into().ok()?) != SHT_NOBITS {
            end = end.max(u64_at(o + 0x18)? + u64_at(o + 0x20)?);
        }
    }
    (end <= b.len()).then_some(end)
}

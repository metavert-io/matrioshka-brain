//! The executor's state file: one JSON line per signed transaction
//! (intent, position, token, side, signature, the blockhash's last valid
//! height), appended and fsynced after signing and before sending. A
//! restart reads it to resolve what was in flight: a live intent with no
//! line was never signed, so never sent. Unreadable lines (a torn tail) are
//! skipped.

use std::collections::{BTreeSet, HashMap};
use std::fs::{File, OpenOptions};
use std::io::{BufRead, BufReader, Write};
use std::path::{Path, PathBuf};

use anyhow::{Context, Result};
use mb_contracts::exec::Side;
use mb_types::{Pubkey, Ts};
use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SigRecord {
    pub intent: u64,
    pub position: u64,
    pub asset: Pubkey,
    pub side: Side,
    pub signature: String,
    pub last_valid_block_height: u64,
    pub at: Ts,
}

pub struct StateFile {
    path: PathBuf,
    file: File,
    by_intent: HashMap<u64, SigRecord>,
    assets: BTreeSet<Pubkey>,
}

impl StateFile {
    pub fn open(path: &Path) -> Result<Self> {
        if let Some(d) = path.parent().filter(|d| !d.as_os_str().is_empty()) {
            std::fs::create_dir_all(d)?;
        }
        let mut by_intent = HashMap::new();
        let mut assets = BTreeSet::new();
        if path.exists() {
            let f = File::open(path).with_context(|| format!("reading {}", path.display()))?;
            for line in BufReader::new(f).lines().map_while(|l| l.ok()) {
                if let Ok(r) = serde_json::from_str::<SigRecord>(&line) {
                    assets.insert(r.asset);
                    by_intent.insert(r.intent, r);
                }
            }
        }
        let mut file = OpenOptions::new()
            .create(true)
            .append(true)
            .open(path)
            .with_context(|| format!("opening {}", path.display()))?;
        // A torn last line ends here, so the next record starts on its own.
        let len = file.metadata()?.len();
        if len > 0 {
            use std::io::{Read, Seek, SeekFrom};
            let mut r = File::open(path)?;
            r.seek(SeekFrom::Start(len - 1))?;
            let mut last = [0u8; 1];
            r.read_exact(&mut last)?;
            if last[0] != b'\n' {
                file.write_all(b"\n")?;
                file.sync_data()?;
            }
        }
        Ok(Self {
            path: path.to_path_buf(),
            file,
            by_intent,
            assets,
        })
    }

    pub fn path(&self) -> &Path {
        &self.path
    }

    /// Appends `r` and waits until it is on disk.
    pub fn append(&mut self, r: SigRecord) -> Result<()> {
        let mut line = serde_json::to_string(&r)?;
        line.push('\n');
        self.file.write_all(line.as_bytes())?;
        self.file.sync_data()?;
        self.assets.insert(r.asset);
        self.by_intent.insert(r.intent, r);
        Ok(())
    }

    pub fn get(&self, intent: u64) -> Option<&SigRecord> {
        self.by_intent.get(&intent)
    }

    /// Every token a live transaction has traded.
    pub fn assets(&self) -> &BTreeSet<Pubkey> {
        &self.assets
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rec(intent: u64) -> SigRecord {
        SigRecord {
            intent,
            position: 3,
            asset: Pubkey([7; 32]),
            side: Side::Buy,
            signature: "sig".into(),
            last_valid_block_height: 99,
            at: 1,
        }
    }

    #[test]
    fn records_survive_a_restart_and_a_torn_tail() {
        let d = tempfile::tempdir().unwrap();
        let p = d.path().join("s").join("live.jsonl");
        let mut s = StateFile::open(&p).unwrap();
        s.append(rec(1)).unwrap();
        s.append(rec(2)).unwrap();
        drop(s);
        // A crash mid-write.
        let mut f = OpenOptions::new().append(true).open(&p).unwrap();
        f.write_all(b"{\"intent\":3,\"posi").unwrap();
        let mut s = StateFile::open(&p).unwrap();
        assert_eq!(s.get(1), Some(&rec(1)));
        assert_eq!(s.get(2), Some(&rec(2)));
        assert_eq!(s.get(3), None);
        assert_eq!(s.assets().len(), 1);
        // The next record after the torn one reads back.
        s.append(rec(4)).unwrap();
        drop(s);
        let s = StateFile::open(&p).unwrap();
        assert_eq!(s.get(4), Some(&rec(4)));
        assert_eq!(s.get(3), None);
    }
}

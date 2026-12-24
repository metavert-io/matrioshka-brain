//! `mb-signer`: the brain's session key in a process of its own, and the
//! anchor key (Phase 8) beside it.
//!
//! It serves a Unix socket (mode 0600) speaking JSON lines, one request per
//! line, one response per line:
//!
//! | Request | Response |
//! |---|---|
//! | `{"op":"pubkey"}` | `{"ok":true,"pubkey":"<base58>"}` |
//! | `{"op":"mandate"}` | `{"ok":true,"mandate":{…mb-mandate/1…},"left":{"lamports":…,"quote":{"<mint>":…},"exit_lamports":…}}` |
//! | `{"op":"sign","tx":"<base64>","purpose":"…"}` | `{"ok":true,"tx":"<base64 signed>","signature":"<base58>"}` or `{"ok":false,"refused":"<reason>"}` |
//! | `{"op":"reload"}` | `{"ok":true,"mandate":{…}}` or `{"ok":false,"error":"…"}` (the old mandate stays) |
//! | `{"op":"anchor_pubkey"}` | `{"ok":true,"pubkey":"<base58>","left":{"tx":n,"lamports":n}}` |
//! | `{"op":"sign_anchor","tx":"<base64>","purpose":"…"}` | `{"ok":true,"tx":"<base64 signed>","signature":"<base58>"}` or `{"ok":false,"refused":"<reason>"}` |
//!
//! Without an anchor key both anchor ops answer
//! `{"ok":false,"error":"no anchor key"}`.
//!
//! `tx` is the bincode wire form of an unsigned transaction (legacy or v0;
//! v0 without address lookup tables), base64; the signed one comes back in
//! the same form with the session key's signature in place. A request the
//! signer can't parse gets `{"ok":false,"error":"…"}`.
//!
//! `reload` reads the mandate file the signer was started with again (the
//! brain rewrites it from the chain after the owner creates, changes or
//! revokes the Swig role). The new mandate must validate and be granted to
//! this signer's key, or the old one stays. Outflows already signed in the
//! local window still count against the new limits.
//!
//! Before signing it runs [`policy::check`] against the mandate and what is
//! left of the local window (rebuilt from the journal at start).
//! `left.exit_lamports` is what an exit may still spend on its tips and
//! priority fee: what is left plus what is left of the exit reserve
//! ([`policy::exit_reserve`]; omitted when 0).
//!
//! ## The anchor key
//! An optional second key that signs only anchors: one Memo transaction per
//! batch of records, `mb-anchor/1 <root> <batch> <count>`, paid by itself
//! ([`policy::check_anchor`], separate from the mandate). It comes from
//! `MB_ANCHOR_KEY` or the login Keychain (`secret-cli` /
//! `matrioshka/MB_ANCHOR_KEY`) and is never generated on start. `sign`
//! never uses it and `sign_anchor` never uses the session key: each checks
//! that its own key pays, and the session key's mandate doesn't allow the
//! Memo program. Its daily caps (transactions and fee lamports over a
//! rolling 24 hours) are rebuilt from the journal at start, from the
//! entries marked `"account":"anchor"`.
//!
//! Every request and verdict is appended to the journal (JSON lines; the
//! message digest, the verdict, the outflow and programs, the signature;
//! never key material). Anchor ops carry `"account":"anchor"`, and a signed
//! anchor's `outflow.lamports` is its fee.
//!
//! ## Anchor-only
//! [`Signer::anchor_only`] holds the anchor key and no session key at all:
//! a site that only seals its records (the community edition) runs without
//! any key that could trade. `anchor_pubkey` and `sign_anchor` work as
//! above; `pubkey`, `mandate`, `sign` and `reload` answer
//! `{"ok":false,"error":"anchor-only: …"}` (`sign` as `refused`), and no
//! mandate is read.

pub mod key;
pub mod policy;
pub mod server;

use std::fs::{File, OpenOptions};
use std::io::{BufRead, BufReader, Write};
use std::path::{Path, PathBuf};
use std::sync::{Mutex, RwLock};

use anyhow::{Context, Result};
use base64::Engine as _;
use mb_swig::mandate::Mandate;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use solana_signature::Signature;
use solana_transaction::versioned::VersionedTransaction;

use key::SessionKey;
use policy::{AnchorLeft, AnchorLimits, Outflow};

/// The journal's `account` for anchor ops.
pub const ANCHOR_ACCOUNT: &str = "anchor";

/// What an anchor-only signer answers the session key's ops.
pub const ANCHOR_ONLY: &str =
    "anchor-only: this signer holds no session key, so it signs nothing but anchors";

const B64: base64::engine::GeneralPurpose = base64::engine::general_purpose::STANDARD;

/// One journal line.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct Entry {
    pub ts_ms: u64,
    pub op: String,
    /// `anchor` for the anchor key's ops; absent for the session key's.
    #[serde(skip_serializing_if = "Option::is_none", default)]
    pub account: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none", default)]
    pub purpose: Option<String>,
    /// BLAKE3 of the message bytes that were (or would have been) signed.
    #[serde(skip_serializing_if = "Option::is_none", default)]
    pub message: Option<String>,
    /// `signed`, `refused`, `error` or `ok` (for reads).
    pub verdict: String,
    #[serde(skip_serializing_if = "Option::is_none", default)]
    pub reason: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none", default)]
    pub signature: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none", default)]
    pub outflow: Option<OutflowRecord>,
    #[serde(skip_serializing_if = "Vec::is_empty", default)]
    pub programs: Vec<String>,
}

/// [`Outflow`] as journaled.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq, Default)]
pub struct OutflowRecord {
    pub lamports: u64,
    pub quote: std::collections::BTreeMap<String, u64>,
}

impl From<&Outflow> for OutflowRecord {
    fn from(o: &Outflow) -> Self {
        Self {
            lamports: o.lamports,
            quote: o.quote.clone(),
        }
    }
}

pub struct Journal {
    path: PathBuf,
    file: Mutex<File>,
}

impl Journal {
    pub fn open(path: &Path) -> Result<Self> {
        if let Some(dir) = path.parent() {
            std::fs::create_dir_all(dir)?;
        }
        let file = OpenOptions::new()
            .create(true)
            .append(true)
            .open(path)
            .with_context(|| format!("opening the journal {}", path.display()))?;
        Ok(Self {
            path: path.to_path_buf(),
            file: Mutex::new(file),
        })
    }

    pub fn append(&self, e: &Entry) -> Result<()> {
        let mut line = serde_json::to_string(e)?;
        line.push('\n');
        let mut f = self.file.lock().unwrap();
        f.write_all(line.as_bytes())?;
        f.sync_data()?;
        Ok(())
    }

    /// Every entry so far; unreadable lines (a torn tail) are skipped.
    pub fn entries(&self) -> Result<Vec<Entry>> {
        let f = File::open(&self.path)?;
        Ok(BufReader::new(f)
            .lines()
            .map_while(|l| l.ok())
            .filter_map(|l| serde_json::from_str(&l).ok())
            .collect())
    }
}

/// A mandate the signer may run under: valid, and granted to `key` (or to
/// no key yet).
fn check_mandate(m: &Mandate, key: &SessionKey) -> Result<()> {
    m.validate()?;
    if let Some(k) = m.session_key
        && k != key.pubkey()
    {
        anyhow::bail!(
            "the mandate was granted to {k}, but this signer holds {}",
            key.pubkey()
        );
    }
    Ok(())
}

fn now_ms() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0)
}

/// The anchor key, its limits and what it signed in the window.
struct Anchor {
    key: SessionKey,
    limits: AnchorLimits,
    /// Signed anchors in time order: (ms, fee lamports).
    ledger: Mutex<Vec<(u64, u64)>>,
}

pub struct Signer {
    /// The session key; `None` for an anchor-only signer.
    key: Option<SessionKey>,
    anchor: Option<Anchor>,
    mandate: RwLock<Mandate>,
    /// Where `reload` reads the mandate from; None: `reload` is refused.
    mandate_file: Option<PathBuf>,
    journal: Journal,
    /// Signed outflows in time order: (ms, outflow).
    ledger: Mutex<Vec<(u64, Outflow)>>,
    clock: fn() -> u64,
}

impl Signer {
    /// A signer for `key` under `mandate`, journaling to `journal`. Refuses
    /// a mandate granted to another key. Signed outflows still inside the
    /// local window are read back from the journal.
    pub fn new(key: SessionKey, mandate: Mandate, journal: Journal) -> Result<Self> {
        Self::with_clock(key, mandate, journal, now_ms)
    }

    pub fn with_clock(
        key: SessionKey,
        mandate: Mandate,
        journal: Journal,
        clock: fn() -> u64,
    ) -> Result<Self> {
        check_mandate(&mandate, &key)?;
        let ledger = journal
            .entries()?
            .into_iter()
            .filter(|e| e.verdict == "signed" && e.account.is_none())
            .filter_map(|e| {
                let o = e.outflow?;
                Some((
                    e.ts_ms,
                    Outflow {
                        lamports: o.lamports,
                        quote: o.quote,
                        exit_lamports: 0,
                    },
                ))
            })
            .collect();
        Ok(Self {
            key: Some(key),
            anchor: None,
            mandate: RwLock::new(mandate),
            mandate_file: None,
            journal,
            ledger: Mutex::new(ledger),
            clock,
        })
    }

    /// The session key's public key; `None` for an anchor-only signer.
    pub fn pubkey(&self) -> Option<solana_address::Address> {
        self.key.as_ref().map(SessionKey::pubkey)
    }

    /// A signer that holds only the anchor key (no session key, no
    /// mandate): it signs anchors and nothing else. Anchors it signed in the
    /// last 24 hours are read back from the journal, as [`Signer::with_anchor`]
    /// does.
    pub fn anchor_only(anchor: SessionKey, limits: AnchorLimits, journal: Journal) -> Result<Self> {
        Self::anchor_only_with_clock(anchor, limits, journal, now_ms)
    }

    pub fn anchor_only_with_clock(
        anchor: SessionKey,
        limits: AnchorLimits,
        journal: Journal,
        clock: fn() -> u64,
    ) -> Result<Self> {
        Self {
            key: None,
            anchor: None,
            // Never used: nothing but anchors is signed, and `mandate` and
            // `reload` refuse.
            mandate: RwLock::new(Mandate::c2_default()),
            mandate_file: None,
            journal,
            ledger: Mutex::new(vec![]),
            clock,
        }
        .with_anchor(anchor, limits)
    }

    /// Whether this signer holds no session key.
    pub fn is_anchor_only(&self) -> bool {
        self.key.is_none()
    }

    /// Gives the signer an anchor key with `limits`. Anchors it signed in
    /// the last 24 hours are read back from the journal, so the caps hold
    /// across restarts. Refuses the session key itself.
    pub fn with_anchor(mut self, key: SessionKey, limits: AnchorLimits) -> Result<Self> {
        anyhow::ensure!(
            self.pubkey() != Some(key.pubkey()),
            "the anchor key must not be the session key"
        );
        let ledger = self
            .journal
            .entries()?
            .into_iter()
            .filter(|e| e.verdict == "signed" && e.account.as_deref() == Some(ANCHOR_ACCOUNT))
            .map(|e| (e.ts_ms, e.outflow.map_or(0, |o| o.lamports)))
            .collect();
        self.anchor = Some(Anchor {
            key,
            limits,
            ledger: Mutex::new(ledger),
        });
        Ok(self)
    }

    /// The anchor key's public key, if the signer has one.
    pub fn anchor_pubkey(&self) -> Option<solana_address::Address> {
        self.anchor.as_ref().map(|a| a.key.pubkey())
    }

    /// Lets `reload` read the mandate from `path` again.
    pub fn with_mandate_file(mut self, path: impl Into<PathBuf>) -> Self {
        self.mandate_file = Some(path.into());
        self
    }

    pub fn mandate(&self) -> Mandate {
        self.mandate.read().unwrap().clone()
    }

    /// Reads the mandate file again; keeps the old mandate unless the new
    /// one validates and is granted to this key.
    pub fn reload(&self) -> Result<Mandate> {
        let key = self.key.as_ref().context(ANCHOR_ONLY)?;
        let path = self
            .mandate_file
            .as_ref()
            .context("this signer was started without a mandate file")?;
        let s =
            std::fs::read_to_string(path).with_context(|| format!("reading {}", path.display()))?;
        let m = Mandate::from_json(&s)?;
        check_mandate(&m, key)?;
        *self.mandate.write().unwrap() = m.clone();
        Ok(m)
    }

    /// What may still leave in the local window, given the ledger.
    fn left(&self, mandate: &Mandate, ledger: &[(u64, Outflow)], now: u64) -> Outflow {
        let since = now.saturating_sub(mandate.local_window_secs.saturating_mul(1000));
        let mut used = Outflow::default();
        for (_, o) in ledger.iter().filter(|(t, _)| *t > since) {
            used.add(o);
        }
        let mut left = Outflow {
            lamports: mandate.sol_out_per_window.saturating_sub(used.lamports),
            exit_lamports: mandate
                .sol_out_per_window
                .saturating_add(policy::exit_reserve(mandate))
                .saturating_sub(used.lamports),
            ..Outflow::default()
        };
        for q in &mandate.quote_assets {
            let m = q.mint.to_string();
            let u = used.quote.get(&m).copied().unwrap_or(0);
            left.quote.insert(m, q.per_window.saturating_sub(u));
        }
        left
    }

    /// What the anchor caps still allow at `now`, given the ledger.
    fn anchor_left(a: &Anchor, ledger: &[(u64, u64)], now: u64) -> AnchorLeft {
        let since = now.saturating_sub(policy::ANCHOR_WINDOW_MS);
        let (n, fees) = ledger
            .iter()
            .filter(|(t, _)| *t > since)
            .fold((0u64, 0u64), |(n, f), (_, fee)| {
                (n + 1, f.saturating_add(*fee))
            });
        AnchorLeft {
            tx: a.limits.max_tx_per_day.saturating_sub(n),
            lamports: a.limits.max_lamports_per_day.saturating_sub(fees),
        }
    }

    /// Answers one request line. Never fails: errors become responses.
    pub fn handle(&self, line: &str) -> Value {
        let now = (self.clock)();
        let req: Value = match serde_json::from_str(line) {
            Ok(v) => v,
            Err(_) => return self.error(now, "?", "request is not JSON"),
        };
        let op = req["op"].as_str().unwrap_or("").to_string();
        if self.key.is_none() && matches!(op.as_str(), "pubkey" | "mandate" | "reload") {
            return self.error(now, &op, ANCHOR_ONLY);
        }
        match op.as_str() {
            "pubkey" => {
                self.journal_read(now, &op);
                json!({"ok": true, "pubkey": self.pubkey().map(|k| k.to_string())})
            }
            "mandate" => {
                self.journal_read(now, &op);
                let m = self.mandate();
                let left = self.left(&m, &self.ledger.lock().unwrap(), now);
                json!({"ok": true, "mandate": m, "left": left})
            }
            "sign" => self.sign(now, &req),
            "anchor_pubkey" => {
                let Some(a) = &self.anchor else {
                    return self.error_as(now, &op, Some(ANCHOR_ACCOUNT), "no anchor key");
                };
                self.journal_read_as(now, &op, Some(ANCHOR_ACCOUNT));
                let left = Self::anchor_left(a, &a.ledger.lock().unwrap(), now);
                json!({"ok": true, "pubkey": a.key.pubkey().to_string(), "left": left})
            }
            "sign_anchor" => self.sign_anchor(now, &req),
            "reload" => match self.reload() {
                Ok(m) => {
                    self.journal_read(now, &op);
                    json!({"ok": true, "mandate": m})
                }
                Err(e) => self.error(now, &op, &format!("{e:#}")),
            },
            _ => self.error(
                now,
                &op,
                "unknown op (pubkey, mandate, sign, reload, anchor_pubkey, sign_anchor)",
            ),
        }
    }

    fn journal_read(&self, now: u64, op: &str) {
        self.journal_read_as(now, op, None)
    }

    fn journal_read_as(&self, now: u64, op: &str, account: Option<&str>) {
        let _ = self.journal.append(&Entry {
            ts_ms: now,
            op: op.into(),
            account: account.map(Into::into),
            purpose: None,
            message: None,
            verdict: "ok".into(),
            reason: None,
            signature: None,
            outflow: None,
            programs: vec![],
        });
    }

    fn error(&self, now: u64, op: &str, msg: &str) -> Value {
        self.error_as(now, op, None, msg)
    }

    fn error_as(&self, now: u64, op: &str, account: Option<&str>, msg: &str) -> Value {
        let _ = self.journal.append(&Entry {
            ts_ms: now,
            op: op.into(),
            account: account.map(Into::into),
            purpose: None,
            message: None,
            verdict: "error".into(),
            reason: Some(msg.into()),
            signature: None,
            outflow: None,
            programs: vec![],
        });
        json!({"ok": false, "error": msg})
    }

    fn sign(&self, now: u64, req: &Value) -> Value {
        let purpose = req["purpose"]
            .as_str()
            .map(|s| s.chars().take(200).collect());
        let Some(key) = &self.key else {
            let _ = self.journal.append(&Entry {
                ts_ms: now,
                op: "sign".into(),
                account: None,
                purpose,
                message: None,
                verdict: "refused".into(),
                reason: Some(ANCHOR_ONLY.into()),
                signature: None,
                outflow: None,
                programs: vec![],
            });
            return json!({"ok": false, "refused": ANCHOR_ONLY});
        };
        let Some(tx_b64) = req["tx"].as_str() else {
            return self.error(now, "sign", "sign needs \"tx\"");
        };
        let Ok(bytes) = B64.decode(tx_b64) else {
            return self.error(now, "sign", "tx is not base64");
        };
        let Ok(mut tx) = bincode::deserialize::<VersionedTransaction>(&bytes) else {
            return self.error(now, "sign", "tx is not a bincode transaction");
        };
        let message = tx.message.serialize();
        let digest = blake3::hash(&message).to_hex().to_string();
        let mut entry = Entry {
            ts_ms: now,
            op: "sign".into(),
            account: None,
            purpose,
            message: Some(digest),
            verdict: String::new(),
            reason: None,
            signature: None,
            outflow: None,
            programs: vec![],
        };
        // Check and record under one lock, so two requests can't both spend
        // the same remainder.
        let mut ledger = self.ledger.lock().unwrap();
        let mandate = self.mandate();
        let left = self.left(&mandate, &ledger, now);
        let verdict = policy::check(&mandate, &key.pubkey(), &tx, &left);
        let out = match verdict {
            Err(r) => {
                entry.verdict = "refused".into();
                entry.reason = Some(r.0.clone());
                if self.journal.append(&entry).is_err() {
                    return json!({"ok": false, "refused": "the journal can't be written"});
                }
                return json!({"ok": false, "refused": r.0});
            }
            Ok(a) => a,
        };
        let sig: Signature = key.sign(&message);
        tx.signatures = vec![sig];
        entry.verdict = "signed".into();
        entry.signature = Some(sig.to_string());
        entry.outflow = Some((&out.outflow).into());
        entry.programs = out.programs.clone();
        // Journal first: an unjournaled signature is never handed out.
        if self.journal.append(&entry).is_err() {
            return json!({"ok": false, "refused": "the journal can't be written"});
        }
        ledger.push((now, out.outflow));
        let signed = match bincode::serialize(&tx) {
            Ok(b) => B64.encode(b),
            Err(_) => return json!({"ok": false, "error": "could not encode the signed tx"}),
        };
        json!({"ok": true, "tx": signed, "signature": sig.to_string()})
    }

    /// `sign_anchor`: the anchor policy, then the anchor key's signature.
    fn sign_anchor(&self, now: u64, req: &Value) -> Value {
        const OP: &str = "sign_anchor";
        let acct = Some(ANCHOR_ACCOUNT);
        let Some(a) = &self.anchor else {
            return self.error_as(now, OP, acct, "no anchor key");
        };
        let purpose = req["purpose"]
            .as_str()
            .map(|s| s.chars().take(200).collect());
        let Some(tx_b64) = req["tx"].as_str() else {
            return self.error_as(now, OP, acct, "sign_anchor needs \"tx\"");
        };
        let Ok(bytes) = B64.decode(tx_b64) else {
            return self.error_as(now, OP, acct, "tx is not base64");
        };
        let Ok(mut tx) = bincode::deserialize::<VersionedTransaction>(&bytes) else {
            return self.error_as(now, OP, acct, "tx is not a bincode transaction");
        };
        let message = tx.message.serialize();
        let mut entry = Entry {
            ts_ms: now,
            op: OP.into(),
            account: acct.map(Into::into),
            purpose,
            message: Some(blake3::hash(&message).to_hex().to_string()),
            verdict: String::new(),
            reason: None,
            signature: None,
            outflow: None,
            programs: vec![],
        };
        // Check and record under one lock, as `sign` does.
        let mut ledger = a.ledger.lock().unwrap();
        let left = Self::anchor_left(a, &ledger, now);
        let checked = match policy::check_anchor(&a.limits, &a.key.pubkey(), &tx, &left) {
            Err(r) => {
                entry.verdict = "refused".into();
                entry.reason = Some(r.0.clone());
                if self.journal.append(&entry).is_err() {
                    return json!({"ok": false, "refused": "the journal can't be written"});
                }
                return json!({"ok": false, "refused": r.0});
            }
            Ok(c) => c,
        };
        let sig: Signature = a.key.sign(&message);
        tx.signatures = vec![sig];
        entry.verdict = "signed".into();
        entry.signature = Some(sig.to_string());
        entry.outflow = Some(OutflowRecord {
            lamports: checked.fee,
            quote: Default::default(),
        });
        entry.programs = checked.programs;
        // Journal first: an unjournaled signature is never handed out.
        if self.journal.append(&entry).is_err() {
            return json!({"ok": false, "refused": "the journal can't be written"});
        }
        ledger.push((now, checked.fee));
        let signed = match bincode::serialize(&tx) {
            Ok(b) => B64.encode(b),
            Err(_) => return json!({"ok": false, "error": "could not encode the signed tx"}),
        };
        json!({"ok": true, "tx": signed, "signature": sig.to_string()})
    }
}

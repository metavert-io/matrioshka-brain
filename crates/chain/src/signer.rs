//! Signing a built transaction.
//!
//! The real signer is a separate process (`mb-signer`) on a localhost Unix
//! socket: it checks the transaction against the mandate and signs it or
//! refuses. One JSON object per line each way:
//!
//! ```text
//! → {"op":"sign","tx":"<base64 bincode, unsigned>","purpose":"enter 42"}
//! ← {"ok":true,"tx":"<base64 bincode, signed>","signature":"<base58>"}
//! ← {"ok":false,"refused":"<why>"}
//! ```
//!
//! [`SocketSigner`] is its client. It accepts an answer only if the signed
//! transaction carries the same message it sent and a valid signature by
//! one of the message's signers: a signer can refuse, never substitute.
//!
//! The anchor key (Phase 8) has two ops of its own:
//!
//! ```text
//! → {"op":"anchor_pubkey"}
//! ← {"ok":true,"pubkey":"<base58>","left":{"tx":n,"lamports":n}}
//! → {"op":"sign_anchor","tx":"<base64 bincode, unsigned>"}
//! ← {"ok":true,"tx":"<base64 bincode, signed>","signature":"<base58>"}
//! ← {"ok":false,"refused":"<why>"}
//! ← {"ok":false,"error":"no anchor key"}
//! ```

use std::io::{BufRead, BufReader, Write};
use std::os::unix::net::UnixStream;
use std::path::PathBuf;
use std::time::Duration;

use serde_json::{Value, json};
use solana_keypair::Keypair;
use solana_signature::Signature;
use solana_signer::Signer;
use solana_transaction::versioned::VersionedTransaction;

use crate::{tx_base64, tx_from_base64};

#[derive(Debug, thiserror::Error, PartialEq, Eq)]
pub enum SignError {
    /// The signer looked at the transaction and said no.
    #[error("refused: {0}")]
    Refused(String),
    /// No answer, or one that can't be trusted.
    #[error("signer unavailable: {0}")]
    Unavailable(String),
    /// The signer runs without an anchor key (anchoring is off).
    #[error("the signer has no anchor key")]
    NoAnchorKey,
}

/// The anchor key as the signer reports it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct AnchorInfo {
    pub pubkey: solana_address::Address,
    /// What its daily caps still allow: transactions and fee lamports in
    /// the rolling 24 hours.
    pub left_tx: u64,
    pub left_lamports: u64,
}

pub trait TxSigner: Send + Sync {
    /// Signs `tx` (built by `build`, signatures empty). `purpose` says what
    /// it is for, for the signer's journal ("enter 42", "exit 42").
    fn sign(
        &self,
        tx: VersionedTransaction,
        purpose: &str,
    ) -> Result<VersionedTransaction, SignError>;
}

/// The position of `signer` among the message's required signers.
fn signer_index(tx: &VersionedTransaction, signer: &solana_address::Address) -> Option<usize> {
    let n = tx.message.header().num_required_signatures as usize;
    tx.message
        .static_account_keys()
        .iter()
        .take(n)
        .position(|k| k == signer)
}

/// Whether every required signature is present and valid.
pub fn fully_signed(tx: &VersionedTransaction) -> bool {
    let msg = tx.message.serialize();
    let n = tx.message.header().num_required_signatures as usize;
    tx.signatures.len() == n
        && tx
            .signatures
            .iter()
            .zip(tx.message.static_account_keys())
            .all(|(s, k)| s.verify(k.as_ref(), &msg))
}

/// Signs with a keypair held in memory (tests, the twin).
pub struct LocalKeypair(pub Keypair);

impl TxSigner for LocalKeypair {
    fn sign(
        &self,
        mut tx: VersionedTransaction,
        _purpose: &str,
    ) -> Result<VersionedTransaction, SignError> {
        let me = self.0.pubkey();
        let i = signer_index(&tx, &me)
            .ok_or_else(|| SignError::Refused("the key is not a signer of this message".into()))?;
        let n = tx.message.header().num_required_signatures as usize;
        tx.signatures.resize(n, Signature::default());
        tx.signatures[i] = self.0.sign_message(&tx.message.serialize());
        Ok(tx)
    }
}

/// The client of the `mb-signer` process.
#[derive(Clone, Debug)]
pub struct SocketSigner {
    pub path: PathBuf,
    pub timeout: Duration,
}

impl SocketSigner {
    pub fn new(path: impl Into<PathBuf>) -> Self {
        Self {
            path: path.into(),
            timeout: Duration::from_secs(5),
        }
    }

    fn ask(&self, req: &Value) -> Result<Value, SignError> {
        let un = |e: std::io::Error| SignError::Unavailable(e.to_string());
        let mut s = UnixStream::connect(&self.path).map_err(un)?;
        s.set_read_timeout(Some(self.timeout)).map_err(un)?;
        s.set_write_timeout(Some(self.timeout)).map_err(un)?;
        let mut line = serde_json::to_vec(req).expect("json");
        line.push(b'\n');
        s.write_all(&line).map_err(un)?;
        let mut answer = String::new();
        BufReader::new(s).read_line(&mut answer).map_err(un)?;
        serde_json::from_str(&answer)
            .map_err(|e| SignError::Unavailable(format!("answer is not JSON: {e}")))
    }
}

impl SocketSigner {
    /// The anchor key and what its caps still allow;
    /// [`SignError::NoAnchorKey`] when the signer has none.
    pub fn anchor_pubkey(&self) -> Result<AnchorInfo, SignError> {
        let v = self.ask(&json!({ "op": "anchor_pubkey" }))?;
        if v["ok"] != Value::Bool(true) {
            return Err(not_ok(&v));
        }
        let bad = || SignError::Unavailable("the answer carries no anchor key".into());
        let pubkey = v["pubkey"]
            .as_str()
            .and_then(|s| s.parse().ok())
            .ok_or_else(bad)?;
        Ok(AnchorInfo {
            pubkey,
            left_tx: v["left"]["tx"].as_u64().ok_or_else(bad)?,
            left_lamports: v["left"]["lamports"].as_u64().ok_or_else(bad)?,
        })
    }

    /// Has the anchor key sign `tx` (from [`crate::anchor_tx`], unsigned).
    /// A refusal (outside the anchor policy, or a daily cap reached) is
    /// [`SignError::Refused`] with the signer's reason. The answer is
    /// accepted only if it carries the same message with a valid signature
    /// by the fee payer, the one it names.
    pub fn sign_anchor(
        &self,
        tx: VersionedTransaction,
    ) -> Result<(VersionedTransaction, Signature), SignError> {
        let v = self.ask(&json!({ "op": "sign_anchor", "tx": tx_base64(&tx) }))?;
        if v["ok"] != Value::Bool(true) {
            return Err(not_ok(&v));
        }
        let bad = |w: &str| SignError::Unavailable(w.to_string());
        let signed = v["tx"]
            .as_str()
            .and_then(|s| tx_from_base64(s).ok())
            .ok_or_else(|| bad("the answer carries no transaction"))?;
        let msg = tx.message.serialize();
        if signed.message.serialize() != msg {
            return Err(bad("the signer returned a different message"));
        }
        let payer = tx
            .message
            .static_account_keys()
            .first()
            .ok_or_else(|| bad("the transaction has no fee payer"))?;
        let sig = signed
            .signatures
            .first()
            .filter(|s| s.verify(payer.as_ref(), &msg))
            .copied()
            .ok_or_else(|| bad("no valid signature by the fee payer in the answer"))?;
        if v["signature"].as_str() != Some(sig.to_string().as_str()) {
            return Err(bad("the named signature is not in the transaction"));
        }
        Ok((signed, sig))
    }
}

/// A not-ok answer as an error: a refusal with its reason, the signer
/// without an anchor key, or anything else as unavailable.
fn not_ok(v: &Value) -> SignError {
    if let Some(r) = v["refused"].as_str() {
        return SignError::Refused(r.to_string());
    }
    match v["error"].as_str() {
        Some("no anchor key") => SignError::NoAnchorKey,
        Some(e) => SignError::Unavailable(e.to_string()),
        None => SignError::Unavailable("no reason given".into()),
    }
}

impl TxSigner for SocketSigner {
    fn sign(
        &self,
        tx: VersionedTransaction,
        purpose: &str,
    ) -> Result<VersionedTransaction, SignError> {
        let req = json!({ "op": "sign", "tx": tx_base64(&tx), "purpose": purpose });
        let v = self.ask(&req)?;
        if v["ok"] != Value::Bool(true) {
            let why = v["refused"].as_str().unwrap_or("no reason given");
            return Err(SignError::Refused(why.to_string()));
        }
        let bad = |w: &str| SignError::Unavailable(w.to_string());
        let signed = v["tx"]
            .as_str()
            .and_then(|s| tx_from_base64(s).ok())
            .ok_or_else(|| bad("the answer carries no transaction"))?;
        let msg = tx.message.serialize();
        if signed.message.serialize() != msg {
            return Err(bad("the signer returned a different message"));
        }
        let n = tx.message.header().num_required_signatures as usize;
        let keys = tx.message.static_account_keys();
        let valid: Vec<&Signature> = signed
            .signatures
            .iter()
            .take(n)
            .zip(keys)
            .filter(|(s, k)| s.verify(k.as_ref(), &msg))
            .map(|(s, _)| s)
            .collect();
        if valid.is_empty() {
            return Err(bad("no valid signature in the answer"));
        }
        let named = v["signature"].as_str().unwrap_or("");
        if !valid.iter().any(|s| s.to_string() == named) {
            return Err(bad("the named signature is not in the transaction"));
        }
        Ok(signed)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Direct, Hash, Instruction, programs};
    use solana_message::{VersionedMessage, v0};
    use std::os::unix::net::UnixListener;

    fn unsigned(payer: &solana_address::Address) -> VersionedTransaction {
        let ix: Instruction = programs::transfer(
            payer,
            &solana_signer::Signer::pubkey(&solana_keypair::Keypair::new()),
            1,
        );
        let m = v0::Message::try_compile(payer, &[ix], &[], Hash::new_from_array([9; 32])).unwrap();
        VersionedTransaction {
            signatures: vec![Signature::default()],
            message: VersionedMessage::V0(m),
        }
    }

    #[test]
    fn a_local_keypair_signs_only_as_a_signer() {
        let k = Keypair::new();
        let tx = unsigned(&k.pubkey());
        assert!(!fully_signed(&tx));
        let s = LocalKeypair(k.insecure_clone())
            .sign(tx.clone(), "t")
            .unwrap();
        assert!(fully_signed(&s));
        let other = LocalKeypair(Keypair::new());
        assert!(matches!(other.sign(tx, "t"), Err(SignError::Refused(_))));
        let _ = Direct(k.pubkey());
    }

    /// A fake `mb-signer`: answers each connection with `f(request)`.
    fn serve(
        dir: &tempfile::TempDir,
        f: impl Fn(Value) -> Value + Send + 'static,
    ) -> (PathBuf, std::thread::JoinHandle<Vec<Value>>) {
        let path = dir.path().join("signer.sock");
        let l = UnixListener::bind(&path).unwrap();
        let h = std::thread::spawn(move || {
            let mut seen = vec![];
            for _ in 0..1 {
                let (s, _) = l.accept().unwrap();
                let mut r = BufReader::new(s.try_clone().unwrap());
                let mut line = String::new();
                r.read_line(&mut line).unwrap();
                let req: Value = serde_json::from_str(&line).unwrap();
                seen.push(req.clone());
                let mut out = serde_json::to_vec(&f(req)).unwrap();
                out.push(b'\n');
                (&s).write_all(&out).unwrap();
            }
            seen
        });
        (path, h)
    }

    /// The protocol round trip: the request carries the unsigned
    /// transaction and the purpose; the answer is checked and returned.
    #[test]
    fn socket_signer_round_trip() {
        let dir = tempfile::tempdir().unwrap();
        let k = Keypair::new();
        let key = k.insecure_clone();
        let (path, h) = serve(&dir, move |req| {
            assert_eq!(req["op"], "sign");
            let tx = tx_from_base64(req["tx"].as_str().unwrap()).unwrap();
            let s = LocalKeypair(key.insecure_clone()).sign(tx, "").unwrap();
            json!({"ok": true, "tx": tx_base64(&s), "signature": s.signatures[0].to_string()})
        });
        let tx = unsigned(&k.pubkey());
        let signed = SocketSigner::new(&path)
            .sign(tx.clone(), "enter 7")
            .unwrap();
        assert!(fully_signed(&signed));
        assert_eq!(signed.message, tx.message);
        let seen = h.join().unwrap();
        assert_eq!(seen[0]["purpose"], "enter 7");
        let sent = tx_from_base64(seen[0]["tx"].as_str().unwrap()).unwrap();
        assert_eq!(sent, tx, "unsigned, as built");
    }

    #[test]
    fn socket_signer_passes_refusals_and_rejects_substitutes() {
        let dir = tempfile::tempdir().unwrap();
        let (path, h) = serve(
            &dir,
            |_| json!({"ok": false, "refused": "outside the mandate"}),
        );
        let k = Keypair::new();
        let r = SocketSigner::new(&path).sign(unsigned(&k.pubkey()), "exit 1");
        assert_eq!(r, Err(SignError::Refused("outside the mandate".into())));
        h.join().unwrap();

        // A signer that signs a different transaction is not trusted.
        let dir = tempfile::tempdir().unwrap();
        let key = k.insecure_clone();
        let (path, h) = serve(&dir, move |_| {
            let other = unsigned(&key.pubkey());
            let s = LocalKeypair(key.insecure_clone()).sign(other, "").unwrap();
            json!({"ok": true, "tx": tx_base64(&s), "signature": s.signatures[0].to_string()})
        });
        let r = SocketSigner::new(&path).sign(unsigned(&k.pubkey()), "exit 1");
        assert!(matches!(r, Err(SignError::Unavailable(_))), "{r:?}");
        h.join().unwrap();

        // No process listening.
        let r = SocketSigner::new(dir.path().join("none.sock")).sign(unsigned(&k.pubkey()), "x");
        assert!(matches!(r, Err(SignError::Unavailable(_))));
    }
}

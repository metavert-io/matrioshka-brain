//! Who signs and owns the tokens, as the signer's mandate says.
//!
//! The executor asks `mb-signer` (`{"op":"pubkey"}`, `{"op":"mandate"}`)
//! and builds with:
//! - [`Direct`] in `direct` mode: the session key owns the tokens and pays;
//! - [`SwigAuthority`] in `swig` mode: the Swig wallet owns the tokens, the
//!   session key pays, and the owner's instructions run through the role
//!   with [`mb_swig::ix::wrap`].
//!
//! The choice stays behind [`mb_chain::Authority`], so how Swig's per-mint
//! limits are handled (a C2 role can buy but not sell: see `mb-swig`) can
//! change without touching the executor.

use std::io::{BufRead, BufReader, Write};
use std::os::unix::net::UnixStream;
use std::path::Path;
use std::sync::Arc;
use std::time::Duration;

use anyhow::{Context, Result, anyhow, bail};
use mb_chain::{Address, Authority, Direct, Instruction};
use mb_swig::ix::{SwigWallet, wallet_address};
use mb_swig::mandate::{Mandate, Mode};
use serde_json::{Value, json};

/// The session key acting for a Swig wallet through its role.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SwigAuthority {
    pub wallet: SwigWallet,
    pub role_id: u32,
    pub session_key: Address,
}

impl SwigAuthority {
    /// From a `swig` mandate (its config, wallet and role must be set) and
    /// the signer's key.
    pub fn from_mandate(m: &Mandate, session_key: Address) -> Result<Self> {
        let (Some(config), Some(wallet), Some(role_id)) = (m.swig, m.wallet, m.role_id) else {
            bail!("the swig mandate has no wallet and role yet");
        };
        let (w, wallet_bump) = wallet_address(&config);
        if w != wallet {
            bail!("the mandate's wallet is not its Swig config's");
        }
        Ok(Self {
            // `wrap` names the config and wallet only; the wallet's id and
            // the config's bump are needed to create it, not to use it.
            wallet: SwigWallet {
                id: [0; 32],
                config,
                config_bump: 0,
                wallet,
                wallet_bump,
            },
            role_id,
            session_key,
        })
    }
}

impl Authority for SwigAuthority {
    fn payer(&self) -> Address {
        self.session_key
    }
    fn owner(&self) -> Address {
        self.wallet.wallet
    }
    fn wrap(&self, ixs: Vec<Instruction>) -> Vec<Instruction> {
        mb_swig::ix::wrap(&self.wallet, self.role_id, &self.session_key, ixs)
    }
}

/// One request to the signer's socket (blocking).
pub fn ask(socket: &Path, req: &Value, timeout: Duration) -> Result<Value> {
    let mut s = UnixStream::connect(socket).context("the signer's socket")?;
    s.set_read_timeout(Some(timeout))?;
    s.set_write_timeout(Some(timeout))?;
    let mut line = serde_json::to_vec(req)?;
    line.push(b'\n');
    s.write_all(&line)?;
    let mut answer = String::new();
    BufReader::new(s).read_line(&mut answer)?;
    let v: Value = serde_json::from_str(&answer).context("the signer's answer")?;
    if v["ok"] != Value::Bool(true) {
        bail!(
            "the signer said no: {}",
            v["error"].as_str().or(v["refused"].as_str()).unwrap_or("?")
        );
    }
    Ok(v)
}

/// The signer's key and mandate.
pub fn query(socket: &Path, timeout: Duration) -> Result<(Address, Mandate)> {
    let k = ask(socket, &json!({"op": "pubkey"}), timeout)?;
    let key: Address = k["pubkey"]
        .as_str()
        .and_then(|s| s.parse().ok())
        .ok_or_else(|| anyhow!("the signer's key"))?;
    let m = ask(socket, &json!({"op": "mandate"}), timeout)?;
    let mandate = Mandate::from_json(&m["mandate"].to_string())?;
    Ok((key, mandate))
}

/// The authority the signer's mandate calls for.
pub fn from_signer(socket: &Path, timeout: Duration) -> Result<Arc<dyn Authority>> {
    let (key, m) = query(socket, timeout)?;
    if let Some(k) = m.session_key
        && k != key
    {
        bail!("the mandate was granted to another key");
    }
    Ok(match m.mode {
        Mode::Direct => Arc::new(Direct(key)),
        Mode::Swig => Arc::new(SwigAuthority::from_mandate(&m, key)?),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::unix::net::UnixListener;

    /// A signer that answers `pubkey` and `mandate`.
    fn fake(dir: &Path, key: Address, m: Mandate) -> std::path::PathBuf {
        let path = dir.join("s.sock");
        let l = UnixListener::bind(&path).unwrap();
        std::thread::spawn(move || {
            for c in l.incoming() {
                let Ok(c) = c else { return };
                let mut r = BufReader::new(c.try_clone().unwrap());
                let mut line = String::new();
                if r.read_line(&mut line).is_err() {
                    continue;
                }
                let req: Value = serde_json::from_str(&line).unwrap();
                let a = match req["op"].as_str() {
                    Some("pubkey") => json!({"ok": true, "pubkey": key.to_string()}),
                    Some("mandate") => json!({"ok": true, "mandate": m, "left": {}}),
                    _ => json!({"ok": false, "error": "unknown op"}),
                };
                let mut out = serde_json::to_vec(&a).unwrap();
                out.push(b'\n');
                let _ = (&c).write_all(&out);
            }
        });
        path
    }

    const T: Duration = Duration::from_secs(2);

    #[test]
    fn direct_mode_trades_from_the_session_key() {
        let d = tempfile::tempdir().unwrap();
        let key = Address::new_from_array([4; 32]);
        let mut m = Mandate::c2_default();
        m.mode = Mode::Direct;
        let a = from_signer(&fake(d.path(), key, m), T).unwrap();
        assert_eq!((a.owner(), a.payer()), (key, key));
    }

    #[test]
    fn swig_mode_wraps_the_owners_instructions_through_the_role() {
        let d = tempfile::tempdir().unwrap();
        let key = Address::new_from_array([4; 32]);
        let w = SwigWallet::new([9; 32]);
        let mut m = Mandate::c2_default();
        m.swig = Some(w.config);
        m.wallet = Some(w.wallet);
        m.role_id = Some(1);
        m.session_key = Some(key);
        let a = from_signer(&fake(d.path(), key, m.clone()), T).unwrap();
        assert_eq!(a.owner(), w.wallet, "the wallet holds the tokens");
        assert_eq!(a.payer(), key, "the session key pays");
        let inner = mb_chain::programs::transfer(&w.wallet, &w.wallet, 1);
        let out = a.wrap(vec![inner.clone()]);
        assert_eq!(out.len(), 1);
        assert_eq!(out[0].program_id, mb_swig::PROGRAM_ID);
        let v = mb_swig::ix::decode_sign_v2(&out[0]).unwrap();
        assert_eq!((v.wallet, v.role_id, v.authority), (w.wallet, 1, key));
        assert_eq!(v.inner[0].data, inner.data);

        // A swig mandate without its wallet yet, or for another key: no.
        let d = tempfile::tempdir().unwrap();
        let mut bare = Mandate::c2_default();
        bare.mode = Mode::Swig;
        assert!(from_signer(&fake(d.path(), key, bare), T).is_err());
        let d = tempfile::tempdir().unwrap();
        let other = Address::new_from_array([5; 32]);
        assert!(from_signer(&fake(d.path(), other, m), T).is_err());
        // No signer at all.
        assert!(from_signer(&d.path().join("none.sock"), T).is_err());
    }
}

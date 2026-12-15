//! The session key: loaded from `MB_SIGNER_KEY` (production, a deployment
//! secret) or the macOS login Keychain (local), generated on the
//! first run if the Keychain has none. The anchor key ([`load_anchor`]) is
//! held the same way, from `MB_ANCHOR_KEY` or the Keychain item
//! `matrioshka/MB_ANCHOR_KEY`, but never generated. It is never printed, logged or
//! journaled: [`SessionKey`]'s `Debug` and `Display` show the public key
//! only, and nothing exposes the secret bytes outside this module.
//!
//! The Keychain item is a generic password with service `secret-cli` and
//! account `matrioshka/MB_SIGNER_KEY`, the base58 keypair as a plain value,
//! so a Keychain-backed secrets tool can read it and pass it to a
//! deployment as `MB_SIGNER_KEY`. The value reaches
//! `security` on stdin (hex), never on its command line.

use std::fmt;
use std::io::Write as _;
use std::path::PathBuf;
use std::process::{Command, Stdio};

use anyhow::{Context, Result, anyhow, bail};
use solana_address::Address;
use solana_keypair::Keypair;
use solana_signature::Signature;
use solana_signer::Signer as _;

pub struct SessionKey(Keypair);

impl SessionKey {
    pub fn generate() -> Self {
        Self(Keypair::new())
    }

    /// From the base58 form of the 64-byte keypair. The error never
    /// contains the input.
    pub fn from_base58(s: &str) -> Result<Self> {
        let bytes = bs58::decode(s.trim())
            .into_vec()
            .map_err(|_| anyhow!("the key is not valid base58"))?;
        let kp = Keypair::try_from(bytes.as_slice())
            .map_err(|_| anyhow!("the key is not a 64-byte Ed25519 keypair"))?;
        Ok(Self(kp))
    }

    pub fn pubkey(&self) -> Address {
        self.0.pubkey()
    }

    pub fn sign(&self, message: &[u8]) -> Signature {
        self.0.sign_message(message)
    }

    fn secret_base58(&self) -> String {
        self.0.to_base58_string()
    }

    /// For tests that need the same key on chain: a copy of the keypair.
    #[doc(hidden)]
    pub fn insecure_keypair(&self) -> Keypair {
        self.0.insecure_clone()
    }

    /// For tests: the base58 secret, to set `MB_SIGNER_KEY` and to grep
    /// output for it.
    #[doc(hidden)]
    pub fn insecure_base58(&self) -> String {
        self.secret_base58()
    }
}

impl fmt::Debug for SessionKey {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "SessionKey({})", self.pubkey())
    }
}

impl fmt::Display for SessionKey {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}", self.pubkey())
    }
}

/// Where the key comes from.
#[derive(Clone, Debug)]
pub enum KeySource {
    /// The value of `MB_SIGNER_KEY` (base58 keypair).
    Env,
    /// The login Keychain through the `security` CLI.
    Keychain(Keychain),
}

#[derive(Clone, Debug)]
pub struct Keychain {
    /// The `security` binary (a stand-in in tests).
    pub security: PathBuf,
    pub service: String,
    pub account: String,
}

impl Default for Keychain {
    fn default() -> Self {
        Self {
            security: "/usr/bin/security".into(),
            service: "secret-cli".into(),
            account: "matrioshka/MB_SIGNER_KEY".into(),
        }
    }
}

impl Keychain {
    /// The anchor key's item: `secret-cli` / `matrioshka/MB_ANCHOR_KEY`.
    pub fn anchor() -> Self {
        Self {
            account: "matrioshka/MB_ANCHOR_KEY".into(),
            ..Self::default()
        }
    }

    fn label(&self) -> &'static str {
        if self.account.contains("ANCHOR") {
            "Matrioshka-brain anchor key"
        } else {
            "Matrioshka-brain signer session key"
        }
    }
}

/// How the key was obtained, for the startup log.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Origin {
    Env,
    Keychain,
    Generated,
}

impl Keychain {
    /// The stored key, or `None` if the item doesn't exist.
    pub fn read(&self) -> Result<Option<SessionKey>> {
        let out = Command::new(&self.security)
            .args([
                "find-generic-password",
                "-a",
                &self.account,
                "-s",
                &self.service,
                "-w",
            ])
            .stdin(Stdio::null())
            .output()
            .context("running security")?;
        if !out.status.success() {
            // 44: the item could not be found.
            if out.status.code() == Some(44) {
                return Ok(None);
            }
            bail!(
                "security find-generic-password failed ({}); if the keychain is locked, unlock it with `security unlock-keychain`",
                out.status
            );
        }
        let s = String::from_utf8(out.stdout).map_err(|_| anyhow!("keychain value is not text"))?;
        Ok(Some(SessionKey::from_base58(&s)?))
    }

    /// Stores `key` as a new item; fails if one exists (never overwrites).
    pub fn write(&self, key: &SessionKey) -> Result<()> {
        let hex: String = key
            .secret_base58()
            .bytes()
            .map(|b| format!("{b:02x}"))
            .collect();
        let line = format!(
            "add-generic-password -a \"{}\" -s \"{}\" -l \"{}\" -D secret-cli:raw -X {hex}\n",
            self.account,
            self.service,
            self.label()
        );
        let mut child = Command::new(&self.security)
            .args(["-q", "-i"])
            .stdin(Stdio::piped())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .context("running security")?;
        child
            .stdin
            .take()
            .context("security stdin")?
            .write_all(line.as_bytes())?;
        let status = child.wait()?;
        if !status.success() {
            bail!("security add-generic-password failed ({status})");
        }
        Ok(())
    }
}

/// Loads the key from `source`; with the Keychain, generates and stores
/// one if there is none, then reads it back to be sure it was kept.
pub fn load(source: &KeySource, env_value: Option<String>) -> Result<(SessionKey, Origin)> {
    match source {
        KeySource::Env => {
            let v = env_value.context("MB_SIGNER_KEY is not set")?;
            Ok((SessionKey::from_base58(&v)?, Origin::Env))
        }
        KeySource::Keychain(kc) => {
            if let Some(k) = kc.read()? {
                return Ok((k, Origin::Keychain));
            }
            let k = SessionKey::generate();
            kc.write(&k)?;
            let back = kc
                .read()?
                .context("the new key was not found in the keychain after writing it")?;
            if back.pubkey() != k.pubkey() {
                bail!("the keychain returned a different key after writing a new one");
            }
            Ok((back, Origin::Generated))
        }
    }
}

/// The anchor key, if there is one: `env_value` (`MB_ANCHOR_KEY`) when
/// set, else the Keychain item if `keychain` is given and the item exists.
/// Never generates one (`mb-signer init-key --account
/// matrioshka/MB_ANCHOR_KEY` does). A bad value is an error; so is a
/// Keychain that can't be read.
pub fn load_anchor(
    env_value: Option<String>,
    keychain: Option<&Keychain>,
) -> Result<Option<(SessionKey, Origin)>> {
    if let Some(v) = env_value.filter(|v| !v.trim().is_empty()) {
        let k = SessionKey::from_base58(&v).context("MB_ANCHOR_KEY")?;
        return Ok(Some((k, Origin::Env)));
    }
    match keychain {
        None => Ok(None),
        Some(kc) => Ok(kc.read()?.map(|k| (k, Origin::Keychain))),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::unix::fs::PermissionsExt;

    #[test]
    fn debug_and_display_show_only_the_public_key() {
        let k = SessionKey::generate();
        let secret = k.insecure_base58();
        for s in [format!("{k:?}"), format!("{k}"), format!("{k:#?}")] {
            assert!(!s.contains(&secret));
            assert!(s.contains(&k.pubkey().to_string()));
        }
    }

    #[test]
    fn bad_input_errors_never_echo_it() {
        let junk = "0OIl-not-base58";
        let e = SessionKey::from_base58(junk).unwrap_err().to_string();
        assert!(!e.contains(junk));
        let short = bs58::encode([7u8; 32]).into_string();
        let e = SessionKey::from_base58(&short).unwrap_err().to_string();
        assert!(!e.contains(&short));
    }

    #[test]
    fn round_trips_base58() {
        let k = SessionKey::generate();
        let j = SessionKey::from_base58(&k.insecure_base58()).unwrap();
        assert_eq!(j.pubkey(), k.pubkey());
    }

    /// A stand-in for `security` that keeps one item in a file and logs
    /// its command lines, so the test can check the key never appears in
    /// them. It never touches a real keychain.
    fn fake_security(dir: &std::path::Path) -> PathBuf {
        let d = dir.display();
        let script = format!(
            r#"#!/bin/sh
echo "$@" >> "{d}/argv.log"
if [ "$1" = "find-generic-password" ]; then
  if [ -f "{d}/item.hex" ]; then xxd -r -p "{d}/item.hex"; exit 0; fi
  exit 44
fi
if [ "$1" = "-q" ] && [ "$2" = "-i" ]; then
  read line
  echo "$line" | sed 's/.* -X //' > "{d}/item.hex"
  exit 0
fi
exit 1
"#
        );
        let p = dir.join("security");
        std::fs::write(&p, script).unwrap();
        std::fs::set_permissions(&p, std::fs::Permissions::from_mode(0o755)).unwrap();
        p
    }

    #[test]
    fn keychain_generates_once_then_reuses() {
        let dir = tempfile::tempdir().unwrap();
        let kc = KeySource::Keychain(Keychain {
            security: fake_security(dir.path()),
            ..Keychain::default()
        });
        let (k1, o1) = load(&kc, None).unwrap();
        assert_eq!(o1, Origin::Generated);
        let (k2, o2) = load(&kc, None).unwrap();
        assert_eq!(o2, Origin::Keychain);
        assert_eq!(k1.pubkey(), k2.pubkey());
        let argv = std::fs::read_to_string(dir.path().join("argv.log")).unwrap();
        assert!(
            argv.contains("find-generic-password -a matrioshka/MB_SIGNER_KEY -s secret-cli -w")
        );
        assert!(argv.contains("-q -i"));
        let secret = k1.insecure_base58();
        let hex: String = secret.bytes().map(|b| format!("{b:02x}")).collect();
        assert!(
            !argv.contains(&secret) && !argv.contains(&hex),
            "key on a command line"
        );
    }

    #[test]
    fn env_source() {
        let k = SessionKey::generate();
        let (j, o) = load(&KeySource::Env, Some(k.insecure_base58())).unwrap();
        assert_eq!((j.pubkey(), o), (k.pubkey(), Origin::Env));
        assert!(load(&KeySource::Env, None).is_err());
    }
}

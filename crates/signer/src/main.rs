//! `mb-signer`: holds the brain's session key and signs only what fits the
//! mandate. See the library docs for the socket protocol.
//!
//! Environment:
//! - `MB_SIGNER_KEY`: the base58 keypair (production: a deployment secret).
//!   When unset, the key comes from the login Keychain (`secret-cli` /
//!   `matrioshka/MB_SIGNER_KEY`) and is generated there on the first run;
//!   `MB_SIGNER_KEYSTORE=none` turns the Keychain off.
//! - `MB_SIGNER_SOCKET` (default `data/signer.sock`), mode 0600.
//! - `MB_SIGNER_MANDATE` (default `data/mandate.json`): an `mb-mandate/1`
//!   file. Without one the signer runs under C2's limits with no Swig
//!   wallet yet, so it signs nothing until the owner's mandate is written.
//!   The `reload` op reads it again (the brain rewrites it from the chain).
//! - `MB_SIGNER_JOURNAL` (default `data/signer-journal.jsonl`).
//! - `MB_ANCHOR_KEY`: the anchor key, base58 (production: a deployment
//!   secret). When unset, the login
//!   Keychain's `secret-cli` / `matrioshka/MB_ANCHOR_KEY` if it exists;
//!   `MB_ANCHOR_KEYSTORE=none` turns that lookup off. Never generated: without
//!   one the anchor ops answer "no anchor key". A Keychain that can't be read
//!   is reported and the signer runs without it; a bad `MB_ANCHOR_KEY` stops
//!   it.
//! - `MB_ANCHOR_MAX_CU_PRICE` (micro-lamports, default 50,000),
//!   `MB_ANCHOR_MAX_TX_PER_DAY` (300), `MB_ANCHOR_MAX_LAMPORTS_PER_DAY`
//!   (3,000,000): the anchor key's caps.
//! - `MB_SIGNER_ANCHOR_ONLY=1`: anchor-only. The signer holds the anchor key
//!   and nothing else: no session key is read or generated (`MB_SIGNER_KEY`
//!   must be unset), no mandate is read, and only `anchor_pubkey` and
//!   `sign_anchor` sign anything. It stops at start without an anchor key.
//!   For a site that only seals its records (the community edition).
//!
//! It prints its public keys and paths at start; never a key itself.
//!
//! `mb-signer init-key [--account NAME]` makes a new key in the login
//! Keychain (service `secret-cli`, account `matrioshka/MB_SIGNER_KEY` unless
//! named; `--account matrioshka/MB_ANCHOR_KEY` for the anchor key), refusing
//! if one is there, prints its public key and exits. It never reads a key
//! back. Production's keys can be made this way under their own names and
//! passed to the deployment as secrets.

use std::path::PathBuf;
use std::sync::Arc;

use anyhow::{Context, Result};
use mb_signer::key::{self, KeySource, Keychain};
use mb_signer::policy::AnchorLimits;
use mb_signer::{Journal, Signer, server};
use mb_swig::Mandate;

fn env_path(name: &str, default: &str) -> PathBuf {
    std::env::var_os(name)
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from(default))
}

/// `init-key`: a new key in the Keychain; its public key on stdout.
fn init_key(args: &[String]) -> Result<()> {
    let mut kc = Keychain::default();
    if let Some(b) = std::env::var_os("MB_SIGNER_SECURITY_BIN") {
        kc.security = b.into();
    }
    match args {
        [] => {}
        [flag, name] if flag == "--account" && !name.is_empty() => kc.account = name.clone(),
        _ => anyhow::bail!("usage: mb-signer init-key [--account NAME]"),
    }
    let k = key::SessionKey::generate();
    kc.write(&k).with_context(|| {
        format!(
            "storing a new key as {} (is there one already? it is never overwritten)",
            kc.account
        )
    })?;
    println!("{}", k.pubkey());
    eprintln!(
        "mb-signer: new key stored as {} ({})",
        kc.account, kc.service
    );
    Ok(())
}

#[tokio::main(flavor = "current_thread")]
async fn main() -> Result<()> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if args.first().map(String::as_str) == Some("init-key") {
        return init_key(&args[1..]);
    }
    let socket = env_path("MB_SIGNER_SOCKET", "data/signer.sock");
    let mandate_path = env_path("MB_SIGNER_MANDATE", "data/mandate.json");
    let journal_path = env_path("MB_SIGNER_JOURNAL", "data/signer-journal.jsonl");
    if std::env::var("MB_SIGNER_ANCHOR_ONLY").as_deref() == Ok("1") {
        return anchor_only(&socket, &journal_path).await;
    }

    let env_key = std::env::var("MB_SIGNER_KEY")
        .ok()
        .filter(|s| !s.is_empty());
    let source = if env_key.is_some() {
        KeySource::Env
    } else if std::env::var("MB_SIGNER_KEYSTORE").as_deref() == Ok("none") {
        anyhow::bail!("MB_SIGNER_KEY is not set and the keychain is turned off");
    } else {
        let mut kc = Keychain::default();
        if let Some(b) = std::env::var_os("MB_SIGNER_SECURITY_BIN") {
            kc.security = b.into();
        }
        KeySource::Keychain(kc)
    };
    let (key, origin) = key::load(&source, env_key)?;

    let mandate = if mandate_path.exists() {
        let s = std::fs::read_to_string(&mandate_path)
            .with_context(|| format!("reading {}", mandate_path.display()))?;
        Mandate::from_json(&s).with_context(|| format!("{}", mandate_path.display()))?
    } else {
        Mandate::c2_default()
    };
    let anchor = load_anchor_key()?;
    let journal = Journal::open(&journal_path)?;
    let mut signer = Signer::new(key, mandate, journal)?.with_mandate_file(&mandate_path);
    match anchor {
        Some((k, origin)) => {
            let limits = AnchorLimits::from_env()?;
            eprintln!(
                "mb-signer: anchor key {} ({origin:?}), at most {} anchors and {} lamports in 24 hours, compute-unit price at most {}",
                k.pubkey(),
                limits.max_tx_per_day,
                limits.max_lamports_per_day,
                limits.max_cu_price
            );
            signer = signer.with_anchor(k, limits)?;
        }
        None => eprintln!("mb-signer: no anchor key (anchoring is off)"),
    }
    let signer = Arc::new(signer);
    eprintln!(
        "mb-signer: key {} ({:?}), mandate {} ({}), socket {}, journal {}",
        signer.pubkey().map(|k| k.to_string()).unwrap_or_default(),
        origin,
        mandate_path.display(),
        signer.mandate(),
        socket.display(),
        journal_path.display()
    );
    server::serve(signer, &socket).await
}

/// The anchor key from `MB_ANCHOR_KEY` (or the Keychain item, unless
/// `MB_ANCHOR_KEYSTORE=none`), or `None`; a bad `MB_ANCHOR_KEY` is an error.
fn load_anchor_key() -> Result<Option<(key::SessionKey, key::Origin)>> {
    let anchor_env = std::env::var("MB_ANCHOR_KEY")
        .ok()
        .filter(|s| !s.is_empty());
    let anchor_kc = (std::env::var("MB_ANCHOR_KEYSTORE").as_deref() != Ok("none")).then(|| {
        let mut kc = Keychain::anchor();
        if let Some(b) = std::env::var_os("MB_SIGNER_SECURITY_BIN") {
            kc.security = b.into();
        }
        kc
    });
    match key::load_anchor(anchor_env.clone(), anchor_kc.as_ref()) {
        Ok(a) => Ok(a),
        Err(e) if anchor_env.is_none() => {
            eprintln!("mb-signer: no anchor key: the keychain couldn't be read ({e:#})");
            Ok(None)
        }
        Err(e) => Err(e),
    }
}

/// `MB_SIGNER_ANCHOR_ONLY=1`: the anchor key alone, no session key and no
/// mandate. Refuses to start with a session key set (it would never be
/// used, and a site that seals only should hold no key that can trade) or
/// without an anchor key.
async fn anchor_only(socket: &std::path::Path, journal_path: &std::path::Path) -> Result<()> {
    anyhow::ensure!(
        std::env::var("MB_SIGNER_KEY").map_or(true, |s| s.is_empty()),
        "MB_SIGNER_ANCHOR_ONLY=1 holds no session key: unset MB_SIGNER_KEY"
    );
    let Some((k, origin)) = load_anchor_key()? else {
        anyhow::bail!(
            "MB_SIGNER_ANCHOR_ONLY=1 needs the anchor key (MB_ANCHOR_KEY, or the Keychain item matrioshka/MB_ANCHOR_KEY)"
        );
    };
    let limits = AnchorLimits::from_env()?;
    let journal = Journal::open(journal_path)?;
    let signer = Arc::new(Signer::anchor_only(k, limits, journal)?);
    eprintln!(
        "mb-signer: anchor-only: anchor key {} ({origin:?}), no session key, at most {} anchors and {} lamports in 24 hours, compute-unit price at most {}, socket {}, journal {}",
        signer
            .anchor_pubkey()
            .map(|k| k.to_string())
            .unwrap_or_default(),
        limits.max_tx_per_day,
        limits.max_lamports_per_day,
        limits.max_cu_price,
        socket.display(),
        journal_path.display()
    );
    server::serve(signer, socket).await
}

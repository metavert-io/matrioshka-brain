//! pump.fun's fee sharing, read from Solana (its fees program's IDL,
//! `pump-fun/pump-public-docs` `idl/pump_fees.json`, and its SDK, Dec 2026):
//!
//! - a coin that shares its creator fees has a `SharingConfig` account at
//!   the program address `["sharing-config", mint]`: status (paused or
//!   active), the mint, its admin, whether the admin gave up changing it
//!   (`admin_revoked`), and up to 10 shareholders, each an address and a
//!   share in basis points;
//! - a shareholder can be a GitHub account's fee account, a
//!   `SocialFeePda` at `["social-fee-pda", user_id, [platform]]` (platform
//!   2 is GitHub; `user_id` is GitHub's numeric user id as text), holding
//!   what the account has claimed in all (lamports, from every coin that
//!   pays it) and when it last claimed.
//!
//! Two reads at most per coin, through the chain watch's reader (its daily
//! credits) after one taken from our own cap: the config, then the
//! shareholders' accounts together. Every answer is kept as evidence.
//! An account counts as a GitHub fee account only when the fees program
//! owns it, it decodes, and its address is the one its user id derives.

use chrono::{DateTime, TimeZone, Utc};
use serde_json::{Value, json};
use solana_address::Address;

use crate::community::live::{ReadError, Reader};

/// pump.fun's fees program.
pub const FEES_PROGRAM: &str = "pfeeUxB6jkeY1Hxd7CsFCAjcbHA9rWtchMGdZ6VojVZ";
const SHARING_DISC: [u8; 8] = [216, 74, 9, 0, 56, 140, 93, 75];
const SOCIAL_DISC: [u8; 8] = [139, 96, 53, 17, 42, 169, 206, 150];
/// The platform number of GitHub in a fee account.
pub const GITHUB: u8 = 2;
/// The daily count our chain reads are taken from.
pub const READ_KIND: &str = "substance.chain";

fn program() -> Option<Address> {
    FEES_PROGRAM.parse().ok()
}

/// A coin's sharing config address.
pub fn sharing_config(mint: &str) -> Option<String> {
    let m: Address = mint.parse().ok()?;
    let p = program()?;
    Some(
        Address::find_program_address(&[b"sharing-config", m.as_ref()], &p)
            .0
            .to_string(),
    )
}

/// A social account's fee account address (`platform` 2: GitHub).
pub fn social_fee_account(user_id: &str, platform: u8) -> Option<String> {
    if user_id.is_empty() || user_id.len() > 20 {
        return None;
    }
    let p = program()?;
    Some(
        Address::find_program_address(&[b"social-fee-pda", user_id.as_bytes(), &[platform]], &p)
            .0
            .to_string(),
    )
}

/// A sharing config as decoded.
#[derive(Clone, Debug, PartialEq)]
pub struct Sharing {
    pub active: bool,
    pub mint: String,
    pub admin: String,
    pub admin_revoked: bool,
    pub shareholders: Vec<(String, u16)>,
}

fn key_at(d: &[u8], o: usize) -> Option<String> {
    Some(bs58::encode(d.get(o..o + 32)?).into_string())
}

/// Decodes a `SharingConfig` account's data (Borsh after the 8-byte
/// discriminator: bump, version, status, mint, admin, admin_revoked,
/// shareholders).
pub fn decode_sharing(d: &[u8]) -> Option<Sharing> {
    if d.get(..8)? != SHARING_DISC {
        return None;
    }
    let status = *d.get(10)?;
    let mint = key_at(d, 11)?;
    let admin = key_at(d, 43)?;
    let admin_revoked = *d.get(75)? != 0;
    let n = u32::from_le_bytes(d.get(76..80)?.try_into().ok()?) as usize;
    if n > 10 {
        return None;
    }
    let mut shareholders = vec![];
    for i in 0..n {
        let o = 80 + 34 * i;
        let bps = u16::from_le_bytes(d.get(o + 32..o + 34)?.try_into().ok()?);
        shareholders.push((key_at(d, o)?, bps));
    }
    Some(Sharing {
        active: status == 1,
        mint,
        admin,
        admin_revoked,
        shareholders,
    })
}

/// A social fee account as decoded.
#[derive(Clone, Debug, PartialEq)]
pub struct SocialFee {
    pub user_id: String,
    pub platform: u8,
    /// Lamports claimed in all (from every coin that pays the account).
    pub total_claimed: u64,
    pub last_claimed: Option<DateTime<Utc>>,
}

/// Decodes a `SocialFeePda` account's data (bump, version, user_id as a
/// length-prefixed string, platform, total_claimed, last_claimed).
pub fn decode_social(d: &[u8]) -> Option<SocialFee> {
    if d.get(..8)? != SOCIAL_DISC {
        return None;
    }
    let n = u32::from_le_bytes(d.get(10..14)?.try_into().ok()?) as usize;
    if n == 0 || n > 20 {
        return None;
    }
    let user_id = std::str::from_utf8(d.get(14..14 + n)?).ok()?.to_string();
    if !user_id.chars().all(|c| c.is_ascii_digit()) {
        return None;
    }
    let o = 14 + n;
    let platform = *d.get(o)?;
    let total_claimed = u64::from_le_bytes(d.get(o + 1..o + 9)?.try_into().ok()?);
    let last = i64::from_le_bytes(d.get(o + 9..o + 17)?.try_into().ok()?);
    Some(SocialFee {
        user_id,
        platform,
        total_claimed,
        last_claimed: (last > 0)
            .then(|| Utc.timestamp_opt(last, 0).single())
            .flatten(),
    })
}

/// One share of a coin's creator fees, and the GitHub account behind it
/// when it is one.
#[derive(Clone, Debug, PartialEq)]
pub struct Share {
    pub account: String,
    pub share_bps: u16,
    pub github: Option<SocialFee>,
}

/// What the fee sharing read found.
#[derive(Clone, Debug, PartialEq)]
pub struct Fees {
    pub config: String,
    pub sharing: Sharing,
    pub shares: Vec<Share>,
}

/// An account's data from a base64 `getAccountInfo`/`getMultipleAccounts`
/// value, if the fees program owns it.
fn owned_data(v: &Value) -> Option<Vec<u8>> {
    use base64::Engine;
    if v["owner"].as_str() != Some(FEES_PROGRAM) {
        return None;
    }
    base64::engine::general_purpose::STANDARD
        .decode(v["data"][0].as_str()?)
        .ok()
}

/// The fee sharing from the two answers (pure, for tests): the config's
/// `getAccountInfo` result and the shareholders' `getMultipleAccounts`
/// result (in the config's order). `None` when the coin shares no fees.
pub fn fees_of(mint: &str, config: &str, cfg: &Value, holders: Option<&Value>) -> Option<Fees> {
    let sharing = decode_sharing(&owned_data(&cfg["value"])?)?;
    if sharing.mint != mint {
        return None;
    }
    let accounts = holders.and_then(|h| h["value"].as_array());
    let shares = sharing
        .shareholders
        .iter()
        .enumerate()
        .map(|(i, (account, bps))| {
            let github = accounts
                .and_then(|a| a.get(i))
                .and_then(owned_data)
                .and_then(|d| decode_social(&d))
                .filter(|s| {
                    s.platform == GITHUB
                        && social_fee_account(&s.user_id, s.platform).as_deref()
                            == Some(account.as_str())
                });
            Share {
                account: account.clone(),
                share_bps: *bps,
                github,
            }
        })
        .collect();
    Some(Fees {
        config: config.to_string(),
        sharing,
        shares,
    })
}

/// The reads' outcome: the fees (or none), the evidence kept, the reads made.
pub struct Read {
    pub fees: Option<Fees>,
    pub evidence: Vec<Value>,
    pub reads: i32,
}

/// Reads a coin's fee sharing (see the module doc).
pub async fn read(
    svc: &crate::Service,
    r: &Reader,
    mint: &str,
    cap: i64,
    now: DateTime<Utc>,
) -> Result<Read, String> {
    let pg = &svc.store.pg;
    let Some(config) = sharing_config(mint) else {
        return Err("not a Solana address".into());
    };
    let mut out = Read {
        fees: None,
        evidence: vec![],
        reads: 0,
    };
    let take = |n: i64| async move {
        mb_store::community_narratives::outside_spend(pg, now.date_naive(), READ_KIND, n, cap)
            .await
            .map_err(|e| format!("{e:#}"))
    };
    if take(1).await?.is_none() {
        return Err("today's Solana reads for fee sharing are used up".into());
    }
    let p = json!([config, {"encoding": "base64", "commitment": "confirmed"}]);
    let a = r
        .call("getAccountInfo", p.clone(), now)
        .await
        .map_err(|e| match e {
            ReadError::Paused => "today's Solana reading allowance is used up".to_string(),
            ReadError::Failed(_) => "Solana couldn't be read".to_string(),
        })?;
    out.reads += 1;
    let hash = crate::community::live::keep(svc, "getAccountInfo", &p, &a, now).await;
    out.evidence.push(json!({
        "kind": "fee_sharing", "label": "pump.fun fee sharing on Solana",
        "url": format!("https://solscan.io/account/{config}"),
        "evidence": hash.as_deref().map(crate::community::graduations::hex),
    }));
    if a.result["value"].is_null() {
        return Ok(out);
    }
    let Some(first) = fees_of(mint, &config, &a.result, None) else {
        return Ok(out);
    };
    let holders: Vec<String> = first
        .sharing
        .shareholders
        .iter()
        .map(|(k, _)| k.clone())
        .collect();
    if holders.is_empty() {
        out.fees = Some(first);
        return Ok(out);
    }
    if take(1).await?.is_none() {
        out.fees = Some(first);
        return Ok(out);
    }
    let p = json!([holders, {"encoding": "base64", "commitment": "confirmed"}]);
    match r.call("getMultipleAccounts", p.clone(), now).await {
        Ok(h) => {
            out.reads += 1;
            let hash = crate::community::live::keep(svc, "getMultipleAccounts", &p, &h, now).await;
            out.evidence.push(json!({
                "kind": "fee_accounts", "label": "Who the fees go to, on Solana",
                "evidence": hash.as_deref().map(crate::community::graduations::hex),
            }));
            out.fees = fees_of(mint, &config, &a.result, Some(&h.result)).or(Some(first));
        }
        Err(_) => out.fees = Some(first),
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn chain() -> Value {
        let p = format!(
            "{}/tests/fixtures/community/substance/chain.json",
            env!("CARGO_MANIFEST_DIR")
        );
        serde_json::from_str(&std::fs::read_to_string(p).unwrap()).unwrap()
    }

    const THREE: &str = "FeMbDoX7R1Psc4GEcvJdsbNbZA3bfztcyDCatJVJpump";
    const EXAMPLE_FEES: &str = "71zpR8ZGSo4tEgWf8AmyuPcx3fzYjqwTDSAuhwQxBmSd";

    #[test]
    fn addresses_derive_as_pump_fun_derives_them() {
        // The real configs' addresses (read from Solana, 20 Dec 2026).
        let c = chain();
        for (mint, v) in c["configs"].as_object().unwrap() {
            assert_eq!(
                sharing_config(mint).as_deref(),
                v["address"].as_str(),
                "{mint}"
            );
        }
        assert_eq!(
            social_fee_account("22895867", GITHUB).as_deref(),
            Some(EXAMPLE_FEES)
        );
        assert_eq!(
            social_fee_account("6174313", GITHUB).as_deref(),
            Some("EeM4frnU6JEvcoEhfqbFyEtFNMmMHT4gnjWcXW4KSqiK")
        );
        assert_eq!(social_fee_account("", GITHUB), None);
        assert_eq!(sharing_config("not a key"), None);
    }

    #[test]
    fn real_fee_sharing_decodes() {
        let c = chain();
        let cfg = &c["configs"][THREE];
        let holders = &c["social"][EXAMPLE_FEES];
        let f = fees_of(
            THREE,
            cfg["address"].as_str().unwrap(),
            &cfg["result"],
            Some(holders),
        )
        .unwrap();
        assert!(f.sharing.active);
        assert!(f.sharing.admin_revoked);
        assert_eq!(f.sharing.mint, THREE);
        assert_eq!(f.shares.len(), 1);
        assert_eq!(f.shares[0].account, EXAMPLE_FEES);
        assert_eq!(f.shares[0].share_bps, 10_000);
        let g = f.shares[0].github.as_ref().unwrap();
        assert_eq!(g.user_id, "22895867");
        assert_eq!(g.platform, GITHUB);
        assert_eq!(g.total_claimed, 4_745_509_172_542);
        assert_eq!(
            g.last_claimed.unwrap().to_rfc3339(),
            "2026-12-20T08:35:16+00:00"
        );
        // The config of another mint isn't this coin's.
        assert!(
            fees_of(
                "Hh3oTaqDCKKfdBgsQEvxp9sUwyNf8x9qmKqEMLBWpump",
                "x",
                &cfg["result"],
                None
            )
            .is_none()
        );
        // A shareholder account that isn't the fees program's is no GitHub account.
        let mut fake = holders.clone();
        fake["value"][0]["owner"] = json!("11111111111111111111111111111111");
        let f = fees_of(THREE, "x", &cfg["result"], Some(&fake)).unwrap();
        assert!(f.shares[0].github.is_none());
        // Nor is one whose address isn't its user id's.
        let other = &c["social"]["EeM4frnU6JEvcoEhfqbFyEtFNMmMHT4gnjWcXW4KSqiK"];
        let f = fees_of(THREE, "x", &cfg["result"], Some(other)).unwrap();
        assert!(f.shares[0].github.is_none());
    }

    #[test]
    fn junk_never_decodes() {
        assert!(decode_sharing(&[]).is_none());
        assert!(decode_sharing(&[0; 200]).is_none());
        let mut d = SHARING_DISC.to_vec();
        d.extend([0u8; 68]);
        d.extend(11u32.to_le_bytes());
        d.extend([0u8; 400]);
        assert!(decode_sharing(&d).is_none(), "more than 10 shareholders");
        let mut s = SOCIAL_DISC.to_vec();
        s.extend([1, 1]);
        s.extend(3u32.to_le_bytes());
        s.extend(b"a1b");
        s.extend([2u8; 17]);
        assert!(decode_social(&s).is_none(), "a user id must be digits");
        assert!(decode_social(&SOCIAL_DISC).is_none());
    }
}

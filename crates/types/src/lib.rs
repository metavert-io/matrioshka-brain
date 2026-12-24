//! Core types shared across the brain: time, addresses and instrument ids.

use std::fmt;
use std::str::FromStr;
use std::time::{SystemTime, UNIX_EPOCH};

use serde::{Deserialize, Deserializer, Serialize, Serializer};

/// Wall-clock time in microseconds since the Unix epoch.
///
/// Every observation carries two of these: `event_time` (when it happened in
/// the market) and `available_at` (when the brain could first have known it).
pub type Ts = i64;

/// Current wall-clock time in microseconds.
pub fn now_us() -> Ts {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_micros() as i64)
        .unwrap_or(0)
}

pub const US_PER_SEC: i64 = 1_000_000;

/// Seconds since the epoch to [`Ts`].
pub fn secs_to_us(s: i64) -> Ts {
    s.saturating_mul(US_PER_SEC)
}

/// Dense id the brain assigns to each tracked pool. Stable for the life of the
/// database; the engine indexes its in-memory state by it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
pub struct InstrumentId(pub u32);

/// A 32-byte Solana address. Serialized as base58 in human-readable formats
/// (JSON) and as raw bytes in binary ones (postcard).
#[derive(Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct Pubkey(pub [u8; 32]);

#[derive(Debug, thiserror::Error, PartialEq, Eq)]
pub enum PubkeyError {
    #[error("not base58")]
    Base58,
    #[error("decoded to {0} bytes, expected 32")]
    Length(usize),
}

impl Pubkey {
    pub const fn new(bytes: [u8; 32]) -> Self {
        Pubkey(bytes)
    }

    /// Reads 32 bytes at `offset`; `None` if the slice is too short.
    pub fn read(data: &[u8], offset: usize) -> Option<Self> {
        let s = data.get(offset..offset + 32)?;
        let mut b = [0u8; 32];
        b.copy_from_slice(s);
        Some(Pubkey(b))
    }
}

impl FromStr for Pubkey {
    type Err = PubkeyError;
    fn from_str(s: &str) -> Result<Self, Self::Err> {
        let v = bs58::decode(s)
            .into_vec()
            .map_err(|_| PubkeyError::Base58)?;
        if v.len() != 32 {
            return Err(PubkeyError::Length(v.len()));
        }
        let mut b = [0u8; 32];
        b.copy_from_slice(&v);
        Ok(Pubkey(b))
    }
}

impl fmt::Display for Pubkey {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&bs58::encode(self.0).into_string())
    }
}

impl fmt::Debug for Pubkey {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "Pubkey({self})")
    }
}

impl Serialize for Pubkey {
    fn serialize<S: Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        if s.is_human_readable() {
            s.serialize_str(&self.to_string())
        } else {
            self.0.serialize(s)
        }
    }
}

impl<'de> Deserialize<'de> for Pubkey {
    fn deserialize<D: Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        if d.is_human_readable() {
            let s = String::deserialize(d)?;
            s.parse().map_err(serde::de::Error::custom)
        } else {
            Ok(Pubkey(<[u8; 32]>::deserialize(d)?))
        }
    }
}

/// The newest transaction version every `getTransaction` / `getBlock` asks
/// for (`maxSupportedTransactionVersion`). Mainnet carries version-1
/// transactions (SIMD-0385; much of pump.fun's and PumpSwap's traffic): a
/// node refuses to return one to a request asking for less (JSON-RPC error
/// -32015). Their JSON reads like v0's, with a `transactionConfig` in the
/// message and no lookup tables.
pub const MAX_TX_VERSION: u8 = 1;

/// The JSON-RPC error code of a node's refusal ([`tx_version_refusal`]).
pub const TX_VERSION_REFUSED: i64 = -32015;

/// How a node answers `getTransaction` for a transaction of version `found`
/// (`None`: legacy, or not found) to a request asking for `asked` at most
/// (its `maxSupportedTransactionVersion`; `None`: it names none): `None`
/// when it returns the transaction, else the error's code and message as
/// mainnet words them. The one copy the test doubles that refuse as a node
/// does (`mb_fakes`' `FakeSolana`, the community `Script` reader) share.
pub fn tx_version_refusal(found: Option<u64>, asked: Option<u64>) -> Option<(i64, String)> {
    let v = found?;
    if asked.is_some_and(|max| v <= max) {
        return None;
    }
    Some((
        TX_VERSION_REFUSED,
        format!(
            "Transaction version ({v}) is not supported by the requesting client. Please try the request again with the following configuration parameter: \"maxSupportedTransactionVersion\": {v}"
        ),
    ))
}

/// Well-known Solana addresses used across the brain.
pub mod known {
    use super::Pubkey;
    use std::sync::LazyLock;

    pub static WSOL: LazyLock<Pubkey> = LazyLock::new(|| {
        "So11111111111111111111111111111111111111112"
            .parse()
            .unwrap()
    });
    pub static USDC: LazyLock<Pubkey> = LazyLock::new(|| {
        "EPjFWdd5AufqSSqeM2qN1xzybapC8G4wEGGkZwyTDt1v"
            .parse()
            .unwrap()
    });
    pub static PUMPSWAP_PROGRAM: LazyLock<Pubkey> = LazyLock::new(|| {
        "pAMMBay6oceH9fJKBRHGP5D4bD4sWpmSwMn52FMfXEA"
            .parse()
            .unwrap()
    });
    pub static TOKEN_PROGRAM: LazyLock<Pubkey> = LazyLock::new(|| {
        "TokenkegQfeZyiNwAJbNbGKPFXCWuBvf9Ss623VQ5DA"
            .parse()
            .unwrap()
    });
    pub static TOKEN_2022_PROGRAM: LazyLock<Pubkey> = LazyLock::new(|| {
        "TokenzQdBNbLqP5VEhdkAS6EPFLC1PHnBqCXEpPxuEb"
            .parse()
            .unwrap()
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pubkey_roundtrips_base58() {
        let s = "So11111111111111111111111111111111111111112";
        let k: Pubkey = s.parse().unwrap();
        assert_eq!(k.to_string(), s);
    }

    #[test]
    fn pubkey_rejects_wrong_length() {
        assert!(matches!(
            "abc".parse::<Pubkey>(),
            Err(PubkeyError::Length(_))
        ));
        assert_eq!("0OIl".parse::<Pubkey>(), Err(PubkeyError::Base58));
    }

    #[test]
    fn pubkey_serializes_by_format() {
        let k = *known::WSOL;
        let json = serde_json::to_string(&k).unwrap();
        assert_eq!(json, "\"So11111111111111111111111111111111111111112\"");
        let bin = postcard::to_stdvec(&k).unwrap();
        assert_eq!(bin.len(), 32);
        let back: Pubkey = postcard::from_bytes(&bin).unwrap();
        assert_eq!(back, k);
    }

    /// What mainnet answered on 20 Dec 2026 for a version-1 transaction
    /// asked for with `maxSupportedTransactionVersion` 0.
    #[test]
    fn a_node_refuses_versions_newer_than_asked_for() {
        assert_eq!(
            tx_version_refusal(Some(1), Some(0)),
            Some((
                -32015,
                "Transaction version (1) is not supported by the requesting client. Please try the request again with the following configuration parameter: \"maxSupportedTransactionVersion\": 1".to_string()
            ))
        );
        assert_eq!(TX_VERSION_REFUSED, -32015);
        assert!(tx_version_refusal(Some(1), None).is_some());
        assert!(tx_version_refusal(Some(0), None).is_some());
        assert_eq!(
            tx_version_refusal(Some(1), Some(MAX_TX_VERSION as u64)),
            None
        );
        assert_eq!(tx_version_refusal(Some(0), Some(0)), None);
        assert_eq!(tx_version_refusal(None, None), None, "legacy, or not found");
    }
}

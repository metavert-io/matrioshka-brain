//! The mandate: what the brain's session key may do with the owner's money.
//!
//! One `Mandate` value describes both halves of the check:
//! - **on chain**, [`crate::ix::add_role`] turns it into the Swig role's
//!   actions, which Swig enforces on every `SignV2`;
//! - **locally**, `mb-signer` loads the same JSON and refuses anything
//!   outside it before signing.
//!
//! ## JSON (`mb-mandate/1`)
//!
//! ```json
//! {
//!   "schema": "mb-mandate/1",
//!   "mode": "swig",
//!   "swig": "<Swig config address>",
//!   "wallet": "<Swig wallet address: holds the funds>",
//!   "role_id": 1,
//!   "session_key": "<the brain's session key>",
//!   "programs": [
//!     {"name": "PumpSwap", "id": "pAMMBay6oceH9fJKBRHGP5D4bD4sWpmSwMn52FMfXEA"},
//!     {"name": "Jupiter", "id": "JUP6LkbZbjS1jKKwapdHNy74zcZ3tLUZoi5QNyVTaV4"}
//!   ],
//!   "window_slots": 216000,
//!   "local_window_secs": 86400,
//!   "sol_out_per_window": 500000000,
//!   "quote_assets": [
//!     {"symbol": "SOL", "mint": "So11111111111111111111111111111111111111112", "decimals": 9, "per_window": 500000000},
//!     {"symbol": "USDC", "mint": "EPjFWdd5AufqSSqeM2qN1xzybapC8G4wEGGkZwyTDt1v", "decimals": 6, "per_window": 75000000}
//!   ]
//! }
//! ```
//!
//! - `mode`: `"swig"` (live: every transaction goes through the Swig role)
//!   or `"direct"` (tests and the twin: the session key trades from its own
//!   address, checked only locally).
//! - `swig`, `wallet`, `role_id`: set once the owner has created the wallet
//!   and the role; `null` before. A `"swig"` mandate without them signs
//!   nothing.
//! - `session_key`: the key the role was granted to; the signer refuses to
//!   run under a mandate for a different key.
//! - `programs`: the role's allowlist (Swig `Program` actions).
//! - `window_slots`: Swig's limit window, in slots (216,000 ≈ 24 h at
//!   400 ms). Swig resets a limit at the first use after the window has
//!   passed, aligned to multiples of the window, so in the worst case two
//!   windows' worth can leave within a little over one window.
//! - `local_window_secs`: the signer's own rolling window (wall clock).
//! - `sol_out_per_window`: lamports that may leave the wallet's own address
//!   per window (Swig `SolRecurringLimit`: transfers, wrapping SOL, rent the
//!   wallet pays).
//! - `quote_assets`: per mint, raw units that may leave the wallet's token
//!   accounts of that mint per window (Swig `TokenRecurringLimit`); a swap's
//!   input is charged here. Amounts are raw (`decimals` is for display).
//! - `tip_accounts`, `max_tip_lamports` (default 1,000,000), and
//!   `max_priority_lamports` (default 2,000,000): the signer's own caps on
//!   what the session key pays per transaction, all tips together and the
//!   priority fee; optional in the JSON. Both count in the day's SOL out
//!   (an exit may go past it by `exit_reserve_lamports`, default 0.06 SOL,
//!   which the owner sets with the brain's `signer.exit_reserve_sol`).
//!
//! ## Who enforces what
//!
//! | Limit | Swig (on chain) | `mb-signer` (local) |
//! |---|---|---|
//! | programs called with the wallet as signer | yes | yes, and every top-level instruction |
//! | lamports out of the wallet per window | yes | yes |
//! | wSOL / USDC out per window | yes | yes, from decoded amounts (PumpSwap max in, Jupiter in amount) |
//! | any other token leaving the wallet | refused unless the role has a limit for its mint | refused unless it goes to the wallet's own accounts |
//! | destinations are the wallet's own accounts | no (limits are by amount, not destination) | yes |
//! | tips and priority fee (paid by the session key) | no | yes, capped per transaction and counted in the SOL out |
//!
//! **Known gap:** Swig charges every token that leaves a wallet token
//! account against a limit for that mint, and refuses the transaction if the
//! role has none. A role with C2's limits can therefore buy a token in a
//! PumpSwap pool but cannot sell it (the base token leaves the wallet's
//! account). See `tests/onchain.rs` (`selling_needs_a_limit_for_the_mint`).

use std::fmt;

use serde::{Deserialize, Serialize};
use solana_address::Address;

use crate::programs;

pub const SCHEMA: &str = "mb-mandate/1";

/// About 24 hours of slots at 400 ms.
pub const DAY_SLOTS: u64 = 216_000;

pub const SOL: u64 = 1_000_000_000;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Mode {
    Swig,
    Direct,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct NamedProgram {
    pub name: String,
    #[serde(with = "addr")]
    pub id: Address,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct QuoteAsset {
    pub symbol: String,
    #[serde(with = "addr")]
    pub mint: Address,
    pub decimals: u8,
    /// Raw units per window.
    pub per_window: u64,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Mandate {
    pub schema: String,
    pub mode: Mode,
    #[serde(with = "opt_addr", default)]
    pub swig: Option<Address>,
    #[serde(with = "opt_addr", default)]
    pub wallet: Option<Address>,
    #[serde(default)]
    pub role_id: Option<u32>,
    #[serde(with = "opt_addr", default)]
    pub session_key: Option<Address>,
    pub programs: Vec<NamedProgram>,
    pub window_slots: u64,
    pub local_window_secs: u64,
    pub sol_out_per_window: u64,
    pub quote_assets: Vec<QuoteAsset>,
    /// Accounts a transaction may tip (base58: Helius's sender, Jito),
    /// paid by the session key outside the Swig wrap and counted in the
    /// day's SOL out. Only the signer enforces this.
    #[serde(default = "default_tip_accounts")]
    pub tip_accounts: Vec<String>,
    /// The most one transaction may pay in tips, all its tips together,
    /// lamports. Only the signer enforces this.
    #[serde(default = "default_max_tip")]
    pub max_tip_lamports: u64,
    /// The largest priority fee one transaction may set (compute-unit price
    /// × limit, rounded up), lamports; paid by the session key and counted
    /// in the day's SOL out. Only the signer enforces this.
    #[serde(default = "default_max_priority")]
    pub max_priority_lamports: u64,
    /// What exits may spend on their own tips and priority fees past
    /// `sol_out_per_window` in one window, lamports (an exit must be able to
    /// close a position on a spent day, but not without bound). Set by the
    /// owner through the brain's `signer.exit_reserve_sol` setting. Only the
    /// signer enforces this.
    #[serde(default = "default_exit_reserve")]
    pub exit_reserve_lamports: u64,
}

/// Helius's sender tip accounts (mainnet, from its docs, December 2026).
pub fn default_tip_accounts() -> Vec<String> {
    [
        "4ACfpUFoaSD9bfPdeu6DBt89gB6ENTeHBXCAi87NhDEE",
        "D2L6yPZ2FmmmTKPgzaMKdhu6EWZcTpLy1Vhx8uvZe7NZ",
        "9bnz4RShgq1hAnLnZbP8kbgBg1kEmcJBYQq3gQbmnSta",
        "5VY91ws6B2hMmBFRsXkoAAdsPHBJwRfBht4DXox3xkwn",
        "2nyhqdwKcJZR2vcqCyrYsaPVdAnFoJjiksCXJ7hfEYgD",
        "2q5pghRs6arqVjRvT5gfgWfWcHWmw1ZuCzphgd5KfWGJ",
        "wyvPkWjVZz1M8fHQnMMCDTQDbkManefNNhweYk5WkcF",
        "3KCKozbAaF75qEU33jtzozcJ29yJuaLJTy2jFdzUY8bT",
        "4vieeGHPYPG2MmyPRcYjdiDmmhN3ww7hsFNap8pVN3Ey",
        "4TQLFNWK8AovT1gFvda5jfw2oJeRMKEmw7aH6MGBJ3or",
    ]
    .iter()
    .map(|s| s.to_string())
    .collect()
}

/// 0.001 SOL: Helius's sender minimum.
pub fn default_max_tip() -> u64 {
    1_000_000
}

/// 0.002 SOL. The live executor's limit is 161,000 compute units for a
/// PumpSwap route and 561,000 with a Jupiter hop (`mb-chain`'s
/// `ComputeUnits`); at the core's default bid (200,000 micro-lamports per
/// unit) they cost 32,200 and 112,200 lamports, and this cap still lets the
/// bid rise to about 12.4M (PumpSwap) or 3.5M (with a hop) micro-lamports
/// per unit before the signer refuses.
pub fn default_max_priority() -> u64 {
    2_000_000
}

/// 0.06 SOL: 20 exits at the default tip and priority caps.
pub fn default_exit_reserve() -> u64 {
    60_000_000
}

#[derive(Debug, thiserror::Error, PartialEq, Eq)]
pub enum MandateError {
    #[error("schema is {0:?}, expected {SCHEMA:?}")]
    Schema(String),
    #[error("no programs allowed")]
    NoPrograms,
    #[error("program {0} listed twice")]
    DuplicateProgram(String),
    #[error("quote mint {0} listed twice")]
    DuplicateMint(String),
    #[error("window_slots must be positive")]
    ZeroWindow,
    #[error("local_window_secs must be positive")]
    ZeroLocalWindow,
    #[error("wallet {wallet} is not the wallet address of Swig config {swig}")]
    WalletMismatch { swig: String, wallet: String },
    #[error("a swig mandate needs swig, wallet and role_id together (or none of them)")]
    Incomplete,
    #[error("{0}")]
    Json(String),
}

impl Mandate {
    /// C2 as approved: PumpSwap, Jupiter, Token, Token-2022, Associated
    /// Token, Compute Budget and System; 0.5 SOL out per day; SOL and USDC
    /// as the quote assets. USDC's daily amount (75 USDC) is the owner's to
    /// set when signing; it is not part of C2's wording.
    pub fn c2_default() -> Self {
        let p = |name: &str, id: Address| NamedProgram {
            name: name.into(),
            id,
        };
        Self {
            schema: SCHEMA.into(),
            mode: Mode::Swig,
            swig: None,
            wallet: None,
            role_id: None,
            session_key: None,
            programs: vec![
                p("PumpSwap", programs::PUMPSWAP),
                p("Jupiter", programs::JUPITER),
                p("Token", programs::TOKEN),
                p("Token-2022", programs::TOKEN_2022),
                p("Associated Token", programs::ASSOCIATED_TOKEN),
                p("Compute Budget", programs::COMPUTE_BUDGET),
                p("System", programs::SYSTEM),
            ],
            window_slots: DAY_SLOTS,
            local_window_secs: 86_400,
            sol_out_per_window: SOL / 2,
            tip_accounts: default_tip_accounts(),
            max_tip_lamports: default_max_tip(),
            max_priority_lamports: default_max_priority(),
            exit_reserve_lamports: default_exit_reserve(),
            quote_assets: vec![
                QuoteAsset {
                    symbol: "SOL".into(),
                    mint: programs::WSOL_MINT,
                    decimals: 9,
                    per_window: SOL / 2,
                },
                QuoteAsset {
                    symbol: "USDC".into(),
                    mint: programs::USDC_MINT,
                    decimals: 6,
                    per_window: 75_000_000,
                },
            ],
        }
    }

    /// The same limits with a different SOL amount per window (the wSOL
    /// limit follows it).
    pub fn with_sol_per_window(mut self, lamports: u64) -> Self {
        self.sol_out_per_window = lamports;
        for q in &mut self.quote_assets {
            if q.mint == programs::WSOL_MINT {
                q.per_window = lamports;
            }
        }
        self
    }

    pub fn allows_program(&self, id: &Address) -> bool {
        self.programs.iter().any(|p| &p.id == id)
    }

    pub fn quote(&self, mint: &Address) -> Option<&QuoteAsset> {
        self.quote_assets.iter().find(|q| &q.mint == mint)
    }

    pub fn validate(&self) -> Result<(), MandateError> {
        if self.schema != SCHEMA {
            return Err(MandateError::Schema(self.schema.clone()));
        }
        if self.programs.is_empty() {
            return Err(MandateError::NoPrograms);
        }
        for (i, p) in self.programs.iter().enumerate() {
            if self.programs[..i].iter().any(|q| q.id == p.id) {
                return Err(MandateError::DuplicateProgram(p.id.to_string()));
            }
        }
        for (i, q) in self.quote_assets.iter().enumerate() {
            if self.quote_assets[..i].iter().any(|r| r.mint == q.mint) {
                return Err(MandateError::DuplicateMint(q.mint.to_string()));
            }
        }
        if self.window_slots == 0 {
            return Err(MandateError::ZeroWindow);
        }
        if self.local_window_secs == 0 {
            return Err(MandateError::ZeroLocalWindow);
        }
        match (self.swig, self.wallet, self.role_id) {
            (None, None, None) => {}
            (Some(s), Some(w), Some(_)) => {
                if crate::ix::wallet_address(&s).0 != w {
                    return Err(MandateError::WalletMismatch {
                        swig: s.to_string(),
                        wallet: w.to_string(),
                    });
                }
            }
            _ => return Err(MandateError::Incomplete),
        }
        Ok(())
    }

    pub fn to_json(&self) -> String {
        serde_json::to_string_pretty(self).expect("mandate serializes")
    }

    pub fn from_json(s: &str) -> Result<Self, MandateError> {
        let m: Self = serde_json::from_str(s).map_err(|e| MandateError::Json(e.to_string()))?;
        m.validate()?;
        Ok(m)
    }
}

impl fmt::Display for Mandate {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "{} programs, {} lamports out per {} slots",
            self.programs.len(),
            self.sol_out_per_window,
            self.window_slots
        )
    }
}

mod addr {
    use serde::{Deserialize, Deserializer, Serializer};
    use solana_address::Address;

    pub fn serialize<S: Serializer>(a: &Address, s: S) -> Result<S::Ok, S::Error> {
        s.serialize_str(&a.to_string())
    }

    pub fn deserialize<'de, D: Deserializer<'de>>(d: D) -> Result<Address, D::Error> {
        let s = String::deserialize(d)?;
        s.parse()
            .map_err(|_| serde::de::Error::custom(format!("bad address {s}")))
    }
}

mod opt_addr {
    use serde::{Deserialize, Deserializer, Serializer};
    use solana_address::Address;

    pub fn serialize<S: Serializer>(a: &Option<Address>, s: S) -> Result<S::Ok, S::Error> {
        match a {
            Some(a) => s.serialize_str(&a.to_string()),
            None => s.serialize_none(),
        }
    }

    pub fn deserialize<'de, D: Deserializer<'de>>(d: D) -> Result<Option<Address>, D::Error> {
        let s = Option::<String>::deserialize(d)?;
        s.map(|s| {
            s.parse()
                .map_err(|_| serde::de::Error::custom(format!("bad address {s}")))
        })
        .transpose()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ix::SwigWallet;

    #[test]
    fn c2_round_trips_through_json() {
        let m = Mandate::c2_default();
        m.validate().unwrap();
        let j = m.to_json();
        assert!(j.contains("\"schema\": \"mb-mandate/1\""));
        assert!(j.contains("pAMMBay6oceH9fJKBRHGP5D4bD4sWpmSwMn52FMfXEA"));
        assert_eq!(Mandate::from_json(&j).unwrap(), m);
        assert_eq!(m.sol_out_per_window, 500_000_000);
        assert_eq!(m.programs.len(), 7);
    }

    #[test]
    fn the_documented_example_parses() {
        // The JSON in this module's doc, with real addresses filled in.
        let s = SwigWallet::new([3; 32]);
        let doc = include_str!("mandate.rs");
        let start = doc.find("//! ```json").unwrap();
        let end = start + doc[start..].find("//! ```\n").unwrap();
        let json: String = doc[start..end]
            .lines()
            .skip(1)
            .map(|l| l.trim_start_matches("//!"))
            .collect::<Vec<_>>()
            .join("\n")
            .replace("<Swig config address>", &s.config.to_string())
            .replace(
                "<Swig wallet address: holds the funds>",
                &s.wallet.to_string(),
            )
            .replace(
                "<the brain's session key>",
                &Address::new_from_array([4; 32]).to_string(),
            );
        let m = Mandate::from_json(&json).unwrap();
        assert_eq!(m.role_id, Some(1));
        assert_eq!(m.quote_assets.len(), 2);
        // Mandates written before the signer's own caps still parse, with
        // the defaults.
        assert!(!json.contains("max_priority_lamports"));
        assert_eq!(m.max_tip_lamports, default_max_tip());
        assert_eq!(m.max_priority_lamports, 2_000_000);
        assert_eq!(m.exit_reserve_lamports, 60_000_000);
    }

    #[test]
    fn validation() {
        let mut m = Mandate::c2_default();
        m.programs.push(m.programs[0].clone());
        assert!(matches!(
            m.validate(),
            Err(MandateError::DuplicateProgram(_))
        ));
        let mut m = Mandate::c2_default();
        m.window_slots = 0;
        assert_eq!(m.validate(), Err(MandateError::ZeroWindow));
        let mut m = Mandate::c2_default();
        m.swig = Some(SwigWallet::new([1; 32]).config);
        assert_eq!(m.validate(), Err(MandateError::Incomplete));
        m.wallet = Some(SwigWallet::new([2; 32]).wallet);
        m.role_id = Some(1);
        assert!(matches!(
            m.validate(),
            Err(MandateError::WalletMismatch { .. })
        ));
        m.wallet = Some(SwigWallet::new([1; 32]).wallet);
        m.validate().unwrap();
        let mut m = Mandate::c2_default();
        m.schema = "x".into();
        assert!(Mandate::from_json(&m.to_json()).is_err());
    }

    #[test]
    fn sol_amount_moves_the_wsol_limit_too() {
        let m = Mandate::c2_default().with_sol_per_window(SOL);
        assert_eq!(m.sol_out_per_window, SOL);
        assert_eq!(m.quote(&programs::WSOL_MINT).unwrap().per_window, SOL);
        assert_eq!(
            m.quote(&programs::USDC_MINT).unwrap().per_window,
            75_000_000
        );
    }
}

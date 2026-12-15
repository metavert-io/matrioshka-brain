//! Recorded mainnet data that agrees with itself: CoinGecko's row for the
//! PumpSwap pool `uGJxym…` (Jellykit / SOL), the pool's account (its base
//! mint and vaults), and a sell in that pool whose event carries its fee
//! rates. Plus builders for accounts the tests change.

use base64::Engine as _;
use mb_types::Pubkey;
use serde_json::{Value, json};

pub const POOL: &str = "uGJxymSRLaYrFMk2PKM4x9Q2oCFmYt3cKaQDvtcjwBU";
pub const BASE_MINT: &str = "As3rxG4S3zAfWiKfxdJmZNP2YERkif94yio9MZ7Jpump";
pub const QUOTE_MINT: &str = "So11111111111111111111111111111111111111112";
pub const BASE_VAULT: &str = "FXrwfaB8npGWmqSjoyKdEJ3A8GpVDmcmHCssjyDJRYiw";
pub const QUOTE_VAULT: &str = "FJ1UkfF8S5nfhqG8E9gG9pZ3eXmKqx3y81AyVVvgTn7Q";
/// The fixture pool's virtual quote reserves.
pub const VIRTUAL_QUOTE: i128 = 18_494_286_432;
pub const TOKEN_PROGRAM: &str = "TokenkegQfeZyiNwAJbNbGKPFXCWuBvf9Ss623VQ5DA";
pub const PUMPSWAP_PROGRAM: &str = "pAMMBay6oceH9fJKBRHGP5D4bD4sWpmSwMn52FMfXEA";
/// Fee rates in the sell event (bps): LP, protocol, creator.
pub const SELL_FEES_BPS: (u64, u64, u64) = (20, 5, 90);

const POOL_B64: &str = include_str!("../../perceive/tests/fixtures/pumpswap_pool.b64");
const SELL_HEX: &str = include_str!("../../perceive/tests/fixtures/pumpswap_sell_event.hex");
const MEGAFILTER: &str = include_str!("../../perceive/tests/fixtures/megafilter.json");

/// The pool's account as read on mainnet.
pub fn pool_account() -> Vec<u8> {
    base64::engine::general_purpose::STANDARD
        .decode(POOL_B64.trim())
        .expect("pool fixture")
}

/// The pool's account with other virtual quote reserves.
pub fn pool_account_with_virtual(v: i128) -> Vec<u8> {
    let mut d = pool_account();
    d[245..261].copy_from_slice(&v.to_le_bytes());
    d
}

/// A PumpSwap pool account (the fields the brain reads).
pub fn pump_pool(
    base_mint: &str,
    quote_mint: &str,
    base_vault: &str,
    quote_vault: &str,
    virtual_quote: i128,
) -> Vec<u8> {
    let mut d = vec![0u8; 300];
    d[0..8].copy_from_slice(&[0xf1, 0x9a, 0x6d, 0x04, 0x11, 0xb1, 0x6d, 0xbc]);
    let key = |s: &str| s.parse::<Pubkey>().expect("a pubkey").0;
    d[11..43].copy_from_slice(&key(TOKEN_PROGRAM));
    d[43..75].copy_from_slice(&key(base_mint));
    d[75..107].copy_from_slice(&key(quote_mint));
    d[107..139].copy_from_slice(&key(TOKEN_PROGRAM));
    d[139..171].copy_from_slice(&key(base_vault));
    d[171..203].copy_from_slice(&key(quote_vault));
    d[203..211].copy_from_slice(&1_000_000u64.to_le_bytes());
    d[245..261].copy_from_slice(&virtual_quote.to_le_bytes());
    d
}

/// An SPL token account holding `amount` (raw units).
pub fn token_account(amount: u64) -> Vec<u8> {
    let mut d = vec![0u8; 165];
    d[64..72].copy_from_slice(&amount.to_le_bytes());
    d[108] = 1; // initialized
    d
}

/// The sell event's bytes (an Anchor self-CPI log).
pub fn sell_event() -> Vec<u8> {
    let s = SELL_HEX.trim();
    (0..s.len())
        .step_by(2)
        .map(|i| u8::from_str_radix(&s[i..i + 2], 16).expect("hex"))
        .collect()
}

/// A `getTransaction` result (json encoding) whose inner instructions hold
/// the sell event, after an unrelated instruction.
pub fn swap_transaction() -> Value {
    json!({
        "slot": 1,
        "blockTime": 1_764_700_000,
        "meta": {
            "err": null,
            "innerInstructions": [{
                "index": 2,
                "instructions": [
                    { "programIdIndex": 5, "data": "3Bxs4h24hBtQy9rw" },
                    { "programIdIndex": 6, "data": bs58::encode(sell_event()).into_string() },
                ],
            }],
        },
        "transaction": { "signatures": ["smoke-sell"] },
    })
}

/// A transaction with no swap event in it.
pub fn other_transaction() -> Value {
    json!({
        "slot": 1,
        "meta": { "err": null, "innerInstructions": [] },
        "transaction": { "signatures": ["smoke-other"] },
    })
}

/// A megafilter response listing only the fixture pool, with its tokens.
pub fn megafilter_one_pool() -> Value {
    let mut v: Value = serde_json::from_str(MEGAFILTER).expect("megafilter fixture");
    let first = v["data"][0].clone();
    assert_eq!(first["attributes"]["address"], POOL);
    let ids: Vec<Value> = ["base_token", "quote_token", "dex"]
        .iter()
        .map(|k| first["relationships"][k]["data"]["id"].clone())
        .collect();
    let included: Vec<Value> = v["included"]
        .as_array()
        .into_iter()
        .flatten()
        .filter(|i| ids.contains(&i["id"]))
        .cloned()
        .collect();
    v["data"] = json!([first]);
    v["included"] = json!(included);
    v
}

/// USDC's mint.
pub const USDC_MINT: &str = "EPjFWdd5AufqSSqeM2qN1xzybapC8G4wEGGkZwyTDt1v";

/// A deterministic Solana-style address (base58 of 32 bytes) from a seed.
pub fn address(seed: &str) -> String {
    let mut out = [0u8; 32];
    for (i, chunk) in out.chunks_mut(8).enumerate() {
        // FNV-1a over the seed, salted with the chunk number.
        let mut h: u64 = 0xcbf2_9ce4_8422_2325 ^ i as u64;
        for b in seed.bytes() {
            h ^= b as u64;
            h = h.wrapping_mul(0x0100_0000_01b3);
        }
        chunk.copy_from_slice(&h.to_le_bytes());
    }
    bs58::encode(out).into_string()
}

/// A pool as CoinGecko lists it (JSON:API), for synthetic responses.
pub struct SynthPool<'a> {
    pub address: String,
    pub dex: &'a str,
    pub base_mint: &'a str,
    pub quote_mint: &'a str,
    pub reserve_usd: f64,
    pub volume_h24_usd: f64,
    pub buyers_h24: u32,
    pub sellers_h24: u32,
    pub created_at: &'a str,
    /// Reported only by the single-pool and pools/multi endpoints.
    pub locked_pct: Option<f64>,
}

impl SynthPool<'_> {
    pub fn json(&self) -> Value {
        let tx = |b: u32, s: u32| json!({"buys": b * 3, "sells": s * 3, "buyers": b, "sellers": s});
        let mut a = json!({
            "address": self.address,
            "name": "SYN / SOL",
            "pool_created_at": self.created_at,
            "base_token_price_usd": "0.001",
            "quote_token_price_usd": "150.0",
            "base_token_price_quote_token": "0.0000066",
            "reserve_in_usd": format!("{}", self.reserve_usd),
            "fdv_usd": "1000000",
            "market_cap_usd": null,
            "price_change_percentage": {"m5": "0", "h1": "1.5", "h24": "4"},
            "transactions": {
                "m5": tx(1, 1),
                "h1": tx(self.buyers_h24 / 24 + 1, self.sellers_h24 / 24 + 1),
                "h24": tx(self.buyers_h24, self.sellers_h24),
            },
            "volume_usd": {
                "m5": "10",
                "h1": format!("{}", self.volume_h24_usd / 24.0),
                "h24": format!("{}", self.volume_h24_usd),
            },
        });
        if let Some(l) = self.locked_pct {
            a["locked_liquidity_percentage"] = json!(format!("{l}"));
        }
        json!({
            "id": format!("solana_{}", self.address),
            "type": "pool",
            "attributes": a,
            "relationships": {
                "base_token": {"data": {"id": format!("solana_{}", self.base_mint), "type": "token"}},
                "quote_token": {"data": {"id": format!("solana_{}", self.quote_mint), "type": "token"}},
                "dex": {"data": {"id": self.dex, "type": "dex"}},
            },
        })
    }
}

/// The pools the fake CoinGecko lists for a token it has no recorded data
/// for, busiest first: two PumpSwap pools against SOL, a deeper but quieter
/// Raydium pool, and a small Meteora DAMM v2 pool against USDC.
pub fn synthetic_token_pools(mint: &str) -> Vec<Value> {
    let p = |i: usize, dex: &'static str, quote: &'static str, r: f64, v: f64, b: u32| {
        SynthPool {
            address: address(&format!("{mint}/{i}")),
            dex,
            base_mint: mint,
            quote_mint: quote,
            reserve_usd: r,
            volume_h24_usd: v,
            buyers_h24: b,
            sellers_h24: b * 4 / 5,
            created_at: "2026-11-20T00:00:00Z",
            locked_pct: None,
        }
        .json()
    };
    vec![
        p(0, "pumpswap", QUOTE_MINT, 80_000.0, 400_000.0, 900),
        p(1, "pumpswap", QUOTE_MINT, 30_000.0, 60_000.0, 200),
        p(2, "raydium", QUOTE_MINT, 120_000.0, 90_000.0, 150),
        p(3, "meteora-damm-v2", USDC_MINT, 10_000.0, 5_000.0, 20),
    ]
}

/// Tokens (JSON:API `included` items) for `mints`.
pub fn token_items(mints: &[&str]) -> Vec<Value> {
    mints
        .iter()
        .map(|m| {
            json!({
                "id": format!("solana_{m}"),
                "type": "token",
                "attributes": {
                    "address": m, "symbol": "SYN", "name": "Synthetic",
                    "decimals": if *m == QUOTE_MINT { 9 } else { 6 },
                },
            })
        })
        .collect()
}

/// A PumpSwap `GlobalConfig` account: every field zero (fee recipients the
/// default address), long enough for every field the live adapter reads.
pub fn pumpswap_global_config() -> Vec<u8> {
    vec![0u8; 1_000]
}

/// A mint account (82 bytes; 6 decimals).
pub fn mint_account() -> Vec<u8> {
    let mut d = vec![0u8; 82];
    d[44] = 6;
    d[45] = 1; // initialized
    d
}

/// An SPL token account of `mint` owned by `owner`, holding `amount`.
pub fn token_account_of(mint: &str, owner: &str, amount: u64) -> Vec<u8> {
    let key = |s: &str| s.parse::<Pubkey>().expect("a pubkey").0;
    let mut d = token_account(amount);
    d[0..32].copy_from_slice(&key(mint));
    d[32..64].copy_from_slice(&key(owner));
    d
}

/// A PumpSwap buy or sell event as its self-CPI inner instruction carries
/// it (the fields the live adapter reads): base amount, the quote with the
/// LP fee (`quote_amount_in_with_lp_fee` for a buy,
/// `quote_amount_out_without_lp_fee` for a sell), and the LP, protocol and
/// creator fees.
pub fn swap_event(
    buy: bool,
    base: u64,
    quote_with_lp: u64,
    lp: u64,
    protocol: u64,
    creator: u64,
) -> Vec<u8> {
    let mut d = vec![0u8; 445];
    let put = |d: &mut Vec<u8>, o: usize, x: u64| d[o..o + 8].copy_from_slice(&x.to_le_bytes());
    put(&mut d, 8, base);
    put(&mut d, 9 * 8, lp);
    put(&mut d, 11 * 8, protocol);
    put(&mut d, 12 * 8, quote_with_lp);
    put(&mut d, 14 * 8 + 7 * 32 + 8, creator);
    let mut out = vec![0xe4, 0x45, 0xa5, 0x2e, 0x51, 0xcb, 0x9a, 0x1d];
    out.extend(if buy {
        [103, 244, 82, 31, 44, 245, 119, 119]
    } else {
        [62, 47, 55, 10, 165, 3, 220, 42]
    });
    out.extend(d);
    out
}

/// A `simulateTransaction` value that succeeds with `event` in its inner
/// instructions (base58, as a node returns an instruction it can't parse),
/// `units` compute units, and `accounts` (each a token account's bytes, or
/// None) as they'd be after it.
pub fn simulation_ok(event: &[u8], units: u64, accounts: &[Option<Vec<u8>>]) -> Value {
    json!({
        "err": null,
        "logs": ["Program pAMMBay6oceH9fJKBRHGP5D4bD4sWpmSwMn52FMfXEA invoke [1]",
                 "Program pAMMBay6oceH9fJKBRHGP5D4bD4sWpmSwMn52FMfXEA success"],
        "unitsConsumed": units,
        "accounts": accounts.iter().map(|a| match a {
            Some(d) => json!({
                "owner": TOKEN_PROGRAM, "lamports": 2_039_280u64, "executable": false,
                "rentEpoch": u64::MAX, "space": d.len(),
                "data": [base64::engine::general_purpose::STANDARD.encode(d), "base64"],
            }),
            None => Value::Null,
        }).collect::<Vec<_>>(),
        "innerInstructions": [{"index": 4, "instructions": [
            {"programId": PUMPSWAP_PROGRAM, "accounts": [], "stackHeight": 3,
             "data": bs58::encode(event).into_string()}
        ]}],
        "returnData": null,
    })
}

/// A `simulateTransaction` value that fails with the Anchor error `name`
/// (number `code`) at instruction `index`.
pub fn simulation_failed(index: u8, name: &str, code: u32, units: u64, n_accounts: usize) -> Value {
    json!({
        "err": {"InstructionError": [index, {"Custom": code}]},
        "logs": [
            "Program pAMMBay6oceH9fJKBRHGP5D4bD4sWpmSwMn52FMfXEA invoke [1]",
            format!("Program log: AnchorError occurred. Error Code: {name}. Error Number: {code}. Error Message: x."),
            "Program pAMMBay6oceH9fJKBRHGP5D4bD4sWpmSwMn52FMfXEA failed: custom program error",
        ],
        "unitsConsumed": units,
        "accounts": vec![Value::Null; n_accounts],
        "innerInstructions": [],
        "returnData": null,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn synthetic_addresses_are_stable_pubkeys() {
        let a = address("x/0");
        assert_eq!(a, address("x/0"));
        assert_ne!(a, address("x/1"));
        assert!(a.parse::<Pubkey>().is_ok());
    }

    #[test]
    fn the_fixtures_agree_with_each_other() {
        let d = pool_account();
        assert_eq!(&d[43..75], &BASE_MINT.parse::<Pubkey>().unwrap().0);
        assert_eq!(&d[139..171], &BASE_VAULT.parse::<Pubkey>().unwrap().0);
        assert_eq!(&d[171..203], &QUOTE_VAULT.parse::<Pubkey>().unwrap().0);
        assert_eq!(
            i128::from_le_bytes(d[245..261].try_into().unwrap()),
            VIRTUAL_QUOTE
        );
        let v = megafilter_one_pool();
        assert_eq!(v["data"].as_array().unwrap().len(), 1);
        assert_eq!(v["included"].as_array().unwrap().len(), 3);
        // The event names the pool CoinGecko lists.
        let pool_in_event = &sell_event()[16..];
        assert!(
            pool_in_event
                .windows(32)
                .any(|w| w == POOL.parse::<Pubkey>().unwrap().0)
        );
    }
}

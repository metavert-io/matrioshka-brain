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

const V1_TX: &str = include_str!("../fixtures/v1-tx-38h8nMuJ.json");

/// The recorded version-1 transaction (SIMD-0385) in `fixtures/` (its
/// provenance in its `what`): mainnet's `getTransaction` answer (JSON
/// encoding) for a buy of a pump.fun coin on its bonding curve, routed
/// through DFlow. Its message has a `transactionConfig` and no lookup
/// tables; asked with `maxSupportedTransactionVersion` 0 a node refuses it.
pub const V1_SIGNATURE: &str =
    "38h8nMuJ96wvGeR1pexonq7LxuwykMVEGWEuNUpqqUQF97447GXbcpGSoyWw3YAsBMNzJrMqZgTvAoB8SsveJRj7";
pub const V1_SLOT: u64 = 483_927_909;
pub const V1_BLOCK_TIME: i64 = 1_797_797_060;
/// The coin bought, the wallet that bought it (the second signer; the
/// first pays the fee) and how much it got (raw), from the curve's owner.
pub const V1_MINT: &str = "7iQ3TRWz69vrfKCaeFGW8syiCxxucBhqyN2CDiHCpump";
pub const V1_FEE_PAYER: &str = "AgmLJBMDCqWynYnQiPCuj9ewsNNsBJXyzoUhD9LJzN51";
pub const V1_BUYER: &str = "5AqFhRZjNxvh36V1g16e34K9XrDg66uhYCzaAB2sQr5R";
pub const V1_BOUGHT: i128 = 5_715_822_403_353;
pub const V1_CURVE: &str = "HA4XsnyqEtJjsAHb46TDdKk3U29AAzgCCFKHtD3yxaWB";

/// [`V1_SIGNATURE`]'s `getTransaction` result.
pub fn v1_transaction() -> Value {
    let v: Value = serde_json::from_str(V1_TX).expect("v1 fixture");
    v["result"].clone()
}

/// The `transactionConfig` a version-1 message carries in JSON (the
/// recorded one's).
pub fn v1_config() -> Value {
    v1_transaction()["transaction"]["message"]["transactionConfig"].clone()
}

/// A legacy or v0 `getTransaction` answer (json encoding) as the same
/// transaction sent as version 1 would read: `version` 1, a
/// `transactionConfig` in the message and no lookup tables. A v1 message
/// holds every account in its own keys, laid out as any message's are
/// (signed, then unsigned writable, then unsigned read-only, with the
/// header counting each part), so the addresses a table loaded move in
/// among them: the writable ones after the static unsigned writable keys,
/// the read-only ones last, and the header's read-only unsigned count grows
/// by those. Every index into the keys (instructions, inner instructions,
/// token balances) is remapped and the SOL balances reordered to match;
/// nothing else changes. A message without a header counts every unsigned
/// key as writable.
pub fn as_version_1(tx: &Value) -> Value {
    let mut v = tx.clone();
    v["version"] = json!(1);
    let loaded = |p: &str| {
        tx["meta"]["loadedAddresses"][p]
            .as_array()
            .cloned()
            .unwrap_or_default()
    };
    let (lw, lr) = (loaded("writable"), loaded("readonly"));
    let m = &tx["transaction"]["message"];
    let n = m["accountKeys"].as_array().map_or(0, Vec::len);
    let ro = (m["header"]["numReadonlyUnsignedAccounts"]
        .as_u64()
        .unwrap_or(0) as usize)
        .min(n);
    // Static keys before `cut` keep their place; the static read-only
    // unsigned ones move past the loaded writable ones, which move in
    // before them; the loaded read-only ones stay last.
    let cut = n - ro;
    let at = |i: u64| -> u64 {
        let i = i as usize;
        let j = if i < cut {
            i
        } else if i < n {
            i + lw.len()
        } else if i < n + lw.len() {
            i - n + cut
        } else {
            i
        };
        j as u64
    };
    if let Some(mm) = v
        .pointer_mut("/transaction/message")
        .and_then(Value::as_object_mut)
    {
        mm.remove("addressTableLookups");
        mm.insert("transactionConfig".into(), v1_config());
        if let Some(keys) = mm.get_mut("accountKeys").and_then(Value::as_array_mut) {
            let tail = keys.split_off(cut.min(keys.len()));
            keys.extend(lw.iter().cloned());
            keys.extend(tail);
            keys.extend(lr.iter().cloned());
        }
        if let Some(h) = mm.get_mut("header").and_then(Value::as_object_mut) {
            h.insert("numReadonlyUnsignedAccounts".into(), json!(ro + lr.len()));
        }
        remap_instructions(mm.get_mut("instructions"), &at);
    }
    if let Some(inner) = v
        .pointer_mut("/meta/innerInstructions")
        .and_then(Value::as_array_mut)
    {
        for ii in inner {
            remap_instructions(ii.get_mut("instructions"), &at);
        }
    }
    for side in ["/meta/preTokenBalances", "/meta/postTokenBalances"] {
        for b in v
            .pointer_mut(side)
            .and_then(Value::as_array_mut)
            .into_iter()
            .flatten()
        {
            if let Some(i) = b["accountIndex"].as_u64() {
                b["accountIndex"] = json!(at(i));
            }
        }
    }
    let total = n + lw.len() + lr.len();
    for side in ["/meta/preBalances", "/meta/postBalances"] {
        if let Some(bal) = v
            .pointer_mut(side)
            .and_then(Value::as_array_mut)
            .filter(|b| b.len() == total)
        {
            let old = std::mem::take(bal);
            let mut out = vec![Value::Null; total];
            for (i, x) in old.into_iter().enumerate() {
                out[at(i as u64) as usize] = x;
            }
            *bal = out;
        }
    }
    if v["meta"]["loadedAddresses"].is_object() {
        v["meta"]["loadedAddresses"] = json!({"writable": [], "readonly": []});
    }
    v
}

/// Remaps the key indexes of instructions (json encoding).
fn remap_instructions(ixs: Option<&mut Value>, at: &impl Fn(u64) -> u64) {
    for ix in ixs.and_then(Value::as_array_mut).into_iter().flatten() {
        if let Some(p) = ix["programIdIndex"].as_u64() {
            ix["programIdIndex"] = json!(at(p));
        }
        for a in ix
            .get_mut("accounts")
            .and_then(Value::as_array_mut)
            .into_iter()
            .flatten()
        {
            if let Some(i) = a.as_u64() {
                *a = json!(at(i));
            }
        }
    }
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

    #[test]
    fn the_v1_fixture_is_what_its_constants_say() {
        let v = v1_transaction();
        assert_eq!(v["version"], 1);
        assert_eq!(v["slot"], V1_SLOT);
        assert_eq!(v["blockTime"], V1_BLOCK_TIME);
        assert!(v["meta"]["err"].is_null());
        let m = &v["transaction"]["message"];
        assert_eq!(v["transaction"]["signatures"][0], V1_SIGNATURE);
        assert!(m["transactionConfig"].is_object());
        assert!(m.get("addressTableLookups").is_none());
        assert_eq!(m["accountKeys"][0], V1_FEE_PAYER);
        assert_eq!(m["accountKeys"][1], V1_BUYER);
        let got = |side: &str, owner: &str| -> i128 {
            v["meta"][side]
                .as_array()
                .unwrap()
                .iter()
                .filter(|b| b["mint"] == V1_MINT && b["owner"] == owner)
                .map(|b| {
                    b["uiTokenAmount"]["amount"]
                        .as_str()
                        .unwrap()
                        .parse::<i128>()
                        .unwrap()
                })
                .sum()
        };
        let delta = |owner| got("postTokenBalances", owner) - got("preTokenBalances", owner);
        assert_eq!(delta(V1_BUYER), V1_BOUGHT);
        assert_eq!(delta(V1_CURVE), -V1_BOUGHT);
    }

    /// The keys as indexes count them: the message's, then the loaded
    /// writable and read-only addresses.
    fn all_keys(tx: &Value) -> Vec<String> {
        let s = |v: &Value| -> Vec<String> {
            v.as_array()
                .into_iter()
                .flatten()
                .map(|k| k.as_str().unwrap().to_string())
                .collect()
        };
        let mut k = s(&tx["transaction"]["message"]["accountKeys"]);
        k.extend(s(&tx["meta"]["loadedAddresses"]["writable"]));
        k.extend(s(&tx["meta"]["loadedAddresses"]["readonly"]));
        k
    }

    /// Each key's (signer, writable): from the header for the message's
    /// keys, from their part of the lookup for loaded ones.
    fn roles(tx: &Value) -> std::collections::BTreeMap<String, (bool, bool)> {
        let m = &tx["transaction"]["message"];
        let h = |f: &str| m["header"][f].as_u64().unwrap() as usize;
        let (sig, ro_s, ro_u) = (
            h("numRequiredSignatures"),
            h("numReadonlySignedAccounts"),
            h("numReadonlyUnsignedAccounts"),
        );
        let n = m["accountKeys"].as_array().unwrap().len();
        let mut out = std::collections::BTreeMap::new();
        for (i, k) in all_keys(tx).into_iter().enumerate() {
            let role = if i < sig {
                (true, i < sig - ro_s)
            } else if i < n {
                (false, i < n - ro_u)
            } else {
                let w = tx["meta"]["loadedAddresses"]["writable"]
                    .as_array()
                    .unwrap()
                    .iter()
                    .any(|x| x == k.as_str());
                (false, w)
            };
            out.insert(k, role);
        }
        out
    }

    /// Everything the indexes point at, by name: each instruction's
    /// program and accounts (outer, then inner), each token balance's key,
    /// each key's SOL before and after.
    fn resolved(tx: &Value) -> Value {
        let keys = all_keys(tx);
        let name = |i: &Value| keys[i.as_u64().unwrap() as usize].clone();
        let ixs = |v: &Value| -> Vec<Value> {
            v.as_array()
                .into_iter()
                .flatten()
                .map(|ix| {
                    json!([
                        name(&ix["programIdIndex"]),
                        ix["accounts"]
                            .as_array()
                            .unwrap()
                            .iter()
                            .map(name)
                            .collect::<Vec<_>>(),
                        ix["data"]
                    ])
                })
                .collect()
        };
        let inner: Vec<Value> = tx["meta"]["innerInstructions"]
            .as_array()
            .into_iter()
            .flatten()
            .map(|ii| json!([ii["index"], ixs(&ii["instructions"])]))
            .collect();
        let tokens = |side: &str| -> Vec<Value> {
            tx["meta"][side]
                .as_array()
                .into_iter()
                .flatten()
                .map(|b| {
                    json!([
                        name(&b["accountIndex"]),
                        b["owner"],
                        b["uiTokenAmount"]["amount"]
                    ])
                })
                .collect()
        };
        let sol = |side: &str| -> std::collections::BTreeMap<String, Value> {
            keys.iter()
                .cloned()
                .zip(tx["meta"][side].as_array().cloned().unwrap_or_default())
                .collect()
        };
        json!({
            "instructions": ixs(&tx["transaction"]["message"]["instructions"]),
            "inner": inner,
            "pre_tokens": tokens("preTokenBalances"),
            "post_tokens": tokens("postTokenBalances"),
            "pre": sol("preBalances"),
            "post": sol("postBalances"),
        })
    }

    /// The v1 twin is a valid message: its header counts its keys' parts
    /// (every key keeps its signer and writable role), and every index
    /// still points at the same key.
    fn same_transaction(v0: &Value, v1: &Value) {
        assert_eq!(v1["version"], 1);
        let m = &v1["transaction"]["message"];
        assert!(m.get("addressTableLookups").is_none());
        assert_eq!(m["transactionConfig"], v1_config());
        assert_eq!(
            v1["meta"]["loadedAddresses"],
            json!({"writable": [], "readonly": []})
        );
        assert_eq!(all_keys(v1).len(), all_keys(v0).len());
        assert_eq!(roles(v1), roles(v0));
        assert_eq!(resolved(v1), resolved(v0));
        assert_eq!(
            m["header"]["numRequiredSignatures"],
            v0["transaction"]["message"]["header"]["numRequiredSignatures"]
        );
    }

    #[test]
    fn a_v0_answer_reads_as_its_v1_twin() {
        // Signed writable, signed read-only, unsigned writable, unsigned
        // read-only; two loaded writable addresses and one read-only.
        let v0 = json!({
            "version": 0, "slot": 5,
            "transaction": {"signatures": ["s", "s2"], "message": {
                "header": {"numRequiredSignatures": 2, "numReadonlySignedAccounts": 1, "numReadonlyUnsignedAccounts": 1},
                "accountKeys": ["payer", "cosigner", "a", "prog"],
                "addressTableLookups": [{"accountKey": "t", "writableIndexes": [0, 1], "readonlyIndexes": [2]}],
                "instructions": [{"programIdIndex": 3, "accounts": [0, 4, 6, 2, 5], "data": "x"}]}},
            "meta": {"err": null,
                "innerInstructions": [{"index": 0, "instructions": [{"programIdIndex": 6, "accounts": [5, 3], "data": "y"}]}],
                "preTokenBalances": [{"accountIndex": 5, "owner": "o", "uiTokenAmount": {"amount": "1"}}],
                "postTokenBalances": [{"accountIndex": 5, "owner": "o", "uiTokenAmount": {"amount": "2"}}],
                "preBalances": [10, 11, 12, 13, 14, 15, 16],
                "postBalances": [20, 21, 22, 23, 24, 25, 26],
                "loadedAddresses": {"writable": ["w1", "w2"], "readonly": ["r"]}},
        });
        let v1 = as_version_1(&v0);
        let m = &v1["transaction"]["message"];
        assert_eq!(
            m["accountKeys"],
            json!(["payer", "cosigner", "a", "w1", "w2", "prog", "r"])
        );
        assert_eq!(
            m["header"],
            json!({"numRequiredSignatures": 2, "numReadonlySignedAccounts": 1, "numReadonlyUnsignedAccounts": 2})
        );
        assert_eq!(
            m["instructions"][0]["accounts"],
            json!([0, 3, 6, 2, 4]),
            "remapped to the same keys"
        );
        assert_eq!(m["instructions"][0]["programIdIndex"], 5);
        assert_eq!(
            v1["meta"]["preBalances"],
            json!([10, 11, 12, 14, 15, 13, 16])
        );
        same_transaction(&v0, &v1);
        // Without lookup tables nothing moves.
        let plain = json!({"version": 0, "transaction": {"message": {
                "header": {"numRequiredSignatures": 1, "numReadonlySignedAccounts": 0, "numReadonlyUnsignedAccounts": 1},
                "accountKeys": ["payer", "prog"],
                "instructions": [{"programIdIndex": 1, "accounts": [0], "data": ""}]}},
            "meta": {"preBalances": [1, 2], "postBalances": [1, 2], "loadedAddresses": {"writable": [], "readonly": []}}});
        let v1 = as_version_1(&plain);
        assert_eq!(
            v1["transaction"]["message"]["accountKeys"],
            plain["transaction"]["message"]["accountKeys"]
        );
        same_transaction(&plain, &v1);
        // A shape without a message or meta only gains its version.
        let bare = json!({"slot": 1, "transaction": {"signatures": ["s"]}});
        assert_eq!(as_version_1(&bare)["transaction"], bare["transaction"]);
        assert!(as_version_1(&bare).get("meta").is_none());
    }

    /// A real v0 migration (two loaded writable addresses, nine read-only,
    /// recorded for the service's look-back tests) as its v1 twin.
    #[test]
    fn a_recorded_v0_transaction_reads_as_its_v1_twin() {
        let path = concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../service/tests/fixtures/community/backfill/migration-tx-66tcBczn.json"
        );
        let v0: Value = serde_json::from_str(&std::fs::read_to_string(path).unwrap()).unwrap();
        let v0 = v0["result"].clone();
        assert_eq!(
            v0["meta"]["loadedAddresses"]["readonly"]
                .as_array()
                .unwrap()
                .len(),
            9
        );
        let v1 = as_version_1(&v0);
        same_transaction(&v0, &v1);
        assert_eq!(
            v1["transaction"]["message"]["header"]["numReadonlyUnsignedAccounts"],
            5 + 9
        );
    }
}

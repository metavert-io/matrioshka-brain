//! What a swap's transaction says about how it was sent, and where SOL went
//! from it (the first hop), read from the raw transaction the tape already
//! has (`json` encoding): no further reads. Pure: no reads, no clock.
//!
//! - The fingerprint: fee payer and signers, version, compute limit and
//!   price (a version-1 message's `transactionConfig`), a tip to one of
//!   Jito's tip accounts, the top-level programs in order, the address
//!   lookup tables used, how token accounts were opened and how many were
//!   closed, and how many SOL transfers left the senders.
//! - The destinations: SOL a sender (the fee payer or a wallet that swapped)
//!   sent to someone else (`sol_out`; `tip` when it is a Jito tip account),
//!   and token accounts closed with their rent sent to someone other than
//!   their owner (`rent_return`). Transfers made by the venues themselves
//!   (PumpSwap, the curve), by the token and account programs, and into
//!   accounts the transaction opens, wraps or closes (the sender's own
//!   token accounts) are not destinations.

use std::collections::{BTreeSet, HashSet};

use serde_json::Value;

use super::decode::program_of;
use crate::community::check::PUMP_PROGRAM;
use crate::community::live::{PUMPSWAP_PROGRAM, account_keys};

pub const SYSTEM_PROGRAM: &str = "11111111111111111111111111111111";
pub const COMPUTE_BUDGET: &str = "ComputeBudget111111111111111111111111111111";
pub const TOKEN_PROGRAM: &str = "TokenkegQfeZyiNwAJbNbGKPFXCWuBvf9Ss623VQ5DA";
pub const TOKEN_2022: &str = "TokenzQdBNbLqP5VEhdkAS6EPFLC1PHnBqCXEpPxuEb";
pub const ATA_PROGRAM: &str = "ATokenGPvbdGVxr1b2hvZbsiqW5xWH25efTNsLJA8knL";

/// Jito's eight tip accounts (Jito's block engine `getTipAccounts`;
/// docs.jito.wtf, "Tip accounts").
pub const JITO_TIP_ACCOUNTS: [&str; 8] = [
    "96gYZGLnJYVFmbjzopPSU6QiEV5fGqZNyN9nmNhvrZU5",
    "HFqU5x63VTqvQss8hp11i4wVV8bD44PvwucfZ2bU7gRe",
    "Cw8CFyM9FkoMi7K7Crf6HNQqf4uEMzpKw6QNghXLvLkY",
    "ADaUMid9yfUytqMBgopwjb2DTLSokTSzL1zt6iGPaS49",
    "DfXygSm4jCyNCybVYYK6DwvWqjKee8pbDmJGcLWNDXjh",
    "ADuUkR4vqLUMWXxW9gh6D6L8pMSawimctcNZ5pGwDcEt",
    "DttWaMuVvTiduZRnguLF7jNxTgiMBZ1hyAumKUiL2KRL",
    "3AVi9Tg9Uo68tJfuvoKvqKNWKc5wPdSSdeBnizKZ6jT",
];

/// How a transaction was sent.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Fingerprint {
    pub fee_payer: String,
    pub signers: i16,
    /// `legacy`, `0` or `1`.
    pub version: String,
    pub cu_limit: Option<i64>,
    /// Micro-lamports per compute unit (legacy and version-0 messages).
    pub cu_price_micro: Option<i64>,
    /// A version-1 message's `transactionConfig.priorityFee`, as given.
    pub v1_priority_fee: Option<i64>,
    pub tip_account: Option<String>,
    pub tip_lamports: Option<i64>,
    /// Top-level programs in order, the compute budget left out and runs
    /// of the same program merged.
    pub programs: Vec<String>,
    /// Address lookup tables the message used.
    pub alts: Vec<String>,
    /// How token accounts were opened, each way once in the order first
    /// seen: `ata_create`, `ata_idempotent`, `seeded` (an account at an
    /// address from a seed), `plain` (any other new token account).
    pub opens: Vec<String>,
    /// Token accounts closed.
    pub closes: i32,
    /// SOL transfers out of the senders (tips included).
    pub transfers: i32,
    /// Top-level instructions.
    pub instructions: i16,
}

/// One first-hop destination.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct Destination {
    /// Who sent the SOL, or whose token account was closed.
    pub wallet: String,
    pub dest: String,
    /// `sol_out`, `tip` or `rent_return`.
    pub kind: &'static str,
    /// Lamports sent (`None` for a rent return: the closed account's
    /// balance isn't in the instruction).
    pub lamports: Option<i64>,
}

/// One instruction, top-level or inner, with its accounts resolved and the
/// program that invoked it (`None` at the top level).
struct Ix {
    program: String,
    caller: Option<String>,
    accounts: Vec<String>,
    data: Vec<u8>,
}

fn instructions(tx: &Value, keys: &[String]) -> (Vec<Ix>, usize) {
    let resolve = |ix: &Value| -> Vec<String> {
        ix["accounts"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(|a| {
                a.as_u64()
                    .and_then(|i| keys.get(i as usize).cloned())
                    .or_else(|| a.as_str().map(String::from))
            })
            .collect()
    };
    let data = |ix: &Value| -> Vec<u8> {
        ix["data"]
            .as_str()
            .and_then(|d| bs58::decode(d).into_vec().ok())
            .unwrap_or_default()
    };
    let top = tx["transaction"]["message"]["instructions"]
        .as_array()
        .cloned()
        .unwrap_or_default();
    let mut out = vec![];
    for ix in &top {
        if let Some(p) = program_of(ix, keys) {
            out.push(Ix {
                program: p,
                caller: None,
                accounts: resolve(ix),
                data: data(ix),
            });
        }
    }
    for group in tx["meta"]["innerInstructions"]
        .as_array()
        .into_iter()
        .flatten()
    {
        let mut stack: Vec<Option<String>> = vec![
            group["index"]
                .as_u64()
                .and_then(|i| top.get(i as usize))
                .and_then(|ix| program_of(ix, keys)),
        ];
        for ix in group["instructions"].as_array().into_iter().flatten() {
            let program = program_of(ix, keys);
            // Without stack heights, an inner instruction's caller is taken
            // to be the top-level one.
            let h = ix["stackHeight"].as_u64().map_or(2, |h| h as usize).max(2);
            stack.truncate(h - 1);
            stack.resize(h - 1, None);
            let caller = stack[h - 2].clone();
            stack.push(program.clone());
            if let Some(p) = program {
                out.push(Ix {
                    program: p,
                    caller,
                    accounts: resolve(ix),
                    data: data(ix),
                });
            }
        }
    }
    (out, top.len())
}

fn u32_at(d: &[u8], o: usize) -> Option<u32> {
    Some(u32::from_le_bytes(d.get(o..o + 4)?.try_into().ok()?))
}

fn u64_at(d: &[u8], o: usize) -> Option<u64> {
    Some(u64::from_le_bytes(d.get(o..o + 8)?.try_into().ok()?))
}

fn is_token(p: &str) -> bool {
    p == TOKEN_PROGRAM || p == TOKEN_2022
}

/// The fingerprint and first-hop destinations of a transaction whose swaps
/// were made by `traders` (the wallets its swap events name).
pub fn read(tx: &Value, traders: &[String]) -> (Fingerprint, Vec<Destination>) {
    let keys = account_keys(tx);
    let msg = &tx["transaction"]["message"];
    let (ixs, top) = instructions(tx, &keys);
    let fee_payer = keys.first().cloned().unwrap_or_default();
    let version = match &tx["version"] {
        Value::String(s) => s.clone(),
        Value::Number(n) => n.to_string(),
        _ => "legacy".to_string(),
    };
    let mut f = Fingerprint {
        fee_payer: fee_payer.clone(),
        signers: msg["header"]["numRequiredSignatures"]
            .as_i64()
            .unwrap_or(1)
            .clamp(0, i16::MAX as i64) as i16,
        version,
        instructions: top.min(i16::MAX as usize) as i16,
        ..Fingerprint::default()
    };
    let cfg = &msg["transactionConfig"];
    if cfg.is_object() {
        f.cu_limit = cfg["computeUnitLimit"].as_i64();
        f.v1_priority_fee = cfg["priorityFee"].as_i64();
    }
    for t in msg["addressTableLookups"].as_array().into_iter().flatten() {
        if let Some(k) = t["accountKey"].as_str() {
            f.alts.push(k.to_string());
        }
    }
    // Accounts the transaction opens, wraps or closes: the senders' own.
    let mut own: HashSet<&str> = HashSet::new();
    let mut opens: Vec<&'static str> = vec![];
    let mut open = |w: &'static str| {
        if !opens.contains(&w) {
            opens.push(w);
        }
    };
    for ix in &ixs {
        let first = ix.accounts.first().map(String::as_str);
        if ix.program == ATA_PROGRAM && ix.caller.as_deref() != Some(PUMPSWAP_PROGRAM) {
            match ix.data.first() {
                None | Some(0) => open("ata_create"),
                Some(1) => open("ata_idempotent"),
                _ => {}
            }
            if let Some(a) = ix.accounts.get(1) {
                own.insert(a);
            }
        } else if ix.program == SYSTEM_PROGRAM {
            match u32_at(&ix.data, 0) {
                // CreateAccount, CreateAccountWithSeed: the new account.
                Some(0) => {
                    if let Some(a) = ix.accounts.get(1) {
                        own.insert(a);
                    }
                }
                Some(3) => {
                    if ix.caller.is_none() {
                        open("seeded");
                    }
                    if let Some(a) = ix.accounts.get(1) {
                        own.insert(a);
                    }
                }
                _ => {}
            }
        } else if is_token(&ix.program) {
            match ix.data.first() {
                // InitializeAccount, 2, 3.
                Some(1) | Some(16) | Some(18) => {
                    if let Some(a) = first {
                        own.insert(a);
                        if ix.caller.is_none() || ix.caller.as_deref() == Some(SYSTEM_PROGRAM) {
                            open("plain");
                        }
                    }
                }
                // SyncNative, CloseAccount.
                Some(17) | Some(9) => {
                    if let Some(a) = first {
                        own.insert(a);
                    }
                }
                _ => {}
            }
        }
    }
    // "plain" means no other way opened them.
    if opens.len() > 1 {
        opens.retain(|w| *w != "plain");
    }
    f.opens = opens.into_iter().map(String::from).collect();
    let senders: BTreeSet<&str> = traders
        .iter()
        .map(String::as_str)
        .chain(std::iter::once(fee_payer.as_str()))
        .collect();
    let venue = |p: Option<&str>| {
        matches!(
            p,
            Some(PUMPSWAP_PROGRAM) | Some(PUMP_PROGRAM) | Some(ATA_PROGRAM)
        ) || p.is_some_and(is_token)
    };
    let mut out: Vec<Destination> = vec![];
    for ix in &ixs {
        if ix.program == COMPUTE_BUDGET && ix.caller.is_none() {
            match ix.data.first() {
                Some(2) => f.cu_limit = u32_at(&ix.data, 1).map(i64::from),
                Some(3) => {
                    f.cu_price_micro = u64_at(&ix.data, 1).and_then(|v| i64::try_from(v).ok())
                }
                _ => {}
            }
        }
        if ix.program == SYSTEM_PROGRAM
            && u32_at(&ix.data, 0) == Some(2)
            && !venue(ix.caller.as_deref())
        {
            let (Some(from), Some(to), Some(lamports)) = (
                ix.accounts.first(),
                ix.accounts.get(1),
                u64_at(&ix.data, 4).and_then(|v| i64::try_from(v).ok()),
            ) else {
                continue;
            };
            if !senders.contains(from.as_str()) || from == to || own.contains(to.as_str()) {
                continue;
            }
            f.transfers += 1;
            let tip = JITO_TIP_ACCOUNTS.contains(&to.as_str());
            if tip {
                f.tip_account.get_or_insert_with(|| to.clone());
                f.tip_lamports = Some(f.tip_lamports.unwrap_or(0).saturating_add(lamports));
            }
            out.push(Destination {
                wallet: from.clone(),
                dest: to.clone(),
                kind: if tip { "tip" } else { "sol_out" },
                lamports: Some(lamports),
            });
        }
        if is_token(&ix.program) && ix.data.first() == Some(&9) {
            f.closes += 1;
            // CloseAccount: the account, where its rent goes, its owner.
            if let (Some(dest), Some(owner)) = (ix.accounts.get(1), ix.accounts.get(2))
                && dest != owner
                && !own.contains(dest.as_str())
            {
                out.push(Destination {
                    wallet: owner.clone(),
                    dest: dest.clone(),
                    kind: "rent_return",
                    lamports: None,
                });
            }
        }
    }
    let mut programs: Vec<String> = vec![];
    for ix in ixs.iter().filter(|ix| ix.caller.is_none()) {
        if ix.program != COMPUTE_BUDGET && programs.last() != Some(&ix.program) {
            programs.push(ix.program.clone());
        }
    }
    f.programs = programs;
    out.sort();
    out.dedup_by(|a, b| {
        a.wallet == b.wallet && a.dest == b.dest && a.kind == b.kind && {
            b.lamports = match (a.lamports, b.lamports) {
                (Some(x), Some(y)) => Some(x.saturating_add(y)),
                _ => None,
            };
            true
        }
    });
    (f, out)
}

/// Trailing zero digits of a SOL amount in lamports (0.5 SOL has 8): how
/// round the amount a wallet chose was.
pub fn roundness(lamports: u64) -> i16 {
    if lamports == 0 {
        return 0;
    }
    let (mut n, mut z) = (lamports, 0);
    while n % 10 == 0 {
        n /= 10;
        z += 1;
    }
    z
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn roundness_counts_trailing_zeros() {
        assert_eq!(roundness(500_000_000), 8);
        assert_eq!(roundness(123_456_789), 0);
        assert_eq!(roundness(0), 0);
        assert_eq!(roundness(1_000), 3);
    }

    /// A made-up legacy transaction: compute budget, a tip, a wrap into
    /// the wallet's own token account (not a destination), a payment to
    /// another wallet, and a close whose rent goes elsewhere.
    #[test]
    fn a_transaction_reads_as_a_fingerprint_and_destinations() {
        let data = |b: Vec<u8>| bs58::encode(b).into_string();
        let transfer = |l: u64| {
            let mut d = vec![2, 0, 0, 0];
            d.extend(l.to_le_bytes());
            data(d)
        };
        let mut limit = vec![2];
        limit.extend(200_000u32.to_le_bytes());
        let mut price = vec![3];
        price.extend(1_000_000u64.to_le_bytes());
        let keys = json!([
            "Payer1111111111111111111111111111111111111",
            "WsoLAccount11111111111111111111111111111111",
            JITO_TIP_ACCOUNTS[0],
            "Friend1111111111111111111111111111111111111",
            "Rent111111111111111111111111111111111111111",
            COMPUTE_BUDGET,
            SYSTEM_PROGRAM,
            TOKEN_PROGRAM,
            ATA_PROGRAM,
        ]);
        let tx = json!({
            "version": "legacy",
            "transaction": {"message": {
                "header": {"numRequiredSignatures": 1},
                "accountKeys": keys,
                "instructions": [
                    {"programIdIndex": 5, "accounts": [], "data": data(limit)},
                    {"programIdIndex": 5, "accounts": [], "data": data(price)},
                    {"programIdIndex": 8, "accounts": [0, 1], "data": data(vec![1])},
                    {"programIdIndex": 6, "accounts": [0, 1], "data": transfer(5_000_000)},
                    {"programIdIndex": 7, "accounts": [1], "data": data(vec![17])},
                    {"programIdIndex": 6, "accounts": [0, 2], "data": transfer(10_000)},
                    {"programIdIndex": 6, "accounts": [0, 3], "data": transfer(1_000_000)},
                    {"programIdIndex": 7, "accounts": [1, 4, 0], "data": data(vec![9])},
                ],
            }},
            "meta": {"innerInstructions": []},
        });
        let (f, d) = read(&tx, &[]);
        assert_eq!(f.fee_payer, "Payer1111111111111111111111111111111111111");
        assert_eq!(
            (f.signers, f.version.as_str(), f.instructions),
            (1, "legacy", 8)
        );
        assert_eq!(
            (f.cu_limit, f.cu_price_micro),
            (Some(200_000), Some(1_000_000))
        );
        assert_eq!(f.tip_account.as_deref(), Some(JITO_TIP_ACCOUNTS[0]));
        assert_eq!(f.tip_lamports, Some(10_000));
        assert_eq!(f.opens, vec!["ata_idempotent".to_string()]);
        assert_eq!((f.closes, f.transfers), (1, 2));
        assert_eq!(
            f.programs,
            vec![
                ATA_PROGRAM.to_string(),
                SYSTEM_PROGRAM.into(),
                TOKEN_PROGRAM.into(),
                SYSTEM_PROGRAM.into(),
                TOKEN_PROGRAM.into()
            ]
        );
        let kinds: Vec<(&str, &str, Option<i64>)> = d
            .iter()
            .map(|x| (x.dest.as_str(), x.kind, x.lamports))
            .collect();
        assert_eq!(
            kinds,
            vec![
                (JITO_TIP_ACCOUNTS[0], "tip", Some(10_000)),
                (
                    "Friend1111111111111111111111111111111111111",
                    "sol_out",
                    Some(1_000_000)
                ),
                (
                    "Rent111111111111111111111111111111111111111",
                    "rent_return",
                    None
                ),
            ]
        );
        // A version-1 message's compute settings come from its config.
        let mut v1 = tx.clone();
        v1["version"] = json!(1);
        v1["transaction"]["message"]["transactionConfig"] =
            json!({"priorityFee": 809_944, "computeUnitLimit": 433_271});
        v1["transaction"]["message"]["instructions"] =
            json!([{"programIdIndex": 6, "accounts": [0, 3], "data": transfer(7)}]);
        let (f, _) = read(&v1, &[]);
        assert_eq!(f.version, "1");
        assert_eq!(
            (f.cu_limit, f.v1_priority_fee, f.cu_price_micro),
            (Some(433_271), Some(809_944), None)
        );
    }
}

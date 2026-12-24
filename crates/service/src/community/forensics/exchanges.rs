//! Exchanges on Solana (hidden ownership item 2; spec
//! docs/ownership-2.md §4b): a labelled registry of exchanges' wallets,
//! each with its source; the deposit-address test (Victor 2020's
//! forwarding heuristic with its guards); and the per-exchange check that
//! must say an exchange's Solana deposit addresses are per customer before
//! two wallets paying into one of its deposit addresses are linked
//! (`same_deposit`). Pure: the reads are `trace`'s.
//!
//! **Registry source.** Every address below was looked up on 2026-12-21
//! through Helius's Wallet Identity API (`POST /v1/wallet/batch-identity`,
//! backed by the Orb identity database) and is listed with the name and the
//! category ("Centralized Exchange") that answer gave; the answers are kept
//! as fixtures (`tests/fixtures/community/forensics/identity_*.json`).
//! Addresses Helius didn't label as an exchange are not here.
//!
//! **Deposit-sweep patterns** (seen in the same day's samples, kept as
//! fixtures): Coinbase's deposit addresses forward each receipt, in full and
//! usually within minutes, to one of its hot wallets (1–12); OKX's the same
//! to its hot wallets. Binance's, Bybit's and Kraken's sweep targets
//! weren't found among their labelled wallets' incoming transfers (the
//! samples' senders were mostly people and other exchanges): their checks
//! are inconclusive until more of their wallets are labelled.

use serde_json::{Value, json};

use super::paths::{DUST_LAMPORTS, Flow};

/// An exchange's labelled wallet.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct HotWallet {
    pub address: &'static str,
    /// The exchange's id (`deposit_exchanges` uses it).
    pub exchange: &'static str,
    /// The label the source gave.
    pub label: &'static str,
    /// `hot`, `cold` or `other` (as the label says).
    pub role: &'static str,
}

/// Where every registry entry comes from.
pub const SOURCE: &str = "Helius Wallet Identity API (batch-identity, Orb identity database), category \"Centralized Exchange\", looked up 2026-12-21";

const fn hw(
    address: &'static str,
    exchange: &'static str,
    label: &'static str,
    role: &'static str,
) -> HotWallet {
    HotWallet {
        address,
        exchange,
        label,
        role,
    }
}

/// The registry (sorted by exchange, then label).
pub const REGISTRY: &[HotWallet] = &[
    hw(
        "HXsKP7wrBWaQ8T2Vtjry3Nj3oUgwYcqq9vrHDM12G664",
        "binance",
        "Binance 1",
        "hot",
    ),
    hw(
        "3gd3dqgtJ4jWfBfLYTX67DALFetjc5iS72sCgRhCkW2u",
        "binance",
        "Binance 5",
        "hot",
    ),
    hw(
        "9WzDXwBbmkg8ZTbNMqUxvQRAyrZzDsGYdLVL9zYtAWWM",
        "binance",
        "Binance 7",
        "hot",
    ),
    hw(
        "3yFwqXBfZY4jBVUafQ1YEXw189y2dN3V5KQq9uzBDy1E",
        "binance",
        "Binance Cold Wallet 2",
        "cold",
    ),
    hw(
        "2ojv9BAiHUrvsm9gxDe7fJSzbNZSJcxZvf8dqmWGHG8S",
        "binance",
        "Binance Hot Wallet 1",
        "hot",
    ),
    hw(
        "5tzFkiKscXHK5ZXCGbXZxdw7gTjjD1mBwuoFbhUvuAi9",
        "binance",
        "Binance Hot Wallet 2",
        "hot",
    ),
    hw(
        "8DfHuYFv7VQ6wgcGtVDN2vtFn5ezF52hHNtPWYcqm8hU",
        "binance",
        "Binance Hot Wallet 4",
        "hot",
    ),
    hw(
        "53unSgGWqEWANcPYRF35B2Bgf8BkszUtcccKiXwGGLyr",
        "binance_us",
        "Binance US Hot Wallet 1",
        "hot",
    ),
    hw(
        "FxteHmLwG9nk1eL4pjNve3Eub2goGkkz6g6TbvdmW46a",
        "bitfinex",
        "Bitfinex Hot Wallet 1",
        "hot",
    ),
    hw(
        "A77HErqtfN1hLLpvZ9pCtu66FEtM8BveoaKbbMoZ4RiR",
        "bitget",
        "Bitget Hot Wallet",
        "hot",
    ),
    hw(
        "42brAgAVNzMBP7aaktPvAmBSPEkehnFQejiZc53EpJFd",
        "bybit",
        "Bybit Cold Wallet 1",
        "cold",
    ),
    hw(
        "AC5RDfQFmDS1deWZos921JfqscXdByf8BKHs5ACWjtW2",
        "bybit",
        "Bybit Hot Wallet 1",
        "hot",
    ),
    hw(
        "9obNtb5GyUegcs3a1CbBkLuc5hEWynWfJC6gjz5uWQkE",
        "coinbase",
        "Coinbase Hot Wallet 1",
        "hot",
    ),
    hw(
        "2AQdpHJ2JpcEgPiATUXjQxA8QmafFegfQwSLWSprPicm",
        "coinbase",
        "Coinbase Hot Wallet 10",
        "hot",
    ),
    hw(
        "GJRs4FwHtemZ5ZE9x3FNvJ8TMwitKTh21yxdRPqn7npE",
        "coinbase",
        "Coinbase Hot Wallet 11",
        "hot",
    ),
    hw(
        "H8sMJSCQxfKiFTCfDR3DUMLPwcRbM61LGFJ8N4dK3WjS",
        "coinbase",
        "Coinbase Hot Wallet 12",
        "hot",
    ),
    hw(
        "D89hHJT5Aqyx1trP6EnGY9jJUB3whgnq3aUvvCqedvzf",
        "coinbase",
        "Coinbase Hot Wallet 2",
        "hot",
    ),
    hw(
        "FpwQQhQQoEaVu3WU2qZMfF1hx48YyfwsLoRgXG83E99Q",
        "coinbase",
        "Coinbase Hot Wallet 3",
        "hot",
    ),
    hw(
        "DPqsobysNf5iA9w7zrQM8HLzCKZEDMkZsWbiidsAt1xo",
        "coinbase",
        "Coinbase Hot Wallet 4",
        "hot",
    ),
    hw(
        "GCRJD52pGwcCSs4oswYxTBCPatxY1P6WpxCC9R9zty6r",
        "coinbase",
        "Coinbase Hot Wallet 5",
        "hot",
    ),
    hw(
        "8JUEoHNMbWM4eegcMvx6ZQJt3V3fbo8JNjpWiCtJgxfF",
        "coinbase",
        "Coinbase Hot Wallet 6",
        "hot",
    ),
    hw(
        "AafGzY9eiC5Ud3YFZQwkaKApp48cVBAT2kksGvEjhUvH",
        "coinbase",
        "Coinbase Hot Wallet 7",
        "hot",
    ),
    hw(
        "4NyK1AdJBNbgaJ9EsKz3J4rfeHsuYdjkTPg3JaNdLeFw",
        "coinbase",
        "Coinbase Hot Wallet 8",
        "hot",
    ),
    hw(
        "5g7yNHyGLJ7fiQ9SN9mf47opDnMjc585kqXWt6d7aBWs",
        "coinbase",
        "Coinbase Hot Wallet 9",
        "hot",
    ),
    hw(
        "59L2oxymiQQ9Hvhh92nt8Y7nDYjsauFkdb3SybdnsG6h",
        "coinbase",
        "Coinbase Staking & Gas Distributor",
        "other",
    ),
    hw(
        "AobVSwdW9BbpMdJvTqeCN4hPAmh4rHm7vwLnQ5ATSyrS",
        "crypto_com",
        "Crypto.com Hot Wallet 1",
        "hot",
    ),
    hw(
        "6FEVkH17P9y8Q9aCkDdPcMDjvj7SVxrTETaYEm8f51Jy",
        "crypto_com",
        "Crypto.com Hot Wallet 2",
        "hot",
    ),
    hw(
        "HiRpdAZifEsZGdzQ5Xo5wcnaH3D2Jj9SoNsUzcYNK78J",
        "gate",
        "Gate Cold Wallet",
        "cold",
    ),
    hw(
        "u6PJ8DtQuPFnfmwHbGFULQ4u4EgjDiyYKjVEsynXq2w",
        "gate",
        "Gate Hot Wallet 1",
        "hot",
    ),
    hw(
        "88xTWZMeKfiTgbfEmPLdsUCQcZinwUfk25EBQZ21XMAZ",
        "htx",
        "HTX Hot Wallet 1",
        "hot",
    ),
    hw(
        "FWznbcNXWQuHTawe9RxvQ2LdCENssh12dsznf4RiouN5",
        "kraken",
        "Kraken Hot Wallet",
        "hot",
    ),
    hw(
        "6LY1JzAFVZsP2a2xKrtU6znQMQ5h4i7tocWdgrkZzkzF",
        "kraken",
        "Kraken Hot Wallet 1",
        "hot",
    ),
    hw(
        "57vSaRTqN9iXaemgh4AoDsZ63mcaoshfMK8NP3Z5QNbs",
        "kucoin",
        "KuCoin Hot Wallet 1",
        "hot",
    ),
    hw(
        "BmFdpraQhkiDQE6SnfG5omcA1VwzqfXrwtNYBwWTymy6",
        "kucoin",
        "KuCoin Hot Wallet 2",
        "hot",
    ),
    hw(
        "ASTyfSima4LLAdDgoFGkgqoKowG1LZFDr9fAQrg7iaJZ",
        "mexc",
        "MEXC Exchange",
        "hot",
    ),
    hw(
        "5PAhQiYdLBd6SVdjzBQDxUAEFyDdF5ExNPQfcscnPRj5",
        "mexc",
        "MEXC Hot Wallet",
        "hot",
    ),
    hw(
        "is6MTRHEgyFLNTfYcuV4QBWLjrZBfmhVNYR6ccgr8KV",
        "okx",
        "OKX Hot Wallet 1",
        "hot",
    ),
    hw(
        "8KDZpmRUxrYWqabrRSckbMaqsdEGgrxDgVKK9K6o5S2F",
        "okx",
        "OKX Hot Wallet 19",
        "hot",
    ),
    hw(
        "C68a6RCGLiPskbPYtAcsCjhG8tfTWYcoB4JjCrXFdqyo",
        "okx",
        "OKX Hot Wallet 2",
        "hot",
    ),
    hw(
        "5njZuDSS2WTFkvWWsgv8Q4TfQBuCASKJAztc5yF2qLWZ",
        "okx",
        "OKX Hot Wallet 5",
        "hot",
    ),
    hw(
        "9un5wqE3q4oCjyrDkwsdD48KteCJitQX5978Vh7KKxHo",
        "okx",
        "OKX Hot Wallet 8",
        "hot",
    ),
    hw(
        "5VCwKtCXgCJ6kit5FybXjvriW3xELsFDhYrPSqtJNmcD",
        "okx",
        "OKX Hot Wallet 9",
        "hot",
    ),
];

/// An exchange: its id, name, the hot wallets its check samples deposits
/// from (where its deposit addresses were seen sweeping to), and the sweep
/// pattern seen.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Exchange {
    pub id: &'static str,
    pub name: &'static str,
    pub sample: &'static [&'static str],
    pub sweeps: &'static str,
}

pub const EXCHANGES: &[Exchange] = &[
    Exchange {
        id: "binance",
        name: "Binance",
        sample: &[
            "5tzFkiKscXHK5ZXCGbXZxdw7gTjjD1mBwuoFbhUvuAi9",
            "3gd3dqgtJ4jWfBfLYTX67DALFetjc5iS72sCgRhCkW2u",
        ],
        sweeps: "not found: its labelled hot wallets' incoming transfers came mostly from people and other exchanges (2026-12-21)",
    },
    Exchange {
        id: "binance_us",
        name: "Binance.US",
        sample: &["53unSgGWqEWANcPYRF35B2Bgf8BkszUtcccKiXwGGLyr"],
        sweeps: "not sampled",
    },
    Exchange {
        id: "bitfinex",
        name: "Bitfinex",
        sample: &["FxteHmLwG9nk1eL4pjNve3Eub2goGkkz6g6TbvdmW46a"],
        sweeps: "not sampled",
    },
    Exchange {
        id: "bitget",
        name: "Bitget",
        sample: &["A77HErqtfN1hLLpvZ9pCtu66FEtM8BveoaKbbMoZ4RiR"],
        sweeps: "not sampled",
    },
    Exchange {
        id: "bybit",
        name: "Bybit",
        sample: &["AC5RDfQFmDS1deWZos921JfqscXdByf8BKHs5ACWjtW2"],
        sweeps: "mixed: some senders forward to Bybit's hot wallet, most to unlabelled wallets (2026-12-21)",
    },
    Exchange {
        id: "coinbase",
        name: "Coinbase",
        sample: &[
            "D89hHJT5Aqyx1trP6EnGY9jJUB3whgnq3aUvvCqedvzf",
            "H8sMJSCQxfKiFTCfDR3DUMLPwcRbM61LGFJ8N4dK3WjS",
        ],
        sweeps: "each receipt forwarded in full, usually within minutes, to one of its hot wallets 1–12 (2026-12-21)",
    },
    Exchange {
        id: "crypto_com",
        name: "Crypto.com",
        sample: &["AobVSwdW9BbpMdJvTqeCN4hPAmh4rHm7vwLnQ5ATSyrS"],
        sweeps: "not sampled",
    },
    Exchange {
        id: "gate",
        name: "Gate",
        sample: &["u6PJ8DtQuPFnfmwHbGFULQ4u4EgjDiyYKjVEsynXq2w"],
        sweeps: "not sampled",
    },
    Exchange {
        id: "htx",
        name: "HTX",
        sample: &["88xTWZMeKfiTgbfEmPLdsUCQcZinwUfk25EBQZ21XMAZ"],
        sweeps: "not sampled",
    },
    Exchange {
        id: "kraken",
        name: "Kraken",
        sample: &["FWznbcNXWQuHTawe9RxvQ2LdCENssh12dsznf4RiouN5"],
        sweeps: "not found: its hot wallet's incoming transfers had one candidate deposit (2026-12-21)",
    },
    Exchange {
        id: "kucoin",
        name: "KuCoin",
        sample: &["BmFdpraQhkiDQE6SnfG5omcA1VwzqfXrwtNYBwWTymy6"],
        sweeps: "not sampled",
    },
    Exchange {
        id: "mexc",
        name: "MEXC",
        sample: &["ASTyfSima4LLAdDgoFGkgqoKowG1LZFDr9fAQrg7iaJZ"],
        sweeps: "not sampled",
    },
    Exchange {
        id: "okx",
        name: "OKX",
        sample: &["is6MTRHEgyFLNTfYcuV4QBWLjrZBfmhVNYR6ccgr8KV"],
        sweeps: "each receipt forwarded to its hot wallets (2026-12-21)",
    },
];

/// The registry entry for an address.
pub fn hot_wallet(a: &str) -> Option<&'static HotWallet> {
    REGISTRY.iter().find(|h| h.address == a)
}

/// Whether `id` is an exchange of the registry.
pub fn known(id: &str) -> bool {
    EXCHANGES.iter().any(|e| e.id == id)
}

/// Every exchange id.
pub fn names() -> Vec<&'static str> {
    EXCHANGES.iter().map(|e| e.id).collect()
}

pub fn exchange(id: &str) -> Option<&'static Exchange> {
    EXCHANGES.iter().find(|e| e.id == id)
}

/// The deposit test's tolerances (Victor 2020, adapted).
/// A forward must carry at least this share of what came in since the
/// previous one.
pub const FORWARD_AMOUNT: f64 = 0.9;
/// ... within this long of the last receipt (seconds).
pub const FORWARD_WINDOW_S: i64 = 24 * 3600;
/// Share of an address's forwards (and of the SOL forwarded) that must
/// pass and go to one exchange's wallets.
pub const FORWARD_SHARE: f64 = 0.8;
/// More of an address's transactions carrying a memo than this: deposits
/// told apart by memo (a shared address): never a link.
pub const MEMO_SHARE: f64 = 0.5;

/// A receiver as read: its SOL transfers both ways (the latest 100), its
/// latest signatures (how many, the seconds they span, how many carry a
/// memo), and the answers.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Recv {
    pub address: String,
    pub flows: Vec<Flow>,
    pub sigs: usize,
    pub span_s: Option<i64>,
    pub memos: usize,
    pub ev: Vec<String>,
}

impl Recv {
    /// From the two answers (`getTransfersByAddress`'s result and
    /// `getSignaturesForAddress`'s).
    pub fn read(address: &str, transfers: &Value, sigs: &Value) -> Recv {
        let list = sigs.as_array().map(Vec::as_slice).unwrap_or(&[]);
        let span = match (
            list.first().and_then(|s| s["blockTime"].as_i64()),
            list.last().and_then(|s| s["blockTime"].as_i64()),
        ) {
            (Some(a), Some(b)) => Some((a - b).max(0)),
            _ => None,
        };
        Recv {
            address: address.to_string(),
            flows: Flow::all(transfers),
            sigs: list.len(),
            span_s: span,
            memos: list
                .iter()
                .filter(|s| s["memo"].as_str().is_some_and(|m| !m.is_empty()))
                .count(),
            ev: vec![],
        }
    }

    /// The relayer rule: its latest 1,000 signatures span under an hour.
    pub fn service(&self) -> bool {
        use crate::community::ownership::model::{SERVICE_SPAN_S, SERVICE_TXS};
        self.sigs >= SERVICE_TXS && self.span_s.is_some_and(|s| s < SERVICE_SPAN_S)
    }

    /// Distinct wallets that paid it (dust, exchanges' wallets and itself
    /// aside).
    pub fn senders(&self) -> usize {
        self.flows
            .iter()
            .filter(|f| {
                f.to == self.address
                    && f.sol()
                    && f.amount >= DUST_LAMPORTS
                    && !f.from.is_empty()
                    && f.from != self.address
                    && hot_wallet(&f.from).is_none()
            })
            .map(|f| f.from.as_str())
            .collect::<std::collections::BTreeSet<_>>()
            .len()
    }

    pub fn memo_share(&self) -> f64 {
        if self.sigs == 0 {
            0.0
        } else {
            self.memos as f64 / self.sigs as f64
        }
    }
}

/// What a receiver is.
#[derive(Clone, Debug, PartialEq)]
pub enum Class {
    /// One of the registry's exchange wallets.
    Exchange(&'static str),
    /// Acts for many people by the relayer rule.
    Service,
    /// Paid by `hub_fan_in` wallets or more.
    Hub { senders: usize },
    /// Forwards what it receives to one exchange's wallets (Victor's test).
    Deposit {
        exchange: &'static str,
        senders: usize,
        forwards: usize,
        passed: usize,
    },
    /// Forwards to one exchange, but most of its transactions carry a memo:
    /// deposits told apart by memo; never a link.
    Shared {
        exchange: &'static str,
        memo_share: f64,
    },
    /// None of those: a wallet of its own.
    Private { senders: usize },
}

impl Class {
    pub fn word(&self) -> &'static str {
        match self {
            Class::Exchange(_) => "exchange",
            Class::Service => "service",
            Class::Hub { .. } => "hub",
            Class::Deposit { .. } => "deposit",
            Class::Shared { .. } => "shared_deposit",
            Class::Private { .. } => "private",
        }
    }

    pub fn senders(&self) -> Option<usize> {
        match self {
            Class::Hub { senders }
            | Class::Deposit { senders, .. }
            | Class::Private { senders } => Some(*senders),
            _ => None,
        }
    }

    pub fn json(&self) -> Value {
        match self {
            Class::Exchange(e) => json!({"class": "exchange", "exchange": e}),
            Class::Deposit {
                exchange,
                senders,
                forwards,
                passed,
            } => {
                json!({"class": "deposit", "exchange": exchange, "senders": senders, "forwards": forwards, "passed": passed})
            }
            Class::Shared {
                exchange,
                memo_share,
            } => json!({"class": "shared_deposit", "exchange": exchange, "memo_share": memo_share}),
            c => json!({"class": c.word(), "senders": c.senders()}),
        }
    }
}

/// Victor's forwarding test over an address's transfers: of its forwards
/// (every SOL transfer out, dust aside, wherever it went), how many go to
/// one exchange's wallets carrying at least [`FORWARD_AMOUNT`] of what came
/// in since the previous forward, within [`FORWARD_WINDOW_S`] of the last
/// receipt. (exchange, forwards, passed, the share of the SOL forwarded
/// that went to that exchange), or `None` when the forwards go to no
/// exchange or to two.
pub fn forwarding(r: &Recv) -> Option<(&'static str, usize, usize, f64)> {
    let mut flows: Vec<&Flow> = r
        .flows
        .iter()
        .filter(|f| f.sol() && f.amount >= DUST_LAMPORTS)
        .collect();
    flows.sort_by(|a, b| (a.slot, a.at, &a.sig).cmp(&(b.slot, b.at, &b.sig)));
    let outs: Vec<&&Flow> = flows.iter().filter(|f| f.from == r.address).collect();
    if outs.is_empty() {
        return None;
    }
    let mut ex: std::collections::BTreeSet<&'static str> = std::collections::BTreeSet::new();
    let (mut to_ex, mut total) = (0u128, 0u128);
    for f in &outs {
        total += f.amount as u128;
        if let Some(h) = hot_wallet(&f.to) {
            ex.insert(h.exchange);
            to_ex += f.amount as u128;
        }
    }
    if ex.len() != 1 {
        return None;
    }
    let e = *ex.iter().next()?;
    let (mut pending, mut last_in): (u128, Option<i64>) = (0, None);
    let (mut forwards, mut passed) = (0usize, 0usize);
    for f in flows {
        if f.to == r.address && f.from != r.address {
            pending += f.amount as u128;
            last_in = Some(f.at);
        } else if f.from == r.address {
            // Every forward counts (dust aside): only those to the exchange,
            // carrying what came in, in time, pass.
            forwards += 1;
            let to_e = hot_wallet(&f.to).is_some_and(|h| h.exchange == e);
            let ok = to_e
                && pending > 0
                && f.amount as f64 >= FORWARD_AMOUNT * pending as f64
                && last_in.is_some_and(|t| f.at - t <= FORWARD_WINDOW_S);
            passed += usize::from(ok);
            pending = pending.saturating_sub(f.amount as u128);
        }
    }
    Some((e, forwards, passed, to_ex as f64 / total.max(1) as f64))
}

/// What a receiver is, from its read.
pub fn classify(r: &Recv, hub_fan_in: usize) -> Class {
    if let Some(h) = hot_wallet(&r.address) {
        return Class::Exchange(h.exchange);
    }
    if r.service() {
        return Class::Service;
    }
    let senders = r.senders();
    if senders >= hub_fan_in {
        return Class::Hub { senders };
    }
    if let Some((exchange, forwards, passed, share)) = forwarding(r)
        && forwards > 0
        && share >= FORWARD_SHARE
        && passed as f64 >= FORWARD_SHARE * forwards as f64
    {
        if r.memo_share() > MEMO_SHARE {
            return Class::Shared {
                exchange,
                memo_share: r.memo_share(),
            };
        }
        return Class::Deposit {
            exchange,
            senders,
            forwards,
            passed,
        };
    }
    Class::Private { senders }
}

/// Senders to sample from a hot wallet's incoming transfers (newest
/// first): distinct, not dust, not the registry's, at most `k`.
pub fn sample(inbound: &[Flow], k: usize) -> Vec<String> {
    let mut out: Vec<String> = vec![];
    for f in inbound {
        if f.from.is_empty()
            || hot_wallet(&f.from).is_some()
            || !f.sol()
            || f.amount < 10 * DUST_LAMPORTS
            || out.contains(&f.from)
        {
            continue;
        }
        out.push(f.from.clone());
        if out.len() >= k {
            break;
        }
    }
    out
}

/// Deposit addresses a check needs before it can say "per customer".
pub const CHECK_MIN_DEPOSITS: usize = 5;
/// The median deposit address's distinct payers must be at most this.
pub const CHECK_MEDIAN_SENDERS: usize = 3;
/// Senders sampled per check.
pub const CHECK_SAMPLE: usize = 8;
/// The check's method version.
pub const CHECK_METHOD: &str = "exchange-check/1";

/// A check's result and the numbers behind it.
#[derive(Clone, Debug, PartialEq)]
pub struct Check {
    pub result: &'static str,
    pub facts: Value,
}

/// The per-exchange check over the sampled senders' reads: `per_customer`
/// when at least [`CHECK_MIN_DEPOSITS`] of them are deposit addresses of
/// this exchange, none tells deposits apart by memo, and the median one is
/// paid by at most [`CHECK_MEDIAN_SENDERS`] wallets; `shared` when any is
/// memo-told; else `inconclusive`.
pub fn check(exchange: &str, samples: &[Recv], hub_fan_in: usize) -> Check {
    let mut rows = vec![];
    let (mut deposits, mut shared) = (vec![], 0usize);
    for r in samples {
        let c = classify(r, hub_fan_in);
        match &c {
            Class::Deposit {
                exchange: e,
                senders,
                ..
            } if *e == exchange => deposits.push(*senders),
            Class::Shared { exchange: e, .. } if *e == exchange => shared += 1,
            _ => {}
        }
        rows.push(
            json!({"address": r.address, "is": c.json(), "transfers": r.flows.len(),
                         "signatures": r.sigs, "memos": r.memos}),
        );
    }
    deposits.sort_unstable();
    let median = deposits.get(deposits.len() / 2).copied();
    let result = if shared > 0 {
        "shared"
    } else if deposits.len() >= CHECK_MIN_DEPOSITS
        && median.is_some_and(|m| m <= CHECK_MEDIAN_SENDERS)
    {
        "per_customer"
    } else {
        "inconclusive"
    };
    let name = self::exchange(exchange).map(|e| e.name).unwrap_or(exchange);
    let words = match result {
        "per_customer" => format!(
            "{} of {} sampled senders to {name}'s hot wallets are deposit addresses forwarding to it, none told apart by memo, the median paid by {} wallet(s): per-customer deposit addresses",
            deposits.len(),
            samples.len(),
            median.unwrap_or(0)
        ),
        "shared" => format!(
            "{shared} sampled deposit address(es) of {name} carry a memo on most transactions: deposits told apart by memo, never linked"
        ),
        _ => format!(
            "{} of {} sampled senders are deposit addresses of {name} (at least {CHECK_MIN_DEPOSITS} with a median of at most {CHECK_MEDIAN_SENDERS} payers needed): not shown to be per customer",
            deposits.len(),
            samples.len()
        ),
    };
    Check {
        result,
        facts: json!({
            "exchange": exchange, "sampled": samples.len(), "deposits": deposits.len(),
            "shared": shared, "median_senders": median, "samples": rows, "words": words,
            "rule": {"min_deposits": CHECK_MIN_DEPOSITS, "median_senders": CHECK_MEDIAN_SENDERS,
                     "forward_amount": FORWARD_AMOUNT, "forward_window_s": FORWARD_WINDOW_S,
                     "forward_share": FORWARD_SHARE, "memo_share": MEMO_SHARE},
            "registry_source": SOURCE,
        }),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn f(from: &str, to: &str, sol: f64, at: i64) -> Flow {
        Flow {
            sig: format!("{from}{to}{at}"),
            slot: at,
            at,
            from: from.into(),
            to: to.into(),
            mint: super::super::paths::SOL_MINT.into(),
            amount: (sol * 1e9) as u64,
            top: true,
        }
    }

    const CB: &str = "D89hHJT5Aqyx1trP6EnGY9jJUB3whgnq3aUvvCqedvzf";
    const CB2: &str = "H8sMJSCQxfKiFTCfDR3DUMLPwcRbM61LGFJ8N4dK3WjS";
    const OKX: &str = "is6MTRHEgyFLNTfYcuV4QBWLjrZBfmhVNYR6ccgr8KV";

    #[test]
    fn the_registry_is_unique_sourced_and_every_exchange_is_known() {
        let mut a: Vec<&str> = REGISTRY.iter().map(|h| h.address).collect();
        a.sort_unstable();
        let n = a.len();
        a.dedup();
        assert_eq!(n, a.len(), "an address listed twice");
        for h in REGISTRY {
            assert!(known(h.exchange), "{}", h.exchange);
            assert!(h.address.parse::<solana_address::Address>().is_ok());
        }
        for e in EXCHANGES {
            assert!(!e.sample.is_empty());
            for s in e.sample {
                assert_eq!(hot_wallet(s).map(|h| h.exchange), Some(e.id), "{s}");
            }
        }
        assert!(SOURCE.contains("Helius"));
        assert_eq!(hot_wallet(CB).unwrap().label, "Coinbase Hot Wallet 2");
    }

    #[test]
    fn a_deposit_address_forwards_each_receipt_to_one_exchange() {
        let d = "DEP";
        let r = Recv {
            address: d.into(),
            flows: vec![
                f("U1", d, 2.0, 100),
                f(d, CB, 2.0, 160),
                f("U2", d, 1.0, 1000),
                f(d, CB2, 0.995, 1100),
            ],
            sigs: 4,
            span_s: Some(1000),
            ..Recv::default()
        };
        assert_eq!(
            classify(&r, 20),
            Class::Deposit {
                exchange: "coinbase",
                senders: 2,
                forwards: 2,
                passed: 2
            }
        );
        // Most transactions with a memo: deposits told apart by memo.
        let mut m = r.clone();
        m.memos = 3;
        assert!(matches!(classify(&m, 20), Class::Shared { .. }));
        // Forwarding to two exchanges: a person's wallet, not a deposit.
        let mut two = r.clone();
        two.flows[3] = f(d, OKX, 0.995, 1100);
        assert_eq!(classify(&two, 20), Class::Private { senders: 2 });
        // A forward a day and more after the receipt, or a fraction of it,
        // fails the test (the guards against forging).
        let mut slow = r.clone();
        slow.flows[1] = f(d, CB, 2.0, 100 + FORWARD_WINDOW_S + 1);
        slow.flows[3] = f(d, CB2, 0.2, 1100 + FORWARD_WINDOW_S);
        assert_eq!(classify(&slow, 20), Class::Private { senders: 2 });
        // Exchanges' own wallets paying in don't count as payers; dust
        // never does.
        let mut w = r.clone();
        w.flows.push(f(OKX, d, 5.0, 2000));
        w.flows.push(f("SPAM", d, 0.000_01, 2001));
        w.flows.push(f(d, CB, 5.0, 2050));
        assert!(matches!(
            classify(&w, 20),
            Class::Deposit { senders: 2, .. }
        ));
        // The relayer rule and the fan-in rule come first.
        let svc = Recv {
            sigs: 1000,
            span_s: Some(600),
            ..r.clone()
        };
        assert_eq!(classify(&svc, 20), Class::Service);
        assert_eq!(classify(&r, 2), Class::Hub { senders: 2 });
        let hot = Recv {
            address: CB.into(),
            ..Recv::default()
        };
        assert_eq!(classify(&hot, 20), Class::Exchange("coinbase"));
    }

    /// Review F10: the forwarding test counts every forward (dust aside),
    /// not only those to the exchange: a wallet that pays many people and
    /// once paid an exchange a large sum is a person's, not a deposit.
    #[test]
    fn every_forward_counts_not_only_the_exchanges() {
        let u = "U";
        let mut flows = vec![f("P", u, 5.0, 10)];
        for k in 0..50 {
            flows.push(f(u, &format!("R{k}"), 0.02, 20 + k));
        }
        flows.push(f(u, CB, 5.0, 100));
        let r = Recv {
            address: u.into(),
            flows,
            sigs: 52,
            span_s: Some(99_999),
            ..Recv::default()
        };
        let (_, forwards, passed, share) = forwarding(&r).unwrap();
        assert_eq!((forwards, passed), (51, 1));
        assert!(share >= FORWARD_SHARE, "{share}");
        assert_eq!(classify(&r, 20), Class::Private { senders: 1 });
    }

    #[test]
    fn a_check_needs_five_deposits_with_few_payers_and_no_memos() {
        let dep = |i: usize, payers: usize| {
            let d = format!("D{i}");
            let mut flows = vec![];
            for p in 0..payers {
                flows.push(f(&format!("P{i}-{p}"), &d, 1.0, 10 * p as i64));
                flows.push(f(&d, CB, 1.0, 10 * p as i64 + 5));
            }
            Recv {
                address: d,
                flows,
                sigs: 2 * payers,
                span_s: Some(100),
                ..Recv::default()
            }
        };
        let five: Vec<Recv> = (0..5).map(|i| dep(i, 1 + i % 3)).collect();
        assert_eq!(check("coinbase", &five, 20).result, "per_customer");
        // Four deposits: not enough.
        assert_eq!(check("coinbase", &five[..4], 20).result, "inconclusive");
        // Deposits of another exchange don't count.
        assert_eq!(check("okx", &five, 20).result, "inconclusive");
        // Many payers per deposit address.
        let busy: Vec<Recv> = (0..5).map(|i| dep(i, 6)).collect();
        assert_eq!(check("coinbase", &busy, 20).result, "inconclusive");
        // One memo-told address makes it shared.
        let mut m = five.clone();
        m[0].memos = m[0].sigs;
        let c = check("coinbase", &m, 20);
        assert_eq!(c.result, "shared");
        assert!(c.facts["words"].as_str().unwrap().contains("memo"));
        let s = sample(
            &[
                f("A", CB, 1.0, 3),
                f(OKX, CB, 9.0, 2),
                f("A", CB, 1.0, 1),
                f("B", CB, 0.001, 0),
                f("C", CB, 0.5, 0),
            ],
            8,
        );
        assert_eq!(s, vec!["A".to_string(), "C".to_string()]);
    }
}

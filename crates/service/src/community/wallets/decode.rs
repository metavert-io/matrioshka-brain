//! Reading swaps out of what Solana returns: the Anchor events PumpSwap and
//! pump.fun's bonding curve emit for every trade, from a transaction's logs
//! (`Program data:` lines) or, when the logs were cut short, from the
//! events' self-CPI copies in its inner instructions. Pure: no reads, no
//! clock.
//!
//! An event counts only when the program that emitted it is the one whose
//! layout it is read with: a `Program data:` line belongs to the program on
//! top of the invoke stack the logs describe (the runtime writes the
//! `invoke`/`success` lines; a program can't fake them), and a self-CPI
//! event is an inner instruction of the program itself carrying Anchor's
//! event tag (only the program can sign as its event authority).
//!
//! Layouts: pump_amm's `BuyEvent`/`SellEvent` and pump's `TradeEvent`,
//! `CompletePumpAmmMigrationEvent` (pump-fun/pump-public-docs IDLs, Dec
//! 2026). Only the leading fields are read, so fields added at the end
//! later don't break the reading.

use base64::Engine;
use serde_json::Value;

use crate::community::check::PUMP_PROGRAM;
use crate::community::live::{PUMPSWAP_PROGRAM, account_keys};

/// Anchor's self-CPI event tag (the first 8 bytes of an `emit_cpi!`
/// instruction's data, before the event's own discriminator).
pub const EVENT_TAG: [u8; 8] = [0xe4, 0x45, 0xa5, 0x2e, 0x51, 0xcb, 0x9a, 0x1d];
pub const BUY_EVENT: [u8; 8] = [103, 244, 82, 31, 44, 245, 119, 119];
pub const SELL_EVENT: [u8; 8] = [62, 47, 55, 10, 165, 3, 220, 42];
pub const TRADE_EVENT: [u8; 8] = [189, 219, 127, 211, 78, 230, 97, 238];
pub const MIGRATION_EVENT: [u8; 8] = [189, 233, 93, 185, 92, 148, 234, 148];

/// One event's data (its discriminator first) and the program that
/// emitted it.
#[derive(Clone, Debug, PartialEq)]
pub struct Emitted {
    pub program: String,
    pub data: Vec<u8>,
    /// How deep the program was invoked (1: a top-level instruction), when
    /// the logs say; the program that invoked it (`None` at the top).
    pub depth: Option<u8>,
    pub caller: Option<String>,
}

/// What a transaction's logs say: the events, and whether the logs were
/// cut short (events after the cut are lost; read the transaction itself).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct FromLogs {
    pub events: Vec<Emitted>,
    pub truncated: bool,
}

/// The `Program data:` events in `logs`, each with the program on top of
/// the invoke stack when it was written.
pub fn from_logs<S: AsRef<str>>(logs: &[S]) -> FromLogs {
    let mut stack: Vec<String> = vec![];
    let mut out = FromLogs::default();
    for line in logs {
        let line = line.as_ref();
        if line.starts_with("Log truncated") {
            out.truncated = true;
            break;
        }
        if let Some(rest) = line.strip_prefix("Program data: ") {
            let (Some(program), false) = (stack.last(), rest.contains(' ')) else {
                continue;
            };
            let Ok(data) = base64::engine::general_purpose::STANDARD.decode(rest.trim()) else {
                continue;
            };
            out.events.push(Emitted {
                program: program.clone(),
                data,
                depth: u8::try_from(stack.len()).ok(),
                caller: stack.len().checked_sub(2).map(|i| stack[i].clone()),
            });
            continue;
        }
        // Only the runtime's own lines move the stack: `Program <id> invoke
        // [n]`, `Program <id> success`, `Program <id> failed: …`. A
        // program's messages (`Program log: …`, `Program return: …`) never
        // do, whatever they say.
        let Some(id) = line
            .strip_prefix("Program ")
            .and_then(|r| r.split(' ').next())
            .filter(|id| !id.is_empty() && !id.ends_with(':'))
        else {
            continue;
        };
        let rest = &line["Program ".len() + id.len()..];
        if rest.starts_with(" invoke [") && rest.ends_with(']') {
            stack.push(id.to_string());
        } else if (rest == " success" || rest.starts_with(" failed: "))
            && stack.last().map(String::as_str) == Some(id)
        {
            stack.pop();
        }
    }
    out
}

/// The program of an instruction (`json` or `jsonParsed` encoding).
pub fn program_of(ix: &Value, keys: &[String]) -> Option<String> {
    ix["programId"].as_str().map(String::from).or_else(|| {
        ix["programIdIndex"]
            .as_u64()
            .and_then(|i| keys.get(i as usize).cloned())
    })
}

/// The self-CPI events in a transaction's inner instructions (`json` or
/// `jsonParsed` encoding): the event data after Anchor's tag, from
/// PumpSwap and pump.fun only. Each event's depth is the emitting
/// program's (the event instruction sits one deeper) and its caller is the
/// program that invoked it, both from the instructions' stack heights.
pub fn from_inner(tx: &Value) -> Vec<Emitted> {
    let keys = account_keys(tx);
    let top = tx["transaction"]["message"]["instructions"].as_array();
    let mut out = vec![];
    for group in tx["meta"]["innerInstructions"]
        .as_array()
        .into_iter()
        .flatten()
    {
        // The program at each stack height so far in this instruction
        // (height 1: the top-level instruction's program).
        let mut stack: Vec<Option<String>> = vec![
            group["index"]
                .as_u64()
                .and_then(|i| top?.get(i as usize))
                .and_then(|ix| program_of(ix, &keys)),
        ];
        for ix in group["instructions"].as_array().into_iter().flatten() {
            let program = program_of(ix, &keys);
            let height = ix["stackHeight"].as_u64().map(|h| h as usize);
            if let Some(h) = height.filter(|h| *h >= 2) {
                stack.truncate(h - 1);
                stack.resize(h - 1, None);
                stack.push(program.clone());
            }
            let Some(program) = program else { continue };
            if program != PUMPSWAP_PROGRAM && program != PUMP_PROGRAM {
                continue;
            }
            let Some(data) = ix["data"]
                .as_str()
                .and_then(|d| bs58::decode(d).into_vec().ok())
            else {
                continue;
            };
            if data.get(..8) != Some(&EVENT_TAG[..]) {
                continue;
            }
            // The event instruction is the program calling itself: the
            // program sits one below it, its caller one below that.
            let (depth, caller) = match height {
                Some(h) if h >= 2 => (
                    u8::try_from(h - 1).ok(),
                    h.checked_sub(3)
                        .and_then(|i| stack.get(i).cloned().flatten()),
                ),
                _ => (None, None),
            };
            out.push(Emitted {
                program,
                data: data[8..].to_vec(),
                depth,
                caller,
            });
        }
    }
    out
}

/// Where a swap happened.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Venue {
    /// A PumpSwap pool.
    PumpSwap,
    /// pump.fun's bonding curve (before graduation).
    Curve,
}

impl Venue {
    pub fn name(self) -> &'static str {
        match self {
            Venue::PumpSwap => "pumpswap",
            Venue::Curve => "curve",
        }
    }
}

/// One swap, as its event reports it. Amounts are raw units: SOL in
/// lamports, the coin in its smallest unit.
#[derive(Clone, Debug, PartialEq)]
pub struct Swap {
    pub venue: Venue,
    pub buy: bool,
    /// The program's clock (UNIX seconds).
    pub ts: i64,
    /// The pool (PumpSwap only; the curve's events name the mint instead).
    pub pool: Option<String>,
    /// The coin (the curve's events; PumpSwap's events don't carry it).
    pub mint: Option<String>,
    /// The wallet that traded (the event's `user`).
    pub wallet: String,
    /// Coin bought or sold.
    pub token: u64,
    /// SOL as the event's main amount reports it (PumpSwap's
    /// `quote_amount_in`/`quote_amount_out`, the curve's `sol_amount`).
    pub sol: u64,
    /// SOL the wallet paid (buy) or got (sell), fees included. PumpSwap's
    /// buys name their two amounts differently by instruction (an
    /// exact-coin `buy` reports the pool's side as `quote_amount_in` and
    /// the wallet's as `user_quote_amount_in`; an exact-SOL buy the other
    /// way round), so a buy's is the larger of the two; a sell's is
    /// `user_quote_amount_out`. The curve's events carry neither: its
    /// amount with the fees added (buy) or taken off (sell).
    pub wallet_sol: u64,
    /// Every fee the event reports (LP, protocol and creator; the curve's
    /// fee and creator fee).
    pub fees: u64,
    /// The trader's bound, as the event reports it: PumpSwap's
    /// `max_quote_amount_in` (buy; an exact-SOL buy reports the SOL it
    /// spends here, and bounds the coin instead: `min_token`) or
    /// `min_quote_amount_out` (sell). `None` where the event doesn't carry
    /// it (the curve's). `u64::MAX` and 0 are "any price".
    pub limit: Option<u64>,
    /// The least coin a buy would take (PumpSwap's exact-SOL buys).
    pub min_token: Option<u64>,
    /// The pool's SOL and coin reserves as the event reports them (the
    /// curve's virtual reserves).
    pub pool_sol: u64,
    pub pool_token: u64,
    /// The instruction's name, when the event carries it.
    pub ix_name: Option<String>,
}

/// The slippage reported for a trade that takes any price.
pub const ANY_PRICE_BPS: i64 = 10_000;

impl Swap {
    /// How far the trader's bound sat from what it got, in basis points,
    /// at most [`ANY_PRICE_BPS`] (any price: no minimum, or no maximum).
    /// A buy whose bound is the SOL it spent (an exact-SOL buy) is bound by
    /// the least coin instead. `None` without a bound (the curve's events).
    pub fn slippage_bps(&self) -> Option<i64> {
        let limit = self.limit?;
        let bps = |x: f64| (x * 10_000.0).round().clamp(0.0, ANY_PRICE_BPS as f64) as i64;
        let paid = self.wallet_sol as f64;
        if paid == 0.0 || self.token == 0 {
            return None;
        }
        if self.buy {
            if limit == u64::MAX {
                return Some(ANY_PRICE_BPS);
            }
            if limit == self.sol && self.sol >= self.wallet_sol {
                // An exact-SOL buy: bound by the least coin.
                return Some(match self.min_token {
                    Some(m) if m > 0 => bps(1.0 - m as f64 / self.token as f64),
                    _ => ANY_PRICE_BPS,
                });
            }
            Some(bps(limit as f64 / paid - 1.0))
        } else {
            Some(bps(1.0 - limit as f64 / paid))
        }
    }
}

fn u64_at(d: &[u8], o: usize) -> Option<u64> {
    Some(u64::from_le_bytes(d.get(o..o + 8)?.try_into().ok()?))
}

fn i64_at(d: &[u8], o: usize) -> Option<i64> {
    Some(i64::from_le_bytes(d.get(o..o + 8)?.try_into().ok()?))
}

fn key_at(d: &[u8], o: usize) -> Option<String> {
    Some(bs58::encode(d.get(o..o + 32)?).into_string())
}

fn string_at(d: &[u8], o: usize) -> Option<String> {
    let n = u32::from_le_bytes(d.get(o..o + 4)?.try_into().ok()?) as usize;
    let b = d.get(o + 4..o + 4 + n.min(64))?;
    let s = String::from_utf8(b.to_vec()).ok()?;
    (s.chars().all(|c| c.is_ascii_alphanumeric() || c == '_') && !s.is_empty()).then_some(s)
}

/// A swap from one event, if it is one: PumpSwap's buy or sell, or the
/// curve's trade, from the program whose event it is.
pub fn swap(e: &Emitted) -> Option<Swap> {
    let (disc, d) = (e.data.get(..8)?, e.data.get(8..)?);
    if e.program == PUMPSWAP_PROGRAM && (disc == BUY_EVENT || disc == SELL_EVENT) {
        let buy = disc == BUY_EVENT;
        // timestamp, base amount, limit, user base/quote reserves, pool
        // base/quote reserves, quote amount, lp bps, lp fee, protocol bps,
        // protocol fee, quote with lp fee, user quote amount, then pool,
        // user, 4 accounts, coin creator, creator bps, creator fee.
        let fees = u64_at(d, 72)?
            .saturating_add(u64_at(d, 88)?)
            .saturating_add(u64_at(d, 344)?);
        let (min_token, ix_name) = if buy {
            // track_volume(1) and four u64s, then min_base_amount_out and
            // the instruction's name (newer events only).
            (u64_at(d, 385), string_at(d, 393))
        } else {
            (None, None)
        };
        return Some(Swap {
            venue: Venue::PumpSwap,
            buy,
            ts: i64_at(d, 0)?,
            pool: Some(key_at(d, 112)?),
            mint: None,
            wallet: key_at(d, 144)?,
            token: u64_at(d, 8)?,
            sol: u64_at(d, 56)?,
            wallet_sol: if buy {
                u64_at(d, 56)?.max(u64_at(d, 104)?)
            } else {
                u64_at(d, 104)?
            },
            fees,
            limit: Some(u64_at(d, 16)?),
            min_token,
            pool_sol: u64_at(d, 48)?,
            pool_token: u64_at(d, 40)?,
            ix_name,
        });
    }
    if e.program == PUMP_PROGRAM && disc == TRADE_EVENT {
        // mint, sol, token, is_buy, user, timestamp, virtual sol, virtual
        // token, real sol, real token, fee recipient, fee bps, fee,
        // creator, creator bps, creator fee, track_volume, three u64s and
        // a timestamp, then the instruction's name.
        let buy = match *d.get(48)? {
            1 => true,
            0 => false,
            _ => return None,
        };
        let (sol, fees) = (
            u64_at(d, 32)?,
            u64_at(d, 161)?.saturating_add(u64_at(d, 209)?),
        );
        return Some(Swap {
            venue: Venue::Curve,
            buy,
            ts: i64_at(d, 81)?,
            pool: None,
            mint: Some(key_at(d, 0)?),
            wallet: key_at(d, 49)?,
            token: u64_at(d, 40)?,
            sol,
            wallet_sol: if buy {
                sol.saturating_add(fees)
            } else {
                sol.saturating_sub(fees)
            },
            fees,
            limit: None,
            min_token: None,
            pool_sol: u64_at(d, 89)?,
            pool_token: u64_at(d, 97)?,
            ix_name: string_at(d, 250),
        });
    }
    None
}

/// A coin's move from the curve to PumpSwap, from pump.fun's event.
#[derive(Clone, Debug, PartialEq)]
pub struct Migration {
    pub mint: String,
    pub curve: String,
    pub pool: String,
    pub ts: i64,
}

pub fn migration(e: &Emitted) -> Option<Migration> {
    let (disc, d) = (e.data.get(..8)?, e.data.get(8..)?);
    if e.program != PUMP_PROGRAM || disc != MIGRATION_EVENT {
        return None;
    }
    // user, mint, mint amount, sol amount, migration fee, bonding curve,
    // timestamp, pool, quote mint.
    Some(Migration {
        mint: key_at(d, 32)?,
        curve: key_at(d, 88)?,
        ts: i64_at(d, 120)?,
        pool: key_at(d, 128)?,
    })
}

/// Every swap a transaction's logs show, in order, and whether the logs
/// were cut short.
pub fn swaps_in_logs<S: AsRef<str>>(logs: &[S]) -> (Vec<(Swap, Emitted)>, bool) {
    let l = from_logs(logs);
    let swaps = l
        .events
        .into_iter()
        .filter_map(|e| swap(&e).map(|s| (s, e)))
        .collect();
    (swaps, l.truncated)
}

/// What a full transaction's swaps are, and how they were found.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct TxSwaps {
    /// Every swap event in the transaction, in order (an event's position
    /// here is its ordinal in the transaction).
    pub swaps: Vec<(Swap, Emitted)>,
    /// The swaps came from the logs (no self-CPI events): the logs are
    /// then part of what proves them.
    pub from_logs: bool,
    /// The logs were cut short and the transaction's self-CPI events don't
    /// account for every call of the two programs: swaps after the cut
    /// can't be seen, so it isn't read in full.
    pub cut: bool,
    /// The transaction failed: nothing in it happened, whatever its inner
    /// instructions and logs show.
    pub failed: bool,
}

/// Whether the self-CPI events in a transaction's inner instructions
/// (`copies`) account for every call of PumpSwap and pump.fun in it: at
/// least one event, and as many from each program as it was called. Then
/// what they don't show didn't happen, however short the logs were cut. A
/// graduation is such a transaction: its logs pass Solana's limit, and its
/// two events (the pool made, the move done) are no swaps.
fn all_told(tx: &Value, copies: &[Emitted]) -> bool {
    let keys = account_keys(tx);
    let event = |ix: &Value| {
        ix["data"]
            .as_str()
            .and_then(|d| bs58::decode(d).into_vec().ok())
            .is_some_and(|d| d.get(..8) == Some(&EVENT_TAG[..]))
    };
    let top = tx["transaction"]["message"]["instructions"].as_array();
    let inner = tx["meta"]["innerInstructions"].as_array();
    let all = || {
        top.into_iter().flatten().chain(
            inner
                .into_iter()
                .flatten()
                .filter_map(|g| g["instructions"].as_array())
                .flatten(),
        )
    };
    !copies.is_empty()
        && [PUMPSWAP_PROGRAM, PUMP_PROGRAM].iter().all(|p| {
            let calls = all()
                .filter(|ix| program_of(ix, &keys).as_deref() == Some(*p) && !event(ix))
                .count();
            calls <= copies.iter().filter(|e| e.program == *p).count()
        })
}

/// Every swap in a full transaction (`json` encoding): from the events'
/// self-CPI copies in its inner instructions (attributed by program id, and
/// never cut short), or, for a transaction without them, from its logs.
/// None from a failed transaction.
pub fn swaps_in_tx(tx: &Value) -> TxSwaps {
    if !tx["meta"]["err"].is_null() {
        return TxSwaps {
            failed: true,
            ..TxSwaps::default()
        };
    }
    let copies = from_inner(tx);
    let told = all_told(tx, &copies);
    let inner: Vec<(Swap, Emitted)> = copies
        .into_iter()
        .filter_map(|e| swap(&e).map(|s| (s, e)))
        .collect();
    if !inner.is_empty() {
        return TxSwaps {
            swaps: inner,
            ..TxSwaps::default()
        };
    }
    let logs: Vec<&str> = tx["meta"]["logMessages"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(Value::as_str)
        .collect();
    let (swaps, cut) = swaps_in_logs(&logs);
    let cut = cut && !told;
    TxSwaps {
        from_logs: !swaps.is_empty() || cut,
        swaps,
        cut,
        failed: false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn hex(s: &str) -> Vec<u8> {
        let s = s.trim();
        (0..s.len())
            .step_by(2)
            .map(|i| u8::from_str_radix(&s[i..i + 2], 16).unwrap())
            .collect()
    }

    fn fixture(name: &str) -> Value {
        let path = format!(
            "{}/tests/fixtures/community/{name}",
            env!("CARGO_MANIFEST_DIR")
        );
        serde_json::from_str(&std::fs::read_to_string(path).unwrap()).unwrap()
    }

    /// A recorded `logsNotification`'s value: (logs, failed).
    fn note(name: &str) -> (Vec<String>, bool) {
        let v = fixture(&format!("wallets/{name}.json"));
        let val = &v["message"]["params"]["result"]["value"];
        let logs = val["logs"]
            .as_array()
            .unwrap()
            .iter()
            .map(|l| l.as_str().unwrap().to_string())
            .collect();
        (logs, !val["err"].is_null())
    }

    /// A graduation recorded on mainnet (23 Dec 2026): its logs are cut, and
    /// its two events' copies say it holds no swap, so nothing is missing.
    #[test]
    fn a_graduations_cut_logs_hide_nothing() {
        let tx = fixture("wallets/graduation-cut.json");
        let logs = tx["meta"]["logMessages"].as_array().unwrap();
        assert!(logs.iter().any(|l| l == "Log truncated"));
        assert_eq!(swaps_in_tx(&tx), TxSwaps::default());
        assert!(from_inner(&tx).iter().any(|e| migration(e).is_some()));

        // One more call of PumpSwap with no event of its own could be a
        // swap: not read in full.
        let mut more = tx.clone();
        let keys = account_keys(&more);
        let amm = keys.iter().position(|k| k == PUMPSWAP_PROGRAM).unwrap();
        more["transaction"]["message"]["instructions"]
            .as_array_mut()
            .unwrap()
            .push(serde_json::json!({"programIdIndex": amm, "accounts": [], "data": "2"}));
        assert!(swaps_in_tx(&more).cut);
        // Without the copies too.
        let mut bare = tx;
        bare["meta"]["innerInstructions"] = serde_json::json!([]);
        assert!(swaps_in_tx(&bare).cut);
    }

    fn one_swap(name: &str) -> Swap {
        let (logs, failed) = note(name);
        assert!(!failed, "{name}");
        let (swaps, cut) = swaps_in_logs(&logs);
        assert!(!cut, "{name}");
        assert_eq!(swaps.len(), 1, "{name}");
        swaps.into_iter().next().unwrap().0
    }

    /// Recorded on mainnet by the tape spike (2026-12-21): an exact-SOL
    /// PumpSwap buy and a sell, numbers checked against an independent
    /// decoder written from the IDL.
    #[test]
    fn recorded_pumpswap_swaps_read_field_by_field() {
        let b = one_swap("logs-pumpswap-buy");
        assert_eq!(b.venue, Venue::PumpSwap);
        assert!(b.buy);
        assert_eq!(b.ts, 1_797_857_351);
        assert_eq!(
            b.pool.as_deref(),
            Some("H6R7SCiasX8j79AVCy3sLK7PnWvjnSN889qZhVoQUPqt")
        );
        assert_eq!(b.wallet, "EaDdRVcShkA1gFiYGmRWnU7xUhWRjMiWw2Fsn82jEq1C");
        assert_eq!(
            (b.token, b.sol, b.wallet_sol),
            (294_001_715, 12_053_457, 12_053_457)
        );
        assert_eq!(b.fees, 77_843);
        assert_eq!(
            (b.limit, b.min_token),
            (Some(12_053_457), Some(235_919_022))
        );
        assert_eq!(
            (b.pool_sol, b.pool_token),
            (879_029_049_778, 22_011_540_167_715)
        );
        assert_eq!(b.ix_name.as_deref(), Some("buy_exact_quote_in"));
        // Bound by the least coin: 235,919,022 of 294,001,715.
        assert_eq!(b.slippage_bps(), Some(1_976));

        let s = one_swap("logs-pumpswap-sell");
        assert!(!s.buy);
        assert_eq!(
            s.pool.as_deref(),
            Some("J1YaGwrvoCbW57JugCrThJS5AQMBc54MoPsJJs4BwUmT")
        );
        assert_eq!(s.wallet, "CpCUJMLemEd2gW6pSasxwj6tLQxMzVi1TwYen6PKfToA");
        assert_eq!(s.token, 299_129_281);
        assert_eq!(
            (s.sol, s.wallet_sol, s.fees),
            (151_460_603_360, 151_006_221_549, 454_381_811)
        );
        assert_eq!(s.sol - s.fees, s.wallet_sol);
        assert_eq!(s.limit, Some(148_924_018_162));
        assert_eq!(s.slippage_bps(), Some(138));
    }

    #[test]
    fn recorded_curve_trades_read_field_by_field() {
        let b = one_swap("logs-curve-buy");
        assert_eq!(b.venue, Venue::Curve);
        assert!(b.buy);
        assert_eq!(
            b.mint.as_deref(),
            Some("Ahk36xrkRUENEDtDbgB8XaY6RuZN3TcK2rDsa1j4pump")
        );
        assert_eq!(b.wallet, "4VSuRjRvvAe1oAy4KnbvoZU91PFCoGmenbSF4CKizSXi");
        assert_eq!(
            (b.token, b.sol, b.fees),
            (333_802_192_550, 47_760_873, 597_012)
        );
        assert_eq!(b.wallet_sol, 47_760_873 + 597_012);
        assert_eq!(
            (b.pool_sol, b.pool_token),
            (67_889_848_805, 474_150_416_261_347)
        );
        assert_eq!(b.ix_name.as_deref(), Some("buy"));
        assert_eq!(b.slippage_bps(), None);

        let s = one_swap("logs-curve-sell");
        assert!(!s.buy);
        assert_eq!(
            s.mint.as_deref(),
            Some("3a2GVeeoTX19jLaxubj3sMjVEX11pduWYrZMf24VdwtV")
        );
        assert_eq!(s.wallet, "9QLM75MNYKeRKBwouWUCTnefgW782kJRVZYB9GHY2EeS");
        assert_eq!(
            (s.token, s.sol, s.wallet_sol),
            (7_429_992_230_659, 16_602_333, 16_394_803)
        );
        assert_eq!(s.ix_name.as_deref(), Some("sell"));
    }

    #[test]
    fn cut_logs_and_failed_transactions_say_so() {
        // Logs cut short: the swap before the cut still reads; the tape
        // reads the transaction itself for anything after it.
        let (logs, failed) = note("logs-pumpswap-truncated");
        assert!(!failed);
        let (swaps, cut) = swaps_in_logs(&logs);
        assert!(cut);
        assert_eq!(swaps.len(), 1);
        assert_eq!(
            swaps[0].0.pool.as_deref(),
            Some("J3dZ79P14SKNCPFbTs6q8DGKDAeQ4JjAYLB9WxeheVHs")
        );
        assert_eq!(swaps[0].0.ix_name.as_deref(), Some("buy_exact_quote_in_v2"));
        let (logs, failed) = note("logs-pumpswap-failed");
        assert!(failed);
        assert!(swaps_in_logs(&logs).0.is_empty());
    }

    /// A Parsed Events scan answer's raw transactions: a graduation whose
    /// logs were cut (its events come from the inner instructions) and the
    /// pool's first buy.
    #[test]
    fn full_transactions_fall_back_to_inner_events_when_logs_are_cut() {
        let page = fixture("wallets/scan-pool-page.json");
        let items = page["answer"]["data"].as_array().unwrap();
        let grad = &items[0]["rawTransaction"];
        assert_eq!(grad["version"], 0);
        let inner = from_inner(grad);
        let m = inner.iter().find_map(migration).expect("a migration");
        assert_eq!(m.pool, "58nLg1Jb8DRJX2MbAGJ8F57Xhrodj4JxYdJv54wXfFpD");
        assert_eq!(m.mint, "9gbxpG3LZFtKusw54hU9XJXAuwZuiYXkh2TWpz1Hpump");
        assert_eq!(m.curve, "BEAss8d5vyTUTeB9GXCSFp7d4LihcM2TntivoifBo3Ww");
        assert!(swaps_in_tx(grad).swaps.is_empty());

        let buy = &items[1]["rawTransaction"];
        assert_eq!(buy["version"], "legacy");
        let swaps = swaps_in_tx(buy).swaps;
        assert_eq!(swaps.len(), 1);
        let s = &swaps[0].0;
        assert_eq!(s.wallet, "3wySUKHiD15kUD7sunNe1FQpogv2FK7Tw7TzSJyC9Ft8");
        assert_eq!(
            (s.token, s.sol, s.wallet_sol, s.limit),
            (251_181_495_769, 60_000, 60_000, Some(60_000))
        );
        // The same event from the inner instructions agrees with the logs'.
        let from_cpi: Vec<Swap> = from_inner(buy).iter().filter_map(swap).collect();
        assert_eq!(from_cpi, vec![s.clone()]);
        assert_eq!(swaps[0].1.depth, Some(1));
    }

    /// Every recorded raw transaction: the self-CPI events and the logs
    /// name the same swaps, at the same depth, called by the same program.
    #[test]
    fn inner_events_and_logs_agree_on_every_recorded_transaction() {
        let mut n = 0;
        for name in [
            "scan-pool-4Wc.json",
            "scan-curve-7Pe.json",
            "scan-pool-page.json",
        ] {
            let page = fixture(&format!("wallets/{name}"));
            for it in page["answer"]["data"].as_array().unwrap() {
                let tx = &it["rawTransaction"];
                let logs: Vec<&str> = tx["meta"]["logMessages"]
                    .as_array()
                    .unwrap()
                    .iter()
                    .filter_map(Value::as_str)
                    .collect();
                let (from_logs, cut) = swaps_in_logs(&logs);
                if cut {
                    continue;
                }
                let inner: Vec<(Swap, Emitted)> = from_inner(tx)
                    .into_iter()
                    .filter_map(|e| swap(&e).map(|s| (s, e)))
                    .collect();
                assert_eq!(inner.len(), from_logs.len(), "{name}");
                for ((a, ea), (b, eb)) in inner.iter().zip(&from_logs) {
                    assert_eq!(a, b, "{name}");
                    assert_eq!((ea.depth, &ea.caller), (eb.depth, &eb.caller), "{name}");
                    n += 1;
                }
            }
        }
        assert_eq!(n, 11);
    }

    /// A program's own message saying "invoke" moves nothing: the swap
    /// after it is still PumpSwap's, at depth 1 (review F16).
    #[test]
    fn program_messages_never_move_the_invoke_stack() {
        let (logs, _) = note("logs-pumpswap-buy");
        let data = logs
            .iter()
            .find(|l| l.starts_with("Program data: ") && swap_line(l))
            .unwrap()
            .clone();
        let ps = format!("Program {PUMPSWAP_PROGRAM}");
        let logs = vec![
            format!("{ps} invoke [1]"),
            "Program log: invoke [2]".to_string(),
            "Program log: Program X invoke [2]".to_string(),
            "Program return: X invoke [2]".to_string(),
            data,
            "Program log: success".to_string(),
            format!("{ps} success"),
        ];
        let (swaps, cut) = swaps_in_logs(&logs);
        assert!(!cut);
        assert_eq!(swaps.len(), 1);
        assert_eq!(
            (swaps[0].1.depth, swaps[0].1.caller.as_deref()),
            (Some(1), None)
        );
    }

    fn swap_line(l: &str) -> bool {
        let d = base64::engine::general_purpose::STANDARD
            .decode(l.trim_start_matches("Program data: "))
            .unwrap_or_default();
        d.get(..8) == Some(&BUY_EVENT[..]) || d.get(..8) == Some(&SELL_EVENT[..])
    }

    /// A failed transaction's events never count (review F15), and logs
    /// cut short without self-CPI events say so (review F5).
    #[test]
    fn failed_and_cut_transactions_say_so() {
        let page = fixture("wallets/scan-pool-4Wc.json");
        let tx = page["answer"]["data"][0]["rawTransaction"].clone();
        let ok = swaps_in_tx(&tx);
        assert_eq!(
            (ok.swaps.len(), ok.from_logs, ok.cut, ok.failed),
            (1, false, false, false)
        );
        let mut failed = tx.clone();
        failed["meta"]["err"] = serde_json::json!({"InstructionError": [3, {"Custom": 6004}]});
        let f = swaps_in_tx(&failed);
        assert!(f.failed && f.swaps.is_empty());
        // No self-CPI events: the swap comes from the logs.
        let mut logs_only = tx.clone();
        logs_only["meta"]["innerInstructions"] = serde_json::json!([]);
        let l = swaps_in_tx(&logs_only);
        assert_eq!((l.swaps.len(), l.from_logs, l.cut), (1, true, false));
        // ...and with the logs cut before it, nothing is seen and it says so.
        let lines = logs_only["meta"]["logMessages"].as_array().unwrap().clone();
        let at = lines
            .iter()
            .position(|l| l.as_str().is_some_and(|l| l.starts_with("Program data: ")))
            .unwrap();
        let mut cut_lines = lines[..at].to_vec();
        cut_lines.push(serde_json::json!("Log truncated"));
        let mut cut = logs_only.clone();
        cut["meta"]["logMessages"] = serde_json::json!(cut_lines);
        let c = swaps_in_tx(&cut);
        assert!(c.cut && c.from_logs && c.swaps.is_empty());
    }

    /// The graduation recorded for the live watch: pump.fun's migration
    /// event names the curve the coin left.
    #[test]
    fn a_graduation_names_its_curve() {
        let tx = fixture("graduation-tx.json")["result"].clone();
        let logs: Vec<&str> = tx["meta"]["logMessages"]
            .as_array()
            .unwrap()
            .iter()
            .filter_map(Value::as_str)
            .collect();
        let m = from_logs(&logs)
            .events
            .iter()
            .find_map(migration)
            .expect("a migration event");
        assert_eq!(m.mint, "8n3E1vXxfoeRGKXpdhMUQpzXJjV9S6MpVijdWLF7Q1VD");
        assert_eq!(m.pool, "DyNSwFxkV2XroiAEvNC2CcXTCFCsofsRCT7YgZePJUXu");
        assert_eq!(m.curve, "8BmDrwFMRyEBvt57igc6tCqrhJgKjCqFnoQRxxBQAs6C");
    }

    fn perceive_fixture(name: &str) -> Vec<u8> {
        let path = format!(
            "{}/../perceive/tests/fixtures/{name}",
            env!("CARGO_MANIFEST_DIR")
        );
        hex(&std::fs::read_to_string(path).unwrap())
    }

    /// The perceive crate's recorded swap events (inner-instruction form)
    /// read the same here as there.
    #[test]
    fn swap_events_agree_with_the_engines_reader() {
        for name in ["pumpswap_buy_event.hex", "pumpswap_sell_event.hex"] {
            let raw = perceive_fixture(name);
            let theirs = mb_perceive::solana::pumpswap::decode_swap_event(&raw).unwrap();
            let e = Emitted {
                program: PUMPSWAP_PROGRAM.into(),
                data: raw[8..].to_vec(),
                depth: None,
                caller: None,
            };
            let ours = swap(&e).unwrap();
            assert_eq!(ours.buy, theirs.buy, "{name}");
            assert_eq!(ours.pool.as_deref(), Some(theirs.pool.to_string().as_str()));
            assert_eq!(ours.token, theirs.base_amount);
            assert_eq!(ours.sol, theirs.quote_amount);
            assert_eq!(ours.pool_token, theirs.base_reserves);
            assert_eq!(ours.pool_sol, theirs.quote_reserves);
            // From another program, it isn't one.
            let other = Emitted {
                program: PUMP_PROGRAM.into(),
                ..e
            };
            assert_eq!(swap(&other), None);
        }
    }

    #[test]
    fn the_invoke_stack_decides_who_wrote_a_line() {
        let data = base64::engine::general_purpose::STANDARD.encode([1u8, 2, 3]);
        let logs = vec![
            "Program A invoke [1]".to_string(),
            "Program B invoke [2]".to_string(),
            format!("Program data: {data}"),
            "Program B consumed 10 of 20 compute units".to_string(),
            "Program B success".to_string(),
            format!("Program data: {data}"),
            "Program log: Program data: AAAA".to_string(),
            "Program A success".to_string(),
            format!("Program data: {data}"),
        ];
        let l = from_logs(&logs);
        assert!(!l.truncated);
        let who: Vec<(&str, Option<u8>, Option<&str>)> = l
            .events
            .iter()
            .map(|e| (e.program.as_str(), e.depth, e.caller.as_deref()))
            .collect();
        assert_eq!(who, vec![("B", Some(2), Some("A")), ("A", Some(1), None)]);
        let cut = vec![
            "Program A invoke [1]".to_string(),
            "Log truncated".to_string(),
            format!("Program data: {data}"),
        ];
        let l = from_logs(&cut);
        assert!(l.truncated && l.events.is_empty());
    }

    #[test]
    fn slippage_reads_each_bound_its_own_way() {
        let base = Swap {
            venue: Venue::PumpSwap,
            buy: true,
            ts: 0,
            pool: None,
            mint: None,
            wallet: String::new(),
            token: 1_000,
            sol: 1_000,
            wallet_sol: 1_010,
            fees: 10,
            limit: Some(1_100),
            min_token: Some(0),
            pool_sol: 0,
            pool_token: 0,
            ix_name: None,
        };
        // Paid 1,010 with a bound of 1,100: 8.9%.
        assert_eq!(base.slippage_bps(), Some(891));
        // An exact-SOL buy (the bound is what it spent, fees included) is
        // bound by the least coin: 900 of 1,000 is 10%; none is any price.
        let exact = Swap {
            sol: 1_010,
            wallet_sol: 1_010,
            limit: Some(1_010),
            min_token: Some(900),
            ..base.clone()
        };
        assert_eq!(exact.slippage_bps(), Some(1_000));
        let exact_any = Swap {
            min_token: Some(0),
            ..exact.clone()
        };
        assert_eq!(exact_any.slippage_bps(), Some(ANY_PRICE_BPS));
        let no_max = Swap {
            limit: Some(u64::MAX),
            ..base.clone()
        };
        assert_eq!(no_max.slippage_bps(), Some(ANY_PRICE_BPS));
        // A sell taking anything: any price; one taking 950 of 1,000: 5%.
        let sell = Swap {
            buy: false,
            wallet_sol: 1_000,
            limit: Some(0),
            ..base.clone()
        };
        assert_eq!(sell.slippage_bps(), Some(ANY_PRICE_BPS));
        let sell = Swap {
            limit: Some(950),
            ..sell
        };
        assert_eq!(sell.slippage_bps(), Some(500));
        assert_eq!(
            Swap {
                limit: None,
                ..sell
            }
            .slippage_bps(),
            None
        );
    }
}

//! What a landed transaction actually did, read from the chain
//! (`getTransaction`, JSON encoding), in the terms of the engine's `Fill`.
//!
//! - Amounts: the owner's balance changes per mint. SOL counts the owner's
//!   (and payer's) lamports and wrapped-SOL token accounts together, with
//!   the network costs added back, so wrapping, unwrapping and rent don't
//!   read as trading.
//! - Network costs: the fee (5,000 lamports a signature, the rest is the
//!   priority fee), the tip (what the tip accounts received), and rent:
//!   lamports into accounts the transaction created, less lamports out of
//!   accounts it closed (a wrapped-SOL account's token amount is not rent).
//! - Legs: the route's first input and last output from the balances;
//!   PumpSwap legs from the program's own swap event (amounts and pool
//!   fees), the one whose trader accounts are the owner's for the leg's
//!   mints (never a swap Jupiter routed through PumpSwap for a hop leg,
//!   whatever the order); a Jupiter leg's other side from the balances of the mint it
//!   shares with the next or previous leg.

use std::collections::HashMap;

use anyhow::{Context, Result, anyhow};
use mb_contracts::exec::{Intent, LegFill, NetworkCost, Venue};
use serde_json::Value;
use solana_address::Address;

use crate::addr;
use crate::authority::Authority;
use crate::programs::{LAMPORTS_PER_SIGNATURE, NATIVE_MINT};
use crate::pumpswap::{SwapEvent, ix};

/// Whose balances a fill is read from.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FillCtx {
    pub owner: Address,
    pub payer: Address,
    /// Accounts a tip can go to (Helius's sender's, Jito's).
    pub tip_accounts: Vec<Address>,
}

impl FillCtx {
    pub fn new(a: &dyn Authority, tip_accounts: Vec<Address>) -> Self {
        Self {
            owner: a.owner(),
            payer: a.payer(),
            tip_accounts,
        }
    }
}

/// A live transaction's fill, as the chain recorded it. The engine turns
/// it into its `Fill` record (fields named alike mean the same).
#[derive(Clone, Debug, PartialEq)]
pub struct LiveFill {
    pub signature: String,
    /// It landed and succeeded.
    pub ok: bool,
    /// The transaction's error (JSON), when it landed and failed.
    pub failure: String,
    pub slot: u64,
    /// The block's time, Unix seconds, if the node knows it.
    pub block_time: Option<i64>,
    /// The asset leg's (the PumpSwap leg in the intent's pool), as `Fill`:
    /// quote spent and base received for a buy, base sold and quote
    /// received for a sell.
    pub amount_in: u64,
    pub amount_out: u64,
    /// That leg's pool fees, in its quote mint.
    pub fees_quote: u64,
    /// The route's: the first leg's input spent and the last leg's output
    /// received (USDC in USDC mode).
    pub route_in: u64,
    pub route_out: u64,
    /// Each leg as it filled (none when the transaction failed).
    pub legs: Vec<LegFill>,
    /// What the transaction paid the network, whether or not it succeeded.
    pub network: NetworkCost,
    pub compute_units: Option<u64>,
}

struct TokenBal {
    mint: Address,
    owner: Option<Address>,
    amount: u64,
}

fn token_balances(v: &Value) -> HashMap<usize, TokenBal> {
    v.as_array()
        .into_iter()
        .flatten()
        .filter_map(|b| {
            Some((
                b["accountIndex"].as_u64()? as usize,
                TokenBal {
                    mint: b["mint"].as_str()?.parse().ok()?,
                    owner: b["owner"].as_str().and_then(|o| o.parse().ok()),
                    amount: b["uiTokenAmount"]["amount"].as_str()?.parse().ok()?,
                },
            ))
        })
        .collect()
}

fn u64s(v: &Value, what: &str) -> Result<Vec<u64>> {
    v.as_array()
        .with_context(|| what.to_string())?
        .iter()
        .map(|x| x.as_u64().with_context(|| what.to_string()))
        .collect()
}

fn keys(v: &Value) -> Result<Vec<Address>> {
    let mut out = vec![];
    let lists = [
        &v["transaction"]["message"]["accountKeys"],
        &v["meta"]["loadedAddresses"]["writable"],
        &v["meta"]["loadedAddresses"]["readonly"],
    ];
    for l in lists {
        for k in l.as_array().into_iter().flatten() {
            out.push(
                k.as_str()
                    .and_then(|s| s.parse().ok())
                    .ok_or_else(|| anyhow!("bad account key"))?,
            );
        }
    }
    Ok(out)
}

/// Reads a fill from a `getTransaction` result (JSON encoding).
pub fn parse_fill(v: &Value, intent: &Intent, ctx: &FillCtx) -> Result<LiveFill> {
    let meta = &v["meta"];
    anyhow::ensure!(meta.is_object(), "the transaction has no meta");
    let keys = keys(v)?;
    let pre = u64s(&meta["preBalances"], "preBalances")?;
    let post = u64s(&meta["postBalances"], "postBalances")?;
    anyhow::ensure!(
        pre.len() == keys.len() && post.len() == keys.len(),
        "balances don't match the account keys"
    );
    let pre_tok = token_balances(&meta["preTokenBalances"]);
    let post_tok = token_balances(&meta["postTokenBalances"]);
    let fee = meta["fee"].as_u64().context("fee")?;
    let signatures = v["transaction"]["signatures"]
        .as_array()
        .map_or(1, |s| s.len()) as u64;
    let base = (LAMPORTS_PER_SIGNATURE * signatures).min(fee);
    let ok = meta["err"].is_null();

    let native = |t: Option<&TokenBal>| t.filter(|t| t.mint == NATIVE_MINT).map_or(0, |t| t.amount);
    let mut tip: i128 = 0;
    let mut rent: i128 = 0;
    let mut lamports_delta: i128 = 0;
    for (i, k) in keys.iter().enumerate() {
        let (a, b) = (pre[i] as i128, post[i] as i128);
        if ctx.tip_accounts.contains(k) {
            tip += b - a;
        } else if *k == ctx.owner || *k == ctx.payer {
            lamports_delta += b - a;
        } else if a == 0 && b > 0 {
            rent += b - native(post_tok.get(&i)) as i128;
        } else if a > 0 && b == 0 {
            rent -= a - native(pre_tok.get(&i)) as i128;
        }
    }
    let network = NetworkCost {
        base,
        priority: fee - base,
        tip: tip.max(0) as u64,
        rent: rent as i64,
    };

    // The owner's change per mint (SOL: lamports and wrapped SOL, costs
    // added back).
    let mut deltas: HashMap<Address, i128> = HashMap::new();
    let idx: std::collections::BTreeSet<usize> =
        pre_tok.keys().chain(post_tok.keys()).copied().collect();
    for i in idx {
        let (a, b) = (pre_tok.get(&i), post_tok.get(&i));
        let Some(t) = b.or(a) else { continue };
        if t.owner != Some(ctx.owner) {
            continue;
        }
        *deltas.entry(t.mint).or_default() +=
            b.map_or(0, |x| x.amount) as i128 - a.map_or(0, |x| x.amount) as i128;
    }
    *deltas.entry(NATIVE_MINT).or_default() +=
        lamports_delta + fee as i128 + network.tip as i128 + rent;
    let delta = |m: &Address| deltas.get(m).copied().unwrap_or(0);

    let events: Vec<SwapEvent> = meta["innerInstructions"]
        .as_array()
        .into_iter()
        .flatten()
        .flat_map(|g| g["instructions"].as_array().into_iter().flatten())
        .filter_map(|ix| bs58::decode(ix["data"].as_str()?).into_vec().ok())
        .filter_map(|d| SwapEvent::decode(&d))
        .collect();

    let slot = v["slot"].as_u64().context("slot")?;
    let route = &intent.route.legs;
    let mut legs = vec![];
    if ok && !route.is_empty() {
        let n = route.len();
        let mut ins: Vec<Option<u64>> = vec![None; n];
        let mut outs: Vec<Option<u64>> = vec![None; n];
        let mut fees = vec![0u64; n];
        ins[0] = Some((-delta(&addr(&route[0].mint_in))).max(0) as u64);
        outs[n - 1] = Some(delta(&addr(&route[n - 1].mint_out)).max(0) as u64);
        // A leg's own swap event is the one that moved the owner's token
        // accounts for the leg's mints, in the leg's direction (the
        // accounts `build` gave its swap). Events from swaps Jupiter routed
        // through PumpSwap for a hop leg are in other mints (or other
        // accounts) and never match: order alone can't tell them apart.
        let mut used = vec![false; events.len()];
        for (i, l) in route.iter().enumerate() {
            if l.venue != Venue::PumpSwap {
                continue;
            }
            let (mint_in, mint_out) = (addr(&l.mint_in), addr(&l.mint_out));
            let atas = |mint: &Address| {
                [ix::TOKEN_PROGRAM_ID, ix::TOKEN_2022_PROGRAM_ID]
                    .map(|p| ix::ata(&ctx.owner, &p, mint))
            };
            let (in_atas, out_atas) = (atas(&mint_in), atas(&mint_out));
            let mine = |e: &SwapEvent| {
                let (base, quote) = if e.buy {
                    (&out_atas, &in_atas)
                } else {
                    (&in_atas, &out_atas)
                };
                base.contains(&e.user_base_token_account)
                    && quote.contains(&e.user_quote_token_account)
            };
            let j = (0..events.len())
                .find(|&j| !used[j] && mine(&events[j]))
                .ok_or_else(|| anyhow!("no swap event for leg {i}"))?;
            used[j] = true;
            let e = &events[j];
            let (a, b) = if e.buy {
                (e.trader_quote(), e.base_amount)
            } else {
                (e.base_amount, e.trader_quote())
            };
            ins[i].get_or_insert(a);
            outs[i].get_or_insert(b);
            fees[i] = e.fees();
        }
        // An external leg's unknown side: the owner's change in that mint
        // is what the other legs moved in it plus what this one did.
        for i in 0..n {
            let others = |m: Address, ins: &[Option<u64>], outs: &[Option<u64>]| -> i128 {
                (0..n)
                    .filter(|&j| j != i)
                    .map(|j| {
                        let mut s = 0i128;
                        if addr(&route[j].mint_out) == m {
                            s += outs[j].unwrap_or(0) as i128;
                        }
                        if addr(&route[j].mint_in) == m {
                            s -= ins[j].unwrap_or(0) as i128;
                        }
                        s
                    })
                    .sum()
            };
            if ins[i].is_none() {
                let m = addr(&route[i].mint_in);
                ins[i] = Some((others(m, &ins, &outs) - delta(&m)).max(0) as u64);
            }
            if outs[i].is_none() {
                let m = addr(&route[i].mint_out);
                outs[i] = Some((delta(&m) - others(m, &ins, &outs)).max(0) as u64);
            }
        }
        for (i, l) in route.iter().enumerate() {
            legs.push(LegFill {
                venue: l.venue,
                pool: l.pool,
                amount_in: ins[i].unwrap_or(0),
                amount_out: outs[i].unwrap_or(0),
                fees: fees[i],
                slot: if l.venue.modelled() { slot } else { 0 },
            });
        }
    }
    let asset = legs
        .iter()
        .position(|l| l.pool == Some(intent.instrument))
        .or_else(|| legs.iter().rposition(|l| l.venue.modelled()));
    let pick = asset.map(|i| &legs[i]);
    Ok(LiveFill {
        signature: v["transaction"]["signatures"][0]
            .as_str()
            .unwrap_or("")
            .to_string(),
        ok,
        failure: if ok {
            String::new()
        } else {
            meta["err"].to_string()
        },
        slot,
        block_time: v["blockTime"].as_i64(),
        amount_in: pick.map_or(0, |l| l.amount_in),
        amount_out: pick.map_or(0, |l| l.amount_out),
        fees_quote: pick.map_or(0, |l| l.fees),
        route_in: legs.first().map_or(0, |l| l.amount_in),
        route_out: legs.last().map_or(0, |l| l.amount_out),
        legs,
        network,
        compute_units: meta["computeUnitsConsumed"].as_u64(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use mb_contracts::exec::{Leg, Purpose, Route, Side, Stages};
    use mb_types::InstrumentId;
    use serde_json::json;

    fn k(b: u8) -> Address {
        Address::new_from_array([b; 32])
    }

    /// The owner's associated token account for `mint` (SPL Token).
    fn ata(mint: Address) -> Address {
        ix::ata(&k(9), &ix::TOKEN_PROGRAM_ID, &mint)
    }

    /// A PumpSwap buy event's bytes (the fields `SwapEvent::decode` reads),
    /// the trader's base and quote token accounts the owner's ATAs for
    /// `base_mint` and `quote_mint`.
    fn buy_event(
        (base_mint, quote_mint): (Address, Address),
        base: u64,
        quote_with_lp: u64,
        lp: u64,
        protocol: u64,
        creator: u64,
    ) -> Vec<u8> {
        let mut d = vec![0u8; 445];
        let put = |d: &mut Vec<u8>, o: usize, x: u64| d[o..o + 8].copy_from_slice(&x.to_le_bytes());
        let key = |d: &mut Vec<u8>, o: usize, a: Address| d[o..o + 32].copy_from_slice(a.as_ref());
        key(&mut d, 14 * 8 + 2 * 32, ata(base_mint));
        key(&mut d, 14 * 8 + 3 * 32, ata(quote_mint));
        put(&mut d, 8, base);
        put(&mut d, 9 * 8, lp);
        put(&mut d, 11 * 8, protocol);
        put(&mut d, 12 * 8, quote_with_lp);
        put(&mut d, 14 * 8 + 7 * 32 + 8, creator);
        let mut out = vec![0xe4, 0x45, 0xa5, 0x2e, 0x51, 0xcb, 0x9a, 0x1d];
        out.extend([103, 244, 82, 31, 44, 245, 119, 119]);
        out.extend(d);
        out
    }

    fn hop_intent() -> Intent {
        let (usdc, wsol, base) = (pubkey(k(30)), pubkey(NATIVE_MINT), pubkey(k(31)));
        let leg = |venue, pool, mint_in, mint_out, amount_in, expected_out| Leg {
            venue,
            pool,
            quote: None,
            mint_in,
            mint_out,
            amount_in,
            expected_out,
            expected_fees: 0,
        };
        Intent {
            id: 1,
            policy: "p".into(),
            policy_hash: [0; 32],
            instrument: InstrumentId(4),
            asset: base,
            route: Route {
                purpose: Purpose::Enter,
                legs: vec![
                    leg(Venue::Jupiter, None, usdc, wsol, 15_000_000, 100_000_000),
                    leg(
                        Venue::PumpSwap,
                        Some(InstrumentId(4)),
                        wsol,
                        base,
                        100_000_000,
                        5_000_000_000,
                    ),
                ],
            },
            side: Side::Buy,
            position: 1,
            amount_in: 100_000_000,
            expected_out: 5_000_000_000,
            expected_price: 0.0,
            reason: "entry".into(),
            slot: 0,
            stages: Stages::default(),
            inputs: vec![],
        }
    }

    fn pubkey(a: Address) -> mb_types::Pubkey {
        crate::pubkey(&a)
    }

    fn tx(ok: bool) -> Value {
        tx_with(ok, false)
    }

    /// `jupiter_via_pumpswap`: Jupiter routed the hop (USDC → SOL) through
    /// a PumpSwap SOL/USDC pool, so that swap's event comes first.
    fn tx_with(ok: bool, jupiter_via_pumpswap: bool) -> Value {
        let (o, usdc_ata, base_ata, tip) = (k(9), k(10), k(11), k(12));
        let (rent, fee, tipped) = (2_039_280u64, 7_000u64, 1_000_000u64);
        let o_post = if ok {
            10_000_000_000 + 99_000_000 - 98_000_000 - fee - tipped - rent
        } else {
            10_000_000_000 - fee
        };
        let tok = |i: usize, mint: Address, amount: u64| {
            json!({"accountIndex": i, "mint": mint.to_string(), "owner": o.to_string(),
                   "uiTokenAmount": {"amount": amount.to_string(), "decimals": 6}})
        };
        let data = bs58::encode(buy_event(
            (k(31), NATIVE_MINT),
            5_000_000_000,
            97_000_000,
            200_000,
            700_000,
            300_000,
        ))
        .into_string();
        json!({
            "slot": 900, "blockTime": 1_796_646_800,
            "transaction": {
                "signatures": ["5sig"],
                "message": {"accountKeys": [o.to_string(), usdc_ata.to_string(), base_ata.to_string(), tip.to_string()]},
            },
            "meta": {
                "err": if ok { Value::Null } else { json!({"InstructionError": [9, {"Custom": 6004}]}) },
                "fee": fee,
                "preBalances": [10_000_000_000u64, 2_039_280, 0, 1_000_000_000],
                "postBalances": if ok {
                    json!([o_post, 2_039_280, rent, 1_000_000_000 + tipped])
                } else {
                    json!([o_post, 2_039_280, 0, 1_000_000_000])
                },
                "preTokenBalances": [tok(1, k(30), 100_000_000)],
                "postTokenBalances": if ok {
                    json!([tok(1, k(30), 85_000_000), tok(2, k(31), 5_000_000_000u64)])
                } else {
                    json!([tok(1, k(30), 100_000_000)])
                },
                "innerInstructions": match (ok, jupiter_via_pumpswap) {
                    (false, _) => json!([]),
                    (true, false) => json!([{"index": 9, "instructions": [{"programIdIndex": 0, "accounts": [], "data": data}]}]),
                    (true, true) => {
                        // The hop's swap on a SOL (base) / USDC (quote)
                        // pool: 15 USDC in, 99 SOL out, its own fees.
                        let hop = bs58::encode(buy_event(
                            (NATIVE_MINT, k(30)),
                            99_000_000,
                            14_900_000,
                            40_000,
                            50_000,
                            10_000,
                        ))
                        .into_string();
                        json!([
                            {"index": 7, "instructions": [{"programIdIndex": 0, "accounts": [], "data": hop, "stackHeight": 3}]},
                            {"index": 9, "instructions": [{"programIdIndex": 0, "accounts": [], "data": data, "stackHeight": 2}]},
                        ])
                    }
                },
                "loadedAddresses": {"writable": [], "readonly": []},
                "computeUnitsConsumed": 321_000,
            }
        })
    }

    /// A USDC-mode entry: the hop's SOL out is solved from the owner's SOL
    /// change and the buy's own event; the costs come apart exactly.
    #[test]
    fn a_hop_route_reads_each_leg() {
        let ctx = FillCtx {
            owner: k(9),
            payer: k(9),
            tip_accounts: vec![k(12)],
        };
        let f = parse_fill(&tx(true), &hop_intent(), &ctx).unwrap();
        assert!(f.ok && f.failure.is_empty());
        assert_eq!(
            f.network,
            NetworkCost {
                base: 5_000,
                priority: 2_000,
                tip: 1_000_000,
                rent: 2_039_280
            }
        );
        assert_eq!((f.route_in, f.route_out), (15_000_000, 5_000_000_000));
        assert_eq!(f.legs[0].venue, Venue::Jupiter);
        assert_eq!(
            (f.legs[0].amount_in, f.legs[0].amount_out),
            (15_000_000, 99_000_000)
        );
        assert_eq!(f.legs[0].slot, 0);
        assert_eq!(
            (f.legs[1].amount_in, f.legs[1].amount_out),
            (98_000_000, 5_000_000_000)
        );
        assert_eq!(f.legs[1].fees, 1_200_000);
        assert_eq!(f.legs[1].slot, 900);
        // The asset leg is the fill's.
        assert_eq!(
            (f.amount_in, f.amount_out, f.fees_quote),
            (98_000_000, 5_000_000_000, 1_200_000)
        );
        assert_eq!(
            (f.slot, f.block_time, f.compute_units),
            (900, Some(1_796_646_800), Some(321_000))
        );
        assert_eq!(f.signature, "5sig");
    }

    /// The hop leg's Jupiter route itself swapped through PumpSwap, and
    /// that swap's event comes first: it is not the asset leg's. Every
    /// number is the same as when Jupiter used another venue.
    #[test]
    fn a_pumpswap_event_inside_the_jupiter_hop_is_not_the_asset_legs() {
        let ctx = FillCtx {
            owner: k(9),
            payer: k(9),
            tip_accounts: vec![k(12)],
        };
        let plain = parse_fill(&tx(true), &hop_intent(), &ctx).unwrap();
        let f = parse_fill(&tx_with(true, true), &hop_intent(), &ctx).unwrap();
        assert_eq!(
            (f.amount_in, f.amount_out, f.fees_quote),
            (98_000_000, 5_000_000_000, 1_200_000)
        );
        assert_eq!(
            (f.legs[0].amount_in, f.legs[0].amount_out),
            (15_000_000, 99_000_000)
        );
        assert_eq!(f.legs[0].fees, 0);
        assert_eq!(f, plain);
    }

    /// Only the hop's event (none in the asset leg's own accounts): the
    /// fill is refused rather than read from the wrong swap.
    #[test]
    fn a_leg_without_its_own_event_is_refused() {
        let ctx = FillCtx {
            owner: k(9),
            payer: k(9),
            tip_accounts: vec![k(12)],
        };
        let mut v = tx_with(true, true);
        v["meta"]["innerInstructions"]
            .as_array_mut()
            .unwrap()
            .truncate(1);
        let e = parse_fill(&v, &hop_intent(), &ctx).unwrap_err();
        assert!(e.to_string().contains("no swap event for leg 1"), "{e}");
    }

    /// A failed transaction: no legs, no amounts; only the fee paid.
    #[test]
    fn a_failed_transaction_pays_only_its_fee() {
        let ctx = FillCtx {
            owner: k(9),
            payer: k(9),
            tip_accounts: vec![k(12)],
        };
        let f = parse_fill(&tx(false), &hop_intent(), &ctx).unwrap();
        assert!(!f.ok);
        assert!(f.failure.contains("6004"));
        assert!(f.legs.is_empty());
        assert_eq!(
            (f.amount_in, f.amount_out, f.route_in, f.route_out),
            (0, 0, 0, 0)
        );
        assert_eq!(
            f.network,
            NetworkCost {
                base: 5_000,
                priority: 2_000,
                tip: 0,
                rent: 0
            }
        );
        assert_eq!(f.network.total(), 7_000);
    }

    #[test]
    fn a_transaction_without_meta_is_refused() {
        let ctx = FillCtx {
            owner: k(9),
            payer: k(9),
            tip_accounts: vec![],
        };
        assert!(parse_fill(&json!({"slot": 1}), &hop_intent(), &ctx).is_err());
    }
}

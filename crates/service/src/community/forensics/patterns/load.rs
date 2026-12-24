//! What a run reads for the patterns, on top of the tape it already holds:
//! every swap of its coins with amounts and the pool's reserves (the tape's
//! complete windows, and the longer windows read for flagged coins, inside
//! their complete reads), turned into plays chunk by chunk (the raw swaps
//! of one chunk at a time); each coin's coverage; and the trade histories
//! read for its wallets (complete reads, and what partial ones covered).
//! Nothing outside coverage is read: a coin or wallet not read is missing,
//! never quiet.

use std::collections::HashMap;

use chrono::{DateTime, Duration, Utc};
use mb_store::community_forensics::Resolved;
use mb_store::community_forensics_patterns as store;
use serde_json::json;

use super::super::tape::{CHUNK, Id, Swap, Tape, tx_hash};
use super::{Cfg, Cover, Data, History, SLOTS_PER_S, Sample, Trade, plays_from};

/// Block times a run's coins' windows can reach beyond the span: the curve
/// before graduation, the longer windows after (at most six hours).
pub fn bounds(from: DateTime<Utc>, to: DateTime<Utc>) -> (DateTime<Utc>, DateTime<Utc>) {
    (from - Duration::hours(2), to + Duration::hours(7))
}

/// A stored swap as a pattern trade (`None` when its coin isn't the run's).
pub fn trade(t: &mut Tape, index: &HashMap<String, u32>, s: &store::SwapFull) -> Option<Trade> {
    let coin = *index.get(&s.mint)?;
    let exact_sol = s
        .ix_name
        .as_deref()
        .is_some_and(|n| n.contains("exact_quote_in") || n.contains("exact_sol_in"));
    let (chosen, chosen_sol) = if exact_sol {
        (s.sol_raw, true)
    } else {
        (s.token_raw, false)
    };
    let px = if s.pool_sol_raw > 0 && s.pool_token_raw > 0 {
        (s.pool_sol_raw as f64 / s.pool_token_raw as f64).ln()
    } else {
        0.0
    };
    Some(Trade {
        slot: s.slot,
        at: s.at.timestamp(),
        coin,
        wallet: t.names.id(&s.wallet),
        buy: s.buy,
        sol: s.wallet_sol_raw as f64 / 1e9,
        token: s.token_raw as f64,
        chosen,
        chosen_sol,
        px,
    })
}

/// A longer window's swap in the tape's compact form (for the confound
/// filters, `confound::classify_more`).
pub fn extra_swap(t: &mut Tape, s: &store::SwapFull, x: &Trade) -> Swap {
    Swap {
        slot: x.slot,
        tx: tx_hash(&s.signature),
        coin: x.coin,
        wallet: x.wallet,
        payer: t.names.id(&s.fee_payer),
        ix: s.ix,
        buy: x.buy,
    }
}

fn hex(b: &[u8]) -> String {
    b.iter().map(|x| format!("{x:02x}")).collect()
}

/// Reads the patterns' data for the run's tape (when `community.wallets
/// .patterns` is on) and puts it on the tape. Histories are read as of
/// `now`: coverage older than the trades' retention (the swaps are gone)
/// is cut off, and a history cut there has an unknown first activity
/// (review F1).
pub async fn attach(pg: &sqlx::PgPool, t: &mut Tape, now: DateTime<Utc>) -> anyhow::Result<()> {
    let cfg = Cfg::load(pg).await?;
    if !cfg.on || t.coins.is_empty() {
        t.patterns = None;
        return Ok(());
    }
    let from = DateTime::from_timestamp(t.from, 0).unwrap_or_default();
    let to = DateTime::from_timestamp(t.to, 0).unwrap_or_default();
    let (lo, hi) = bounds(from, to);
    let mints: Vec<String> = t.coins.iter().map(|c| c.mint.clone()).collect();
    let index: HashMap<String, u32> = mints
        .iter()
        .enumerate()
        .map(|(i, m)| (m.clone(), i as u32))
        .collect();
    let mut d = Data {
        cover: super::default_cover(t),
        max_lag: (cfg.max_lag_s as f64 * SLOTS_PER_S).round() as i64,
        ..Data::default()
    };
    let mut swaps = 0usize;
    for chunk in mints.chunks(CHUNK) {
        let rows = store::swaps_full_of(pg, chunk, lo, hi).await?;
        swaps += rows.len();
        let mut trades: Vec<Trade> = Vec::with_capacity(rows.len());
        for s in &rows {
            let Some(x) = trade(t, &index, s) else {
                continue;
            };
            // The longer windows' swaps, for the confound filters too.
            if s.extended {
                d.extra.push(extra_swap(t, s, &x));
            }
            trades.push(x);
        }
        d.plays.extend(plays_from(trades));
    }
    d.plays.shrink_to_fit();
    d.extra.shrink_to_fit();
    d.sort();
    // Coverage: the complete windows' spans, in slots from the graduation.
    let mut spans: HashMap<u32, (i64, i64, bool)> = HashMap::new();
    for s in store::spans_of(pg, &mints).await? {
        let Some(&c) = index.get(&s.mint) else {
            continue;
        };
        let e = spans.entry(c).or_insert((i64::MAX, i64::MIN, false));
        e.0 = e.0.min(s.from_at.timestamp());
        e.1 = e.1.max(s.to_at.timestamp());
        e.2 |= s.extended;
    }
    let mut extended = 0;
    for (c, (f, to_s, ext)) in spans {
        let coin = &t.coins[c as usize];
        let slot =
            |at: i64| coin.anchor + ((at - coin.graduated_at) as f64 * SLOTS_PER_S).round() as i64;
        d.cover[c as usize] = Cover {
            from_slot: slot(f),
            to_slot: slot(to_s),
            extended: ext,
        };
        extended += usize::from(ext);
    }
    // Trade histories read for the run's wallets.
    let mut wallets: Vec<String> = d
        .plays
        .iter()
        .map(|p| p.wallet)
        .collect::<std::collections::BTreeSet<Id>>()
        .into_iter()
        .map(|w| t.name(w).to_string())
        .collect();
    wallets.sort();
    let horizon = now - store::trades_retention(pg).await?;
    let mut since = i64::MAX;
    for s in store::history_spans(pg, &wallets, horizon).await? {
        let id = t.names.id(&s.wallet);
        let h = d.histories.entry(id).or_default();
        h.spans.push((s.from_at.timestamp(), s.to_at.timestamp()));
        h.partial |= s.partial;
        h.clipped |= s.clipped;
        h.evidence.extend(s.evidence.iter().map(|e| hex(e)));
        since = since.min(s.from_at.timestamp());
    }
    let with: Vec<String> = d.histories.keys().map(|w| t.name(*w).to_string()).collect();
    let mut history_swaps = 0usize;
    if !with.is_empty() {
        let since = DateTime::from_timestamp(since, 0)
            .unwrap_or_default()
            .max(horizon);
        // Per wallet: swaps counted, and its latest (a sample at the 1st,
        // 2nd, 4th, 8th... swap and the last).
        let mut seen: HashMap<Id, (u64, Option<Sample>)> = HashMap::new();
        for h in store::history_trades(pg, &with, since).await? {
            let Some(id) = t.names.get(&h.wallet) else {
                continue;
            };
            let key = d.keys.id(&h.coin);
            let at = h.at.timestamp();
            if let Some(x) = d.histories.get_mut(&id).filter(|x| x.covers(at)) {
                x.times.push(at);
                x.coins.insert(key);
                history_swaps += 1;
                let sample = Sample {
                    at,
                    signature: h.signature.clone(),
                    evidence: hex(&h.evidence),
                };
                let e = seen.entry(id).or_default();
                e.0 += 1;
                if e.0.is_power_of_two() {
                    x.samples.push(sample.clone());
                }
                e.1 = Some(sample);
            }
        }
        for (id, (_, last)) in seen {
            if let (Some(x), Some(last)) = (d.histories.get_mut(&id), last)
                && !x.samples.contains(&last)
            {
                x.samples.push(last);
            }
        }
    }
    for h in d.histories.values_mut() {
        h.times.sort_unstable();
        h.spans.sort_unstable();
        h.samples.sort();
    }
    d.histories.retain(|_, h: &mut History| !h.spans.is_empty());
    d.read = json!({
        "swaps_with_amounts": swaps,
        "coins_extended": extended,
        "wallets_with_history": d.histories.len(),
        "history_swaps": history_swaps,
        "words": "Plays come from complete windows only (the tape's and the longer windows read for flagged coins); histories from complete reads and what partial reads covered.",
    });
    t.patterns = Some(Box::new(d));
    Ok(())
}

/// The longer windows' swaps behind links, read back like the tape's.
pub async fn resolve(
    pg: &sqlx::PgPool,
    wanted: &[(String, String, i64, bool)],
    lo: DateTime<Utc>,
    hi: DateTime<Utc>,
) -> anyhow::Result<Vec<Resolved>> {
    store::resolve(pg, wanted, lo, hi + Duration::hours(7)).await
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn stored_swaps_become_trades_with_their_chosen_amount() {
        let mut t = Tape::default();
        let index: HashMap<String, u32> = [("M".to_string(), 0u32)].into_iter().collect();
        let s = store::SwapFull {
            at: DateTime::from_timestamp(1_800_000_000, 0).unwrap(),
            slot: 10,
            mint: "M".into(),
            wallet: "W".into(),
            buy: true,
            token_raw: 1_000,
            sol_raw: 500_000_000,
            wallet_sol_raw: 506_000_000,
            pool_sol_raw: 100,
            pool_token_raw: 10,
            ix_name: Some("buy_exact_quote_in".into()),
            signature: "S".into(),
            ix: 0,
            fee_payer: "W".into(),
            extended: false,
        };
        let x = trade(&mut t, &index, &s).unwrap();
        assert_eq!((x.chosen, x.chosen_sol), (500_000_000, true));
        assert!((x.sol - 0.506).abs() < 1e-9);
        assert!((x.px - 10f64.ln()).abs() < 1e-12);
        let y = trade(
            &mut t,
            &index,
            &store::SwapFull {
                ix_name: Some("buy".into()),
                ..s.clone()
            },
        )
        .unwrap();
        assert_eq!((y.chosen, y.chosen_sol), (1_000, false));
        assert!(
            trade(
                &mut t,
                &index,
                &store::SwapFull {
                    mint: "X".into(),
                    ..s
                }
            )
            .is_none()
        );
    }
}

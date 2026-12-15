//! The recorded-market driver: makes a pool on the twin follow a recorded
//! reserves path, so prices move under our transactions as they did in
//! the market. Each point sets the pool's vault balances (and its virtual
//! quote reserves, when recorded) with Surfpool's `surfnet_setAccount`.
//!
//! Paths come from the brain's event log (`PoolReserves` events of one
//! pool, in `available_at` order) or from a CSV file:
//!
//! ```text
//! at_us,base_raw,quote_raw[,virtual_quote]
//! 0,206900000000000,84990000000,0
//! 400000,206800000000000,85030000000,0
//! ```
//!
//! `at_us` is microseconds (absolute or from the start; only differences
//! are used).

use std::path::Path;
use std::time::Duration;

use anyhow::{Context, Result, bail};
use mb_contracts::event::Body;
use mb_contracts::log::{SegmentReader, segments};
use mb_types::Pubkey;
use mb_venue_check::pumpswap::{PoolState, pool_offsets};
use solana_account::Account;
use solana_address::Address;

use crate::rpc::Rpc;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ReservesPoint {
    pub at_us: i64,
    pub base_raw: u64,
    pub quote_raw: u64,
    /// The pool's virtual quote reserves; `None` leaves them as they are.
    pub virtual_quote: Option<i64>,
}

pub fn parse_csv(s: &str) -> Result<Vec<ReservesPoint>> {
    let mut out = Vec::new();
    for (i, line) in s.lines().enumerate() {
        let line = line.trim();
        if line.is_empty() || line.starts_with('#') || line.starts_with("at_us") {
            continue;
        }
        let f: Vec<&str> = line.split(',').map(str::trim).collect();
        if f.len() < 3 {
            bail!(
                "line {}: expected at_us,base_raw,quote_raw[,virtual_quote]",
                i + 1
            );
        }
        let ctx = || format!("line {}", i + 1);
        out.push(ReservesPoint {
            at_us: f[0].parse().with_context(ctx)?,
            base_raw: f[1].parse().with_context(ctx)?,
            quote_raw: f[2].parse().with_context(ctx)?,
            virtual_quote: match f.get(3) {
                Some(v) if !v.is_empty() => Some(v.parse().with_context(ctx)?),
                _ => None,
            },
        });
    }
    check_order(&out)?;
    Ok(out)
}

fn check_order(p: &[ReservesPoint]) -> Result<()> {
    if let Some(w) = p.windows(2).find(|w| w[1].at_us < w[0].at_us) {
        bail!("path goes back in time at {}", w[1].at_us);
    }
    Ok(())
}

/// The `PoolReserves` path of `pool` in an event log directory, by
/// `available_at` (what the brain could have known, when).
pub fn from_event_log(dir: &Path, pool: &Address) -> Result<Vec<ReservesPoint>> {
    let want = Pubkey(pool.to_bytes());
    let mut ids = std::collections::HashSet::new();
    let mut evs = Vec::new();
    for seg in segments(dir)? {
        let mut r = SegmentReader::open(&seg)?;
        while let Some(ev) = r.next_event()? {
            match &ev.body {
                Body::Instrument(i) if i.def.pool == want => {
                    ids.insert(i.def.id);
                }
                Body::PoolReserves(p) => {
                    if let Some(id) = ev.instrument {
                        evs.push((ev.available_at, id, p.clone()));
                    }
                }
                _ => {}
            }
        }
    }
    let mut out: Vec<ReservesPoint> = evs
        .into_iter()
        .filter(|(_, id, _)| ids.contains(id))
        .map(|(at, _, p)| ReservesPoint {
            at_us: at,
            base_raw: p.base_raw,
            quote_raw: p.quote_raw,
            virtual_quote: Some(p.virtual_quote),
        })
        .collect();
    out.sort_by_key(|p| p.at_us);
    Ok(out)
}

/// A token account with its amount set. Native (wrapped SOL) accounts
/// hold the amount as lamports too, so those move with it.
pub fn with_token_amount(mut acc: Account, amount: u64) -> Account {
    let old = mb_venue_check::pumpswap::token_amount(&acc.data).unwrap_or(0);
    acc.data[64..72].copy_from_slice(&amount.to_le_bytes());
    // `is_native`: a COption<u64> at 109.
    if acc.data.get(109) == Some(&1) {
        acc.lamports = acc.lamports - old + amount;
    }
    acc
}

/// A pool account with its virtual quote reserves set.
pub fn with_virtual_quote(mut acc: Account, v: i64) -> Account {
    let o = pool_offsets::VIRTUAL_QUOTE_RESERVES;
    acc.data[o..o + 16].copy_from_slice(&(v as i128).to_le_bytes());
    acc
}

pub struct MarketDriver {
    chain: Rpc,
    pub pool: Address,
    pub base_vault: Address,
    pub quote_vault: Address,
}

impl MarketDriver {
    pub async fn for_pool(chain: Rpc, pool: Address) -> Result<Self> {
        let p = chain.account(&pool).await?.context("pool")?;
        let s = PoolState::decode(&p.data).context("pool layout")?;
        Ok(Self {
            chain,
            pool,
            base_vault: s.pool_base_token_account,
            quote_vault: s.pool_quote_token_account,
        })
    }

    /// Sets the pool to one point of the path.
    pub async fn apply(&self, p: &ReservesPoint) -> Result<()> {
        let accs = self
            .chain
            .accounts(&[self.base_vault, self.quote_vault, self.pool])
            .await?;
        let [Some(b), Some(q), Some(pool)] = <[_; 3]>::try_from(accs).unwrap() else {
            bail!("pool or vault missing");
        };
        self.chain
            .set_account(&self.base_vault, &with_token_amount(b, p.base_raw))
            .await?;
        self.chain
            .set_account(&self.quote_vault, &with_token_amount(q, p.quote_raw))
            .await?;
        if let Some(v) = p.virtual_quote {
            self.chain
                .set_account(&self.pool, &with_virtual_quote(pool, v))
                .await?;
        }
        Ok(())
    }

    /// Plays the path in real time divided by `speed` (2.0 plays twice as
    /// fast), calling `each` after every point is applied.
    pub async fn play(
        &self,
        path: &[ReservesPoint],
        speed: f64,
        mut each: impl FnMut(usize, &ReservesPoint),
    ) -> Result<()> {
        let start = tokio::time::Instant::now();
        let t0 = path.first().map_or(0, |p| p.at_us);
        for (i, p) in path.iter().enumerate() {
            let due = Duration::from_micros(((p.at_us - t0) as f64 / speed.max(1e-9)) as u64);
            tokio::time::sleep_until(start + due).await;
            self.apply(p).await?;
            each(i, p);
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use mb_contracts::event::{Event, InstrumentInfo, PoolReserves, Source};
    use mb_contracts::frame::InstrumentDef;
    use mb_contracts::log::LogWriter;
    use mb_types::InstrumentId;

    #[test]
    fn csv_paths() {
        let p = parse_csv("at_us,base_raw,quote_raw,virtual_quote\n0,10,20,\n# note\n5,11,19,-3\n")
            .unwrap();
        assert_eq!(p.len(), 2);
        assert_eq!(p[0].virtual_quote, None);
        assert_eq!(p[1].virtual_quote, Some(-3));
        assert!(parse_csv("5,1,1\n4,1,1\n").is_err());
        assert!(parse_csv("x,1,1\n").is_err());
        assert!(parse_csv("1,1\n").is_err());
    }

    #[test]
    fn token_amounts_move_native_lamports() {
        let mut data = vec![0u8; 165];
        data[64..72].copy_from_slice(&100u64.to_le_bytes());
        data[109] = 1;
        let acc = Account {
            lamports: 2_100,
            data,
            owner: Address::default(),
            executable: false,
            rent_epoch: 0,
        };
        let a = with_token_amount(acc.clone(), 250);
        assert_eq!(mb_venue_check::pumpswap::token_amount(&a.data), Some(250));
        assert_eq!(a.lamports, 2_250);
        let mut plain = acc;
        plain.data[109] = 0;
        assert_eq!(with_token_amount(plain, 7).lamports, 2_100);
    }

    #[test]
    fn paths_from_the_event_log() {
        let dir = tempfile::tempdir().unwrap();
        let pool = Address::new_from_array([4; 32]);
        let other = Address::new_from_array([5; 32]);
        let mut w = LogWriter::open(dir.path()).unwrap();
        let mut seq = 0;
        let mut put = |at: i64, id: Option<u32>, body: Body| {
            seq += 1;
            w.append(&Event {
                seq,
                event_time: at - 10,
                available_at: at,
                source: Source::SolanaProcessed,
                instrument: id.map(InstrumentId),
                evidence: None,
                body,
            })
            .unwrap();
        };
        for (id, p) in [(1, pool), (2, other)] {
            put(
                1_000,
                Some(id),
                Body::Instrument(InstrumentInfo {
                    def: InstrumentDef {
                        id: InstrumentId(id),
                        pool: Pubkey(p.to_bytes()),
                        base_mint: Pubkey([1; 32]),
                        quote_mint: Pubkey([2; 32]),
                        base_decimals: 6,
                        quote_decimals: 9,
                        dex: "pumpswap".into(),
                        symbol: "X".into(),
                    },
                    created_at: None,
                    tier: "hot".into(),
                }),
            );
        }
        let r = |b: u64, q: u64| {
            Body::PoolReserves(PoolReserves {
                slot: 1,
                base_raw: b,
                quote_raw: q,
                price_quote: None,
                virtual_quote: 5,
            })
        };
        put(2_000, Some(1), r(100, 200));
        put(2_100, Some(2), r(1, 1));
        put(2_500, Some(1), r(90, 222));
        w.flush().unwrap();
        drop(w);
        let p = from_event_log(dir.path(), &pool).unwrap();
        assert_eq!(
            p,
            vec![
                ReservesPoint {
                    at_us: 2_000,
                    base_raw: 100,
                    quote_raw: 200,
                    virtual_quote: Some(5)
                },
                ReservesPoint {
                    at_us: 2_500,
                    base_raw: 90,
                    quote_raw: 222,
                    virtual_quote: Some(5)
                },
            ]
        );
    }
}

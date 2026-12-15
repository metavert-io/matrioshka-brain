//! External quotes (Phase 5, 5.4): Jupiter's price for the SOL↔USDC hop at
//! our trade sizes, every `MB_QUOTE_EVERY_S` seconds. Each answer is stored
//! as evidence, recorded (`external_quotes`) and sent to the engine as a
//! `Body::Quote` event. A quote is valid for two cadences; older, it is
//! stale (its age is `now - event_time`). Routes priced this way are not
//! modelled, and results that use them say so.
//!
//! Jupiter allows keyless callers 0.5 requests a second, so calls are spaced
//! over the cycle.

use std::sync::{Arc, RwLock};
use std::time::Duration;

use mb_contracts::{Body, Event, EvidenceRef, Source};
use mb_perceive::jupiter::{Jupiter, Quoted};
use mb_service::Status;
use mb_types::{Pubkey, known};
use tokio::sync::mpsc;

use crate::universe::event;

pub struct QuoteCtx {
    pub jup: Jupiter,
    pub emit: mpsc::Sender<Event>,
    pub status: Arc<RwLock<Status>>,
    /// Trade sizes, in SOL; each is quoted both ways.
    pub sizes_sol: Vec<f64>,
    pub every: Duration,
    pub slippage_bps: u16,
    /// Least time between two calls.
    pub gap: Duration,
}

const FEED: &str = "jupiter";

/// Keyless callers get 0.5 requests a second.
pub fn gap_for(keyed: bool) -> Duration {
    if keyed {
        Duration::from_millis(1100)
    } else {
        Duration::from_millis(2100)
    }
}

/// The event for a stored quote: observed when Jupiter answered, citing the
/// response.
pub fn quote_event(q: &Quoted) -> Event {
    event(
        Source::Jupiter,
        None,
        q.received_at,
        q.received_at,
        Some(EvidenceRef {
            hash: q.evidence,
            index: 0,
        }),
        Body::Quote(q.quote.clone()),
    )
}

/// USDC (raw, 6 decimals) worth `sol` at `usdc_per_lamport`, rounded to a
/// whole dollar so a size's quotes line up across cycles.
pub fn usdc_for(sol: f64, usdc_raw_per_lamport: f64) -> u64 {
    let raw = sol * 1e9 * usdc_raw_per_lamport;
    ((raw / 1e6).round().max(1.0) * 1e6) as u64
}

impl QuoteCtx {
    async fn one(&self, mint_in: Pubkey, mint_out: Pubkey, amount: u64) -> Option<Quoted> {
        let valid = 2 * self.every.as_micros() as u64;
        match self
            .jup
            .quote(mint_in, mint_out, amount, self.slippage_bps, valid)
            .await
        {
            Ok(q) => {
                let ev = quote_event(&q);
                let _ = self.emit.send(ev).await;
                let mut s = self.status.write().unwrap();
                s.set_feed(FEED, "up", "SOL/USDC hop quotes (not modelled)");
                s.feed_event(FEED, q.received_at);
                Some(q)
            }
            Err(e) => {
                tracing::warn!(error = %e, amount, "Jupiter quote failed");
                self.status
                    .write()
                    .unwrap()
                    .set_feed(FEED, "down", e.to_string());
                None
            }
        }
    }

    /// One cycle: SOL→USDC at each size, then USDC→SOL for the same value.
    /// Returns the quotes made.
    pub async fn cycle(&self) -> Vec<Quoted> {
        let (sol, usdc) = (*known::WSOL, *known::USDC);
        let mut out = vec![];
        let mut rate = None;
        let mut sizes = self.sizes_sol.clone();
        // The 1 SOL quote (or the first) sets the rate for the other way.
        sizes.sort_by(|a, b| (a - 1.0).abs().total_cmp(&(b - 1.0).abs()));
        let mut first = true;
        for s in &sizes {
            if !first {
                tokio::time::sleep(self.gap).await;
            }
            first = false;
            let lamports = (s * 1e9).round() as u64;
            if let Some(q) = self.one(sol, usdc, lamports).await {
                rate.get_or_insert(q.quote.rate());
                out.push(q);
            }
        }
        let Some(rate) = rate else { return out };
        for s in &sizes {
            tokio::time::sleep(self.gap).await;
            if let Some(q) = self.one(usdc, sol, usdc_for(*s, rate)).await {
                out.push(q);
            }
        }
        out
    }
}

pub async fn run(ctx: QuoteCtx) {
    ctx.status
        .write()
        .unwrap()
        .feed(FEED, 3.0 * ctx.every.as_secs_f64());
    tokio::time::sleep(Duration::from_secs(20)).await;
    let mut tick = tokio::time::interval(ctx.every);
    tick.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
    loop {
        tick.tick().await;
        ctx.cycle().await;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use mb_contracts::ExternalQuote;

    #[test]
    fn a_quote_past_its_validity_is_stale_and_its_age_is_in_the_event() {
        let q = ExternalQuote {
            venue: mb_contracts::exec::Venue::Jupiter,
            mint_in: *known::WSOL,
            mint_out: *known::USDC,
            amount_in: 1_000_000_000,
            amount_out: 150_000_000,
            min_out: 149_250_000,
            slippage_bps: 50,
            context_slot: None,
            price_impact_pct: None,
            route_label: "x".into(),
            valid_for_us: 60_000_000,
        };
        let at = 1_000_000_000_000;
        assert_eq!(ExternalQuote::age_us(at, at + 5_000_000), 5_000_000);
        assert!(!q.is_stale(at, at + 60_000_000));
        assert!(q.is_stale(at, at + 60_000_001));
        // A clock behind the quote never makes it negative.
        assert_eq!(ExternalQuote::age_us(at, at - 1), 0);
    }

    #[test]
    fn usdc_sizes_round_to_whole_dollars() {
        // 150 USDC a SOL: 150e6 raw per 1e9 lamports.
        let r = 150e6 / 1e9;
        assert_eq!(usdc_for(0.1, r), 15_000_000);
        assert_eq!(usdc_for(5.0, r), 750_000_000);
        assert_eq!(usdc_for(0.001, r), 1_000_000, "at least a dollar");
    }
}

/// Against the fake Jupiter and the test database (`MB_TEST_DATABASE_URL`).
#[cfg(test)]
mod db_tests {
    use mb_fakes::FakeJupiter;
    use mb_fakes::fixtures as fx;

    use super::*;

    async fn setup(
        price: f64,
    ) -> Option<(
        QuoteCtx,
        mpsc::Receiver<Event>,
        FakeJupiter,
        tempfile::TempDir,
    )> {
        let url = std::env::var("MB_TEST_DATABASE_URL").ok()?;
        let dir = tempfile::tempdir().unwrap();
        let store = mb_store::Store::connect(&url, dir.path()).await.unwrap();
        store.migrate().await.unwrap();
        let fake = FakeJupiter::start(price);
        let (tx, rx) = mpsc::channel(64);
        let ctx = QuoteCtx {
            jup: Jupiter::new(Some(&fake.url), None, store),
            emit: tx,
            status: Default::default(),
            sizes_sol: vec![0.1, 1.0, 5.0],
            every: Duration::from_secs(30),
            slippage_bps: 50,
            gap: Duration::from_millis(1),
        };
        Some((ctx, rx, fake, dir))
    }

    /// The fake's quotes round-trip: every size both ways, the amounts asked
    /// for, the fake's price, and each event cites stored evidence whose
    /// bytes parse to the same quote.
    #[tokio::test]
    async fn quotes_round_trip_and_equal_their_evidence() {
        let Some((ctx, mut rx, fake, _d)) = setup(150.0).await else {
            return;
        };
        let got = ctx.cycle().await;
        assert_eq!(got.len(), 6);
        assert_eq!(fake.calls().len(), 6);
        let store = ctx.jup.store().clone();
        let mut events = vec![];
        while let Ok(e) = rx.try_recv() {
            events.push(e);
        }
        assert_eq!(events.len(), 6);
        for (q, e) in got.iter().zip(&events) {
            let Body::Quote(b) = &e.body else {
                panic!("a quote event")
            };
            assert_eq!(b, &q.quote);
            assert_eq!(e.source, Source::Jupiter);
            assert_eq!(e.event_time, q.received_at);
            assert_eq!(b.valid_for_us, 60_000_000);
            // The evidence parses back to exactly the quote sent.
            let bytes = store.evidence.read(&q.evidence).await.unwrap();
            let v: serde_json::Value = serde_json::from_slice(&bytes).unwrap();
            assert_eq!(
                mb_perceive::jupiter::parse_quote(&v, b.valid_for_us).as_ref(),
                Some(b)
            );
        }
        // SOL→USDC at 1 SOL: 150 USDC less the fake's impact.
        let one = got
            .iter()
            .find(|q| q.quote.mint_in == *known::WSOL && q.quote.amount_in == 1_000_000_000)
            .unwrap();
        let want = (150e6 * (1.0 - mb_fakes::jupiter::impact(1_000_000_000))).floor() as u64;
        assert_eq!(one.quote.amount_out, want);
        assert_eq!(one.quote.route_label, "FakeAMM");
        assert!(one.quote.context_slot.is_some());
        // The other way: the same dollar sizes.
        let back: Vec<u64> = got
            .iter()
            .filter(|q| q.quote.mint_in == *known::USDC)
            .map(|q| q.quote.amount_in)
            .collect();
        assert_eq!(back.len(), 3);
        assert!(back.contains(&150_000_000) && back.contains(&15_000_000));

        // Recorded: the stored row equals the quote and cites its evidence.
        mb_store::events::write(&store.pg, &events, &|_| None)
            .await
            .unwrap();
        let rows = mb_store::dexes::latest_quotes(&store.pg).await.unwrap();
        let row = rows
            .iter()
            .find(|r| {
                r.evidence.as_deref() == Some(mb_contracts::hex32::encode(&one.evidence).as_str())
            })
            .expect("the quote is stored");
        assert_eq!(row.amount_in, one.quote.amount_in.to_string());
        assert_eq!(row.amount_out, one.quote.amount_out.to_string());
        assert_eq!(row.min_out, one.quote.min_out.to_string());
        assert_eq!(row.mint_out, fx::USDC_MINT);
        assert_eq!(row.venue, "jupiter");
        assert!(!row.stale);
    }

    /// An old quote reads as stale, with its age.
    #[tokio::test]
    async fn an_old_quote_is_stale() {
        let Some((ctx, mut rx, _fake, _d)) = setup(150.0).await else {
            return;
        };
        let q = ctx
            .one(*known::WSOL, *known::USDC, 123_456_789)
            .await
            .unwrap();
        let mut e = rx.try_recv().unwrap();
        // Answered three minutes ago, valid for one.
        e.event_time -= 180_000_000;
        e.available_at = e.event_time;
        let Body::Quote(b) = &e.body else {
            unreachable!()
        };
        assert!(b.is_stale(e.event_time, mb_types::now_us()));
        let store = ctx.jup.store().clone();
        mb_store::events::write(&store.pg, &[e], &|_| None)
            .await
            .unwrap();
        let rows = mb_store::dexes::latest_quotes(&store.pg).await.unwrap();
        let hash = mb_contracts::hex32::encode(&q.evidence);
        let row = rows
            .iter()
            .find(|r| r.evidence.as_deref() == Some(hash.as_str()))
            .expect("stored");
        assert!(row.stale, "{row:?}");
        assert!(row.age_s >= 180.0);
    }

    /// A failing Jupiter makes no quote and marks the feed down.
    #[tokio::test]
    async fn a_failing_jupiter_sends_nothing() {
        let Some((ctx, mut rx, fake, _d)) = setup(150.0).await else {
            return;
        };
        fake.set_failing(true);
        assert!(ctx.cycle().await.is_empty());
        assert!(rx.try_recv().is_err());
        assert_eq!(ctx.status.read().unwrap().feeds["jupiter"].state, "down");
    }
}

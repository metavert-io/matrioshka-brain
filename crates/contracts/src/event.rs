//! Events: every observation the brain makes, in one envelope.

use mb_types::{InstrumentId, Pubkey, Ts};
use serde::{Deserialize, Serialize};

/// Where an observation came from.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum Source {
    /// CoinGecko / GeckoTerminal REST API.
    CoinGeckoRest,
    /// CoinGecko WebSocket stream.
    CoinGeckoWs,
    /// Solana RPC (request/response).
    SolanaRpc,
    /// Solana WebSocket subscription.
    SolanaWs,
    /// Computed by the brain from other events.
    Derived,
    /// Solana WebSocket subscription at `processed` commitment, read by the
    /// engine's own feed (Phase 3): sooner than `SolanaWs` (`confirmed`), and
    /// a processed slot can, rarely, be rolled back.
    SolanaProcessed,
    /// Jupiter's quote API (contract 5): an external route's price.
    Jupiter,
}

impl Source {
    pub fn as_str(self) -> &'static str {
        match self {
            Source::CoinGeckoRest => "coingecko_rest",
            Source::CoinGeckoWs => "coingecko_ws",
            Source::SolanaRpc => "solana_rpc",
            Source::SolanaWs => "solana_ws",
            Source::Derived => "derived",
            Source::SolanaProcessed => "solana_processed",
            Source::Jupiter => "jupiter",
        }
    }

    /// A live stream (as opposed to a request, a poll or history).
    pub fn is_stream(self) -> bool {
        matches!(
            self,
            Source::SolanaWs | Source::SolanaProcessed | Source::CoinGeckoWs
        )
    }
}

/// Pointer to the stored bytes an event was read from: the blake3 hash of the
/// evidence blob and the item's index inside it (0 for a single response).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct EvidenceRef {
    #[serde(with = "hex32")]
    pub hash: [u8; 32],
    pub index: u32,
}

impl EvidenceRef {
    pub fn hex(&self) -> String {
        hex32::encode(&self.hash)
    }
}

/// The envelope every observation travels in.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Event {
    /// Position in the brain's event log; assigned by the recorder.
    pub seq: u64,
    /// When it happened in the market (bar open for bars).
    pub event_time: Ts,
    /// When the brain could first have known it. Replay orders by this.
    pub available_at: Ts,
    pub source: Source,
    /// The tracked pool this concerns, if any.
    pub instrument: Option<InstrumentId>,
    pub evidence: Option<EvidenceRef>,
    pub body: Body,
}

impl Event {
    /// Every stored response this event rests on: its own evidence, then any
    /// the body cites (the Solana supply behind holder shares).
    pub fn evidence_refs(&self) -> impl Iterator<Item = &EvidenceRef> {
        let nested = match &self.body {
            Body::Holders(h) => h.supply_evidence.as_ref(),
            _ => None,
        };
        self.evidence.iter().chain(nested)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Side {
    Buy,
    Sell,
}

#[inline(never)]
fn holders_out_of_line<'de, D: serde::Deserializer<'de>>(d: D) -> Result<Holders, D::Error> {
    <Holders as Deserialize>::deserialize(d)
}

/// What was observed.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub enum Body {
    /// One swap in a pool, from the base token's perspective.
    Trade(Trade),
    /// An OHLCV bar. `event_time` is the bar's open.
    Bar(Bar),
    /// Market statistics for a pool (CoinGecko pool data).
    PoolStats(PoolStats),
    /// Live vault balances read from Solana.
    PoolReserves(PoolReserves),
    /// Token security and holder summary (CoinGecko token info).
    TokenInfo(TokenInfo),
    /// Top holders of a token. Decoded out of line: inlined, its larger
    /// decoder slowed the decoding of every other event by ~15%.
    #[serde(deserialize_with = "holders_out_of_line")]
    Holders(Holders),
    /// A reference USD price for an asset (e.g. SOL).
    PriceRef(PriceRef),
    /// Solana network conditions.
    Network(NetworkStat),
    /// A feed lost data: consumers must treat the scope as stale.
    Gap(Gap),
    /// A pool the brain tracks, written when it is first tracked (and on
    /// every brain start) or when its description changes. Makes the log
    /// self-describing, so replay never needs the live registry.
    Instrument(InstrumentInfo),
    /// The market as a whole (contract 4): computed by the brain about once
    /// a minute from the pools it tracks, the SOL reference price and the
    /// pools it has discovered. `event_time` is the feature boundary the
    /// pool figures were taken at; every input was available by then.
    Regime(Regime),
    /// A quote for a route the engine doesn't model (contract 5), e.g.
    /// Jupiter's price for the SOL↔USDC hop at one of our trade sizes.
    /// `event_time` is when the quote was answered; its age at any later
    /// time is that time minus `event_time` (see [`ExternalQuote::is_stale`]).
    /// Appended, so contract-4 bytes decode unchanged.
    Quote(ExternalQuote),
}

impl Body {
    pub fn kind(&self) -> &'static str {
        match self {
            Body::Trade(_) => "trade",
            Body::Bar(_) => "bar",
            Body::PoolStats(_) => "pool_stats",
            Body::PoolReserves(_) => "pool_reserves",
            Body::TokenInfo(_) => "token_info",
            Body::Holders(_) => "holders",
            Body::PriceRef(_) => "price_ref",
            Body::Network(_) => "network",
            Body::Gap(_) => "gap",
            Body::Instrument(_) => "instrument",
            Body::Regime(_) => "regime",
            Body::Quote(_) => "quote",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Trade {
    /// Stable id from the source (CoinGecko trade id or tx signature).
    pub id: String,
    pub side: Side,
    pub base_amount: f64,
    pub quote_amount: f64,
    pub price_usd: Option<f64>,
    pub volume_usd: Option<f64>,
    pub trader: Option<Pubkey>,
    pub block: Option<u64>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Bar {
    pub interval_s: u32,
    pub open: f64,
    pub high: f64,
    pub low: f64,
    pub close: f64,
    pub volume_usd: f64,
    /// True once the bar's interval had ended when it was observed.
    pub closed: bool,
}

/// Rolling window counts and volumes as CoinGecko reports them.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Window {
    pub buys: u32,
    pub sells: u32,
    pub buyers: u32,
    pub sellers: u32,
    pub volume_usd: f64,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct PoolStats {
    pub price_usd: Option<f64>,
    /// Base token price in the quote token.
    pub price_quote: Option<f64>,
    pub quote_price_usd: Option<f64>,
    pub reserve_usd: Option<f64>,
    pub fdv_usd: Option<f64>,
    pub market_cap_usd: Option<f64>,
    pub change_m5: Option<f64>,
    pub change_h1: Option<f64>,
    pub change_h24: Option<f64>,
    pub m5: Window,
    pub h1: Window,
    pub h24: Window,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct PoolReserves {
    pub slot: u64,
    pub base_raw: u64,
    pub quote_raw: u64,
    /// Base price in quote units implied by the reserves (constant-product
    /// pools), decimals applied, virtual reserves included.
    pub price_quote: Option<f64>,
    /// Quote reserves the pool prices with beyond its vault, in raw quote
    /// units; may be negative. PumpSwap "boost" pools hold ~17.6 SOL of them,
    /// read from the pool account. 0 for plain pools and in events written
    /// before contract 3.
    pub virtual_quote: i64,
}

impl PoolReserves {
    /// The quote reserve swaps are priced against: vault plus virtual.
    pub fn quote_effective(&self) -> i128 {
        self.quote_raw as i128 + self.virtual_quote as i128
    }
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct TokenInfo {
    pub mint: Option<Pubkey>,
    pub gt_score: Option<f64>,
    pub holders: Option<u64>,
    pub top10_pct: Option<f64>,
    /// `Some(true)` when the mint authority is still live.
    pub mint_authority: Option<bool>,
    pub freeze_authority: Option<bool>,
    pub honeypot: Option<bool>,
    pub verified: Option<bool>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Holders {
    pub mint: Option<Pubkey>,
    /// The top holders, largest first.
    pub top: Vec<Holder>,
    /// Total supply (decimals applied), when read; used for shares the
    /// provider leaves out.
    pub supply: Option<f64>,
    /// Where `supply` came from (a Solana `getTokenSupply` response).
    pub supply_evidence: Option<EvidenceRef>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Holder {
    pub address: Pubkey,
    /// Share of supply in percent: the provider's, or amount / supply.
    pub pct: Option<f64>,
    pub amount: Option<f64>,
    pub label: Option<String>,
}

impl Holders {
    /// Share held by the top 10, when every one of them has a share.
    pub fn top10_pct(&self) -> Option<f64> {
        let top: Vec<_> = self.top.iter().take(10).collect();
        if top.is_empty() || top.iter().any(|h| h.pct.is_none()) {
            return None;
        }
        Some(top.iter().filter_map(|h| h.pct).sum())
    }

    /// Fills missing shares from amounts and `supply`.
    pub fn fill_shares(&mut self) {
        if let Some(sup) = self.supply.filter(|s| *s > 0.0) {
            for h in &mut self.top {
                if h.pct.is_none()
                    && let Some(a) = h.amount
                {
                    h.pct = Some(100.0 * a / sup);
                }
            }
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct PriceRef {
    pub asset: Pubkey,
    pub usd: f64,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct NetworkStat {
    pub slot: u64,
    pub tps: Option<f64>,
    pub prio_fee_p50: Option<u64>,
    pub prio_fee_p90: Option<u64>,
}

/// Market-wide readings. `None` where the inputs were missing.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Regime {
    /// Log return of SOL's USD reference price over the last hour.
    pub sol_ret_1h: Option<f64>,
    /// Log return of SOL's USD reference price over the last 24 hours.
    pub sol_ret_24h: Option<f64>,
    /// Pools created in the last hour among those the brain has discovered.
    pub new_pools_1h: Option<u32>,
    /// Share of long-tail pools (neither side SOL-or-stable against each
    /// other: the traded token is not SOL or a stablecoin) whose 60-minute
    /// return is positive, over those with one.
    pub rising_share_1h: Option<f64>,
    /// Traded volume over the last hour summed over long-tail pools, USD
    /// (each pool's from the trades seen, else CoinGecko's last-hour figure).
    pub longtail_volume_usd_1h: Option<f64>,
    /// Long-tail pools the two figures above were taken over.
    pub pools: u32,
}

/// A quote for swapping `amount_in` of `mint_in` into `mint_out` on an
/// external venue (an aggregator the engine doesn't model). Amounts are raw
/// units. Results that use it are "not modelled".
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ExternalQuote {
    /// The venue that quoted (an external one, e.g. Jupiter).
    pub venue: crate::exec::Venue,
    pub mint_in: Pubkey,
    pub mint_out: Pubkey,
    pub amount_in: u64,
    /// Expected output, before slippage.
    pub amount_out: u64,
    /// The least output the quote accepts at `slippage_bps`.
    pub min_out: u64,
    pub slippage_bps: u16,
    /// The slot the venue priced at, when it says.
    pub context_slot: Option<u64>,
    /// The venue's own price impact estimate, in percent.
    pub price_impact_pct: Option<f64>,
    /// The route's markets, e.g. "Meteora DLMM+BisonFi".
    pub route_label: String,
    /// How long after `event_time` the quote may be used (the brain sets
    /// it from its quote cadence); older, it is stale.
    pub valid_for_us: u64,
}

impl ExternalQuote {
    /// Age at `now` of a quote answered at `event_time` (never negative).
    pub fn age_us(event_time: Ts, now: Ts) -> u64 {
        now.saturating_sub(event_time).max(0) as u64
    }

    /// Whether the quote answered at `event_time` is stale at `now`.
    pub fn is_stale(&self, event_time: Ts, now: Ts) -> bool {
        Self::age_us(event_time, now) > self.valid_for_us
    }

    /// Output per unit of input, in raw units.
    pub fn rate(&self) -> f64 {
        if self.amount_in == 0 {
            0.0
        } else {
            self.amount_out as f64 / self.amount_in as f64
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Gap {
    /// Which feed lost data, e.g. "coingecko_ws:G2" or "engine_link".
    pub feed: String,
    /// Events known to be missing, when countable.
    pub missing: Option<u64>,
    pub reason: String,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct InstrumentInfo {
    pub def: crate::InstrumentDef,
    /// When the pool was created on chain, as CoinGecko reports it.
    pub created_at: Option<Ts>,
    /// "hot", "warm" or "cold" at the time of writing.
    pub tier: String,
}

/// Hex encoding for 32-byte hashes in human-readable formats.
pub mod hex32 {
    use serde::{Deserialize, Deserializer, Serializer};

    pub fn encode(b: &[u8; 32]) -> String {
        let mut s = String::with_capacity(64);
        for x in b {
            s.push_str(&format!("{x:02x}"));
        }
        s
    }

    pub fn decode(s: &str) -> Option<[u8; 32]> {
        if s.len() != 64 || !s.is_ascii() {
            return None;
        }
        let mut out = [0u8; 32];
        for (i, o) in out.iter_mut().enumerate() {
            *o = u8::from_str_radix(&s[2 * i..2 * i + 2], 16).ok()?;
        }
        Some(out)
    }

    pub fn serialize<S: Serializer>(b: &[u8; 32], s: S) -> Result<S::Ok, S::Error> {
        if s.is_human_readable() {
            s.serialize_str(&encode(b))
        } else {
            serde::Serialize::serialize(b, s)
        }
    }

    pub fn deserialize<'de, D: Deserializer<'de>>(d: D) -> Result<[u8; 32], D::Error> {
        if d.is_human_readable() {
            let s = String::deserialize(d)?;
            decode(&s).ok_or_else(|| serde::de::Error::custom("expected 64 hex chars"))
        } else {
            <[u8; 32]>::deserialize(d)
        }
    }
}

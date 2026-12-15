//! Earlier wire formats, decoded into the current types, so segments written
//! by an older build stay readable. Each segment's header names the contract
//! it was written with; [`crate::log::SegmentReader`] picks the decoder.
//!
//! Rule for every contract bump: add the previous version here, with a
//! conversion and a golden test, before anything writes the new one.

/// Contract 1. Holders were `(address, pct, label)`, with the provider's
/// missing shares stored as 0. A build made during Phase 2 (before contract
/// 2 was final) also appended `Instrument` events to a segment with a
/// contract-1 header, so this decoder accepts that variant as well; contract
/// 1 itself never wrote it. Segments with a contract-2 header always hold
/// the current format.
pub mod v1 {
    use mb_types::{InstrumentId, Pubkey, Ts};
    use serde::{Deserialize, Serialize};

    use super::v2::PoolReserves;
    use crate::event::{
        Bar, EvidenceRef, Gap, InstrumentInfo, NetworkStat, PoolStats, PriceRef, Source, TokenInfo,
        Trade,
    };

    pub const VERSIONS: [u16; 1] = [1];

    #[derive(Clone, Debug, Serialize, Deserialize)]
    pub struct Event {
        pub seq: u64,
        pub event_time: Ts,
        pub available_at: Ts,
        pub source: Source,
        pub instrument: Option<InstrumentId>,
        pub evidence: Option<EvidenceRef>,
        pub body: Body,
    }

    #[derive(Clone, Debug, Serialize, Deserialize)]
    pub enum Body {
        Trade(Trade),
        Bar(Bar),
        PoolStats(PoolStats),
        PoolReserves(PoolReserves),
        TokenInfo(TokenInfo),
        Holders(Holders),
        PriceRef(PriceRef),
        Network(NetworkStat),
        Gap(Gap),
        Instrument(InstrumentInfo),
    }

    #[derive(Clone, Debug, Serialize, Deserialize)]
    pub struct Holders {
        pub mint: Option<Pubkey>,
        pub top: Vec<(Pubkey, f64, Option<String>)>,
    }

    impl From<Event> for crate::Event {
        fn from(e: Event) -> Self {
            use crate::event::{Body as B, Holder};
            let body = match e.body {
                Body::Trade(x) => B::Trade(x),
                Body::Bar(x) => B::Bar(x),
                Body::PoolStats(x) => B::PoolStats(x),
                Body::PoolReserves(x) => B::PoolReserves(x.into()),
                Body::TokenInfo(x) => B::TokenInfo(x),
                Body::Holders(h) => B::Holders(crate::event::Holders {
                    mint: h.mint,
                    top: h
                        .top
                        .into_iter()
                        .map(|(address, pct, label)| Holder {
                            address,
                            // v1 wrote a missing share as 0.
                            pct: (pct > 0.0).then_some(pct),
                            amount: None,
                            label,
                        })
                        .collect(),
                    supply: None,
                    supply_evidence: None,
                }),
                Body::PriceRef(x) => B::PriceRef(x),
                Body::Network(x) => B::Network(x),
                Body::Gap(x) => B::Gap(x),
                Body::Instrument(x) => B::Instrument(x),
            };
            crate::Event {
                seq: e.seq,
                event_time: e.event_time,
                available_at: e.available_at,
                source: e.source,
                instrument: e.instrument,
                evidence: e.evidence,
                body,
            }
        }
    }
}

/// Contract 2. `PoolReserves` had no `virtual_quote`: the brain priced every
/// PumpSwap pool from its vaults alone, which is right for plain pools and
/// low for "boost" pools. Their events read with `virtual_quote` 0.
/// Contract 3. The current format without `Body::Regime`, which contract 4
/// appended: every contract-3 frame decodes as the current type unchanged,
/// so these segments are read by the current decoder.
pub mod v3 {
    pub const VERSIONS: [u16; 1] = [3];
}

/// Contract 4. The current format without `Body::Quote` and
/// `Source::Jupiter`, which contract 5 appended: every contract-4 frame
/// decodes as the current type unchanged, so these segments are read by the
/// current decoder.
pub mod v4 {
    pub const VERSIONS: [u16; 1] = [4];
}

pub mod v2 {
    use mb_types::{InstrumentId, Ts};
    use serde::{Deserialize, Serialize};

    use crate::event::{
        Bar, EvidenceRef, Gap, Holders, InstrumentInfo, NetworkStat, PoolStats, PriceRef, Source,
        TokenInfo, Trade,
    };

    pub const VERSIONS: [u16; 1] = [2];

    #[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
    pub struct PoolReserves {
        pub slot: u64,
        pub base_raw: u64,
        pub quote_raw: u64,
        pub price_quote: Option<f64>,
    }

    impl From<PoolReserves> for crate::event::PoolReserves {
        fn from(x: PoolReserves) -> Self {
            crate::event::PoolReserves {
                slot: x.slot,
                base_raw: x.base_raw,
                quote_raw: x.quote_raw,
                price_quote: x.price_quote,
                virtual_quote: 0,
            }
        }
    }

    #[derive(Clone, Debug, Serialize, Deserialize)]
    pub struct Event {
        pub seq: u64,
        pub event_time: Ts,
        pub available_at: Ts,
        pub source: Source,
        pub instrument: Option<InstrumentId>,
        pub evidence: Option<EvidenceRef>,
        pub body: Body,
    }

    #[derive(Clone, Debug, Serialize, Deserialize)]
    pub enum Body {
        Trade(Trade),
        Bar(Bar),
        PoolStats(PoolStats),
        PoolReserves(PoolReserves),
        TokenInfo(TokenInfo),
        Holders(Holders),
        PriceRef(PriceRef),
        Network(NetworkStat),
        Gap(Gap),
        Instrument(InstrumentInfo),
    }

    impl From<Event> for crate::Event {
        fn from(e: Event) -> Self {
            use crate::event::Body as B;
            let body = match e.body {
                Body::Trade(x) => B::Trade(x),
                Body::Bar(x) => B::Bar(x),
                Body::PoolStats(x) => B::PoolStats(x),
                Body::PoolReserves(x) => B::PoolReserves(x.into()),
                Body::TokenInfo(x) => B::TokenInfo(x),
                Body::Holders(x) => B::Holders(x),
                Body::PriceRef(x) => B::PriceRef(x),
                Body::Network(x) => B::Network(x),
                Body::Gap(x) => B::Gap(x),
                Body::Instrument(x) => B::Instrument(x),
            };
            crate::Event {
                seq: e.seq,
                event_time: e.event_time,
                available_at: e.available_at,
                source: e.source,
                instrument: e.instrument,
                evidence: e.evidence,
                body,
            }
        }
    }
}

/// The engine's journal records up to contract 4: no routes, legs or
/// network costs, and no version marker. Each reads as a single-leg route
/// in the pool it named. The asset isn't recorded, so it reads as
/// [`UNKNOWN_ASSET`]; the pool's `Instrument` record says which it was.
pub mod exec_v4 {
    use mb_types::{InstrumentId, Pubkey, Ts};
    use serde::{Deserialize, Serialize};

    use crate::exec::{
        self as cur, CostModel, FeeBps, InputRef, Leg, LegFill, NetworkCost, PolicyCmd,
        PolicyState, Purpose, Refusal, Route, Side, Stages, Venue,
    };

    /// Contract 4's pool parameters: no sandwich rate.
    #[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
    pub struct PoolParams {
        pub id: InstrumentId,
        pub fees: FeeBps,
        pub fees_source: String,
        pub base_supply: u64,
        pub at: Ts,
    }

    impl From<PoolParams> for cur::PoolParams {
        fn from(p: PoolParams) -> Self {
            cur::PoolParams {
                id: p.id,
                fees: p.fees,
                fees_source: p.fees_source,
                base_supply: p.base_supply,
                at: p.at,
                sandwich_rate_bps: 0,
            }
        }
    }

    impl From<cur::PoolParams> for PoolParams {
        fn from(p: cur::PoolParams) -> Self {
            PoolParams {
                id: p.id,
                fees: p.fees,
                fees_source: p.fees_source,
                base_supply: p.base_supply,
                at: p.at,
            }
        }
    }

    /// Contract 4's engine-wide config: no network costs.
    #[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
    pub struct RiskConfig {
        pub fill_latency_us: i64,
        pub max_open_positions: u32,
        pub max_exposure_quote: f64,
        pub daily_loss_quote: f64,
    }

    impl From<RiskConfig> for cur::RiskConfig {
        fn from(r: RiskConfig) -> Self {
            cur::RiskConfig {
                fill_latency_us: r.fill_latency_us,
                max_open_positions: r.max_open_positions,
                max_exposure_quote: r.max_exposure_quote,
                daily_loss_quote: r.daily_loss_quote,
                costs: CostModel::NONE,
                venue_math: 1,
                landing: cur::LandingModel::fixed(r.fill_latency_us),
            }
        }
    }

    impl From<cur::RiskConfig> for RiskConfig {
        fn from(r: cur::RiskConfig) -> Self {
            RiskConfig {
                fill_latency_us: r.fill_latency_us,
                max_open_positions: r.max_open_positions,
                max_exposure_quote: r.max_exposure_quote,
                daily_loss_quote: r.daily_loss_quote,
            }
        }
    }
    use crate::policy::Policy;

    /// Stands for "not recorded" in records read from contract 4.
    pub const UNKNOWN_ASSET: Pubkey = Pubkey([0; 32]);

    #[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
    pub struct Intent {
        pub id: u64,
        pub policy: String,
        pub policy_hash: [u8; 32],
        pub instrument: InstrumentId,
        pub side: Side,
        pub position: u64,
        pub amount_in: u64,
        pub expected_out: u64,
        pub expected_price: f64,
        pub reason: String,
        pub slot: u64,
        pub stages: Stages,
        pub inputs: Vec<(String, f64)>,
    }

    #[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
    pub struct Fill {
        pub intent: u64,
        pub ok: bool,
        pub failure: String,
        pub filled_at: Ts,
        pub slot: u64,
        pub amount_in: u64,
        pub amount_out: u64,
        pub fees_quote: u64,
        pub price: f64,
        pub expected_price: f64,
        pub slippage_bps: f64,
        pub latency_us: i64,
    }

    #[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
    pub struct Outcome {
        pub position: u64,
        pub policy: String,
        pub instrument: InstrumentId,
        pub opened_at: Ts,
        pub closed_at: Ts,
        pub quote_in: u64,
        pub quote_out: u64,
        pub pnl_quote: i64,
        pub pnl_pct: f64,
        pub exit_reason: String,
    }

    #[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
    pub enum Record {
        Start {
            at: Ts,
            engine_version: String,
            contract: u16,
            registry_hash: String,
            restored_through: u64,
            risk: RiskConfig,
        },
        Inputs(Vec<InputRef>),
        PolicyLoaded {
            hash: [u8; 32],
            policy: Box<Policy>,
            at: Ts,
        },
        PolicyState {
            name: String,
            hash: [u8; 32],
            state: PolicyState,
            reason: String,
            at: Ts,
        },
        Intent(Box<Intent>),
        Refusal(Box<Refusal>),
        Fill(Box<Fill>),
        Outcome(Box<Outcome>),
        Kill {
            engaged: bool,
            flatten: bool,
            by: String,
            at: Ts,
        },
        PoolParams(PoolParams),
        PolicyCmd {
            name: String,
            cmd: PolicyCmd,
            at: Ts,
        },
        Instrument(crate::InstrumentDef),
        FeedEvent(Box<crate::Event>),
    }

    impl Record {
        /// The bytes a contract-4 build wrote for this record.
        pub fn encode(&self) -> Vec<u8> {
            postcard::to_stdvec(self).expect("record encodes")
        }
    }

    impl From<Intent> for cur::Intent {
        fn from(i: Intent) -> Self {
            // A buy spends SOL on the token; a sell the reverse. The mints
            // weren't recorded.
            let leg = Leg {
                venue: Venue::PumpSwap,
                pool: Some(i.instrument),
                quote: None,
                mint_in: UNKNOWN_ASSET,
                mint_out: UNKNOWN_ASSET,
                amount_in: i.amount_in,
                expected_out: i.expected_out,
                expected_fees: 0,
            };
            let purpose = match i.side {
                Side::Buy => Purpose::Enter,
                Side::Sell => Purpose::Exit,
            };
            cur::Intent {
                id: i.id,
                policy: i.policy,
                policy_hash: i.policy_hash,
                instrument: i.instrument,
                asset: UNKNOWN_ASSET,
                route: Route {
                    purpose,
                    legs: vec![leg],
                },
                side: i.side,
                position: i.position,
                amount_in: i.amount_in,
                expected_out: i.expected_out,
                expected_price: i.expected_price,
                reason: i.reason,
                slot: i.slot,
                stages: i.stages,
                inputs: i.inputs,
            }
        }
    }

    impl From<Fill> for cur::Fill {
        fn from(f: Fill) -> Self {
            // The pool isn't in a contract-4 fill; its intent names it.
            let legs = if f.ok {
                vec![LegFill {
                    venue: Venue::PumpSwap,
                    pool: None,
                    amount_in: f.amount_in,
                    amount_out: f.amount_out,
                    fees: f.fees_quote,
                    slot: f.slot,
                }]
            } else {
                vec![]
            };
            cur::Fill {
                intent: f.intent,
                ok: f.ok,
                failure: f.failure,
                filled_at: f.filled_at,
                slot: f.slot,
                amount_in: f.amount_in,
                amount_out: f.amount_out,
                fees_quote: f.fees_quote,
                price: f.price,
                expected_price: f.expected_price,
                slippage_bps: f.slippage_bps,
                latency_us: f.latency_us,
                legs,
                network: NetworkCost::default(),
                sol_usd: f64::NAN,
                sandwiched: false,
            }
        }
    }

    impl From<Outcome> for cur::Outcome {
        fn from(o: Outcome) -> Self {
            cur::Outcome {
                position: o.position,
                policy: o.policy,
                instrument: o.instrument,
                asset: UNKNOWN_ASSET,
                exit_instrument: o.instrument,
                opened_at: o.opened_at,
                closed_at: o.closed_at,
                quote_in: o.quote_in,
                quote_out: o.quote_out,
                pnl_quote: o.pnl_quote,
                pnl_pct: o.pnl_pct,
                exit_reason: o.exit_reason,
                network_quote: 0,
                currency: cur::Currency::Sol,
                usdc_in: 0,
                usdc_out: 0,
                pnl_usdc: 0,
                sol_usd_open: f64::NAN,
                sol_usd_close: f64::NAN,
            }
        }
    }

    impl From<Record> for cur::Record {
        fn from(r: Record) -> Self {
            use cur::Record as R;
            match r {
                Record::Start {
                    at,
                    engine_version,
                    contract,
                    registry_hash,
                    restored_through,
                    risk,
                } => R::Start {
                    at,
                    engine_version,
                    contract,
                    registry_hash,
                    restored_through,
                    risk: risk.into(),
                },
                Record::Inputs(v) => R::Inputs(v),
                Record::PolicyLoaded { hash, policy, at } => R::PolicyLoaded { hash, policy, at },
                Record::PolicyState {
                    name,
                    hash,
                    state,
                    reason,
                    at,
                } => R::PolicyState {
                    name,
                    hash,
                    state,
                    reason,
                    at,
                },
                Record::Intent(i) => R::Intent(Box::new((*i).into())),
                Record::Refusal(x) => R::Refusal(x),
                Record::Fill(f) => R::Fill(Box::new((*f).into())),
                Record::Outcome(o) => R::Outcome(Box::new((*o).into())),
                Record::Kill {
                    engaged,
                    flatten,
                    by,
                    at,
                } => R::Kill {
                    engaged,
                    flatten,
                    by,
                    at,
                },
                Record::PoolParams(p) => R::PoolParams(p.into()),
                Record::PolicyCmd { name, cmd, at } => R::PolicyCmd { name, cmd, at },
                Record::Instrument(d) => R::Instrument(d),
                Record::FeedEvent(e) => R::FeedEvent(e),
            }
        }
    }

    /// What a contract-4 build would have written for `r` (tests write old
    /// journals with it).
    pub fn downgrade(r: &cur::Record) -> Record {
        use cur::Record as R;
        if let Some(d) = project(r) {
            return d;
        }
        match r.clone() {
            R::Start {
                at,
                engine_version,
                contract,
                registry_hash,
                restored_through,
                risk,
            } => Record::Start {
                at,
                engine_version,
                contract,
                registry_hash,
                restored_through,
                risk: risk.into(),
            },
            R::Inputs(v) => Record::Inputs(v),
            R::PolicyLoaded { hash, policy, at } => Record::PolicyLoaded { hash, policy, at },
            R::PolicyState {
                name,
                hash,
                state,
                reason,
                at,
            } => Record::PolicyState {
                name,
                hash,
                state,
                reason,
                at,
            },
            R::Kill {
                engaged,
                flatten,
                by,
                at,
            } => Record::Kill {
                engaged,
                flatten,
                by,
                at,
            },
            R::PoolParams(p) => Record::PoolParams(p.into()),
            R::PolicyCmd { name, cmd, at } => Record::PolicyCmd { name, cmd, at },
            R::Instrument(d) => Record::Instrument(d),
            R::FeedEvent(e) => Record::FeedEvent(e),
            R::Intent(_) | R::Refusal(_) | R::Fill(_) | R::Outcome(_) => {
                unreachable!("projected above")
            }
            R::Currency { .. } => panic!("contract 4 had no currency setting"),
            R::LiveFill(_) | R::LiveBalance(_) => panic!("contract 4 had no live trading"),
        }
    }

    /// The contract-4 view of a current decision record: what a contract-4
    /// build would have written for the same decision. `mb sim verify`
    /// compares a contract-4 journal with a replay in this view.
    pub fn project(r: &cur::Record) -> Option<Record> {
        Some(match r {
            cur::Record::Intent(i) => Record::Intent(Box::new(Intent {
                id: i.id,
                policy: i.policy.clone(),
                policy_hash: i.policy_hash,
                instrument: i.instrument,
                side: i.side,
                position: i.position,
                amount_in: i.amount_in,
                expected_out: i.expected_out,
                expected_price: i.expected_price,
                reason: i.reason.clone(),
                slot: i.slot,
                stages: i.stages,
                inputs: i.inputs.clone(),
            })),
            cur::Record::Fill(f) => Record::Fill(Box::new(Fill {
                intent: f.intent,
                ok: f.ok,
                failure: f.failure.clone(),
                filled_at: f.filled_at,
                slot: f.slot,
                amount_in: f.amount_in,
                amount_out: f.amount_out,
                fees_quote: f.fees_quote,
                price: f.price,
                expected_price: f.expected_price,
                slippage_bps: f.slippage_bps,
                latency_us: f.latency_us,
            })),
            cur::Record::Outcome(o) => Record::Outcome(Box::new(Outcome {
                position: o.position,
                policy: o.policy.clone(),
                instrument: o.instrument,
                opened_at: o.opened_at,
                closed_at: o.closed_at,
                quote_in: o.quote_in,
                quote_out: o.quote_out,
                pnl_quote: o.pnl_quote,
                pnl_pct: o.pnl_pct,
                exit_reason: o.exit_reason.clone(),
            })),
            cur::Record::Refusal(x) => Record::Refusal(x.clone()),
            _ => return None,
        })
    }
}

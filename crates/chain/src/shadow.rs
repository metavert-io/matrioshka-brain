//! Shadow mode (Phase 6, 6.9): a paper intent's real transaction, built by
//! [`build`](crate::build) and simulated on mainnet. Nothing is signed or
//! sent: `simulateTransaction` runs with `sigVerify: false` and
//! `replaceRecentBlockhash: true`, so the transaction stays unsigned and
//! is built on a placeholder blockhash.
//!
//! **Whose transaction.** A simulation runs against real accounts: the
//! fee payer must hold the fee, a buy's owner the SOL it spends, a sell's
//! owner the tokens it sells. The brain owns nothing on mainnet before the
//! mandate is funded, so:
//! - the fee payer, and the owner of buys, is a configured funded address
//!   (`payer`: the mandate wallet once funded; until then any well-funded
//!   public address, used only as a simulation payer: no key is needed or
//!   held). A buy larger than its balance less [`PAYER_RESERVE`] is skipped
//!   (`payer_underfunded`) rather than recorded as a failure;
//! - a sell's owner is a real holder of the token, found among the mint's
//!   largest accounts: an associated token account (the address the
//!   builder derives) holding at least the amount sold, owned by a system
//!   account with at least [`HOLDER_MIN_LAMPORTS`] (it funds the wrapped-SOL
//!   account the sell opens), and not the pool's vault. No such holder:
//!   skipped (`no_holder`). The sell keeps the holder's token account open
//!   (the paper position is the whole of a position, not of the holder's).
//!
//! **What's compared.** The amounts are the program's own: the PumpSwap
//! buy or sell event in the simulation's inner instructions (base amount,
//! the quote the trader paid or got, LP, protocol and creator fees). The
//! owner's asset balance before (read just before) and after (returned by
//! the simulation) is a cross-check of the base side.
//!
//! **Limits.**
//! - The chain is simulated when the shadow gets to the intent, not at the
//!   decision: the pool has moved by then. The slots of both are recorded
//!   (`intent_slot`, `slot`) so the report can tell drift from error.
//! - Routes with a Jupiter hop (USDC mode) and pools not quoted in SOL are
//!   skipped: the payer would need USDC, and the hop is a quote, not a
//!   model.
//! - A buy's slippage floor is the policy's limit, an exit has none (as in
//!   the live adapter), so exits fail only when the token can't be sold.
//! - The payer (buys) or holder (sells) may already hold the asset or a
//!   volume accumulator, which can change compute units a little; amounts
//!   don't depend on it.
//! - Mayhem-mode and cashback pools are refused by the builder (skipped,
//!   `pool_unsupported`).

use std::collections::HashMap;
use std::time::{Duration, Instant};

use mb_contracts::exec::{FeeBps, Intent, Side, Venue};
use mb_types::InstrumentId;
use solana_address::Address;
use solana_hash::Hash;
use solana_instruction::Instruction;

use crate::authority::Authority;
use crate::build::{BuildCtx, ComputeUnits, PumpPool, build};
use crate::programs::NATIVE_MINT;
use crate::pumpswap::ix::{self, SYSTEM_PROGRAM_ID, global_config};
use crate::pumpswap::{GlobalConfig, PoolState, token_amount};
use crate::rpc::{Blockhash, ChainRpc};

/// What a buy's payer keeps beyond the amount: fees, rent for the
/// accounts the buy opens.
pub const PAYER_RESERVE: u64 = 10_000_000;
/// A sell's holder must have this much SOL (the wrapped-SOL account's
/// rent, about 0.002 SOL, with room).
pub const HOLDER_MIN_LAMPORTS: u64 = 3_000_000;
/// Pool and global config accounts are kept this long.
const POOL_TTL: Duration = Duration::from_secs(3600);
/// A holder found for a mint is reused this long.
const HOLDER_TTL: Duration = Duration::from_secs(300);
/// Largest accounts looked at for a holder.
const HOLDER_CANDIDATES: usize = 8;

/// How a shadowed intent ended.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Outcome {
    /// Simulated, would succeed.
    Ok,
    /// Simulated, would fail (`reason`).
    Failed,
    /// Not simulated, by design (`reason`): budget, route, no holder…
    Skipped,
    /// Not simulated: something went wrong (`reason`: rpc, build, …).
    Error,
}

impl Outcome {
    pub fn as_str(self) -> &'static str {
        match self {
            Outcome::Ok => "ok",
            Outcome::Failed => "failed",
            Outcome::Skipped => "skipped",
            Outcome::Error => "error",
        }
    }
}

/// One intent's shadow.
#[derive(Clone, Debug, PartialEq)]
pub struct ShadowResult {
    pub outcome: Outcome,
    /// Why it failed, was skipped or errored (empty when ok).
    pub reason: String,
    /// More about it (an error message, without URLs).
    pub detail: String,
    /// Whose transaction it was: "payer" or "holder".
    pub simulated_as: String,
    /// The owner it ran as.
    pub owner: Option<Address>,
    /// The program's amounts, as the paper `Fill`: quote spent and base
    /// received for a buy, base sold and quote received for a sell.
    pub amount_in: Option<u64>,
    pub amount_out: Option<u64>,
    /// Pool fees (LP, protocol, creator), quote.
    pub fees_quote: Option<u64>,
    /// The owner's asset balance change (after less before).
    pub balance_change: Option<i64>,
    pub compute_units: Option<u64>,
    pub compute_limit: Option<u32>,
    /// The slot simulated at.
    pub slot: Option<u64>,
    /// RPC calls this shadow made.
    pub calls: u32,
}

impl ShadowResult {
    fn not_run(outcome: Outcome, reason: &str, detail: impl Into<String>, calls: u32) -> Self {
        Self {
            outcome,
            reason: reason.into(),
            detail: detail.into(),
            simulated_as: String::new(),
            owner: None,
            amount_in: None,
            amount_out: None,
            fees_quote: None,
            balance_change: None,
            compute_units: None,
            compute_limit: None,
            slot: None,
            calls,
        }
    }

    pub fn skipped(reason: &str, detail: impl Into<String>) -> Self {
        Self::not_run(Outcome::Skipped, reason, detail, 0)
    }
}

/// The pool an intent trades, as the brain knows it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PoolRef {
    pub address: Address,
    pub fees: FeeBps,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Holder {
    owner: Address,
    amount: u64,
}

/// The payer, and the owner its instructions run as.
struct As {
    payer: Address,
    owner: Address,
}

impl Authority for As {
    fn payer(&self) -> Address {
        self.payer
    }
    fn owner(&self) -> Address {
        self.owner
    }
    fn wrap(&self, ixs: Vec<Instruction>) -> Vec<Instruction> {
        ixs
    }
}

pub struct Shadow {
    rpc: ChainRpc,
    payer: Address,
    pub compute: ComputeUnits,
    /// Micro-lamports per CU bid in the simulated transaction.
    pub priority_micro_lamports: u64,
    pools: HashMap<InstrumentId, (PumpPool, Instant)>,
    holders: HashMap<Address, (Holder, Instant)>,
}

/// Counts the calls one shadow makes.
struct Calls(u32);

impl Shadow {
    pub fn new(rpc: ChainRpc, payer: Address) -> Self {
        Self {
            rpc,
            payer,
            compute: ComputeUnits::default(),
            priority_micro_lamports: 0,
            pools: HashMap::new(),
            holders: HashMap::new(),
        }
    }

    pub fn payer(&self) -> Address {
        self.payer
    }

    /// Builds `intent`'s transaction and simulates it (see the module
    /// doc). `entry_slippage_bps`: the policy's limit, for a buy's floor.
    pub async fn run(
        &mut self,
        intent: &Intent,
        pool: PoolRef,
        entry_slippage_bps: u32,
    ) -> ShadowResult {
        let mut calls = Calls(0);
        let r = self
            .run_inner(intent, pool, entry_slippage_bps, &mut calls)
            .await;
        let mut r = r.unwrap_or_else(|(o, reason, detail)| {
            ShadowResult::not_run(o, reason, crate::strip_urls(&detail), 0)
        });
        r.calls = calls.0;
        r
    }

    async fn pool(
        &mut self,
        id: InstrumentId,
        p: PoolRef,
        calls: &mut Calls,
    ) -> Result<PumpPool, Stop> {
        if let Some((pp, at)) = self.pools.get(&id)
            && pp.pool == p.address
            && at.elapsed() < POOL_TTL
        {
            let mut pp = pp.clone();
            pp.fees = p.fees;
            return Ok(pp);
        }
        calls.0 += 1;
        let a = self
            .rpc
            .account_infos(&[p.address, global_config()])
            .await
            .map_err(rpc_err)?;
        let state = a[0]
            .as_ref()
            .and_then(|a| PoolState::decode(&a.data))
            .ok_or_else(|| err("pool", "the pool account doesn't decode"))?;
        let global = a[1]
            .as_ref()
            .and_then(|a| GlobalConfig::decode(&a.data))
            .ok_or_else(|| err("pool", "the global config doesn't decode"))?;
        if state.quote_mint != NATIVE_MINT {
            return Err((
                Outcome::Skipped,
                "quote_not_sol",
                "the pool isn't quoted in SOL".into(),
            ));
        }
        calls.0 += 1;
        let m = self
            .rpc
            .account_infos(&[state.base_mint, state.quote_mint])
            .await
            .map_err(rpc_err)?;
        let prog = |i: usize| m[i].as_ref().map(|a| a.owner);
        let (Some(bp), Some(qp)) = (prog(0), prog(1)) else {
            return Err(err("pool", "a mint account is missing"));
        };
        let pp = PumpPool::from_accounts(p.address, &state, &global, bp, qp, p.fees).ok_or((
            Outcome::Skipped,
            "pool_unsupported",
            "mayhem-mode or cashback pool".to_string(),
        ))?;
        self.pools.insert(id, (pp.clone(), Instant::now()));
        Ok(pp)
    }

    /// A holder of at least `amount` of the pool's base (see the module
    /// doc); None if none qualifies.
    async fn holder(
        &mut self,
        pp: &PumpPool,
        amount: u64,
        calls: &mut Calls,
    ) -> Result<Option<Holder>, Stop> {
        if let Some((h, at)) = self.holders.get(&pp.base_mint)
            && h.amount >= amount
            && at.elapsed() < HOLDER_TTL
        {
            return Ok(Some(*h));
        }
        calls.0 += 1;
        let largest = self
            .rpc
            .token_largest_accounts(&pp.base_mint)
            .await
            .map_err(rpc_err)?;
        let cands: Vec<Address> = largest
            .iter()
            .filter(|h| h.amount >= amount && h.account != pp.base_vault)
            .take(HOLDER_CANDIDATES)
            .map(|h| h.account)
            .collect();
        if cands.is_empty() {
            return Ok(None);
        }
        calls.0 += 1;
        let infos = self.rpc.account_infos(&cands).await.map_err(rpc_err)?;
        let mut owners: Vec<(Address, u64)> = vec![];
        for (acct, info) in cands.iter().zip(infos) {
            let Some(info) = info else { continue };
            if info.owner != pp.base_token_program {
                continue;
            }
            let (Some(owner), Some(amt)) = (
                info.data
                    .get(32..64)
                    .map(|b| Address::new_from_array(b.try_into().unwrap())),
                token_amount(&info.data),
            ) else {
                continue;
            };
            if amt >= amount
                && owner != pp.pool
                && ix::ata(&owner, &pp.base_token_program, &pp.base_mint) == *acct
            {
                owners.push((owner, amt));
            }
        }
        if owners.is_empty() {
            return Ok(None);
        }
        calls.0 += 1;
        let keys: Vec<Address> = owners.iter().map(|o| o.0).collect();
        let sys = self.rpc.account_infos(&keys).await.map_err(rpc_err)?;
        let found = owners.iter().zip(sys).find_map(|((o, amt), a)| {
            a.filter(|a| a.owner == SYSTEM_PROGRAM_ID && a.lamports >= HOLDER_MIN_LAMPORTS)
                .map(|_| Holder {
                    owner: *o,
                    amount: *amt,
                })
        });
        if let Some(h) = found {
            self.holders.insert(pp.base_mint, (h, Instant::now()));
        }
        Ok(found)
    }

    async fn run_inner(
        &mut self,
        intent: &Intent,
        pool: PoolRef,
        entry_slippage_bps: u32,
        calls: &mut Calls,
    ) -> Result<ShadowResult, Stop> {
        let legs = &intent.route.legs;
        if legs.iter().any(|l| l.venue == Venue::Jupiter) {
            return Err((
                Outcome::Skipped,
                "hop_route",
                "routes with a Jupiter hop aren't simulated".into(),
            ));
        }
        if legs.len() != 1 || legs[0].pool != Some(intent.instrument) {
            return Err((
                Outcome::Skipped,
                "route",
                "only one-leg routes in the intent's pool are simulated".into(),
            ));
        }
        let pp = self.pool(intent.instrument, pool, calls).await?;
        let base_ata = |owner: &Address| ix::ata(owner, &pp.base_token_program, &pp.base_mint);
        let (owner, before, simulated_as) = match intent.side {
            Side::Buy => {
                calls.0 += 1;
                let a = self
                    .rpc
                    .account_infos(&[self.payer, base_ata(&self.payer)])
                    .await
                    .map_err(rpc_err)?;
                let lamports = a[0].as_ref().map_or(0, |a| a.lamports);
                if lamports < intent.amount_in.saturating_add(PAYER_RESERVE) {
                    return Err((
                        Outcome::Skipped,
                        "payer_underfunded",
                        format!(
                            "the payer has {lamports} lamports; the buy needs {} plus {PAYER_RESERVE}",
                            intent.amount_in
                        ),
                    ));
                }
                let before = a[1]
                    .as_ref()
                    .and_then(|a| token_amount(&a.data))
                    .unwrap_or(0);
                (self.payer, before, "payer")
            }
            Side::Sell => match self.holder(&pp, intent.amount_in, calls).await? {
                Some(h) => (h.owner, h.amount, "holder"),
                None => {
                    return Err((
                        Outcome::Skipped,
                        "no_holder",
                        "no holder of the token to simulate the sell as".into(),
                    ));
                }
            },
        };
        let pools = HashMap::from([(intent.instrument, pp.clone())]);
        let auth = As {
            payer: self.payer,
            owner,
        };
        let ctx = BuildCtx {
            authority: &auth,
            // Replaced by the node (`replaceRecentBlockhash`).
            blockhash: Blockhash {
                hash: Hash::default(),
                last_valid_block_height: 0,
            },
            priority_micro_lamports: self.priority_micro_lamports,
            tip: None,
            pools: &pools,
            jupiter: None,
            entry_slippage_bps,
            exit_slippage_bps: None,
            close_after_sell: false,
            compute: self.compute,
        };
        let built = build(intent, &ctx)
            .await
            .map_err(|e| err("build", &e.to_string()))?;
        let ata = base_ata(&owner);
        calls.0 += 1;
        let sim = self
            .rpc
            .simulate(&built.tx, &[ata])
            .await
            .map_err(rpc_err)?;
        let after = sim.accounts[0]
            .as_ref()
            .and_then(|a| token_amount(&a.data))
            .unwrap_or(0);
        let mut r = ShadowResult {
            outcome: Outcome::Ok,
            reason: String::new(),
            detail: String::new(),
            simulated_as: simulated_as.into(),
            owner: Some(owner),
            amount_in: None,
            amount_out: None,
            fees_quote: None,
            balance_change: None,
            compute_units: sim.units_consumed,
            compute_limit: Some(built.compute_unit_limit),
            slot: Some(sim.slot),
            calls: 0,
        };
        if let Some(why) = sim.failure_reason() {
            r.outcome = Outcome::Failed;
            r.reason = why;
            r.detail = sim.err.as_ref().map_or(String::new(), |e| e.to_string());
            return Ok(r);
        }
        let Some(e) = sim.events.first() else {
            r.outcome = Outcome::Error;
            r.reason = "no_swap_event".into();
            r.detail = "the simulation succeeded without a PumpSwap event".into();
            return Ok(r);
        };
        let (a_in, a_out) = if e.buy {
            (e.trader_quote(), e.base_amount)
        } else {
            (e.base_amount, e.trader_quote())
        };
        r.amount_in = Some(a_in);
        r.amount_out = Some(a_out);
        r.fees_quote = Some(e.fees());
        r.balance_change = Some(after as i64 - before as i64);
        Ok(r)
    }
}

type Stop = (Outcome, &'static str, String);

fn err(reason: &'static str, detail: &str) -> Stop {
    (Outcome::Error, reason, detail.to_string())
}

fn rpc_err(e: anyhow::Error) -> Stop {
    (Outcome::Error, "rpc", format!("{e:#}"))
}

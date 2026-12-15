//! The signer's local mandate check: what a transaction would do, decided
//! from its bytes alone (no RPC), before the key touches it. Swig checks
//! again on chain; this check is stricter where Swig can't be (destinations,
//! the session key's own costs) and refuses whatever it cannot decode.
//!
//! A transaction is signed only if:
//! - its fee payer is the session key and it needs no other signature;
//! - it names no address lookup tables (their accounts can't be read
//!   without RPC);
//! - its top-level Compute Budget instructions are at most one
//!   `SetComputeUnitLimit` and one `SetComputeUnitPrice`, and the priority
//!   fee they set (below) is within the mandate's `max_priority_lamports`;
//! - in `swig` mode, every other top-level instruction is an
//!   associated-token-account create for the wallet paid by the session key,
//!   a tip, or a Swig `SignV2` for the mandate's wallet and role with the
//!   session key as authority; in `direct` mode (tests, the twin) the session
//!   key is the wallet and every instruction is checked as if it were inside
//!   `SignV2`;
//! - every instruction run as the wallet calls an allowed program, in a form
//!   the signer can decode (below), and sends value only to the wallet's own
//!   accounts;
//! - its tips together are within the mandate's `max_tip_lamports`;
//! - what it can take out fits what is left of the local window (see
//!   "What counts" below).
//!
//! Decoded forms: System `Transfer`; Token and Token-2022 `Transfer`,
//! `TransferChecked`, `SyncNative`, `CloseAccount`; associated token
//! `Create`/`CreateIdempotent`; PumpSwap `buy`, `buy_exact_quote_in`, `sell`;
//! Jupiter v6 `route` and `shared_accounts_route` without a platform fee;
//! Compute Budget `SetComputeUnitLimit` and `SetComputeUnitPrice` (top level
//! only). Everything else is refused.
//!
//! ## What counts
//!
//! Lamports (`Outflow::lamports`, against `sol_out_per_window`) are the sum
//! of:
//! - SOL out of the wallet's own SOL position: system transfers from the
//!   wallet (wrapping SOL) and [`ATA_RENT_ALLOWANCE`] for each token account
//!   the wallet pays for and doesn't close back into itself later in the
//!   same transaction (a sell's wrapped-SOL account, opened and closed in
//!   one transaction, costs nothing);
//! - the session key's costs: its tips and the priority fee,
//!   `ceil(price × limit / 1_000_000)` with the limit taken as
//!   [`MAX_COMPUTE_UNIT_LIMIT`] when none is set. The base fee (5,000
//!   lamports for the one signature) is not counted.
//!
//! Each quote asset (`Outflow::quote`, against its `per_window`) counts
//! PumpSwap buys at their maximum input, PumpSwap sells at their base input
//! when the base mint is itself a listed asset (a token the owner lets the
//! brain sell, or a pool whose base is USDC), Jupiter routes at their input
//! amount when the input is a listed asset, and token transfers out of the
//! wallet's accounts of that mint.
//!
//! **Exits.** A transaction is an exit when it sells (a PumpSwap `sell`, or a
//! Jupiter route from an unlisted token into a listed asset), buys nothing,
//! and takes no SOL out of the wallet's SOL position (net of token accounts
//! it opens and closes again). An exit brings SOL in, so it is never refused
//! for want of SOL budget while it fits [`exit_reserve`]: its costs (tips
//! and priority fee, each still under its own per-transaction cap) are
//! checked against what is left of the window plus that reserve, and still
//! recorded, so they come out of what later buys may spend. Without a
//! reserve a position bought near the limit couldn't be sold until the
//! window rolled; without a bound on it, a run of exits could spend the
//! session key's SOL on fees without limit. Quote limits apply to exits as
//! to everything else (Swig enforces them on chain as well).
//!
//! ## The anchor key
//!
//! [`check_anchor`] is the anchor key's own policy (Phase 8), apart from
//! the mandate: one `mb-anchor/1` Memo transaction paid by the anchor key,
//! with the compute budget and nothing else, under daily caps (see its doc).

use std::collections::BTreeMap;

use mb_swig::ix::decode_sign_v2;
use mb_swig::mandate::{Mandate, Mode};
use mb_swig::programs::{
    ASSOCIATED_TOKEN, COMPUTE_BUDGET, JUPITER, PUMPSWAP, SYSTEM, TOKEN, TOKEN_2022, ata,
};
use serde::Serialize;
use solana_address::Address;
use solana_instruction::{AccountMeta, Instruction};
use solana_transaction::versioned::VersionedTransaction;

pub const PUMPSWAP_BUY: [u8; 8] = [102, 6, 61, 18, 1, 218, 235, 234];
pub const PUMPSWAP_BUY_EXACT_QUOTE_IN: [u8; 8] = [198, 46, 21, 82, 180, 217, 232, 112];
pub const PUMPSWAP_SELL: [u8; 8] = [51, 230, 133, 164, 1, 127, 131, 173];
/// Anchor discriminators: the first 8 bytes of sha256("global:<name>").
pub const JUPITER_ROUTE: [u8; 8] = [229, 23, 203, 151, 122, 227, 173, 42];
pub const JUPITER_SHARED_ACCOUNTS_ROUTE: [u8; 8] = [193, 32, 155, 51, 65, 214, 156, 129];

/// Lamports counted for an associated token account the wallet pays for
/// and doesn't close again in the same transaction (above the rent of a
/// Token-2022 account with the usual extensions).
pub const ATA_RENT_ALLOWANCE: u64 = 2_500_000;

/// The runtime's largest compute-unit limit; the limit a priority fee is
/// computed at when a transaction sets a price but no limit (the runtime's
/// default limit is lower, so this never undercounts).
pub const MAX_COMPUTE_UNIT_LIMIT: u32 = 1_400_000;

/// The lamports exits may spend on their own tips and priority fees beyond
/// `sol_out_per_window` in one window: the mandate's
/// `exit_reserve_lamports`, which the owner sets (0.06 SOL by default: 20
/// exits at the default caps, or about 58 at a 1,000,000 tip and the core's
/// default bid).
pub fn exit_reserve(m: &Mandate) -> u64 {
    m.exit_reserve_lamports
}

/// The priority fee a compute-unit price costs at a limit, lamports,
/// rounded up as the runtime charges it.
pub fn priority_fee(limit: u32, micro_lamports_per_cu: u64) -> u64 {
    let f = (limit as u128 * micro_lamports_per_cu as u128).div_ceil(1_000_000);
    u64::try_from(f).unwrap_or(u64::MAX)
}

fn is_zero(x: &u64) -> bool {
    *x == 0
}

/// What a transaction can take out of the wallet, as far as the signer can
/// tell, or what is left of the local window. Quote amounts are raw units
/// by mint.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize)]
pub struct Outflow {
    pub lamports: u64,
    pub quote: BTreeMap<String, u64>,
    /// Only in what is left of a window: the lamports an exit may still
    /// spend on its tips and priority fee (what is left plus what is left of
    /// the [`exit_reserve`]). Always 0 in a transaction's outflow.
    #[serde(default, skip_serializing_if = "is_zero")]
    pub exit_lamports: u64,
}

impl Outflow {
    fn add_quote(&mut self, mint: &Address, amount: u64) {
        let e = self.quote.entry(mint.to_string()).or_default();
        *e = e.saturating_add(amount);
    }

    pub fn add(&mut self, other: &Outflow) {
        self.lamports = self.lamports.saturating_add(other.lamports);
        for (m, a) in &other.quote {
            let e = self.quote.entry(m.clone()).or_default();
            *e = e.saturating_add(*a);
        }
    }
}

/// The checked transaction: what it may take out, and the programs it runs
/// as the wallet.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Assessment {
    pub outflow: Outflow,
    pub programs: Vec<String>,
    /// The tips it pays, lamports (in `outflow.lamports`).
    pub tips: u64,
    /// The priority fee it sets, lamports (in `outflow.lamports`).
    pub priority_fee: u64,
    /// An exit (see the module doc): checked against the exit reserve.
    pub exit: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error("{0}")]
pub struct Refusal(pub String);

fn refuse<T>(s: impl Into<String>) -> Result<T, Refusal> {
    Err(Refusal(s.into()))
}

/// The top-level instructions of a transaction, with signer and writable
/// flags from its header.
pub fn instructions(tx: &VersionedTransaction) -> Result<Vec<Instruction>, Refusal> {
    let m = &tx.message;
    if m.address_table_lookups().is_some_and(|l| !l.is_empty()) {
        return refuse("address lookup tables can't be checked without RPC");
    }
    let keys = m.static_account_keys();
    let h = m.header();
    let signed = h.num_required_signatures as usize;
    let ro_signed = h.num_readonly_signed_accounts as usize;
    let ro_unsigned = h.num_readonly_unsigned_accounts as usize;
    if signed > keys.len() || ro_signed > signed || ro_unsigned > keys.len() - signed {
        return refuse("malformed message header");
    }
    let writable = |i: usize| {
        if i < signed {
            i < signed - ro_signed
        } else {
            i < keys.len() - ro_unsigned
        }
    };
    let key = |i: u8| {
        keys.get(i as usize)
            .copied()
            .ok_or_else(|| Refusal("account index out of range".into()))
    };
    m.instructions()
        .iter()
        .map(|ci| {
            Ok(Instruction {
                program_id: key(ci.program_id_index)?,
                accounts: ci
                    .accounts
                    .iter()
                    .map(|&i| {
                        Ok(AccountMeta {
                            pubkey: key(i)?,
                            is_signer: (i as usize) < signed,
                            is_writable: writable(i as usize),
                        })
                    })
                    .collect::<Result<_, Refusal>>()?,
                data: ci.data.clone(),
            })
        })
        .collect()
}

/// Checks `tx` against `mandate` for `session`, with `left` the outflow
/// still allowed in the local window. Returns what it may take out.
pub fn check(
    mandate: &Mandate,
    session: &Address,
    tx: &VersionedTransaction,
    left: &Outflow,
) -> Result<Assessment, Refusal> {
    let keys = tx.message.static_account_keys();
    if keys.first() != Some(session) {
        return refuse("the fee payer is not the session key");
    }
    if tx.message.header().num_required_signatures != 1 {
        return refuse("the transaction needs signatures besides the session key's");
    }
    let ixs = instructions(tx)?;
    let mut ctx = Ctx {
        mandate,
        wallet: *session,
        session: *session,
        out: Outflow::default(),
        programs: Vec::new(),
        wallet_lamports: 0,
        opened: Vec::new(),
        tips: 0,
        cu_limit: None,
        cu_price: None,
        sells: 0,
        buys: 0,
    };
    match mandate.mode {
        Mode::Direct => {
            for ix in &ixs {
                if ix.program_id == COMPUTE_BUDGET {
                    ctx.compute_budget(ix)?;
                    continue;
                }
                ctx.inner(ix)?;
            }
        }
        Mode::Swig => {
            let (Some(config), Some(wallet), Some(role)) =
                (mandate.swig, mandate.wallet, mandate.role_id)
            else {
                return refuse("the mandate has no Swig wallet and role yet");
            };
            ctx.wallet = wallet;
            for ix in &ixs {
                if ix.program_id == COMPUTE_BUDGET {
                    ctx.compute_budget(ix)?;
                    continue;
                }
                if ix.program_id == ASSOCIATED_TOKEN {
                    // Paid by the session key, for the wallet.
                    ctx.create_ata(ix, session)?;
                    continue;
                }
                if ix.program_id == SYSTEM
                    && acc(ix, 0)? == *session
                    && mandate
                        .tip_accounts
                        .iter()
                        .any(|t| *t == acc(ix, 1).map(|a| a.to_string()).unwrap_or_default())
                {
                    // A tip from the session key (capped in `system`).
                    ctx.system(ix)?;
                    continue;
                }
                if ix.program_id == mb_swig::PROGRAM_ID {
                    let v = decode_sign_v2(ix).map_err(|e| Refusal(format!("Swig: {e}")))?;
                    if v.config != config || v.wallet != wallet {
                        return refuse("SignV2 for another Swig wallet");
                    }
                    if v.role_id != role {
                        return refuse(format!("SignV2 through role {}, not {role}", v.role_id));
                    }
                    if v.authority != *session {
                        return refuse("SignV2 with another authority");
                    }
                    for inner in &v.inner {
                        ctx.inner(inner)?;
                    }
                    continue;
                }
                return refuse(format!(
                    "{} at top level: only compute budget, token-account creation and Swig SignV2 are allowed",
                    ix.program_id
                ));
            }
        }
    }
    let priority_fee = priority_fee(
        ctx.cu_limit.unwrap_or(MAX_COMPUTE_UNIT_LIMIT),
        ctx.cu_price.unwrap_or(0),
    );
    if priority_fee > mandate.max_priority_lamports {
        return refuse(format!(
            "priority fee of {priority_fee} lamports, over the mandate's {}",
            mandate.max_priority_lamports
        ));
    }
    // Rent for the token accounts the wallet opened and didn't close again.
    let rent = ATA_RENT_ALLOWANCE.saturating_mul(ctx.opened.len() as u64);
    let wallet_lamports = ctx.wallet_lamports.saturating_add(rent);
    let costs = ctx.tips.saturating_add(priority_fee);
    let exit = ctx.sells > 0 && ctx.buys == 0 && wallet_lamports == 0;
    let Ctx {
        mut out,
        programs,
        tips,
        ..
    } = ctx;
    out.lamports = wallet_lamports.saturating_add(costs);
    if exit {
        // Only the session key's costs; each already under its own cap.
        let may = left.lamports.max(left.exit_lamports);
        if out.lamports > may {
            return refuse(format!(
                "over the daily limit and the exit reserve: an exit's {} lamports of tips and fees, {may} left",
                out.lamports
            ));
        }
    } else if out.lamports > left.lamports {
        return refuse(format!(
            "over the daily limit: {} lamports out, {} left",
            out.lamports, left.lamports
        ));
    }
    for (mint, amount) in &out.quote {
        let have = left.quote.get(mint).copied().unwrap_or(0);
        if *amount > have {
            return refuse(format!(
                "over the daily limit: {amount} of {mint} out, {have} left"
            ));
        }
    }
    Ok(Assessment {
        outflow: out,
        programs,
        tips,
        priority_fee,
        exit,
    })
}

struct Ctx<'a> {
    mandate: &'a Mandate,
    /// The account the instructions act as: the Swig wallet, or the session
    /// key in direct mode.
    wallet: Address,
    session: Address,
    /// Quote amounts; `lamports` is filled in at the end.
    out: Outflow,
    programs: Vec<String>,
    /// SOL out of the wallet's SOL position (transfers), rent aside.
    wallet_lamports: u64,
    /// Token accounts the wallet paid for and hasn't closed into itself
    /// again (yet) in this transaction.
    opened: Vec<Address>,
    /// Tips so far in this transaction.
    tips: u64,
    cu_limit: Option<u32>,
    cu_price: Option<u64>,
    /// Swap legs that sell into a listed asset, and legs that buy with one.
    sells: u32,
    buys: u32,
}

fn acc(ix: &Instruction, i: usize) -> Result<Address, Refusal> {
    ix.accounts
        .get(i)
        .map(|m| m.pubkey)
        .ok_or_else(|| Refusal(format!("{}: missing account {i}", ix.program_id)))
}

fn u64_at(d: &[u8], o: usize) -> Result<u64, Refusal> {
    d.get(o..o + 8)
        .map(|b| u64::from_le_bytes(b.try_into().unwrap()))
        .ok_or_else(|| Refusal("instruction data too short".into()))
}

impl Ctx<'_> {
    fn own_ata(&self, account: &Address, mint: &Address) -> bool {
        [TOKEN, TOKEN_2022]
            .iter()
            .any(|tp| ata(&self.wallet, tp, mint) == *account)
    }

    /// The quote mint whose wallet ATA `account` is, if any.
    fn quote_account(&self, account: &Address) -> Option<Address> {
        self.mandate
            .quote_assets
            .iter()
            .find(|q| self.own_ata(account, &q.mint))
            .map(|q| q.mint)
    }

    fn create_ata(&mut self, ix: &Instruction, payer_ok: &Address) -> Result<(), Refusal> {
        if !(ix.data.is_empty() || ix.data == [0] || ix.data == [1]) {
            return refuse("associated token: only Create and CreateIdempotent");
        }
        // payer, account, owner, mint, system program, token program
        let payer = acc(ix, 0)?;
        let account = acc(ix, 1)?;
        if acc(ix, 2)? != self.wallet {
            return refuse("associated token account for an owner other than the wallet");
        }
        if ata(&self.wallet, &acc(ix, 5)?, &acc(ix, 3)?) != account {
            return refuse("associated token: the account is not the wallet's for that mint");
        }
        if payer == self.wallet {
            // Rent, unless the account is closed back into the wallet later
            // in this transaction (see `token`).
            self.opened.push(account);
        } else if payer != *payer_ok {
            return refuse("associated token account paid by a third account");
        }
        Ok(())
    }

    /// A top-level Compute Budget instruction: at most one limit and one
    /// price; anything else (heap frames, loaded-data limits, the old
    /// `RequestUnits`) is refused.
    fn compute_budget(&mut self, ix: &Instruction) -> Result<(), Refusal> {
        compute_budget(ix, &mut self.cu_limit, &mut self.cu_price)
    }

    /// An instruction run as the wallet.
    fn inner(&mut self, ix: &Instruction) -> Result<(), Refusal> {
        let p = ix.program_id;
        if !self.mandate.allows_program(&p) {
            return refuse(format!("program {p} is not in the mandate"));
        }
        if !self.programs.contains(&p.to_string()) {
            self.programs.push(p.to_string());
        }
        let d = &ix.data;
        if p == COMPUTE_BUDGET {
            // The runtime reads compute budget only at top level; inside the
            // Swig wrap it would do nothing the signer could account for.
            refuse("compute budget inside the Swig wrap: only at top level")
        } else if p == SYSTEM {
            self.system(ix)
        } else if p == TOKEN || p == TOKEN_2022 {
            self.token(ix)
        } else if p == ASSOCIATED_TOKEN {
            let session = self.session;
            self.create_ata(ix, &session)
        } else if p == PUMPSWAP {
            self.pumpswap(ix)
        } else if p == JUPITER {
            self.jupiter(ix)
        } else {
            refuse(format!(
                "program {p} is allowed but the signer can't decode its instructions ({} bytes)",
                d.len()
            ))
        }
    }

    fn system(&mut self, ix: &Instruction) -> Result<(), Refusal> {
        let d = &ix.data;
        if d.len() != 12 || d[..4] != [2, 0, 0, 0] {
            return refuse("system: only Transfer");
        }
        let from = acc(ix, 0)?;
        let to = acc(ix, 1)?;
        let amount = u64_at(d, 4)?;
        // A tip, from the session key to a listed tip account, capped.
        if from == self.session
            && self
                .mandate
                .tip_accounts
                .iter()
                .any(|t| *t == to.to_string())
        {
            // The cap is per transaction: every tip in it together.
            self.tips = self.tips.saturating_add(amount);
            if self.tips > self.mandate.max_tip_lamports {
                return refuse(format!(
                    "tips of {} lamports in one transaction, over the mandate's {}",
                    self.tips, self.mandate.max_tip_lamports
                ));
            }
            return Ok(());
        }
        if from != self.wallet {
            return refuse("system transfer from an account other than the wallet");
        }
        // SOL may only go to the wallet's own wrapped-SOL account.
        if !self.own_ata(&to, &mb_swig::programs::WSOL_MINT) {
            return refuse(format!("SOL to {to}, not the wallet's own account"));
        }
        self.wallet_lamports = self.wallet_lamports.saturating_add(amount);
        Ok(())
    }

    fn token(&mut self, ix: &Instruction) -> Result<(), Refusal> {
        let d = &ix.data;
        match d.first() {
            Some(3) if d.len() == 9 => {
                // Transfer: source, destination, authority
                let (src, dst) = (acc(ix, 0)?, acc(ix, 1)?);
                if self.quote_account(&dst).is_none() {
                    return refuse(format!(
                        "token transfer to {dst}, not the wallet's own account"
                    ));
                }
                if let Some(m) = self.quote_account(&src) {
                    self.out.add_quote(&m, u64_at(d, 1)?);
                }
                Ok(())
            }
            Some(12) if d.len() == 10 => {
                // TransferChecked: source, mint, destination, authority
                let (src, mint, dst) = (acc(ix, 0)?, acc(ix, 1)?, acc(ix, 2)?);
                if !self.own_ata(&dst, &mint) {
                    return refuse(format!(
                        "token transfer to {dst}, not the wallet's own account"
                    ));
                }
                if self.mandate.quote(&mint).is_some() && self.own_ata(&src, &mint) {
                    self.out.add_quote(&mint, u64_at(d, 1)?);
                } else if self.mandate.quote(&mint).is_some() {
                    return refuse(
                        "quote asset moved from an account the signer can't account for",
                    );
                }
                Ok(())
            }
            Some(17) if d.len() == 1 => Ok(()), // SyncNative
            Some(9) if d.len() == 1 => {
                // CloseAccount: account, destination, owner
                let (account, dst) = (acc(ix, 0)?, acc(ix, 1)?);
                if dst != self.wallet {
                    return refuse("closing a token account into another account");
                }
                // An account the wallet opened earlier in this transaction:
                // its rent comes back.
                if let Some(i) = self.opened.iter().position(|a| *a == account) {
                    self.opened.swap_remove(i);
                }
                Ok(())
            }
            _ => refuse("token: only Transfer, TransferChecked, SyncNative and CloseAccount"),
        }
    }

    fn pumpswap(&mut self, ix: &Instruction) -> Result<(), Refusal> {
        let d = &ix.data;
        let disc: [u8; 8] = d
            .get(..8)
            .and_then(|b| b.try_into().ok())
            .ok_or_else(|| Refusal("PumpSwap: data too short".into()))?;
        // pool, user, global_config, base_mint, quote_mint, user_base, user_quote
        if acc(ix, 1)? != self.wallet {
            return refuse("PumpSwap: the user is not the wallet");
        }
        let (base_mint, quote_mint) = (acc(ix, 3)?, acc(ix, 4)?);
        let (user_base, user_quote) = (acc(ix, 5)?, acc(ix, 6)?);
        if !self.own_ata(&user_base, &base_mint) || !self.own_ata(&user_quote, &quote_mint) {
            return refuse("PumpSwap: token accounts are not the wallet's own");
        }
        if self.mandate.quote(&quote_mint).is_none() {
            return refuse(format!(
                "PumpSwap: quote {quote_mint} is not a mandate quote asset"
            ));
        }
        match disc {
            // buy: base_amount_out, max_quote_amount_in
            PUMPSWAP_BUY => {
                self.buys += 1;
                self.out.add_quote(&quote_mint, u64_at(d, 16)?);
            }
            // buy_exact_quote_in: spendable_quote_in, min_base_amount_out
            PUMPSWAP_BUY_EXACT_QUOTE_IN => {
                self.buys += 1;
                self.out.add_quote(&quote_mint, u64_at(d, 8)?);
            }
            // sell: base_amount_in, min_quote_amount_out. The base leaves
            // the wallet: counted when its mint is a listed asset (a token
            // the owner lets the brain sell, or a pool whose base is USDC).
            PUMPSWAP_SELL => {
                self.sells += 1;
                let base_in = u64_at(d, 8)?;
                if self.mandate.quote(&base_mint).is_some() {
                    self.out.add_quote(&base_mint, base_in);
                }
            }
            _ => return refuse("PumpSwap: only buy, buy_exact_quote_in and sell"),
        }
        Ok(())
    }

    fn jupiter(&mut self, ix: &Instruction) -> Result<(), Refusal> {
        let d = &ix.data;
        let disc: [u8; 8] = d
            .get(..8)
            .and_then(|b| b.try_into().ok())
            .ok_or_else(|| Refusal("Jupiter: data too short".into()))?;
        // Both routes end with in_amount u64, quoted_out u64, slippage_bps
        // u16, platform_fee_bps u8.
        if d.len() < 8 + 19 {
            return refuse("Jupiter: data too short");
        }
        let in_amount = u64_at(d, d.len() - 19)?;
        // Up to 2.55% of the output would go to the platform fee account:
        // we never set one, so a fee or a fee account is refused.
        let platform_fee_bps = d[d.len() - 1];
        if platform_fee_bps != 0 {
            return refuse(format!("Jupiter: a platform fee of {platform_fee_bps} bps"));
        }
        // route: token_program, user_transfer_authority, user_source,
        // user_destination, destination_token_account?, destination_mint,
        // platform_fee_account?, event_authority, program.
        // shared_accounts_route: token_program, program_authority,
        // user_transfer_authority, source, program_source,
        // program_destination, destination, source_mint, destination_mint,
        // platform_fee_account?, token_2022_program?, event_authority,
        // program. An absent optional account is Jupiter's program id.
        let (authority, src, dst, src_mint, dst_mint, fee_account) = match disc {
            JUPITER_ROUTE => (
                acc(ix, 1)?,
                acc(ix, 2)?,
                acc(ix, 3)?,
                None,
                acc(ix, 5)?,
                acc(ix, 6)?,
            ),
            JUPITER_SHARED_ACCOUNTS_ROUTE => (
                acc(ix, 2)?,
                acc(ix, 3)?,
                acc(ix, 6)?,
                Some(acc(ix, 7)?),
                acc(ix, 8)?,
                acc(ix, 9)?,
            ),
            _ => return refuse("Jupiter: only route and shared_accounts_route"),
        };
        if fee_account != JUPITER {
            return refuse(format!("Jupiter: a platform fee account {fee_account}"));
        }
        if authority != self.wallet {
            return refuse("Jupiter: the transfer authority is not the wallet");
        }
        if disc == JUPITER_ROUTE {
            let extra = acc(ix, 4)?;
            if extra != JUPITER && extra != dst {
                return refuse("Jupiter: a second destination account");
            }
        }
        if !self.own_ata(&dst, &dst_mint) {
            return refuse("Jupiter: the destination is not the wallet's own account");
        }
        let src_quote = match src_mint {
            Some(m) if self.mandate.quote(&m).is_some() => {
                if !self.own_ata(&src, &m) {
                    return refuse(
                        "Jupiter: quote taken from an account the signer can't account for",
                    );
                }
                Some(m)
            }
            Some(_) => None,
            None => self.quote_account(&src),
        };
        let dst_quote = self.mandate.quote(&dst_mint).is_some();
        match src_quote {
            Some(m) => {
                self.out.add_quote(&m, in_amount);
                if !dst_quote {
                    self.buys += 1;
                }
            }
            // From an unlisted token into a listed asset: a sell.
            None if dst_quote => self.sells += 1,
            None => return refuse("Jupiter: a route from a non-quote token to a non-quote token"),
        }
        Ok(())
    }
}

/// A top-level Compute Budget instruction into `limit` and `price`: at most
/// one `SetComputeUnitLimit` and one `SetComputeUnitPrice`; anything else
/// (heap frames, loaded-data limits, the old `RequestUnits`) is refused.
fn compute_budget(
    ix: &Instruction,
    limit: &mut Option<u32>,
    price: &mut Option<u64>,
) -> Result<(), Refusal> {
    let d = &ix.data;
    if !ix.accounts.is_empty() {
        return refuse("compute budget: an instruction with accounts");
    }
    match d.first() {
        Some(2) if d.len() == 5 => {
            if limit.is_some() {
                return refuse("compute budget: SetComputeUnitLimit twice");
            }
            *limit = Some(u32::from_le_bytes(d[1..5].try_into().unwrap()));
        }
        Some(3) if d.len() == 9 => {
            if price.is_some() {
                return refuse("compute budget: SetComputeUnitPrice twice");
            }
            *price = Some(u64_at(d, 1)?);
        }
        _ => {
            return refuse("compute budget: only SetComputeUnitLimit and SetComputeUnitPrice");
        }
    }
    Ok(())
}

// ---------------------------------------------------------------------------
// The anchor key's policy (Phase 8, proof of foresight).
// ---------------------------------------------------------------------------

/// The SPL Memo program (v2): the only program an anchor calls besides the
/// compute budget.
pub const MEMO: Address = Address::from_str_const(mb_anchor::MEMO_PROGRAM);

/// The longest memo an anchor may carry, bytes.
pub const ANCHOR_MAX_MEMO_BYTES: usize = 200;

/// The lamports every signature pays.
pub const LAMPORTS_PER_SIGNATURE: u64 = 5_000;

/// The anchor key's rolling window: 24 hours, in milliseconds.
pub const ANCHOR_WINDOW_MS: u64 = 24 * 60 * 60 * 1000;

/// The anchor key's fixed limits, separate from the trading mandate.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
pub struct AnchorLimits {
    /// The highest compute-unit price an anchor may bid, micro-lamports
    /// (`MB_ANCHOR_MAX_CU_PRICE`, default 50,000).
    pub max_cu_price: u64,
    /// Anchor transactions signed in any 24 hours
    /// (`MB_ANCHOR_MAX_TX_PER_DAY`, default 300).
    pub max_tx_per_day: u64,
    /// Fees those transactions may cost together in any 24 hours, lamports
    /// (`MB_ANCHOR_MAX_LAMPORTS_PER_DAY`, default 3,000,000).
    pub max_lamports_per_day: u64,
}

impl Default for AnchorLimits {
    fn default() -> Self {
        Self {
            max_cu_price: 50_000,
            max_tx_per_day: 300,
            max_lamports_per_day: 3_000_000,
        }
    }
}

impl AnchorLimits {
    /// The defaults, each replaced by its environment variable when set.
    pub fn from_env() -> anyhow::Result<Self> {
        fn var(name: &str, default: u64) -> anyhow::Result<u64> {
            match std::env::var(name) {
                Ok(s) if !s.trim().is_empty() => s
                    .trim()
                    .replace('_', "")
                    .parse()
                    .map_err(|_| anyhow::anyhow!("{name} must be a whole number")),
                _ => Ok(default),
            }
        }
        let d = Self::default();
        Ok(Self {
            max_cu_price: var("MB_ANCHOR_MAX_CU_PRICE", d.max_cu_price)?,
            max_tx_per_day: var("MB_ANCHOR_MAX_TX_PER_DAY", d.max_tx_per_day)?,
            max_lamports_per_day: var("MB_ANCHOR_MAX_LAMPORTS_PER_DAY", d.max_lamports_per_day)?,
        })
    }
}

/// What the anchor key may still sign in the rolling 24 hours.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize)]
pub struct AnchorLeft {
    /// Transactions.
    pub tx: u64,
    /// Fee lamports.
    pub lamports: u64,
}

/// A checked anchor transaction.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct AnchorAssessment {
    /// Its fee at most: 5,000 per signature plus the priority fee.
    pub fee: u64,
    /// The memo it carries.
    pub memo: String,
    pub programs: Vec<String>,
}

/// Checks `tx` against the anchor policy for the anchor key `anchor`, with
/// `left` what the daily caps still allow. An anchor:
/// - is paid by the anchor key, which is its only signer;
/// - names no address lookup tables;
/// - calls only the Memo program (exactly once) and the compute budget (at
///   most one limit and one price, the price at most
///   `limits.max_cu_price`);
/// - carries a memo that is valid UTF-8, an `mb-anchor/1 <root> <batch>
///   <count>` line, at most [`ANCHOR_MAX_MEMO_BYTES`] long, and lists no
///   account but the anchor key;
/// - fits what is left of the daily caps: its fee is
///   `5000 × signatures + ceil(limit × price / 1e6)`, with the limit taken
///   as [`MAX_COMPUTE_UNIT_LIMIT`] when none is set.
pub fn check_anchor(
    limits: &AnchorLimits,
    anchor: &Address,
    tx: &VersionedTransaction,
    left: &AnchorLeft,
) -> Result<AnchorAssessment, Refusal> {
    let keys = tx.message.static_account_keys();
    if keys.first() != Some(anchor) {
        return refuse("the fee payer is not the anchor key");
    }
    let signatures = tx.message.header().num_required_signatures;
    if signatures != 1 {
        return refuse("the transaction needs signatures besides the anchor key's");
    }
    let ixs = instructions(tx)?;
    let (mut cu_limit, mut cu_price) = (None, None);
    let mut memo: Option<String> = None;
    let mut programs: Vec<String> = Vec::new();
    for ix in &ixs {
        if !programs.contains(&ix.program_id.to_string()) {
            programs.push(ix.program_id.to_string());
        }
        if ix.program_id == COMPUTE_BUDGET {
            compute_budget(ix, &mut cu_limit, &mut cu_price)?;
            continue;
        }
        if ix.program_id != MEMO {
            return refuse(format!(
                "program {}: an anchor may call only the Memo program and the compute budget",
                ix.program_id
            ));
        }
        if memo.is_some() {
            return refuse("an anchor carries exactly one memo");
        }
        if ix.accounts.iter().any(|a| a.pubkey != *anchor) {
            return refuse("the memo lists an account other than the anchor key");
        }
        if ix.data.len() > ANCHOR_MAX_MEMO_BYTES {
            return refuse(format!(
                "a memo of {} bytes, over the anchor's {ANCHOR_MAX_MEMO_BYTES}",
                ix.data.len()
            ));
        }
        let Ok(text) = std::str::from_utf8(&ix.data) else {
            return refuse("the memo is not UTF-8 text");
        };
        if !text.starts_with(&format!("{} ", mb_anchor::DOMAIN))
            || mb_anchor::parse_memo(text).is_none()
        {
            return refuse(format!(
                "the memo is not an {} anchor (root, batch, count)",
                mb_anchor::DOMAIN
            ));
        }
        memo = Some(text.to_string());
    }
    let Some(memo) = memo else {
        return refuse("an anchor carries exactly one memo");
    };
    let price = cu_price.unwrap_or(0);
    if price > limits.max_cu_price {
        return refuse(format!(
            "a compute-unit price of {price} micro-lamports, over the anchor's {}",
            limits.max_cu_price
        ));
    }
    let fee = LAMPORTS_PER_SIGNATURE
        .saturating_mul(signatures as u64)
        .saturating_add(priority_fee(
            cu_limit.unwrap_or(MAX_COMPUTE_UNIT_LIMIT),
            price,
        ));
    if left.tx == 0 {
        return refuse(format!(
            "anchor cap reached: {} transactions in 24 hours",
            limits.max_tx_per_day
        ));
    }
    if fee > left.lamports {
        return refuse(format!(
            "anchor cap reached: a fee of up to {fee} lamports, {} left of {} in 24 hours",
            left.lamports, limits.max_lamports_per_day
        ));
    }
    Ok(AnchorAssessment {
        fee,
        memo,
        programs,
    })
}

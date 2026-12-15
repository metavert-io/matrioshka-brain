//! The PumpSwap twin: LiteSVM with the real PumpSwap and Pump Fees
//! programs and the fixture accounts, a funded trader, and swaps whose
//! effects are read back from token balances.

use anyhow::{Context, Result, anyhow, bail, ensure};
use litesvm::LiteSVM;
use mb_contracts::exec::FeeBps;
use mb_engine::amm::Swap;
use mb_perceive::solana::pumpswap::{FeeConfig, decode_fee_config};
use solana_account::Account;
use solana_address::Address;
use solana_clock::Clock;
use solana_instruction::{AccountMeta, Instruction};
use solana_keypair::Keypair;
use solana_signer::Signer;
use solana_transaction::Transaction;

use crate::fixtures::{self, AccountsFile};
use crate::pumpswap::ix::{self, SwapAccounts};
use crate::pumpswap::{self, GlobalConfig, PoolState, SwapEvent, pool_offsets};

pub struct Twin {
    pub svm: LiteSVM,
    pub file: AccountsFile,
    pub user: Keypair,
    pub global: GlobalConfig,
}

/// A swap the program refused, with its logs.
#[derive(Debug)]
pub struct Refused {
    pub err: String,
    pub logs: Vec<String>,
}

impl std::fmt::Display for Refused {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        writeln!(f, "{}", self.err)?;
        for l in &self.logs {
            writeln!(f, "  {l}")?;
        }
        Ok(())
    }
}

/// What one swap did, from balances before and after, and the program's
/// own event.
#[derive(Clone, Debug)]
pub struct Observed {
    pub buy: bool,
    pub user_base_delta: i128,
    pub user_quote_delta: i128,
    pub base_vault_delta: i128,
    pub quote_vault_delta: i128,
    pub base_vault_after: u64,
    pub quote_vault_after: u64,
    /// Received by the protocol fee recipient's quote account.
    pub protocol_paid: u64,
    /// Received by the buyback recipient's quote account.
    pub buyback_paid: u64,
    /// Received by the coin creator's vault.
    pub creator_paid: u64,
    pub event: SwapEvent,
    pub compute_units: u64,
}

impl Observed {
    /// The program's result in the engine's terms. Fees are the event's
    /// LP, protocol and creator fees; `balances_agree` checks them against
    /// the balances.
    pub fn as_swap(&self) -> Swap {
        let e = &self.event;
        let fees = e.lp_fee + e.protocol_fee + e.coin_creator_fee;
        let (amount_in, amount_out) = if self.buy {
            (-self.user_quote_delta, self.user_base_delta)
        } else {
            (-self.user_base_delta, self.user_quote_delta)
        };
        Swap {
            amount_in: amount_in as u64,
            amount_out: amount_out as u64,
            fees_quote: fees,
            base_after: self.base_vault_after,
            quote_after: self.quote_vault_after,
        }
    }

    /// The balances account for every unit: what the trader paid is what
    /// the pool and the fee recipients received, and the fees paid out
    /// equal the event's.
    pub fn balances_agree(&self) -> Result<()> {
        let e = &self.event;
        let paid_out = (self.protocol_paid + self.buyback_paid + self.creator_paid) as i128;
        ensure!(
            self.protocol_paid + self.buyback_paid == e.protocol_fee,
            "protocol fee: paid {} + buyback {} vs event {}",
            self.protocol_paid,
            self.buyback_paid,
            e.protocol_fee
        );
        ensure!(e.buyback_fee == self.buyback_paid, "buyback fee");
        ensure!(e.coin_creator_fee == self.creator_paid, "creator fee");
        ensure!(
            self.base_vault_delta == -self.user_base_delta,
            "base moved between trader and pool only"
        );
        // Quote: the trader's change is the pool's plus what went to fees.
        ensure!(
            -self.user_quote_delta == self.quote_vault_delta + paid_out,
            "quote: trader {} pool {} fees out {paid_out}",
            self.user_quote_delta,
            self.quote_vault_delta
        );
        // The vault moves by the curve amount with the LP fee kept in it:
        // `quote_amount_in_with_lp_fee` on a buy, the curve's output less
        // the LP fee on a sell.
        if self.buy {
            ensure!(
                self.quote_vault_delta == e.quote_with_lp as i128,
                "vault in {} vs event {}",
                self.quote_vault_delta,
                e.quote_with_lp
            );
        } else {
            ensure!(
                -self.quote_vault_delta == e.quote_with_lp as i128
                    && e.quote_with_lp + e.lp_fee == e.quote_amount,
                "vault out {} vs event {} + LP {} = {}",
                -self.quote_vault_delta,
                e.quote_with_lp,
                e.lp_fee,
                e.quote_amount
            );
        }
        Ok(())
    }
}

/// The engine's inputs for a pool: its reserves as the engine's feed sees
/// them and the fee rates the brain would calibrate.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct EngineView {
    pub base_reserve: u64,
    pub quote_vault: u64,
    pub virtual_quote: i64,
    pub fees: FeeBps,
}

impl Twin {
    pub fn load() -> Result<Self> {
        let dir = fixtures::dir();
        let file = AccountsFile::load(&dir)?;
        let mut svm = LiteSVM::new();
        for p in [ix::PROGRAM_ID, ix::FEE_PROGRAM_ID] {
            let bytes = file.program_bytes(&dir, &p.to_string())?;
            svm.add_program(p, &bytes)
                .map_err(|e| anyhow!("loading {p}: {e:?}"))?;
        }
        for a in &file.accounts {
            svm.set_account(a.address()?, a.to_account()?)
                .map_err(|e| anyhow!("{}: {e:?}", a.address))?;
        }
        svm.warp_to_slot(file.slot);
        let mut clock: Clock = svm.get_sysvar();
        clock.unix_timestamp = file.fetched_unix;
        svm.set_sysvar(&clock);
        let user = Keypair::new_from_array([7; 32]);
        svm.airdrop(&user.pubkey(), 100_000_000_000_000)
            .map_err(|e| anyhow!("airdrop: {e:?}"))?;
        let global = GlobalConfig::decode(&svm.get_account(&ix::global_config()).unwrap().data)
            .context("global config")?;
        Ok(Self {
            svm,
            file,
            user,
            global,
        })
    }

    pub fn pool_address(&self, i: usize) -> Address {
        self.file.pools[i].parse().unwrap()
    }

    pub fn pool(&self, pool: &Address) -> PoolState {
        PoolState::decode(&self.svm.get_account(pool).expect("pool").data).expect("pool layout")
    }

    pub fn token_amount(&self, a: &Address) -> u64 {
        self.svm
            .get_account(a)
            .and_then(|x| pumpswap::token_amount(&x.data))
            .unwrap_or(0)
    }

    fn edit(&mut self, a: &Address, f: impl FnOnce(&mut Account)) {
        let mut acc = self.svm.get_account(a).expect("account");
        f(&mut acc);
        self.svm.set_account(*a, acc).unwrap();
    }

    /// Sets a token account's balance (a pool vault, to set reserves).
    /// For wrapped SOL the lamports move with it.
    pub fn set_token_amount(&mut self, a: &Address, amount: u64) {
        let old = self.token_amount(a);
        self.edit(a, |acc| {
            acc.data[64..72].copy_from_slice(&amount.to_le_bytes());
            // Native accounts (`is_native`, a COption<u64> at 109) hold
            // their balance as lamports too.
            if acc.data.get(109) == Some(&1) {
                acc.lamports = acc.lamports - old + amount;
            }
        });
    }

    pub fn set_virtual_quote(&mut self, pool: &Address, v: i128) {
        self.edit(pool, |acc| {
            let o = pool_offsets::VIRTUAL_QUOTE_RESERVES;
            acc.data[o..o + 16].copy_from_slice(&v.to_le_bytes());
        });
    }

    /// Sets the fee buckets v2 trades leave in the vault (keeping the
    /// effective reserves, as the program does, by moving the virtual
    /// reserves the other way).
    pub fn set_fee_buckets(&mut self, pool: &Address, protocol: u64, creator: u64) {
        let p = self.pool(pool);
        let boost = p.virtual_quote_reserves + (p.protocol_fees + p.creator_fees) as i128;
        self.edit(pool, |acc| {
            acc.data[pool_offsets::PROTOCOL_FEES..pool_offsets::PROTOCOL_FEES + 8]
                .copy_from_slice(&protocol.to_le_bytes());
            acc.data[pool_offsets::CREATOR_FEES..pool_offsets::CREATOR_FEES + 8]
                .copy_from_slice(&creator.to_le_bytes());
        });
        self.set_virtual_quote(pool, boost - (protocol + creator) as i128);
    }

    pub fn set_coin_creator(&mut self, pool: &Address, c: Address) {
        self.edit(pool, |acc| {
            let o = pool_offsets::COIN_CREATOR;
            acc.data[o..o + 32].copy_from_slice(c.as_ref());
        });
    }

    /// A copy of `pool` created by `creator` instead of the Pump pool
    /// authority: a non-canonical pool, which pays the flat fees. The pool
    /// signs for its vaults with its own seeds, so the copy lives at its own
    /// PDA with its own vaults (copies of the original's balances).
    pub fn non_canonical_copy(&mut self, pool: &Address, creator: Address) -> Address {
        let p = self.pool(pool);
        let index: u16 = 0;
        let (addr, bump) = Address::find_program_address(
            &[
                b"pool",
                &index.to_le_bytes(),
                creator.as_ref(),
                p.base_mint.as_ref(),
                p.quote_mint.as_ref(),
            ],
            &ix::PROGRAM_ID,
        );
        let mut vaults = [Address::default(); 2];
        for (i, (vault, mint)) in [
            (p.pool_base_token_account, p.base_mint),
            (p.pool_quote_token_account, p.quote_mint),
        ]
        .into_iter()
        .enumerate()
        {
            let mut acc = self.svm.get_account(&vault).expect("vault");
            acc.data[32..64].copy_from_slice(addr.as_ref()); // token owner
            vaults[i] = ix::ata(&addr, &acc.owner, &mint);
            self.svm.set_account(vaults[i], acc).unwrap();
        }
        let mut acc = self.svm.get_account(pool).expect("pool");
        acc.data[8] = bump;
        acc.data[9..11].copy_from_slice(&index.to_le_bytes());
        let o = pool_offsets::CREATOR;
        acc.data[o..o + 32].copy_from_slice(creator.as_ref());
        acc.data[139..171].copy_from_slice(vaults[0].as_ref());
        acc.data[171..203].copy_from_slice(vaults[1].as_ref());
        self.svm.set_account(addr, acc).unwrap();
        addr
    }

    /// Replaces the fee config's flat fees and every tier's fees (keeping
    /// the thresholds), to run the program at other rates.
    pub fn set_fee_rates(&mut self, flat: [u64; 3], tiers: [u64; 3]) {
        self.edit(&ix::fee_config(), |acc| {
            let d = &mut acc.data;
            let put = |d: &mut Vec<u8>, o: usize, f: [u64; 3]| {
                for (i, v) in f.iter().enumerate() {
                    d[o + 8 * i..o + 8 * i + 8].copy_from_slice(&v.to_le_bytes());
                }
            };
            put(d, 41, flat);
            let n = u32::from_le_bytes(d[65..69].try_into().unwrap()) as usize;
            for i in 0..n {
                put(d, 69 + 40 * i + 16, tiers);
            }
        });
    }

    pub fn fee_config(&self) -> FeeConfig {
        decode_fee_config(&self.svm.get_account(&ix::fee_config()).unwrap().data)
            .expect("fee config")
    }

    fn token_program_of(&self, mint: &Address) -> Address {
        self.svm.get_account(mint).expect("mint").owner
    }

    pub fn accounts(&self, pool: &Address) -> SwapAccounts {
        let p = self.pool(pool);
        SwapAccounts::for_pool(
            *pool,
            &p,
            self.user.pubkey(),
            self.token_program_of(&p.base_mint),
            self.token_program_of(&p.quote_mint),
            self.global.protocol_fee_recipients[0],
            self.global.buyback_fee_recipients[0],
        )
    }

    /// The engine's view of the pool now: reserves, and fee rates as the
    /// brain derives them (the fee config's tier for the market cap, the
    /// flat fees off canonical pools, no creator fee without a creator).
    pub fn engine_view(&self, pool: &Address) -> EngineView {
        let p = self.pool(pool);
        let base = self.token_amount(&p.pool_base_token_account);
        let quote = self.token_amount(&p.pool_quote_token_account);
        let supply =
            pumpswap::mint_supply(&self.svm.get_account(&p.base_mint).unwrap().data).expect("mint");
        let q_eff = quote as i128 + p.virtual_quote_reserves;
        let cfg = self.fee_config();
        let f = if p.is_canonical() {
            cfg.tier(mb_perceive::solana::pumpswap::market_cap(
                base, q_eff, supply,
            ))
            .expect("tiers")
        } else {
            cfg.flat
        };
        let mut creator = f.creator_bps;
        if self.global.creator_fee_configurable && p.creator_fee_bps != 0 {
            creator = p.creator_fee_bps;
        }
        if p.coin_creator == Address::default() {
            creator = 0;
        }
        EngineView {
            base_reserve: base,
            quote_vault: quote,
            virtual_quote: p.virtual_quote_reserves as i64,
            fees: FeeBps {
                lp: f.lp_bps as u16,
                protocol: f.protocol_bps as u16,
                creator: creator as u16,
            },
        }
    }

    fn send(
        &mut self,
        ixs: &[Instruction],
    ) -> Result<litesvm::types::TransactionMetadata, Refused> {
        self.svm.expire_blockhash();
        let tx = Transaction::new_signed_with_payer(
            ixs,
            Some(&self.user.pubkey()),
            &[&self.user],
            self.svm.latest_blockhash(),
        );
        self.svm.send_transaction(tx).map_err(|f| Refused {
            err: format!("{:?}", f.err),
            logs: f.meta.logs,
        })
    }

    /// Gives the trader token accounts for the pool's mints, `quote` of
    /// wrapped SOL and `base` of the base token.
    pub fn fund(&mut self, pool: &Address, base: u64, quote: u64) -> Result<()> {
        let a = self.accounts(pool);
        let u = self.user.pubkey();
        ensure!(a.quote_mint == ix::NATIVE_MINT, "only SOL-quoted pools");
        let mut data = 2u32.to_le_bytes().to_vec(); // system Transfer
        data.extend(quote.to_le_bytes());
        let ixs = [
            ix::create_ata_idempotent(&u, &u, &a.base_mint, &a.base_token_program),
            ix::create_ata_idempotent(&u, &u, &a.quote_mint, &a.quote_token_program),
            Instruction {
                program_id: ix::SYSTEM_PROGRAM_ID,
                accounts: vec![
                    AccountMeta::new(u, true),
                    AccountMeta::new(a.user_quote_token_account, false),
                ],
                data,
            },
            Instruction {
                program_id: a.quote_token_program,
                accounts: vec![AccountMeta::new(a.user_quote_token_account, false)],
                data: vec![17], // SyncNative
            },
        ];
        self.send(&ixs).map_err(|r| anyhow!("funding: {r}"))?;
        self.set_token_amount(&a.user_base_token_account, base);
        Ok(())
    }

    /// Runs one swap instruction and reads what it did.
    pub fn run(&mut self, a: &SwapAccounts, swap: Instruction) -> Result<Observed, Refused> {
        let watch = [
            a.user_base_token_account,
            a.user_quote_token_account,
            a.pool_base_token_account,
            a.pool_quote_token_account,
            a.protocol_fee_recipient_token_account(),
            a.buyback_fee_recipient_token_account(),
            a.coin_creator_vault_ata(),
        ];
        let before: Vec<u64> = watch.iter().map(|k| self.token_amount(k)).collect();
        let meta = self.send(&[swap])?;
        let after: Vec<u64> = watch.iter().map(|k| self.token_amount(k)).collect();
        let d = |i: usize| after[i] as i128 - before[i] as i128;
        let event = meta
            .inner_instructions
            .iter()
            .flatten()
            .find_map(|i| SwapEvent::decode(&i.instruction.data))
            .ok_or_else(|| Refused {
                err: "no swap event".into(),
                logs: meta.logs.clone(),
            })?;
        Ok(Observed {
            buy: event.buy,
            user_base_delta: d(0),
            user_quote_delta: d(1),
            base_vault_delta: d(2),
            quote_vault_delta: d(3),
            base_vault_after: after[2],
            quote_vault_after: after[3],
            protocol_paid: d(4) as u64,
            buyback_paid: d(5) as u64,
            creator_paid: d(6) as u64,
            event,
            compute_units: meta.compute_units_consumed,
        })
    }

    /// Whether a trade charges a creator fee (a non-zero rate on a non-zero
    /// quote amount), which decides the remaining accounts (see `ix`).
    /// `quote` is the amount the fee is charged on.
    fn charges_creator_fee(&self, pool: &Address, quote: u128) -> bool {
        self.engine_view(pool).fees.creator > 0 && quote > 0
    }

    pub fn buy_exact_quote_in(&mut self, pool: &Address, spend: u64) -> Result<Observed, Refused> {
        let a = self.accounts(pool);
        let v = self.engine_view(pool);
        let net = spend as u128 * 10_000 / (10_000 + v.fees.total() as u128);
        let c = self.charges_creator_fee(pool, net);
        self.run(&a, ix::buy_exact_quote_in(&a, spend, 1, false, c))
    }

    pub fn buy(&mut self, pool: &Address, base_out: u64, max_in: u64) -> Result<Observed, Refused> {
        let a = self.accounts(pool);
        let c = self.charges_creator_fee(pool, base_out as u128);
        self.run(&a, ix::buy(&a, base_out, max_in, false, c))
    }

    pub fn sell(&mut self, pool: &Address, base_in: u64) -> Result<Observed, Refused> {
        let a = self.accounts(pool);
        let v = self.engine_view(pool);
        let q_eff = (v.quote_vault as i128 + v.virtual_quote as i128).max(0) as u128;
        let gross = q_eff * base_in as u128 / (v.base_reserve as u128 + base_in as u128);
        let c = self.charges_creator_fee(pool, gross);
        self.run(&a, ix::sell(&a, base_in, 0, c))
    }
}

/// Checks that the program and the engine agree on a swap: the balances
/// account for every unit, the program charged the rates the engine was
/// given, and the engine's `Swap` equals the program's to the raw unit.
pub fn agree(view: &EngineView, ours: Option<Swap>, program: &Observed) -> Result<()> {
    program.balances_agree()?;
    let e = &program.event;
    // The event reports the schedule's creator rate even when the pool has
    // no coin creator to pay; it is charged only when there is one.
    let creator_bps = if e.coin_creator == Address::default() {
        0
    } else {
        e.coin_creator_fee_bps
    };
    let charged = (e.lp_fee_bps, e.protocol_fee_bps, creator_bps);
    let given = (
        view.fees.lp as u64,
        view.fees.protocol as u64,
        view.fees.creator as u64,
    );
    if charged != given {
        bail!("rates: program charged {charged:?}, engine given {given:?}");
    }
    let Some(ours) = ours else {
        bail!(
            "the engine refused a swap the program filled: {:?}",
            program.as_swap()
        );
    };
    crate::check::compare(&ours, &program.as_swap())?;
    Ok(())
}

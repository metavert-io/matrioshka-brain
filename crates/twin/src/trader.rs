//! Traders on the twin: a keypair, funded with airdropped SOL, that builds
//! PumpSwap swaps with `pumpswap::ix` and sends them through any RPC (the
//! proxy, to meet its faults). The [`Mirror`] runs the same swap in LiteSVM
//! on a copy of the chain's current accounts, which is what the twin's
//! results are checked against.

use std::time::Duration;

use anyhow::{Context, Result, anyhow, ensure};
use mb_venue_check::harness::{EngineView, Observed, Refused, Twin};
use mb_venue_check::pumpswap::ix::{self, SwapAccounts};
use mb_venue_check::pumpswap::{GlobalConfig, PoolState};
use solana_address::Address;
use solana_hash::Hash;
use solana_instruction::{AccountMeta, Instruction};
use solana_keypair::Keypair;
use solana_signer::Signer;
use solana_transaction::Transaction;

use crate::rpc::{Landing, Rpc};

/// A pool as read from the chain, with what a swap in it needs.
#[derive(Clone, Debug)]
pub struct PoolCtx {
    pub pool: Address,
    pub state: PoolState,
    pub global: GlobalConfig,
    pub base_token_program: Address,
    pub quote_token_program: Address,
}

impl PoolCtx {
    pub async fn load(rpc: &Rpc, pool: Address) -> Result<Self> {
        let p = rpc.account(&pool).await?.context("pool account")?;
        let state = PoolState::decode(&p.data).context("pool layout")?;
        let g = rpc
            .account(&ix::global_config())
            .await?
            .context("global config")?;
        let global = GlobalConfig::decode(&g.data).context("global config layout")?;
        let mints = rpc.accounts(&[state.base_mint, state.quote_mint]).await?;
        let owner =
            |i: usize| -> Result<Address> { Ok(mints[i].as_ref().context("mint account")?.owner) };
        Ok(Self {
            pool,
            base_token_program: owner(0)?,
            quote_token_program: owner(1)?,
            state,
            global,
        })
    }

    pub fn accounts(&self, user: Address) -> SwapAccounts {
        SwapAccounts::for_pool(
            self.pool,
            &self.state,
            user,
            self.base_token_program,
            self.quote_token_program,
            self.global.protocol_fee_recipients[0],
            self.global.buyback_fee_recipients[0],
        )
    }

    /// The accounts whose state decides a swap's result: copied into the
    /// [`Mirror`].
    pub fn state_accounts(&self) -> Vec<Address> {
        vec![
            self.pool,
            self.state.pool_base_token_account,
            self.state.pool_quote_token_account,
            self.state.base_mint,
            self.state.quote_mint,
            ix::global_config(),
            ix::fee_config(),
        ]
    }
}

/// The token deltas of one trader across a swap.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Balances {
    pub base: u64,
    pub quote: u64,
}

pub struct Trader {
    pub key: Keypair,
    /// Where swaps are sent (the proxy, or the chain itself).
    pub rpc: Rpc,
    /// The chain itself, for setup and checks.
    pub chain: Rpc,
}

impl Trader {
    /// A trader whose key is derived from `label`: the same every run,
    /// and not one anybody uses on mainnet (whose state a fork would
    /// pull in), unlike a key such as `[1; 32]`.
    pub fn new(label: &str, rpc: Rpc, chain: Rpc) -> Self {
        Self {
            key: Keypair::new_from_array(blake3::derive_key(
                "mb-twin trader key 1",
                label.as_bytes(),
            )),
            rpc,
            chain,
        }
    }

    pub fn pubkey(&self) -> Address {
        self.key.pubkey()
    }

    pub fn accounts(&self, ctx: &PoolCtx) -> SwapAccounts {
        ctx.accounts(self.pubkey())
    }

    /// Airdrops SOL, creates the trader's token accounts for the pool's
    /// mints and wraps `wsol` lamports, all on the chain directly.
    pub async fn fund(&self, ctx: &PoolCtx, wsol: u64) -> Result<()> {
        ensure!(
            ctx.state.quote_mint == ix::NATIVE_MINT,
            "only SOL-quoted pools"
        );
        let u = self.pubkey();
        self.chain.airdrop(&u, wsol + 10_000_000_000).await?;
        let a = self.accounts(ctx);
        let mut data = 2u32.to_le_bytes().to_vec(); // system Transfer
        data.extend(wsol.to_le_bytes());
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
        let (bh, _) = self.chain.latest_blockhash().await?;
        let tx = self.sign(&ixs, bh);
        let sig = self.chain.send(&tx).await?;
        match self.chain.confirm(&sig, Duration::from_secs(30)).await? {
            Landing::Landed { err: None, .. } => Ok(()),
            other => Err(anyhow!(
                "funding: {other:?}\n{}",
                self.chain.logs(&sig).await.unwrap_or_default().join("\n")
            )),
        }
    }

    pub fn sign(&self, ixs: &[Instruction], blockhash: Hash) -> Transaction {
        Transaction::new_signed_with_payer(ixs, Some(&self.pubkey()), &[&self.key], blockhash)
    }

    /// `buy_exact_quote_in` for `spend` (fees included), refusing less than
    /// `min_base_out`. `view` decides the remaining accounts (whether the
    /// trade charges a creator fee).
    pub fn buy_tx(
        &self,
        ctx: &PoolCtx,
        view: &EngineView,
        spend: u64,
        min_base_out: u64,
        blockhash: Hash,
    ) -> Transaction {
        let a = self.accounts(ctx);
        let net = spend as u128 * 10_000 / (10_000 + view.fees.total() as u128);
        let c = view.fees.creator > 0 && net > 0;
        self.sign(
            &[ix::buy_exact_quote_in(&a, spend, min_base_out, false, c)],
            blockhash,
        )
    }

    /// `sell` of `base_in`, refusing less than `min_quote_out`.
    pub fn sell_tx(
        &self,
        ctx: &PoolCtx,
        view: &EngineView,
        base_in: u64,
        min_quote_out: u64,
        blockhash: Hash,
    ) -> Transaction {
        let a = self.accounts(ctx);
        let q_eff = (view.quote_vault as i128 + view.virtual_quote as i128).max(0) as u128;
        let gross = q_eff * base_in as u128 / (view.base_reserve as u128 + base_in as u128);
        let c = view.fees.creator > 0 && gross > 0;
        self.sign(&[ix::sell(&a, base_in, min_quote_out, c)], blockhash)
    }

    /// The trader's base and wrapped-SOL balances in the pool's mints.
    pub async fn balances(&self, ctx: &PoolCtx) -> Result<Balances> {
        let a = self.accounts(ctx);
        Ok(Balances {
            base: self.chain.token_amount(&a.user_base_token_account).await?,
            quote: self.chain.token_amount(&a.user_quote_token_account).await?,
        })
    }
}

/// LiteSVM with the real programs (from the venue-check fixtures) and the
/// chain's current state for a pool: the reference every twin result is
/// checked against.
pub struct Mirror {
    pub svm: Twin,
}

impl Mirror {
    pub fn new() -> Result<Self> {
        Ok(Self { svm: Twin::load()? })
    }

    /// Copies the pool's state accounts from the chain and funds the
    /// mirror's own trader in it.
    pub async fn sync(&mut self, chain: &Rpc, ctx: &PoolCtx) -> Result<()> {
        let keys = ctx.state_accounts();
        let accs = chain.accounts(&keys).await?;
        for (k, a) in keys.iter().zip(accs) {
            let a = a.with_context(|| format!("{k} missing on the chain"))?;
            self.svm
                .svm
                .set_account(*k, a)
                .map_err(|e| anyhow!("{k}: {e:?}"))?;
        }
        if self
            .svm
            .svm
            .get_account(&self.svm.accounts(&ctx.pool).user_quote_token_account)
            .is_none()
        {
            self.svm.fund(&ctx.pool, 0, 20_000_000_000_000)?;
        }
        Ok(())
    }

    /// Loads the chain's own PumpSwap and Pump Fees binaries (a fork may
    /// run newer ones than the fixtures). Returns, per program, whether
    /// the chain's binary differs from the fixture's.
    pub async fn use_chain_programs(&mut self, chain: &Rpc) -> Result<Vec<(Address, bool)>> {
        let mut out = Vec::new();
        for p in [ix::PROGRAM_ID, ix::FEE_PROGRAM_ID] {
            let pd = crate::validator::programdata_address(&p);
            let acc = chain.account(&pd).await?.context("program data")?;
            let body = acc.data.get(45..).context("program data header")?;
            let elf = &body[..mb_venue_check::fixtures::elf_len(body).context("not an ELF")?];
            let fixture = self
                .svm
                .file
                .programs
                .iter()
                .find(|f| f.program == p.to_string())
                .map(|f| f.blake3.clone());
            let differs = fixture != Some(mb_venue_check::fixtures::blake3_hex(elf));
            self.svm
                .svm
                .add_program(p, elf)
                .map_err(|e| anyhow!("loading {p}: {e:?}"))?;
            out.push((p, differs));
        }
        Ok(out)
    }

    pub fn view(&self, pool: &Address) -> EngineView {
        self.svm.engine_view(pool)
    }

    /// What `buy_exact_quote_in(spend)` does on the mirrored state. The
    /// mirror's state moves with it, as the chain's would.
    pub fn buy(&mut self, pool: &Address, spend: u64) -> Result<Observed, Refused> {
        self.svm.buy_exact_quote_in(pool, spend)
    }

    pub fn sell(&mut self, pool: &Address, base_in: u64) -> Result<Observed, Refused> {
        let a = self.svm.accounts(pool);
        let have = self.svm.token_amount(&a.user_base_token_account);
        self.svm
            .set_token_amount(&a.user_base_token_account, have.max(base_in));
        self.svm.sell(pool, base_in)
    }
}

//! A Swig mandate in LiteSVM, for tests (`mb-swig`'s, `mb-signer`'s): the real Swig
//! program (fetched from mainnet, see `crates/swig/fixtures/swig/README.md`) beside the
//! real PumpSwap program and the pools `mb-venue-check` copied from mainnet.
//!
//! [`setup_with`] creates a Swig wallet with the owner as root, grants the
//! session key a role with the mandate's limits, funds the wallet (1 SOL)
//! and its wSOL account (2 SOL), and opens its account for the first
//! fixture pool's base token.

use anyhow::{Result, anyhow};
use litesvm::types::TransactionMetadata;
use mb_venue_check::harness::Twin;
use mb_venue_check::pumpswap::ix::{self as pix, SwapAccounts};
use serde_json::Value;
use solana_address::Address;
use solana_instruction::{AccountMeta, Instruction};
use solana_keypair::Keypair;
use solana_signer::Signer;
use solana_transaction::Transaction;
use solana_transaction::versioned::VersionedTransaction;

use mb_swig::PROGRAM_ID;
use mb_swig::ix::{self, ROOT_ROLE, SwigWallet};
use mb_swig::mandate::{Mandate, SOL};
use mb_swig::programs::{self, SYSTEM, TOKEN, WSOL_MINT};
use mb_swig::state::ConfigView;

/// The fixture binary, checked against its recorded hash.
pub fn swig_program() -> Vec<u8> {
    let dir = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../swig/fixtures/swig");
    let rec: Value =
        serde_json::from_str(&std::fs::read_to_string(dir.join("program.json")).unwrap()).unwrap();
    let bytes = std::fs::read(dir.join(rec["file"].as_str().unwrap())).unwrap();
    assert_eq!(
        blake3::hash(&bytes).to_hex().to_string(),
        rec["blake3"].as_str().unwrap(),
        "swig.so does not match its recorded hash"
    );
    bytes
}

pub struct Env {
    pub t: Twin,
    pub owner: Keypair,
    pub session: Keypair,
    pub swig: SwigWallet,
    pub role: u32,
    pub mandate: Mandate,
    pub pool: Address,
    /// The pool's swap accounts with the Swig wallet as the user.
    pub a: SwapAccounts,
}

pub fn compute(units: u32) -> Instruction {
    let mut data = vec![2];
    data.extend(units.to_le_bytes());
    Instruction {
        program_id: programs::COMPUTE_BUDGET,
        accounts: vec![],
        data,
    }
}

pub fn transfer(from: &Address, to: &Address, lamports: u64) -> Instruction {
    let mut data = 2u32.to_le_bytes().to_vec();
    data.extend(lamports.to_le_bytes());
    Instruction {
        program_id: SYSTEM,
        accounts: vec![AccountMeta::new(*from, true), AccountMeta::new(*to, false)],
        data,
    }
}

impl Env {
    /// Sends `ixs` after a compute-unit limit, paid by `payer`.
    pub fn send(
        &mut self,
        ixs: &[Instruction],
        payer: &Keypair,
        others: &[&Keypair],
    ) -> Result<TransactionMetadata> {
        let tx = self.unsigned(ixs, &payer.pubkey());
        let mut signers = vec![payer];
        signers.extend(others);
        let tx = Transaction::new(&signers, tx.message, self.t.svm.latest_blockhash());
        self.send_tx(tx.into())
    }

    /// An unsigned transaction with a fresh blockhash and a compute-unit
    /// limit first.
    pub fn unsigned(&mut self, ixs: &[Instruction], payer: &Address) -> Transaction {
        self.t.svm.expire_blockhash();
        let mut all = vec![compute(1_400_000)];
        all.extend_from_slice(ixs);
        let mut tx = Transaction::new_with_payer(&all, Some(payer));
        tx.message.recent_blockhash = self.t.svm.latest_blockhash();
        tx
    }

    pub fn send_tx(&mut self, tx: VersionedTransaction) -> Result<TransactionMetadata> {
        self.t
            .svm
            .send_transaction(tx)
            .map_err(|f| anyhow!("{:?}\n{}", f.err, f.meta.logs.join("\n")))
    }

    /// Sends `inner` through the brain's role, signed by the session key.
    pub fn trade(&mut self, inner: Vec<Instruction>) -> Result<TransactionMetadata> {
        let session = self.session.insecure_clone();
        let w = ix::wrap(&self.swig, self.role, &session.pubkey(), inner);
        self.send(&w, &session, &[])
    }

    pub fn owner_does(&mut self, ixs: &[Instruction]) -> Result<TransactionMetadata> {
        let owner = self.owner.insecure_clone();
        self.send(ixs, &owner, &[])
    }

    pub fn config(&self) -> ConfigView {
        ConfigView::decode(&self.t.svm.get_account(&self.swig.config).unwrap().data).unwrap()
    }

    pub fn token(&self, a: &Address) -> u64 {
        self.t.token_amount(a)
    }

    fn creator_fee(&self) -> bool {
        self.t.engine_view(&self.pool).fees.creator > 0
    }

    pub fn buy_ix(&self, spend: u64) -> Instruction {
        pix::buy_exact_quote_in(&self.a, spend, 1, false, self.creator_fee())
    }

    pub fn sell_ix(&self, base_in: u64) -> Instruction {
        pix::sell(&self.a, base_in, 0, self.creator_fee())
    }

    pub fn buy(&mut self, spend: u64) -> Result<TransactionMetadata> {
        let ix = self.buy_ix(spend);
        self.trade(vec![ix])
    }

    pub fn sell(&mut self, base_in: u64) -> Result<TransactionMetadata> {
        let ix = self.sell_ix(base_in);
        self.trade(vec![ix])
    }

    pub fn warp_slots(&mut self, n: u64) {
        let clock: solana_clock::Clock = self.t.svm.get_sysvar();
        self.t.svm.warp_to_slot(clock.slot + n);
    }

    /// The mandate as the signer would load it: the wallet, role and
    /// session key filled in.
    pub fn live_mandate(&self) -> Mandate {
        let mut m = self.mandate.clone();
        m.swig = Some(self.swig.config);
        m.wallet = Some(self.swig.wallet);
        m.role_id = Some(self.role);
        m.session_key = Some(self.session.pubkey());
        m
    }
}

pub fn setup_with(mandate: Mandate) -> Env {
    setup_keyed(mandate, Keypair::new_from_array([12; 32]))
}

pub fn setup() -> Env {
    setup_with(Mandate::c2_default())
}

/// [`setup_with`] for a given session key.
pub fn setup_keyed(mandate: Mandate, session: Keypair) -> Env {
    let mut t = Twin::load().expect("twin");
    t.svm
        .add_program(PROGRAM_ID, &swig_program())
        .expect("load swig");
    let owner = Keypair::new_from_array([11; 32]);
    t.svm.airdrop(&owner.pubkey(), 100 * SOL).unwrap();
    t.svm.airdrop(&session.pubkey(), SOL).unwrap();
    let swig = SwigWallet::new([42; 32]);
    let pool = t.pool_address(0);
    let state = t.pool(&pool);
    let tp = |t: &Twin, m: &Address| t.svm.get_account(m).unwrap().owner;
    let a = SwapAccounts::for_pool(
        pool,
        &state,
        swig.wallet,
        tp(&t, &state.base_mint),
        tp(&t, &state.quote_mint),
        t.global.protocol_fee_recipients[0],
        t.global.buyback_fee_recipients[0],
    );
    let mut e = Env {
        t,
        owner,
        session,
        swig,
        role: u32::MAX,
        mandate,
        pool,
        a,
    };
    let o = e.owner.pubkey();
    let s = e.session.pubkey();
    e.owner_does(&[ix::create(&swig, &o, &o)]).expect("create");
    let add = ix::add_role(&swig, &o, &o, ROOT_ROLE, &s, &e.mandate);
    e.owner_does(&[add]).expect("add role");
    e.role = e.config().role_for(&s).expect("role");
    let wsol = e.a.user_quote_token_account;
    let fund = [
        transfer(&o, &swig.wallet, SOL),
        pix::create_ata_idempotent(&o, &swig.wallet, &WSOL_MINT, &TOKEN),
        transfer(&o, &wsol, 2 * SOL),
        Instruction {
            program_id: TOKEN,
            accounts: vec![AccountMeta::new(wsol, false)],
            data: vec![17], // SyncNative
        },
        pix::create_ata_idempotent(&o, &swig.wallet, &e.a.base_mint, &e.a.base_token_program),
    ];
    e.owner_does(&fund).expect("fund");
    e
}

//! The executor's test chain: the fake Solana node (`mb-fakes`) answering
//! over JSON-RPC, with every transaction it receives run in LiteSVM on the
//! mainnet PumpSwap fixtures (`mb-venue-check`), so the statuses, the
//! `getTransaction` results and the wallet's token accounts it reports are
//! what the real program did. A fake `mb-signer` signs on a Unix socket.

#![allow(dead_code)]

use std::collections::VecDeque;
use std::io::{BufRead, BufReader, Write};
use std::os::unix::net::UnixListener;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, mpsc};
use std::time::{Duration, Instant};

use base64::Engine as _;
use mb_chain::{LocalKeypair, TxSigner, VersionedTransaction, pubkey, tx_base64, tx_from_base64};
use mb_contracts::exec::{FeeBps, Intent, Leg, Purpose, Route, Side, Stages, Venue};
use mb_engine::amm;
use mb_fakes::FakeSolana;
use mb_live::{Config, Executor, Order, Out, PoolRef};
use mb_swig::mandate::{Mandate, Mode};
use mb_types::InstrumentId;
use mb_venue_check::harness::Twin;
use mb_venue_check::pumpswap::ix as pix;
use serde_json::{Value, json};
use solana_address::Address;
use solana_keypair::Keypair;
use solana_signer::Signer;

pub const SOL: u64 = 1_000_000_000;
/// The fake node's block height and the blockhash's last valid one.
pub const HEIGHT: u64 = 380_000_000;
pub const LAST_VALID: u64 = 380_000_150;

/// What the chain does with the next transaction it receives.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Fate {
    /// Runs and is reported landed (confirmed) at once.
    Land,
    /// Runs, but the node doesn't report it until [`Chain::reveal`].
    Hide,
    /// Never arrives.
    Drop,
}

/// A token account as the node reports it: mint, owner, amount.
type TokenAccount = (String, String, u64);

/// A transaction that ran but isn't reported yet.
struct Hidden {
    sig: String,
    slot: u64,
    err: Value,
    tx: Value,
    tokens: Vec<(String, Option<TokenAccount>)>,
}

#[derive(Default)]
struct Plan {
    fates: VecDeque<Fate>,
    hidden: Vec<Hidden>,
}

pub struct Chain {
    pub node: Arc<FakeSolana>,
    pub key: Keypair,
    pub pool: Address,
    pub base_mint: Address,
    pub fees: FeeBps,
    /// The pool as the engine sees it at the start.
    pub view: mb_venue_check::harness::EngineView,
    plan: Arc<Mutex<Plan>>,
    stop: Arc<AtomicBool>,
    pub ran: Arc<AtomicUsize>,
    _lander: Option<std::thread::JoinHandle<()>>,
    _dir: tempfile::TempDir,
    pub socket: PathBuf,
    pub signs: Arc<AtomicUsize>,
    /// The fake signer refuses to sign while this is set.
    pub refuse: Arc<AtomicBool>,
    /// How often the fake signer was asked for its mandate.
    pub mandates: Arc<AtomicUsize>,
}

impl Drop for Chain {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::SeqCst);
    }
}

impl Chain {
    pub fn start() -> Chain {
        let t = Twin::load().expect("the PumpSwap fixtures");
        let key = t.user.insecure_clone();
        let node = Arc::new(FakeSolana::start());
        for a in &t.file.accounts {
            let acc = a.to_account().unwrap();
            node.set_account(&a.address, &a.owner, acc.data);
        }
        node.set_blockhash(&t.svm.latest_blockhash().to_string(), LAST_VALID);
        node.set_block_height(HEIGHT);
        let pool = t.pool_address(0);
        let state = t.pool(&pool);
        let view = t.engine_view(&pool);
        let dir = tempfile::tempdir().unwrap();
        let socket = dir.path().join("signer.sock");
        let refuse = Arc::new(AtomicBool::new(false));
        let mandates = Arc::new(AtomicUsize::new(0));
        let signs = fake_signer(
            &socket,
            key.insecure_clone(),
            refuse.clone(),
            mandates.clone(),
        );
        let plan = Arc::new(Mutex::new(Plan::default()));
        let stop = Arc::new(AtomicBool::new(false));
        let ran = Arc::new(AtomicUsize::new(0));
        let lander = {
            let (node, plan, stop, ran) = (node.clone(), plan.clone(), stop.clone(), ran.clone());
            let me = key.pubkey();
            std::thread::spawn(move || land(t, me, node, plan, stop, ran))
        };
        Chain {
            node,
            key,
            pool,
            base_mint: state.base_mint,
            fees: view.fees,
            view,
            plan,
            stop,
            ran,
            _lander: Some(lander),
            _dir: dir,
            socket,
            signs,
            refuse,
            mandates,
        }
    }

    pub fn me(&self) -> Address {
        self.key.pubkey()
    }

    /// The fates of the next transactions, in order (then: land).
    pub fn plan(&self, fates: &[Fate]) {
        self.plan.lock().unwrap().fates.extend(fates);
    }

    /// Reports the hidden transactions now.
    pub fn reveal(&self) {
        let hidden = std::mem::take(&mut self.plan.lock().unwrap().hidden);
        for h in hidden {
            publish(&self.node, h);
        }
    }

    /// The wallet's account for the pool's token.
    pub fn base_ata(&self) -> Address {
        pix::ata(&self.me(), &pix::TOKEN_PROGRAM_ID, &self.base_mint)
    }

    pub fn config(&self, state: &Path) -> Config {
        let mut c = Config::new(&self.node.url, &self.socket);
        c.state_file = state.to_path_buf();
        c.confirm_timeout = Duration::from_secs(5);
        c.poll = Duration::from_millis(10);
        c.tick = Duration::from_millis(20);
        c.reconcile_every = Duration::from_millis(200);
        c.priority = None;
        c
    }

    /// An intent in the fixture pool, as the core would make it.
    pub fn intent(&self, id: u64, side: Side, amount_in: u64, expected_out: u64) -> Intent {
        let (base, quote) = (pubkey(&self.base_mint), pubkey(&pix::NATIVE_MINT));
        let (mint_in, mint_out) = match side {
            Side::Buy => (quote, base),
            Side::Sell => (base, quote),
        };
        Intent {
            id,
            policy: "live-test".into(),
            policy_hash: [0; 32],
            instrument: InstrumentId(0),
            asset: base,
            route: Route {
                purpose: if side == Side::Buy {
                    Purpose::Enter
                } else {
                    Purpose::Exit
                },
                legs: vec![Leg {
                    venue: Venue::PumpSwap,
                    pool: Some(InstrumentId(0)),
                    quote: None,
                    mint_in,
                    mint_out,
                    amount_in,
                    expected_out,
                    expected_fees: 0,
                }],
            },
            side,
            position: id,
            amount_in,
            expected_out,
            expected_price: 1.0,
            reason: "entry".into(),
            slot: 0,
            stages: Stages::default(),
            inputs: vec![],
        }
    }

    /// A buy of `spend` lamports, with the engine's expected output.
    pub fn buy(&self, id: u64, spend: u64) -> (Order, amm::Swap) {
        let v = &self.view;
        let ours = amm::buy_exact_quote_in(
            spend,
            v.base_reserve,
            v.quote_vault,
            v.virtual_quote,
            v.fees,
        )
        .unwrap();
        (
            self.order(self.intent(id, Side::Buy, spend, ours.amount_out)),
            ours,
        )
    }

    pub fn order(&self, intent: Intent) -> Order {
        Order {
            intent,
            pools: vec![PoolRef {
                id: InstrumentId(0),
                pool: pubkey(&self.pool),
                fees: self.fees,
            }],
            max_slippage_bps: 300,
            priority_micro_lamports: 25_000,
        }
    }
}

/// The fake signer: `pubkey`, a direct-mode `mandate`, and `sign` with the
/// key (everything it's asked to sign, unless `refuse` is set). Counts
/// signatures and mandate requests.
fn fake_signer(
    path: &Path,
    key: Keypair,
    refuse: Arc<AtomicBool>,
    mandates: Arc<AtomicUsize>,
) -> Arc<AtomicUsize> {
    let l = UnixListener::bind(path).unwrap();
    let signs = Arc::new(AtomicUsize::new(0));
    let n = signs.clone();
    let mut m = Mandate::c2_default();
    m.mode = Mode::Direct;
    std::thread::spawn(move || {
        for c in l.incoming() {
            let Ok(c) = c else { return };
            let mut line = String::new();
            if BufReader::new(c.try_clone().unwrap())
                .read_line(&mut line)
                .is_err()
            {
                continue;
            }
            let req: Value = serde_json::from_str(&line).unwrap_or_default();
            let a = match req["op"].as_str() {
                Some("pubkey") => json!({"ok": true, "pubkey": key.pubkey().to_string()}),
                Some("mandate") => {
                    mandates.fetch_add(1, Ordering::SeqCst);
                    json!({"ok": true, "mandate": m, "left": {}})
                }
                Some("sign") if refuse.load(Ordering::SeqCst) => {
                    json!({"ok": false, "refused": "the mandate changed"})
                }
                Some("sign") => {
                    let tx = tx_from_base64(req["tx"].as_str().unwrap()).unwrap();
                    let s = LocalKeypair(key.insecure_clone()).sign(tx, "").unwrap();
                    n.fetch_add(1, Ordering::SeqCst);
                    json!({"ok": true, "tx": tx_base64(&s), "signature": s.signatures[0].to_string()})
                }
                _ => json!({"ok": false, "error": "?"}),
            };
            let mut out = serde_json::to_vec(&a).unwrap();
            out.push(b'\n');
            let _ = (&c).write_all(&out);
        }
    });
    signs
}

/// Runs what the node receives in LiteSVM, as planned.
fn land(
    mut t: Twin,
    me: Address,
    node: Arc<FakeSolana>,
    plan: Arc<Mutex<Plan>>,
    stop: Arc<AtomicBool>,
    ran: Arc<AtomicUsize>,
) {
    let mut seen = 0;
    while !stop.load(Ordering::SeqCst) {
        let sent = node.sent();
        for b64 in &sent[seen..] {
            let tx = tx_from_base64(b64).unwrap();
            let fate = plan.lock().unwrap().fates.pop_front().unwrap_or(Fate::Land);
            if fate == Fate::Drop {
                continue;
            }
            let h = run(&mut t, &me, tx);
            ran.fetch_add(1, Ordering::SeqCst);
            match fate {
                Fate::Hide => plan.lock().unwrap().hidden.push(h),
                _ => publish(&node, h),
            }
        }
        seen = sent.len();
        std::thread::sleep(Duration::from_millis(5));
    }
}

fn publish(node: &FakeSolana, h: Hidden) {
    for (key, tok) in &h.tokens {
        match tok {
            Some((mint, owner, amount)) => node.set_token_account(key, mint, owner, *amount),
            None => node.remove_account(key),
        }
    }
    node.set_transaction(&h.sig, h.tx);
    node.set_status(&h.sig, h.slot, h.err, "confirmed");
}

/// A token account: mint, owner, amount.
fn token(t: &Twin, k: &Address) -> Option<(Address, Address, u64)> {
    let a = t.svm.get_account(k)?;
    if (a.owner != pix::TOKEN_PROGRAM_ID && a.owner != pix::TOKEN_2022_PROGRAM_ID)
        || a.data.len() < 165
        || a.lamports == 0
    {
        return None;
    }
    let at = |o: usize| Address::new_from_array(a.data[o..o + 32].try_into().unwrap());
    Some((
        at(0),
        at(32),
        u64::from_le_bytes(a.data[64..72].try_into().unwrap()),
    ))
}

/// Runs `tx` and describes it as `getTransaction` (JSON) would.
fn run(t: &mut Twin, me: &Address, tx: VersionedTransaction) -> Hidden {
    let keys = tx.message.static_account_keys().to_vec();
    let snap = |t: &Twin| -> (Vec<u64>, Vec<Value>) {
        let lamports = keys
            .iter()
            .map(|k| t.svm.get_account(k).map_or(0, |a| a.lamports))
            .collect();
        let tokens = keys
            .iter()
            .enumerate()
            .filter_map(|(i, k)| {
                let (mint, owner, amount) = token(t, k)?;
                Some(
                    json!({ "accountIndex": i, "mint": mint.to_string(), "owner": owner.to_string(),
                             "uiTokenAmount": { "amount": amount.to_string() } }),
                )
            })
            .collect();
        (lamports, tokens)
    };
    let (pre, pre_tok) = snap(t);
    let (meta, err) = match t.svm.send_transaction(tx.clone()) {
        Ok(m) => (m, Value::Null),
        Err(f) => (f.meta, json!(format!("{:?}", f.err))),
    };
    let (post, post_tok) = snap(t);
    let inner: Vec<Value> = meta
        .inner_instructions
        .iter()
        .enumerate()
        .map(|(i, list)| {
            json!({ "index": i, "instructions": list.iter().map(|x| json!({
                "programIdIndex": x.instruction.program_id_index,
                "accounts": x.instruction.accounts,
                "data": bs58::encode(&x.instruction.data).into_string(),
                "stackHeight": x.stack_height,
            })).collect::<Vec<_>>() })
        })
        .collect();
    let slot = t.svm.get_sysvar::<solana_clock::Clock>().slot;
    let sig = tx.signatures[0].to_string();
    let json = json!({
        "slot": slot,
        "blockTime": 1_796_646_800,
        "transaction": {
            "signatures": tx.signatures.iter().map(|s| s.to_string()).collect::<Vec<_>>(),
            "message": { "accountKeys": keys.iter().map(|k| k.to_string()).collect::<Vec<_>>() },
        },
        "meta": {
            "err": err, "fee": meta.fee,
            "preBalances": pre, "postBalances": post,
            "preTokenBalances": pre_tok, "postTokenBalances": post_tok,
            "innerInstructions": inner,
            "loadedAddresses": { "writable": [], "readonly": [] },
            "computeUnitsConsumed": meta.compute_units_consumed,
        },
    });
    // The wallet's token accounts as they are now.
    let tokens = keys
        .iter()
        .filter_map(|k| match token(t, k) {
            Some((mint, owner, amount)) if owner == *me => Some((
                k.to_string(),
                Some((mint.to_string(), owner.to_string(), amount)),
            )),
            None if t.svm.get_account(k).is_none_or(|a| a.lamports == 0) => {
                Some((k.to_string(), None))
            }
            _ => None,
        })
        .collect();
    Hidden {
        sig,
        slot,
        err,
        tx: json,
        tokens,
    }
}

/// Starts an executor whose results arrive on a channel.
pub fn executor(cfg: Config) -> (Executor, mpsc::Receiver<Out>) {
    let (tx, rx) = mpsc::channel();
    let x = Executor::start(cfg, move |o| {
        let _ = tx.send(o);
    })
    .unwrap();
    (x, rx)
}

pub fn next(rx: &mpsc::Receiver<Out>, secs: u64) -> Out {
    rx.recv_timeout(Duration::from_secs(secs))
        .expect("a result from the executor")
}

/// Nothing more arrives for `ms`.
pub fn quiet(rx: &mpsc::Receiver<Out>, ms: u64) {
    if let Ok(o) = rx.recv_timeout(Duration::from_millis(ms)) {
        panic!("unexpected: {o:?}");
    }
}

pub fn wait_until(secs: u64, what: &str, mut f: impl FnMut() -> bool) {
    let t = Instant::now();
    while !f() {
        assert!(t.elapsed() < Duration::from_secs(secs), "timed out: {what}");
        std::thread::sleep(Duration::from_millis(10));
    }
}

pub fn decode_b64(s: &str) -> Vec<u8> {
    base64::engine::general_purpose::STANDARD.decode(s).unwrap()
}

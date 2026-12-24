//! The mandate endpoints over HTTP, against the fake Solana node and a fake
//! `mb-signer` socket (no database: none of them touch it). Nothing is sent
//! to any cluster: the fake node only answers reads, and the tests play
//! the owner's wallet by telling the node a signature landed.

use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, RwLock};
use std::time::Duration;

use base64::Engine as _;
use mb_chain::{Address, ChainRpc, Signature, VersionedTransaction};
use mb_fakes::solana::FakeSolana;
use mb_perceive::coingecko::CoinGecko;
use mb_perceive::{Governor, GovernorConfig};
use mb_service::mandate::{MandateConfig, Mandates, Network};
use mb_service::{Service, Status};
use mb_store::Store;
use mb_store::evidence::EvidenceStore;
use mb_swig::ix::{self, mandate_actions};
use mb_swig::mandate::{Mandate, QuoteAsset};
use mb_swig::programs::{TOKEN, USDC_MINT, WSOL_MINT};
use serde_json::{Value, json};
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};

const OWNER_TOKEN: &str = "owner-token-for-tests-0123456789";
const SWIG: &str = "swigypWHEksbC64pWKwah1WTeh9JXwx8H1rJHLdbQMB";

/// A fake `mb-signer`: `pubkey`, `mandate` (from the mandate file, like
/// the real one after a reload), `reload` and `sign` (a made-up signature,
/// distinct each time: the fake node doesn't check them); records every op.
struct FakeSigner {
    ops: Arc<Mutex<Vec<String>>>,
    _task: tokio::task::JoinHandle<()>,
}

fn fake_signer(sock: &Path, key: Address, file: PathBuf) -> FakeSigner {
    let l = tokio::net::UnixListener::bind(sock).unwrap();
    let ops: Arc<Mutex<Vec<String>>> = Default::default();
    let seen = ops.clone();
    let task = tokio::spawn(async move {
        loop {
            let Ok((s, _)) = l.accept().await else { return };
            let seen = seen.clone();
            let file = file.clone();
            tokio::spawn(async move {
                let (r, mut w) = s.into_split();
                let mut lines = BufReader::new(r).lines();
                while let Ok(Some(line)) = lines.next_line().await {
                    let req: Value = serde_json::from_str(&line).unwrap();
                    let op = req["op"].as_str().unwrap().to_string();
                    seen.lock().unwrap().push(op.clone());
                    let m = std::fs::read_to_string(&file)
                        .ok()
                        .and_then(|s| Mandate::from_json(&s).ok())
                        .unwrap_or_else(Mandate::c2_default);
                    let out = match op.as_str() {
                        "pubkey" => json!({"ok": true, "pubkey": key.to_string()}),
                        "mandate" => {
                            json!({"ok": true, "mandate": m, "left": {"lamports": m.sol_out_per_window, "quote": {}}})
                        }
                        "reload" => json!({"ok": true, "mandate": m}),
                        "sign" => {
                            let mut tx =
                                mb_chain::tx_from_base64(req["tx"].as_str().unwrap()).unwrap();
                            let n = seen.lock().unwrap().len() as u8;
                            tx.signatures[0] = Signature::from([n.max(1); 64]);
                            json!({"ok": true, "tx": mb_chain::tx_base64(&tx),
                                   "signature": tx.signatures[0].to_string()})
                        }
                        _ => json!({"ok": false, "error": "unknown op"}),
                    };
                    let mut s = out.to_string();
                    s.push('\n');
                    if w.write_all(s.as_bytes()).await.is_err() {
                        return;
                    }
                }
            });
        }
    });
    FakeSigner { ops, _task: task }
}

/// A fake `mb-signer` closer to the real one in one way: it holds the
/// mandate it read at start and reads the file again only on `reload`,
/// which takes `slow` to answer (it reads the file once that has passed).
fn slow_reload_signer(sock: &Path, key: Address, file: PathBuf, slow: Duration) -> FakeSigner {
    let l = tokio::net::UnixListener::bind(sock).unwrap();
    let ops: Arc<Mutex<Vec<String>>> = Default::default();
    let seen = ops.clone();
    let read = |file: &Path| {
        std::fs::read_to_string(file)
            .ok()
            .and_then(|s| Mandate::from_json(&s).ok())
            .unwrap_or_else(Mandate::c2_default)
    };
    let held = Arc::new(Mutex::new(read(&file)));
    let task = tokio::spawn(async move {
        loop {
            let Ok((s, _)) = l.accept().await else { return };
            let (seen, file, held) = (seen.clone(), file.clone(), held.clone());
            tokio::spawn(async move {
                let (r, mut w) = s.into_split();
                let mut lines = BufReader::new(r).lines();
                while let Ok(Some(line)) = lines.next_line().await {
                    let req: Value = serde_json::from_str(&line).unwrap();
                    let op = req["op"].as_str().unwrap().to_string();
                    seen.lock().unwrap().push(op.clone());
                    let out = match op.as_str() {
                        "pubkey" => json!({"ok": true, "pubkey": key.to_string()}),
                        "mandate" => {
                            let m = held.lock().unwrap().clone();
                            json!({"ok": true, "mandate": m, "left": {"lamports": m.sol_out_per_window, "quote": {}}})
                        }
                        "reload" => {
                            tokio::time::sleep(slow).await;
                            let m = read(&file);
                            *held.lock().unwrap() = m.clone();
                            json!({"ok": true, "mandate": m})
                        }
                        _ => json!({"ok": false, "error": "unknown op"}),
                    };
                    let mut s = out.to_string();
                    s.push('\n');
                    if w.write_all(s.as_bytes()).await.is_err() {
                        return;
                    }
                }
            });
        }
    });
    FakeSigner { ops, _task: task }
}

/// A Swig config account as Swig lays it out: the root role for `owner`
/// (`All`) and, if given, the brain's role `brain_id` with `m`'s limits.
fn config_bytes(owner: &Address, brain: Option<(u32, &Address, &Mandate)>) -> Vec<u8> {
    let n_roles: u16 = if brain.is_some() { 2 } else { 1 };
    let mut d = vec![1u8, 254];
    d.extend([7; 32]);
    d.extend(n_roles.to_le_bytes());
    d.extend(brain.map_or(1u32, |b| b.0 + 1).to_le_bytes());
    d.push(253);
    d.extend([0; 7]);
    let role = |id: u32, key: &Address, actions: &[u8], n: u16, start: usize| {
        let mut r = Vec::new();
        r.extend(1u16.to_le_bytes());
        r.extend(32u16.to_le_bytes());
        r.extend(n.to_le_bytes());
        r.extend(0u16.to_le_bytes());
        r.extend(id.to_le_bytes());
        r.extend(((start + 16 + 32 + actions.len()) as u32).to_le_bytes());
        r.extend(key.as_ref());
        r.extend(actions);
        r
    };
    let r0 = role(0, owner, &[7u8, 0, 0, 0, 8, 0, 0, 0], 1, 0);
    let len0 = r0.len();
    d.extend(r0);
    if let Some((id, key, m)) = brain {
        let (acts, n) = mandate_actions(m);
        d.extend(role(id, key, &acts, n as u16, len0));
    }
    d
}

/// A token mint account with `decimals`.
fn mint_bytes(decimals: u8) -> Vec<u8> {
    let mut d = vec![0u8; 82];
    d[44] = decimals;
    d[45] = 1;
    d
}

struct T {
    sol: FakeSolana,
    base: String,
    http: reqwest::Client,
    owner: Address,
    session: Address,
    mandate_file: PathBuf,
    signer: Option<FakeSigner>,
    dir: tempfile::TempDir,
    mandates: Arc<Mandates>,
}

async fn setup(with_signer: bool) -> T {
    let dir = tempfile::tempdir().unwrap();
    let sol = FakeSolana::start();
    let pg = sqlx::postgres::PgPoolOptions::new()
        .connect_lazy("postgres://127.0.0.1:9/none")
        .unwrap();
    let store = Store {
        pg: pg.clone(),
        evidence: EvidenceStore::new(pg, dir.path().join("evidence")),
    };
    let gov = Arc::new(Governor::new(
        GovernorConfig {
            rpm: 10,
            daily_credits: 10.0,
            monthly_floor: 0.0,
        },
        0.0,
    ));
    let cg = CoinGecko::new("", gov, store.clone())
        .with_urls(Some("http://127.0.0.1:1"), Some("ws://127.0.0.1:1"));
    let (tx, _) = tokio::sync::broadcast::channel(16);
    let mut svc = Service::new(
        store,
        cg,
        OWNER_TOKEN,
        dir.path().to_path_buf(),
        Arc::new(RwLock::new(Status::default())),
        tx,
        Default::default(),
    );
    let sock = dir.path().join("signer.sock");
    let mandate_file = dir.path().join("mandate.json");
    let session = Address::new_from_array([12; 32]);
    let signer = with_signer.then(|| fake_signer(&sock, session, mandate_file.clone()));
    let mandates = Arc::new(Mandates::new(MandateConfig {
        network: Network::Devnet,
        rpc: ChainRpc::new(&sol.url, None),
        signer_socket: sock,
        mandate_file: mandate_file.clone(),
        data_dir: dir.path().to_path_buf(),
        confirm_wait: Duration::from_millis(300),
        poll: Duration::from_millis(20),
    }));
    svc.mandates = Ok(mandates.clone());
    let app = mb_service::http::router(svc, None);
    let l = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let base = format!("http://{}/api", l.local_addr().unwrap());
    tokio::spawn(async move { axum::serve(l, app).await.unwrap() });
    T {
        sol,
        base,
        http: reqwest::Client::new(),
        owner: Address::new_from_array([11; 32]),
        session,
        mandate_file,
        signer,
        dir,
        mandates,
    }
}

impl T {
    async fn get(&self) -> Value {
        let r = self
            .http
            .get(format!("{}/mandate", self.base))
            .send()
            .await
            .unwrap();
        assert!(r.status().is_success());
        r.json().await.unwrap()
    }

    async fn post(&self, path: &str, body: Value, owner: bool) -> (u16, Value) {
        let mut r = self
            .http
            .post(format!("{}/mandate/{path}", self.base))
            .json(&body);
        if owner {
            r = r.bearer_auth(OWNER_TOKEN);
        }
        let r = r.send().await.unwrap();
        let code = r.status().as_u16();
        (code, r.json().await.unwrap_or(Value::Null))
    }

    async fn tx(&self, body: Value) -> Value {
        let (code, v) = self.post("tx", body, true).await;
        assert_eq!(code, 200, "{v}");
        v
    }

    /// The owner's wallet signed and sent it, and it landed: the node
    /// reports the signature and the transaction's accounts.
    fn landed(&self, sig: &str, tx: &VersionedTransaction) {
        self.sol
            .set_status(sig, self.sol.slot(), Value::Null, "confirmed");
        self.indexed(sig, tx);
    }

    /// The node can return the landed transaction (`getTransaction`).
    fn indexed(&self, sig: &str, tx: &VersionedTransaction) {
        let keys: Vec<String> = tx
            .message
            .static_account_keys()
            .iter()
            .map(|k| k.to_string())
            .collect();
        self.sol.set_transaction(
            sig,
            json!({"slot": self.sol.slot(), "meta": {"err": null},
                   "transaction": {"message": {"accountKeys": keys}}}),
        );
    }

    /// How many times the node was asked for `sig`'s transaction.
    fn reads(&self, sig: &str) -> usize {
        self.sol
            .calls("getTransaction")
            .iter()
            .filter(|p| p[0] == sig)
            .count()
    }

    fn put_config(&self, config: &str, brain: Option<(u32, &Mandate)>) {
        let data = config_bytes(&self.owner, brain.map(|(id, m)| (id, &self.session, m)));
        self.sol.set_account(config, SWIG, data);
    }

    fn ops(&self) -> Vec<String> {
        self.signer.as_ref().unwrap().ops.lock().unwrap().clone()
    }
}

fn decode(v: &Value) -> VersionedTransaction {
    let b = base64::engine::general_purpose::STANDARD
        .decode(v["tx"].as_str().unwrap())
        .unwrap();
    mb_chain::decode_tx(&b).unwrap()
}

/// The Swig instructions' discriminators in a transaction, in order.
fn swig_ops(tx: &VersionedTransaction) -> Vec<u16> {
    let keys = tx.message.static_account_keys();
    tx.message
        .instructions()
        .iter()
        .filter(|i| keys[i.program_id_index as usize].to_string() == SWIG)
        .map(|i| u16::from_le_bytes([i.data[0], i.data[1]]))
        .collect()
}

fn sig(n: u8) -> String {
    mb_chain::Signature::from([n; 64]).to_string()
}

fn limits() -> Value {
    json!({"sol_per_window": 0.5, "tokens": [{"mint": USDC_MINT.to_string(), "amount": 75}]})
}

#[tokio::test]
async fn the_view_before_anything_and_without_a_signer() {
    let t = setup(false).await;
    let v = t.get().await;
    assert_eq!(v["format"], "mb-mandate-view/1");
    assert_eq!(v["configured"], true);
    assert_eq!(v["network"]["label"], "DEVNET");
    assert_eq!(v["network"]["chain"], "solana:devnet");
    assert_eq!(v["signer"]["running"], false);
    assert!(
        v["signer"]["error"]
            .as_str()
            .unwrap()
            .contains("no signer is running")
    );
    assert!(v["swig"].is_null());
    assert_eq!(v["defaults"]["sol_per_window"], 0.5);
    // The view never shows the brain's RPC.
    assert!(!v.to_string().contains(&t.sol.url));
    // Without a signer there's no key to grant: create is refused.
    let (code, e) = t
        .post(
            "tx",
            json!({"action": "create", "owner": t.owner.to_string(), "limits": limits()}),
            true,
        )
        .await;
    assert_eq!(code, 409);
    assert!(e["error"].as_str().unwrap().contains("no signer"), "{e}");
}

#[tokio::test]
async fn owner_only() {
    let t = setup(true).await;
    let body = json!({"action": "create", "owner": t.owner.to_string(), "limits": limits()});
    assert_eq!(t.post("tx", body, false).await.0, 403);
    assert_eq!(
        t.post("sent", json!({"signature": sig(1)}), false).await.0,
        403
    );
    let (code, _) = t
        .post(
            "tx",
            json!({"action": "steal", "owner": t.owner.to_string()}),
            true,
        )
        .await;
    assert_eq!(code, 400);
}

/// Create → sent → the mandate file and the view follow the chain; then
/// change the limits with a token the brain may sell, fund, withdraw and
/// revoke, each through the same two calls.
#[tokio::test]
async fn create_change_fund_withdraw_and_revoke() {
    let t = setup(true).await;
    let o = t.owner.to_string();

    // Create.
    let v = t
        .tx(json!({"action": "create", "owner": o, "limits": limits()}))
        .await;
    let tx = decode(&v);
    let keys = tx.message.static_account_keys();
    assert_eq!(keys[0], t.owner, "the owner's wallet pays");
    assert_eq!(
        tx.message.header().num_required_signatures,
        1,
        "the owner alone signs"
    );
    assert!(
        tx.signatures
            .iter()
            .all(|s| *s == mb_chain::Signature::default()),
        "unsigned"
    );
    assert_eq!(
        tx.message.recent_blockhash().to_string(),
        "EkSnNWid2cvwEVnVx9aBqawnmiCNiDgp3gUdkDPTKN1N"
    );
    assert_eq!(swig_ops(&tx), vec![ix::CREATE_V1, ix::ADD_AUTHORITY_V1]);
    let add = &tx.message.instructions()[2].data;
    assert!(
        add.windows(32).any(|w| w == t.session.as_ref()),
        "the role is for the signer's key"
    );
    assert!(v["bytes"].as_u64().unwrap() <= 1232);
    let lines = v["lines"].to_string();
    assert!(lines.contains("At most 0.5 SOL out per day"), "{lines}");
    assert!(lines.contains("USDC: at most 75"), "{lines}");
    assert!(lines.contains("DEVNET"), "{lines}");
    let config = v["swig"]["config"].as_str().unwrap().to_string();
    let wallet = v["swig"]["wallet"].as_str().unwrap().to_string();

    // Not confirmed yet: unknown, nothing written.
    let (code, r) = t.post("sent", json!({"signature": sig(1)}), true).await;
    assert_eq!(code, 200);
    assert_eq!(r["status"], "unknown", "{r}");
    assert!(!t.mandate_file.exists());

    // It lands, and the chain has the wallet with the brain's role 1.
    let mut m = Mandate::c2_default();
    m.quote_assets = vec![
        QuoteAsset {
            symbol: "SOL".into(),
            mint: WSOL_MINT,
            decimals: 9,
            per_window: 500_000_000,
        },
        QuoteAsset {
            symbol: "USDC".into(),
            mint: USDC_MINT,
            decimals: 6,
            per_window: 75_000_000,
        },
    ];
    t.put_config(&config, Some((1, &m)));
    t.sol.set_account_lamports(
        &wallet,
        "11111111111111111111111111111111",
        vec![],
        2_000_000_000,
    );
    t.landed(&sig(1), &tx);
    // The owner's exit reserve, set before there is a mandate: kept, and
    // written with it.
    let early = t.mandates.apply_exit_reserve(7_000_000).await;
    assert_eq!(early["written"], false, "{early}");
    let (_, r) = t.post("sent", json!({"signature": sig(1)}), true).await;
    assert_eq!(r["status"], "landed", "{r}");
    assert_eq!(r["action"], "create");
    assert_eq!(r["mandate_written"], true);
    assert_eq!(r["signer_reloaded"], true);
    assert!(t.ops().contains(&"reload".to_string()));
    let written = Mandate::from_json(&std::fs::read_to_string(&t.mandate_file).unwrap()).unwrap();
    assert_eq!(written.swig.unwrap().to_string(), config);
    assert_eq!(written.wallet.unwrap().to_string(), wallet);
    assert_eq!(written.role_id, Some(1));
    assert_eq!(written.session_key, Some(t.session));
    assert_eq!(written.sol_out_per_window, 500_000_000);
    assert_eq!(written.local_window_secs, 86_400);
    assert_eq!(written.quote(&USDC_MINT).unwrap().per_window, 75_000_000);
    assert_eq!(written.exit_reserve_lamports, 7_000_000);
    // Again for the same signature: harmless, nothing rewritten.
    let (_, again) = t.post("sent", json!({"signature": sig(1)}), true).await;
    assert_eq!(again["status"], "landed");
    assert_eq!(again["mandate_written"], false);

    // The view: the wallet, its balance, the roles and what's left.
    let v = t.get().await;
    let s = &v["swig"];
    assert_eq!(s["exists"], true);
    assert_eq!(s["balance_lamports"], 2_000_000_000u64);
    assert_eq!(s["brain_role"], 1);
    let brain = s["roles"]
        .as_array()
        .unwrap()
        .iter()
        .find(|r| r["kind"] == "brain")
        .unwrap();
    assert_eq!(brain["sol"]["left"], 500_000_000u64);
    assert_eq!(brain["tokens"][1]["symbol"], "USDC");
    assert_eq!(brain["programs"].as_array().unwrap().len(), 7);
    assert_eq!(s["roles"][0]["kind"], "owner");
    assert_eq!(v["in_sync"], true);
    assert_eq!(v["history"][0]["status"], "landed");
    // A second create is refused while the wallet exists.
    let (code, _) = t
        .post(
            "tx",
            json!({"action": "create", "owner": o, "limits": limits()}),
            true,
        )
        .await;
    assert_eq!(code, 409);

    // Change the limits, listing a token the brain may sell.
    let token = Address::new_from_array([90; 32]);
    t.sol
        .set_account(&token.to_string(), &TOKEN.to_string(), mint_bytes(6));
    let new_limits = json!({"sol_per_window": 0.25, "window_hours": 12, "tokens": [
        {"mint": USDC_MINT.to_string(), "amount": 50},
        {"mint": token.to_string(), "amount": 1000, "symbol": "CAL"},
    ]});
    let v = t
        .tx(json!({"action": "update", "owner": o, "limits": new_limits}))
        .await;
    let tx = decode(&v);
    assert_eq!(
        swig_ops(&tx),
        vec![ix::REMOVE_AUTHORITY_V1, ix::ADD_AUTHORITY_V1]
    );
    let lines = v["lines"].to_string();
    assert!(
        lines.contains("CAL: at most 1000 out per 12 hours"),
        "{lines}"
    );
    // The token's raw limit (1000 × 10^6) is in the new role's actions.
    let add = tx
        .message
        .instructions()
        .iter()
        .find(|i| i.data[..2] == ix::ADD_AUTHORITY_V1.to_le_bytes())
        .unwrap();
    let raw = 1_000_000_000u64.to_le_bytes();
    let at = add
        .data
        .windows(32)
        .position(|w| w == token.as_ref())
        .expect("the mint's limit");
    assert_eq!(
        &add.data[at + 40..at + 48],
        &raw,
        "limit after mint and window"
    );
    // The chain now has role 2 with the new limits.
    let mut m2 = Mandate::c2_default().with_sol_per_window(250_000_000);
    m2.window_slots = 108_000;
    m2.quote_assets = vec![
        QuoteAsset {
            symbol: "SOL".into(),
            mint: WSOL_MINT,
            decimals: 9,
            per_window: 250_000_000,
        },
        QuoteAsset {
            symbol: "USDC".into(),
            mint: USDC_MINT,
            decimals: 6,
            per_window: 50_000_000,
        },
        QuoteAsset {
            symbol: "CAL".into(),
            mint: token,
            decimals: 6,
            per_window: 1_000_000_000,
        },
    ];
    t.put_config(&config, Some((2, &m2)));
    t.landed(&sig(2), &tx);
    let (_, r) = t.post("sent", json!({"signature": sig(2)}), true).await;
    assert_eq!(r["status"], "landed", "{r}");
    let written = Mandate::from_json(&std::fs::read_to_string(&t.mandate_file).unwrap()).unwrap();
    assert_eq!(written.role_id, Some(2));
    assert_eq!(written.local_window_secs, 43_200);
    let cal = written.quote(&token).unwrap();
    assert_eq!(
        (cal.symbol.as_str(), cal.decimals, cal.per_window),
        ("CAL", 6, 1_000_000_000)
    );

    // Bad lists: not a mint, too many tokens, wSOL listed.
    let not_mint = Address::new_from_array([91; 32]).to_string();
    let (code, e) = t
        .post("tx", json!({"action": "update", "owner": o, "limits": {"sol_per_window": 0.5, "tokens": [{"mint": not_mint, "amount": 1}]}}), true)
        .await;
    assert_eq!(code, 400);
    assert!(
        e["error"]
            .as_str()
            .unwrap()
            .contains("not a token mint on devnet"),
        "{e}"
    );
    let many: Vec<Value> = (0..8u8)
        .map(|i| {
            let a = Address::new_from_array([150 + i; 32]);
            t.sol
                .set_account(&a.to_string(), &TOKEN.to_string(), mint_bytes(6));
            json!({"mint": a.to_string(), "amount": 1})
        })
        .collect();
    let (code, e) = t
        .post("tx", json!({"action": "update", "owner": o, "limits": {"sol_per_window": 0.5, "tokens": many}}), true)
        .await;
    assert_eq!(code, 400);
    assert!(
        e["error"].as_str().unwrap().contains("fit in one change"),
        "{e}"
    );
    let (code, _) = t
        .post("tx", json!({"action": "update", "owner": o, "limits": {"sol_per_window": 0.5, "tokens": [{"mint": WSOL_MINT.to_string(), "amount": 1}]}}), true)
        .await;
    assert_eq!(code, 400);
    // Another wallet can't change it.
    let (code, e) = t
        .post("tx", json!({"action": "update", "owner": Address::new_from_array([5; 32]).to_string(), "limits": limits()}), true)
        .await;
    assert_eq!(code, 409);
    assert!(
        e["error"]
            .as_str()
            .unwrap()
            .contains("isn't the Swig wallet's owner"),
        "{e}"
    );

    // Fund: a plain transfer from the owner to the wallet.
    let v = t
        .tx(json!({"action": "fund", "owner": o, "lamports": 300_000_000u64}))
        .await;
    let tx = decode(&v);
    assert!(swig_ops(&tx).is_empty());
    assert!(
        tx.message
            .static_account_keys()
            .iter()
            .any(|k| k.to_string() == wallet)
    );
    assert!(v["summary"].as_str().unwrap().contains("0.3 SOL"));
    t.landed(&sig(3), &tx);
    assert_eq!(
        t.post("sent", json!({"signature": sig(3)}), true).await.1["action"],
        "fund"
    );

    // Withdraw through the root role; never below the reserve.
    let (code, e) = t
        .post(
            "tx",
            json!({"action": "withdraw", "owner": o, "lamports": 2_000_000_000u64}),
            true,
        )
        .await;
    assert_eq!(code, 400);
    assert!(e["error"].as_str().unwrap().contains("at most"), "{e}");
    let v = t
        .tx(json!({"action": "withdraw", "owner": o, "lamports": 1_000_000_000u64}))
        .await;
    assert_eq!(swig_ops(&decode(&v)), vec![ix::SIGN_V2]);

    // Revoke: the role goes; the signer's mandate keeps no wallet.
    let v = t.tx(json!({"action": "revoke", "owner": o})).await;
    let tx = decode(&v);
    assert_eq!(swig_ops(&tx), vec![ix::REMOVE_AUTHORITY_V1]);
    let rm = &tx
        .message
        .instructions()
        .iter()
        .find(|i| i.data[..2] == ix::REMOVE_AUTHORITY_V1.to_le_bytes())
        .unwrap()
        .data;
    assert_eq!(
        u32::from_le_bytes(rm[12..16].try_into().unwrap()),
        2,
        "the brain's role"
    );
    t.put_config(&config, None);
    t.landed(&sig(4), &tx);
    let (_, r) = t.post("sent", json!({"signature": sig(4)}), true).await;
    assert_eq!(r["status"], "landed");
    let written = Mandate::from_json(&std::fs::read_to_string(&t.mandate_file).unwrap()).unwrap();
    assert_eq!(
        (written.swig, written.wallet, written.role_id),
        (None, None, None)
    );
    let v = t.get().await;
    assert!(v["swig"]["brain_role"].is_null());
    assert_eq!(v["in_sync"], true);
    // Nothing left to revoke.
    assert_eq!(
        t.post("tx", json!({"action": "revoke", "owner": o}), true)
            .await
            .0,
        409
    );
    // Nothing was ever sent to the node by the brain.
    assert!(t.sol.sent().is_empty());
    drop(t.dir);
}

#[tokio::test]
async fn failed_and_foreign_transactions() {
    let t = setup(true).await;
    let o = t.owner.to_string();
    // Nothing built yet.
    assert_eq!(
        t.post("sent", json!({"signature": sig(9)}), true).await.0,
        409
    );
    assert_eq!(
        t.post("sent", json!({"signature": "nope"}), true).await.0,
        400
    );
    let v = t
        .tx(json!({"action": "create", "owner": o, "limits": limits()}))
        .await;
    let tx = decode(&v);
    // It landed and failed: reported, nothing written.
    t.landed(&sig(5), &tx);
    t.sol.set_status(
        &sig(5),
        t.sol.slot(),
        json!({"InstructionError": [1, {"Custom": 3005}]}),
        "confirmed",
    );
    let (_, r) = t.post("sent", json!({"signature": sig(5)}), true).await;
    assert_eq!(r["status"], "failed");
    assert!(r["note"].as_str().unwrap().contains("nothing changed"));
    assert!(!t.mandate_file.exists());
    // A transaction the brain didn't build.
    let v = t
        .tx(json!({"action": "create", "owner": o, "limits": limits()}))
        .await;
    let _ = decode(&v);
    t.sol
        .set_status(&sig(6), t.sol.slot(), Value::Null, "confirmed");
    t.sol.set_transaction(&sig(6), json!({"transaction": {"message": {"accountKeys": [Address::new_from_array([3; 32]).to_string()]}}}));
    let (code, e) = t.post("sent", json!({"signature": sig(6)}), true).await;
    assert_eq!(code, 409);
    assert!(
        e["error"]
            .as_str()
            .unwrap()
            .contains("isn't one the brain built")
    );
}

/// Confirmed, but `getTransaction` answers null for a while (the node is
/// still indexing it): `sent` keeps asking, and when the wait runs out it
/// says "unknown" (check again), never a refusal; asking again finishes it.
#[tokio::test]
async fn a_landed_transaction_the_node_has_not_indexed_yet() {
    let t = setup(true).await;
    let o = t.owner.to_string();
    let v = t
        .tx(json!({"action": "create", "owner": o, "limits": limits()}))
        .await;
    let tx = decode(&v);

    // Readable 120 ms after it confirms (the wait is 300 ms): one request.
    t.sol
        .set_status(&sig(7), t.sol.slot(), Value::Null, "confirmed");
    let ((code, r), ()) = tokio::join!(t.post("sent", json!({"signature": sig(7)}), true), async {
        tokio::time::sleep(Duration::from_millis(120)).await;
        t.indexed(&sig(7), &tx);
    });
    assert_eq!(code, 200, "{r}");
    assert_eq!(r["status"], "landed", "{r}");
    assert_eq!(r["action"], "create", "{r}");
    assert!(t.reads(&sig(7)) >= 2, "asked again");

    // Another one the node never returns within the wait.
    let v = t
        .tx(json!({"action": "create", "owner": o, "limits": limits()}))
        .await;
    let tx = decode(&v);
    t.sol
        .set_status(&sig(8), t.sol.slot(), Value::Null, "confirmed");
    let written = std::fs::read_to_string(&t.mandate_file).ok();
    let (code, r) = t.post("sent", json!({"signature": sig(8)}), true).await;
    assert_eq!(code, 200, "{r}");
    assert_eq!(r["status"], "unknown", "{r}");
    assert!(r["note"].as_str().unwrap().contains("check again"), "{r}");
    assert!(r["action"].is_null(), "{r}");
    assert!(t.reads(&sig(8)) >= 3, "asked several times");
    assert_eq!(
        std::fs::read_to_string(&t.mandate_file).ok(),
        written,
        "nothing written"
    );
    let history = t.get().await["history"].to_string();
    assert!(!history.contains(&sig(8)), "nothing recorded: {history}");

    // The node has it now: the same request finishes it.
    t.indexed(&sig(8), &tx);
    let (code, r) = t.post("sent", json!({"signature": sig(8)}), true).await;
    assert_eq!(code, 200, "{r}");
    assert_eq!(r["status"], "landed", "{r}");
    assert_eq!(r["action"], "create", "{r}");

    // A transaction the brain didn't build is still refused, found late
    // or not.
    let _ = t
        .tx(json!({"action": "create", "owner": o, "limits": limits()}))
        .await;
    t.sol
        .set_status(&sig(4), t.sol.slot(), Value::Null, "confirmed");
    let ((code, e), ()) = tokio::join!(t.post("sent", json!({"signature": sig(4)}), true), async {
        tokio::time::sleep(Duration::from_millis(120)).await;
        t.sol.set_transaction(
            &sig(4),
            json!({"transaction": {"message": {"accountKeys": [Address::new_from_array([3; 32]).to_string()]}}}),
        );
    });
    assert_eq!(code, 409, "{e}");
    assert!(
        e["error"]
            .as_str()
            .unwrap()
            .contains("isn't one the brain built")
    );
}

#[tokio::test]
async fn off_says_why() {
    // A service without the mandate set up.
    let dir = tempfile::tempdir().unwrap();
    let pg = sqlx::postgres::PgPoolOptions::new()
        .connect_lazy("postgres://127.0.0.1:9/none")
        .unwrap();
    let store = Store {
        pg: pg.clone(),
        evidence: EvidenceStore::new(pg, dir.path().into()),
    };
    let gov = Arc::new(Governor::new(
        GovernorConfig {
            rpm: 1,
            daily_credits: 1.0,
            monthly_floor: 0.0,
        },
        0.0,
    ));
    let cg = CoinGecko::new("", gov, store.clone())
        .with_urls(Some("http://127.0.0.1:1"), Some("ws://127.0.0.1:1"));
    let (tx, _) = tokio::sync::broadcast::channel(4);
    let mut svc = Service::new(
        store,
        cg,
        OWNER_TOKEN,
        dir.path().into(),
        Default::default(),
        tx,
        Default::default(),
    );
    svc.mandates = Err("HELIUS_API_KEY not set".into());
    let v = svc.mandate_view().await.ok().unwrap();
    assert_eq!(v["configured"], false);
    assert_eq!(v["reason"], "HELIUS_API_KEY not set");
    let req: mb_service::mandate::TxRequest =
        serde_json::from_value(json!({"action": "revoke", "owner": t_owner()})).unwrap();
    assert!(matches!(
        svc.mandate_tx(mb_service::Caller::Owner, req).await,
        Err(mb_service::ServiceError::Conflict(_))
    ));
}

fn t_owner() -> String {
    Address::new_from_array([11; 32]).to_string()
}

/// The owner changes the exit reserve: written into the signer's mandate
/// file (nothing else in it changes) and the signer reloads; the same value
/// again changes nothing.
#[tokio::test]
async fn the_exit_reserve_goes_into_the_signers_mandate() {
    let t = setup(true).await;
    let mut m = Mandate::c2_default();
    m.session_key = Some(t.session);
    std::fs::write(&t.mandate_file, m.to_json()).unwrap();
    let r = t.mandates.apply_exit_reserve(100_000_000).await;
    assert_eq!(
        (r["written"].clone(), r["reloaded"].clone()),
        (json!(true), json!(true)),
        "{r}"
    );
    assert!(t.ops().contains(&"reload".to_string()));
    let written = Mandate::from_json(&std::fs::read_to_string(&t.mandate_file).unwrap()).unwrap();
    assert_eq!(written.exit_reserve_lamports, 100_000_000);
    m.exit_reserve_lamports = 100_000_000;
    assert_eq!(written, m, "nothing else changed");
    let again = t.mandates.apply_exit_reserve(100_000_000).await;
    assert_eq!(again["written"], false);
}

/// The public view read while the signer reloads a new exit reserve isn't
/// kept: once the change is made, the view shows the reloaded mandate, not
/// the old one for another ten seconds (review F18 of the re-review).
#[tokio::test]
async fn the_view_after_an_owner_change_shows_the_reloaded_mandate() {
    let t = setup(false).await;
    let mut m = Mandate::c2_default();
    m.session_key = Some(t.session);
    m.exit_reserve_lamports = 60_000_000;
    std::fs::write(&t.mandate_file, m.to_json()).unwrap();
    let _signer = slow_reload_signer(
        &t.dir.path().join("signer.sock"),
        t.session,
        t.mandate_file.clone(),
        Duration::from_millis(800),
    );
    let reserve = |v: &Value| v["signer"]["mandate"]["exit_reserve_lamports"].as_u64();
    assert_eq!(reserve(&t.get().await), Some(60_000_000));
    let mandates = t.mandates.clone();
    let change = tokio::spawn(async move { mandates.apply_exit_reserve(90_000_000).await });
    // While the signer reloads, a reader sees (and may cache) the old one.
    tokio::time::sleep(Duration::from_millis(300)).await;
    assert_eq!(reserve(&t.get().await), Some(60_000_000));
    let r = change.await.unwrap();
    assert_eq!(r["reloaded"], true, "{r}");
    assert_eq!(
        reserve(&t.get().await),
        Some(90_000_000),
        "the reloaded mandate, not a view cached before it"
    );
}

/// The devnet run against a fake cluster: the signer's devnet Swig
/// mandate, the faucet for the session key's fees, the round trip signed
/// by the signer and confirmed, an expired transaction refused and
/// reported not landed, the wallet reconciled. Without a Swig mandate it
/// stops at the first step and says what to do.
#[tokio::test]
async fn the_devnet_run_goes_through_the_live_path() {
    let t = setup(true).await;
    // No mandate yet.
    let v = mb_service::devnet::run(&t.mandates).await;
    assert_eq!(v["pass"], false);
    assert_eq!(v["steps"][0]["step"], "signer");
    assert!(
        v["steps"][0]["detail"]
            .as_str()
            .unwrap()
            .contains("create it on devnet"),
        "{v}"
    );
    // The mandate created on devnet: the signer's file names the wallet.
    let config = Address::new_from_array([21; 32]);
    let (wallet, _) = mb_swig::ix::wallet_address(&config);
    let mut m = Mandate::c2_default();
    m.mode = mb_swig::mandate::Mode::Swig;
    m.swig = Some(config);
    m.wallet = Some(wallet);
    m.role_id = Some(1);
    m.session_key = Some(t.session);
    std::fs::write(&t.mandate_file, m.to_json()).unwrap();
    t.sol.set_account_lamports(
        &wallet.to_string(),
        "11111111111111111111111111111111",
        vec![],
        200_000_000,
    );
    t.sol.set_auto_land(true);
    let v = mb_service::devnet::run(&t.mandates).await;
    assert_eq!(v["pass"], true, "{v:#}");
    let names: Vec<&str> = v["steps"]
        .as_array()
        .unwrap()
        .iter()
        .map(|s| s["step"].as_str().unwrap())
        .collect();
    assert_eq!(
        names,
        [
            "signer",
            "fees",
            "wallet",
            "round_trip",
            "expiry",
            "reconciliation"
        ]
    );
    assert_eq!(
        t.sol.calls("requestAirdrop").len(),
        1,
        "the faucet paid fees"
    );
    // One transaction went out (the expired one was refused); it is the
    // signer's, paid by the session key, through the Swig program.
    let sent = t.sol.sent();
    assert_eq!(sent.len(), 1);
    let tx = mb_chain::tx_from_base64(&sent[0]).unwrap();
    assert_eq!(v["signature"], tx.signatures[0].to_string());
    let keys = tx.message.static_account_keys();
    assert_eq!(keys[0], t.session);
    assert!(keys.iter().any(|k| k.to_string() == SWIG));
    assert_eq!(
        t.ops().iter().filter(|o| *o == "sign").count(),
        2,
        "the round trip and the expired one"
    );
    // A wallet below the wrap: stops at the wallet step.
    t.sol.set_account_lamports(
        &wallet.to_string(),
        "11111111111111111111111111111111",
        vec![],
        1_000,
    );
    let v = mb_service::devnet::run(&t.mandates).await;
    assert_eq!(v["pass"], false);
    assert_eq!(v["steps"][2]["step"], "wallet");
    assert_eq!(v["steps"][2]["pass"], false);
}

/// `GET /api/mandate` is public: its chain read is reused for a few seconds
/// and shared by everyone asking at once; an owner action forgets it.
#[tokio::test]
async fn the_public_view_reads_the_chain_once_for_many_askers() {
    let t = setup(true).await;
    let config = Address::new_from_array([21; 32]).to_string();
    let wallet = Address::new_from_array([22; 32]).to_string();
    std::fs::create_dir_all(t.dir.path().join("mandate")).unwrap();
    std::fs::write(
        t.dir.path().join("mandate/devnet.json"),
        json!({"schema": "mb-mandate-state/1", "config": config, "wallet": wallet}).to_string(),
    )
    .unwrap();
    t.put_config(&config, None);
    let reads = || t.sol.calls("getMultipleAccounts").len();
    let before = reads();
    let views = futures_util::future::join_all((0..20).map(|_| t.get())).await;
    assert!(views.iter().all(|v| v["swig"]["config"] == config.as_str()));
    assert_eq!(reads() - before, 1, "one chain read for twenty askers");
    t.get().await;
    assert_eq!(reads() - before, 1, "reused");
    // An owner action (here a new exit reserve) forgets it.
    t.mandates.apply_exit_reserve(70_000_000).await;
    let n = reads();
    t.get().await;
    assert!(reads() > n, "read again after the owner's action");
}

//! The Founder Badge's routes end to end: `GET /api/community/badge`,
//! `POST /api/community/badge/claim` and `/sent`, against
//! `mb_fakes::FakeSolana` holding accounts copied from LiteSVM
//! (`badge_world`), where every claim the API returns is signed by the
//! holder and run for real before it lands in the fake (auto-land) and is
//! reported. Each test makes its own database on the server
//! `MB_TEST_DATABASE_URL` names (dropped after) and is skipped without it.

use std::sync::{Arc, RwLock};
use std::time::Duration;

use badge_world::{PRICE_RAW, UNIT, World as Svm, amount};
use mb_chain::{Address, Signature};
use mb_fakes::FakeSolana;
use mb_perceive::coingecko::CoinGecko;
use mb_perceive::{Governor, GovernorConfig};
use mb_service::community::badge::{self, BadgeConfig};
use mb_service::community::http::router_with;
use mb_service::community::{Community, Config, Network, TOKEN_2022, parse_exclude};
use mb_service::{Service, Status};
use mb_store::Store;
use serde_json::{Value, json};
use solana_keypair::Keypair;
use solana_signer::Signer;
use sqlx::Connection;

mod badge_world;

const OWNER: &str = "owner-token-for-badge-tests-0123456789abcdef";
const ORIGIN: &str = "http://localhost:4361";
const LVBH: u64 = 4242;

// ---- a database of its own ----

struct Db {
    admin: String,
    name: String,
    url: String,
}

impl Db {
    async fn new() -> Option<Db> {
        let base = std::env::var("MB_TEST_DATABASE_URL").ok()?;
        let n: u64 = rand::random();
        let name = format!("mb_pcb_{n:x}");
        let (head, _) = base.rsplit_once('/').expect("a database URL");
        let admin = format!("{head}/postgres");
        let mut conn = sqlx::PgConnection::connect(&admin).await.unwrap();
        sqlx::query(sqlx::AssertSqlSafe(format!("CREATE DATABASE {name}")))
            .execute(&mut conn)
            .await
            .unwrap();
        Some(Db {
            url: format!("{head}/{name}"),
            admin,
            name,
        })
    }
}

impl Drop for Db {
    fn drop(&mut self) {
        let (admin, name) = (self.admin.clone(), self.name.clone());
        let _ = std::thread::spawn(move || {
            let rt = tokio::runtime::Builder::new_current_thread()
                .enable_all()
                .build()
                .unwrap();
            rt.block_on(async {
                if let Ok(mut conn) = sqlx::PgConnection::connect(&admin).await {
                    let _ = sqlx::query(sqlx::AssertSqlSafe(format!(
                        "DROP DATABASE IF EXISTS {name} WITH (FORCE)"
                    )))
                    .execute(&mut conn)
                    .await;
                }
            })
        })
        .join();
    }
}

// ---- the site ----

struct Site {
    svc: Service,
    c: Arc<Community>,
    fake: FakeSolana,
    svm: Svm,
    url: String,
    http: reqwest::Client,
    _db: Db,
    _dir: tempfile::TempDir,
}

fn config(fake: &FakeSolana, svm: &Svm, dir: &std::path::Path) -> Config {
    let treasury = svm.treasury.pubkey().to_string();
    Config {
        mint: svm.token_mint.to_string(),
        network: Network::Devnet,
        tiers: vec![],
        rpc_url: fake.url.clone(),
        domain: "localhost:4361".into(),
        secret: b"0123456789abcdef0123456789abcdef".to_vec(),
        treasury: Some(treasury.clone()),
        exclude: parse_exclude(Some(&treasury), "").unwrap(),
        data_dir: dir.to_path_buf(),
        wallet_ttl: Duration::from_secs(30),
        pools_ttl: Duration::from_secs(600),
        rpc_backoff: Duration::from_millis(1),
    }
}

async fn serve(svc: Service, c: Option<Arc<Community>>) -> String {
    let app = router_with(svc, c);
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("http://{}", listener.local_addr().unwrap());
    tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
    url
}

/// The site with the badge on (or off: the community feature without it).
async fn site(badge_on: bool) -> Option<Site> {
    site_with(badge_on.then_some(100)).await
}

/// The site with the badge on and a supply of `supply`.
async fn site_supply(supply: u64) -> Option<Site> {
    site_with(Some(supply)).await
}

async fn site_with(supply: Option<u64>) -> Option<Site> {
    let db = Db::new().await?;
    let dir = tempfile::tempdir().unwrap();
    let st = Store::connect(&db.url, dir.path()).await.unwrap();
    st.migrate().await.unwrap();
    let gov = Arc::new(Governor::new(
        GovernorConfig {
            rpm: 10,
            daily_credits: 10.0,
            monthly_floor: 0.0,
        },
        0.0,
    ));
    let cg = CoinGecko::new("", gov, st.clone())
        .with_urls(Some("http://127.0.0.1:1"), Some("ws://127.0.0.1:1"));
    let (tx, _) = tokio::sync::broadcast::channel(16);
    let svc = Service::new(
        st,
        cg,
        OWNER,
        dir.path().to_path_buf(),
        Arc::new(RwLock::new(Status::default())),
        tx,
        Default::default(),
    );
    let svm = Svm::new();
    let fake = FakeSolana::start();
    fake.set_auto_land(true);
    let mut c = Community::new(config(&fake, &svm, dir.path()));
    if let Some(supply) = supply {
        let cfg = BadgeConfig::new(
            &svm.badge_mint.to_string(),
            svm.badge_key.insecure_clone(),
            badge_world::badge_meta(),
            100_000,
            supply,
        )
        .unwrap();
        c = c.with_badge(cfg);
    }
    let c = Arc::new(c);
    let url = serve(svc.clone(), Some(c.clone())).await;
    let s = Site {
        svc,
        c,
        fake,
        svm,
        url,
        http: reqwest::Client::new(),
        _db: db,
        _dir: dir,
    };
    s.mirror(&[s.svm.badge_mint, s.svm.token_mint, s.treasury_tokens()]);
    Some(s)
}

impl Site {
    fn treasury_tokens(&self) -> Address {
        self.svm.tokens_of(&self.svm.treasury.pubkey())
    }

    /// Copies accounts from LiteSVM into the fake (removed when gone).
    fn mirror(&self, keys: &[Address]) {
        for k in keys {
            match self.svm.svm.get_account(k) {
                Some(a) => self.fake.set_account_lamports(
                    &k.to_string(),
                    &a.owner.to_string(),
                    a.data,
                    a.lamports,
                ),
                None => self.fake.remove_account(&k.to_string()),
            }
        }
    }

    /// Everything a claim by `holder` reads or changes.
    fn mirror_holder(&self, holder: &Address) {
        self.mirror(&[
            self.svm.badge_mint,
            self.svm.token_mint,
            self.svm.tokens_of(holder),
            self.svm.badge_of(holder),
            self.treasury_tokens(),
        ]);
    }

    /// A holder with `whole` MATRIOSHKA in its token account, known to the fake.
    fn holder(&mut self, whole: u64) -> Keypair {
        let h = self.svm.holder(whole * UNIT);
        self.mirror_holder(&h.pubkey());
        h
    }

    async fn get(&self, path: &str) -> reqwest::Response {
        self.http
            .get(format!("{}{path}", self.url))
            .send()
            .await
            .unwrap()
    }

    async fn post(&self, path: &str, cookie: Option<&str>, body: Value) -> reqwest::Response {
        let mut r = self
            .http
            .post(format!("{}{path}", self.url))
            .header("origin", ORIGIN)
            .header("content-type", "application/json")
            .body(body.to_string());
        if let Some(c) = cookie {
            r = r.header("cookie", c);
        }
        r.send().await.unwrap()
    }

    async fn view(&self) -> Value {
        let r = self.get("/api/community/badge").await;
        assert_eq!(r.status(), 200);
        r.json().await.unwrap()
    }

    /// Signs in; the session cookie (`name=value`).
    async fn login(&self, kp: &Keypair) -> String {
        let wallet = kp.pubkey().to_string();
        let r = self
            .get(&format!("/api/community/nonce?wallet={wallet}"))
            .await;
        let v: Value = r.json().await.unwrap();
        let sig = kp.sign_message(v["message"].as_str().unwrap().as_bytes());
        let r = self
            .post(
                "/api/community/login",
                None,
                json!({"wallet": wallet, "signature": sig.to_string(), "nonce": v["nonce"]}),
            )
            .await;
        assert_eq!(r.status(), 200);
        let set = r.headers()["set-cookie"].to_str().unwrap().to_string();
        set.split(';').next().unwrap().to_string()
    }

    /// `POST /badge/claim` as `cookie`: (status, body).
    async fn ask(&self, cookie: &str) -> (u16, Value) {
        self.fake
            .set_blockhash(&self.svm.svm.latest_blockhash().to_string(), LVBH);
        let r = self
            .post("/api/community/badge/claim", Some(cookie), json!({}))
            .await;
        (r.status().as_u16(), r.json().await.unwrap())
    }

    /// The claim the API returned, signed by the holder's wallet.
    fn sign(&self, v: &Value, kp: &Keypair) -> mb_chain::VersionedTransaction {
        let mut t = mb_chain::tx_from_base64(v["tx"].as_str().unwrap()).unwrap();
        t.signatures[0] = kp.sign_message(&t.message.serialize());
        t
    }

    /// Runs a signed transaction in LiteSVM (it must succeed), copies the
    /// holder's accounts back, and lands it in the fake; its signature.
    async fn land(&mut self, t: mb_chain::VersionedTransaction, holder: &Address) -> String {
        self.svm
            .svm
            .send_transaction(t.clone())
            .unwrap_or_else(|e| panic!("{:?}\n{:#?}", e.err, e.meta.logs));
        self.mirror_holder(holder);
        self.send_to_fake(&t).await
    }

    async fn send_to_fake(&self, t: &mb_chain::VersionedTransaction) -> String {
        let r: Value = self
            .http
            .post(&self.fake.url)
            .json(
                &json!({"jsonrpc": "2.0", "id": 1, "method": "sendTransaction",
                "params": [mb_chain::tx_base64(t), {"encoding": "base64"}]}),
            )
            .send()
            .await
            .unwrap()
            .json()
            .await
            .unwrap();
        let sig = r["result"].as_str().unwrap().to_string();
        assert_eq!(sig, t.signatures[0].to_string());
        sig
    }

    async fn sent(&self, cookie: Option<&str>, signature: &str) -> (u16, Value) {
        let r = self
            .post(
                "/api/community/badge/sent",
                cookie,
                json!({"signature": signature}),
            )
            .await;
        (r.status().as_u16(), r.json().await.unwrap())
    }

    /// Signs in, asks for a claim, signs it, runs it and lands it, without
    /// reporting it: (cookie, signature).
    async fn claim_unreported(&mut self, kp: &Keypair) -> (String, String) {
        let cookie = self.login(kp).await;
        let (status, v) = self.ask(&cookie).await;
        assert_eq!(status, 200, "{v}");
        let t = self.sign(&v, kp);
        let sig = self.land(t, &kp.pubkey()).await;
        (cookie, sig)
    }
}

/// Off: the community feature without the badge, and without the feature at
/// all, both answer `{"enabled": false}`; claiming is not found.
#[tokio::test]
async fn the_badge_off_says_so() {
    let Some(mut s) = site(false).await else {
        return;
    };
    assert_eq!(s.view().await, json!({"enabled": false}));
    let h = s.holder(200_000);
    let cookie = s.login(&h).await;
    assert_eq!(s.ask(&cookie).await.0, 404);
    let sig = Signature::default().to_string();
    assert_eq!(s.sent(Some(&cookie), &sig).await.0, 404);
    let url = serve(s.svc.clone(), None).await;
    let v: Value = s
        .http
        .get(format!("{url}/api/community/badge"))
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    assert_eq!(v, json!({"enabled": false}));
}

/// On: the public view; claiming and reporting need a session and the
/// page's Origin.
#[tokio::test]
async fn the_view_is_public_and_claiming_needs_a_session() {
    let Some(mut s) = site(true).await else {
        return;
    };
    let v = s.view().await;
    assert_eq!(
        v,
        json!({
            "enabled": true,
            "name": "Matrioshka Founder Badge",
            "symbol": "FOUNDER",
            "mint": s.svm.badge_mint.to_string(),
            "price": 100_000,
            "price_raw": "100000000000",
            "decimals": 6,
            "treasury": s.svm.treasury.pubkey().to_string(),
            "image": "/badges/founder.png",
            "count": 0,
            "supply": 100,
            "claimed": 0,
            "held": 0,
            "left": 100,
            "founders": [],
        })
    );
    let r = s.post("/api/community/badge/claim", None, json!({})).await;
    assert_eq!(r.status(), 401);
    let sig = Signature::default().to_string();
    assert_eq!(s.sent(None, &sig).await.0, 401);
    // The Origin check comes first, as for a vote.
    let h = s.holder(200_000);
    let cookie = s.login(&h).await;
    let r = s
        .http
        .post(format!("{}/api/community/badge/claim", s.url))
        .header("origin", "https://evil.example")
        .header("content-type", "application/json")
        .header("cookie", &cookie)
        .body("{}")
        .send()
        .await
        .unwrap();
    assert_eq!(r.status(), 403);
    assert!(
        s.svm
            .svm
            .get_account(&s.svm.badge_of(&h.pubkey()))
            .is_none()
    );
}

/// A claim through the API: the brain's transaction (its signature filled,
/// the holder's empty), run for real, reported, recorded as founder 1;
/// reported again, the same; asked again, refused.
#[tokio::test]
async fn a_claim_is_built_signed_landed_and_recorded() {
    let Some(mut s) = site(true).await else {
        return;
    };
    let h = s.holder(250_000);
    let wallet = h.pubkey().to_string();
    let cookie = s.login(&h).await;
    let (status, v) = s.ask(&cookie).await;
    assert_eq!(status, 200, "{v}");
    assert_eq!(v["last_valid_block_height"], LVBH);
    let summary = v["summary"].as_str().unwrap();
    assert!(
        summary.contains("You send 100,000 MATRIOSHKA to the site's treasury"),
        "{summary}"
    );
    assert!(
        summary.contains("can't be transferred or sold"),
        "{summary}"
    );
    assert!(summary.contains("about 0.002 SOL"), "{summary}");
    let unsigned = mb_chain::tx_from_base64(v["tx"].as_str().unwrap()).unwrap();
    assert_eq!(unsigned.signatures.len(), 2);
    assert_eq!(unsigned.signatures[0], Signature::default());
    let keys = unsigned.message.static_account_keys();
    assert_eq!(keys[0], h.pubkey(), "the holder pays");
    assert_eq!(keys[1], s.svm.badge_key.pubkey());
    assert!(unsigned.signatures[1].verify(
        s.svm.badge_key.pubkey().as_ref(),
        &unsigned.message.serialize()
    ));

    let t = s.sign(&v, &h);
    let sig = s.land(t, &h.pubkey()).await;
    assert_eq!(
        s.svm.balances(&h.pubkey()),
        (150_000 * UNIT, PRICE_RAW, Some(1), 1)
    );
    assert_eq!(
        s.sent(Some(&cookie), &sig).await,
        (200, json!({"state": "recorded", "n": 1}))
    );
    assert_eq!(
        s.sent(Some(&cookie), &sig).await,
        (200, json!({"state": "recorded", "n": 1}))
    );
    let v = s.view().await;
    assert_eq!(v["count"], 1);
    let f = &v["founders"][0];
    assert_eq!(
        (
            f["n"].clone(),
            f["wallet"].as_str(),
            f["signature"].as_str()
        ),
        (json!(1), Some(wallet.as_str()), Some(sig.as_str()))
    );
    assert!(chrono::DateTime::parse_from_rfc3339(f["at"].as_str().unwrap()).is_ok());

    assert_eq!(
        s.ask(&cookie).await,
        (
            409,
            json!({"error": "This wallet already has its Founder Badge."})
        )
    );
}

/// A wallet holding the badge that was never recorded is refused too (the
/// chain says so), and so is a holder short of the price, in plain words.
#[tokio::test]
async fn an_existing_badge_and_a_short_balance_are_refused() {
    let Some(mut s) = site(true).await else {
        return;
    };
    // Claimed straight on chain, never reported.
    let h = s.holder(100_000);
    s.svm.svm.send_transaction(s.svm.claim(&h)).unwrap();
    s.mirror_holder(&h.pubkey());
    let cookie = s.login(&h).await;
    assert_eq!(
        s.ask(&cookie).await,
        (
            409,
            json!({"error": "This wallet already has its Founder Badge."})
        )
    );

    let short = s.holder(40_000);
    let cookie = s.login(&short).await;
    assert_eq!(
        s.ask(&cookie).await,
        (
            400,
            json!({"error": "This wallet holds 40,000 MATRIOSHKA outside staking; the badge needs 100,000."})
        )
    );
    assert!(s.fake.sent().is_empty());

    // Enough in all, but not in the wallet's main token account.
    let split = s.holder(0);
    let mut d = vec![0u8; 165];
    d[..32].copy_from_slice(&s.svm.token_mint.to_bytes());
    d[32..64].copy_from_slice(&split.pubkey().to_bytes());
    d[64..72].copy_from_slice(&(150_000 * UNIT).to_le_bytes());
    d[108] = 1;
    s.fake
        .set_account(&Keypair::new().pubkey().to_string(), TOKEN_2022, d);
    let cookie = s.login(&split).await;
    let (status, v) = s.ask(&cookie).await;
    assert_eq!(status, 400);
    assert!(
        v["error"]
            .as_str()
            .unwrap()
            .contains("isn't in its main token account"),
        "{v}"
    );
}

/// Founders are numbered by the slot their claim landed in, whatever order
/// the pages report them in.
#[tokio::test]
async fn founders_are_numbered_by_slot() {
    let Some(mut s) = site(true).await else {
        return;
    };
    let (a, b) = (s.holder(100_000), s.holder(120_000));
    let (ca, sa) = s.claim_unreported(&a).await;
    let (cb, sb) = s.claim_unreported(&b).await;
    // B reports first: founder 1 for now.
    assert_eq!(
        s.sent(Some(&cb), &sb).await,
        (200, json!({"state": "recorded", "n": 1}))
    );
    // A's landed earlier: A is founder 1 and B moves to 2.
    assert_eq!(
        s.sent(Some(&ca), &sa).await,
        (200, json!({"state": "recorded", "n": 1}))
    );
    let v = s.view().await;
    let order: Vec<(i64, String)> = v["founders"]
        .as_array()
        .unwrap()
        .iter()
        .map(|f| {
            (
                f["n"].as_i64().unwrap(),
                f["wallet"].as_str().unwrap().to_string(),
            )
        })
        .collect();
    assert_eq!(
        order,
        vec![(1, a.pubkey().to_string()), (2, b.pubkey().to_string())]
    );
    assert_eq!(v["count"], 2);
}

/// (supply, claimed, held, left) as the view gives them.
async fn supply_of(s: &Site) -> (Value, Value, Value, Value) {
    let v = s.view().await;
    (
        v["supply"].clone(),
        v["claimed"].clone(),
        v["held"].clone(),
        v["left"].clone(),
    )
}

/// The supply: a signed claim holds its wallet's place for five minutes (a
/// wallet asking again keeps one place, not two), a third wallet is told to
/// wait while the places are held, an unsent claim's place comes free when
/// its hold runs out, and once the supply is claimed every claim is refused.
#[tokio::test]
async fn the_supply_caps_claims_and_holds_places() {
    let Some(mut s) = site_supply(2).await else {
        return;
    };
    let t0 = chrono::Utc::now();
    s.c.set_now(Some(t0));
    assert_eq!(
        supply_of(&s).await,
        (json!(2), json!(0), json!(0), json!(2))
    );
    let (a, b, c) = (s.holder(100_000), s.holder(100_000), s.holder(100_000));
    let (ca, cb, cc) = (s.login(&a).await, s.login(&b).await, s.login(&c).await);

    // A asks twice: one place held.
    assert_eq!(s.ask(&ca).await.0, 200);
    assert_eq!(s.ask(&ca).await.0, 200);
    assert_eq!(
        supply_of(&s).await,
        (json!(2), json!(0), json!(1), json!(1))
    );

    // Two minutes on, B asks: both places held, C waits.
    s.c.set_now(Some(t0 + chrono::Duration::seconds(120)));
    let (status, vb) = s.ask(&cb).await;
    assert_eq!(status, 200, "{vb}");
    assert_eq!(
        supply_of(&s).await,
        (json!(2), json!(0), json!(2), json!(0))
    );
    let wait = (
        409,
        json!({"error": "The last Founder Badges are being claimed right now. A claim that isn't sent frees its badge within 5 minutes; try again then."}),
    );
    assert_eq!(s.ask(&cc).await, wait);

    // A never sends its claim: five minutes after it asked, its place is free
    // (B's still held) and C gets it.
    s.c.set_now(Some(t0 + chrono::Duration::seconds(301)));
    assert_eq!(
        supply_of(&s).await,
        (json!(2), json!(0), json!(1), json!(1))
    );
    let (status, vc) = s.ask(&cc).await;
    assert_eq!(status, 200, "{vc}");
    assert_eq!(s.ask(&ca).await, wait);

    // C and B send theirs: both recorded, nothing held, nothing left.
    let t = s.sign(&vc, &c);
    let sig = s.land(t, &c.pubkey()).await;
    assert_eq!(s.sent(Some(&cc), &sig).await.0, 200);
    assert_eq!(
        supply_of(&s).await,
        (json!(2), json!(1), json!(1), json!(0))
    );
    let t = s.sign(&vb, &b);
    let sig = s.land(t, &b.pubkey()).await;
    assert_eq!(s.sent(Some(&cb), &sig).await.0, 200);
    assert_eq!(
        supply_of(&s).await,
        (json!(2), json!(2), json!(0), json!(0))
    );
    assert_eq!(badge_world::supply(&s.svm.svm, &s.svm.badge_mint), 2);

    // Sold out, for A and for anyone new, even with every hold run out.
    let sold = (
        409,
        json!({"error": "All 2 Founder Badges have been claimed."}),
    );
    assert_eq!(s.ask(&ca).await, sold);
    s.c.set_now(Some(t0 + chrono::Duration::hours(2)));
    let d = s.holder(500_000);
    let cd = s.login(&d).await;
    assert_eq!(s.ask(&cd).await, sold);
}

/// Badges minted on chain count toward the supply even when nobody reported
/// them, and a mint whose authority was removed (minting closed) is refused.
#[tokio::test]
async fn minted_badges_count_and_closed_minting_is_refused() {
    let Some(mut s) = site_supply(2).await else {
        return;
    };
    for _ in 0..2 {
        let h = s.holder(100_000);
        s.svm.svm.send_transaction(s.svm.claim(&h)).unwrap();
        s.mirror_holder(&h.pubkey());
    }
    let late = s.holder(300_000);
    let cookie = s.login(&late).await;
    assert_eq!(
        s.ask(&cookie).await,
        (
            409,
            json!({"error": "All 2 Founder Badges have been claimed."})
        )
    );
    assert!(s.fake.sent().is_empty());

    // Minting closed before the supply was reached: nothing is signed.
    let Some(mut s) = site_supply(5).await else {
        return;
    };
    let close = badge_world::tx(
        &s.svm.svm,
        &s.svm.treasury.pubkey(),
        &[badge::remove_mint_authority(
            &s.svm.badge_mint,
            &s.svm.badge_key.pubkey(),
        )],
        &[&s.svm.treasury, &s.svm.badge_key],
    );
    s.svm.svm.send_transaction(close).unwrap();
    s.mirror(&[s.svm.badge_mint]);
    let h = s.holder(100_000);
    let cookie = s.login(&h).await;
    assert_eq!(
        s.ask(&cookie).await,
        (
            409,
            json!({"error": "The Founder Badge can't be claimed right now."})
        )
    );
}

/// `/sent` refuses what isn't this wallet's claim, waits for one not landed
/// yet, and says when one failed.
#[tokio::test]
async fn sent_refuses_foreign_transactions() {
    let Some(mut s) = site(true).await else {
        return;
    };
    let not_ours =
        json!({"error": "That transaction isn't a Founder Badge claim for this wallet."});
    let (a, b) = (s.holder(100_000), s.holder(100_010));
    let (ca, sa) = s.claim_unreported(&a).await;
    let cb = s.login(&b).await;
    // A's claim reported by B: before and after A's is recorded.
    assert_eq!(s.sent(Some(&cb), &sa).await, (400, not_ours.clone()));
    assert_eq!(s.sent(Some(&ca), &sa).await.0, 200);
    assert_eq!(s.sent(Some(&cb), &sa).await, (400, not_ours.clone()));
    // A plain transfer from B: no badge in it.
    let ix = badge::transfer_checked(
        &s.svm.tokens_of(&b.pubkey()),
        &s.svm.token_mint,
        &s.treasury_tokens(),
        &b.pubkey(),
        5 * UNIT,
        6,
    );
    let t = badge_world::tx(&s.svm.svm, &b.pubkey(), &[ix], &[&b]);
    let plain = s.land(t, &b.pubkey()).await;
    assert_eq!(s.sent(Some(&cb), &plain).await, (400, not_ours.clone()));
    // Not landed yet.
    let unknown = Keypair::new().sign_message(b"not sent").to_string();
    assert_eq!(
        s.sent(Some(&cb), &unknown).await,
        (200, json!({"state": "pending"}))
    );
    // Not a signature at all.
    assert_eq!(s.sent(Some(&cb), "nope").await.0, 400);
    // B's claim landed with an error (here: the chain said so).
    s.fake
        .set_blockhash(&s.svm.svm.latest_blockhash().to_string(), LVBH);
    let (_, v) = s.ask(&cb).await;
    let t = s.sign(&v, &b);
    let failed_sig = t.signatures[0].to_string();
    let mut j =
        mb_fakes::solana::transaction_json(&mb_chain::tx_base64(&t), s.fake.slot(), 1_800_000_000)
            .unwrap();
    j["meta"]["err"] = json!({"InstructionError": [2, {"Custom": 1}]});
    s.fake.set_transaction(&failed_sig, j);
    assert_eq!(
        s.sent(Some(&cb), &failed_sig).await,
        (200, json!({"state": "failed"}))
    );
    assert_eq!(s.view().await["count"], 1);
}

/// A claim whose page never reported it is found among the badge mint's
/// transactions: from `GET /badge` (in the background), and by a later
/// pass that reads only what is newer. The mint's creation and a failed
/// transaction are passed over.
#[tokio::test]
async fn reconcile_records_unreported_claims() {
    let Some(mut s) = site(true).await else {
        return;
    };
    let mint = s.svm.badge_mint.to_string();
    let created = s.svm.created.signatures[0].to_string();
    s.fake.set_transaction(
        &created,
        mb_fakes::solana::transaction_json(&mb_chain::tx_base64(&s.svm.created), 1, 1_799_000_000)
            .unwrap(),
    );
    let c = s.holder(100_000);
    let (_, sc) = s.claim_unreported(&c).await;
    let entry = |sig: &str, err: Value| json!({"signature": sig, "slot": 1, "err": err, "blockTime": null, "confirmationStatus": "confirmed"});
    s.fake.set_signatures(
        &mint,
        vec![
            entry(&sc, Value::Null),
            entry(
                &Keypair::new().sign_message(b"x").to_string(),
                json!({"InstructionError": [2, {"Custom": 1}]}),
            ),
            entry(&created, Value::Null),
        ],
    );
    let mut v = json!({});
    for _ in 0..100 {
        tokio::time::sleep(Duration::from_millis(50)).await;
        v = s.view().await;
        if v["count"] == 1 {
            break;
        }
    }
    assert_eq!(v["count"], 1, "{v}");
    assert_eq!(v["founders"][0]["wallet"], c.pubkey().to_string());
    assert_eq!(v["founders"][0]["signature"], sc);
    assert_eq!(badge::reconcile(&s.svc.store, &s.c).await.unwrap(), 0);

    // Another, newer: the next pass reads down to the last one it saw.
    let d = s.holder(130_000);
    let (_, sd) = s.claim_unreported(&d).await;
    let calls_before = s.fake.calls("getTransaction").len();
    s.fake.set_signatures(
        &mint,
        vec![
            entry(&sd, Value::Null),
            entry(&sc, Value::Null),
            entry(&created, Value::Null),
        ],
    );
    assert_eq!(badge::reconcile(&s.svc.store, &s.c).await.unwrap(), 1);
    assert_eq!(
        s.fake.calls("getTransaction").len(),
        calls_before + 1,
        "only the new one read"
    );
    let v = s.view().await;
    assert_eq!(v["count"], 2);
    assert_eq!(v["founders"][1]["wallet"], d.pubkey().to_string());
    // Reported afterwards by its page: already recorded, same number.
    let cd = s.login(&d).await;
    assert_eq!(
        s.sent(Some(&cd), &sd).await,
        (200, json!({"state": "recorded", "n": 2}))
    );
    assert_eq!(amount(&s.svm.svm, &s.svm.badge_of(&d.pubkey())), Some(1));
}

/// What the fake's `getTransaction` returns for `signature` now.
async fn indexed(s: &Site, signature: &str) -> Value {
    let params = json!([signature, {"encoding": "json",
                                    "maxSupportedTransactionVersion": mb_types::MAX_TX_VERSION}]);
    let r: Value = s
        .http
        .post(&s.fake.url)
        .json(&json!({"jsonrpc": "2.0", "id": 1, "method": "getTransaction", "params": params}))
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    r["result"].clone()
}

fn listed(sig: &str) -> Value {
    json!({"signature": sig, "slot": 1, "err": null, "blockTime": null, "confirmationStatus": "confirmed"})
}

/// A claim the RPC lists but can't return yet (it hasn't indexed the
/// transaction) stops the pass there, so the newer claim after it waits
/// too; once it can be read, the next pass records both, in order.
#[tokio::test]
async fn reconcile_waits_for_a_claim_not_indexed_yet() {
    let Some(mut s) = site(true).await else {
        return;
    };
    let mint = s.svm.badge_mint.to_string();
    let created = s.svm.created.signatures[0].to_string();
    s.fake.set_transaction(
        &created,
        mb_fakes::solana::transaction_json(&mb_chain::tx_base64(&s.svm.created), 1, 1_799_000_000)
            .unwrap(),
    );
    let (a, b) = (s.holder(100_000), s.holder(120_000));
    let (_, sa) = s.claim_unreported(&a).await;
    let (_, sb) = s.claim_unreported(&b).await;
    let ta = indexed(&s, &sa).await;
    assert!(!ta.is_null());
    s.fake.set_transaction(&sa, Value::Null);
    s.fake
        .set_signatures(&mint, vec![listed(&sb), listed(&sa), listed(&created)]);

    assert_eq!(badge::reconcile(&s.svc.store, &s.c).await.unwrap(), 0);
    assert_eq!(s.view().await["count"], 0);

    // Indexed now: the next pass reads it again, and the one after it.
    s.fake.set_transaction(&sa, ta);
    assert_eq!(badge::reconcile(&s.svc.store, &s.c).await.unwrap(), 2);
    let v = s.view().await;
    assert_eq!(v["count"], 2, "{v}");
    assert_eq!(v["founders"][0]["wallet"], a.pubkey().to_string());
    assert_eq!(v["founders"][0]["signature"], sa);
    assert_eq!(v["founders"][1]["wallet"], b.pubkey().to_string());
    // Done: the next pass reads nothing it has already handled.
    let calls = s.fake.calls("getTransaction").len();
    assert_eq!(badge::reconcile(&s.svc.store, &s.c).await.unwrap(), 0);
    assert_eq!(s.fake.calls("getTransaction").len(), calls);
}

/// Someone else's version-1 transaction (SIMD-0385) among the mint's: read
/// (a node refuses it to a request asking for less, which used to stop
/// every pass there, so no claim after it was ever recorded), not a claim,
/// passed over, and the claim after it recorded. Reported by a page as a
/// claim, it is refused as not one.
#[tokio::test]
async fn reconcile_reads_past_a_version_1_transaction() {
    let Some(mut s) = site(true).await else {
        return;
    };
    let mint = s.svm.badge_mint.to_string();
    let other = mb_fakes::fixtures::V1_SIGNATURE;
    s.fake
        .set_transaction(other, mb_fakes::fixtures::v1_transaction());
    let a = s.holder(100_000);
    let (ca, sa) = s.claim_unreported(&a).await;
    s.fake
        .set_signatures(&mint, vec![listed(&sa), listed(other)]);
    assert_eq!(badge::reconcile(&s.svc.store, &s.c).await.unwrap(), 1);
    let v = s.view().await;
    assert_eq!(v["count"], 1, "{v}");
    assert_eq!(v["founders"][0]["signature"], sa);
    for p in s.fake.calls("getTransaction") {
        assert_eq!(
            p[1]["maxSupportedTransactionVersion"],
            mb_types::MAX_TX_VERSION
        );
    }
    let (status, body) = s.sent(Some(&ca), other).await;
    assert_eq!(status, 400, "{body}");
    let calls = s.fake.calls("getTransaction").len();
    assert_eq!(badge::reconcile(&s.svc.store, &s.c).await.unwrap(), 0);
    assert_eq!(s.fake.calls("getTransaction").len(), calls, "past it now");
}

/// A listed transaction that never becomes readable holds the pass for
/// `RECONCILE_TRIES` passes, then is passed over, so the claims after it
/// are still recorded and later passes start past it.
#[tokio::test]
async fn reconcile_passes_over_a_transaction_that_never_appears() {
    let Some(mut s) = site(true).await else {
        return;
    };
    let mint = s.svm.badge_mint.to_string();
    let ghost = Keypair::new().sign_message(b"never indexed").to_string();
    let a = s.holder(100_000);
    let (_, sa) = s.claim_unreported(&a).await;
    s.fake
        .set_signatures(&mint, vec![listed(&sa), listed(&ghost)]);
    for pass in 1..badge::RECONCILE_TRIES {
        assert_eq!(
            badge::reconcile(&s.svc.store, &s.c).await.unwrap(),
            0,
            "pass {pass} waits for it"
        );
    }
    assert_eq!(badge::reconcile(&s.svc.store, &s.c).await.unwrap(), 1);
    let v = s.view().await;
    assert_eq!(v["count"], 1, "{v}");
    assert_eq!(v["founders"][0]["signature"], sa);
    let calls = s.fake.calls("getTransaction").len();
    assert_eq!(badge::reconcile(&s.svc.store, &s.c).await.unwrap(), 0);
    assert_eq!(s.fake.calls("getTransaction").len(), calls, "past it now");
}

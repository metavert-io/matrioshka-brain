//! Wallet Forensics' whole-life reports (docs/ownership-2.md §7c, migration
//! 9049) against a real database and scripted Solana answers: the
//! community's own coin first and again once it's due, then coins holders
//! asked for, then the run's; every call paid for from its own allowance,
//! the tape's day and (automatic ones) never the requests' reserve; a read
//! cut short makes no report; what each caller is given.
//!
//! Needs `MB_TEST_DATABASE_URL` (skipped without it).

use std::sync::{Arc, RwLock};
use std::time::Duration;

use chrono::{DateTime, Duration as Span, TimeZone, Utc};
use mb_perceive::coingecko::CoinGecko;
use mb_perceive::{Governor, GovernorConfig};
use mb_service::community::forensics::life::{job, serve};
use mb_service::community::forensics::paths::{SOL_MINT, off_curve};
use mb_service::community::forensics::serve::{Gate, Miss};
use mb_service::community::live::{Reader, Script, Source};
use mb_service::community::{Community, Config, Network, check, parse_exclude};
use mb_service::{Service, Status};
use mb_store::Store;
use mb_store::community_forensics_life as store;
use mb_types::Pubkey;
use serde_json::{Value, json};
use sqlx::Connection;

const SUPPLY: u64 = 1_000_000_000_000_000;

fn now0() -> DateTime<Utc> {
    Utc.with_ymd_and_hms(2026, 12, 20, 12, 0, 0).unwrap()
}

/// A wallet of its own (on the curve), always the same for `n`.
fn w(n: u8) -> String {
    use sha2::{Digest, Sha256};
    (0u32..)
        .map(|i| {
            let h: [u8; 32] = Sha256::digest([&[n][..], &i.to_le_bytes()].concat()).into();
            Pubkey::new(h).to_string()
        })
        .find(|a| !off_curve(a))
        .unwrap()
}

struct Db {
    admin: String,
    name: String,
    url: String,
}

impl Db {
    async fn new() -> Option<Db> {
        let base = std::env::var("MB_TEST_DATABASE_URL").ok()?;
        let n: u64 = rand::random();
        let name = format!("mb_life_{n:x}");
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

struct World {
    svc: Service,
    c: Arc<Community>,
    s: Arc<Script>,
    own: String,
    _db: Db,
    _dir: tempfile::TempDir,
}

async fn world() -> Option<World> {
    let db = Db::new().await?;
    let dir = tempfile::tempdir().unwrap();
    let st = Store::connect(&db.url, dir.path()).await.unwrap();
    st.migrate().await.unwrap();
    let gov = Arc::new(Governor::new(
        GovernorConfig {
            rpm: 600,
            daily_credits: 1000.0,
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
        "owner-token-for-life-tests-0123456789",
        dir.path().to_path_buf(),
        Arc::new(RwLock::new(Status::default())),
        tx,
        Default::default(),
    );
    let own = Pubkey::new([200; 32]).to_string();
    let c = Arc::new(Community::new(Config {
        mint: own.clone(),
        network: Network::Mainnet,
        tiers: vec![],
        rpc_url: "http://127.0.0.1:1".into(),
        domain: "localhost:4361".into(),
        secret: b"0123456789abcdef0123456789abcdef".to_vec(),
        treasury: None,
        exclude: parse_exclude(None, "").unwrap(),
        data_dir: dir.path().to_path_buf(),
        wallet_ttl: Duration::from_secs(30),
        pools_ttl: Duration::from_secs(600),
        rpc_backoff: Duration::from_millis(1),
    }));
    c.set_now(Some(now0()));
    let s = Arc::new(Script::default());
    c.check.set_reader(Reader::new(
        Source::Script(s.clone()),
        svc.store.pg.clone(),
        1_000_000,
    ));
    let w = World {
        svc,
        c,
        s,
        own,
        _db: db,
        _dir: dir,
    };
    w.set("on", json!(true)).await;
    Some(w)
}

fn row(sig: &str, from: &str, to: &str, mint: &str, amount: u64, at: i64) -> Value {
    json!({"signature": sig, "slot": at, "blockTime": at, "fromUserAccount": from, "toUserAccount": to,
           "mint": mint, "amount": amount.to_string(), "innerInstructionIdx": 0})
}

/// The transaction itself: `from` signs, both token balances change.
fn tx(from: &str, to: &str, mint: &str, amount: u64) -> Value {
    let bal = |o: &str, n: u64| json!({"owner": o, "mint": mint, "uiTokenAmount": {"amount": n.to_string(), "decimals": 6}});
    json!({"slot": 1, "blockTime": 1, "version": 0,
           "transaction": {"message": {"header": {"numRequiredSignatures": 1}, "accountKeys": [from, to]}, "signatures": []},
           "meta": {"err": null, "fee": 5000, "preBalances": [9, 9], "postBalances": [9, 9],
                    "preTokenBalances": [bal(from, amount), bal(to, 0)],
                    "postTokenBalances": [bal(from, 0), bal(to, amount)]}})
}

impl World {
    fn pg(&self) -> &sqlx::PgPool {
        &self.svc.store.pg
    }

    async fn set(&self, key: &str, v: Value) {
        mb_store::mind::set_setting(self.pg(), &format!("community.wallets.{key}"), &v, "test")
            .await
            .unwrap();
    }

    async fn pass(&self, at: DateTime<Utc>) -> anyhow::Result<Option<String>> {
        job::pass(&self.svc, &self.c, at).await
    }

    async fn spent(&self, kind: &'static str) -> i64 {
        mb_store::community_narratives::outside_count(self.pg(), now0().date_naive(), kind)
            .await
            .unwrap()
    }

    async fn graduate(&self, mint: &str, pool: &str, at: DateTime<Utc>) {
        sqlx::query(
            "INSERT INTO community_graduations (pool, mint, signature, slot, graduated_at, base_raw, quote_raw,
                 base_vault, quote_vault, lp_mint) VALUES ($1, $2, $3, 1, $4, 0, 0, 'bv', 'qv', 'lp')",
        )
        .bind(pool)
        .bind(mint)
        .bind(format!("sig-{pool}"))
        .bind(at)
        .execute(self.pg())
        .await
        .unwrap();
    }

    async fn ask_for(&self, mint: &str, wallet: &str) {
        sqlx::query("INSERT INTO community_wallet_requests (mint, day, wallet, requested_at) VALUES ($1, $3::date, $2, $3)")
            .bind(mint)
            .bind(wallet)
            .bind(now0())
            .execute(self.pg())
            .await
            .unwrap();
    }

    /// A coin: `a` bought 5% and sent 2% to `b`; both hold.
    fn coin(&self, mint: &str, pool: &str, a: &str, b: &str) {
        let t = now0().timestamp() - 40_000;
        let (n, m) = (SUPPLY / 20, SUPPLY / 50);
        let (buy, sent) = (
            format!("buy-{}", &mint[..8]),
            format!("sent-{}", &mint[..8]),
        );
        let page = |rows: Vec<Value>| json!({"data": rows, "paginationToken": null});
        self.s.answer(
            "getTokenSupply",
            mint,
            json!({"value": {"amount": SUPPLY.to_string(), "decimals": 6}}),
        );
        self.s.answer(
            "getTransfersByAddress",
            pool,
            page(vec![row(&buy, pool, a, mint, n, t)]),
        );
        self.s.answer(
            "getTokenLargestAccounts",
            mint,
            json!({"value": [{"address": format!("{mint}-1"), "amount": (n - m).to_string()},
                             {"address": format!("{mint}-2"), "amount": m.to_string()}]}),
        );
        let owner = |o: &str| json!({"data": {"parsed": {"info": {"owner": o}}}});
        self.s.answer(
            "getMultipleAccounts",
            &json!([format!("{mint}-1"), format!("{mint}-2")]).to_string(),
            json!({"value": [owner(a), owner(b)]}),
        );
        // Everything else asked about: an ordinary wallet.
        let wallet = json!({"owner": "11111111111111111111111111111111", "executable": false});
        self.s.answer(
            "getMultipleAccounts",
            "",
            json!({"value": vec![wallet; 100]}),
        );
        for x in [a, b] {
            self.s.answer(
                "getTransfersByAddress",
                x,
                page(vec![
                    row(&buy, pool, a, mint, n, t),
                    row(&sent, a, b, mint, m, t + 60),
                ]),
            );
        }
        self.s
            .answer("getTokenAccountsByOwner", "", json!({"value": []}));
        self.s.answer("getSignaturesForAddress", "", json!([]));
        self.s.answer("getTransaction", &buy, tx(pool, a, mint, n));
        self.s.answer("getTransaction", &sent, tx(a, b, mint, m));
    }

    async fn life(&self, mint: &str, g: &Gate) -> Result<Value, Miss> {
        serve::life(self.pg(), &self.c, mint, g).await
    }
}

fn not_found(r: Result<Value, Miss>) -> String {
    match r {
        Err(Miss::NotFound(m)) => m,
        r => panic!("{r:?}"),
    }
}

#[tokio::test]
async fn our_own_coin_first_then_the_asked_for_then_the_runs() {
    let Some(x) = world().await else { return };
    let own_pool = check::canonical_pool(&x.own).unwrap();
    let (a, b) = (w(1), w(2));
    x.coin(&x.own, &own_pool, &a, &b);
    x.set("project_wallets", json!([b])).await;
    // A coin a holder asked for, and one too young to be read.
    let (asked, young) = (w(10), w(11));
    x.coin(&asked, &w(12), &w(3), &w(4));
    x.graduate(&asked, &w(12), now0() - Span::hours(20)).await;
    x.graduate(&young, &w(13), now0() - Span::hours(2)).await;
    x.ask_for(&young, &a).await;
    x.ask_for(&asked, &a).await;

    let g = Gate::default();
    assert!(not_found(x.life(&x.own, &g).await).contains("is being made"));
    assert!(not_found(x.life(&asked, &g).await).contains("hasn't read"));
    assert!(matches!(x.life("nope", &g).await, Err(Miss::BadAddress)));

    assert_eq!(x.pass(now0()).await.unwrap(), Some(x.own.clone()));
    let v = x.life(&x.own, &g).await.unwrap();
    assert_eq!(
        (v["kind"].clone(), v["own"].clone()),
        (json!("life"), json!(true))
    );
    assert_eq!(v["read"]["unread"], json!(0), "{v}");
    let l = &v["links"][0];
    assert_eq!(
        (l["type"].clone(), l["channel"].clone(), l["tier"].clone()),
        (json!("sent"), json!("ownership"), json!("paper_trail"))
    );
    let f = &v["findings"][0];
    assert_eq!(f["kind"], json!("project_wallets"), "{v}");
    assert_eq!(f["pct"], json!(5.0));
    // Every transaction shown was read again by the brain.
    assert_eq!(f["checked"], json!(f["txs"].as_array().unwrap().len()));
    let labelled: Vec<&Value> = v["wallets"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|w| !w["label"].is_null())
        .collect();
    assert_eq!(labelled.len(), 1);
    // The coin's own pool is taken for the coin.
    let row = store::get(x.pg(), &x.own).await.unwrap().unwrap();
    assert_eq!(row.credits as i64, x.spent("wallets.life").await);
    assert_eq!(x.spent("wallets.credits").await, row.credits as i64);
    assert_eq!(x.spent("wallets.requested").await, row.credits as i64);

    // Next the coin asked for; the young one waits.
    assert_eq!(x.pass(now0()).await.unwrap(), Some(asked.clone()));
    let v = x.life(&asked, &g).await.unwrap();
    assert_eq!(
        (v["own"].clone(), v["findings"][0]["kind"].clone()),
        (json!(false), json!("linked_holders"))
    );
    assert_eq!(x.pass(now0()).await.unwrap(), None);
    // First SOL is kept: never read twice for the same wallet.
    let firsts = |s: &Script| {
        s.calls("getTransfersByAddress")
            .iter()
            .filter(|p| p[1]["mint"] == json!(SOL_MINT))
            .count()
    };
    let before = firsts(&x.s);
    assert_eq!(
        x.pass(now0() + Span::hours(13)).await.unwrap(),
        Some(x.own.clone()),
        "due again"
    );
    assert_eq!(firsts(&x.s), before);
    // Any report has a link of its own that keeps working: by the pool too.
    assert_eq!(
        x.life(&w(12), &g).await.map(|v| v["mint"].clone()).ok(),
        Some(json!(asked))
    );
}

#[tokio::test]
async fn the_five_questions_are_answered_and_older_reports_made_once_more() {
    let Some(x) = world().await else { return };
    let own_pool = check::canonical_pool(&x.own).unwrap();
    x.coin(&x.own, &own_pool, &w(1), &w(2));
    let (asked, other) = (w(10), w(14));
    x.coin(&asked, &w(12), &w(3), &w(4));
    x.graduate(&asked, &w(12), now0() - Span::hours(20)).await;
    x.graduate(&other, &w(15), now0() - Span::hours(30)).await;
    x.ask_for(&asked, &w(1)).await;
    // `asked` was created in the first transfer into its bonding curve; its
    // creator has another graduate, and one only guessed from a payer.
    let curve = check::bonding_curve(&asked).unwrap();
    let t = now0().timestamp() - 80_000;
    x.s.answer(
        "getTransfersByAddress",
        &curve,
        json!({"data": [row("made", "", &curve, &asked, SUPPLY, t), row("first", &curve, &w(3), &asked, SUPPLY / 50, t)],
               "paginationToken": null}),
    );
    x.s.answer("getTransaction", "made", tx(&w(20), &curve, &asked, SUPPLY));
    for (mint, source) in [
        (&asked, "graduation"),
        (&other, "graduation"),
        (&w(16), "origins"),
    ] {
        sqlx::query(
            "INSERT INTO community_coin_creators (mint, creator, source) VALUES ($1, $2, $3)",
        )
        .bind(mint)
        .bind(w(20))
        .bind(source)
        .execute(x.pg())
        .await
        .unwrap();
    }
    let g = Gate::default();
    assert_eq!(x.pass(now0()).await.unwrap(), Some(x.own.clone()));
    assert_eq!(x.pass(now0()).await.unwrap(), Some(asked.clone()));
    let v = x.life(&asked, &g).await.unwrap();
    let of = |v: &Value, k: &str| {
        v["signals"]
            .as_array()
            .unwrap()
            .iter()
            .find(|s| s["key"] == k)
            .cloned()
            .unwrap()
    };
    assert_eq!(v["signals"].as_array().unwrap().len(), 5);
    let c = of(&v, "creator");
    assert_eq!(c["data"]["creator"], json!(w(20)), "{c}");
    assert_eq!(
        (c["value"].clone(), c["state"].clone()),
        (json!("1 other coin"), json!("clear"))
    );
    let s = of(&v, "start");
    assert_eq!(s["data"]["others_pct"], json!(2.0), "{s}");
    // What the script didn't answer is missing, never clear.
    assert_eq!(of(&v, "powers")["state"], json!("unread"));
    assert_eq!(x.pass(now0()).await.unwrap(), None);

    // Reports from before the questions: ours at once, then the other, once.
    sqlx::query("UPDATE community_forensics_life SET report = report - 'signals'")
        .execute(x.pg())
        .await
        .unwrap();
    // One without answers still opens.
    assert!(x.life(&asked, &g).await.unwrap()["signals"].is_null());
    let later = now0() + Span::hours(3);
    assert_eq!(x.pass(later).await.unwrap(), Some(x.own.clone()));
    assert_eq!(x.pass(later).await.unwrap(), Some(asked.clone()));
    assert_eq!(x.pass(later).await.unwrap(), None);
    assert_eq!(
        x.life(&asked, &g).await.unwrap()["signals"]
            .as_array()
            .unwrap()
            .len(),
        5
    );
}

#[tokio::test]
async fn paid_for_from_its_allowance_and_cut_short_makes_no_report() {
    let Some(x) = world().await else { return };
    let own_pool = check::canonical_pool(&x.own).unwrap();
    x.coin(&x.own, &own_pool, &w(1), &w(2));
    // Off, no allowance, or the tape off: nothing is read.
    x.set("life_credits", json!(0)).await;
    assert_eq!(x.pass(now0()).await.unwrap(), None);
    x.set("life_credits", json!(10_000)).await;
    x.set("on", json!(false)).await;
    assert_eq!(x.pass(now0()).await.unwrap(), None);
    x.set("on", json!(true)).await;
    // The day has no room for a whole one.
    x.set("daily_credits", json!(1_500)).await;
    assert_eq!(x.pass(now0()).await.unwrap(), None);
    assert_eq!(x.spent("wallets.life").await, 0);
    x.set("daily_credits", json!(60_000)).await;

    // Out of its own allowance part way: said, kept as failed, tried later.
    x.set("life_credits", json!(25)).await;
    let e = x.pass(now0()).await.unwrap_err().to_string();
    assert!(e.contains("used up"), "{e}");
    assert!(x.spent("wallets.life").await <= 25);
    let r = store::get(x.pg(), &x.own).await.unwrap().unwrap();
    assert!(r.report.is_none() && r.error.is_some());
    x.set("life_credits", json!(10_000)).await;
    assert_eq!(
        x.pass(now0() + Span::minutes(5)).await.unwrap(),
        None,
        "not at once"
    );
    assert_eq!(
        x.pass(now0() + Span::hours(3)).await.unwrap(),
        Some(x.own.clone())
    );

    // A later read that fails leaves the report there was.
    x.s.fail("getTokenLargestAccounts", &x.own);
    let later = now0() + Span::hours(20);
    assert!(x.pass(later).await.is_err());
    let r = store::get(x.pg(), &x.own).await.unwrap().unwrap();
    assert!(r.report.is_some() && r.error.is_some());
    assert_eq!(x.pass(later + Span::minutes(5)).await.unwrap(), None);
}

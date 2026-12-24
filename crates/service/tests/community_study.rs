//! The holders-vs-liquidity study's data jobs (`community::study`): PumpSwap
//! reserves read over the community RPC (FakeSolana) into `pool_reserves`,
//! vaults learned in CoinGecko's orientation, MATRIOSHKA's pool left out;
//! holder counts from a stub CoinGecko into `token_extras` at backfill
//! priority. Needs `MB_TEST_DATABASE_URL` (skipped without it).

use std::sync::{Arc, RwLock};
use std::time::Duration;

use axum::extract::Path;
use axum::http::StatusCode;
use axum::response::IntoResponse;
use mb_fakes::FakeSolana;
use mb_perceive::coingecko::CoinGecko;
use mb_perceive::solana::pumpswap::POOL_DISCRIMINATOR;
use mb_perceive::{Governor, GovernorConfig};
use mb_service::community::study::{self, Backfilled};
use mb_service::community::{Community, Config, Network, parse_exclude};
use mb_service::{Service, Status};
use mb_store::Store;
use mb_store::universe::{self as uni, PoolUpsert, TokenUpsert};
use mb_types::Pubkey;
use serde_json::{Value, json};
use sqlx::Connection;

const OWNER: &str = "owner-token-for-study-tests-0123456789abcdef";
const PUMPSWAP: &str = "pAMMBay6oceH9fJKBRHGP5D4bD4sWpmSwMn52FMfXEA";
const WSOL: &str = "So11111111111111111111111111111111111111112";

/// A disposable database, dropped with the test.
struct Db {
    admin: String,
    name: String,
    url: String,
}

impl Db {
    async fn new() -> Option<Db> {
        let base = std::env::var("MB_TEST_DATABASE_URL").ok()?;
        let n: u64 = rand::random();
        let name = format!("mb_pcs_{n:x}");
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

/// A `pool_reserves` row as the test reads it: pool, base and quote raw
/// (as text), slot, price, virtual quote, evidence.
type ReserveRow = (
    String,
    String,
    String,
    i64,
    Option<f64>,
    Option<i64>,
    Vec<u8>,
);

/// A distinct address per byte.
fn key(b: u8) -> String {
    Pubkey::new([b; 32]).to_string()
}

/// A PumpSwap pool account (the layout `pumpswap::decode_pool` reads).
fn pool_account(base: &str, quote: &str, bv: &str, qv: &str, virtual_quote: i128) -> Vec<u8> {
    let b58 = |s: &str| bs58::decode(s).into_vec().unwrap();
    let mut d = vec![0u8; 300];
    d[..8].copy_from_slice(&POOL_DISCRIMINATOR);
    d[11..43].copy_from_slice(&[7; 32]);
    d[43..75].copy_from_slice(&b58(base));
    d[75..107].copy_from_slice(&b58(quote));
    d[107..139].copy_from_slice(&[8; 32]);
    d[139..171].copy_from_slice(&b58(bv));
    d[171..203].copy_from_slice(&b58(qv));
    d[203..211].copy_from_slice(&1_000u64.to_le_bytes());
    d[245..261].copy_from_slice(&virtual_quote.to_le_bytes());
    d
}

struct World {
    svc: Service,
    c: Community,
    fake: FakeSolana,
    mint: String,
    _db: Db,
    _dir: tempfile::TempDir,
}

/// The service with a governor of `daily` credits and CoinGecko at `cg_url`.
async fn world(daily: f64, cg_url: &str) -> Option<World> {
    let db = Db::new().await?;
    let dir = tempfile::tempdir().unwrap();
    let st = Store::connect(&db.url, dir.path()).await.unwrap();
    st.migrate().await.unwrap();
    let gov = Arc::new(Governor::new(
        GovernorConfig {
            rpm: 600,
            daily_credits: daily,
            monthly_floor: 0.0,
        },
        0.0,
    ));
    let cg = CoinGecko::new("a-test-key", gov, st.clone())
        .with_urls(Some(cg_url), Some("ws://127.0.0.1:1"));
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
    let fake = FakeSolana::start();
    let mint = key(200);
    let treasury = key(201);
    let c = Community::new(Config {
        mint: mint.clone(),
        network: Network::Mainnet,
        tiers: vec![],
        rpc_url: fake.url.clone(),
        domain: "localhost:4361".into(),
        secret: b"0123456789abcdef0123456789abcdef".to_vec(),
        treasury: Some(treasury.clone()),
        exclude: parse_exclude(Some(&treasury), "").unwrap(),
        data_dir: dir.path().to_path_buf(),
        wallet_ttl: Duration::from_secs(30),
        pools_ttl: Duration::from_secs(600),
        rpc_backoff: Duration::from_millis(1),
    });
    Some(World {
        svc,
        c,
        fake,
        mint,
        _db: db,
        _dir: dir,
    })
}

fn pool(address: &str, dex: &str, base: &str, quote: &str, volume: f64) -> PoolUpsert {
    PoolUpsert {
        address: address.into(),
        dex: Some(dex.into()),
        name: None,
        base_mint: base.into(),
        quote_mint: quote.into(),
        created_at: None,
        reserve_usd: None,
        volume_h24_usd: Some(volume),
        tx_h1: None,
    }
}

fn token(mint: &str, decimals: i16) -> TokenUpsert {
    TokenUpsert {
        mint: mint.into(),
        symbol: None,
        name: None,
        decimals: Some(decimals),
        coingecko_id: None,
        image_url: None,
    }
}

/// The keys of every getMultipleAccounts the fake saw, flattened.
fn asked(fake: &FakeSolana) -> Vec<String> {
    fake.calls("getMultipleAccounts")
        .iter()
        .flat_map(|p| {
            p[0].as_array()
                .cloned()
                .unwrap_or_default()
                .into_iter()
                .filter_map(|k| k.as_str().map(String::from))
        })
        .collect()
}

#[tokio::test]
async fn reserves_are_recorded_with_vaults_learned_and_our_pool_left_out() {
    let Some(w) = world(100.0, "http://127.0.0.1:1").await else {
        eprintln!("skipped: MB_TEST_DATABASE_URL not set");
        return;
    };
    let pg = &w.svc.store.pg;
    let (a, b, d) = (key(1), key(2), key(4));
    // A: stored as on chain, with virtual quote reserves. B: reversed on
    // chain (wSOL is the chain's base). D: the chain disagrees about its
    // mints. Ours: MATRIOSHKA's pool. Other: not PumpSwap.
    let (pa, pb, pd, ours, other) = (key(11), key(12), key(14), key(15), key(16));
    let (av_b, av_q, bv_b, bv_q, dv_b, dv_q) =
        (key(21), key(22), key(23), key(24), key(25), key(26));
    uni::upsert_tokens(pg, &[token(&a, 6), token(&b, 6), token(WSOL, 9)])
        .await
        .unwrap();
    uni::upsert_pools(
        pg,
        &[
            pool(&pa, "pumpswap", &a, WSOL, 900.0),
            pool(&pb, "pumpswap", &b, WSOL, 800.0),
            pool(&pd, "pumpswap", &d, WSOL, 700.0),
            pool(&ours, "pumpswap", &w.mint, WSOL, 10_000.0),
            pool(&other, "raydium", &a, WSOL, 5_000.0),
        ],
    )
    .await
    .unwrap();
    w.fake.set_account(
        &pa,
        PUMPSWAP,
        pool_account(&a, WSOL, &av_b, &av_q, 2_000_000_000),
    );
    w.fake
        .set_account(&pb, PUMPSWAP, pool_account(WSOL, &b, &bv_q, &bv_b, 0));
    w.fake
        .set_account(&pd, PUMPSWAP, pool_account(&key(99), WSOL, &dv_b, &dv_q, 0));
    w.fake.set_token_account(&av_b, &a, &pa, 500_000_000_000);
    w.fake.set_token_account(&av_q, WSOL, &pa, 30_000_000_000);
    w.fake.set_token_account(&bv_b, &b, &pb, 1_000_000_000_000);
    w.fake.set_token_account(&bv_q, WSOL, &pb, 10_000_000_000);

    let r = study::record_reserves(&w.svc, &w.c, 300).await.unwrap();
    assert_eq!((r.vaults_learned, r.rows, r.skipped), (2, 2, 1), "{r:?}");

    // Vaults stored in CoinGecko's orientation, B's swapped back.
    let vaults: Vec<(String, Option<String>, Option<String>)> =
        sqlx::query_as("SELECT address, base_vault, quote_vault FROM pools ORDER BY address")
            .fetch_all(pg)
            .await
            .unwrap();
    let v = |p: &str| vaults.iter().find(|x| x.0 == p).cloned().unwrap();
    assert_eq!(v(&pa), (pa.clone(), Some(av_b.clone()), Some(av_q.clone())));
    assert_eq!(v(&pb), (pb.clone(), Some(bv_b.clone()), Some(bv_q.clone())));
    assert_eq!(v(&pd).1, None, "a pool whose mints disagree gets no vaults");

    // The rows: raw amounts, the slot, virtual reserves only when the
    // chain's quote is ours, the price, and stored evidence.
    let rows: Vec<ReserveRow> = sqlx::query_as(
        "SELECT pool, base_raw::text, quote_raw::text, slot, price_quote, virtual_quote, evidence
         FROM pool_reserves ORDER BY pool",
    )
    .fetch_all(pg)
    .await
    .unwrap();
    assert_eq!(rows.len(), 2);
    let row = |p: &str| rows.iter().find(|x| x.0 == p).cloned().unwrap();
    let ra = row(&pa);
    assert_eq!(
        (ra.1.as_str(), ra.2.as_str()),
        ("500000000000", "30000000000")
    );
    assert_eq!(ra.3 as u64, w.fake.slot());
    assert_eq!(ra.5, Some(2_000_000_000));
    // (30 + 2 SOL) / 500,000 tokens.
    assert!(
        (ra.4.unwrap() - 32.0 / 500_000.0).abs() < 1e-12,
        "{:?}",
        ra.4
    );
    let rb = row(&pb);
    assert_eq!(
        (rb.1.as_str(), rb.2.as_str(), rb.5),
        ("1000000000000", "10000000000", Some(0))
    );
    assert!((rb.4.unwrap() - 10.0 / 1_000_000.0).abs() < 1e-12);
    let (n,): (i64,) =
        sqlx::query_as("SELECT count(*) FROM evidence WHERE hash = $1 AND source = 'solana'")
            .bind(&ra.6)
            .fetch_one(pg)
            .await
            .unwrap();
    assert_eq!(n, 1, "the reading's answer is stored as evidence");

    // MATRIOSHKA's pool and the non-PumpSwap pool are never read.
    let keys = asked(&w.fake);
    assert!(!keys.contains(&ours) && !keys.contains(&other), "{keys:?}");

    // The next pass reads the known vaults straight away (one call) and
    // appends; D is tried for vaults again and skipped again.
    w.fake.set_token_account(&av_q, WSOL, &pa, 31_000_000_000);
    let before = w.fake.calls("getMultipleAccounts").len();
    let r = study::record_reserves(&w.svc, &w.c, 300).await.unwrap();
    assert_eq!((r.vaults_learned, r.rows, r.skipped), (0, 2, 1), "{r:?}");
    assert_eq!(w.fake.calls("getMultipleAccounts").len() - before, 2);
    let (n,): (i64,) = sqlx::query_as("SELECT count(*) FROM pool_reserves WHERE pool = $1")
        .bind(&pa)
        .fetch_one(pg)
        .await
        .unwrap();
    assert_eq!(n, 2);

    // A vault that no longer holds the pool's token is skipped, not read
    // as liquidity.
    w.fake.set_token_account(&av_b, &key(98), &pa, 1);
    let r = study::record_reserves(&w.svc, &w.c, 300).await.unwrap();
    assert_eq!((r.rows, r.skipped), (1, 2), "{r:?}");

    // The limit keeps the most active pools.
    let r = study::record_reserves(&w.svc, &w.c, 1).await.unwrap();
    assert_eq!(r.rows + r.skipped, 1);
}

/// A stub CoinGecko: holder history for known mints, 404 otherwise.
async fn stub_coingecko(known: Vec<String>) -> String {
    let app = axum::Router::new().route(
        "/onchain/networks/solana/tokens/{mint}/holders_chart",
        axum::routing::get(move |Path(mint): Path<String>| {
            let known = known.clone();
            async move {
                if known.contains(&mint) {
                    axum::Json(json!({"data": {"attributes": {"token_holders_list": [
                        ["2026-12-15T00:00:00Z", 100],
                        ["2026-12-16T00:00:00Z", 140],
                    ]}}}))
                    .into_response()
                } else {
                    StatusCode::NOT_FOUND.into_response()
                }
            }
        }),
    );
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("http://{}", listener.local_addr().unwrap());
    tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
    url
}

#[tokio::test]
async fn holder_counts_backfill_at_backfill_priority_and_stop_when_denied() {
    let (a, b, c3) = (key(1), key(2), key(3));
    let url = stub_coingecko(vec![a.clone(), c3.clone()]).await;
    // 5 credits a day: backfill may use 60% = 3.
    let Some(w) = world(5.0, &url).await else {
        eprintln!("skipped: MB_TEST_DATABASE_URL not set");
        return;
    };
    // Pacing off here: the governor's own tests cover it.
    w.svc.cg.gov.set_pacing(None);
    let pg = &w.svc.store.pg;
    uni::upsert_pools(
        pg,
        &[
            pool(&key(11), "pumpswap", &a, WSOL, 900.0),
            pool(&key(12), "pumpswap", &b, WSOL, 800.0),
            pool(&key(13), "pumpswap", &c3, WSOL, 700.0),
            pool(&key(15), "pumpswap", &w.mint, WSOL, 10_000.0),
            pool(&key(16), "raydium", &key(9), WSOL, 10_000.0),
        ],
    )
    .await
    .unwrap();

    let got = study::backfill_holders(&w.svc, &w.c, 2).await.unwrap();
    assert_eq!(
        got,
        Backfilled {
            stored: 1,
            failed: 1,
            stopped: false
        }
    );
    let extras: Vec<(String, Value, Option<Vec<u8>>)> = sqlx::query_as(
        "SELECT mint, data, evidence FROM token_extras WHERE kind = 'holders_chart' ORDER BY mint",
    )
    .fetch_all(pg)
    .await
    .unwrap();
    let e = |m: &str| extras.iter().find(|x| x.0 == m).cloned();
    let ea = e(&a).expect("A's history stored");
    assert_eq!(ea.1, json!([[1_797_292_800, 100], [1_797_379_200, 140]]));
    assert!(ea.2.is_some());
    let eb = e(&b).expect("B recorded as tried");
    assert_eq!((eb.1, eb.2), (json!([]), None));
    assert!(e(&c3).is_none(), "the batch was 2, most active first");

    // Next pass: C (never tried) goes first; A and B are fresh.
    let got = study::backfill_holders(&w.svc, &w.c, 5).await.unwrap();
    assert_eq!(
        got,
        Backfilled {
            stored: 1,
            failed: 0,
            stopped: false
        }
    );

    // Days later everything is due again (A, B, C in that order). Today's
    // backfill share is 3 of the 5 credits; A and C used 2 (a failed call
    // costs nothing), so A is fetched, B fails again for free, and the
    // governor stops the pass before C.
    w.c.set_now(Some(chrono::Utc::now() + chrono::Duration::days(4)));
    let got = study::backfill_holders(&w.svc, &w.c, 5).await.unwrap();
    assert_eq!(
        got,
        Backfilled {
            stored: 1,
            failed: 1,
            stopped: true
        }
    );

    // Neither MATRIOSHKA nor a non-PumpSwap token was ever asked about.
    let (n,): (i64,) = sqlx::query_as("SELECT count(*) FROM token_extras WHERE mint = ANY($1)")
        .bind(vec![w.mint.clone(), key(9)])
        .fetch_one(pg)
        .await
        .unwrap();
    assert_eq!(n, 0);
    // Every call sent is in the credit ledger at backfill priority (A, B;
    // C; A, B), and only the answered ones cost credits.
    let (n, credits): (i64, f32) = sqlx::query_as(
        "SELECT count(*), coalesce(sum(credits), 0)::real FROM credit_ledger WHERE priority = 'backfill'",
    )
    .fetch_one(pg)
    .await
    .unwrap();
    assert_eq!((n, credits), (5, 3.0));
}

#[tokio::test]
async fn our_own_pools_are_kept_out_of_attention() {
    let Some(w) = world(5.0, "http://127.0.0.1:1").await else {
        eprintln!("skipped: MB_TEST_DATABASE_URL not set");
        return;
    };
    let pg = &w.svc.store.pg;
    let (ours_base, ours_quote, other) = (key(15), key(17), key(11));
    uni::upsert_pools(
        pg,
        &[
            pool(&ours_base, "pumpswap", &w.mint, WSOL, 10_000.0),
            pool(&ours_quote, "raydium", &key(3), &w.mint, 50.0),
            pool(&other, "pumpswap", &key(1), WSOL, 900.0),
        ],
    )
    .await
    .unwrap();
    let kept = mb_service::community::kept_out_pools_for(pg, Some(&w.mint))
        .await
        .unwrap();
    let mut kept: Vec<String> = kept.into_iter().collect();
    kept.sort();
    let mut want = vec![ours_base, ours_quote];
    want.sort();
    assert_eq!(kept, want);
    assert!(
        mb_service::community::kept_out_pools_for(pg, None)
            .await
            .unwrap()
            .is_empty()
    );
    // With the feature not started in this process, nothing is kept out.
    assert!(
        mb_service::community::kept_out_pools(pg)
            .await
            .unwrap()
            .is_empty()
    );
}

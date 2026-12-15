//! The venue report against a real database: it matches the stored pools,
//! and agents with the read scope get the same report. Runs only when
//! `MB_TEST_DATABASE_URL` points at a disposable database.

use std::sync::{Arc, RwLock};

use mb_perceive::coingecko::CoinGecko;
use mb_perceive::{Governor, GovernorConfig};
use mb_service::agent::{Actor, Scope};
use mb_service::{Service, Status};
use mb_store::Store;
use serde_json::{Value, json};

const WSOL: &str = "So11111111111111111111111111111111111111112";

async fn setup() -> Option<(Service, tempfile::TempDir)> {
    let url = std::env::var("MB_TEST_DATABASE_URL").ok()?;
    let dir = tempfile::tempdir().unwrap();
    let store = Store::connect(&url, dir.path()).await.unwrap();
    store.migrate().await.unwrap();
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
    let svc = Service::new(
        store,
        cg,
        "owner-token-for-tests-0123456789",
        dir.path().to_path_buf(),
        Arc::new(RwLock::new(Status::default())),
        tx,
        Default::default(),
    );
    Some((svc, dir))
}

#[tokio::test]
async fn the_report_matches_the_stored_pools() {
    let Some((svc, _d)) = setup().await else {
        return;
    };
    let pg = &svc.store.pg;
    let n: u64 = rand::random();
    let mint = format!("VenueMint{n:x}");
    // DEX ids only this test uses, so other rows in the shared database
    // can't change the figures checked.
    let (dex_a, dex_b) = (format!("testdex-a-{n:x}"), format!("testdex-b-{n:x}"));
    let ev = vec![5u8; 32];
    sqlx::query("INSERT INTO tokens (mint) VALUES ($1)")
        .bind(&mint)
        .execute(pg)
        .await
        .unwrap();
    sqlx::query(
        "INSERT INTO token_info (mint, event_time, available_at, gt_score, top10_pct, mint_authority, freeze_authority, evidence)
         VALUES ($1, now(), now(), 50, 20, false, false, $2)",
    )
    .bind(&mint)
    .bind(&ev)
    .execute(pg)
    .await
    .unwrap();
    sqlx::query("INSERT INTO holders (mint, event_time, available_at, top, evidence) VALUES ($1, now(), now(), $2, $3)")
        .bind(&mint)
        .bind(json!([{"address": "someone", "pct": 4.0}]))
        .bind(&ev)
        .execute(pg)
        .await
        .unwrap();
    // (pool, dex, tier, reserve, volume, locked %)
    type Row<'a> = (String, &'a str, &'a str, f64, f64, Option<f64>);
    let pools: [Row; 4] = [
        (
            format!("VP1{n:x}"),
            &dex_a,
            "warm",
            400_000.0,
            90_000.0,
            None,
        ),
        (
            format!("VP2{n:x}"),
            &dex_a,
            "cold",
            60_000.0,
            30_000.0,
            Some(100.0),
        ),
        (format!("VP3{n:x}"), &dex_a, "cold", 900.0, 10.0, None),
        (
            format!("VP4{n:x}"),
            &dex_b,
            "cold",
            70_000.0,
            500_000.0,
            Some(5.0),
        ),
    ];
    for (addr, dex, tier, r, v, l) in &pools {
        sqlx::query(
            "INSERT INTO pools (address, dex, base_mint, quote_mint, created_at, reserve_usd, volume_h24_usd, tx_h1, tier, locked_liquidity_pct)
             VALUES ($1, $2, $3, $4, now() - interval '5 days', $5, $6, 40, $7, $8)",
        )
        .bind(addr)
        .bind(dex)
        .bind(&mint)
        .bind(WSOL)
        .bind(r)
        .bind(v)
        .bind(tier)
        .bind(l)
        .execute(pg)
        .await
        .unwrap();
    }
    let rep = svc.venue_report().await.unwrap();
    let row = |dex: &str| -> Value {
        rep["venues"]
            .as_array()
            .unwrap()
            .iter()
            .find(|r| r["dex"] == dex)
            .cloned()
            .unwrap_or_else(|| panic!("{dex} in the report"))
    };
    // dex A: two pools qualify (VP3 is too shallow); VP1 is the deepest.
    let a = row(&dex_a);
    assert_eq!(a["pools_known"], 3);
    assert_eq!(a["pools"], 2);
    assert_eq!(a["tokens"], 1);
    assert_eq!(a["canonical_tokens"], 1);
    assert_eq!(a["volume_h24_usd"], 120_000.0);
    assert_eq!(a["depth_usd"], 460_000.0);
    assert_eq!(a["support"], "none");
    assert!(a["venue"].is_null());
    // dex B: the busiest pool, but CoinGecko reports 5% locked.
    let b = row(&dex_b);
    assert_eq!(
        (b["pools_known"].as_i64(), b["pools"].as_i64()),
        (Some(1), Some(0))
    );
    assert_eq!(b["tokens"], 0);
    assert!(rep["source"].as_str().unwrap().contains("CoinGecko"));
    assert!(rep["refresh_cost"]["credits_24h"].is_number());

    // Agents with the read scope get the same report.
    let agent = Actor::Agent {
        name: "reader".into(),
        scope: Scope::Read,
    };
    let via_agent = svc.run(&agent, "venues", &json!({})).await.unwrap();
    let a2 = via_agent["venues"]
        .as_array()
        .unwrap()
        .iter()
        .find(|r| r["dex"] == dex_a.as_str())
        .unwrap()
        .clone();
    assert_eq!(a2, a);
}

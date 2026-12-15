//! Calibration trades against a real database: only the owner may ask, the
//! gates refuse while live trading, shadow mode and devnet haven't passed
//! (nothing is loaded), a live policy can't be loaded any other way, and the
//! ledger pairs journaled live trades with their paper twins. Runs only when
//! `MB_TEST_DATABASE_URL` points at a disposable database.

use std::sync::{Arc, RwLock};

use mb_perceive::coingecko::CoinGecko;
use mb_perceive::{Governor, GovernorConfig};
use mb_service::{Caller, Service, ServiceError, Status};
use mb_store::Store;
use serde_json::{Value, json};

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
        "owner-token-for-calibration-tests-0123456789",
        dir.path().to_path_buf(),
        Arc::new(RwLock::new(Status::default())),
        tx,
        Default::default(),
    );
    Some((svc, dir))
}

#[tokio::test]
async fn the_gates_refuse_and_nothing_loads() {
    let Some((svc, _d)) = setup().await else {
        return;
    };
    let body = json!({"pools": [1, 2], "trades": 4, "size_sol": 0.01, "confirm": true});
    assert!(matches!(
        svc.calibrate_live(Caller::Public, body.clone()).await,
        Err(ServiceError::Forbidden)
    ));
    // Sizes over 0.1 SOL and empty pool lists are refused outright.
    for bad in [
        json!({"pools": [1], "size_sol": 0.5}),
        json!({"pools": []}),
        json!({"pools": [1], "trades": 0}),
    ] {
        assert!(matches!(
            svc.calibrate_live(Caller::Owner, bad).await,
            Err(ServiceError::BadRequest(_))
        ));
    }
    // No engine (so no live executor) and no devnet run: confirmed or not,
    // nothing is loaded.
    let v = svc.calibrate_live(Caller::Owner, body).await.unwrap();
    assert_eq!(v["loaded"], false, "{v}");
    assert_eq!(v["why_not"], "a gate hasn't passed");
    let gates = v["gates"].as_array().unwrap();
    assert_eq!(gates[0]["gate"], "live");
    assert_eq!(gates[0]["pass"], false);
    // No signer here (and pools the brain may not know): the tokens gate
    // fails too.
    assert_eq!(gates.len(), 4);
    assert_eq!(gates[3]["gate"], "tokens");
    assert_eq!(gates[3]["pass"], false);
    let live = v["policies"][0]["name"].as_str().unwrap().to_string();
    assert!(live.starts_with("calibration-live-"));
    assert_eq!(v["policies"][0]["mode"], "live");
    assert_eq!(v["policies"][1]["mode"], "paper");
    let stored: i64 = sqlx::query_scalar("SELECT count(*) FROM policies WHERE name = $1")
        .bind(&live)
        .fetch_one(&svc.store.pg)
        .await
        .unwrap();
    assert_eq!(stored, 0, "nothing stored");
    // A live policy can't be loaded the ordinary way, even by the owner.
    let mut p = v["policies"][0].clone();
    // Not a calibration-* name: the gates test counts those.
    p["name"] = json!(format!("caltest-{}", &live["calibration-live-".len()..]));
    let e = svc.policy_load(Caller::Owner, p.clone()).await.unwrap_err();
    assert!(
        matches!(&e, ServiceError::BadRequest(m) if m.contains("mb calibrate live")),
        "{e:?}"
    );
    // Its paper twin can.
    p["mode"] = json!("paper");
    let out = svc.policy_load(Caller::Owner, p).await.unwrap();
    assert_eq!(out["mode"], "paper");
}

#[tokio::test]
async fn the_ledger_pairs_live_trades_with_their_twins() {
    let Some((svc, _d)) = setup().await else {
        return;
    };
    let pg = &svc.store.pg;
    let n: u32 = rand::random::<u32>() >> 4;
    let tag = format!("{n:x}");
    let (live, paper) = (
        format!("calibration-live-t{tag}"),
        format!("calibration-paper-t{tag}"),
    );
    // Unique ids and times, so other rows in the shared database don't mix in.
    let base = 9_000_000_000_000 + n as i64 * 100;
    let at = 1_700_000_000_000_000 + n as i64 * 1_000_000;
    let rows: Vec<(&str, &str, Value)> = vec![
        (
            "intent",
            &live,
            json!({"id": base, "position": base, "reason": "entry", "stages": {"decided_at": at}}),
        ),
        (
            "intent",
            &paper,
            json!({"id": base + 1, "position": base + 1, "reason": "entry", "stages": {"decided_at": at}}),
        ),
        (
            "fill",
            &live,
            json!({"intent": base, "ok": true, "failure": "", "filled_at": at + 1_200_000, "slippage_bps": 55.0}),
        ),
        (
            "fill",
            &paper,
            json!({"intent": base + 1, "ok": true, "failure": "", "filled_at": at + 800_000, "slippage_bps": 20.0}),
        ),
        (
            "outcome",
            &live,
            json!({"position": base, "pnl_quote": -300_000, "network_quote": 25_000, "exit_reason": "max_hold"}),
        ),
        (
            "outcome",
            &paper,
            json!({"position": base + 1, "pnl_quote": -100_000, "network_quote": 20_000, "exit_reason": "max_hold"}),
        ),
    ];
    for (i, (kind, policy, record)) in rows.iter().enumerate() {
        sqlx::query(
            "INSERT INTO journal (seq, kind, at, policy, instrument, record) VALUES ($1, $2, now(), $3, 3, $4)",
        )
        .bind(base + i as i64)
        .bind(kind)
        .bind(policy)
        .bind(record)
        .execute(pg)
        .await
        .unwrap();
    }
    let v = svc.calibration_ledger(Some(1)).await.unwrap();
    // This test's own rows, then clean them up.
    sqlx::query("DELETE FROM journal WHERE policy IN ($1, $2)")
        .bind(&live)
        .bind(&paper)
        .execute(pg)
        .await
        .unwrap();
    assert_eq!(v["format"], "mb-calibration/1");
    assert_eq!(v["basis"], "live");
    let ours: Vec<&Value> = v["pairs"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|p| p["decided_at"] == at)
        .collect();
    assert_eq!(ours.len(), 1, "{v}");
    let p = ours[0];
    assert_eq!(p["pool"], 3);
    assert_eq!(p["live"]["landing_us"], 1_200_000);
    assert_eq!(p["paper"]["landing_us"], 800_000);
    assert_eq!(p["live"]["slippage_bps"], 55.0);
    assert_eq!(p["shortfall_lamports"], -200_000);
    assert!(v["fit"]["landing"]["delay_us"].is_array());
}

/// The read-only gates: the same three as POST /calibrate, nothing loaded,
/// over HTTP without a token.
#[tokio::test]
async fn the_gates_read_alone() {
    let Some((svc, _d)) = setup().await else {
        return;
    };
    // Only calibration policies: other tests in this file load their own
    // policies at the same time.
    let calibration = |v: Value| -> Vec<Value> {
        v["policies"]
            .as_array()
            .cloned()
            .unwrap_or_default()
            .into_iter()
            .filter(|p| {
                p["name"]
                    .as_str()
                    .is_some_and(|n| n.starts_with("calibration-"))
            })
            .collect()
    };
    let before = calibration(svc.policies().await.unwrap());
    let v = svc.calibration_gates().await.unwrap();
    let names: Vec<&str> = v["gates"]
        .as_array()
        .unwrap()
        .iter()
        .map(|g| g["gate"].as_str().unwrap())
        .collect();
    assert_eq!(names, ["live", "shadow", "devnet"]);
    assert_eq!(v["all_pass"], false);
    assert_eq!(v["gates"][0]["pass"], false);
    assert_eq!(
        calibration(svc.policies().await.unwrap()),
        before,
        "nothing loaded"
    );
    let app = mb_service::http::router(svc, None);
    let l = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("http://{}/api/calibration/gates", l.local_addr().unwrap());
    tokio::spawn(async move { axum::serve(l, app).await.unwrap() });
    let r: Value = reqwest::get(url).await.unwrap().json().await.unwrap();
    assert_eq!(r["gates"].as_array().unwrap().len(), 3);
}

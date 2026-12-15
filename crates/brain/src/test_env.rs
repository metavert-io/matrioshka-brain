//! A brain context for database tests: the test database
//! (`MB_TEST_DATABASE_URL`; `None` without one), a fake CoinGecko so a
//! mistaken call can't reach the real one, and optionally a Solana node.

use std::sync::{Arc, RwLock};

use mb_fakes::FakeCoinGecko;
use mb_perceive::coingecko::CoinGecko;
use mb_perceive::solana::rpc::Rpc;
use mb_perceive::{Governor, GovernorConfig};
use serde_json::json;
use tokio::sync::mpsc;

use crate::universe::Ctx;

pub struct Env {
    pub ctx: Ctx,
    /// What the code under test emitted.
    pub events: mpsc::Receiver<mb_contracts::Event>,
    _cg: FakeCoinGecko,
    _dir: tempfile::TempDir,
}

pub async fn env(rpc: Option<String>) -> Option<Env> {
    let url = std::env::var("MB_TEST_DATABASE_URL").ok()?;
    let dir = tempfile::tempdir().unwrap();
    let store = mb_store::Store::connect(&url, dir.path()).await.unwrap();
    store.migrate().await.unwrap();
    // CoinGecko is never needed here (token facts are fresh); a fake
    // stands in so a mistaken call can't reach the real one.
    let cg = FakeCoinGecko::start(json!({ "data": [] }));
    let gov = Arc::new(Governor::new(
        GovernorConfig {
            rpm: 300,
            daily_credits: 1000.0,
            monthly_floor: 0.0,
        },
        0.0,
    ));
    let get = |k: &str| match k {
        "DATABASE_URL" => Some(url.clone()),
        "COINGECKO_API_KEY" => Some("test".into()),
        _ => None,
    };
    // Room for every event a test can cause without anyone reading them:
    // `reload` describes every pool in the (shared, growing) test database.
    let (emit, events) = mpsc::channel(1 << 20);
    let ctx = Ctx {
        cg: CoinGecko::new("test", gov, store.clone()).with_urls(Some(&cg.url), Some(&cg.ws_url)),
        store,
        reg: crate::registry::Shared::new(),
        emit,
        status: Arc::new(RwLock::new(mb_service::Status::default())),
        cfg: crate::config::Config::from_lookup(&get).unwrap(),
        rpc: rpc.map(Rpc::new),
    };
    Some(Env {
        ctx,
        events,
        _cg: cg,
        _dir: dir,
    })
}

impl Env {
    /// Paths the fake CoinGecko was asked for, in order.
    pub fn fake_calls(&self) -> Vec<String> {
        self._cg.calls()
    }
}

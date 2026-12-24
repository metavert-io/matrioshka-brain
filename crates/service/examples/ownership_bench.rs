//! Builds ownership maps (`ownership/1`) for recent pump.fun graduates on
//! mainnet, by hand: a summary table and
//! the recorded fixtures (`tests/fixtures/community/ownership/`):
//!
//! ```text
//! HELIUS_API_KEY=<key> MB_OWN_DB=<the address of a throwaway database> \
//!   cargo run -p mb-service --example ownership_bench -- --graduates 20 --out <dir> [--record 2] [--depth 20]
//! ```
//!
//! - Finds the latest graduations from pump.fun's migration account (the
//!   live watch's own decoding), oldest first, at least 15 minutes old.
//! - Builds each map now through the engine (`ownership::read::build`), the
//!   reads going through a local recording proxy to Helius (its URL, which
//!   carries the key, is never printed or written).
//! - Writes each document (`<out>/<mint>.json`), a summary table
//!   (`<out>/summary.md`) and the reads' cost; with `--record N`, every
//!   answer read for the first N maps as a replayable fixture
//!   (`<out>/fixture-<mint>.json`).
//!
//! It never signs or sends anything; the database must be a throwaway one.

use std::collections::BTreeMap;
use std::net::SocketAddr;
use std::sync::{Arc, Mutex, RwLock};
use std::time::Instant;

use anyhow::{Context, bail};
use axum::Router;
use axum::body::Bytes;
use axum::routing::post;
use chrono::{TimeZone, Utc};
use mb_perceive::coingecko::CoinGecko;
use mb_perceive::solana::rpc::Rpc;
use mb_perceive::{Governor, GovernorConfig};
use mb_service::community::live::{self, Reader, Source};
use mb_service::community::ownership::read::{self, Plan};
use mb_service::{Service, Status};
use mb_store::Store;
use serde_json::{Value, json};

type Log = Arc<Mutex<Vec<Value>>>;

/// Answers that came back without a result (rate limits, errors).
static FAILED: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);

/// A proxy that forwards JSON-RPC posts to `upstream` and records each
/// (method, params, result).
async fn proxy(upstream: String, log: Log) -> SocketAddr {
    let http = reqwest::Client::new();
    let app = Router::new().route(
        "/",
        post(move |body: Bytes| {
            let (http, upstream, log) = (http.clone(), upstream.clone(), log.clone());
            async move {
                let req: Value = serde_json::from_slice(&body).unwrap_or(Value::Null);
                let res = http
                    .post(&upstream)
                    .header("content-type", "application/json")
                    .body(body.to_vec())
                    .send()
                    .await;
                let (status, text) = match res {
                    Ok(r) => (r.status().as_u16(), r.text().await.unwrap_or_default()),
                    Err(_) => (502, "{\"error\":\"upstream unreachable\"}".to_string()),
                };
                match serde_json::from_str::<Value>(&text) {
                    Ok(v) if v.get("result").is_some() => log.lock().unwrap().push(json!({
                        "method": req["method"], "params": req["params"], "result": v["result"],
                    })),
                    Ok(v) => {
                        eprintln!("{} answered {status}: {}", req["method"], v["error"]);
                        FAILED.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                    }
                    Err(_) => {
                        eprintln!("{} answered {status} (not JSON)", req["method"]);
                        FAILED.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                    }
                }
                (
                    axum::http::StatusCode::from_u16(status)
                        .unwrap_or(axum::http::StatusCode::BAD_GATEWAY),
                    [("content-type", "application/json")],
                    text,
                )
            }
        }),
    );
    let l = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let a = l.local_addr().unwrap();
    tokio::spawn(async move { axum::serve(l, app).await.unwrap() });
    a
}

fn arg(args: &[String], k: &str) -> Option<String> {
    args.iter()
        .position(|a| a == k)
        .and_then(|i| args.get(i + 1).cloned())
}

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    let args: Vec<String> = std::env::args().collect();
    let n: usize = arg(&args, "--graduates")
        .and_then(|s| s.parse().ok())
        .unwrap_or(20);
    let depth: usize = arg(&args, "--depth")
        .and_then(|s| s.parse().ok())
        .unwrap_or(20);
    let record: usize = arg(&args, "--record")
        .and_then(|s| s.parse().ok())
        .unwrap_or(0);
    let out = std::path::PathBuf::from(arg(&args, "--out").context("--out <dir>")?);
    let mints: Option<Vec<String>> =
        arg(&args, "--mints").map(|s| s.split(',').map(String::from).collect());
    std::fs::create_dir_all(&out)?;
    let key = std::env::var("HELIUS_API_KEY").context("HELIUS_API_KEY")?;
    let db = std::env::var("MB_OWN_DB").context("MB_OWN_DB")?;
    if db.ends_with("/pump") || db.ends_with("/matrioshka") {
        bail!("use a throwaway database");
    }
    let log: Log = Arc::default();
    let a = proxy(
        format!("https://mainnet.helius-rpc.com/?api-key={key}"),
        log.clone(),
    )
    .await;
    let rpc = Rpc::new(format!("http://{a}/"));

    let dir = tempfile::tempdir()?;
    let st = Store::connect(&db, dir.path()).await?;
    st.migrate().await?;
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
        "owner-token-for-the-ownership-bench-0123456789",
        dir.path().to_path_buf(),
        Arc::new(RwLock::new(Status::default())),
        tx,
        Default::default(),
    );
    let pg = svc.store.pg.clone();
    let reader = Reader::new(Source::Rpc(rpc.clone()), pg.clone(), 1_000_000);
    let now = Utc::now();

    // The latest graduations, from the migration account.
    let mut grads: Vec<(String, String, i64)> = vec![];
    if let Some(m) = &mints {
        grads = m.iter().map(|m| (m.clone(), String::new(), 0)).collect();
    } else {
        let sigs = rpc
            .call(
                "getSignaturesForAddress",
                json!([live::MIGRATION_ACCOUNT, {"limit": 200, "commitment": "confirmed"}]),
            )
            .await?;
        for s in sigs.as_array().into_iter().flatten() {
            if grads.len() >= n || !s["err"].is_null() {
                continue;
            }
            let t = s["blockTime"].as_i64().unwrap_or(0);
            if now.timestamp() - t < 15 * 60 {
                continue;
            }
            let Some(sig) = s["signature"].as_str() else {
                continue;
            };
            let tx = rpc
                .call(
                    "getTransaction",
                    json!([sig, {"encoding": "json", "maxSupportedTransactionVersion": 1, "commitment": "confirmed"}]),
                )
                .await?;
            if let Some(cp) = live::graduation_in(&tx) {
                let at = Utc.timestamp_opt(cp.timestamp, 0).single().unwrap_or(now);
                mb_service::community::facts::creators::at_graduation(&pg, &cp, None, at, now)
                    .await;
                grads.push((cp.base_mint.clone(), cp.pool.clone(), cp.timestamp));
            }
        }
        grads.reverse();
    }
    log.lock().unwrap().clear();
    eprintln!("{} graduates", grads.len());

    let mut rows = vec![];
    let mut costs: BTreeMap<String, i64> = BTreeMap::new();
    for (i, (mint, pool, t)) in grads.iter().enumerate() {
        let plan = Plan {
            stage: "demand".into(),
            depth,
            max_reads: mb_service::community::ownership::reads_for(depth),
            enumerate: true,
            daily_credits: 1_000_000,
            reuse: None,
            new_trace: 0,
        };
        let started = Instant::now();
        let b = match read::build(&svc, &reader, mint, &plan, Utc::now()).await {
            Ok(b) => b,
            Err(e) => {
                eprintln!("{mint}: {e}");
                log.lock().unwrap().clear();
                continue;
            }
        };
        let secs = started.elapsed().as_secs_f64();
        let d = &b.doc;
        std::fs::write(
            out.join(format!("{mint}.json")),
            serde_json::to_vec_pretty(d)?,
        )?;
        if i < record {
            let answers: Vec<Value> = log.lock().unwrap().drain(..).collect();
            std::fs::write(
                out.join(format!("fixture-{mint}.json")),
                serde_json::to_vec(&json!({
                    "what": format!("Every Solana answer the ownership engine read for {mint} (mainnet, {}, through Helius); replayed by tests/community_ownership.rs", Utc::now().to_rfc3339()),
                    "mint": mint, "pool": pool, "graduated_at": t, "depth": depth,
                    "answers": answers,
                }))?,
            )?;
        } else {
            log.lock().unwrap().clear();
        }
        for (m, k) in d["reads"]["by_method"].as_object().into_iter().flatten() {
            *costs.entry(m.clone()).or_default() += k.as_i64().unwrap_or(0);
        }
        let m = &d["measures"];
        let e1 = &d["entities"]["likely"][0];
        let line = format!(
            "| {} | {} | {} | {} | {} | {} | {} | {} | {} | {} | {} | {} | {:.1} |",
            mint,
            d["holders"]["persons"],
            if d["holders"]["complete"] == true {
                "all"
            } else {
                "top 20"
            },
            m["wallets"]["top1_pct"],
            m["strict"]["top1_pct"],
            e1.get("estimated_pct").unwrap_or(&m["likely"]["top1_pct"]),
            e1["size"],
            e1["links"]
                .as_array()
                .map(|a| a
                    .iter()
                    .filter_map(|x| x.as_str())
                    .collect::<Vec<_>>()
                    .join(", "))
                .unwrap_or_default(),
            m["likely"]["nakamoto"],
            m["likely"]["effective_holders"],
            d["trace"]["traced"],
            d["reads"]["credits"],
            secs
        );
        eprintln!("{line}");
        rows.push(line);
    }
    let mut md = String::from(
        "| mint | people | holders listed | largest wallet % | largest entity % (strict) | largest entity % (likely) | its wallets | joined by | Nakamoto (likely) | effective holders (likely) | traced | credits | seconds |\n|---|---|---|---|---|---|---|---|---|---|---|---|---|\n",
    );
    for r in &rows {
        md.push_str(r);
        md.push('\n');
    }
    md.push_str(&format!(
        "\nReads by method over all maps: {}\n",
        serde_json::to_string(&costs)?
    ));
    std::fs::write(out.join("summary.md"), md)?;
    eprintln!("written to {}", out.display());
    Ok(())
}

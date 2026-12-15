//! `mb-twin`: runs the Solana twin for manual work and for other processes
//! (the brain, the engine, the signer) to point at.
//!
//! ```sh
//! # Offline, from the committed mainnet fixtures:
//! cargo run -p mb-twin -- up
//! # Forking mainnet (accounts pulled on demand through Helius):
//! HELIUS_API_KEY=<key> cargo run -p mb-twin -- up --fork
//! # With faults, and a pool following a recorded path:
//! cargo run -p mb-twin -- up --faults faults.json --market path.csv --pool <POOL>
//! ```
//!
//! It prints the proxy's and the chain's URLs (localhost) and, on Ctrl-C,
//! the faults it injected and the calls it forwarded. In fork mode the
//! datasource itself sits behind a counting proxy, so the RPC calls the
//! fork made upstream are reported too. Keys are never printed.

use std::path::PathBuf;

use anyhow::{Context, Result, bail};
use clap::{Parser, Subcommand};
use mb_twin::market::{self, MarketDriver};
use mb_twin::proxy::{self, Faults};
use mb_twin::validator::{Source, Validator};
use serde_json::json;
use solana_address::Address;

#[derive(Parser)]
#[command(
    about = "The Solana twin: a local chain with mainnet's PumpSwap state, behind a fault-injecting proxy"
)]
struct Cli {
    #[command(subcommand)]
    cmd: Cmd,
}

#[derive(Subcommand)]
enum Cmd {
    /// Start the chain and the proxy, and run until Ctrl-C.
    Up {
        /// Fork mainnet (URL from MB_TWIN_FORK_URL, or Helius from
        /// HELIUS_API_KEY) instead of loading the fixtures.
        #[arg(long)]
        fork: bool,
        /// Faults as JSON (see `proxy::Faults`).
        #[arg(long)]
        faults: Option<PathBuf>,
        /// The proxy's port (default: any free one).
        #[arg(long, default_value_t = 0)]
        port: u16,
        /// A reserves path (CSV, or an event log directory) for `--pool`.
        #[arg(long, requires = "pool")]
        market: Option<PathBuf>,
        #[arg(long)]
        pool: Option<String>,
        /// Play the path this many times faster than recorded.
        #[arg(long, default_value_t = 1.0)]
        speed: f64,
    },
}

fn fork_url() -> Result<String> {
    if let Ok(u) = std::env::var("MB_TWIN_FORK_URL") {
        return Ok(u);
    }
    if let Ok(k) = std::env::var("HELIUS_API_KEY") {
        return Ok(format!("https://mainnet.helius-rpc.com/?api-key={k}"));
    }
    bail!("--fork needs MB_TWIN_FORK_URL or HELIUS_API_KEY (in the environment)")
}

#[tokio::main]
async fn main() -> Result<()> {
    let Cmd::Up {
        fork,
        faults,
        port,
        market: path,
        pool,
        speed,
    } = Cli::parse().cmd;
    let faults: Faults = match faults {
        Some(f) => serde_json::from_slice(&std::fs::read(&f).context("faults file")?)?,
        None => Faults::default(),
    };
    // In fork mode Surfpool reads mainnet through a counting proxy.
    let (meter, source) = if fork {
        let m = proxy::start(fork_url()?, None, Faults::default(), 0).await?;
        let url = m.url();
        (Some(m), Source::Fork { url })
    } else {
        (None, Source::Fixtures)
    };
    let v = Validator::start(source).await?;
    let p = proxy::start(&v.rpc_url, Some(v.ws_url.clone()), faults, port).await?;
    println!(
        "{}",
        serde_json::to_string_pretty(&json!({
            "rpc": p.url(), "ws": p.ws_url(),
            "chain_rpc": v.rpc_url, "chain_ws": v.ws_url,
            "source": if fork { "fork" } else { "fixtures" },
        }))?
    );
    let driver = match (path, pool) {
        (Some(path), Some(pool)) => {
            let pool: Address = pool.parse().map_err(|_| anyhow::anyhow!("bad pool"))?;
            let pts = if path.is_dir() {
                market::from_event_log(&path, &pool)?
            } else {
                market::parse_csv(&std::fs::read_to_string(&path)?)?
            };
            let d = MarketDriver::for_pool(v.rpc.clone(), pool).await?;
            Some(tokio::spawn(async move {
                d.play(&pts, speed, |i, pt| {
                    eprintln!("market {i}: base {} quote {}", pt.base_raw, pt.quote_raw)
                })
                .await
            }))
        }
        _ => None,
    };
    tokio::signal::ctrl_c().await?;
    if let Some(d) = driver {
        d.abort();
    }
    println!(
        "{}",
        serde_json::to_string_pretty(&json!({
            "injected": p.log(),
            "calls": p.calls(),
            "upstream_calls": meter.as_ref().map(|m| m.upstream_calls()),
        }))?
    );
    v.stop().await;
    Ok(())
}

//! The two-process smoke run: the real `mb-engine` and `mb-brain` against
//! fake Solana and CoinGecko servers and a fresh database, for about a
//! minute. It checks that the API stays healthy, the engine connects, a
//! policy loads through `mb`, the engine journals a paper decision on its
//! own feed, and `mb sim verify` reproduces the session.
//!
//! Run it with scripts/smoke.sh, which builds the binaries first.
//!
//! Environment:
//! - `MB_SMOKE_DATABASE_URL` (required): a PostgreSQL + TimescaleDB server
//!   where this user may create databases. The run creates its own
//!   database there and drops it afterwards.
//! - `MB_SMOKE_BIN_DIR`: where mb-engine, mb-brain and mb are (default:
//!   this program's own folder).
//! - `MB_SMOKE_SECS`: how long to run once the brain is up (default 60).
//! - `MB_SMOKE_KEEP=1`: keep the run's folder (logs, journal, event log).
//!
//! Nothing here reads a real key: both processes start with a cleared
//! environment, and the owner token is made up for the run.

use std::path::{Path, PathBuf};
use std::process::{Child, Command};
use std::time::{Duration, Instant};

use anyhow::{Context, bail, ensure};
use mb_contracts::exec::Record;
use mb_fakes::{FakeCoinGecko, FakeJupiter, FakeSolana, fixtures as fx};
use mb_journal::{TailFrom, Tailer};
use serde_json::Value;
use sqlx::Connection;

const POLICY: &str = r#"
# Smoke run only: enters on any live reading of a hot pool.
name = "smoke"
version = 1
description = "Smoke run: any live reading"
instruments = { tier = "hot" }
entry = "chain_age_s >= 0"
latency_budget_ms = 5000

[exit]
take_profit_pct = 50.0
stop_loss_pct = 50.0
max_hold_s = 20

[size]
quote_per_trade = 0.1

[limits]
max_positions = 1
max_notional_quote = 0.1
max_entries_per_hour = 60
max_slippage_bps = 1000
min_liquidity_quote = 1.0
daily_loss_quote = 1.0

[invalidations]
max_ref_gap_pct = 0.0
reserve_drop_pct = 0.0
reserve_drop_window_s = 60
"#;

const BASE: u64 = 100_000_000_000_000;
const QUOTE: u64 = 300_000_000_000;

struct Proc {
    name: &'static str,
    child: Child,
    log: PathBuf,
}

impl Proc {
    fn spawn(
        name: &'static str,
        bin: &Path,
        dir: &Path,
        env: &[(&str, String)],
    ) -> anyhow::Result<Proc> {
        let log = dir.join(format!("{name}.log"));
        let out = std::fs::File::create(&log)?;
        let mut c = Command::new(bin);
        c.env_clear()
            .env("PATH", std::env::var("PATH").unwrap_or_default())
            .env("RUST_BACKTRACE", "1")
            .stdout(out.try_clone()?)
            .stderr(out);
        for (k, v) in env {
            c.env(k, v);
        }
        let child = c
            .spawn()
            .with_context(|| format!("starting {}", bin.display()))?;
        Ok(Proc { name, child, log })
    }

    fn alive(&mut self) -> bool {
        matches!(self.child.try_wait(), Ok(None))
    }

    /// SIGTERM, then up to `secs` for it to exit. The brain shuts down
    /// cleanly (exit 0); the engine has no shutdown path by design (its
    /// journal is crash-safe), so `term_ends` accepts dying of the signal.
    fn stop(&mut self, secs: u64, term_ends: bool) -> anyhow::Result<()> {
        use std::os::unix::process::ExitStatusExt;
        if !self.alive() {
            bail!(
                "{} had already exited: {:?}",
                self.name,
                self.child.try_wait()
            );
        }
        Command::new("kill")
            .args(["-TERM", &self.child.id().to_string()])
            .status()?;
        let t = Instant::now();
        while t.elapsed() < Duration::from_secs(secs) {
            if let Some(s) = self.child.try_wait()? {
                ensure!(
                    s.success() || (term_ends && s.signal() == Some(15)),
                    "{} exited with {s}",
                    self.name
                );
                return Ok(());
            }
            std::thread::sleep(Duration::from_millis(100));
        }
        bail!("{} did not stop within {secs} s of SIGTERM", self.name)
    }

    fn tail(&self, n: usize) -> String {
        let t = std::fs::read_to_string(&self.log).unwrap_or_default();
        let lines: Vec<&str> = t.lines().collect();
        lines[lines.len().saturating_sub(n)..].join("\n")
    }
}

impl Drop for Proc {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

fn records(journal: &Path) -> Vec<Record> {
    let mut t = Tailer::new(journal, TailFrom::Start).durable_only(false);
    let mut v = vec![];
    while let Ok(b) = t.next_batch(10_000) {
        if b.is_empty() {
            break;
        }
        v.extend(b.iter().filter_map(|r| Record::decode(&r.payload).ok()));
    }
    v
}

fn decisions(r: &[Record]) -> (usize, usize) {
    let intents = r.iter().filter(|x| matches!(x, Record::Intent(_))).count();
    let refusals = r.iter().filter(|x| matches!(x, Record::Refusal(_))).count();
    (intents, refusals)
}

struct Run {
    t0: Instant,
    dir: PathBuf,
    bins: PathBuf,
    api: String,
    http: reqwest::Client,
}

impl Run {
    fn say(&self, s: impl AsRef<str>) {
        println!("[{:5.1}s] {}", self.t0.elapsed().as_secs_f64(), s.as_ref());
    }

    async fn get(&self, path: &str) -> anyhow::Result<Value> {
        let r = self
            .http
            .get(format!("{}/api{path}", self.api))
            .timeout(Duration::from_secs(5))
            .send()
            .await?;
        ensure!(r.status().is_success(), "GET {path}: HTTP {}", r.status());
        Ok(r.json().await?)
    }

    async fn healthy(&self) -> bool {
        self.get("/health")
            .await
            .is_ok_and(|v| v["ok"].as_bool() == Some(true))
    }
}

fn free_port() -> u16 {
    std::net::TcpListener::bind("127.0.0.1:0")
        .unwrap()
        .local_addr()
        .unwrap()
        .port()
}

/// A run's own database on the server `admin` points at.
async fn create_db(admin: &str) -> anyhow::Result<(String, String)> {
    let name = format!(
        "mb_smoke_{}_{}",
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)?
            .as_secs(),
        std::process::id()
    );
    let mut c = sqlx::PgConnection::connect(admin)
        .await
        .context("connecting to MB_SMOKE_DATABASE_URL")?;
    sqlx::query(sqlx::AssertSqlSafe(format!("CREATE DATABASE {name}")))
        .execute(&mut c)
        .await
        .context("creating the smoke database")?;
    let mut url = reqwest::Url::parse(admin).context("MB_SMOKE_DATABASE_URL")?;
    url.set_path(&format!("/{name}"));
    Ok((name, url.to_string()))
}

async fn drop_db(admin: &str, name: &str) {
    if let Ok(mut c) = sqlx::PgConnection::connect(admin).await {
        let _ = sqlx::query(sqlx::AssertSqlSafe(format!(
            "DROP DATABASE IF EXISTS {name} WITH (FORCE)"
        )))
        .execute(&mut c)
        .await;
    }
}

#[tokio::main]
async fn main() {
    let _ = rustls::crypto::aws_lc_rs::default_provider().install_default();
    let admin = match std::env::var("MB_SMOKE_DATABASE_URL") {
        Ok(u) if !u.is_empty() => u,
        _ => {
            eprintln!(
                "mb-smoke: set MB_SMOKE_DATABASE_URL (a TimescaleDB server where this user may create databases)"
            );
            std::process::exit(2);
        }
    };
    let (db_name, db_url) = match create_db(&admin).await {
        Ok(x) => x,
        Err(e) => {
            eprintln!("mb-smoke: {e:#}");
            std::process::exit(2);
        }
    };
    let dir = tempfile::Builder::new()
        .prefix("mb-smoke-")
        .tempdir()
        .expect("a temporary folder");
    let res = run(dir.path(), &db_url).await;
    drop_db(&admin, &db_name).await;
    let keep = std::env::var("MB_SMOKE_KEEP").is_ok_and(|v| v == "1");
    match res {
        Ok(summary) => {
            println!("SMOKE PASSED: {summary}");
            if keep {
                println!("kept {}", dir.keep().display());
            }
        }
        Err(e) => {
            eprintln!("SMOKE FAILED: {e:#}");
            let kept = dir.keep();
            eprintln!("logs and journal kept in {}", kept.display());
            std::process::exit(1);
        }
    }
}

async fn run(dir: &Path, db_url: &str) -> anyhow::Result<String> {
    let secs: u64 = std::env::var("MB_SMOKE_SECS")
        .ok()
        .and_then(|s| s.parse().ok())
        .unwrap_or(60);
    let bins = match std::env::var("MB_SMOKE_BIN_DIR") {
        Ok(d) if !d.is_empty() => PathBuf::from(d),
        _ => std::env::current_exe()?
            .parent()
            .context("this program's folder")?
            .to_path_buf(),
    };
    for b in ["mb-engine", "mb-brain", "mb"] {
        ensure!(
            bins.join(b).exists(),
            "{} not found: build it first (scripts/smoke.sh does)",
            bins.join(b).display()
        );
    }

    // The market: one hot PumpSwap pool, its vaults, and a swap that
    // calibrates its fees.
    let node = FakeSolana::start();
    node.set_account(fx::POOL, fx::PUMPSWAP_PROGRAM, fx::pool_account());
    node.set_token_amount(fx::BASE_VAULT, BASE);
    node.set_token_amount(fx::QUOTE_VAULT, QUOTE);
    node.set_signatures(
        fx::POOL,
        vec![serde_json::json!({"signature": "swap", "err": null})],
    );
    node.set_transaction("swap", fx::swap_transaction());
    let cg = FakeCoinGecko::start(fx::megafilter_one_pool());
    // The SOL/USDC hop quotes (5.4) come from a fake Jupiter.
    let jup = FakeJupiter::start(150.0);

    let data = dir.join("data");
    let journal = dir.join("journal");
    let models = dir.join("models");
    std::fs::create_dir_all(&models)?;
    let socket = dir.join("e.sock");
    let token = made_up_token(dir);
    let port = free_port();
    let r = Run {
        t0: Instant::now(),
        dir: dir.to_path_buf(),
        bins: bins.clone(),
        api: format!("http://127.0.0.1:{port}"),
        http: reqwest::Client::new(),
    };
    r.say(format!("folder {}", r.dir.display()));

    let mut engine = Proc::spawn(
        "engine",
        &bins.join("mb-engine"),
        dir,
        &[
            ("MB_ENGINE_SOCKET", socket.display().to_string()),
            ("MB_JOURNAL_DIR", journal.display().to_string()),
            ("MB_MODELS_DIR", models.display().to_string()),
            ("MB_KILL_FILE", dir.join("KILL").display().to_string()),
            ("MB_ENGINE_WS_URL", node.ws_url.clone()),
            ("MB_ENGINE_FEED", "1".into()),
            ("MB_FILL_LATENCY_MS", "100".into()),
            ("MB_HELIUS_DAILY_CREDITS", "1000000".into()),
        ],
    )?;
    let mut brain = Proc::spawn(
        "brain",
        &bins.join("mb-brain"),
        dir,
        &[
            ("RUST_LOG", "info,sqlx=warn,hyper=warn".into()),
            ("DATABASE_URL", db_url.to_string()),
            ("COINGECKO_API_KEY", "smoke-not-a-key".into()),
            ("MB_OWNER_TOKEN", token.clone()),
            ("MB_DATA_DIR", data.display().to_string()),
            ("MB_API_ADDR", format!("127.0.0.1:{port}")),
            ("MB_ENGINE_SOCKET", socket.display().to_string()),
            ("MB_JOURNAL_DIR", journal.display().to_string()),
            ("MB_SOLANA_RPC_URL", node.url.clone()),
            ("MB_SOLANA_WS_URL", node.ws_url.clone()),
            ("MB_COINGECKO_URL", cg.url.clone()),
            ("MB_COINGECKO_WS_URL", cg.ws_url.clone()),
            ("MB_JUPITER_URL", jup.url.clone()),
            ("MB_BACKFILL_RPM", "0".into()),
            ("MB_TRACKED_DAILY_CREDITS", "0".into()),
            ("MB_HOT_MIN_RESERVE_USD", "1000".into()),
        ],
    )?;

    let res = drive(
        &r,
        db_url,
        &node,
        &cg,
        &mut engine,
        &mut brain,
        &token,
        &data,
        &journal,
        &models,
        secs,
    )
    .await;
    if res.is_err() {
        for p in [&brain, &engine] {
            eprintln!("---- {} log (last 60 lines) ----\n{}", p.name, p.tail(60));
        }
        let recs = records(&journal);
        eprintln!("---- journal: {} records; not inputs:", recs.len());
        for x in recs
            .iter()
            .filter(|x| !matches!(x, Record::Inputs(_)))
            .take(40)
        {
            eprintln!("  {x:?}");
        }
        eprintln!(
            "---- fakes: coingecko paths {:?}; solana rpc getMultipleAccounts {}, getTransaction {}; ws connects {}, subscribed {:?}",
            cg.calls(),
            node.calls("getMultipleAccounts").len(),
            node.calls("getTransaction").len(),
            node.ws_connects(),
            node.subscribed()
        );
    }
    res
}

/// The owner token for this run only (the folder's random name and the
/// time, hashed).
fn made_up_token(dir: &Path) -> String {
    let seed = format!("{}{:?}", dir.display(), std::time::SystemTime::now());
    let fnv = |start: u64| {
        seed.bytes()
            .fold(start, |h, b| (h ^ b as u64).wrapping_mul(0x100_0000_01b3))
    };
    // At least 32 characters: the brain refuses a shorter owner token.
    format!(
        "smoke-{:016x}{:016x}",
        fnv(0xcbf2_9ce4_8422_2325),
        fnv(0x6c62_272e_07bb_0142)
    )
}

#[allow(clippy::too_many_arguments)]
async fn drive(
    r: &Run,
    db_url: &str,
    node: &FakeSolana,
    cg: &FakeCoinGecko,
    engine: &mut Proc,
    brain: &mut Proc,
    token: &str,
    data: &Path,
    journal: &Path,
    models: &Path,
    secs: u64,
) -> anyhow::Result<String> {
    // 1. The API comes up.
    let t = Instant::now();
    while !r.healthy().await {
        ensure!(brain.alive(), "the brain exited during startup");
        ensure!(engine.alive(), "the engine exited during startup");
        ensure!(
            t.elapsed() < Duration::from_secs(90),
            "/api/health never answered ok"
        );
        tokio::time::sleep(Duration::from_millis(250)).await;
    }
    r.say("API healthy");
    let up = Instant::now();

    // 2. The engine connects.
    loop {
        let v = r.get("/execution").await.unwrap_or_default();
        if v["engine_connected"].as_bool() == Some(true) {
            break;
        }
        ensure!(
            up.elapsed() < Duration::from_secs(30),
            "the engine never connected: {v}"
        );
        tokio::time::sleep(Duration::from_millis(250)).await;
    }
    r.say("engine connected");

    // 3. A policy loads through the CLI.
    let policy = r.dir.join("smoke.toml");
    std::fs::write(&policy, POLICY)?;
    let out = Command::new(r.bins.join("mb"))
        .env_clear()
        .env("PATH", std::env::var("PATH").unwrap_or_default())
        .env("MB_API", &r.api)
        .env("MB_OWNER_TOKEN", token)
        .args(["--json", "policy", "load"])
        .arg(&policy)
        .output()?;
    ensure!(
        out.status.success(),
        "mb policy load failed: {}{}",
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    );
    r.say(format!(
        "policy loaded: {}",
        String::from_utf8_lossy(&out.stdout).trim()
    ));

    // 3b. An agent works through MCP: agenda → memo → proposal → engine.
    let proposed = agent_session(r, db_url, token).await?;

    // 4. The market moves; the engine decides on its own feed.
    let mut tick = tokio::time::interval(Duration::from_millis(400));
    let mut n: u64 = 0;
    let mut first_decision: Option<f64> = None;
    let mut active_seen = false;
    let mut proposed_seen = false;
    let mut health_checks = 0u32;
    let mut last_health = Instant::now();
    while up.elapsed() < Duration::from_secs(secs) {
        tick.tick().await;
        n += 1;
        // Alternate small buys and sells.
        let d = (n % 4) * 500_000_000;
        node.set_token_amount(fx::QUOTE_VAULT, QUOTE + d);
        node.set_token_amount(fx::BASE_VAULT, BASE - d * 300);
        ensure!(brain.alive(), "the brain exited");
        ensure!(engine.alive(), "the engine exited");
        if last_health.elapsed() >= Duration::from_secs(1) {
            last_health = Instant::now();
            ensure!(
                r.healthy().await,
                "/api/health failed after {:.0} s",
                up.elapsed().as_secs_f64()
            );
            health_checks += 1;
            let v = r.get("/execution").await?;
            ensure!(
                v["engine_connected"].as_bool() == Some(true),
                "the engine disconnected: {}",
                v["engine"]
            );
            let active = v["engine"]["policies_active"].as_u64().unwrap_or(0);
            if active >= 1 && !active_seen {
                active_seen = true;
                r.say("policy active in the engine");
            }
            if active >= 2 && !proposed_seen {
                proposed_seen = true;
                r.say(format!(
                    "the agent's policy {proposed} is active in the engine"
                ));
            }
        }
        if first_decision.is_none() {
            let (i, f) = decisions(&records(journal));
            if i + f > 0 {
                first_decision = Some(up.elapsed().as_secs_f64());
                r.say(format!(
                    "first paper decision journaled ({i} intents, {f} refusals)"
                ));
            }
        }
    }
    ensure!(
        active_seen,
        "the policy never showed as active in the engine"
    );
    ensure!(
        proposed_seen,
        "the agent's proposed policy never showed as active in the engine"
    );
    let Some(first) = first_decision else {
        bail!("no paper decision was journaled in {secs} s");
    };
    let exec = r.get("/execution").await?;
    let feed = exec["engine"]["feed"]["state"]
        .as_str()
        .unwrap_or("?")
        .to_string();
    ensure!(feed == "up", "the engine's feed is {feed}, not up");
    let decide = exec["engine"]["decide_ns"].clone();

    // 5. Both stop cleanly (the brain syncs its event log), and the
    // simulator reproduces the session from the journal and the log.
    brain.stop(30, false)?;
    engine.stop(30, true)?;
    r.say("both processes stopped (the brain cleanly)");
    let recs = records(journal);
    let (intents, refusals) = decisions(&recs);
    // At least one entry decided on a reading from the engine's own feed
    // (only those carry a receipt time).
    let on_feed = recs
        .iter()
        .filter(
            |x| matches!(x, Record::Intent(i) if i.reason == "entry" && i.stages.received_at > 0),
        )
        .count();
    ensure!(
        on_feed > 0,
        "no entry was decided on the engine's own feed ({intents} intents)"
    );
    let out = Command::new(r.bins.join("mb"))
        .env_clear()
        .env("PATH", std::env::var("PATH").unwrap_or_default())
        .args(["--json", "sim", "verify"])
        .arg("--data-dir")
        .arg(data)
        .arg("--journal")
        .arg(journal)
        .arg("--models")
        .arg(models)
        .output()?;
    let text = String::from_utf8_lossy(&out.stdout).to_string();
    let v: Value = serde_json::from_str(&text).unwrap_or_default();
    ensure!(
        out.status.success() && v["ok"].as_bool() == Some(true),
        "mb sim verify failed ({}): {text}{}",
        out.status,
        String::from_utf8_lossy(&out.stderr)
    );
    let sessions = v["sessions"].as_array().cloned().unwrap_or_default();
    let live: u64 = sessions
        .iter()
        .filter_map(|s| s["live_decisions"].as_u64())
        .sum();
    ensure!(live > 0, "verify saw no live decisions: {text}");
    r.say(format!(
        "mb sim verify: {} session(s), {live} live decisions reproduced",
        sessions.len()
    ));
    Ok(format!(
        "{secs} s, {health_checks} health checks ok, first decision at {first:.1} s, \
         {intents} intents ({on_feed} entries on the engine feed) and {refusals} refusals journaled, \
         {live} decisions verified, \
         {} CoinGecko calls, decide_ns {decide}",
        cg.calls().len()
    ))
}

/// One JSON-RPC call to the brain's MCP endpoint.
async fn mcp(r: &Run, token: &str, id: u64, method: &str, params: Value) -> anyhow::Result<Value> {
    let v: Value = r
        .http
        .post(format!("{}/mcp", r.api))
        .bearer_auth(token)
        .json(&serde_json::json!({"jsonrpc": "2.0", "id": id, "method": method, "params": params}))
        .send()
        .await?
        .json()
        .await?;
    ensure!(v["error"].is_null(), "mcp {method}: {}", v["error"]);
    Ok(v["result"].clone())
}

/// A tool call; a tool error fails the run.
async fn tool(r: &Run, token: &str, id: u64, name: &str, args: Value) -> anyhow::Result<Value> {
    let res = mcp(
        r,
        token,
        id,
        "tools/call",
        serde_json::json!({"name": name, "arguments": args}),
    )
    .await?;
    ensure!(
        res["isError"] == false,
        "tool {name} {args}: {}",
        res["content"][0]["text"]
    );
    Ok(res["structuredContent"].clone())
}

/// `mb --json <args>` with a token; its output must be a JSON object.
fn mb_json(r: &Run, env: (&str, &str), args: &[&str]) -> anyhow::Result<Value> {
    let out = Command::new(r.bins.join("mb"))
        .env_clear()
        .env("PATH", std::env::var("PATH").unwrap_or_default())
        .env("MB_API", &r.api)
        .env(env.0, env.1)
        .arg("--json")
        .args(args)
        .output()?;
    ensure!(
        out.status.success(),
        "mb {}: {}{}",
        args.join(" "),
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    );
    let v: Value = serde_json::from_slice(&out.stdout)
        .with_context(|| format!("mb {} printed no JSON", args.join(" ")))?;
    ensure!(v.is_object(), "mb {} printed {v}", args.join(" "));
    Ok(v)
}

/// The agent session of acceptance test 1, over MCP only (after a key is
/// made with the CLI): take the agenda item, write a grounded memo from
/// stored evidence, propose a policy from it. Returns the policy's name.
/// The screen and the agenda item are seeded: the screener's first pass
/// comes after this run's minute, and it has its own tests.
async fn agent_session(r: &Run, db_url: &str, owner: &str) -> anyhow::Result<String> {
    let mut db = sqlx::PgConnection::connect(db_url).await?;
    let (screen,): (i64,) = sqlx::query_as(
        "INSERT INTO screens (pool, mint, config_hash, pass, rules, facts)
         VALUES ($1, $2, 'smoke', true, '[]', '{}') RETURNING id",
    )
    .bind(fx::POOL)
    .bind(fx::BASE_MINT)
    .fetch_one(&mut db)
    .await?;
    sqlx::query(
        "INSERT INTO agenda (subject, kind, reason, score, evidence, expires_at)
         VALUES ($1, 'candidate', 'passed the screen (seeded by the smoke run)', 5,
                 jsonb_build_array(jsonb_build_object('screen', $2::bigint)), now() + interval '1 hour')",
    )
    .bind(format!("pool:{}", fx::POOL))
    .bind(screen)
    .execute(&mut db)
    .await?;

    // The owner makes a key with the CLI; the agent uses only MCP from here.
    let key = mb_json(
        r,
        ("MB_OWNER_TOKEN", owner),
        &["keys", "create", "smoke-agent", "--scope", "propose"],
    )?;
    let t = key["token"]
        .as_str()
        .context("keys create printed no token")?
        .to_string();
    let init = mcp(
        r,
        &t,
        1,
        "initialize",
        serde_json::json!({"protocolVersion": "2025-06-18",
        "capabilities": {}, "clientInfo": {"name": "mb-smoke", "version": "1"}}),
    )
    .await?;
    ensure!(
        init["capabilities"]["tools"].is_object(),
        "initialize: {init}"
    );
    let tools = mcp(r, &t, 2, "tools/list", serde_json::json!({})).await?;
    ensure!(
        // The community layer (on in every set-up) adds its own after these.
        tools["tools"].as_array().is_some_and(|a| {
            a.iter()
                .map(|t| t["name"].as_str().unwrap_or(""))
                .take(4)
                .eq(["status", "find", "describe", "run"])
        }),
        "tools/list: {tools}"
    );
    let st = tool(r, &t, 3, "status", serde_json::json!({})).await?;
    ensure!(st["you"]["scope"] == "propose", "status: {}", st["you"]);

    let agenda = tool(r, &t, 4, "find", serde_json::json!({"kind": "agenda"})).await?;
    let item = agenda["items"]
        .as_array()
        .and_then(|a| {
            a.iter()
                .find(|i| i["subject"] == format!("pool:{}", fx::POOL))
        })
        .context("the seeded item is not on the agenda")?;
    let item_id = item["id"].as_i64().unwrap();
    tool(
        r,
        &t,
        5,
        "run",
        serde_json::json!({"action": "agenda.claim", "args": {"id": item_id}}),
    )
    .await?;

    // Find the discovery response that listed the pool and cite its reserve.
    let ev = tool(
        r,
        &t,
        6,
        "find",
        serde_json::json!({"kind": "evidence", "limit": 200}),
    )
    .await?;
    let mut cite = None;
    for e in ev["items"].as_array().into_iter().flatten() {
        let Some(h) = e["hash"].as_str() else {
            continue;
        };
        let d = tool(
            r,
            &t,
            7,
            "describe",
            serde_json::json!({"kind": "evidence", "id": h,
            "index": 0, "path": "/attributes/reserve_in_usd"}),
        )
        .await;
        if let Ok(d) = d
            && let Some(x) = d["body"].as_str().and_then(|x| x.parse::<f64>().ok())
        {
            cite = Some((h.to_string(), x));
            break;
        }
    }
    let (hash, reserve) = cite.context("no stored response with the pool's reserve")?;
    let memo = serde_json::json!({
        "subject": format!("pool:{}", fx::POOL), "title": "Smoke pool: liquidity",
        "agenda_id": item_id, "session": "smoke", "model": "none",
        "sections": [{"heading": "Liquidity", "statements": [{
            "text": format!("CoinGecko listed the pool with ${reserve:.0} of liquidity."),
            "cites": [{"evidence": hash, "index": 0, "path": "/attributes/reserve_in_usd"}]
        }]}]
    });
    let m = tool(
        r,
        &t,
        8,
        "run",
        serde_json::json!({"action": "memo.submit", "args": {"memo": memo}}),
    )
    .await?;
    ensure!(m["stored"] == true, "memo.submit: {m}");
    ensure!(
        m["agenda"] == "done",
        "memo.submit didn't close the item: {m}"
    );
    let memo_id = m["memo"].as_i64().unwrap();
    r.say(format!(
        "agent memo {memo_id} grounded and stored; agenda item {item_id} done"
    ));

    let p = tool(
        r,
        &t,
        9,
        "run",
        serde_json::json!({"action": "policy.propose", "args": {
        "template": "momentum", "pool": fx::POOL, "memo_id": memo_id, "expiry_h": 1.0,
        "session": "smoke", "overrides": {"entry": "price_usd > 0"}}}),
    )
    .await?;
    ensure!(p["accepted"] == true, "policy.propose: {p}");
    ensure!(
        p["loaded"]["sent_to_engine"] == true,
        "not sent to the engine: {}",
        p["loaded"]
    );
    let name = p["name"].as_str().unwrap().to_string();
    r.say(format!(
        "agent policy {name} proposed, checked and sent to the engine (sim: {})",
        if p["sim"]["trades"].is_number() {
            "replayed"
        } else {
            "skipped"
        }
    ));

    // The CLI reads the same records, as JSON.
    for args in [
        &["agenda", "--state", "all"][..],
        &["discover"],
        &["memo", "list"],
        &["claims", "market"],
        &["attention"],
        &["mandate", "show"],
        &["settings", "show"],
        &["keys", "list"],
        &["find", "proposals"],
        &["describe", "policy", &name],
    ] {
        mb_json(r, ("MB_OWNER_TOKEN", owner), args)?;
    }
    let shown = mb_json(
        r,
        ("MB_AGENT_TOKEN", &t),
        &["memo", "show", &memo_id.to_string()],
    )?;
    ensure!(
        shown["grounded"] == true && shown["author"] == "agent:smoke-agent",
        "mb memo show: {shown}"
    );
    r.say("mb agent commands print JSON");
    Ok(name)
}

//! `mb` — operate the brain from a terminal or another agent. Talks to the
//! brain's API (MB_API, default http://127.0.0.1:4361); owner actions use
//! MB_OWNER_TOKEN. Every command accepts --json.

mod alerts;
mod anchors;
mod approvals;
mod ask;
mod breadth;
mod calibrate;
mod chat;
mod culture;
mod dev;
mod exec;
mod go;
mod lab;
mod mind;
mod model;
mod narr_views;
mod narratives;
mod ownership;
mod shadow;
mod share;
mod substance;
mod tags;
mod wallets;

use std::time::Duration;

use anyhow::{Context, bail};
use clap::{Parser, Subcommand};
use futures_util::StreamExt;
use serde_json::Value;
use tokio_tungstenite::tungstenite::{Message, client::IntoClientRequest};

#[derive(Parser)]
#[command(name = "mb", version, about = "Matrioshka-brain command line")]
struct Cli {
    /// Brain API base URL.
    #[arg(
        long,
        env = "MB_API",
        default_value = "http://127.0.0.1:4361",
        global = true
    )]
    api: String,
    /// Owner token for owner-only actions.
    #[arg(long, env = "MB_OWNER_TOKEN", hide_env_values = true, global = true)]
    token: Option<String>,
    /// An agent key (`mba_…`) for agent actions; the owner token wins when
    /// both are set.
    #[arg(long, env = "MB_AGENT_TOKEN", hide_env_values = true, global = true)]
    agent_token: Option<String>,
    /// A developer key (`mbd_…`, from the site's Developer keys page) for
    /// the routes that take one, such as `mb wallets`; the owner and agent
    /// tokens win when set.
    #[arg(long, env = "MB_DEV_KEY", hide_env_values = true, global = true)]
    dev_key: Option<String>,
    /// Print machine-readable JSON.
    #[arg(long, global = true)]
    json: bool,
    #[command(subcommand)]
    cmd: Cmd,
}

#[derive(Subcommand)]
enum Cmd {
    /// Feeds, budget, engine link and recorder at a glance.
    Status,
    /// Tracked pools by tier.
    Universe {
        #[arg(long)]
        tier: Option<String>,
    },
    /// Tail live events (one JSON object per line with --json).
    Perceive {
        /// Comma-separated kinds: trade,bar,pool_stats,pool_reserves,token_info,holders,price_ref,network,gap
        #[arg(long)]
        kinds: Option<String>,
        /// Stop after this many events.
        #[arg(long)]
        limit: Option<u64>,
    },
    /// Stored evidence behind an event.
    Evidence {
        #[command(subcommand)]
        cmd: EvidenceCmd,
    },
    /// Probe CoinGecko entitlements (owner; spends a few hundred credits).
    Probe {
        /// Seconds to listen on each WebSocket channel.
        #[arg(long, default_value_t = 20)]
        stream_seconds: u64,
    },
    /// Durable jobs.
    Jobs {
        #[command(subcommand)]
        cmd: Option<JobsCmd>,
    },
    /// Client apps (owner). `add` prints the new token once.
    Client {
        #[command(subcommand)]
        cmd: ClientCmd,
    },
    /// Pools a client asked the brain to track (client or owner token).
    Interest {
        #[command(subcommand)]
        cmd: Option<InterestCmd>,
    },
    /// A pool's feature vector now, or at a time (UNIX seconds or RFC 3339).
    Features {
        pool: String,
        #[arg(long)]
        at: Option<String>,
    },
    /// Replay the event log over a time range and compare every feature
    /// vector with the one stored live (owner).
    Replay {
        /// Start: UNIX seconds or RFC 3339.
        #[arg(long)]
        from: String,
        /// End: UNIX seconds or RFC 3339.
        #[arg(long)]
        to: String,
    },
    /// Feature datasets (run on the machine that holds the event log).
    Dataset {
        #[command(subcommand)]
        cmd: DatasetCmd,
    },
    /// The model registry (paper): import, list, show, enter, tournament,
    /// promote, retire.
    Model {
        #[command(subcommand)]
        cmd: model::ModelCmd,
    },
    /// Paper-trading policies.
    Policy {
        #[command(subcommand)]
        cmd: exec::PolicyCmd,
    },
    /// The kill switch (owner): `on` refuses every new entry.
    Kill {
        state: exec::OnOff,
        /// Also close every open paper position.
        #[arg(long)]
        flatten: bool,
    },
    /// Requests from agents waiting for your approval (owner): list
    /// (`--all`), show, approve, decline. Approving checks each again and
    /// carries it out only if every check passes.
    Approvals {
        #[command(subcommand)]
        cmd: Option<approvals::ApprovalsCmd>,
    },
    /// Paper trading at a glance: latency, P&L, refusals, positions.
    Execution,
    /// The venue report: per DEX, tracked tokens that would pass every
    /// screen there, their volume and depth; the pool refresh's credit
    /// cost; the SOL/USDC hop quotes (Jupiter, not modelled).
    Venues,
    /// The community edition's Developers program (owner): API usage,
    /// partner apps, the live build.
    Dev {
        #[command(subcommand)]
        cmd: dev::DevCmd,
    },
    /// Shadow mode's agreement report (paper): sampled paper intents built
    /// as real transactions and simulated on mainnet (never signed or
    /// sent): success rate, failures by reason, chain vs paper amounts.
    Shadow {
        /// The window, hours (default a week).
        #[arg(long)]
        hours: Option<i64>,
    },
    /// Round trips from the brain to the RPC and the senders (p50/p90);
    /// `--now` measures first (owner).
    Measure {
        #[arg(long)]
        now: bool,
    },
    /// Calibration trades (REAL MONEY, owner, behind gates): `live`, the
    /// `ledger` (each live trade beside its paper twin), the `fit`.
    Calibrate {
        #[command(subcommand)]
        cmd: calibrate::CalibrateCmd,
    },
    /// Proof of foresight: recent batches of records anchored on Solana
    /// (root, record ranges, transaction) and the anchoring job's state.
    Anchors {
        #[arg(long, default_value_t = 20)]
        limit: i64,
    },
    /// Verify a record against Solana: `1234` (a journal seq),
    /// `policy:<hash>`, `model:<hash>`, `memo:<id>` or `proposal:<id>`.
    /// Fetches its proof from the brain, checks it, reads the anchor
    /// transaction from a Solana RPC (`--rpc`, default the public one for
    /// the network; localnet http://127.0.0.1:8899) and checks that,
    /// including that it landed at the proof's slot and time. Prints the
    /// leaf, path, root, the transaction as the chain has it, then
    /// `verified` or `NOT verified: <reason>`; exits 0 only when verified.
    Verify {
        record: String,
        /// A Solana JSON-RPC URL to read the transaction from.
        #[arg(long)]
        rpc: Option<String>,
        /// The anchor key you trust (base58): a proof under another key
        /// fails. Without it, the key is the one the brain gives.
        #[arg(long)]
        anchor_key: Option<String>,
    },
    /// Run policies over the recorded event log (`mb sim --policy f --from
    /// --to`), or check live paper decisions against it (`mb sim verify`).
    /// Runs on the machine that holds the event log.
    Sim(exec::SimArgs),
    /// Rule search: an evolutionary search over a policy template's numbers
    /// (`--template`, `--spec`), judged by `mb sim batch` on walk-forward
    /// folds; prints candidate policies with their fold results (paper).
    /// Runs on the machine that holds the event log.
    Search(lab::SearchArgs),
    /// Training labels (mb-labels/1): a template's trade entered every few
    /// seconds in every pool it trades, through the simulator with every
    /// cost; one row per outcome. Runs on the machine that holds the event
    /// log. Train on them with `make train LABELS=<out>.csv`.
    Labels(lab::LabelArgs),
    /// The honest report for one policy over a period of the recorded log
    /// (paper): base and stressed results, the decay and capacity curves,
    /// missed against filled trades, break-even cost, the deflated Sharpe
    /// ratio for the variants tried, a tail-loss scenario, profit in SOL
    /// and USDC, and the universe-selection caveat. Runs on the machine
    /// that holds the event log; the landing model defaults to the live
    /// engine's (pessimistic).
    Report(lab::ReportArgs),
    /// What deserves an agent's look, best first; claim, dismiss or close items.
    Agenda {
        #[command(subcommand)]
        cmd: Option<mind::AgendaCmd>,
        /// open, done, dismissed, expired or all.
        #[arg(long, default_value = "open")]
        state: String,
        #[arg(long, default_value_t = 30)]
        limit: i64,
    },
    /// Screened pools, latest screen each.
    Discover {
        /// Only pools that passed.
        #[arg(long, conflicts_with = "failed")]
        passed: bool,
        /// Only pools that failed.
        #[arg(long)]
        failed: bool,
        #[arg(long, default_value_t = 24)]
        hours: i64,
        #[arg(long, default_value_t = 50)]
        limit: i64,
    },
    /// A pool's latest screen with every rule's verdict, or `--request` one.
    Screen {
        pool: String,
        #[arg(long)]
        request: bool,
    },
    /// Claims about a subject (pool:<address>, token:<mint>, market).
    Claims {
        subject: Option<String>,
        /// What was known at this time (RFC 3339).
        #[arg(long)]
        as_of: Option<String>,
        #[arg(long)]
        author: Option<String>,
    },
    /// Memos: list, show, check, submit.
    Memo {
        #[command(subcommand)]
        cmd: mind::MemoCmd,
    },
    /// Recent changes to which pools are hot.
    Attention {
        #[arg(long)]
        pool: Option<String>,
        #[arg(long, default_value_t = 30)]
        limit: i64,
    },
    /// Agent keys (owner).
    Keys {
        #[command(subcommand)]
        cmd: mind::KeysCmd,
    },
    /// Settings (changing them is owner-only; no restart needed).
    Settings {
        #[command(subcommand)]
        cmd: mind::SettingsCmd,
    },
    /// The mandate for agent-proposed policies (changing it is owner-only).
    Mandate {
        #[command(subcommand)]
        cmd: mind::SettingsCmd,
    },
    /// The built-in chat (owner): `mb chat "<message>" [--conversation id]
    /// [--scope read|memo|propose]` streams the reply with each tool call;
    /// `mb chat list`, `mb chat show <id>`.
    Chat(chat::ChatArgs),
    /// Ask the Brain (owner): `mb ask insights [--days N]`, `mb ask shares list|rm <id>`.
    Ask {
        #[command(subcommand)]
        cmd: ask::AskCmd,
    },
    /// Live alerts and their posts (owner): `mb alerts list [--days N]`, `mb alerts rm <id>|post:<id>`.
    Alerts {
        #[command(subcommand)]
        cmd: alerts::AlertsCmd,
    },
    /// Narrative tags (owner): `mb tags list|show|add|edit|merge|retire|restore|accept|dismiss|history`.
    Tags {
        #[command(subcommand)]
        cmd: tags::TagsCmd,
    },
    /// The narratives: `mb narratives now [--days 7] [--by people|volume|pool_sol|graduations]`, `mb narratives coins <slug> [--by …] [--top 30]`, `mb narratives volume`; breadth `mb narratives breadth [<slug>] [--days N]` and `mb narratives rotation [--level big|culture]`; the look-back (owner): `mb narratives backfill plan|start|status|stop [--days N]`.
    Narratives {
        #[command(subcommand)]
        cmd: narratives::NarrativesCmd,
    },
    /// Who really owns a token (the ownership map, `ownership/1`): `mb ownership <mint> [--at] [--depth] [--view]`.
    Ownership(ownership::OwnershipArgs),
    /// Wallet Forensics (`ownership/2`), on a community's brain currently for its token's holders: with the owner's token (MB_OWNER_TOKEN), an agent token (MB_AGENT_TOKEN) or a developer key (--dev-key / MB_DEV_KEY) whose wallet holds or stakes the section's minimum. `mb wallets show <address> [--deep]`, `mb wallets together <a> <b>`, `mb wallets coin <mint>`, `mb wallets life <mint>` (its whole life), `mb wallets methods`, `mb wallets scan [--channel] [--tier] [--family] [--min-size] [--sort] [--limit] [--offset]` (the coordination scanner), `mb wallets group <id>`, `mb wallets reports [--limit]` (the newest graduates read), `mb wallets validation [--md]`; owner: `mb wallets validate`, `mb wallets pairs --out <dir>`, `mb wallets model [install <dir>]`.
    Wallets {
        #[command(subcommand)]
        cmd: wallets::WalletsCmd,
    },
    /// Whether there is code behind coins: `mb substance show <coin>|tag <slug>|overview|list|check <coin>`.
    Substance {
        #[command(subcommand)]
        cmd: substance::SubstanceCmd,
    },
    /// The culture radar: `mb culture status|trends|tag|leads|memos|emerging|read|run`.
    Culture {
        #[command(subcommand)]
        cmd: culture::CultureCmd,
    },
    /// pump.fun bounties for shared answers (owner): `mb go add|list|show|pause|resume|rm|retry`.
    Go {
        #[command(subcommand)]
        cmd: go::GoCmd,
    },
    /// The agent interface's `find`: list objects of a kind.
    Find {
        kind: String,
        /// Extra arguments as JSON, e.g. '{"subject": "market"}'.
        #[arg(long)]
        args: Option<String>,
    },
    /// The agent interface's `describe`: one object with its links.
    Describe { kind: String, id: String },
    /// The agent interface's `run`: a named action with JSON arguments.
    Run {
        action: String,
        #[arg(long)]
        args: Option<String>,
    },
}

#[derive(Subcommand)]
enum DatasetCmd {
    /// Replay the event log and write every feature vector in a range to
    /// Parquet, with a manifest (registry, range, instruments, rows,
    /// evidence, replay digest, git commit).
    Export {
        /// Start: UNIX seconds or RFC 3339.
        #[arg(long)]
        from: String,
        /// End: UNIX seconds or RFC 3339.
        #[arg(long)]
        to: String,
        /// A feature set ("core") or feature names, comma-separated.
        #[arg(long, value_delimiter = ',')]
        features: Option<Vec<String>>,
        /// Output folder (must not already hold a dataset).
        #[arg(long)]
        out: std::path::PathBuf,
        /// The brain's data folder.
        #[arg(long, env = "MB_DATA_DIR", default_value = "data")]
        data_dir: std::path::PathBuf,
    },
}

#[derive(Subcommand)]
enum ClientCmd {
    /// Create a client (or give it a new token). Run it in your own terminal:
    /// the token is printed once and never stored in plain text.
    Add {
        name: String,
        #[arg(long, default_value_t = 500.0)]
        daily_credits: f64,
        #[arg(long, default_value_t = 50)]
        max_pools: i32,
    },
    List,
    Revoke {
        name: String,
    },
}

#[derive(Subcommand)]
enum InterestCmd {
    /// Ask the brain to track pools.
    Add {
        pools: Vec<String>,
        /// Seconds to keep tracking them.
        #[arg(long, default_value_t = 86_400)]
        ttl: i64,
    },
    Remove {
        pools: Vec<String>,
    },
}

#[derive(Subcommand)]
enum EvidenceCmd {
    /// Show one item by hash (verified against its content hash).
    Show {
        hash: String,
        /// Print the stored bytes as text.
        #[arg(long)]
        raw: bool,
    },
    /// Most recent evidence.
    Recent {
        #[arg(long, default_value_t = 20)]
        limit: i64,
    },
}

#[derive(Subcommand)]
enum JobsCmd {
    Show { id: String },
    Cancel { id: String },
}

struct Api {
    http: reqwest::Client,
    base: String,
    token: Option<String>,
}

impl Api {
    async fn get(&self, path: &str) -> anyhow::Result<Value> {
        let mut r = self.http.get(format!("{}/api{path}", self.base));
        if let Some(t) = &self.token {
            r = r.bearer_auth(t);
        }
        Self::done(
            r.send()
                .await
                .with_context(|| format!("is the brain running at {}?", self.base))?,
        )
        .await
    }

    async fn post(&self, path: &str, body: Value) -> anyhow::Result<Value> {
        let mut r = self
            .http
            .post(format!("{}/api{path}", self.base))
            .json(&body);
        if let Some(t) = &self.token {
            r = r.bearer_auth(t);
        }
        Self::done(
            r.send()
                .await
                .with_context(|| format!("is the brain running at {}?", self.base))?,
        )
        .await
    }

    async fn delete(&self, path: &str, body: Value) -> anyhow::Result<Value> {
        let mut r = self
            .http
            .delete(format!("{}/api{path}", self.base))
            .json(&body);
        if let Some(t) = &self.token {
            r = r.bearer_auth(t);
        }
        Self::done(
            r.send()
                .await
                .with_context(|| format!("is the brain running at {}?", self.base))?,
        )
        .await
    }

    async fn done(r: reqwest::Response) -> anyhow::Result<Value> {
        let status = r.status();
        let v: Value = r.json().await.unwrap_or(Value::Null);
        if !status.is_success() {
            bail!(
                "{status}: {}",
                v["error"].as_str().unwrap_or("request failed")
            );
        }
        Ok(v)
    }
}

async fn venues(api: &Api, json: bool) -> anyhow::Result<()> {
    let v = api.get("/venues").await?;
    print(json, &v, print_venues);
    Ok(())
}

fn print_venues(v: &Value) {
    let num = |x: &Value| x.as_f64().unwrap_or(0.0);
    println!(
        "VENUES: {} tracked tokens, {} pools; screen {} without {}",
        v["tokens"],
        v["pools"],
        v["screen"].as_str().unwrap_or("?"),
        v["rules_left_out"]
            .as_array()
            .map(|a| a
                .iter()
                .filter_map(|x| x.as_str())
                .collect::<Vec<_>>()
                .join(", "))
            .unwrap_or_default()
    );
    println!(
        "{:<24} {:<10} {:<9} {:>6} {:>9} {:>7} {:>14} {:>14}",
        "dex", "venue", "support", "tokens", "canonical", "pools", "volume 24h $", "depth $"
    );
    for r in v["venues"].as_array().into_iter().flatten() {
        println!(
            "{:<24} {:<10} {:<9} {:>6} {:>9} {:>3}/{:<3} {:>14.0} {:>14.0}",
            r["dex"].as_str().unwrap_or("?"),
            r["venue"].as_str().unwrap_or("-"),
            r["support"].as_str().unwrap_or("none"),
            r["tokens"],
            r["canonical_tokens"],
            r["pools"],
            r["pools_known"],
            num(&r["volume_h24_usd"]),
            num(&r["depth_usd"]),
        );
    }
    let c = &v["refresh_cost"];
    println!(
        "pool refresh: {} credits in {} calls over 24 h ({} today)",
        num(&c["credits_24h"]),
        c["calls_24h"],
        num(&c["credits_today"])
    );
    let q = v["hop_quotes"].as_array().cloned().unwrap_or_default();
    if !q.is_empty() {
        println!("SOL/USDC hop (Jupiter, NOT MODELLED):");
        for x in q {
            println!(
                "  {} {} -> {} {}  impact {}%  {}{}",
                x["amount_in"].as_str().unwrap_or("?"),
                short(x["mint_in"].as_str().unwrap_or("")),
                x["amount_out"].as_str().unwrap_or("?"),
                short(x["mint_out"].as_str().unwrap_or("")),
                x["price_impact_pct"]
                    .as_f64()
                    .map(|p| format!("{p:.4}"))
                    .unwrap_or("?".into()),
                x["route_label"].as_str().unwrap_or(""),
                if x["stale"] == Value::Bool(true) {
                    format!("  STALE ({:.0} s old)", num(&x["age_s"]))
                } else {
                    String::new()
                }
            );
        }
    }
    println!("{}", v["source"].as_str().unwrap_or("Data: CoinGecko"));
}

fn short(mint: &str) -> &str {
    match mint {
        "So11111111111111111111111111111111111111112" => "SOL",
        "EPjFWdd5AufqSSqeM2qN1xzybapC8G4wEGGkZwyTDt1v" => "USDC",
        m => m,
    }
}

fn print(json: bool, v: &Value, human: impl FnOnce(&Value)) {
    if json {
        println!("{}", serde_json::to_string_pretty(v).unwrap_or_default());
    } else {
        human(v);
    }
}

fn age(v: &Value) -> String {
    match v.as_f64() {
        None => "never".into(),
        Some(s) if s < 120.0 => format!("{s:.0}s ago"),
        Some(s) if s < 7200.0 => format!("{:.0}m ago", s / 60.0),
        Some(s) => format!("{:.1}h ago", s / 3600.0),
    }
}

#[tokio::main]
async fn main() {
    let _ = rustls::crypto::aws_lc_rs::default_provider().install_default();
    let mut cli = Cli::parse();
    cli.token = owner_token(cli.token, std::env::var_os("MB_OWNER_TOKEN_FILE"));
    if let Err(e) = run(cli).await {
        eprintln!("mb: {e:#}");
        std::process::exit(1);
    }
}

/// The owner's token given, else the one in the file `MB_OWNER_TOKEN_FILE`
/// names (Docker Compose's, made on the first start).
fn owner_token(given: Option<String>, file: Option<std::ffi::OsString>) -> Option<String> {
    given.filter(|t| !t.trim().is_empty()).or_else(|| {
        let t = std::fs::read_to_string(file?).ok()?;
        Some(t.trim().to_string()).filter(|t| !t.is_empty())
    })
}

async fn run(cli: Cli) -> anyhow::Result<()> {
    let api = Api {
        http: reqwest::Client::builder()
            .timeout(Duration::from_secs(30))
            .build()?,
        base: cli.api.trim_end_matches('/').to_string(),
        token: cli
            .token
            .clone()
            .or(cli.agent_token.clone())
            .or(cli.dev_key.clone()),
    };
    let args = |a: Option<String>| -> anyhow::Result<Value> {
        match a {
            Some(a) => serde_json::from_str(&a).context("--args: a JSON object"),
            None => Ok(serde_json::json!({})),
        }
    };
    match cli.cmd {
        Cmd::Policy { cmd } => exec::policy(&api, cli.json, cmd).await?,
        Cmd::Kill { state, flatten } => exec::kill(&api, cli.json, state, flatten).await?,
        Cmd::Approvals { cmd } => approvals::approvals(&api, cli.json, cmd).await?,
        Cmd::Execution => exec::execution(&api, cli.json).await?,
        Cmd::Venues => venues(&api, cli.json).await?,
        Cmd::Anchors { limit } => anchors::anchors(&api, cli.json, limit).await?,
        Cmd::Verify {
            record,
            rpc,
            anchor_key,
        } => {
            if !anchors::verify(&api, cli.json, &record, rpc, anchor_key).await? {
                std::process::exit(1);
            }
        }
        Cmd::Dev { cmd } => dev::dev(&api, cli.json, cmd).await?,
        Cmd::Shadow { hours } => shadow::shadow(&api, cli.json, hours).await?,
        Cmd::Chat(a) => chat::chat(&api, cli.json, a).await?,
        Cmd::Ask { cmd } => ask::ask(&api, cli.json, cmd).await?,
        Cmd::Alerts { cmd } => alerts::alerts(&api, cli.json, cmd).await?,
        Cmd::Tags { cmd } => tags::tags(&api, cli.json, cmd).await?,
        Cmd::Narratives { cmd } => narratives::narratives(&api, cli.json, cmd).await?,
        Cmd::Substance { cmd } => substance::substance(&api, cli.json, cmd).await?,
        Cmd::Ownership(a) => ownership::ownership(&api, cli.json, a).await?,
        Cmd::Wallets { cmd } => wallets::wallets(&api, cli.json, cmd).await?,
        Cmd::Culture { cmd } => culture::culture(&api, cli.json, cmd).await?,
        Cmd::Go { cmd } => go::go(&api, cli.json, cmd).await?,
        Cmd::Measure { now } => shadow::measure(&api, cli.json, now).await?,
        Cmd::Calibrate { cmd } => calibrate::calibrate(&api, cli.json, cmd).await?,
        Cmd::Model { cmd } => model::model(&api, cli.json, cmd).await?,
        Cmd::Sim(a) => exec::sim(cli.json, a)?,
        Cmd::Search(a) => lab::search_cmd(cli.json, a)?,
        Cmd::Labels(a) => lab::labels_cmd(cli.json, a)?,
        Cmd::Report(a) => lab::report_cmd(cli.json, a)?,
        Cmd::Agenda { cmd, state, limit } => {
            mind::agenda(&api, cli.json, cmd, &state, limit).await?
        }
        Cmd::Discover {
            passed,
            failed,
            hours,
            limit,
        } => {
            let pass = if passed {
                Some(true)
            } else if failed {
                Some(false)
            } else {
                None
            };
            mind::discover(&api, cli.json, pass, hours, limit).await?
        }
        Cmd::Screen { pool, request } => mind::screen(&api, cli.json, &pool, request).await?,
        Cmd::Claims {
            subject,
            as_of,
            author,
        } => mind::claims(&api, cli.json, subject, as_of, author).await?,
        Cmd::Memo { cmd } => mind::memo(&api, cli.json, cmd).await?,
        Cmd::Attention { pool, limit } => mind::attention(&api, cli.json, pool, limit).await?,
        Cmd::Keys { cmd } => mind::keys(&api, cli.json, cmd).await?,
        Cmd::Settings { cmd } => mind::settings(&api, cli.json, cmd, "").await?,
        Cmd::Mandate { cmd } => mind::settings(&api, cli.json, cmd, "mandate.").await?,
        Cmd::Find { kind, args: a } => {
            let v = mind::find(&api, &kind, args(a)?).await?;
            println!("{}", serde_json::to_string_pretty(&v)?);
        }
        Cmd::Describe { kind, id } => {
            let v = mind::describe(&api, &kind, &id).await?;
            println!("{}", serde_json::to_string_pretty(&v)?);
        }
        Cmd::Run { action, args: a } => {
            let v = api
                .post(
                    "/agent/run",
                    serde_json::json!({"action": action, "args": args(a)?}),
                )
                .await?;
            println!("{}", serde_json::to_string_pretty(&v)?);
        }
        Cmd::Status => {
            let v = api.get("/status").await?;
            print(cli.json, &v, |v| {
                println!(
                    "brain {}  contract v{}",
                    v["version"].as_str().unwrap_or("?"),
                    v["contract"]
                );
                println!("\nfeeds");
                for (name, f) in v["feeds"].as_object().into_iter().flatten() {
                    let stale = if f["stale"].as_bool() == Some(true) {
                        "  STALE"
                    } else {
                        ""
                    };
                    println!(
                        "  {name:<16} {:<7} last event {:<10} {} events  {}{stale}",
                        f["state"].as_str().unwrap_or("?"),
                        age(&f["age_s"]),
                        f["events"],
                        f["detail"].as_str().unwrap_or("")
                    );
                }
                let g = &v["governor"];
                println!("\ncoingecko budget");
                println!(
                    "  today {:.0} of {:.0} credits ({:.1} on streams), {} calls in the last minute (limit {}), {} denied",
                    g["spent_today"].as_f64().unwrap_or(0.0),
                    g["daily_budget"].as_f64().unwrap_or(0.0),
                    g["spent_today_ws"].as_f64().unwrap_or(0.0),
                    g["calls_last_minute"],
                    g["rpm_limit"],
                    g["denied_today"]
                );
                if let (Some(u), Some(l)) =
                    (g["monthly_used"].as_f64(), g["monthly_limit"].as_f64())
                {
                    println!(
                        "  key this month: {u:.0} of {l:.0} used; month-end forecast {:.0}",
                        g["month_end_forecast"].as_f64().unwrap_or(0.0)
                    );
                }
                let e = &v["engine"];
                println!(
                    "\nengine  {}",
                    if e["connected"].as_bool() == Some(true) {
                        "connected"
                    } else {
                        "NOT CONNECTED"
                    }
                );
                println!(
                    "  sent {}  dropped {}  queue {}/{}",
                    e["sent"], e["dropped"], e["queue_len"], e["queue_capacity"]
                );
                if let Some(s) = e["stats"].as_object() {
                    let l = &s["latency_us"];
                    let a = &s["apply_ns"];
                    println!(
                        "  instruments {} (live {}, stale {})",
                        s["instruments"], s["live_instruments"], s["stale_instruments"]
                    );
                    println!(
                        "  available→engine µs  p50 {}  p99 {}  p99.9 {}  max {}",
                        l["p50"], l["p99"], l["p999"], l["max"]
                    );
                    println!(
                        "  apply ns             p50 {}  p99 {}  p99.9 {}",
                        a["p50"], a["p99"], a["p999"]
                    );
                }
                let r = &v["recorder"];
                println!(
                    "\nrecorder  seq {}  events {}  db rows {}  db errors {}  db queue {}",
                    r["last_seq"], r["events"], r["db_rows"], r["db_errors"], r["db_queue"]
                );
                let u = &v["universe"];
                println!(
                    "universe  tracked {}  hot {}  warm {}",
                    u["tracked"], u["hot"], u["warm"]
                );
            });
        }
        Cmd::Universe { tier } => {
            let mut v = api.get("/universe").await?;
            if let (Some(t), Some(arr)) = (&tier, v["pools"].as_array_mut()) {
                arr.retain(|p| p["tier"].as_str() == Some(t.as_str()));
            }
            print(cli.json, &v, |v| {
                println!(
                    "{:<5} {:<6} {:<12} {:<14} {:>14} {:>14} {:>6}  pool",
                    "id", "tier", "symbol", "dex", "reserve $", "vol 24h $", "tx 1h"
                );
                for p in v["pools"].as_array().into_iter().flatten() {
                    println!(
                        "{:<5} {:<6} {:<12} {:<14} {:>14.0} {:>14.0} {:>6}  {}",
                        p["instrument_id"],
                        p["tier"].as_str().unwrap_or(""),
                        p["symbol"]
                            .as_str()
                            .unwrap_or("")
                            .chars()
                            .take(12)
                            .collect::<String>(),
                        p["dex"].as_str().unwrap_or(""),
                        p["reserve_usd"].as_f64().unwrap_or(0.0),
                        p["volume_h24_usd"].as_f64().unwrap_or(0.0),
                        p["tx_h1"],
                        p["address"].as_str().unwrap_or("")
                    );
                }
            });
        }
        Cmd::Perceive { kinds, limit } => {
            let ws_base = api.base.replacen("http", "ws", 1);
            let mut url = format!("{ws_base}/api/events");
            if let Some(k) = &kinds {
                url.push_str(&format!("?kinds={k}"));
            }
            let mut req = url.into_client_request()?;
            if let Some(t) = &api.token {
                req.headers_mut()
                    .insert("authorization", format!("Bearer {t}").parse()?);
            }
            let (mut ws, _) = tokio_tungstenite::connect_async(req)
                .await
                .context("connecting to the event stream")?;
            let mut n = 0u64;
            while let Some(msg) = ws.next().await {
                let Message::Text(t) = msg? else { continue };
                let v: Value = serde_json::from_str(&t)?;
                if cli.json {
                    println!("{t}");
                } else if let Some(lag) = v.get("lagged") {
                    println!("… {lag} events skipped (slow reader)");
                } else {
                    let e = &v["event"];
                    let ev = e["evidence"]["hash"]
                        .as_str()
                        .map(|h| format!("{}…#{}", &h[..12], e["evidence"]["index"]))
                        .unwrap_or_else(|| "-".into());
                    let body = e["body"]
                        .as_object()
                        .and_then(|o| o.values().next())
                        .cloned()
                        .unwrap_or(Value::Null);
                    let brief = serde_json::to_string(&body).unwrap_or_default();
                    println!(
                        "#{:<8} {:<13} {:<14} inst {:<5} evidence {:<18} {}",
                        e["seq"],
                        v["kind"].as_str().unwrap_or(""),
                        e["source"].as_str().unwrap_or(""),
                        e["instrument"]
                            .as_u64()
                            .map(|x| x.to_string())
                            .unwrap_or("-".into()),
                        ev,
                        brief.chars().take(140).collect::<String>()
                    );
                }
                n += 1;
                if limit.is_some_and(|l| n >= l) {
                    break;
                }
            }
        }
        Cmd::Evidence { cmd } => match cmd {
            EvidenceCmd::Show { hash, raw } => {
                let v = api
                    .get(&format!(
                        "/evidence/{hash}{}",
                        if raw { "?raw=true" } else { "" }
                    ))
                    .await?;
                if raw && !cli.json {
                    println!("{}", v["body"].as_str().unwrap_or(""));
                } else {
                    print(cli.json, &v, |v| {
                        let m = &v["meta"];
                        println!(
                            "{} {}  status {}  fetched {}  {} bytes ({} stored), {} item(s), content hash verified",
                            m["source"].as_str().unwrap_or(""),
                            m["endpoint"].as_str().unwrap_or(""),
                            m["status"],
                            m["fetched_at"].as_str().unwrap_or(""),
                            m["bytes"],
                            m["stored_bytes"],
                            m["items"]
                        );
                        println!("params {}", m["params"]);
                        println!(
                            "{}",
                            serde_json::to_string_pretty(&v["body"])
                                .unwrap_or_default()
                                .chars()
                                .take(4000)
                                .collect::<String>()
                        );
                    });
                }
            }
            EvidenceCmd::Recent { limit } => {
                let v = api.get(&format!("/evidence?limit={limit}")).await?;
                print(cli.json, &v, |v| {
                    for e in v["evidence"].as_array().into_iter().flatten() {
                        println!(
                            "{}  {}  {:<14} {:<55} {:>4} {:>8} B",
                            e["hash_hex"].as_str().unwrap_or(""),
                            e["fetched_at"]
                                .as_str()
                                .unwrap_or("")
                                .get(..19)
                                .unwrap_or(""),
                            e["source"].as_str().unwrap_or(""),
                            e["endpoint"].as_str().unwrap_or(""),
                            e["status"],
                            e["bytes"]
                        );
                    }
                });
            }
        },
        Cmd::Probe { stream_seconds } => {
            let started = api
                .post(
                    "/jobs/probe",
                    serde_json::json!({ "stream_seconds": stream_seconds }),
                )
                .await?;
            let id = started["job"].as_str().context("no job id")?.to_string();
            if !cli.json {
                eprintln!("probe job {id} started");
            }
            let mut last = String::new();
            let job = loop {
                tokio::time::sleep(Duration::from_secs(2)).await;
                let j = api.get(&format!("/jobs/{id}")).await?;
                let p = j["progress"].as_str().unwrap_or("").to_string();
                if !cli.json && p != last {
                    eprintln!("  {p}");
                    last = p;
                }
                if matches!(j["status"].as_str(), Some("done" | "failed" | "cancelled")) {
                    break j;
                }
            };
            print(cli.json, &job, |j| {
                if j["status"] != "done" {
                    println!(
                        "probe {}: {}",
                        j["status"].as_str().unwrap_or(""),
                        j["error"].as_str().unwrap_or("")
                    );
                    return;
                }
                let r = &j["result"];
                println!(
                    "\n{:<40} {:>4} {:>7} {:>8} {:>6}  note",
                    "case", "ok", "status", "ms", "items"
                );
                for c in r["cases"].as_array().into_iter().flatten() {
                    println!(
                        "{:<40} {:>4} {:>7} {:>8} {:>6}  {}",
                        c["name"].as_str().unwrap_or(""),
                        if c["ok"] == true { "yes" } else { "NO" },
                        c["status"],
                        c["latency_ms"],
                        c["items"],
                        c["note"]
                            .as_str()
                            .unwrap_or("")
                            .chars()
                            .take(90)
                            .collect::<String>()
                    );
                }
                println!(
                    "\nhistory depth (pool {})",
                    r["reference_pool"].as_str().unwrap_or("")
                );
                for d in r["history_depth"].as_array().into_iter().flatten() {
                    println!(
                        "  {:<7} deepest with data: {} days  tried {}",
                        d["timeframe"].as_str().unwrap_or(""),
                        d["deepest_days_with_data"],
                        d["tried_days"]
                    );
                }
                println!("\nstreams");
                for s in r["streams"].as_array().into_iter().flatten() {
                    println!(
                        "  {:<24} {:>5} msgs in {}s = {:.1} credits  {}",
                        s["channel"].as_str().unwrap_or(""),
                        s["messages"],
                        s["seconds"],
                        s["credits"].as_f64().unwrap_or(0.0),
                        s["note"].as_str().unwrap_or("")
                    );
                }
                println!(
                    "\ncalls {}  key usage before {} after {}",
                    r["calls_made"], r["key_used_before"], r["key_used_after"]
                );
            });
        }
        Cmd::Jobs { cmd } => match cmd {
            None => {
                let v = api.get("/jobs").await?;
                print(cli.json, &v, |v| {
                    for j in v["jobs"].as_array().into_iter().flatten() {
                        println!(
                            "{}  {:<18} {:<9} {}  {}",
                            j["id"].as_str().unwrap_or(""),
                            j["kind"].as_str().unwrap_or(""),
                            j["status"].as_str().unwrap_or(""),
                            j["created_at"]
                                .as_str()
                                .unwrap_or("")
                                .get(..19)
                                .unwrap_or(""),
                            j["progress"].as_str().unwrap_or("")
                        );
                    }
                });
            }
            Some(JobsCmd::Show { id }) => {
                let v = api.get(&format!("/jobs/{id}")).await?;
                print(true, &v, |_| {});
            }
            Some(JobsCmd::Cancel { id }) => {
                let v = api.post(&format!("/jobs/{id}/cancel"), Value::Null).await?;
                print(cli.json, &v, |v| println!("cancelled: {}", v["cancelled"]));
            }
        },
        Cmd::Client { cmd } => match cmd {
            ClientCmd::Add {
                name,
                daily_credits,
                max_pools,
            } => {
                let v = api
                    .post(
                        "/clients",
                        serde_json::json!({ "name": name, "daily_credits": daily_credits, "max_pools": max_pools }),
                    )
                    .await?;
                print(cli.json, &v, |v| {
                    println!(
                        "client {} ({} credits a day, up to {} pools)",
                        v["name"].as_str().unwrap_or(""),
                        v["daily_credits"],
                        v["max_pools"]
                    );
                    println!("token (shown once): {}", v["token"].as_str().unwrap_or(""));
                });
            }
            ClientCmd::List => {
                let v = api.get("/clients").await?;
                print(cli.json, &v, |v| {
                    for c in v["clients"].as_array().into_iter().flatten() {
                        let k = &c["client"];
                        println!(
                            "{:<16} cap {:>6} credits/day  spent today {:>7.1}  pools {}/{}{}",
                            k["name"].as_str().unwrap_or(""),
                            k["daily_credits"],
                            c["spent_today"].as_f64().unwrap_or(0.0),
                            c["interest_pools"],
                            k["max_pools"],
                            if k["revoked_at"].is_null() {
                                ""
                            } else {
                                "  REVOKED"
                            }
                        );
                    }
                });
            }
            ClientCmd::Revoke { name } => {
                let v = api
                    .post(&format!("/clients/{name}/revoke"), Value::Null)
                    .await?;
                print(cli.json, &v, |v| println!("revoked: {}", v["revoked"]));
            }
        },
        Cmd::Interest { cmd } => {
            let v = match cmd {
                None => api.get("/v1/interest").await?,
                Some(InterestCmd::Add { pools, ttl }) => {
                    api.post(
                        "/v1/interest",
                        serde_json::json!({ "pools": pools, "ttl": ttl }),
                    )
                    .await?
                }
                Some(InterestCmd::Remove { pools }) => {
                    api.delete("/v1/interest", serde_json::json!({ "pools": pools }))
                        .await?
                }
            };
            print(true, &v, |_| {});
        }
        Cmd::Features { pool, at } => {
            let path = match at {
                Some(a) => format!("/v1/pools/{pool}/features?at={a}"),
                None => format!("/v1/pools/{pool}/features"),
            };
            let v = api.get(&path).await?;
            print(cli.json, &v, |v| {
                let vec = &v["vector"];
                println!(
                    "{}  at {}  registry {}",
                    v["pool"].as_str().unwrap_or(""),
                    vec["at"],
                    vec["registry"]
                        .as_str()
                        .unwrap_or("")
                        .get(..12)
                        .unwrap_or("")
                );
                for (k, x) in vec["values"].as_object().into_iter().flatten() {
                    match x.as_f64() {
                        Some(f) => println!("  {k:<22} {f:>16.6}"),
                        None => println!("  {k:<22} {:>16}", "—"),
                    }
                }
            });
        }
        Cmd::Replay { from, to } => {
            let v = api
                .post(
                    "/replay/verify",
                    serde_json::json!({ "from": from, "to": to }),
                )
                .await?;
            print(cli.json, &v, |v| {
                let r = &v["replay"];
                println!(
                    "replayed {} events ({} in range) from {} segments, {} restarts; {} vectors",
                    r["events_read"],
                    r["events_in_range"],
                    r["segments"],
                    r["resets"],
                    r["vectors"]
                );
                println!(
                    "stored live: {}   identical: {}   different: {}   only in replay: {}   only stored: {}",
                    v["stored"],
                    v["identical"],
                    v["different"],
                    v["only_in_replay"],
                    v["only_stored"]
                );
                println!(
                    "byte-identical: {}   digest {}",
                    v["byte_identical"],
                    r["digest"].as_str().unwrap_or("")
                );
            });
        }
        Cmd::Dataset {
            cmd:
                DatasetCmd::Export {
                    from,
                    to,
                    features,
                    out,
                    data_dir,
                },
        } => {
            let from = mb_dataset::parse_time(&from).context("--from: UNIX seconds or RFC 3339")?;
            let to = mb_dataset::parse_time(&to).context("--to: UNIX seconds or RFC 3339")?;
            let events = data_dir.join("events");
            let m = tokio::task::spawn_blocking(move || {
                mb_dataset::export(&mb_dataset::Request {
                    events: &events,
                    from,
                    to,
                    features,
                    out: &out,
                    git_commit: env!("MB_GIT_COMMIT").to_string(),
                })
                .map(|m| (m, out))
            })
            .await??;
            let (m, out) = m;
            let v = serde_json::to_value(&m)?;
            print(cli.json, &v, |_| {
                println!(
                    "{} rows, {} instruments, {} features -> {}",
                    m.rows,
                    m.instruments.len(),
                    m.features.len(),
                    out.display()
                );
                println!(
                    "replayed {} events from {} segments; {} stored responses behind them",
                    m.replay.events_read, m.replay.segments, m.evidence.count
                );
                println!("registry {}  digest {}", m.registry, m.replay.digest);
            });
        }
    }
    Ok(())
}

#[cfg(test)]
mod venue_tests {
    use super::*;

    #[test]
    fn shadow_and_measure_parse() {
        let cli = Cli::try_parse_from(["mb", "shadow", "--hours", "24", "--json"]).unwrap();
        assert!(cli.json && matches!(cli.cmd, Cmd::Shadow { hours: Some(24) }));
        let cli = Cli::try_parse_from(["mb", "chat", "what is open?", "--scope", "memo", "--json"])
            .unwrap();
        assert!(cli.json);
        let Cmd::Chat(a) = cli.cmd else { panic!() };
        assert_eq!(a.message.as_deref(), Some("what is open?"));
        assert_eq!(a.scope.as_deref(), Some("memo"));
        assert!(a.cmd.is_none());
        let cli = Cli::try_parse_from(["mb", "chat", "list"]).unwrap();
        assert!(matches!(
            cli.cmd,
            Cmd::Chat(chat::ChatArgs {
                cmd: Some(chat::ChatCmd::List),
                ..
            })
        ));
        let cli = Cli::try_parse_from(["mb", "chat", "more", "--conversation", "7"]).unwrap();
        assert!(matches!(
            cli.cmd,
            Cmd::Chat(chat::ChatArgs {
                conversation: Some(7),
                ..
            })
        ));
        assert!(Cli::try_parse_from(["mb", "chat", "x", "--scope", "owner"]).is_err());
        let cli = Cli::try_parse_from(["mb", "measure", "--now"]).unwrap();
        assert!(matches!(cli.cmd, Cmd::Measure { now: true }));
        let cli = Cli::try_parse_from(["mb", "measure", "--json"]).unwrap();
        assert!(cli.json && matches!(cli.cmd, Cmd::Measure { now: false }));
    }

    #[test]
    fn ask_insights_parses() {
        let cli = Cli::try_parse_from(["mb", "ask", "insights", "--days", "3", "--json"]).unwrap();
        assert!(cli.json);
        assert!(matches!(
            cli.cmd,
            Cmd::Ask {
                cmd: ask::AskCmd::Insights { days: 3 }
            }
        ));
        let cli = Cli::try_parse_from(["mb", "ask", "insights"]).unwrap();
        assert!(matches!(
            cli.cmd,
            Cmd::Ask {
                cmd: ask::AskCmd::Insights { days: 7 }
            }
        ));
    }

    #[test]
    fn shares_and_alerts_parse() {
        let cli = Cli::try_parse_from(["mb", "ask", "shares", "list", "--limit", "5"]).unwrap();
        assert!(matches!(
            cli.cmd,
            Cmd::Ask {
                cmd: ask::AskCmd::Shares {
                    cmd: share::SharesCmd::List { limit: 5 }
                }
            }
        ));
        let cli =
            Cli::try_parse_from(["mb", "ask", "shares", "rm", "AbCdEfGhIjKlMnOpQrStUv"]).unwrap();
        assert!(matches!(
            cli.cmd,
            Cmd::Ask {
                cmd: ask::AskCmd::Shares {
                    cmd: share::SharesCmd::Rm { .. }
                }
            }
        ));
        let cli = Cli::try_parse_from(["mb", "alerts", "list", "--json"]).unwrap();
        assert!(
            cli.json
                && matches!(
                    cli.cmd,
                    Cmd::Alerts {
                        cmd: alerts::AlertsCmd::List { days: 7 }
                    }
                )
        );
        let cli = Cli::try_parse_from(["mb", "alerts", "rm", "post:4"]).unwrap();
        assert!(matches!(
            cli.cmd,
            Cmd::Alerts {
                cmd: alerts::AlertsCmd::Rm { .. }
            }
        ));
    }

    #[test]
    fn tags_lock_parses() {
        // TM-70: the owner locks a popular tag.
        let cli = Cli::try_parse_from(["mb", "tags", "lock", "pope-leo"]).unwrap();
        match cli.cmd {
            Cmd::Tags { cmd } => assert_eq!(
                cmd,
                tags::TagsCmd::Lock {
                    slug: "pope-leo".into()
                }
            ),
            _ => panic!("not tags"),
        }
        assert!(Cli::try_parse_from(["mb", "tags", "unlock", "pope-leo"]).is_ok());
        assert!(Cli::try_parse_from(["mb", "tags", "lock"]).is_err());
    }

    #[test]
    fn tags_parse() {
        let cli =
            Cli::try_parse_from(["mb", "tags", "merge", "leo-xiv", "pope-leo", "--json"]).unwrap();
        assert!(cli.json);
        match cli.cmd {
            Cmd::Tags { cmd } => assert_eq!(
                cmd,
                tags::TagsCmd::Merge {
                    from: "leo-xiv".into(),
                    into: "pope-leo".into()
                }
            ),
            _ => panic!("not tags"),
        }
        let cli = Cli::try_parse_from([
            "mb",
            "tags",
            "add",
            "Pope Leo",
            "--parent",
            "people",
            "--description",
            "The new pope.",
        ])
        .unwrap();
        assert!(matches!(
            cli.cmd,
            Cmd::Tags {
                cmd: tags::TagsCmd::Add { .. }
            }
        ));
        let cli = Cli::try_parse_from(["mb", "tags", "list", "--all"]).unwrap();
        assert!(matches!(
            cli.cmd,
            Cmd::Tags {
                cmd: tags::TagsCmd::List { all: true }
            }
        ));
        assert!(Cli::try_parse_from(["mb", "tags", "accept", "x"]).is_err());
        let cli = Cli::try_parse_from(["mb", "tags", "approve", "moo-deng"]).unwrap();
        assert!(matches!(
            cli.cmd,
            Cmd::Tags {
                cmd: tags::TagsCmd::Approve { ref slug }
            } if slug == "moo-deng"
        ));
    }

    #[test]
    fn ownership_parses() {
        let cli = Cli::try_parse_from([
            "mb",
            "ownership",
            "31Y7i844YXjtiSkMz74NubPHTcfVVFLXSCStbhvvpump",
            "--at",
            "15m",
            "--depth",
            "30",
            "--json",
        ])
        .unwrap();
        assert!(cli.json);
        match cli.cmd {
            Cmd::Ownership(a) => {
                assert_eq!(a.at.as_deref(), Some("15m"));
                assert_eq!(a.depth, Some(30));
            }
            _ => panic!("not ownership"),
        }
        assert!(Cli::try_parse_from(["mb", "ownership"]).is_err());
        let cli = Cli::try_parse_from(["mb", "wallets", "together", "A", "B", "--json"]).unwrap();
        assert!(cli.json);
        assert!(matches!(
            cli.cmd,
            Cmd::Wallets {
                cmd: wallets::WalletsCmd::Together { .. }
            }
        ));
        let cli = Cli::try_parse_from(["mb", "wallets", "show", "W", "--deep"]).unwrap();
        assert!(matches!(
            cli.cmd,
            Cmd::Wallets {
                cmd: wallets::WalletsCmd::Show { deep: true, .. }
            }
        ));
        assert!(Cli::try_parse_from(["mb", "wallets", "coin"]).is_err());
        let cli = Cli::try_parse_from([
            "mb",
            "wallets",
            "scan",
            "--channel",
            "coordination",
            "--min-size",
            "3",
            "--json",
        ])
        .unwrap();
        assert!(cli.json);
        match &cli.cmd {
            Cmd::Wallets {
                cmd: c @ wallets::WalletsCmd::Scan { .. },
            } => assert_eq!(
                wallets::path(c),
                "/v1/wallets/scan?channel=coordination&min_size=3"
            ),
            _ => panic!("not the scanner"),
        }
        assert!(Cli::try_parse_from(["mb", "wallets", "scan", "--channel", "owners"]).is_err());
        assert!(Cli::try_parse_from(["mb", "wallets", "scan", "--family", "a&b"]).is_err());
        assert!(Cli::try_parse_from(["mb", "wallets", "group"]).is_err());
        let cli =
            Cli::try_parse_from(["mb", "wallets", "reports", "--limit", "5", "--json"]).unwrap();
        match &cli.cmd {
            Cmd::Wallets {
                cmd: c @ wallets::WalletsCmd::Reports { .. },
            } => assert_eq!(wallets::path(c), "/v1/wallets/reports?limit=5"),
            _ => panic!("not the reports"),
        }
        assert!(matches!(
            Cli::try_parse_from(["mb", "wallets", "group", "0123abcd"])
                .unwrap()
                .cmd,
            Cmd::Wallets {
                cmd: wallets::WalletsCmd::Group { .. }
            }
        ));
        let cli =
            Cli::try_parse_from(["mb", "wallets", "model", "install", "out/pairs/model"]).unwrap();
        assert!(matches!(
            cli.cmd,
            Cmd::Wallets {
                cmd: wallets::WalletsCmd::Model {
                    cmd: Some(wallets::ModelCmd::Install { .. })
                }
            }
        ));
        assert!(
            Cli::try_parse_from(["mb", "wallets", "pairs"]).is_err(),
            "--out"
        );
        // For now the section is for holders: a developer key is a flag of
        // its own (MB_DEV_KEY in the environment), and the help says so.
        let cli =
            Cli::try_parse_from(["mb", "wallets", "methods", "--dev-key", "mbd_test"]).unwrap();
        assert_eq!(cli.dev_key.as_deref(), Some("mbd_test"));
        use clap::CommandFactory;
        let mut cmd = Cli::command();
        let help = cmd
            .find_subcommand_mut("wallets")
            .unwrap()
            .render_long_help()
            .to_string();
        assert!(help.contains("currently for its token's holders"), "{help}");
        assert!(help.contains("MB_DEV_KEY"), "{help}");
    }

    #[test]
    fn the_owners_token_comes_from_the_file_when_none_is_given() {
        let dir = tempfile::tempdir().unwrap();
        let f = dir.path().join("t");
        std::fs::write(&f, "kept\n").unwrap();
        let file = || Some(f.clone().into_os_string());
        assert_eq!(
            owner_token(Some("given".into()), file()).as_deref(),
            Some("given")
        );
        assert_eq!(
            owner_token(Some("".into()), file()).as_deref(),
            Some("kept")
        );
        assert_eq!(owner_token(None, file()).as_deref(), Some("kept"));
        assert_eq!(owner_token(None, None), None);
        assert_eq!(
            owner_token(None, Some(dir.path().join("no").into_os_string())),
            None
        );
    }

    #[test]
    fn substance_parses() {
        let cli =
            Cli::try_parse_from(["mb", "substance", "tag", "ai", "--days", "7", "--json"]).unwrap();
        assert!(cli.json);
        match cli.cmd {
            Cmd::Substance { cmd } => assert_eq!(
                cmd,
                substance::SubstanceCmd::Tag {
                    slug: "ai".into(),
                    days: 7
                }
            ),
            _ => panic!("not substance"),
        }
        let cli = Cli::try_parse_from(["mb", "substance", "list", "--class", "developer"]).unwrap();
        assert!(matches!(
            cli.cmd,
            Cmd::Substance {
                cmd: substance::SubstanceCmd::List { limit: 30, .. }
            }
        ));
        assert!(Cli::try_parse_from(["mb", "substance", "check"]).is_err());
        assert!(Cli::try_parse_from(["mb", "substance", "overview"]).is_ok());
    }

    #[test]
    fn narratives_backfill_parses() {
        use narratives::{BackfillCmd as B, NarrativesCmd as N};
        let cmd = |a: &[&str]| match Cli::try_parse_from(a).unwrap().cmd {
            Cmd::Narratives { cmd } => cmd,
            _ => panic!("not narratives"),
        };
        assert_eq!(
            cmd(&[
                "mb",
                "narratives",
                "backfill",
                "plan",
                "--days",
                "21",
                "--json"
            ]),
            N::Backfill {
                cmd: B::Plan { days: 21 }
            }
        );
        assert_eq!(
            cmd(&["mb", "narratives", "backfill", "start"]),
            N::Backfill {
                cmd: B::Start { days: 14 }
            }
        );
        assert_eq!(
            cmd(&["mb", "narratives", "backfill", "status"]),
            N::Backfill { cmd: B::Status }
        );
        assert_eq!(
            cmd(&["mb", "narratives", "backfill", "stop"]),
            N::Backfill { cmd: B::Stop }
        );
        assert!(
            Cli::try_parse_from(["mb", "narratives", "backfill", "plan", "--days", "x"]).is_err()
        );
        assert!(Cli::try_parse_from(["mb", "narratives", "backfill"]).is_err());
        assert_eq!(
            cmd(&["mb", "narratives", "breadth", "hat-cat", "--days", "28"]),
            N::Breadth(breadth::BreadthArgs {
                slug: Some("hat-cat".into()),
                days: 28
            })
        );
        assert_eq!(
            cmd(&["mb", "narratives", "breadth"]),
            N::Breadth(breadth::BreadthArgs {
                slug: None,
                days: 7
            })
        );
        assert_eq!(
            cmd(&["mb", "narratives", "rotation", "--level", "culture"]),
            N::Rotation(breadth::RotationArgs {
                level: "culture".into()
            })
        );
        let cli = Cli::try_parse_from(["mb", "narratives", "breadth", "--json"]).unwrap();
        assert!(cli.json);
    }

    #[test]
    fn narratives_by_a_measure_parses() {
        use narratives::NarrativesCmd as N;
        let cmd = |a: &[&str]| match Cli::try_parse_from(a).unwrap().cmd {
            Cmd::Narratives { cmd } => cmd,
            _ => panic!("not narratives"),
        };
        assert_eq!(
            cmd(&["mb", "narratives", "now"]),
            N::Now {
                days: 7,
                by: "people".into(),
                limit: 20
            }
        );
        assert_eq!(
            cmd(&[
                "mb",
                "narratives",
                "now",
                "--by",
                "volume",
                "--days",
                "1",
                "--json"
            ]),
            N::Now {
                days: 1,
                by: "volume".into(),
                limit: 20
            }
        );
        assert_eq!(
            cmd(&[
                "mb",
                "narratives",
                "coins",
                "ai",
                "--by",
                "pool_sol",
                "--top",
                "10"
            ]),
            N::Coins {
                slug: "ai".into(),
                days: 7,
                by: "pool_sol".into(),
                top: 10
            }
        );
        assert_eq!(cmd(&["mb", "narratives", "volume"]), N::Volume);
        assert!(Cli::try_parse_from(["mb", "narratives", "now", "--by", "usd"]).is_err());
        assert!(Cli::try_parse_from(["mb", "narratives", "now", "--days", "40"]).is_err());
        assert!(Cli::try_parse_from(["mb", "narratives", "coins"]).is_err());
        assert!(Cli::try_parse_from(["mb", "narratives", "coins", "ai", "--top", "0"]).is_err());
    }

    #[test]
    fn culture_parses() {
        use culture::CultureCmd as C;
        let cli = Cli::try_parse_from(["mb", "culture", "status", "--json"]).unwrap();
        assert!(cli.json);
        assert!(matches!(cli.cmd, Cmd::Culture { cmd: C::Status }));
        let cli = Cli::try_parse_from([
            "mb", "culture", "trends", "--hours", "12", "--source", "bluesky",
        ])
        .unwrap();
        match cli.cmd {
            Cmd::Culture { cmd } => assert_eq!(
                cmd,
                C::Trends {
                    hours: 12,
                    source: Some("bluesky".into())
                }
            ),
            _ => panic!("not culture"),
        }
        let cli = Cli::try_parse_from(["mb", "culture", "tag", "hat-cat"]).unwrap();
        match cli.cmd {
            Cmd::Culture { cmd } => assert_eq!(
                cmd,
                C::Tag {
                    slug: "hat-cat".into(),
                    days: 30
                }
            ),
            _ => panic!("not culture"),
        }
        let cli =
            Cli::try_parse_from(["mb", "culture", "read", "gdelt", "--tag", "hat-cat"]).unwrap();
        match cli.cmd {
            Cmd::Culture { cmd } => assert_eq!(
                cmd,
                C::Read {
                    source: "gdelt".into(),
                    tag: Some("hat-cat".into())
                }
            ),
            _ => panic!("not culture"),
        }
        for c in [["mb", "culture", "leads"], ["mb", "culture", "run"]] {
            assert!(Cli::try_parse_from(c).is_ok());
        }
        assert!(Cli::try_parse_from(["mb", "culture", "read"]).is_err());
        assert!(Cli::try_parse_from(["mb", "culture", "trends", "--hours", "x"]).is_err());
        // TM-81: the owner hides a trend or a phenomenon line.
        let cli = Cli::try_parse_from(["mb", "culture", "hide", "--trend", "42"]).unwrap();
        match cli.cmd {
            Cmd::Culture { cmd } => assert_eq!(
                cmd,
                culture::CultureCmd::Hide {
                    trend: Some(42),
                    phenomenon: None,
                    show: false
                }
            ),
            _ => panic!("not culture"),
        }
        assert!(Cli::try_parse_from(["mb", "culture", "hide"]).is_err());
        assert!(
            Cli::try_parse_from(["mb", "culture", "hide", "--trend", "1", "--phenomenon", "x"])
                .is_err()
        );
        assert!(
            Cli::try_parse_from(["mb", "culture", "hide", "--phenomenon", "hat-cat", "--show"])
                .is_ok()
        );
    }

    #[test]
    fn calibrate_parses_and_prints() {
        use calibrate::CalibrateCmd as C;
        let cli = Cli::try_parse_from([
            "mb",
            "calibrate",
            "live",
            "--pools",
            "3,7",
            "--trades",
            "10",
            "--size",
            "0.01",
        ])
        .unwrap();
        let Cmd::Calibrate {
            cmd:
                C::Live {
                    pools,
                    trades,
                    size,
                    hours,
                    confirm,
                },
        } = cli.cmd
        else {
            panic!("not calibrate live");
        };
        assert_eq!(
            (pools.clone(), trades, size, hours, confirm),
            (vec![3, 7], 10, 0.01, 24.0, false)
        );
        assert_eq!(
            calibrate::body(&pools, trades, size, hours, confirm),
            serde_json::json!({"pools": [3, 7], "trades": 10, "size_sol": 0.01, "hours": 24.0, "confirm": false})
        );
        // Pools are required.
        assert!(Cli::try_parse_from(["mb", "calibrate", "live"]).is_err());
        let cli =
            Cli::try_parse_from(["mb", "calibrate", "ledger", "--hours", "48", "--json"]).unwrap();
        assert!(
            cli.json
                && matches!(
                    cli.cmd,
                    Cmd::Calibrate {
                        cmd: C::Ledger { hours: Some(48) }
                    }
                )
        );
        assert!(matches!(
            Cli::try_parse_from(["mb", "calibrate", "fit"]).unwrap().cmd,
            Cmd::Calibrate {
                cmd: C::Fit { hours: None }
            }
        ));
        // The printers take a real response's shape without panicking.
        calibrate::print_live(&serde_json::json!({
            "gates": [{"gate": "live", "pass": false, "detail": "off"}],
            "policies": [{"name": "calibration-live-x", "mode": "live", "size": {"quote_per_trade": 0.02},
                          "limits": {"max_entries_per_hour": 2}, "expires_at": 1}],
            "loaded": false, "why_not": "a gate hasn't passed"}));
        calibrate::print_ledger(&serde_json::json!({
            "trades": 1,
            "pairs": [{"decided_at": 1, "pool": 3, "shortfall_lamports": -5,
                       "live": {"entry_ok": false, "failure": "not_landed"}, "paper": {}}],
            "fit": {"landing": {}, "costs": {}, "note": {}}}));
    }

    #[test]
    fn venues_takes_json_and_prints_a_report() {
        let cli = Cli::try_parse_from(["mb", "venues", "--json"]).unwrap();
        assert!(cli.json && matches!(cli.cmd, Cmd::Venues));
        // The report's shape (as the API returns it) prints without a panic,
        // stale hop quotes and missing fields included.
        print_venues(&serde_json::json!({
            "tokens": 3, "pools": 9, "screen": "abc", "rules_left_out": ["canonical"],
            "venues": [{"dex": "raydium", "venue": null, "support": "none", "tokens": 2,
                        "canonical_tokens": 1, "pools": 2, "pools_known": 5,
                        "volume_h24_usd": 70000.0, "depth_usd": 350000.0}, {}],
            "refresh_cost": {"credits_24h": 12.0, "calls_24h": 12, "credits_today": 3.0},
            "hop_quotes": [{"amount_in": "1000000000", "mint_in": "So11111111111111111111111111111111111111112",
                            "amount_out": "150000000", "mint_out": "EPjFWdd5AufqSSqeM2qN1xzybapC8G4wEGGkZwyTDt1v",
                            "price_impact_pct": 0.0002, "route_label": "x", "stale": true, "age_s": 95.0}],
            "source": "Pool, DEX and market data: CoinGecko. Hop quotes: Jupiter."
        }));
        print_venues(&serde_json::json!({}));
    }
}

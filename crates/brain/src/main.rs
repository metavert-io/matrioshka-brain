//! mb-brain: the control plane and (from Phase 4) System 2. In Phase 1 it
//! perceives: discovery and refresh from CoinGecko, live pool state from
//! Solana, everything recorded with evidence and forwarded to the engine.

mod agenda;
mod anchor;
mod attention;
mod backfill;
mod calibrate;
mod cgws;
mod config;
mod consolidate;
mod dbwriter;
mod engine_link;
mod featurizer;
mod feedset;
mod helius_usage;
mod journal_tail;
mod measure;
#[cfg(test)]
mod net_tests;
mod pools;
mod quotes;
mod recorder;
mod regime;
mod registry;
mod screener;
mod shadow;
mod solana;
mod tasks;
mod telemetry;
#[cfg(test)]
mod test_env;
mod tracked;
mod universe;

use std::sync::atomic::{AtomicBool, AtomicU64};
use std::sync::{Arc, RwLock};
use std::time::Duration;

use anyhow::Context;
use chrono::Utc;
use mb_perceive::coingecko::CoinGecko;
use mb_perceive::solana::meter::UsageMeter;
use mb_perceive::solana::rpc::Rpc;
use mb_perceive::{Governor, GovernorConfig};
use mb_service::{Service, Status};
use mb_store::Store;
use mb_types::now_us;
use tokio::sync::{broadcast, mpsc};

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    let _ = rustls::crypto::aws_lc_rs::default_provider().install_default();
    tracing_subscriber::fmt()
        .with_env_filter(
            tracing_subscriber::EnvFilter::try_from_default_env()
                .unwrap_or_else(|_| "info,sqlx=warn,hyper=warn".into()),
        )
        .init();
    let cfg = config::Config::from_env()?;
    std::fs::create_dir_all(&cfg.data_dir).context("creating the data directory")?;
    let started_at = now_us();

    let store = Store::connect(&cfg.database_url, &cfg.data_dir).await?;
    store.migrate().await?;
    let orphans = mb_store::jobs::fail_orphans(&store.pg).await?;
    if orphans > 0 {
        tracing::info!(orphans, "marked interrupted jobs as failed");
    }

    // Budget: resume today's spend (and the stream's part of it) from the ledger.
    let gov = Arc::new(
        resume_governor(
            &store,
            "coingecko",
            GovernorConfig {
                rpm: cfg.cg_rpm,
                daily_credits: cfg.daily_for(Utc::now().date_naive()),
                monthly_floor: cfg.cg_monthly_floor,
            },
        )
        .await,
    );
    let spent = gov.stats().spent_today;
    let cg = CoinGecko::new(&cfg.coingecko_key, gov.clone(), store.clone()).with_urls(
        cfg.coingecko_url.as_deref(),
        cfg.coingecko_ws_url.as_deref(),
    );
    match cg.key_usage().await {
        Ok((used, limit)) => tracing::info!(used, limit, spent_today = spent, "coingecko key"),
        Err(_) if !cg.has_key() => {}
        Err(e) => tracing::warn!(error = %e, "coingecko key check failed"),
    }

    let status = Arc::new(RwLock::new(Status {
        version: env!("CARGO_PKG_VERSION").into(),
        contract: mb_contracts::CONTRACT_VERSION,
        started_at,
        ..Default::default()
    }));
    note_missing_keys(
        &mut status.write().unwrap(),
        &mb_service::status::missing_keys(&|k| {
            std::env::var(k).is_ok_and(|v| !v.trim().is_empty())
        }),
    );
    let reg = registry::Shared::new();
    let (api_tx, _) = broadcast::channel(4096);
    let (emit_tx, emit_rx) = mpsc::channel(65_536);
    let (db_tx, db_rx) = mpsc::channel(200_000);
    let engine_cap = 65_536;
    let (engine_tx, engine_rx) = mpsc::channel(engine_cap);
    let engine_connected = Arc::new(AtomicBool::new(false));
    let engine_dropped = Arc::new(AtomicU64::new(0));

    let hub = mb_service::FeatureHub::default();
    let (feat_tx, feat_rx) = std::sync::mpsc::channel();
    let (feat_db_tx, feat_db_rx) = mpsc::channel(512);
    featurizer::spawn(feat_rx, hub.clone(), feat_db_tx, status.clone())?;
    tokio::spawn(featurizer::store(store.clone(), feat_db_rx));
    let describe = recorder::Describe::default();
    let rec = recorder::spawn(
        cfg.data_dir.join("events"),
        emit_rx,
        recorder::Outputs {
            engine: engine_tx,
            engine_connected: engine_connected.clone(),
            engine_dropped: engine_dropped.clone(),
            api: api_tx.clone(),
            db: db_tx,
            features: Some(feat_tx),
            describe: describe.clone(),
        },
        status.clone(),
    )?;
    // The feature engines start empty: once the end of the log is read
    // (seconds on a busy log, so off the startup path), describe pools and
    // tokens again for the brain's and, through the recorder, the engine's.
    {
        let (describe, dir, emit) = (
            describe.clone(),
            cfg.data_dir.join("events"),
            emit_tx.clone(),
        );
        tokio::spawn(async move {
            let d = describe.clone();
            let t = std::time::Instant::now();
            match tokio::task::spawn_blocking(move || d.load(&dir)).await {
                Ok(Ok(())) => {
                    let again = describe.again(mb_types::now_us());
                    tracing::info!(
                        n = again.len(),
                        ms = t.elapsed().as_millis() as u64,
                        "describing pools and tokens again"
                    );
                    for ev in again {
                        let _ = emit.send(ev).await;
                    }
                }
                Ok(Err(e)) => {
                    tracing::warn!(error = %e, "reading pool and token descriptions from the log failed")
                }
                Err(e) => {
                    tracing::warn!(error = %e, "reading pool and token descriptions panicked")
                }
            }
        });
    }
    tokio::spawn(dbwriter::run(
        store.clone(),
        reg.clone(),
        db_rx,
        status.clone(),
    ));
    // Perception. Every Helius request and stream byte is counted (the
    // engine's feed reports its own usage over the link).
    let helius_meter = Arc::new(UsageMeter::default());
    let (ctl_tx, ctl_rx) = mpsc::channel(256);
    let (cmd_tx, cmd_rx) = mpsc::unbounded_channel();
    let feed_live = Arc::new(AtomicBool::new(false));
    let reseed = Arc::new(tokio::sync::Notify::new());
    let pool_params: engine_link::ParamsCache = Default::default();
    tokio::spawn(engine_link::run(engine_link::Link {
        socket: cfg.engine_socket.clone(),
        rx: engine_rx,
        ctl_rx,
        cmd_rx,
        capacity: engine_cap,
        connected: engine_connected,
        dropped: engine_dropped,
        reg: reg.clone(),
        status: status.clone(),
        started_at,
        emit: emit_tx.clone(),
        describe: describe.clone(),
        feed_live: feed_live.clone(),
        reseed: reseed.clone(),
        meter: helius_meter.clone(),
        store: store.clone(),
        params: pool_params.clone(),
    }));
    let helius_rpc = |url: String| Rpc::new(url).with_meter(helius_meter.clone());
    // The chain feed: each hot token's top PumpSwap pools (C7), within the
    // feed's Helius budget.
    let limits = feedset::Limits::for_budget(
        cfg.feed_pools_per_token,
        cfg.feed_helius_daily_credits,
        cfg.feed_credits_per_account_day,
    );
    *reg.feed_limits.write().unwrap() = limits;
    tracing::info!(
        per_token = limits.per_token,
        max_pools = ?limits.max_pools,
        credits_at_max = limits
            .max_pools
            .map(|n| feedset::daily_credits(n, cfg.feed_credits_per_account_day)),
        "chain feed limits"
    );
    let ctx = universe::Ctx {
        cg: cg.clone(),
        store: store.clone(),
        reg: reg.clone(),
        emit: emit_tx.clone(),
        status: status.clone(),
        cfg: cfg.clone(),
        rpc: cfg.helius_http().map(helius_rpc),
    };
    ctx.reload().await?;
    // Tasks that emit events: stopped on shutdown so the recorder sees its
    // input close, drains and syncs the log before the process exits.
    let mut producers: Vec<tokio::task::JoinHandle<()>> = vec![];
    // The universe refreshes every 30 minutes, and soon after a client
    // registers interest (at most every 2 minutes).
    let interest_changed = Arc::new(tokio::sync::Notify::new());
    let watched = mb_service::Watched::default();
    {
        let c = ctx.clone();
        let wake = interest_changed.clone();
        producers.push(tokio::spawn(async move {
            loop {
                match c.refresh().await {
                    Ok(n) => tracing::info!(tracked = n, "universe refreshed"),
                    Err(e) => {
                        tracing::warn!(error = %e, "universe refresh failed");
                        c.status.write().unwrap().universe.last_error = Some(e.to_string());
                    }
                }
                tokio::time::sleep(Duration::from_secs(120)).await;
                tokio::select! {
                    _ = tokio::time::sleep(Duration::from_secs(28 * 60)) => {}
                    _ = wake.notified() => tracing::info!("client interest changed: refreshing the universe"),
                }
            }
        }));
    }
    // The attention pass: when a proposed policy loads, and every 5 minutes
    // (expired policies give their pools back even while discovery is out
    // of budget).
    let policies_changed = Arc::new(tokio::sync::Notify::new());
    {
        let c = ctx.clone();
        let wake = policies_changed.clone();
        producers.push(tokio::spawn(async move {
            tokio::time::sleep(Duration::from_secs(60)).await;
            loop {
                if let Err(e) = c.attention_pass().await {
                    tracing::warn!(error = %e, "attention pass failed");
                }
                tokio::select! {
                    _ = tokio::time::sleep(Duration::from_secs(300)) => {}
                    _ = wake.notified() => tracing::info!("a policy loaded: re-picking the hot set"),
                }
            }
        }));
    }
    macro_rules! periodic {
        ($name:literal, $delay:expr, $every:expr, $method:ident) => {{
            let c = ctx.clone();
            producers.push(tokio::spawn(async move {
                universe::every(
                    $name,
                    Duration::from_secs($delay),
                    Duration::from_secs($every),
                    || {
                        let c = c.clone();
                        async move {
                            let _ = c.$method().await;
                        }
                    },
                )
                .await
            }));
        }};
    }
    periodic!("sweep", 90, 300, sweep);
    periodic!("token_info", 60, 30, token_info);
    periodic!("bars", 120, 1800, bars);
    periodic!("trades", 150, 1800, trades);
    periodic!("reconcile", 600, 600, reconcile);
    periodic!("scout", 45, 120, scout);
    periodic!("screen", 75, 120, screen_pass);
    periodic!("agenda", 90, 60, agenda_pass);
    periodic!("consolidate", 300, 3600, consolidate);
    if cfg.tracked_daily_credits > 0.0 {
        producers.push(tokio::spawn(tracked::run(
            ctx.clone(),
            cfg.tracked_daily_credits,
        )));
    }
    if cfg.backfill_rpm > 0 {
        producers.push(tokio::spawn(backfill::run(ctx.clone(), cfg.backfill_rpm)));
    }
    // Every pool of each tracked token, and CoinGecko's DEX list (5.5).
    if cfg.pools_daily_credits > 0.0 {
        producers.push(tokio::spawn(pools::run(ctx.clone())));
    }
    // Jupiter quotes for the SOL/USDC hop (5.4).
    if cfg.quote_every_s > 0 {
        producers.push(tokio::spawn(quotes::run(quotes::QuoteCtx {
            jup: mb_perceive::jupiter::Jupiter::new(
                cfg.jupiter_url.as_deref(),
                cfg.jupiter_key.as_deref(),
                store.clone(),
            ),
            emit: emit_tx.clone(),
            status: status.clone(),
            sizes_sol: cfg.quote_sizes_sol.clone(),
            every: Duration::from_secs(cfg.quote_every_s),
            slippage_bps: cfg.quote_slippage_bps,
            gap: quotes::gap_for(cfg.jupiter_key.is_some()),
        })));
    }
    // Market-wide readings for the `mkt_*` features, about once a minute.
    producers.push(tokio::spawn(regime::run(regime::Ctx {
        vectors: hub.tx.subscribe(),
        reg: reg.clone(),
        store: store.clone(),
        emit: emit_tx.clone(),
    })));

    // Stream tasks hold open evidence batches; on shutdown they store them
    // before the process exits.
    let (shutdown_tx, shutdown_rx) = tokio::sync::watch::channel(false);
    let mut streams = vec![];
    if let Some(http) = cfg.helius_http() {
        tokio::spawn(calibrate::run(calibrate::Ctx {
            rpc: helius_rpc(http),
            reg: reg.clone(),
            store: store.clone(),
            status: status.clone(),
            ctl: ctl_tx.clone(),
            params: pool_params.clone(),
        }));
    }
    // The live adapter's RPC for shadow mode and measurement: every call
    // in the Helius meter.
    let chain_rpc = cfg.helius_http().map(|url| {
        let m = helius_meter.clone();
        mb_chain::ChainRpc::new(&url, None).with_meter(Arc::new(move |x: &str| m.rpc_call(x)))
    });
    // Shadow mode (6.9): paper intents simulated on mainnet, never sent.
    let shadow_tx = match (&chain_rpc, &cfg.shadow_payer) {
        (None, _) => {
            shadow::off(&status, mb_service::status::NEEDS_SOLANA);
            None
        }
        (Some(_), None) => {
            shadow::off(&status, "MB_SHADOW_PAYER not set");
            None
        }
        (Some(rpc), Some(payer)) => match payer.parse::<mb_chain::Address>() {
            Err(_) => {
                shadow::off(&status, "MB_SHADOW_PAYER is not an address");
                None
            }
            Ok(payer) => {
                let (tx, rx) = mpsc::channel(shadow::QUEUE);
                let w = shadow::Worker::new(
                    mb_chain::Shadow::new(rpc.clone(), payer),
                    cfg.shadow_per_hour,
                    Arc::new(shadow::BrainPools {
                        reg: reg.clone(),
                        params: pool_params.clone(),
                    }),
                    Duration::from_secs(cfg.shadow_max_age_s),
                    status.clone(),
                    Some(store.clone()),
                );
                tokio::spawn(shadow::run(w, rx, store.clone()));
                Some(tx)
            }
        },
    };
    tokio::spawn(journal_tail::run(
        cfg.journal_dir.clone(),
        store.clone(),
        status.clone(),
        shadow_tx,
    ));
    // Proof of foresight (8.3): records anchored on Solana, when on.
    {
        let network = cfg.anchor_network.name();
        {
            let mut st = status.write().unwrap();
            st.anchor.pinned_key = cfg.anchor_pin.clone();
            st.anchor.floor_lamports = cfg.anchor_min_lamports;
        }
        match (cfg.anchor, cfg.anchor_rpc()) {
            (false, _) => anchor::off(&status, network, "off: MB_ANCHOR is not 1"),
            (true, None) => anchor::off(&status, network, cfg.anchor_rpc_missing()),
            (true, Some(url)) => {
                let mut rpc = mb_chain::ChainRpc::new(&url, None);
                if cfg.anchor_rpc_url.is_none() {
                    let m = helius_meter.clone();
                    rpc = rpc.with_meter(Arc::new(move |x: &str| m.rpc_call(x)));
                }
                let chain = anchor::RpcChain::new(
                    rpc,
                    mb_chain::SocketSigner::new(&cfg.signer_socket),
                    cfg.anchor_cu_price,
                );
                tokio::spawn(
                    anchor::Job::new(chain, store.clone(), status.clone(), network)
                        .pinned(cfg.anchor_pin.clone())
                        .floor(cfg.anchor_min_lamports)
                        .run(),
                );
            }
        }
    }
    // Measurement (6.7): round trips to the RPC and the senders.
    let (measure_tx, measure_rx) = mpsc::channel(1);
    {
        let mut targets = vec![];
        if let Some(rpc) = &chain_rpc {
            targets.push(mb_chain::measure::Target::Rpc {
                label: "rpc".into(),
                rpc: rpc.clone(),
            });
        }
        for (i, u) in cfg.sender_urls.iter().enumerate() {
            targets.push(mb_chain::measure::Target::Ping {
                label: mb_chain::measure::sender_label(u, i),
                url: mb_chain::measure::ping_url(u),
            });
        }
        tokio::spawn(measure::run(
            measure::Ctx {
                targets,
                samples: cfg.measure_samples,
                gap: Duration::from_millis(200),
                every: (cfg.measure_every_min > 0)
                    .then(|| Duration::from_secs(cfg.measure_every_min * 60)),
                store: Some(store.clone()),
                status: status.clone(),
            },
            measure_rx,
        ));
    }
    if let (Some(http), Some(ws)) = (cfg.helius_http(), cfg.helius_ws()) {
        streams.push(tokio::spawn(solana::run(
            solana::SolCtx {
                rpc: helius_rpc(http),
                ws_url: ws,
                meter: helius_meter.clone(),
                reg: reg.clone(),
                store: store.clone(),
                emit: emit_tx.clone(),
                status: status.clone(),
                feed_live: feed_live.clone(),
                reseed: reseed.clone(),
            },
            shutdown_rx.clone(),
        )));
    } else {
        tracing::warn!("HELIUS_API_KEY not set: no live Solana state");
        no_solana(&mut status.write().unwrap());
    }
    if cg.has_key() {
        streams.push(tokio::spawn(cgws::run(
            cg.clone(),
            store.clone(),
            reg.clone(),
            emit_tx.clone(),
            status.clone(),
            cgws::StreamLimits {
                pools: cfg.ws_pools,
                daily_credits: cfg.ws_daily_credits,
                watched: watched.clone(),
                watched_max: cfg.ws_watched_max,
            },
            shutdown_rx,
        )));
    }
    tokio::spawn(helius_usage::run(helius_usage::Ctx {
        store: store.clone(),
        status: status.clone(),
        meter: helius_meter.clone(),
        enabled: cfg.helius_key.is_some(),
        plan: cfg.helius_plan.clone(),
        plan_credits_month: cfg.helius_monthly_credits,
    }));
    tokio::spawn(telemetry::run(store.clone(), status.clone(), gov.clone()));

    // API.
    let svc = Service::new(
        store.clone(),
        cg.clone(),
        &cfg.owner_token,
        cfg.data_dir.clone(),
        status.clone(),
        api_tx,
        hub,
    );
    let mut svc = svc;
    svc.interest_changed = interest_changed;
    svc.policies_changed = policies_changed;
    svc.watched = watched;
    svc.engine_ctl = Some(cmd_tx);
    svc.measure_now = Some(measure_tx);
    // The mandate panel (6.3, 6.11): the owner's Swig wallet on its
    // cluster; RPC calls counted in the Helius meter.
    svc.mandates = match cfg.mandate_rpc() {
        None => Err(format!(
            "no RPC for {}: the mandate panel needs a Solana RPC key (set HELIUS_API_KEY)",
            cfg.mandate_network.name()
        )),
        Some(url) => {
            let m = helius_meter.clone();
            let mut rpc = mb_chain::ChainRpc::new(&url, None);
            if cfg.mandate_rpc_url.is_none() {
                rpc = rpc.with_meter(Arc::new(move |x: &str| m.rpc_call(x)));
            }
            Ok(Arc::new(mb_service::mandate::Mandates::new(
                mb_service::mandate::MandateConfig {
                    network: cfg.mandate_network,
                    rpc,
                    signer_socket: cfg.signer_socket.clone(),
                    mandate_file: cfg.signer_mandate.clone(),
                    data_dir: cfg.data_dir.clone(),
                    confirm_wait: Duration::from_secs(45),
                    poll: Duration::from_millis(800),
                },
            )))
        }
    };
    // The owner's signer settings (the exit reserve) into its mandate.
    {
        let svc = svc.clone();
        tokio::spawn(async move {
            match svc.apply_signer_settings().await {
                Ok(v) => tracing::info!(signer = %v, "signer settings"),
                Err(e) => tracing::warn!(error = ?e, "signer settings"),
            }
        });
    }
    if cfg.owner_token.is_empty() {
        tracing::warn!("MB_OWNER_TOKEN not set: owner-only actions are disabled");
    }
    // The paper tournament (5.15): standings, promotion verdicts and
    // demotions, hourly (the stressed replays read the event log).
    {
        let svc = svc.clone();
        tokio::spawn(universe::every(
            "tournament",
            Duration::from_secs(600),
            Duration::from_secs(3600),
            move || {
                let svc = svc.clone();
                async move {
                    match svc.tournament_pass().await {
                        Ok(v) => tracing::info!(
                            judged = v["judged"].as_array().map_or(0, |a| a.len()),
                            demoted = %v["demoted"],
                            "tournament pass"
                        ),
                        Err(e) => tracing::warn!(error = ?e, "tournament pass failed"),
                    }
                }
            },
        ));
    }
    mb_service::community::spawn_jobs(&svc);
    mb_service::community::spawn_live(
        &svc,
        cfg.helius_http().map(helius_rpc),
        cfg.helius_ws(),
        helius_meter.clone(),
    );
    let app = mb_service::http::router(svc, cfg.web_dir.clone());
    let listener = tokio::net::TcpListener::bind(cfg.api_addr)
        .await
        .with_context(|| format!("binding {}", cfg.api_addr))?;
    tracing::info!(addr = %cfg.api_addr, "API listening");
    axum::serve(
        listener,
        app.into_make_service_with_connect_info::<std::net::SocketAddr>(),
    )
    .with_graceful_shutdown(async {
        let mut term = tokio::signal::unix::signal(tokio::signal::unix::SignalKind::terminate())
            .expect("SIGTERM handler");
        tokio::select! {
            _ = tokio::signal::ctrl_c() => {}
            _ = term.recv() => {}
        }
    })
    .await?;
    tracing::info!("shutting down: storing open stream evidence");
    let _ = shutdown_tx.send(true);
    // Streams get a few seconds to store their open evidence; any still
    // running after that is stopped, so it lets go of its event sender.
    let aborts: Vec<_> = streams.iter().map(|s| s.abort_handle()).collect();
    if tokio::time::timeout(
        Duration::from_secs(5),
        futures_util::future::join_all(streams),
    )
    .await
    .is_err()
    {
        tracing::warn!("streams did not stop within 5 s; stopping them");
        for a in aborts {
            a.abort();
        }
    }
    for p in &producers {
        p.abort();
    }
    for p in producers {
        let _ = p.await;
    }
    // Every Helius user has stopped: store the last minute's usage.
    let _ = tokio::time::timeout(
        Duration::from_secs(5),
        helius_usage::flush(&store, &helius_meter),
    )
    .await;
    drop(ctx);
    drop(emit_tx);
    // The recorder exits once every sender is gone, after syncing the log.
    let joined = tokio::task::spawn_blocking(move || rec.join());
    if tokio::time::timeout(Duration::from_secs(10), joined)
        .await
        .is_err()
    {
        tracing::warn!("recorder did not stop within 10 s");
    }
    Ok(())
}

/// A brain without a Solana RPC: both Solana feeds say why they're idle,
/// and the status lists what's off, so no screen fails silently.
fn no_solana(s: &mut mb_service::status::Status) {
    use mb_service::status::{NEEDS_SOLANA, NO_SOLANA_LIMIT};
    for feed in ["solana_ws", "solana_rpc"] {
        s.set_feed(feed, "idle", NEEDS_SOLANA);
    }
    if !s.limits.iter().any(|l| l == NO_SOLANA_LIMIT) {
        s.limits.push(NO_SOLANA_LIMIT.into());
    }
}

/// Every key that isn't set, once in the log and in `Status::limits`, with
/// what it would turn on (Solana's line is [`no_solana`]'s, which knows what
/// the brain does without it).
fn note_missing_keys(s: &mut Status, missing: &[mb_service::status::MissingKey]) {
    for m in missing {
        tracing::info!(key = m.key, "not set; it turns on: {}", m.what);
        match m.key {
            "HELIUS_API_KEY" => continue,
            "COINGECKO_API_KEY" => {
                for feed in ["coingecko_rest", "coingecko_ws"] {
                    s.set_feed(feed, "idle", mb_service::status::NEEDS_COINGECKO);
                }
            }
            _ => {}
        }
        s.limits
            .push(format!("{} isn't set. It turns on: {}", m.key, m.what));
    }
}

/// A governor that carries on from today's spend in the ledger: the total,
/// and the stream's share of it (so `/api/status` stays right after a
/// restart; the stream's own cut-off reads the ledger itself).
async fn resume_governor(store: &Store, provider: &str, cfg: GovernorConfig) -> Governor {
    let midnight = Utc::now()
        .date_naive()
        .and_hms_opt(0, 0, 0)
        .unwrap()
        .and_utc();
    let spent = store.credits_since(provider, midnight).await.unwrap_or(0.0);
    let ws = store
        .credits_since_like(provider, "ws:%", midnight)
        .await
        .unwrap_or(0.0);
    let gov = Governor::new(cfg, spent);
    gov.restore_ws(ws);
    gov
}

#[cfg(test)]
mod no_solana_tests {
    #[test]
    fn without_a_solana_key_the_status_says_what_is_off_and_why() {
        let mut s = mb_service::status::Status::default();
        super::no_solana(&mut s);
        super::no_solana(&mut s); // once is enough
        for feed in ["solana_ws", "solana_rpc"] {
            let f = &s.feeds[feed];
            assert_eq!(f.state, "idle");
            assert_eq!(f.detail, "needs a Solana RPC key: set HELIUS_API_KEY");
        }
        assert_eq!(s.limits.len(), 1);
        assert!(s.limits[0].contains("HELIUS_API_KEY"));
        assert!(s.limits[0].contains("screening"));
        let json = serde_json::to_value(&s).unwrap();
        assert_eq!(json["limits"][0], s.limits[0].as_str());
    }
}

#[cfg(test)]
mod missing_key_tests {
    use mb_service::status::{Status, missing_keys};

    #[test]
    fn every_missing_key_says_what_it_turns_on() {
        let names = |set: &[&str]| -> Vec<&str> {
            missing_keys(&|k| set.contains(&k))
                .iter()
                .map(|m| m.key)
                .collect()
        };
        let all = [
            "COINGECKO_API_KEY",
            "HELIUS_API_KEY",
            "ANTHROPIC_API_KEY",
            "MB_OWNER_TOKEN",
        ];
        assert_eq!(names(&[]), all);
        assert!(names(&all).is_empty());
        assert!(!names(&["MB_SOLANA_RPC_URL"]).contains(&"HELIUS_API_KEY"));
        let mut s = Status::default();
        super::note_missing_keys(&mut s, &missing_keys(&|_| false));
        assert_eq!(s.feeds["coingecko_rest"].state, "idle");
        assert!(s.feeds["coingecko_ws"].detail.contains("COINGECKO_API_KEY"));
        assert_eq!(s.limits.len(), 3, "Solana's line is no_solana's");
        assert!(s.limits.iter().all(|l| l.contains("turns on")));
    }
}

#[cfg(test)]
mod resume_tests {
    use super::*;

    #[tokio::test]
    async fn a_restart_keeps_todays_total_and_stream_spend() {
        let Some(e) = test_env::env(None).await else {
            return;
        };
        let store = &e.ctx.store;
        let provider = format!("cg-test-{}", now_us());
        let now = Utc::now();
        store
            .credit(
                now,
                &provider,
                "ws:OnchainTrade",
                "hot",
                30.0,
                Some(200),
                None,
            )
            .await
            .unwrap();
        store
            .credit(
                now,
                &provider,
                "/onchain/x",
                "backfill",
                12.0,
                Some(200),
                None,
            )
            .await
            .unwrap();
        // Yesterday's spend doesn't count.
        store
            .credit(
                now - chrono::Duration::days(1),
                &provider,
                "ws:OnchainTrade",
                "hot",
                99.0,
                Some(200),
                None,
            )
            .await
            .unwrap();
        let cfg = GovernorConfig {
            rpm: 100,
            daily_credits: 1000.0,
            monthly_floor: 0.0,
        };
        let s = resume_governor(store, &provider, cfg).await.stats();
        assert_eq!((s.spent_today, s.spent_today_ws), (42.0, 30.0));
        sqlx::query("DELETE FROM credit_ledger WHERE provider = $1")
            .bind(&provider)
            .execute(&store.pg)
            .await
            .unwrap();
    }
}

//! Measurement (Phase 6, 6.7): round trips from where the brain runs to
//! the RPC and the configured senders (`mb_chain::measure`), on a cadence
//! (`MB_MEASURE_EVERY_MIN`, 0 = only on request) and when the owner asks
//! (`mb measure --now`). Each is stored in `rpc_latency` and the latest is
//! shown in status. Endpoints are named by label, never by URL. RPC samples
//! are metered as Helius usage (2 × `MB_MEASURE_SAMPLES` calls a run).

use std::sync::{Arc, RwLock};
use std::time::Duration;

use chrono::Utc;
use mb_chain::measure::{Measured, Target, measure};
use mb_service::Status;
use mb_service::shadow::MeasureRequest;
use mb_store::Store;
use mb_store::shadow::LatencyRow;
use tokio::sync::mpsc;

pub struct Ctx {
    pub targets: Vec<Target>,
    pub samples: u32,
    /// Gap between samples.
    pub gap: Duration,
    /// None: only on request.
    pub every: Option<Duration>,
    pub store: Option<Store>,
    pub status: Arc<RwLock<Status>>,
}

/// One measurement as rows, stored and in status.
pub async fn once(ctx: &Ctx) -> anyhow::Result<Vec<LatencyRow>> {
    let at = Utc::now();
    let rows: Vec<LatencyRow> = measure(&ctx.targets, ctx.samples, ctx.gap)
        .await
        .into_iter()
        .map(|m| to_row(at, m))
        .collect();
    if let Some(s) = &ctx.store {
        mb_store::shadow::insert_latency(&s.pg, &rows).await?;
    }
    ctx.status.write().unwrap().measure = rows.clone();
    Ok(rows)
}

fn to_row(at: chrono::DateTime<Utc>, m: Measured) -> LatencyRow {
    LatencyRow {
        measured_at: at,
        target: m.target,
        method: m.method,
        samples: m.samples as i32,
        ok: m.ok as i32,
        p50_ms: m.p50_ms,
        p90_ms: m.p90_ms,
        min_ms: m.min_ms,
        max_ms: m.max_ms,
        error: m.error,
    }
}

pub async fn run(ctx: Ctx, mut rx: mpsc::Receiver<MeasureRequest>) {
    // The first run waits a minute, so a restart loop doesn't spend.
    let mut next = ctx
        .every
        .map(|_| tokio::time::Instant::now() + Duration::from_secs(60));
    loop {
        let req = tokio::select! {
            r = rx.recv() => match r {
                Some(r) => Some(r),
                None => return,
            },
            _ = async {
                match next {
                    Some(t) => tokio::time::sleep_until(t).await,
                    None => std::future::pending().await,
                }
            } => None,
        };
        let r = once(&ctx).await;
        if let Err(e) = &r {
            tracing::warn!(error = %e, "measurement failed");
        }
        match req {
            Some(reply) => {
                let _ = reply.send(r);
            }
            None => {
                next = ctx.every.map(|e| tokio::time::Instant::now() + e);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use mb_chain::ChainRpc;
    use mb_chain::measure::ping_url;
    use mb_fakes::FakeSolana;
    use mb_perceive::solana::meter::UsageMeter;
    use tokio::sync::oneshot;

    /// A request measures now: rows per target and method, in status,
    /// the RPC samples in the Helius meter.
    #[tokio::test]
    async fn a_request_measures_now_and_shows_in_status() {
        let node = FakeSolana::start();
        let meter = Arc::new(UsageMeter::default());
        let m = meter.clone();
        let rpc = ChainRpc::new(&node.url, None).with_meter(Arc::new(move |x: &str| m.rpc_call(x)));
        let status = Arc::new(RwLock::new(Status::default()));
        let ctx = Ctx {
            targets: vec![
                Target::Rpc {
                    label: "rpc".into(),
                    rpc,
                },
                Target::Ping {
                    label: "sender-0".into(),
                    url: ping_url(&format!("{}fast", node.url)),
                },
            ],
            samples: 3,
            gap: Duration::ZERO,
            every: None,
            store: None,
            status: status.clone(),
        };
        let (tx, rx) = mpsc::channel(1);
        let job = tokio::spawn(run(ctx, rx));
        let (rtx, rrx) = oneshot::channel();
        tx.send(rtx).await.unwrap();
        let rows = rrx.await.unwrap().unwrap();
        let got: Vec<(&str, &str, i32)> = rows
            .iter()
            .map(|r| (r.target.as_str(), r.method.as_str(), r.ok))
            .collect();
        assert_eq!(
            got,
            [
                ("rpc", "getSlot", 3),
                ("rpc", "getHealth", 3),
                ("sender-0", "ping", 3)
            ]
        );
        assert!(
            rows.iter()
                .all(|r| r.p50_ms.is_some() && r.p90_ms >= r.p50_ms)
        );
        assert_eq!(status.read().unwrap().measure, rows);
        assert_eq!(meter.take().rpc_calls, 6);
        drop(tx);
        job.await.unwrap();
    }

    /// Stored (needs `MB_TEST_DATABASE_URL`).
    #[tokio::test]
    async fn a_measurement_is_stored() {
        let Ok(url) = std::env::var("MB_TEST_DATABASE_URL") else {
            return eprintln!("MB_TEST_DATABASE_URL not set; skipped");
        };
        let dir = tempfile::tempdir().unwrap();
        let store = Store::connect(&url, dir.path()).await.unwrap();
        store.migrate().await.unwrap();
        let node = FakeSolana::start();
        let ctx = Ctx {
            targets: vec![Target::Rpc {
                label: "rpc".into(),
                rpc: ChainRpc::new(&node.url, None),
            }],
            samples: 2,
            gap: Duration::ZERO,
            every: None,
            store: Some(store.clone()),
            status: Arc::default(),
        };
        let rows = once(&ctx).await.unwrap();
        let latest = mb_store::shadow::latest_latency(&store.pg).await.unwrap();
        assert_eq!(latest.len(), 2);
        use chrono::SubsecRound;
        assert_eq!(latest[0].measured_at, rows[0].measured_at.trunc_subsecs(6));
    }
}

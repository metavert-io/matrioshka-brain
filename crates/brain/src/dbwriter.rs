//! Moves events from the recorder into TimescaleDB in batches.

use std::sync::{Arc, RwLock};
use std::time::Duration;

use chrono::Utc;
use mb_contracts::Event;
use mb_service::Status;
use mb_store::Store;
use tokio::sync::mpsc;

use crate::registry::Shared;

pub async fn run(
    store: Store,
    reg: Shared,
    mut rx: mpsc::Receiver<Event>,
    status: Arc<RwLock<Status>>,
) {
    let mut buf: Vec<Event> = Vec::with_capacity(2048);
    loop {
        let first = match tokio::time::timeout(Duration::from_secs(1), rx.recv()).await {
            Ok(Some(e)) => Some(e),
            Ok(None) => break,
            Err(_) => None,
        };
        if let Some(e) = first {
            buf.push(e);
        }
        while buf.len() < 2000 {
            match rx.try_recv() {
                Ok(e) => buf.push(e),
                Err(_) => break,
            }
        }
        if buf.is_empty() {
            continue;
        }
        let pool_of = |id| reg.pool_of(id);
        let mut result = mb_store::events::write(&store.pg, &buf, &pool_of).await;
        if result.is_err() {
            tokio::time::sleep(Duration::from_millis(500)).await;
            result = mb_store::events::write(&store.pg, &buf, &pool_of).await;
        }
        let failure = {
            let mut s = status.write().unwrap();
            s.recorder.db_queue = rx.len();
            match result {
                Ok(w) => {
                    s.recorder.db_rows += (w.trades
                        + w.bars
                        + w.stats
                        + w.reserves
                        + w.token_info
                        + w.holders
                        + w.price_refs
                        + w.network
                        + w.gaps) as u64;
                    None
                }
                Err(e) => {
                    s.recorder.db_errors += 1;
                    Some(e)
                }
            }
        };
        if let Some(e) = failure {
            tracing::error!(error = %e, events = buf.len(), "database write failed; events remain in the event log");
            let _ = store
                .gap(
                    Utc::now(),
                    "database_writer",
                    Some(buf.len() as i64),
                    &format!("write failed: {e}"),
                )
                .await;
        }
        buf.clear();
    }
}

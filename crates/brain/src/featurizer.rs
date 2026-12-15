//! Runs the feature engine live, on its own thread, over exactly the events
//! the recorder logged and in the same order, so replay reproduces it.
//! Vectors go to the API hub and the database (best effort: the log can
//! always recompute them).

use std::sync::mpsc::Receiver;
use std::sync::{Arc, RwLock};

use mb_contracts::Event;
use mb_features::{FeatureVector, Features};
use mb_service::{FeatureHub, Status};
use tokio::sync::mpsc;

pub fn spawn(
    rx: Receiver<Arc<Event>>,
    hub: FeatureHub,
    db: mpsc::Sender<Vec<FeatureVector>>,
    status: Arc<RwLock<Status>>,
) -> std::io::Result<std::thread::JoinHandle<()>> {
    status.write().unwrap().features.registry = mb_features::registry::hash_hex();
    std::thread::Builder::new()
        .name("features".into())
        .spawn(move || {
            let mut f = Features::new();
            let mut out = Vec::with_capacity(1024);
            let mut vectors = 0u64;
            let mut db_dropped = 0u64;
            for ev in rx {
                let resets = f.resets;
                f.on_event(&ev, &mut out);
                if f.resets != resets {
                    hub.clear();
                }
                if out.is_empty() {
                    continue;
                }
                vectors += out.len() as u64;
                // A batch can hold several boundaries; publish each separately.
                let last_at = out.last().map(|v| v.at);
                let mut start = 0;
                while start < out.len() {
                    let at = out[start].at;
                    let end = out[start..]
                        .iter()
                        .position(|v| v.at != at)
                        .map_or(out.len(), |p| start + p);
                    hub.publish(out[start..end].to_vec());
                    start = end;
                }
                if db.try_send(std::mem::take(&mut out)).is_err() {
                    db_dropped += 1;
                }
                if let Ok(mut s) = status.write() {
                    let fs = &mut s.features;
                    fs.events = f.events;
                    fs.vectors = vectors;
                    fs.instruments = f.instruments();
                    fs.last_at = last_at;
                    fs.db_dropped = db_dropped;
                    fs.resets = f.resets;
                }
            }
        })
}

/// Stores vectors in batches.
pub async fn store(store: mb_store::Store, mut rx: mpsc::Receiver<Vec<FeatureVector>>) {
    let hash = *mb_features::registry::HASH;
    while let Some(mut batch) = rx.recv().await {
        while let Ok(more) = rx.try_recv() {
            batch.extend(more);
            if batch.len() > 20_000 {
                break;
            }
        }
        if let Err(e) = mb_store::features::write(&store.pg, &hash, &batch).await {
            tracing::warn!(error = %e, n = batch.len(), "storing feature vectors failed");
        }
    }
}

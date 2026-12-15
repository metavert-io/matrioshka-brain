//! The latest feature vector per instrument, and a broadcast of each
//! boundary's vectors for WebSocket clients.

use std::collections::HashMap;
use std::sync::{Arc, RwLock};

use mb_features::FeatureVector;
use mb_types::InstrumentId;
use tokio::sync::broadcast;

#[derive(Clone)]
pub struct FeatureHub {
    latest: Arc<RwLock<HashMap<InstrumentId, FeatureVector>>>,
    pub tx: broadcast::Sender<Arc<Vec<FeatureVector>>>,
}

impl Default for FeatureHub {
    fn default() -> Self {
        FeatureHub {
            latest: Default::default(),
            tx: broadcast::channel(256).0,
        }
    }
}

impl FeatureHub {
    /// Publish one boundary's vectors.
    pub fn publish(&self, vs: Vec<FeatureVector>) {
        if vs.is_empty() {
            return;
        }
        {
            let mut l = self.latest.write().unwrap();
            for v in &vs {
                l.insert(v.instrument, v.clone());
            }
        }
        let _ = self.tx.send(Arc::new(vs));
    }

    pub fn latest(&self, id: InstrumentId) -> Option<FeatureVector> {
        self.latest.read().unwrap().get(&id).cloned()
    }

    /// Forget everything (a brain restart in replay never touches this; only live).
    pub fn clear(&self) {
        self.latest.write().unwrap().clear();
    }
}

/// A vector as JSON: values by name, NaN as null.
pub fn to_json(v: &FeatureVector) -> serde_json::Value {
    let mut m = serde_json::Map::new();
    for (d, x) in mb_features::FEATURES.iter().zip(v.values) {
        m.insert(
            d.name.into(),
            if x.is_finite() {
                serde_json::json!(x)
            } else {
                serde_json::Value::Null
            },
        );
    }
    serde_json::json!({
        "at": v.at,
        "instrument": v.instrument.0,
        "registry": mb_features::registry::hash_hex(),
        "values": m,
    })
}

/// Pools that `/stream` clients are watching right now, with a count of
/// watchers each. The brain's trade stream subscribes to them, so one paid
/// upstream subscription serves every client.
#[derive(Clone, Default)]
pub struct Watched {
    inner: Arc<std::sync::Mutex<HashMap<String, u32>>>,
}

impl Watched {
    /// Registers a client's pools until the returned guard is dropped.
    pub fn watch(&self, pools: Vec<String>) -> WatchGuard {
        let mut m = self.inner.lock().unwrap();
        for p in &pools {
            *m.entry(p.clone()).or_default() += 1;
        }
        WatchGuard {
            set: self.clone(),
            pools,
        }
    }

    /// Watched pools, most watched first, then by address.
    pub fn pools(&self) -> Vec<String> {
        let m = self.inner.lock().unwrap();
        let mut v: Vec<(&String, &u32)> = m.iter().collect();
        v.sort_by(|a, b| b.1.cmp(a.1).then(a.0.cmp(b.0)));
        v.into_iter().map(|x| x.0.clone()).collect()
    }
}

pub struct WatchGuard {
    set: Watched,
    pools: Vec<String>,
}

impl Drop for WatchGuard {
    fn drop(&mut self) {
        let mut m = self.set.inner.lock().unwrap();
        for p in &self.pools {
            if let Some(n) = m.get_mut(p) {
                *n -= 1;
                if *n == 0 {
                    m.remove(p);
                }
            }
        }
    }
}

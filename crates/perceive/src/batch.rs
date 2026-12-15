//! Evidence for streams: messages are grouped into one blob per feed per
//! minute. The blob's id is fixed when the minute opens, so each event can
//! point at (blob, index) the moment it arrives; the bytes are stored when the
//! minute closes.

use chrono::Utc;
use mb_contracts::EvidenceRef;
use mb_store::{EvidenceStore, NewEvidence};
use mb_types::Ts;
use uuid::Uuid;

pub struct StreamBatcher {
    feed: String,
    source: &'static str,
    session: Uuid,
    store: EvidenceStore,
    minute: i64,
    id: [u8; 32],
    buf: Vec<u8>,
    count: u32,
    opened_at: Ts,
    /// Batches opened so far; part of each batch id, so a batch closed early
    /// and a new one in the same minute never share an id.
    part: u64,
    pending: Vec<tokio::task::JoinHandle<()>>,
}

impl StreamBatcher {
    pub fn new(store: EvidenceStore, source: &'static str, feed: impl Into<String>) -> Self {
        StreamBatcher {
            feed: feed.into(),
            source,
            session: Uuid::new_v4(),
            store,
            minute: i64::MIN,
            id: [0; 32],
            buf: Vec::new(),
            count: 0,
            opened_at: 0,
            part: 0,
            pending: vec![],
        }
    }

    fn batch_id(&self, minute: i64) -> [u8; 32] {
        let mut h = blake3::Hasher::new();
        h.update(b"mb-stream-batch");
        h.update(self.feed.as_bytes());
        h.update(self.session.as_bytes());
        h.update(&minute.to_le_bytes());
        h.update(&self.part.to_le_bytes());
        *h.finalize().as_bytes()
    }

    /// Adds one raw message received at `now`; returns its evidence pointer.
    pub fn push(&mut self, raw: &[u8], now: Ts) -> EvidenceRef {
        let minute = now.div_euclid(60_000_000);
        if minute != self.minute || self.count == 0 {
            self.flush();
            self.minute = minute;
            self.part += 1;
            self.id = self.batch_id(minute);
            self.opened_at = now;
        }
        let index = self.count;
        self.buf.extend_from_slice(raw);
        self.buf.push(b'\n');
        self.count += 1;
        EvidenceRef {
            hash: self.id,
            index,
        }
    }

    /// Writes the open batch once its minute has passed, so a stream that goes
    /// quiet still gets its evidence stored. Call it on a timer.
    pub fn close_stale(&mut self, now: Ts) {
        if self.count > 0 && now.div_euclid(60_000_000) != self.minute {
            self.flush();
        }
    }

    /// Writes the open batch (if any) in the background.
    pub fn flush(&mut self) {
        if self.count == 0 {
            return;
        }
        let bytes = std::mem::take(&mut self.buf);
        let count = std::mem::replace(&mut self.count, 0);
        let store = self.store.clone();
        let id = self.id;
        let feed = self.feed.clone();
        let source = self.source;
        let opened = mb_store::ts(self.opened_at);
        self.pending.retain(|h| !h.is_finished());
        self.pending.push(tokio::spawn(async move {
            let r = store
                .put_with_id(
                    id,
                    NewEvidence {
                        source,
                        endpoint: &feed,
                        params: serde_json::json!({ "format": "jsonl", "opened_at": opened, "closed_at": Utc::now() }),
                        status: 200,
                        fetched_at: opened,
                        latency_ms: None,
                        items: count as i32,
                        bytes: &bytes,
                    },
                )
                .await;
            if let Err(e) = r {
                tracing::warn!(feed, error = %e, "storing stream evidence failed");
            }
        }));
    }

    /// Writes the open batch and waits for every write still in flight
    /// (for shutdown).
    pub async fn finish(&mut self) {
        self.flush();
        for h in self.pending.drain(..) {
            let _ = h.await;
        }
    }
}

impl Drop for StreamBatcher {
    fn drop(&mut self) {
        if tokio::runtime::Handle::try_current().is_ok() {
            self.flush();
        }
    }
}

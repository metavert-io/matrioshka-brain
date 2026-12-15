//! Copies the engine's trading journal into the database, off the hot path,
//! for the web app and the CLI: every record the engine made durable, in
//! order, from where the table left off. The journal on disk stays the
//! source of truth; the table is a view of it.
//!
//! `Inputs` batches and pool descriptions are left out: they exist for the
//! simulator, which reads the journal itself.
//!
//! Each row keeps the frame's payload, byte for byte (`raw`): the bytes a
//! journal leaf commits to in proof of foresight (`crate::anchor`).
//!
//! Intents, fills and policy loads also go to shadow mode, when it runs
//! (`crate::shadow`), without waiting: a full queue drops and counts.

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::{Arc, RwLock};
use std::time::Duration;

use chrono::{DateTime, Utc};
use mb_contracts::exec::Record;
use mb_journal::{TailFrom, Tailer};
use mb_service::Status;
use mb_store::Store;
use mb_store::exec::JournalRow;
use mb_types::Ts;
use serde_json::Value;
use tokio::sync::mpsc;

pub async fn run(
    dir: PathBuf,
    store: Store,
    status: Arc<RwLock<Status>>,
    shadow: Option<mpsc::Sender<crate::shadow::Msg>>,
) {
    let from = loop {
        match mb_store::exec::journal_last_seq(&store.pg).await {
            Ok(s) => break s,
            Err(e) => {
                tracing::warn!(error = %e, "journal tail: reading the last seq failed");
                tokio::time::sleep(Duration::from_secs(10)).await;
            }
        }
    };
    let mut tail = Tailer::new(dir, TailFrom::AfterSeq(from.max(0) as u64));
    // Fills name only their intent: who placed it comes from the intent.
    let mut owners: HashMap<u64, (String, i32)> = HashMap::new();
    let mut copied = 0u64;
    let mut reading = false;
    loop {
        let batch = match tail.next_batch(500) {
            Ok(b) => b,
            Err(e) => {
                tracing::warn!(error = %e, "journal tail failed");
                down(&mut status.write().unwrap(), &format!("tail failed: {e}"));
                reading = false;
                tokio::time::sleep(Duration::from_secs(5)).await;
                continue;
            }
        };
        if batch.is_empty() {
            if !reading {
                caught_up(&mut status.write().unwrap(), from.max(0) as u64, copied);
                reading = true;
            }
            tokio::time::sleep(Duration::from_millis(250)).await;
            continue;
        }
        let mut rows = Vec::with_capacity(batch.len());
        for r in &batch {
            let rec = match Record::decode(&r.payload) {
                Ok(rec) => rec,
                Err(e) => {
                    tracing::warn!(seq = r.seq, error = %e, "journal record does not decode");
                    continue;
                }
            };
            if let Some(tx) = &shadow {
                to_shadow(tx, &rec, &status);
            }
            if let Some(mut row) = row(r.seq, &rec, &mut owners, &store).await {
                // The bytes an anchor commits to (Phase 8).
                row.raw = Some(r.payload.to_vec());
                rows.push(row);
            }
        }
        // Retry the same rows until they land; the tailer has moved on.
        loop {
            match mb_store::exec::insert_journal(&store.pg, &rows).await {
                Ok(()) => break,
                Err(e) => {
                    tracing::warn!(error = %e, "journal tail: insert failed");
                    down(&mut status.write().unwrap(), &format!("insert failed: {e}"));
                    tokio::time::sleep(Duration::from_secs(5)).await;
                }
            }
        }
        copied += batch.len() as u64;
        let last = batch.last().map_or(0, |r| r.seq);
        wrote(&mut status.write().unwrap(), last, copied, batch.len());
        reading = true;
    }
}

/// Hands shadow mode what it needs from `rec`, never waiting.
fn to_shadow(tx: &mpsc::Sender<crate::shadow::Msg>, rec: &Record, status: &RwLock<Status>) {
    use crate::shadow::Msg;
    let m = match rec {
        Record::Intent(i) => Msg::Intent(i.clone()),
        Record::Fill(f) => Msg::Fill(f.clone()),
        Record::PolicyLoaded { hash, policy, .. } => Msg::Policy {
            hash: *hash,
            max_slippage_bps: policy.limits.max_slippage_bps,
            live: policy.mode == mb_contracts::policy::Mode::Live,
        },
        _ => return,
    };
    if tx.try_send(m).is_err() {
        status.write().unwrap().shadow.dropped += 1;
    }
}

/// A quiet engine journals nothing for hours, so the feed goes stale only
/// after a day without records.
const JOURNAL_STALE_S: f64 = 86_400.0;

fn feed(st: &mut Status) -> &mut mb_service::FeedState {
    let f = st.feed("journal", JOURNAL_STALE_S);
    f.stale_after_s = JOURNAL_STALE_S;
    f
}

/// The tail is reading and the table has everything so far. Reaching the
/// end counts as hearing from the journal, so a quiet one isn't stale.
fn caught_up(st: &mut Status, seq: u64, copied: u64) {
    feed(st).last_event_at.get_or_insert_with(mb_types::now_us);
    st.set_feed(
        "journal",
        "up",
        format!("copied through seq {seq} ({copied} this run)"),
    );
}

/// A batch landed in the table.
fn wrote(st: &mut Status, last: u64, copied: u64, n: usize) {
    caught_up(st, last, copied);
    let f = feed(st);
    f.events += n as u64;
    f.last_event_at = Some(mb_types::now_us());
}

fn down(st: &mut Status, why: &str) {
    feed(st);
    st.set_feed("journal", "down", why);
}

async fn row(
    seq: u64,
    rec: &Record,
    owners: &mut HashMap<u64, (String, i32)>,
    store: &Store,
) -> Option<JournalRow> {
    let (at, policy, instrument, body): (Ts, Option<String>, Option<i32>, Value) = match rec {
        Record::Inputs(_) | Record::Instrument(_) | Record::FeedEvent(_) => return None,
        Record::Start { at, .. } => (*at, None, None, inner(rec)),
        Record::PolicyLoaded { policy, at, .. } => {
            (*at, Some(policy.name.clone()), None, inner(rec))
        }
        Record::PolicyState { name, at, .. } => (*at, Some(name.clone()), None, inner(rec)),
        Record::Intent(i) => {
            let inst = i.instrument.0 as i32;
            owners.insert(i.id, (i.policy.clone(), inst));
            if owners.len() > 100_000 {
                owners.clear();
            }
            (
                i.stages.decided_at,
                Some(i.policy.clone()),
                Some(inst),
                inner(rec),
            )
        }
        Record::Refusal(r) => (
            r.at,
            Some(r.policy.clone()),
            r.instrument.map(|i| i.0 as i32),
            inner(rec),
        ),
        Record::Fill(f) => {
            let owner = match owners.get(&f.intent) {
                Some(o) => Some(o.clone()),
                None => mb_store::exec::intent_owner(&store.pg, f.intent as i64)
                    .await
                    .ok()
                    .flatten(),
            };
            let (p, i) = owner.unzip();
            (f.filled_at, p, i, inner(rec))
        }
        Record::Outcome(o) => (
            o.closed_at,
            Some(o.policy.clone()),
            Some(o.instrument.0 as i32),
            inner(rec),
        ),
        Record::Kill { at, .. } => (*at, None, None, inner(rec)),
        Record::PoolParams(p) => (p.at, None, Some(p.id.0 as i32), inner(rec)),
        Record::PolicyCmd { name, at, .. } => (*at, Some(name.clone()), None, inner(rec)),
        Record::Currency { at, .. } => (*at, None, None, inner(rec)),
        Record::LiveFill(f) => (f.at, None, None, inner(rec)),
        Record::LiveBalance(b) => (b.at, None, None, inner(rec)),
    };
    Some(JournalRow {
        seq: seq as i64,
        kind: rec.kind(),
        at: DateTime::<Utc>::from_timestamp_micros(at).unwrap_or_default(),
        policy,
        instrument,
        record: body,
        raw: None,
    })
}

/// The record's own fields as JSON (without the variant wrapper), with
/// 32-byte hashes as hex.
fn inner(rec: &Record) -> Value {
    let v = serde_json::to_value(rec).unwrap_or(Value::Null);
    let mut v = match v {
        Value::Object(m) if m.len() == 1 => m.into_iter().next().map(|(_, v)| v).unwrap(),
        other => other,
    };
    hex_hashes(&mut v);
    v
}

fn hex_hashes(v: &mut Value) {
    match v {
        Value::Object(m) => {
            for (k, x) in m.iter_mut() {
                if (k == "hash" || k == "policy_hash")
                    && let Value::Array(a) = x
                    && a.len() == 32
                {
                    let bytes: Option<Vec<u8>> =
                        a.iter().map(|b| b.as_u64().map(|b| b as u8)).collect();
                    if let Some(b) = bytes {
                        *x = Value::String(b.iter().map(|b| format!("{b:02x}")).collect());
                        continue;
                    }
                }
                hex_hashes(x);
            }
        }
        Value::Array(a) => a.iter_mut().for_each(hex_hashes),
        _ => {}
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_journal_feed_is_up_while_the_tail_reads_and_down_when_it_fails() {
        let mut st = Status::default();
        caught_up(&mut st, 41, 0);
        st.refresh_derived();
        let f = &st.feeds["journal"];
        assert_eq!(f.state, "up");
        assert!(!f.stale, "a caught-up tail with nothing new is not stale");
        assert_eq!(f.detail, "copied through seq 41 (0 this run)");
        wrote(&mut st, 541, 500, 500);
        st.refresh_derived();
        let f = &st.feeds["journal"];
        assert_eq!((f.state.as_str(), f.events, f.stale), ("up", 500, false));
        down(&mut st, "insert failed: x");
        let f = &st.feeds["journal"];
        assert_eq!(
            (f.state.as_str(), f.detail.as_str()),
            ("down", "insert failed: x")
        );
    }

    /// Shadow mode gets policy loads, intents and fills, nothing else, and
    /// a full queue drops and counts instead of waiting.
    #[test]
    fn shadow_mode_gets_what_it_needs_without_waiting() {
        use crate::shadow::Msg;
        use crate::shadow::tests::{fill, intent};
        let status = RwLock::new(Status::default());
        let (tx, mut rx) = mpsc::channel(1);
        to_shadow(&tx, &Record::Intent(Box::new(intent(4, 1))), &status);
        assert!(matches!(rx.try_recv().unwrap(), Msg::Intent(i) if i.id == 4));
        let kill = Record::Kill {
            engaged: true,
            flatten: false,
            by: "owner".into(),
            at: 1,
        };
        to_shadow(&tx, &kill, &status);
        assert!(rx.try_recv().is_err());
        // Full: the second is dropped and counted.
        let f = Record::Fill(Box::new(fill(4)));
        to_shadow(&tx, &f, &status);
        to_shadow(&tx, &f, &status);
        assert!(matches!(rx.try_recv().unwrap(), Msg::Fill(f) if f.intent == 4));
        assert_eq!(status.read().unwrap().shadow.dropped, 1);
    }

    #[test]
    fn records_lose_their_wrapper_and_hashes_read_as_hex() {
        let rec = Record::PolicyState {
            name: "m".into(),
            hash: [0xab; 32],
            state: mb_contracts::exec::PolicyState::Active,
            reason: String::new(),
            at: 5,
        };
        let v = inner(&rec);
        assert_eq!(v["name"], "m");
        assert_eq!(v["state"], "active");
        assert_eq!(v["hash"], "ab".repeat(32));
    }
}

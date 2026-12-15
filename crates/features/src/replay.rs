//! Replay: read the event log in recorder order and run the same feature code
//! over it.
//!
//! To reproduce live vectors exactly, replay starts where live state last
//! started: the most recent brain restart (a `Gap` from feed `brain`) at or
//! before `from`, or the start of the log. Events before `from` warm the state
//! up; vectors are reported from `from` to `to`.

use std::ops::ControlFlow;
use std::path::{Path, PathBuf};

use mb_contracts::log::{SegmentReader, segments};
use mb_contracts::{Body, Event, FrameError};
use mb_types::Ts;
use serde::Serialize;

use crate::{FeatureVector, Features};

#[derive(Debug, thiserror::Error)]
pub enum ReplayError {
    #[error("event log: {0}")]
    Log(#[from] FrameError),
    #[error("event log: {0}")]
    Io(#[from] std::io::Error),
}

/// What replay hands the caller, in order.
pub enum Item<'a> {
    /// An event in `[from, to]` (by `available_at`), after it was applied.
    Event(&'a Event),
    /// A feature vector with `at` in `[from, to]`.
    Vector(&'a FeatureVector),
    /// An event before `from`, applied to warm the state up.
    WarmUp(&'a Event),
}

#[derive(Debug, Default, Serialize)]
pub struct Summary {
    pub from: Ts,
    pub to: Ts,
    pub segments: usize,
    /// Events read, including warm-up.
    pub events_read: u64,
    pub events_in_range: u64,
    pub vectors: u64,
    pub resets: u64,
    /// Segments that ended in a partial frame (the live segment being written).
    pub torn_tails: u64,
    /// blake3 over the canonical bytes of every reported vector.
    pub digest: String,
    pub registry: String,
    pub stopped_early: bool,
}

pub fn hour_of_segment(p: &Path) -> Option<i64> {
    p.file_stem()?
        .to_str()?
        .strip_prefix("events-")?
        .parse()
        .ok()
}

fn is_brain_gap(ev: &Event) -> bool {
    matches!(&ev.body, Body::Gap(g) if g.feed == "brain")
}

/// Reads one segment to its end. A partial last frame ends the segment
/// quietly (it is still being written); returns whether that happened.
pub fn for_each_in(
    path: &Path,
    mut f: impl FnMut(Event) -> ControlFlow<()>,
) -> Result<(bool, bool), ReplayError> {
    let mut r = SegmentReader::open(path)?;
    loop {
        match r.next_event() {
            Ok(Some(ev)) => {
                if f(ev).is_break() {
                    return Ok((false, true));
                }
            }
            Ok(None) => return Ok((false, false)),
            Err(FrameError::Io(e)) if e.kind() == std::io::ErrorKind::UnexpectedEof => {
                return Ok((true, false));
            }
            Err(e) => return Err(e.into()),
        }
    }
}

/// Index of the segment replay must start from to reproduce live state at
/// `from`: the newest segment at or before `from`'s hour holding a brain
/// restart, or the first segment.
pub fn start_segment(segs: &[PathBuf], from: Ts) -> Result<usize, ReplayError> {
    let from_hour = from.div_euclid(3_600_000_000);
    let last = segs
        .iter()
        .rposition(|p| hour_of_segment(p).is_some_and(|h| h <= from_hour));
    let Some(last) = last else { return Ok(0) };
    for i in (0..=last).rev() {
        let mut found = false;
        for_each_in(&segs[i], |ev| {
            if ev.available_at > from {
                return ControlFlow::Break(());
            }
            if is_brain_gap(&ev) {
                found = true;
                return ControlFlow::Break(());
            }
            ControlFlow::Continue(())
        })?;
        if found {
            return Ok(i);
        }
    }
    Ok(0)
}

/// Replays `[from, to]` from the log in `dir`, calling `sink` for each event
/// and vector in range. `sink` can stop the replay early.
pub fn run(
    dir: &Path,
    from: Ts,
    to: Ts,
    mut sink: impl FnMut(Item<'_>) -> ControlFlow<()>,
) -> Result<Summary, ReplayError> {
    let segs = segments(dir)?;
    let start = start_segment(&segs, from)?;
    let to_hour = to.div_euclid(3_600_000_000);
    let mut feats = Features::new();
    let mut out = Vec::new();
    let mut hasher = blake3::Hasher::new();
    let mut buf = Vec::new();
    let mut s = Summary {
        from,
        to,
        registry: crate::registry::hash_hex(),
        ..Default::default()
    };
    let mut done = false;
    for seg in &segs[start..] {
        // Segments are hourly by available_at; one past `to` is enough to
        // close the last boundary.
        if hour_of_segment(seg).is_some_and(|h| h > to_hour + 1) {
            break;
        }
        s.segments += 1;
        let (torn, broke) = for_each_in(seg, |ev| {
            s.events_read += 1;
            out.clear();
            feats.on_event(&ev, &mut out);
            for v in &out {
                if v.at >= from && v.at <= to {
                    s.vectors += 1;
                    buf.clear();
                    v.canonical_bytes(&mut buf);
                    hasher.update(&buf);
                    if sink(Item::Vector(v)).is_break() {
                        s.stopped_early = true;
                        return ControlFlow::Break(());
                    }
                }
            }
            if ev.available_at > to {
                return ControlFlow::Break(());
            }
            let item = if ev.available_at >= from {
                s.events_in_range += 1;
                Item::Event(&ev)
            } else {
                Item::WarmUp(&ev)
            };
            if sink(item).is_break() {
                s.stopped_early = true;
                return ControlFlow::Break(());
            }
            ControlFlow::Continue(())
        })?;
        s.torn_tails += torn as u64;
        if broke {
            done = true;
        }
        if done {
            break;
        }
    }
    s.resets = feats.resets;
    s.digest = mb_contracts::hex32::encode(hasher.finalize().as_bytes());
    Ok(s)
}

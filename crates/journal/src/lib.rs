//! System 1's append-only, crash-safe journal of trading records: intent,
//! reservation, quote check, fill, outcome, refusals and position snapshots.
//! Payloads are opaque bytes here; the engine encodes typed records itself.
//!
//! # On disk
//!
//! A directory of segments named `journal-{index:08}.mbj`, indices
//! consecutive. Each segment starts with an 8-byte header (`b"MBJ1"`, the
//! format version as u16 LE, two reserved bytes), then frames:
//!
//! ```text
//! [len: u32 LE][crc32 of (seq ‖ payload): u32 LE][seq: u64 LE][payload; len]
//! ```
//!
//! Sequence numbers start at 1 and rise by exactly one per record across the
//! whole journal. The writer rotates to a new segment once the current one
//! would pass [`JournalOptions::segment_bytes`]. A `journal.lock` file holds
//! an exclusive lock while a writer is open, so two engines can never append
//! to the same journal. Old segments may be deleted (oldest first) once
//! shipped, but never the one holding the last record: that is where the
//! next writer learns its starting seq.
//!
//! # Recovery
//!
//! [`Journal::open`] verifies every frame of every segment. A torn tail in
//! the newest segment (a frame cut short, or a final frame whose checksum
//! fails with no valid frame anywhere after it) is cut off, after copying the
//! cut bytes to `<segment>.torn-<n>`, and reported in [`Recovery::repairs`].
//! Damage anywhere else (an older segment, a missing segment, a bad frame
//! with valid data after it, a seq out of order) is a hard error and nothing
//! is changed.
//!
//! # Durable watermark
//!
//! `durable.seq` holds the highest seq known to be on disk: 16 bytes
//! (`b"MBJW"`, seq u64 LE, crc32 of those 12 bytes), overwritten in place by
//! the writer thread after each `sync_data` that advanced it (one positioned
//! write, no fsync, never on the append path). Because it is written only
//! after the data it covers is synced, a watermark that survives a power
//! cut never claims more than the disk kept, unless the disk lost synced
//! data. On open:
//!
//! - missing or unreadable (torn by a power cut, or a journal from before
//!   the watermark): reported in [`Recovery::watermark`], then rewritten;
//! - behind the last recovered record (normal after a crash): rewritten;
//! - ahead of the last recovered record: the disk lost records that were
//!   synced (and that a tailer may have shipped). That is
//!   [`JournalError::DurableLost`], raised before anything is repaired, so
//!   nothing changes. Deleting `durable.seq` is the explicit way to accept
//!   the loss.
//!
//! The writer syncs the recovered records before writing the watermark on
//! open, since they may have survived a process crash only in the page cache.
//!
//! # Writing without blocking the hot path
//!
//! [`Journal::spawn`] starts a writer thread fed by a preallocated
//! single-producer single-consumer byte ring ([`rtrb`]). The decision thread
//! calls [`JournalHandle::append`], which copies the payload into the ring and
//! returns its seq: no allocation, no lock, no syscall, never waits on the
//! disk. The writer thread writes what it finds in batches and calls
//! `File::sync_data` at most once per [`JournalOptions::commit_interval`]
//! (sooner when [`JournalOptions::commit_bytes`] are waiting), then publishes
//! the highest durable seq. A separate execution thread uses
//! [`DurableWatch::wait_durable`] before acting on a record (for example,
//! before submitting a live transaction whose reservation must be on disk).
//!
//! On macOS `File::sync_data` is `fcntl(F_FULLFSYNC)`, which flushes the
//! drive's cache and costs milliseconds; group commit is what keeps that off
//! the per-record cost.
//!
//! # Tailing
//!
//! [`Tailer`] reads a journal another process is writing, from a persisted
//! [`Cursor`] or a seq. It returns only complete, checksum-valid frames and
//! follows rotation. By default it stops at the durable watermark, so a
//! power cut can never take back a record it returned (the writer would
//! otherwise reuse those seqs for different records).
//! [`Tailer::durable_only`]`(false)` reads what has been written instead,
//! for lower latency without that guarantee. Either way the tailer reports
//! a segment cut back behind its cursor as an error rather than reading on.

mod format;
mod group;
mod reader;
mod recover;
mod tail;
mod writer;

use std::path::Path;
use std::time::Duration;

pub use format::{
    FORMAT_VERSION, FRAME_HEADER_LEN, MAGIC, SEGMENT_HEADER_LEN, WATERMARK_FILE_NAME, Watermark,
    read_watermark, segment_file_name,
};
pub use group::{AppendError, DurableWatch, JournalHandle, WaitError};
pub use recover::{RecordIter, Recovery, Repair, SegmentInfo};
pub use tail::{Cursor, ParseCursorError, TailFrom, Tailer};
pub use writer::JournalWriter;

/// One journal record.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Record {
    pub seq: u64,
    pub payload: Vec<u8>,
}

#[derive(Debug, thiserror::Error)]
pub enum JournalError {
    #[error("io: {0}")]
    Io(#[from] std::io::Error),
    /// Damage recovery may not repair; nothing was changed on disk.
    #[error("{path}: corrupt at byte {offset}: {reason}")]
    Corrupt {
        path: std::path::PathBuf,
        offset: u64,
        reason: String,
    },
    #[error("record of {len} bytes exceeds the limit of {max}")]
    TooLarge { len: usize, max: usize },
    #[error("invalid options: {0}")]
    Options(String),
    /// The watermark says records up to `watermark` were durable, but the
    /// journal ends at `last_seq`: the disk lost synced data (or segments
    /// were removed by hand). Nothing was changed. Investigate before
    /// trading on this journal; deleting `durable.seq` accepts the loss
    /// and lets the journal open.
    #[error(
        "{dir}: durable watermark is seq {watermark} but the journal ends at seq {last_seq}; \
         records that were synced are gone. Nothing was changed; delete durable.seq to \
         accept the loss"
    )]
    DurableLost {
        dir: std::path::PathBuf,
        watermark: u64,
        last_seq: u64,
    },
    #[error("{0}: another writer holds this journal")]
    Locked(std::path::PathBuf),
    /// A previous write or sync failed; the writer refuses further work
    /// rather than append after bytes of unknown state.
    #[error("writer is poisoned by an earlier failure: {0}")]
    Poisoned(String),
}

/// Writer settings. The defaults suit the engine.
#[derive(Clone, Debug)]
pub struct JournalOptions {
    /// Rotate to a new segment once the current one would pass this size.
    pub segment_bytes: u64,
    /// Largest payload accepted; longer frames read back as corruption.
    pub max_record: usize,
    /// Group commit: at most one `sync_data` per interval.
    pub commit_interval: Duration,
    /// Group commit: sync before the interval is up once this many bytes are
    /// written but not yet durable.
    pub commit_bytes: u64,
    /// Capacity of the append queue in bytes (each record takes 12 + len).
    pub queue_bytes: usize,
    /// How long the writer thread sleeps when it has nothing to do. `append`
    /// never wakes it (that would be a syscall on the hot path); a record
    /// appended to an idle writer is picked up within this time, or at once
    /// when someone calls `wait_durable`.
    pub idle_wait: Duration,
}

impl Default for JournalOptions {
    fn default() -> Self {
        JournalOptions {
            segment_bytes: 64 * 1024 * 1024,
            max_record: 1024 * 1024,
            commit_interval: Duration::from_millis(2),
            commit_bytes: 1024 * 1024,
            queue_bytes: 8 * 1024 * 1024,
            idle_wait: Duration::from_millis(1),
        }
    }
}

impl JournalOptions {
    fn validate(&self) -> Result<(), JournalError> {
        let bad = |m: &str| Err(JournalError::Options(m.into()));
        if self.max_record > u32::MAX as usize {
            return bad("max_record must fit in a u32");
        }
        if self.segment_bytes <= SEGMENT_HEADER_LEN + FRAME_HEADER_LEN as u64 {
            return bad("segment_bytes is too small to hold a frame");
        }
        if self.queue_bytes < self.max_record + group::QUEUE_HEADER {
            return bad("queue_bytes must hold at least one max_record payload");
        }
        Ok(())
    }
}

/// Entry points. See the crate documentation.
pub struct Journal;

impl Journal {
    /// Opens (creating if needed) the journal in `dir`, recovers it, and
    /// returns a synchronous writer positioned after the last record.
    pub fn open(
        dir: impl AsRef<Path>,
        opts: JournalOptions,
    ) -> Result<(JournalWriter, Recovery), JournalError> {
        opts.validate()?;
        writer::open(dir.as_ref(), opts)
    }

    /// Like [`Journal::open`], then moves the writer onto its own thread
    /// with group commit. The join handle yields the final durable seq after
    /// a clean shutdown (drop the [`JournalHandle`] or call
    /// [`JournalHandle::shutdown`]), or the error that stopped the writer.
    #[allow(clippy::type_complexity)]
    pub fn spawn(
        dir: impl AsRef<Path>,
        opts: JournalOptions,
    ) -> Result<
        (
            JournalHandle,
            Recovery,
            std::thread::JoinHandle<Result<u64, JournalError>>,
        ),
        JournalError,
    > {
        let (w, rec) = Journal::open(dir, opts)?;
        let (h, j) = group::spawn(w)?;
        Ok((h, rec, j))
    }
}

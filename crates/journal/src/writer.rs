//! The synchronous writer: frames into a buffer, buffer to the segment,
//! `sync_data` on request, rotation by size.

use std::fs::{self, File, OpenOptions, TryLockError};
use std::io::Write;
use std::path::{Path, PathBuf};

use crate::format::{
    FRAME_HEADER_LEN, SEGMENT_HEADER_LEN, WATERMARK_FILE_NAME, WATERMARK_LEN, frame_header,
    segment_header, segment_path, sync_dir, write_watermark,
};
use crate::recover::{Recovery, recover};
use crate::tail::Cursor;
use crate::{JournalError, JournalOptions};

const LOCK_NAME: &str = "journal.lock";
/// Buffered bytes past which `append` writes to the file on its own.
const WRITE_BUF: usize = 1024 * 1024;

/// Appends records on the calling thread. Records reach the OS on
/// [`JournalWriter::flush`] (or once 1 MiB is buffered) and the disk on
/// [`JournalWriter::sync`]. Dropping the writer syncs, best effort.
///
/// Each [`JournalWriter::sync`] that makes new records durable also
/// rewrites the durable watermark (`durable.seq`) that tailers follow.
///
/// For the engine's hot path use [`crate::Journal::spawn`] instead.
pub struct JournalWriter {
    pub(crate) opts: JournalOptions,
    dir: PathBuf,
    _lock: File,
    watermark: File,
    file: File,
    index: u32,
    /// Segment length including buffered bytes.
    seg_len: u64,
    buf: Vec<u8>,
    next_seq: u64,
    written_seq: u64,
    durable_seq: u64,
    unsynced_bytes: u64,
    poisoned: Option<String>,
}

pub(crate) fn open(
    dir: &Path,
    opts: JournalOptions,
) -> Result<(JournalWriter, Recovery), JournalError> {
    fs::create_dir_all(dir)?;
    let lock = OpenOptions::new()
        .create(true)
        .truncate(false)
        .write(true)
        .open(dir.join(LOCK_NAME))?;
    match lock.try_lock() {
        Ok(()) => {}
        Err(TryLockError::WouldBlock) => return Err(JournalError::Locked(dir.to_path_buf())),
        Err(TryLockError::Error(e)) => return Err(e.into()),
    }
    let rec = recover(dir, opts.max_record)?;
    let (index, seg_len, file) = match rec.segments.last() {
        Some(s) => {
            let f = OpenOptions::new().append(true).open(&s.path)?;
            (s.index, s.len, f)
        }
        None => (0, SEGMENT_HEADER_LEN, create_segment(dir, 0)?),
    };
    let last = rec.last_seq;
    // Recovered records may only be in the page cache (the last writer was
    // killed before syncing): make them durable before saying so.
    file.sync_data()?;
    let watermark = OpenOptions::new()
        .create(true)
        .truncate(false)
        .write(true)
        .open(dir.join(WATERMARK_FILE_NAME))?;
    write_watermark(&watermark, last)?;
    watermark.set_len(WATERMARK_LEN as u64)?;
    watermark.sync_all()?;
    sync_dir(dir)?;
    let w = JournalWriter {
        opts,
        dir: dir.to_path_buf(),
        _lock: lock,
        watermark,
        file,
        index,
        seg_len,
        buf: Vec::with_capacity(WRITE_BUF + 64 * 1024),
        next_seq: last + 1,
        written_seq: last,
        durable_seq: last,
        unsynced_bytes: 0,
        poisoned: None,
    };
    Ok((w, rec))
}

/// Creates segment `index` with its header, durably (file and directory
/// entry), before any record goes in.
fn create_segment(dir: &Path, index: u32) -> Result<File, JournalError> {
    let mut f = OpenOptions::new()
        .create_new(true)
        .append(true)
        .open(segment_path(dir, index))?;
    f.write_all(&segment_header())?;
    f.sync_all()?;
    sync_dir(dir)?;
    Ok(f)
}

impl JournalWriter {
    /// Appends one record and returns its seq.
    pub fn append(&mut self, payload: &[u8]) -> Result<u64, JournalError> {
        let seq = self.next_seq;
        self.push(seq, payload, &[])?;
        Ok(seq)
    }

    /// Appends a record whose payload is `a ‖ b` under `seq`, which must be
    /// the next seq (the group writer passes the seq the handle assigned).
    pub(crate) fn push(&mut self, seq: u64, a: &[u8], b: &[u8]) -> Result<(), JournalError> {
        self.check()?;
        let len = a.len() + b.len();
        if len > self.opts.max_record {
            return Err(JournalError::TooLarge {
                len,
                max: self.opts.max_record,
            });
        }
        if seq != self.next_seq {
            return self.poison(format!(
                "seq {seq} handed to the writer, expected {}",
                self.next_seq
            ));
        }
        let frame = (FRAME_HEADER_LEN + len) as u64;
        if self.seg_len > SEGMENT_HEADER_LEN && self.seg_len + frame > self.opts.segment_bytes {
            self.rotate()?;
        }
        if !self.buf.is_empty() && self.buf.len() + frame as usize > WRITE_BUF {
            self.write_out()?;
        }
        self.buf.extend_from_slice(&frame_header(seq, a, b));
        self.buf.extend_from_slice(a);
        self.buf.extend_from_slice(b);
        self.seg_len += frame;
        self.next_seq += 1;
        Ok(())
    }

    /// Writes buffered records to the OS (visible to tailers, not yet
    /// durable). Returns the highest seq written.
    pub fn flush(&mut self) -> Result<u64, JournalError> {
        self.check()?;
        self.write_out()?;
        Ok(self.written_seq)
    }

    /// Flushes, then `sync_data`. Returns the highest durable seq.
    pub fn sync(&mut self) -> Result<u64, JournalError> {
        self.flush()?;
        if self.unsynced_bytes > 0 || self.durable_seq < self.written_seq {
            if let Err(e) = self.file.sync_data() {
                return self.poison(format!("sync_data: {e}"));
            }
            let advanced = self.written_seq > self.durable_seq;
            self.durable_seq = self.written_seq;
            self.unsynced_bytes = 0;
            if advanced && let Err(e) = write_watermark(&self.watermark, self.durable_seq) {
                return self.poison(format!("writing {WATERMARK_FILE_NAME}: {e}"));
            }
        }
        Ok(self.durable_seq)
    }

    /// Seq of the last record appended (0 if none ever).
    pub fn last_seq(&self) -> u64 {
        self.next_seq - 1
    }

    /// Highest seq handed to the OS.
    pub fn written_seq(&self) -> u64 {
        self.written_seq
    }

    /// Highest seq known to be on disk.
    pub fn durable_seq(&self) -> u64 {
        self.durable_seq
    }

    /// Bytes written to the OS but not yet synced.
    pub fn unsynced_bytes(&self) -> u64 {
        self.unsynced_bytes
    }

    /// Index of the segment being written.
    pub fn segment_index(&self) -> u32 {
        self.index
    }

    /// Position just after the last record appended.
    pub fn end_cursor(&self) -> Cursor {
        Cursor {
            segment: self.index,
            offset: self.seg_len,
        }
    }

    pub fn dir(&self) -> &Path {
        &self.dir
    }

    fn check(&self) -> Result<(), JournalError> {
        match &self.poisoned {
            Some(m) => Err(JournalError::Poisoned(m.clone())),
            None => Ok(()),
        }
    }

    fn poison<T>(&mut self, msg: String) -> Result<T, JournalError> {
        self.poisoned = Some(msg.clone());
        Err(JournalError::Poisoned(msg))
    }

    fn write_out(&mut self) -> Result<(), JournalError> {
        if self.buf.is_empty() {
            return Ok(());
        }
        // A failed write may leave part of a frame in the file; appending
        // after it would put good frames behind damage, so stop here.
        if let Err(e) = self.file.write_all(&self.buf) {
            return self.poison(format!("write: {e}"));
        }
        self.unsynced_bytes += self.buf.len() as u64;
        self.buf.clear();
        self.written_seq = self.next_seq - 1;
        Ok(())
    }

    /// Makes the current segment durable, then starts the next one.
    fn rotate(&mut self) -> Result<(), JournalError> {
        self.sync()?;
        let next = self.index + 1;
        match create_segment(&self.dir, next) {
            Ok(f) => {
                self.file = f;
                self.index = next;
                self.seg_len = SEGMENT_HEADER_LEN;
                Ok(())
            }
            Err(e) => self.poison(format!("creating segment {next}: {e}")),
        }
    }
}

impl Drop for JournalWriter {
    fn drop(&mut self) {
        if self.poisoned.is_none() {
            let _ = self.sync();
        }
    }
}

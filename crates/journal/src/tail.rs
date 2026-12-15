//! Reading a journal another process is writing.

use std::fmt;
use std::fs::{self, File};
use std::io::{self, Read};
use std::path::{Path, PathBuf};
use std::str::FromStr;

use serde::{Deserialize, Serialize};

use crate::format::{
    SEGMENT_HEADER_LEN, Watermark, check_header, list_segments, read_watermark, segment_path,
};
use crate::reader::{FrameReader, Step};
use crate::{JournalError, JournalOptions, Record};

/// A position in the journal: a segment and a byte offset in it, always at
/// a frame boundary (offset 0 means the start of the segment). Persist it
/// after the records before it are safely stored elsewhere. Its text form
/// is `segment:offset`.
#[derive(
    Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize,
)]
pub struct Cursor {
    pub segment: u32,
    pub offset: u64,
}

impl fmt::Display for Cursor {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}:{}", self.segment, self.offset)
    }
}

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error("a cursor is written segment:offset")]
pub struct ParseCursorError;

impl FromStr for Cursor {
    type Err = ParseCursorError;
    fn from_str(s: &str) -> Result<Self, Self::Err> {
        let (a, b) = s.split_once(':').ok_or(ParseCursorError)?;
        Ok(Cursor {
            segment: a.parse().map_err(|_| ParseCursorError)?,
            offset: b.parse().map_err(|_| ParseCursorError)?,
        })
    }
}

/// Where a [`Tailer`] starts.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TailFrom {
    /// The oldest record on disk.
    Start,
    /// A cursor saved from [`Tailer::cursor`].
    Cursor(Cursor),
    /// The first record with a seq above this one.
    AfterSeq(u64),
}

/// Follows a journal: complete, checksum-valid records in order, across
/// segment rotation. A partial frame (or, in the newest segment, a frame
/// whose checksum does not match yet) at the end is treated as a write in
/// progress: `next_batch` stops before it and tries again next time.
///
/// By default it returns only records the writer has made durable (seq at
/// or below the `durable.seq` watermark), so a power cut can never take
/// back a record it already returned. [`Tailer::durable_only`]`(false)`
/// returns records as soon as they are written instead, at the cost of
/// that guarantee.
pub struct Tailer {
    dir: PathBuf,
    max_record: usize,
    from: TailFrom,
    at: Option<Cursor>,
    reader: Option<FrameReader>,
    skip_through: u64,
    last_seq: Option<u64>,
    durable_only: bool,
    watermark: Option<u64>,
}

impl Tailer {
    /// Nothing needs to exist yet: the tailer waits for the journal.
    pub fn new(dir: impl Into<PathBuf>, from: TailFrom) -> Self {
        let (at, skip) = match from {
            TailFrom::Cursor(c) => (Some(c), 0),
            TailFrom::AfterSeq(s) => (None, s),
            TailFrom::Start => (None, 0),
        };
        Tailer {
            dir: dir.into(),
            max_record: JournalOptions::default().max_record,
            from,
            at,
            reader: None,
            skip_through: skip,
            last_seq: None,
            durable_only: true,
            watermark: None,
        }
    }

    /// Must match the writer's [`JournalOptions::max_record`] if that was
    /// raised; longer frames otherwise look like corruption.
    pub fn with_max_record(mut self, max_record: usize) -> Self {
        self.max_record = max_record;
        self
    }

    /// `true` (the default): return only records at or below the durable
    /// watermark. `false`: return records once written, which a power cut
    /// can still take back.
    pub fn durable_only(mut self, on: bool) -> Self {
        self.durable_only = on;
        self
    }

    /// The durable watermark as last read (durable-only mode).
    pub fn watermark(&self) -> Option<u64> {
        self.watermark
    }

    /// Position after the last record returned (or the starting point).
    /// `None` until the start is found on disk.
    pub fn cursor(&self) -> Option<Cursor> {
        self.at
    }

    /// Seq of the last record read (returned or skipped).
    pub fn last_seq(&self) -> Option<u64> {
        self.last_seq
    }

    /// Up to `max` records written (by default: made durable) since the
    /// last call.
    pub fn next_batch(&mut self, max: usize) -> Result<Vec<Record>, JournalError> {
        let mut out = vec![];
        if self.durable_only {
            // A missing or torn file (mid-rewrite) keeps the last value.
            if let Watermark::Found(w) = read_watermark(&self.dir)? {
                self.watermark = Some(w);
            }
            if self.watermark.is_none() {
                return Ok(out);
            }
        }
        if self.at.is_none() && !self.resolve()? {
            return Ok(out);
        }
        while out.len() < max {
            match self.step()? {
                Some(Some(r)) => out.push(r),
                Some(None) => {}
                None => break,
            }
        }
        Ok(out)
    }

    /// Finds the starting segment for `Start` / `AfterSeq`.
    fn resolve(&mut self) -> Result<bool, JournalError> {
        let segs = list_segments(&self.dir)?;
        let Some(first) = segs.first() else {
            return Ok(false);
        };
        let mut seg = first.0;
        if let TailFrom::AfterSeq(s) = self.from {
            // The newest segment whose first record is at most s + 1.
            for (i, p) in segs.iter().rev() {
                if let Some(f) = first_seq(p, self.max_record)?
                    && f <= s + 1
                {
                    seg = *i;
                    break;
                }
            }
        }
        self.at = Some(Cursor {
            segment: seg,
            offset: 0,
        });
        Ok(true)
    }

    fn corrupt(&self, offset: u64, reason: impl Into<String>) -> JournalError {
        JournalError::Corrupt {
            path: segment_path(&self.dir, self.at.unwrap_or_default().segment),
            offset,
            reason: reason.into(),
        }
    }

    fn later_segment_exists(&self, after: u32) -> Result<bool, JournalError> {
        Ok(list_segments(&self.dir)?.iter().any(|(i, _)| *i > after))
    }

    /// One read: `Some(Some(record))`, `Some(None)` when progress was made
    /// without a record to return, `None` when there is nothing more yet.
    fn step(&mut self) -> Result<Option<Option<Record>>, JournalError> {
        let mut at = self.at.expect("resolved");
        let path = segment_path(&self.dir, at.segment);
        if self.reader.is_none() {
            if at.offset < SEGMENT_HEADER_LEN {
                let mut head = vec![];
                match File::open(&path) {
                    Ok(f) => {
                        f.take(SEGMENT_HEADER_LEN).read_to_end(&mut head)?;
                    }
                    Err(e) if e.kind() == io::ErrorKind::NotFound => {
                        return if self.later_segment_exists(at.segment)? {
                            Err(self.corrupt(0, "segment is missing"))
                        } else {
                            Ok(None)
                        };
                    }
                    Err(e) => return Err(e.into()),
                }
                if head.len() < SEGMENT_HEADER_LEN as usize {
                    return if self.later_segment_exists(at.segment)? {
                        Err(self.corrupt(0, "segment header is incomplete"))
                    } else {
                        Ok(None) // the writer is creating it
                    };
                }
                check_header(&head).map_err(|why| self.corrupt(0, why))?;
                at.offset = SEGMENT_HEADER_LEN;
                self.at = Some(at);
            }
            match FrameReader::open(&path, at.offset, u64::MAX, self.max_record) {
                Ok(r) => self.reader = Some(r),
                Err(e) if e.kind() == io::ErrorKind::NotFound => {
                    return Err(self.corrupt(at.offset, "segment is missing"));
                }
                Err(e) => return Err(e.into()),
            }
        }

        // First look; if nothing whole is there and the writer has moved on
        // to a later segment, look once more: everything in this segment
        // was written before the next one was created.
        let mut final_look = false;
        loop {
            let r = self.reader.as_mut().unwrap();
            let step = r.next()?;
            if let Step::Frame { seq, payload } = step {
                if self.durable_only && self.watermark.is_none_or(|w| seq > w) {
                    // Not durable yet: leave it for a later call.
                    r.rewind_to(at.offset)?;
                    return Ok(None);
                }
                if let Some(l) = self.last_seq
                    && seq != l + 1
                {
                    let (seq, off) = (seq, at.offset);
                    return Err(self.corrupt(off, format!("seq {seq} follows {l}")));
                }
                let rec = (seq > self.skip_through).then(|| Record {
                    seq,
                    payload: payload.to_vec(),
                });
                self.last_seq = Some(seq);
                at.offset = r.offset();
                self.at = Some(at);
                return Ok(Some(rec));
            }
            let what = step.describe();
            let is_end = matches!(step, Step::End);
            r.reset()?;
            let len = fs::metadata(&path)?.len();
            if len < at.offset {
                return Err(self.corrupt(
                    at.offset,
                    format!(
                        "segment was cut back to {len} bytes, behind this cursor: \
                         records after seq {} were lost in a crash before they were durable",
                        self.last_seq.map_or("?".into(), |s| s.to_string())
                    ),
                ));
            }
            if final_look {
                if is_end {
                    self.reader = None;
                    self.at = Some(Cursor {
                        segment: at.segment + 1,
                        offset: 0,
                    });
                    return Ok(Some(None));
                }
                return Err(self.corrupt(
                    at.offset,
                    format!("{what} in a segment the writer has finished"),
                ));
            }
            if !self.later_segment_exists(at.segment)? {
                return Ok(None);
            }
            final_look = true;
        }
    }
}

/// Seq of the first record in a segment, if it has one.
fn first_seq(path: &Path, max_record: usize) -> Result<Option<u64>, JournalError> {
    let mut r = FrameReader::open(path, SEGMENT_HEADER_LEN, u64::MAX, max_record)?;
    Ok(match r.next()? {
        Step::Frame { seq, .. } => Some(seq),
        _ => None,
    })
}

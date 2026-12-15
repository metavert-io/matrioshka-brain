//! Opening a journal: verify everything, repair a torn tail in the newest
//! segment, refuse anything else.

use std::fs::{self, File, OpenOptions};
use std::io::{self, Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};

use crate::format::{
    FRAME_HEADER_LEN, SEGMENT_HEADER_LEN, Watermark, check_header, frame_crc, list_segments,
    read_watermark, segment_header, sync_dir,
};
use crate::reader::{FrameReader, Step};
use crate::tail::Cursor;
use crate::{JournalError, Record};

/// What [`crate::Journal::open`] found.
#[derive(Clone, Debug)]
pub struct Recovery {
    pub(crate) dir: PathBuf,
    pub(crate) max_record: usize,
    pub(crate) segments: Vec<SegmentInfo>,
    pub(crate) last_seq: u64,
    pub(crate) repairs: Vec<Repair>,
    pub(crate) watermark: Watermark,
}

/// One verified segment.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SegmentInfo {
    pub index: u32,
    pub path: PathBuf,
    /// Bytes of verified data (header included).
    pub len: u64,
    pub first_seq: Option<u64>,
    pub last_seq: Option<u64>,
    pub records: u64,
}

/// A cut made during recovery.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Repair {
    pub segment: u32,
    pub path: PathBuf,
    /// Length the segment was cut back to.
    pub kept_bytes: u64,
    /// Bytes removed (copied to `saved_to` first, if any).
    pub cut_bytes: u64,
    pub saved_to: Option<PathBuf>,
    /// What the cut bytes looked like.
    pub reason: String,
}

impl Recovery {
    /// Seq of the last record, or 0 for an empty journal. New records
    /// continue from here.
    pub fn last_seq(&self) -> u64 {
        self.last_seq
    }

    /// Seq of the oldest record still on disk.
    pub fn first_seq(&self) -> Option<u64> {
        self.segments.iter().find_map(|s| s.first_seq)
    }

    pub fn record_count(&self) -> u64 {
        self.segments.iter().map(|s| s.records).sum()
    }

    /// Torn tails cut during this open; empty after a clean shutdown.
    pub fn repairs(&self) -> &[Repair] {
        &self.repairs
    }

    pub fn segments(&self) -> &[SegmentInfo] {
        &self.segments
    }

    /// Position just after the last recovered record (where a tailer that
    /// has shipped everything so far would stand).
    pub fn end_cursor(&self) -> Option<Cursor> {
        self.segments.last().map(|s| Cursor {
            segment: s.index,
            offset: s.len,
        })
    }

    /// Every recovered record, oldest first, read back from disk. Bounded
    /// to what recovery verified, so it is safe to run while the writer
    /// appends.
    pub fn records(&self) -> RecordIter {
        RecordIter {
            segments: self.segments.clone(),
            next: 0,
            reader: None,
            max_record: self.max_record,
        }
    }

    pub fn dir(&self) -> &Path {
        &self.dir
    }

    /// The durable watermark as found before this open. `Found(w)` with
    /// `w < last_seq()` is normal (records synced, or recovered from the
    /// page cache, after the watermark was last written). `Missing` or
    /// `Unreadable` mean it could not be checked. Either way the writer
    /// syncs the recovered records and rewrites the watermark on open.
    /// A watermark ahead of the records is never returned here: it fails
    /// the open with [`JournalError::DurableLost`].
    pub fn watermark(&self) -> Watermark {
        self.watermark
    }
}

/// Fails the open if records the watermark says were durable are gone.
fn check_watermark(dir: &Path, wm: Watermark, last_seq: u64) -> Result<(), JournalError> {
    match wm {
        Watermark::Found(w) if w > last_seq => Err(JournalError::DurableLost {
            dir: dir.to_path_buf(),
            watermark: w,
            last_seq,
        }),
        _ => Ok(()),
    }
}

/// Iterator over recovered records. See [`Recovery::records`].
pub struct RecordIter {
    segments: Vec<SegmentInfo>,
    next: usize,
    reader: Option<(FrameReader, usize)>,
    max_record: usize,
}

impl Iterator for RecordIter {
    type Item = Result<Record, JournalError>;

    fn next(&mut self) -> Option<Self::Item> {
        loop {
            if self.reader.is_none() {
                let s = self.segments.get(self.next)?;
                self.next += 1;
                match FrameReader::open(&s.path, SEGMENT_HEADER_LEN, s.len, self.max_record) {
                    Ok(r) => self.reader = Some((r, self.next - 1)),
                    Err(e) => {
                        self.next = self.segments.len();
                        return Some(Err(e.into()));
                    }
                }
            }
            let (r, i) = self.reader.as_mut().unwrap();
            let at = r.offset();
            match r.next() {
                Ok(Step::Frame { seq, payload }) => {
                    return Some(Ok(Record {
                        seq,
                        payload: payload.to_vec(),
                    }));
                }
                Ok(Step::End) => self.reader = None,
                Ok(other) => {
                    let e = JournalError::Corrupt {
                        path: self.segments[*i].path.clone(),
                        offset: at,
                        reason: format!("{} (changed since recovery)", other.describe()),
                    };
                    self.reader = None;
                    self.next = self.segments.len();
                    return Some(Err(e));
                }
                Err(e) => {
                    self.reader = None;
                    self.next = self.segments.len();
                    return Some(Err(e.into()));
                }
            }
        }
    }
}

fn corrupt(path: &Path, offset: u64, reason: impl Into<String>) -> JournalError {
    JournalError::Corrupt {
        path: path.to_path_buf(),
        offset,
        reason: reason.into(),
    }
}

fn read_from(path: &Path, at: u64) -> io::Result<Vec<u8>> {
    let mut f = File::open(path)?;
    f.seek(SeekFrom::Start(at))?;
    let mut v = vec![];
    f.read_to_end(&mut v)?;
    Ok(v)
}

/// The first offset in `rest` (after its start) where a whole frame with a
/// plausible seq and a matching checksum begins. Finding one means the
/// damage at the start of `rest` has good data after it: not a torn tail.
fn valid_frame_after(rest: &[u8], last_seq: u64, max_record: usize) -> Option<usize> {
    let max_seq = last_seq + 1 + (rest.len() / FRAME_HEADER_LEN) as u64;
    (1..rest.len()).find(|&p| {
        let r = &rest[p..];
        if r.len() < FRAME_HEADER_LEN {
            return false;
        }
        let len = u32::from_le_bytes(r[0..4].try_into().unwrap()) as usize;
        let seq = u64::from_le_bytes(r[8..16].try_into().unwrap());
        if len > max_record || FRAME_HEADER_LEN + len > r.len() || seq <= last_seq || seq > max_seq
        {
            return false;
        }
        let crc = u32::from_le_bytes(r[4..8].try_into().unwrap());
        frame_crc(seq, &r[FRAME_HEADER_LEN..FRAME_HEADER_LEN + len], &[]) == crc
    })
}

/// Copies `bytes` to `<segment>.torn-<n>` and returns that path.
fn save_aside(path: &Path, bytes: &[u8]) -> io::Result<PathBuf> {
    let name = path.file_name().unwrap().to_string_lossy().into_owned();
    let mut n = 0;
    let dest = loop {
        let p = path.with_file_name(format!("{name}.torn-{n}"));
        if !p.exists() {
            break p;
        }
        n += 1;
    };
    let mut f = File::create(&dest)?;
    f.write_all(bytes)?;
    f.sync_all()?;
    Ok(dest)
}

pub(crate) fn recover(dir: &Path, max_record: usize) -> Result<Recovery, JournalError> {
    let wm = read_watermark(dir)?;
    let segs = list_segments(dir)?;
    for w in segs.windows(2) {
        if w[1].0 != w[0].0 + 1 {
            return Err(corrupt(
                &w[1].1,
                0,
                format!(
                    "segment {} is missing between {} and {}",
                    w[0].0 + 1,
                    w[0].0,
                    w[1].0
                ),
            ));
        }
    }
    let mut last_seq: Option<u64> = None;
    let mut infos = vec![];
    let mut repairs = vec![];
    for (i, (index, path)) in segs.iter().enumerate() {
        let is_last = i + 1 == segs.len();
        let mut head = vec![];
        File::open(path)?
            .take(SEGMENT_HEADER_LEN)
            .read_to_end(&mut head)?;
        if let Err(why) = check_header(&head) {
            // A header that never fully reached the disk: only possible in
            // the newest segment, and only if nothing else is in the file.
            let all = fs::read(path)?;
            let torn = is_last
                && (head.len() < SEGMENT_HEADER_LEN as usize || all.iter().all(|&b| b == 0));
            if !torn {
                return Err(corrupt(path, 0, why));
            }
            // Refuse before changing anything.
            check_watermark(dir, wm, last_seq.unwrap_or(0))?;
            let saved = if all.is_empty() {
                None
            } else {
                Some(save_aside(path, &all)?)
            };
            let mut f = OpenOptions::new().write(true).open(path)?;
            f.set_len(0)?;
            f.write_all(&segment_header())?;
            f.sync_all()?;
            sync_dir(dir)?;
            repairs.push(Repair {
                segment: *index,
                path: path.clone(),
                kept_bytes: 0,
                cut_bytes: all.len() as u64,
                saved_to: saved,
                reason: why,
            });
            infos.push(SegmentInfo {
                index: *index,
                path: path.clone(),
                len: SEGMENT_HEADER_LEN,
                first_seq: None,
                last_seq: None,
                records: 0,
            });
            continue;
        }

        let mut r = FrameReader::open(path, SEGMENT_HEADER_LEN, u64::MAX, max_record)?;
        let (mut first, mut last_here, mut count) = (None, None, 0u64);
        let damage = loop {
            let at = r.offset();
            match r.next()? {
                Step::Frame { seq, .. } => {
                    let ok = match last_seq {
                        Some(p) => seq == p + 1,
                        None => seq >= 1,
                    };
                    if !ok {
                        return Err(corrupt(
                            path,
                            at,
                            format!(
                                "seq {seq} follows {}; seqs must rise by one",
                                last_seq.unwrap_or(0)
                            ),
                        ));
                    }
                    last_seq = Some(seq);
                    first.get_or_insert(seq);
                    last_here = Some(seq);
                    count += 1;
                }
                Step::End => break None,
                other => break Some(other.describe()),
            }
        };
        let mut len = r.offset();
        drop(r);
        if let Some(why) = damage {
            if !is_last {
                return Err(corrupt(
                    path,
                    len,
                    format!("{why} in a segment that is not the newest; nothing was cut"),
                ));
            }
            let rest = read_from(path, len)?;
            if let Some(p) = valid_frame_after(&rest, last_seq.unwrap_or(0), max_record) {
                return Err(corrupt(
                    path,
                    len,
                    format!(
                        "{why}, with a valid frame after it at byte {}; not a torn tail, \
                         so nothing was cut",
                        len + p as u64
                    ),
                ));
            }
            check_watermark(dir, wm, last_seq.unwrap_or(0))?;
            let saved = save_aside(path, &rest)?;
            let f = OpenOptions::new().write(true).open(path)?;
            f.set_len(len)?;
            f.sync_all()?;
            sync_dir(dir)?;
            repairs.push(Repair {
                segment: *index,
                path: path.clone(),
                kept_bytes: len,
                cut_bytes: rest.len() as u64,
                saved_to: Some(saved),
                reason: why,
            });
        }
        len = len.max(SEGMENT_HEADER_LEN);
        infos.push(SegmentInfo {
            index: *index,
            path: path.clone(),
            len,
            first_seq: first,
            last_seq: last_here,
            records: count,
        });
    }
    check_watermark(dir, wm, last_seq.unwrap_or(0))?;
    Ok(Recovery {
        dir: dir.to_path_buf(),
        max_record,
        segments: infos,
        last_seq: last_seq.unwrap_or(0),
        repairs,
        watermark: wm,
    })
}

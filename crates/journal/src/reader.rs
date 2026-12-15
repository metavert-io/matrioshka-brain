//! Frame-by-frame reading of one segment, shared by recovery, record
//! iteration and the tailer. Reading continues where the last `read`
//! stopped, so a file that grows is picked up on the next call.

use std::fs::File;
use std::io::{self, Read, Seek, SeekFrom};
use std::path::Path;

use crate::format::{FRAME_HEADER_LEN, frame_crc};

const READ_CHUNK: usize = 256 * 1024;

pub(crate) enum Step<'a> {
    /// A whole frame whose checksum matches.
    Frame { seq: u64, payload: &'a [u8] },
    /// No bytes after the last frame.
    End,
    /// Bytes after the last frame, but not a whole frame.
    Partial,
    /// A whole frame whose checksum fails.
    Checksum,
    /// A length field above the limit.
    TooLarge(u64),
}

impl Step<'_> {
    pub(crate) fn describe(&self) -> String {
        match self {
            Step::Frame { .. } => "frame".into(),
            Step::End => "end".into(),
            Step::Partial => "frame cut short".into(),
            Step::Checksum => "checksum mismatch".into(),
            Step::TooLarge(n) => format!("frame length {n} exceeds the limit"),
        }
    }
}

pub(crate) struct FrameReader {
    file: File,
    buf: Vec<u8>,
    /// Start of the unread bytes in `buf`.
    pos: usize,
    /// File offset of `buf[pos]`: the end of the last frame returned.
    offset: u64,
    /// File offset just past `buf`.
    read_to: u64,
    limit: u64,
    max_record: usize,
}

impl FrameReader {
    /// Reads frames from `offset` up to `limit` (exclusive).
    pub(crate) fn open(
        path: &Path,
        offset: u64,
        limit: u64,
        max_record: usize,
    ) -> io::Result<Self> {
        let mut file = File::open(path)?;
        file.seek(SeekFrom::Start(offset))?;
        Ok(FrameReader {
            file,
            buf: Vec::new(),
            pos: 0,
            offset,
            read_to: offset,
            limit,
            max_record,
        })
    }

    pub(crate) fn offset(&self) -> u64 {
        self.offset
    }

    /// Forgets read-ahead bytes, so the next call reads the file afresh
    /// from the end of the last frame returned.
    pub(crate) fn reset(&mut self) -> io::Result<()> {
        self.buf.clear();
        self.pos = 0;
        self.read_to = self.offset;
        self.file.seek(SeekFrom::Start(self.offset))?;
        Ok(())
    }

    /// Moves back to `offset` (a frame boundary already passed), so the
    /// frames after it are read again.
    pub(crate) fn rewind_to(&mut self, offset: u64) -> io::Result<()> {
        debug_assert!(offset <= self.offset);
        self.offset = offset;
        self.reset()
    }

    pub(crate) fn next(&mut self) -> io::Result<Step<'_>> {
        loop {
            let avail = self.buf.len() - self.pos;
            let need = if avail >= FRAME_HEADER_LEN {
                let h = &self.buf[self.pos..self.pos + FRAME_HEADER_LEN];
                let len = u32::from_le_bytes(h[0..4].try_into().unwrap()) as usize;
                if len > self.max_record {
                    return Ok(Step::TooLarge(len as u64));
                }
                let total = FRAME_HEADER_LEN + len;
                if avail >= total {
                    let crc = u32::from_le_bytes(h[4..8].try_into().unwrap());
                    let seq = u64::from_le_bytes(h[8..16].try_into().unwrap());
                    let start = self.pos + FRAME_HEADER_LEN;
                    if frame_crc(seq, &self.buf[start..start + len], &[]) != crc {
                        return Ok(Step::Checksum);
                    }
                    self.pos += total;
                    self.offset += total as u64;
                    return Ok(Step::Frame {
                        seq,
                        payload: &self.buf[start..start + len],
                    });
                }
                total
            } else {
                FRAME_HEADER_LEN
            };
            if !self.fill(need)? {
                return Ok(if self.buf.len() == self.pos {
                    Step::End
                } else {
                    Step::Partial
                });
            }
        }
    }

    /// Reads more bytes; `need` is the size of the frame being assembled.
    /// Returns false at the end of the file (or the limit).
    fn fill(&mut self, need: usize) -> io::Result<bool> {
        if self.pos > 0 {
            self.buf.drain(..self.pos);
            self.pos = 0;
        }
        let room = self.limit.saturating_sub(self.read_to);
        if room == 0 {
            return Ok(false);
        }
        let want = need.saturating_sub(self.buf.len()).max(READ_CHUNK);
        let want = (want as u64).min(room) as usize;
        let old = self.buf.len();
        self.buf.resize(old + want, 0);
        let n = loop {
            match self.file.read(&mut self.buf[old..]) {
                Ok(n) => break n,
                Err(e) if e.kind() == io::ErrorKind::Interrupted => {}
                Err(e) => {
                    self.buf.truncate(old);
                    return Err(e);
                }
            }
        };
        self.buf.truncate(old + n);
        self.read_to += n as u64;
        Ok(n > 0)
    }
}

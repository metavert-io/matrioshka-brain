//! Constants and helpers for the on-disk format.

use std::fs::{self, File};
use std::io;
use std::path::{Path, PathBuf};

/// First four bytes of every segment.
pub const MAGIC: [u8; 4] = *b"MBJ1";
/// Format version in the segment header.
pub const FORMAT_VERSION: u16 = 1;
/// Magic, version, two reserved bytes.
pub const SEGMENT_HEADER_LEN: u64 = 8;
/// Length, checksum, seq.
pub const FRAME_HEADER_LEN: usize = 16;

const PREFIX: &str = "journal-";
const EXT: &str = ".mbj";

pub fn segment_file_name(index: u32) -> String {
    format!("{PREFIX}{index:08}{EXT}")
}

pub(crate) fn segment_path(dir: &Path, index: u32) -> PathBuf {
    dir.join(segment_file_name(index))
}

pub(crate) fn segment_header() -> [u8; 8] {
    let v = FORMAT_VERSION.to_le_bytes();
    [MAGIC[0], MAGIC[1], MAGIC[2], MAGIC[3], v[0], v[1], 0, 0]
}

/// Checks a segment header; the error says what is wrong.
pub(crate) fn check_header(h: &[u8]) -> Result<(), String> {
    if h.len() < SEGMENT_HEADER_LEN as usize {
        return Err("segment header is incomplete".into());
    }
    if h[0..4] != MAGIC {
        return Err("not a journal segment (bad magic)".into());
    }
    let v = u16::from_le_bytes([h[4], h[5]]);
    if v != FORMAT_VERSION {
        return Err(format!(
            "format version {v}; this build reads {FORMAT_VERSION}"
        ));
    }
    Ok(())
}

fn parse_segment_name(name: &str) -> Option<u32> {
    let digits = name.strip_prefix(PREFIX)?.strip_suffix(EXT)?;
    if digits.is_empty() || !digits.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    digits.parse().ok()
}

/// Segment files in `dir`, by index. A missing directory has none.
pub(crate) fn list_segments(dir: &Path) -> io::Result<Vec<(u32, PathBuf)>> {
    let rd = match fs::read_dir(dir) {
        Ok(rd) => rd,
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(vec![]),
        Err(e) => return Err(e),
    };
    let mut v = vec![];
    for e in rd {
        let e = e?;
        if let Some(i) = e.file_name().to_str().and_then(parse_segment_name) {
            v.push((i, e.path()));
        }
    }
    v.sort();
    Ok(v)
}

pub(crate) fn frame_crc(seq: u64, a: &[u8], b: &[u8]) -> u32 {
    let mut h = crc32fast::Hasher::new();
    h.update(&seq.to_le_bytes());
    h.update(a);
    h.update(b);
    h.finalize()
}

/// Frame header for a payload of `len` bytes made of `a ‖ b`.
pub(crate) fn frame_header(seq: u64, a: &[u8], b: &[u8]) -> [u8; FRAME_HEADER_LEN] {
    let len = (a.len() + b.len()) as u32;
    let mut h = [0u8; FRAME_HEADER_LEN];
    h[0..4].copy_from_slice(&len.to_le_bytes());
    h[4..8].copy_from_slice(&frame_crc(seq, a, b).to_le_bytes());
    h[8..16].copy_from_slice(&seq.to_le_bytes());
    h
}

/// Makes a directory entry (a new or removed file) durable.
pub(crate) fn sync_dir(dir: &Path) -> io::Result<()> {
    #[cfg(unix)]
    {
        File::open(dir)?.sync_all()
    }
    #[cfg(not(unix))]
    {
        let _ = (dir, File::open);
        Ok(())
    }
}

/// The durable watermark: the highest seq known to be on disk, rewritten
/// in place after each sync that advanced it.
pub const WATERMARK_FILE_NAME: &str = "durable.seq";
const WATERMARK_MAGIC: [u8; 4] = *b"MBJW";
pub(crate) const WATERMARK_LEN: usize = 16;

/// What the watermark file holds.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Watermark {
    /// No `durable.seq` file.
    Missing,
    /// The file exists but is not a whole, checksummed watermark (a write
    /// torn by a power cut, or not ours).
    Unreadable,
    /// The highest durable seq the writer recorded.
    Found(u64),
}

/// `[b"MBJW"][seq: u64 LE][crc32 of the first 12 bytes: u32 LE]`.
pub(crate) fn encode_watermark(seq: u64) -> [u8; WATERMARK_LEN] {
    let mut b = [0u8; WATERMARK_LEN];
    b[0..4].copy_from_slice(&WATERMARK_MAGIC);
    b[4..12].copy_from_slice(&seq.to_le_bytes());
    let crc = crc32fast::hash(&b[0..12]);
    b[12..16].copy_from_slice(&crc.to_le_bytes());
    b
}

pub(crate) fn decode_watermark(b: &[u8]) -> Watermark {
    if b.len() != WATERMARK_LEN
        || b[0..4] != WATERMARK_MAGIC
        || crc32fast::hash(&b[0..12]).to_le_bytes() != b[12..16]
    {
        return Watermark::Unreadable;
    }
    Watermark::Found(u64::from_le_bytes(b[4..12].try_into().unwrap()))
}

/// Reads the durable watermark of the journal in `dir`.
pub fn read_watermark(dir: &Path) -> io::Result<Watermark> {
    match fs::read(dir.join(WATERMARK_FILE_NAME)) {
        Ok(b) => Ok(decode_watermark(&b)),
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(Watermark::Missing),
        Err(e) => Err(e),
    }
}

/// Overwrites the watermark in place: one 16-byte positioned write, no
/// fsync. It is written only after the data it covers was synced, so if
/// it survives a power cut, so did that data.
pub(crate) fn write_watermark(f: &File, seq: u64) -> io::Result<()> {
    let b = encode_watermark(seq);
    #[cfg(unix)]
    {
        std::os::unix::fs::FileExt::write_all_at(f, &b, 0)
    }
    #[cfg(not(unix))]
    {
        use std::io::{Seek, SeekFrom, Write};
        let mut f = f;
        f.seek(SeekFrom::Start(0))?;
        f.write_all(&b)
    }
}

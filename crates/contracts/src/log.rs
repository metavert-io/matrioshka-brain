//! The append-only event log: hourly segment files of frames, written in
//! `available_at` order. Phase 2's replay reads these.
//!
//! A segment starts with an 8-byte header: `b"MBEV"` then the contract version
//! (u16 LE) and two reserved bytes. Frames follow.

use std::fs::{self, File, OpenOptions};
use std::io::{self, BufReader, BufWriter, Write};
use std::path::{Path, PathBuf};

use crate::CONTRACT_VERSION;
use crate::event::Event;
use crate::frame::{self, FrameError};

const MAGIC: &[u8; 4] = b"MBEV";

/// Hour bucket for a microsecond timestamp, used in segment names.
fn hour_of(ts_us: i64) -> i64 {
    ts_us.div_euclid(3_600 * 1_000_000)
}

pub fn segment_name(hour: i64) -> String {
    format!("events-{hour:010}.mbev")
}

/// Appends events to hourly segments. Flushes on [`LogWriter::flush`]; call
/// [`LogWriter::sync`] to force data to disk.
pub struct LogWriter {
    dir: PathBuf,
    hour: i64,
    out: Option<BufWriter<File>>,
    buf: Vec<u8>,
    last_available_at: i64,
    last_seq: u64,
    repaired: Vec<(PathBuf, u64)>,
}

/// Whether a read error at byte `at` of a segment is what a crash mid-write
/// leaves behind: a frame cut short at the end of the file, a last frame
/// whose bytes never reached the disk (checksum fails, nothing after it), or
/// zeros a filesystem filled in after a power cut. A frame that passed its
/// checksum but does not decode was written whole, so it is never torn; nor
/// is a damaged frame with data after it. Those stop the brain instead of
/// being cut away.
fn is_torn(e: &FrameError, bytes: &[u8], at: usize) -> bool {
    let rest = bytes.get(at..).unwrap_or_default();
    if rest.iter().all(|&b| b == 0) {
        return true;
    }
    match e {
        FrameError::Io(io) => io.kind() == io::ErrorKind::UnexpectedEof,
        FrameError::Checksum => {
            let len = rest
                .get(0..4)
                .map_or(0, |b| u32::from_le_bytes(b.try_into().unwrap()) as usize);
            8 + len >= rest.len()
        }
        FrameError::TooLarge(_) | FrameError::Decode(_) => false,
    }
}

/// Segment header: magic, contract version, two reserved bytes.
const HEADER_LEN: u64 = 8;

impl LogWriter {
    pub fn open(dir: impl Into<PathBuf>) -> io::Result<Self> {
        let dir = dir.into();
        fs::create_dir_all(&dir)?;
        Ok(LogWriter {
            dir,
            hour: i64::MIN,
            out: None,
            buf: Vec::with_capacity(4096),
            last_available_at: i64::MIN,
            last_seq: 0,
            repaired: vec![],
        })
    }

    /// The last sequence number written, or 0.
    pub fn last_seq(&self) -> u64 {
        self.last_seq
    }

    /// `available_at` of the last event written or found on resume.
    pub fn last_available_at(&self) -> Option<i64> {
        (self.last_available_at != i64::MIN).then_some(self.last_available_at)
    }

    /// Resumes numbering after an existing log (returns the last seq found).
    ///
    /// A crash can leave a torn frame at the end of a segment. Anything after
    /// the last good frame is moved to `<segment>.torn-<n>` and the segment is
    /// cut back, so new events are never appended behind unreadable bytes.
    pub fn resume(&mut self) -> Result<u64, FrameError> {
        let mut last = 0;
        let mut last_at = i64::MIN;
        self.repaired = vec![];
        for path in segments(&self.dir)? {
            let len = fs::metadata(&path)?.len();
            let good = if len < HEADER_LEN {
                0 // torn before the header was complete: rewrite it
            } else {
                let mut r = SegmentReader::open(&path)?;
                // Stops at the end or at a torn tail. Any other read error is
                // returned: repairing on it could cut good records.
                loop {
                    match r.next_event() {
                        Ok(Some(ev)) => {
                            last = last.max(ev.seq);
                            last_at = last_at.max(ev.available_at);
                        }
                        Ok(None) => break,
                        Err(e) => {
                            let bytes = fs::read(&path)?;
                            if is_torn(&e, &bytes, r.offset as usize) {
                                break;
                            }
                            return Err(FrameError::Io(io::Error::new(
                                io::ErrorKind::InvalidData,
                                format!(
                                    "{}: unreadable frame at byte {} ({e}) with data after it; \
                                     not a torn tail, so nothing was cut",
                                    path.display(),
                                    r.offset
                                ),
                            )));
                        }
                    }
                }
                r.offset
            };
            if len > good {
                let bytes = fs::read(&path)?;
                let mut n = 0;
                let torn = loop {
                    let p = path.with_extension(format!("mbev.torn-{n}"));
                    if !p.exists() {
                        break p;
                    }
                    n += 1;
                };
                fs::write(&torn, &bytes[good as usize..])?;
                OpenOptions::new().write(true).open(&path)?.set_len(good)?;
                self.repaired.push((path.clone(), len - good));
            }
        }
        self.last_seq = last;
        self.last_available_at = last_at;
        Ok(last)
    }

    /// Segments cut back by the last `resume`, with the bytes moved aside.
    pub fn repaired(&self) -> &[(PathBuf, u64)] {
        &self.repaired
    }

    /// Appends an event. Panics in debug builds if `available_at` goes
    /// backwards; the recorder guarantees order.
    pub fn append(&mut self, ev: &Event) -> Result<(), FrameError> {
        debug_assert!(
            ev.available_at >= self.last_available_at,
            "log order violated"
        );
        let h = hour_of(ev.available_at);
        if h != self.hour || self.out.is_none() {
            self.roll(h)?;
        }
        self.buf.clear();
        frame::encode_into(ev, &mut self.buf)?;
        self.out.as_mut().unwrap().write_all(&self.buf)?;
        self.last_available_at = ev.available_at;
        self.last_seq = ev.seq;
        Ok(())
    }

    pub fn flush(&mut self) -> io::Result<()> {
        if let Some(o) = self.out.as_mut() {
            o.flush()?;
        }
        Ok(())
    }

    /// Flushes buffered bytes to the OS and returns a handle to the current
    /// segment, so another thread can `sync_data` it without holding up writes.
    pub fn flush_for_sync(&mut self) -> io::Result<Option<File>> {
        match self.out.as_mut() {
            Some(o) => {
                o.flush()?;
                Ok(Some(o.get_ref().try_clone()?))
            }
            None => Ok(None),
        }
    }

    pub fn sync(&mut self) -> io::Result<()> {
        if let Some(o) = self.out.as_mut() {
            o.flush()?;
            o.get_ref().sync_data()?;
        }
        Ok(())
    }

    fn roll(&mut self, hour: i64) -> Result<(), FrameError> {
        if let Some(mut o) = self.out.take() {
            o.flush()?;
            o.get_ref().sync_data()?;
        }
        let path = self.dir.join(segment_name(hour));
        let new = !path.exists() || fs::metadata(&path)?.len() == 0;
        // A segment holds one contract: one an older build wrote is
        // rewritten in the current format before anything is appended.
        if !new && SegmentReader::open(&path)?.contract != CONTRACT_VERSION {
            upgrade_segment(&path)?;
        }
        let f = OpenOptions::new().create(true).append(true).open(&path)?;
        let mut w = BufWriter::with_capacity(64 * 1024, f);
        if new {
            w.write_all(MAGIC)?;
            w.write_all(&CONTRACT_VERSION.to_le_bytes())?;
            w.write_all(&[0, 0])?;
        }
        self.out = Some(w);
        self.hour = hour;
        Ok(())
    }
}

/// Rewrites a segment written by an older contract in the current one
/// (through a temporary file, so a crash leaves either version whole).
pub fn upgrade_segment(path: &Path) -> Result<(), FrameError> {
    let mut r = SegmentReader::open(path)?;
    let tmp = path.with_extension("mbev.upgrading");
    let mut w = BufWriter::new(File::create(&tmp)?);
    w.write_all(MAGIC)?;
    w.write_all(&CONTRACT_VERSION.to_le_bytes())?;
    w.write_all(&[0, 0])?;
    let mut buf = Vec::new();
    while let Some(ev) = r.next_event()? {
        buf.clear();
        frame::encode_into(&ev, &mut buf)?;
        w.write_all(&buf)?;
    }
    let f = w.into_inner().map_err(|e| e.into_error())?;
    f.sync_all()?;
    fs::rename(&tmp, path)?;
    Ok(())
}

/// Segment files in a log directory, oldest first.
pub fn segments(dir: &Path) -> io::Result<Vec<PathBuf>> {
    let mut v: Vec<PathBuf> = match fs::read_dir(dir) {
        Ok(rd) => rd
            .filter_map(|e| e.ok().map(|e| e.path()))
            .filter(|p| p.extension().is_some_and(|x| x == "mbev"))
            .collect(),
        Err(e) if e.kind() == io::ErrorKind::NotFound => vec![],
        Err(e) => return Err(e),
    };
    v.sort();
    Ok(v)
}

pub struct SegmentReader {
    r: BufReader<File>,
    scratch: Vec<u8>,
    pub contract: u16,
    /// Bytes of the segment read so far, up to the end of the last good frame.
    pub offset: u64,
}

impl SegmentReader {
    pub fn open(path: &Path) -> Result<Self, FrameError> {
        let mut f = File::open(path)?;
        let mut head = [0u8; 8];
        io::Read::read_exact(&mut f, &mut head)?;
        if &head[0..4] != MAGIC {
            return Err(FrameError::Io(io::Error::new(
                io::ErrorKind::InvalidData,
                "not an event segment",
            )));
        }
        let contract = u16::from_le_bytes([head[4], head[5]]);
        if contract != CONTRACT_VERSION
            && !crate::legacy::v1::VERSIONS.contains(&contract)
            && !crate::legacy::v2::VERSIONS.contains(&contract)
            && !crate::legacy::v3::VERSIONS.contains(&contract)
            && !crate::legacy::v4::VERSIONS.contains(&contract)
        {
            return Err(FrameError::Io(io::Error::new(
                io::ErrorKind::InvalidData,
                format!(
                    "{}: written with contract {contract}; this build reads 1 to {}",
                    path.display(),
                    CONTRACT_VERSION
                ),
            )));
        }
        Ok(SegmentReader {
            r: BufReader::with_capacity(256 * 1024, f),
            scratch: Vec::new(),
            contract,
            offset: HEADER_LEN,
        })
    }

    /// The next event, in the current types whatever contract wrote it.
    pub fn next_event(&mut self) -> Result<Option<Event>, FrameError> {
        let ev = if crate::legacy::v1::VERSIONS.contains(&self.contract) {
            frame::read_frame::<crate::legacy::v1::Event, _>(&mut self.r, &mut self.scratch)?
                .map(Event::from)
        } else if crate::legacy::v2::VERSIONS.contains(&self.contract) {
            frame::read_frame::<crate::legacy::v2::Event, _>(&mut self.r, &mut self.scratch)?
                .map(Event::from)
        } else {
            frame::read_frame(&mut self.r, &mut self.scratch)?
        };
        if ev.is_some() {
            self.offset += 8 + self.scratch.len() as u64;
        }
        Ok(ev)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::event::*;

    fn ev(seq: u64, at: i64) -> Event {
        Event {
            seq,
            event_time: at - 5,
            available_at: at,
            source: Source::Derived,
            instrument: None,
            evidence: None,
            body: Body::Gap(Gap {
                feed: "t".into(),
                missing: Some(seq),
                reason: "test".into(),
            }),
        }
    }

    #[test]
    fn writes_and_reads_back_across_hours() {
        let dir = tempfile::tempdir().unwrap();
        let mut w = LogWriter::open(dir.path()).unwrap();
        let hour = 3_600_000_000i64;
        for i in 0..10u64 {
            w.append(&ev(i + 1, 5 * hour + (i as i64) * hour / 4))
                .unwrap();
        }
        w.sync().unwrap();
        let segs = segments(dir.path()).unwrap();
        assert_eq!(segs.len(), 3);
        let mut seen = vec![];
        for s in segs {
            let mut r = SegmentReader::open(&s).unwrap();
            while let Some(e) = r.next_event().unwrap() {
                seen.push(e.seq);
            }
        }
        assert_eq!(seen, (1..=10).collect::<Vec<_>>());

        let mut w2 = LogWriter::open(dir.path()).unwrap();
        assert_eq!(w2.resume().unwrap(), 10);
        assert_eq!(w2.last_available_at(), Some(5 * hour + 9 * hour / 4));
    }

    #[test]
    fn torn_tail_is_tolerated_on_resume() {
        let dir = tempfile::tempdir().unwrap();
        let mut w = LogWriter::open(dir.path()).unwrap();
        w.append(&ev(1, 10)).unwrap();
        w.append(&ev(2, 11)).unwrap();
        w.sync().unwrap();
        drop(w);
        let seg = &segments(dir.path()).unwrap()[0];
        let mut f = OpenOptions::new().append(true).open(seg).unwrap();
        f.write_all(&[9, 0, 0, 0, 1]).unwrap(); // half a header
        let mut w2 = LogWriter::open(dir.path()).unwrap();
        assert_eq!(w2.resume().unwrap(), 2);
        assert_eq!(w2.repaired().len(), 1);
        assert_eq!(w2.repaired()[0].1, 5);

        // New events land after the good frames and read back in full.
        w2.append(&ev(3, 12)).unwrap();
        w2.sync().unwrap();
        drop(w2);
        let mut r = SegmentReader::open(seg).unwrap();
        let mut seqs = vec![];
        while let Some(e) = r.next_event().unwrap() {
            seqs.push(e.seq);
        }
        assert_eq!(seqs, vec![1, 2, 3]);
        let mut w3 = LogWriter::open(dir.path()).unwrap();
        assert_eq!(w3.resume().unwrap(), 3);
        assert!(w3.repaired().is_empty());
    }

    #[test]
    fn a_segment_torn_inside_its_header_is_rewritten() {
        let dir = tempfile::tempdir().unwrap();
        let mut w = LogWriter::open(dir.path()).unwrap();
        w.append(&ev(1, 10)).unwrap();
        w.sync().unwrap();
        drop(w);
        let seg = segments(dir.path()).unwrap()[0].clone();
        OpenOptions::new()
            .write(true)
            .open(&seg)
            .unwrap()
            .set_len(3)
            .unwrap();
        let mut w2 = LogWriter::open(dir.path()).unwrap();
        assert_eq!(w2.resume().unwrap(), 0);
        w2.append(&ev(1, 10)).unwrap();
        w2.sync().unwrap();
        let mut r = SegmentReader::open(&seg).unwrap();
        assert_eq!(r.next_event().unwrap().unwrap().seq, 1);
    }

    /// A contract-1 segment as Phase 1 wrote it, holders included.
    fn write_v1_segment(path: &Path, events: &[crate::legacy::v1::Event]) {
        let mut b = Vec::new();
        b.extend_from_slice(MAGIC);
        b.extend_from_slice(&1u16.to_le_bytes());
        b.extend_from_slice(&[0, 0]);
        for e in events {
            frame::encode_into(e, &mut b).unwrap();
        }
        fs::write(path, b).unwrap();
    }

    fn v1_events() -> Vec<crate::legacy::v1::Event> {
        use crate::legacy::v1;
        let h = v1::Event {
            seq: 1,
            event_time: 10,
            available_at: 10,
            source: Source::CoinGeckoRest,
            instrument: None,
            evidence: None,
            body: v1::Body::Holders(v1::Holders {
                mint: Some(mb_types::Pubkey([1; 32])),
                top: vec![
                    (mb_types::Pubkey([2; 32]), 12.5, Some("pool".into())),
                    (mb_types::Pubkey([3; 32]), 0.0, None),
                ],
            }),
        };
        let g = v1::Event {
            seq: 2,
            event_time: 11,
            available_at: 11,
            source: Source::Derived,
            instrument: None,
            evidence: None,
            body: v1::Body::Gap(Gap {
                feed: "t".into(),
                missing: None,
                reason: "x".into(),
            }),
        };
        vec![h, g]
    }

    #[test]
    fn contract_1_segments_read_in_current_types() {
        // Pins the legacy encoding, so the v1 types can't drift.
        let mut bytes = Vec::new();
        for e in v1_events() {
            frame::encode_into(&e, &mut bytes).unwrap();
        }
        assert_eq!(
            format!("{:08x}-{}", crc32fast::hash(&bytes), bytes.len()),
            "0c3a2322-156" // checked against the Phase 1 code (2e0b616)
        );
        let dir = tempfile::tempdir().unwrap();
        let seg = dir.path().join(segment_name(0));
        write_v1_segment(&seg, &v1_events());
        let mut r = SegmentReader::open(&seg).unwrap();
        assert_eq!(r.contract, 1);
        let Body::Holders(h) = r.next_event().unwrap().unwrap().body else {
            panic!("holders")
        };
        assert_eq!(h.top[0].pct, Some(12.5));
        assert_eq!(h.top[0].label.as_deref(), Some("pool"));
        assert_eq!(h.top[1].pct, None, "v1 stored a missing share as 0");
        assert_eq!(r.next_event().unwrap().unwrap().seq, 2);
        assert!(r.next_event().unwrap().is_none());
        // Resume reads it without cutting anything.
        let mut w = LogWriter::open(dir.path()).unwrap();
        assert_eq!(w.resume().unwrap(), 2);
        assert!(w.repaired().is_empty());
    }

    #[test]
    fn contract_2_segments_read_with_no_virtual_reserves() {
        use crate::legacy::v2;
        let e = v2::Event {
            seq: 5,
            event_time: 20,
            available_at: 21,
            source: Source::SolanaWs,
            instrument: Some(mb_types::InstrumentId(7)),
            evidence: None,
            body: v2::Body::PoolReserves(v2::PoolReserves {
                slot: 9,
                base_raw: 1_000,
                quote_raw: 2_000,
                price_quote: Some(2.0),
            }),
        };
        let mut b = Vec::new();
        b.extend_from_slice(MAGIC);
        b.extend_from_slice(&2u16.to_le_bytes());
        b.extend_from_slice(&[0, 0]);
        frame::encode_into(&e, &mut b).unwrap();
        // Pins the contract-2 encoding, so the v2 types can't drift.
        assert_eq!(
            format!(
                "{:08x}-{}",
                crc32fast::hash(&b[HEADER_LEN as usize..]),
                b.len()
            ),
            V2_GOLDEN
        );
        let dir = tempfile::tempdir().unwrap();
        let seg = dir.path().join(segment_name(0));
        fs::write(&seg, b).unwrap();
        let mut r = SegmentReader::open(&seg).unwrap();
        assert_eq!(r.contract, 2);
        let got = r.next_event().unwrap().unwrap();
        assert_eq!(got.seq, 5);
        assert_eq!(
            got.body,
            Body::PoolReserves(PoolReserves {
                slot: 9,
                base_raw: 1_000,
                quote_raw: 2_000,
                price_quote: Some(2.0),
                virtual_quote: 0,
            })
        );
        let mut w = LogWriter::open(dir.path()).unwrap();
        assert_eq!(w.resume().unwrap(), 5);
    }

    /// A contract-3 segment (before `Body::Regime`) reads with the current
    /// decoder, and appending to it upgrades it to the current contract.
    #[test]
    fn contract_3_segments_read_as_current_and_upgrade() {
        let mut b = Vec::new();
        b.extend_from_slice(MAGIC);
        b.extend_from_slice(&3u16.to_le_bytes());
        b.extend_from_slice(&[0, 0]);
        for i in 1..=2 {
            frame::encode_into(&ev(i, 10 + i as i64), &mut b).unwrap();
        }
        let dir = tempfile::tempdir().unwrap();
        let seg = dir.path().join(segment_name(0));
        fs::write(&seg, b).unwrap();
        let mut r = SegmentReader::open(&seg).unwrap();
        assert_eq!(r.contract, 3);
        assert_eq!(r.next_event().unwrap().unwrap(), ev(1, 11));
        assert_eq!(r.next_event().unwrap().unwrap(), ev(2, 12));
        assert!(r.next_event().unwrap().is_none());
        let mut w = LogWriter::open(dir.path()).unwrap();
        assert_eq!(w.resume().unwrap(), 2);
        w.append(&ev(3, 13)).unwrap();
        w.sync().unwrap();
        drop(w);
        let mut r = SegmentReader::open(&seg).unwrap();
        assert_eq!(r.contract, CONTRACT_VERSION);
        let mut seqs = vec![];
        while let Some(e) = r.next_event().unwrap() {
            seqs.push(e.seq);
        }
        assert_eq!(seqs, vec![1, 2, 3]);
    }

    /// A contract-4 segment (before `Body::Quote`) reads with the current
    /// decoder, and appending a quote upgrades it to the current contract.
    #[test]
    fn contract_4_segments_read_as_current_and_upgrade() {
        let mut b = Vec::new();
        b.extend_from_slice(MAGIC);
        b.extend_from_slice(&4u16.to_le_bytes());
        b.extend_from_slice(&[0, 0]);
        for i in 1..=2 {
            frame::encode_into(&ev(i, 10 + i as i64), &mut b).unwrap();
        }
        let dir = tempfile::tempdir().unwrap();
        let seg = dir.path().join(segment_name(0));
        fs::write(&seg, b).unwrap();
        let mut r = SegmentReader::open(&seg).unwrap();
        assert_eq!(r.contract, 4);
        assert_eq!(r.next_event().unwrap().unwrap(), ev(1, 11));
        assert_eq!(r.next_event().unwrap().unwrap(), ev(2, 12));
        assert!(r.next_event().unwrap().is_none());
        let mut w = LogWriter::open(dir.path()).unwrap();
        assert_eq!(w.resume().unwrap(), 2);
        let quote = Event {
            seq: 3,
            event_time: 13,
            available_at: 13,
            source: Source::Jupiter,
            instrument: None,
            evidence: None,
            body: Body::Quote(ExternalQuote {
                venue: crate::exec::Venue::Jupiter,
                mint_in: mb_types::Pubkey([1; 32]),
                mint_out: mb_types::Pubkey([2; 32]),
                amount_in: 1_000_000_000,
                amount_out: 150_000_000,
                min_out: 149_250_000,
                slippage_bps: 50,
                context_slot: Some(7),
                price_impact_pct: Some(0.01),
                route_label: "Fake".into(),
                valid_for_us: 60_000_000,
            }),
        };
        w.append(&quote).unwrap();
        w.sync().unwrap();
        drop(w);
        let mut r = SegmentReader::open(&seg).unwrap();
        assert_eq!(r.contract, CONTRACT_VERSION);
        let mut got = vec![];
        while let Some(e) = r.next_event().unwrap() {
            got.push(e);
        }
        assert_eq!(got.len(), 3);
        assert_eq!(got[2], quote);
    }

    /// Checked against the contract-2 code (862dc75).
    const V2_GOLDEN: &str = "fcce92a1-38";

    #[test]
    fn appending_to_an_older_segment_upgrades_it_first() {
        let dir = tempfile::tempdir().unwrap();
        let seg = dir.path().join(segment_name(0));
        write_v1_segment(&seg, &v1_events());
        let mut w = LogWriter::open(dir.path()).unwrap();
        w.resume().unwrap();
        w.append(&ev(3, 12)).unwrap();
        w.sync().unwrap();
        drop(w);
        let mut r = SegmentReader::open(&seg).unwrap();
        assert_eq!(r.contract, CONTRACT_VERSION);
        let mut seqs = vec![];
        while let Some(e) = r.next_event().unwrap() {
            seqs.push(e.seq);
        }
        assert_eq!(seqs, vec![1, 2, 3]);
    }

    #[test]
    fn damage_with_data_after_it_is_not_cut() {
        let dir = tempfile::tempdir().unwrap();
        let mut w = LogWriter::open(dir.path()).unwrap();
        for i in 1..=3 {
            w.append(&ev(i, 10 + i as i64)).unwrap();
        }
        w.sync().unwrap();
        drop(w);
        let seg = &segments(dir.path()).unwrap()[0];
        let mut bytes = fs::read(seg).unwrap();
        // Corrupt the second frame's payload; the third follows it.
        let first = 8 + u32::from_le_bytes(bytes[8..12].try_into().unwrap()) as usize + 8;
        bytes[first + 8 + 2] ^= 0xff;
        fs::write(seg, &bytes).unwrap();
        let mut w2 = LogWriter::open(dir.path()).unwrap();
        let e = w2.resume().unwrap_err().to_string();
        assert!(e.contains("nothing was cut"), "{e}");
        assert_eq!(fs::read(seg).unwrap(), bytes, "segment untouched");
    }

    #[test]
    fn a_zero_filled_tail_is_torn() {
        let dir = tempfile::tempdir().unwrap();
        let mut w = LogWriter::open(dir.path()).unwrap();
        w.append(&ev(1, 10)).unwrap();
        w.sync().unwrap();
        drop(w);
        let seg = &segments(dir.path()).unwrap()[0];
        let mut f = OpenOptions::new().append(true).open(seg).unwrap();
        f.write_all(&[0; 4096]).unwrap();
        let mut w2 = LogWriter::open(dir.path()).unwrap();
        assert_eq!(w2.resume().unwrap(), 1);
        assert_eq!(w2.repaired()[0].1, 4096);
    }
}

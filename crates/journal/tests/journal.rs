use std::fs::{self, OpenOptions};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use mb_journal::*;

/// Deterministic payload for a seq: 0..300 bytes, content tied to the seq.
fn payload(seq: u64) -> Vec<u8> {
    let n = (seq * 37 % 300) as usize;
    (0..n).map(|i| (seq as usize * 31 + i * 7) as u8).collect()
}

fn opts() -> JournalOptions {
    JournalOptions::default()
}

fn small_segments(bytes: u64) -> JournalOptions {
    JournalOptions {
        segment_bytes: bytes,
        ..JournalOptions::default()
    }
}

fn write_n(dir: &Path, o: JournalOptions, n: u64) {
    let (mut w, rec) = Journal::open(dir, o).unwrap();
    for _ in 0..n {
        let seq = w.last_seq() + 1;
        assert_eq!(w.append(&payload(seq)).unwrap(), seq);
    }
    w.sync().unwrap();
    assert!(rec.repairs().is_empty());
}

fn all_records(rec: &Recovery) -> Vec<Record> {
    rec.records().collect::<Result<Vec<_>, _>>().unwrap()
}

fn check_records(rec: &Recovery, first: u64, last: u64) {
    let rs = all_records(rec);
    assert_eq!(rs.len() as u64, last + 1 - first);
    for (r, seq) in rs.iter().zip(first..=last) {
        assert_eq!(r.seq, seq);
        assert_eq!(r.payload, payload(seq), "payload of seq {seq}");
    }
}

fn segments(dir: &Path) -> Vec<PathBuf> {
    let mut v: Vec<PathBuf> = fs::read_dir(dir)
        .unwrap()
        .map(|e| e.unwrap().path())
        .filter(|p| p.extension().is_some_and(|x| x == "mbj"))
        .collect();
    v.sort();
    v
}

fn copy_dir(from: &Path, to: &Path) {
    for e in fs::read_dir(from).unwrap() {
        let p = e.unwrap().path();
        fs::copy(&p, to.join(p.file_name().unwrap())).unwrap();
    }
}

/// Writes a durable watermark the way the writer does (pins the format).
fn set_watermark(dir: &Path, seq: u64) {
    let mut b = b"MBJW".to_vec();
    b.extend_from_slice(&seq.to_le_bytes());
    let crc = crc32fast::hash(&b);
    b.extend_from_slice(&crc.to_le_bytes());
    fs::write(dir.join(WATERMARK_FILE_NAME), b).unwrap();
}

/// Offset of the last frame in a segment.
fn last_frame_start(seg: &Path) -> u64 {
    let b = fs::read(seg).unwrap();
    let mut at = 8usize;
    let mut last = at;
    while at < b.len() {
        last = at;
        let len = u32::from_le_bytes(b[at..at + 4].try_into().unwrap()) as usize;
        at += 16 + len;
    }
    last as u64
}

#[test]
fn append_and_recover_round_trip() {
    let d = tempfile::tempdir().unwrap();
    write_n(d.path(), opts(), 500);
    let (_w, rec) = Journal::open(d.path(), opts()).unwrap();
    assert_eq!(rec.last_seq(), 500);
    assert_eq!(rec.first_seq(), Some(1));
    assert_eq!(rec.record_count(), 500);
    assert!(rec.repairs().is_empty());
    check_records(&rec, 1, 500);
}

#[test]
fn empty_journal_starts_at_one() {
    let d = tempfile::tempdir().unwrap();
    let (mut w, rec) = Journal::open(d.path().join("j"), opts()).unwrap();
    assert_eq!(rec.last_seq(), 0);
    assert_eq!(rec.record_count(), 0);
    assert_eq!(w.append(b"x").unwrap(), 1);
    assert_eq!(segments(&d.path().join("j")).len(), 1);
}

#[test]
fn on_disk_format_is_pinned() {
    let d = tempfile::tempdir().unwrap();
    {
        let (mut w, _) = Journal::open(d.path(), opts()).unwrap();
        w.append(b"hello").unwrap();
        w.append(b"").unwrap();
    }
    let b = fs::read(d.path().join("journal-00000000.mbj")).unwrap();
    assert_eq!(&b[0..8], b"MBJ1\x01\x00\x00\x00");
    assert_eq!(&b[8..12], &5u32.to_le_bytes());
    let mut crc_in = 1u64.to_le_bytes().to_vec();
    crc_in.extend_from_slice(b"hello");
    assert_eq!(&b[12..16], &crc32fast::hash(&crc_in).to_le_bytes());
    assert_eq!(&b[16..24], &1u64.to_le_bytes());
    assert_eq!(&b[24..29], b"hello");
    assert_eq!(&b[29..33], &0u32.to_le_bytes());
    assert_eq!(&b[37..45], &2u64.to_le_bytes());
    assert_eq!(b.len(), 45);
}

#[test]
fn seq_continues_after_reopen() {
    let d = tempfile::tempdir().unwrap();
    write_n(d.path(), opts(), 10);
    write_n(d.path(), opts(), 5);
    let (mut w, rec) = Journal::open(d.path(), opts()).unwrap();
    assert_eq!(rec.last_seq(), 15);
    assert_eq!(w.append(&payload(16)).unwrap(), 16);
    drop(w);
    let (_w, rec) = Journal::open(d.path(), opts()).unwrap();
    check_records(&rec, 1, 16);
}

#[test]
fn a_second_writer_is_refused() {
    let d = tempfile::tempdir().unwrap();
    let (_w, _) = Journal::open(d.path(), opts()).unwrap();
    assert!(matches!(
        Journal::open(d.path(), opts()),
        Err(JournalError::Locked(_))
    ));
}

#[test]
fn rotation_across_segments() {
    let d = tempfile::tempdir().unwrap();
    write_n(d.path(), small_segments(2048), 400);
    let segs = segments(d.path());
    assert!(segs.len() > 20, "{} segments", segs.len());
    for s in &segs {
        // Each segment stays within the limit unless it holds one record.
        let len = fs::metadata(s).unwrap().len();
        assert!(len <= 2048 || last_frame_start(s) == 8, "{len}");
    }
    write_n(d.path(), small_segments(2048), 100);
    let (_w, rec) = Journal::open(d.path(), small_segments(2048)).unwrap();
    assert_eq!(rec.last_seq(), 500);
    assert_eq!(rec.segments().len(), segments(d.path()).len());
    check_records(&rec, 1, 500);
    // Indices are consecutive from zero.
    for (i, s) in rec.segments().iter().enumerate() {
        assert_eq!(s.index as usize, i);
    }
}

#[test]
fn torn_tail_at_every_byte_of_the_final_frame() {
    let src = tempfile::tempdir().unwrap();
    write_n(src.path(), small_segments(4096), 60);
    let segs = segments(src.path());
    assert!(segs.len() >= 2);
    let last = segs.last().unwrap();
    let start = last_frame_start(last);
    let full = fs::metadata(last).unwrap().len();
    let n_last = 60u64;
    for cut in start..full {
        let d = tempfile::tempdir().unwrap();
        copy_dir(src.path(), d.path());
        let seg = d.path().join(last.file_name().unwrap());
        OpenOptions::new()
            .write(true)
            .open(&seg)
            .unwrap()
            .set_len(cut)
            .unwrap();
        // A torn final frame was never synced, so the watermark is behind it.
        set_watermark(d.path(), n_last - 1);
        let (mut w, rec) = Journal::open(d.path(), small_segments(4096)).unwrap();
        assert_eq!(rec.last_seq(), n_last - 1, "cut at {cut}");
        assert_eq!(rec.watermark(), Watermark::Found(n_last - 1));
        if cut == start {
            assert!(rec.repairs().is_empty());
        } else {
            assert_eq!(rec.repairs().len(), 1);
            let r = &rec.repairs()[0];
            assert_eq!(r.kept_bytes, start);
            assert_eq!(r.cut_bytes, cut - start);
            let saved = fs::read(r.saved_to.as_ref().unwrap()).unwrap();
            assert_eq!(saved.len() as u64, cut - start);
        }
        assert_eq!(fs::metadata(&seg).unwrap().len(), start);
        check_records(&rec, 1, n_last - 1);
        // The lost record's seq is reused, behind the good frames.
        assert_eq!(w.append(&payload(n_last)).unwrap(), n_last);
        drop(w);
        let (_w, rec) = Journal::open(d.path(), small_segments(4096)).unwrap();
        assert!(rec.repairs().is_empty());
        check_records(&rec, 1, n_last);
    }
}

#[test]
fn bad_checksum_on_the_final_frame_is_cut() {
    let d = tempfile::tempdir().unwrap();
    write_n(d.path(), opts(), 20);
    let seg = &segments(d.path())[0];
    let mut b = fs::read(seg).unwrap();
    let start = last_frame_start(seg) as usize;
    let last = b.len() - 1;
    b[last] ^= 0x40;
    fs::write(seg, &b).unwrap();
    set_watermark(d.path(), 19); // the final frame never got synced
    let (_w, rec) = Journal::open(d.path(), opts()).unwrap();
    assert_eq!(rec.last_seq(), 19);
    assert_eq!(rec.repairs()[0].kept_bytes, start as u64);
    assert!(rec.repairs()[0].reason.contains("checksum"));
}

#[test]
fn garbage_appended_at_the_end_is_cut() {
    for (k, garbage) in [
        vec![0u8; 4096],
        vec![0xff; 3],
        vec![7u8; 16],
        (0..1000u32)
            .map(|i| (i.wrapping_mul(2654435761) >> 13) as u8)
            .collect(),
        // A plausible header whose length fits, with a wrong checksum.
        {
            let mut g = vec![4, 0, 0, 0, 1, 2, 3, 4];
            g.extend_from_slice(&21u64.to_le_bytes());
            g.extend_from_slice(b"abcd");
            g
        },
    ]
    .into_iter()
    .enumerate()
    {
        let d = tempfile::tempdir().unwrap();
        write_n(d.path(), opts(), 20);
        let seg = &segments(d.path())[0];
        let good = fs::metadata(seg).unwrap().len();
        OpenOptions::new()
            .append(true)
            .open(seg)
            .unwrap()
            .write_all(&garbage)
            .unwrap();
        let (_w, rec) = Journal::open(d.path(), opts()).unwrap();
        assert_eq!(rec.last_seq(), 20, "case {k}");
        assert_eq!(rec.repairs().len(), 1, "case {k}");
        assert_eq!(rec.repairs()[0].kept_bytes, good);
        assert_eq!(rec.repairs()[0].cut_bytes, garbage.len() as u64);
        check_records(&rec, 1, 20);
    }
}

#[test]
fn damage_in_the_newest_segment_with_valid_frames_after_is_an_error() {
    let d = tempfile::tempdir().unwrap();
    write_n(d.path(), opts(), 20);
    let seg = &segments(d.path())[0];
    let mut b = fs::read(seg).unwrap();
    b[8 + 16 + 3] ^= 0x01; // payload of an early frame (seq 1 has 37 bytes)
    fs::write(seg, &b).unwrap();
    let e = Journal::open(d.path(), opts()).err().unwrap().to_string();
    assert!(e.contains("nothing was cut"), "{e}");
    assert_eq!(fs::read(seg).unwrap(), b, "segment untouched");
}

#[test]
fn corruption_in_an_earlier_segment_is_a_hard_error() {
    let d = tempfile::tempdir().unwrap();
    write_n(d.path(), small_segments(4096), 200);
    let segs = segments(d.path());
    assert!(segs.len() >= 3);
    let victim = &segs[1];
    let before: Vec<Vec<u8>> = segs.iter().map(|s| fs::read(s).unwrap()).collect();
    let mut b = before[1].clone();
    let mid = b.len() / 2;
    b[mid] ^= 0x10;
    fs::write(victim, &b).unwrap();
    let e = Journal::open(d.path(), small_segments(4096)).err().unwrap();
    assert!(matches!(e, JournalError::Corrupt { .. }), "{e}");
    assert!(e.to_string().contains("not the newest"), "{e}");
    // Nothing on disk changed and nothing was set aside.
    for (i, s) in segs.iter().enumerate() {
        let now = fs::read(s).unwrap();
        if i == 1 {
            assert_eq!(now, b);
        } else {
            assert_eq!(now, before[i]);
        }
    }
    // + journal.lock and durable.seq
    assert_eq!(fs::read_dir(d.path()).unwrap().count(), segs.len() + 2);

    // A torn end of an older segment is not repaired either.
    fs::write(victim, &before[1][..before[1].len() - 3]).unwrap();
    assert!(Journal::open(d.path(), small_segments(4096)).is_err());
}

#[test]
fn a_missing_middle_segment_is_a_hard_error() {
    let d = tempfile::tempdir().unwrap();
    write_n(d.path(), small_segments(4096), 200);
    let segs = segments(d.path());
    fs::remove_file(&segs[1]).unwrap();
    let e = Journal::open(d.path(), small_segments(4096)).err().unwrap();
    assert!(e.to_string().contains("missing"), "{e}");
}

#[test]
fn old_segments_may_be_removed_from_the_front() {
    let d = tempfile::tempdir().unwrap();
    write_n(d.path(), small_segments(4096), 200);
    let segs = segments(d.path());
    fs::remove_file(&segs[0]).unwrap();
    let (mut w, rec) = Journal::open(d.path(), small_segments(4096)).unwrap();
    let first = rec.first_seq().unwrap();
    assert!(first > 1);
    check_records(&rec, first, 200);
    assert_eq!(w.append(&payload(201)).unwrap(), 201);
}

#[test]
fn a_torn_segment_header_is_rewritten() {
    for keep in [0u64, 3, 7] {
        let d = tempfile::tempdir().unwrap();
        write_n(d.path(), small_segments(4096), 100);
        let segs = segments(d.path());
        let last_full = Journal::open(d.path(), small_segments(4096))
            .unwrap()
            .1
            .segments()
            .iter()
            .rev()
            .nth(1)
            .unwrap()
            .last_seq
            .unwrap();
        OpenOptions::new()
            .write(true)
            .open(segs.last().unwrap())
            .unwrap()
            .set_len(keep)
            .unwrap();
        set_watermark(d.path(), last_full);
        let (mut w, rec) = Journal::open(d.path(), small_segments(4096)).unwrap();
        assert_eq!(rec.last_seq(), last_full);
        assert_eq!(rec.repairs().len(), 1);
        assert_eq!(rec.repairs()[0].cut_bytes, keep);
        let seq = w.append(&payload(last_full + 1)).unwrap();
        assert_eq!(seq, last_full + 1);
        drop(w);
        let (_w, rec) = Journal::open(d.path(), small_segments(4096)).unwrap();
        check_records(&rec, 1, last_full + 1);
    }
}

#[test]
fn group_commit_publishes_durable_seq() {
    let d = tempfile::tempdir().unwrap();
    let (h, rec, join) = Journal::spawn(d.path(), opts()).unwrap();
    assert_eq!(rec.last_seq(), 0);
    let watch = h.watch();
    let waiter = std::thread::spawn(move || watch.wait_durable(500, Duration::from_secs(10)));
    let mut last = 0;
    for _ in 0..500 {
        let seq = h.next_seq();
        last = h.append(&payload(seq)).unwrap();
        assert_eq!(last, seq);
    }
    assert!(waiter.join().unwrap().unwrap() >= 500);
    let d2 = h.wait_durable(last, Duration::from_secs(10)).unwrap();
    assert!(d2 >= last);
    assert_eq!(h.durable_seq(), 500);
    assert_eq!(h.written_seq(), 500);
    assert_eq!(read_watermark(d.path()).unwrap(), Watermark::Found(500));
    // A seq that will never come times out.
    assert!(matches!(
        h.wait_durable(10_000, Duration::from_millis(20)),
        Err(WaitError::Timeout { durable: 500 })
    ));
    let watch = h.watch();
    h.shutdown();
    assert_eq!(join.join().unwrap().unwrap(), 500);
    assert!(watch.is_stopped());
    assert!(matches!(
        watch.wait_durable(501, Duration::from_secs(1)),
        Err(WaitError::Closed { durable: 500 })
    ));
    let (_w, rec) = Journal::open(d.path(), opts()).unwrap();
    check_records(&rec, 1, 500);
}

#[test]
fn an_isolated_record_becomes_durable_quickly() {
    let d = tempfile::tempdir().unwrap();
    let o = JournalOptions {
        idle_wait: Duration::from_secs(60), // only wait_durable's nudge wakes it
        ..opts()
    };
    let (h, _, join) = Journal::spawn(d.path(), o).unwrap();
    std::thread::sleep(Duration::from_millis(20)); // writer goes idle
    let seq = h.append(b"reservation").unwrap();
    let t = Instant::now();
    h.wait_durable(seq, Duration::from_secs(5)).unwrap();
    assert!(t.elapsed() < Duration::from_secs(1), "{:?}", t.elapsed());
    drop(h);
    join.join().unwrap().unwrap();
}

#[test]
fn clean_shutdown_flushes_everything() {
    let d = tempfile::tempdir().unwrap();
    let o = JournalOptions {
        commit_interval: Duration::from_secs(60),
        idle_wait: Duration::from_secs(60),
        ..opts()
    };
    let (h, _, join) = Journal::spawn(d.path(), o.clone()).unwrap();
    for _ in 0..1000 {
        let s = h.next_seq();
        h.append(&payload(s)).unwrap();
    }
    drop(h);
    assert_eq!(join.join().unwrap().unwrap(), 1000);
    let (h, rec, join) = Journal::spawn(d.path(), o).unwrap();
    check_records(&rec, 1, 1000);
    assert_eq!(h.next_seq(), 1001);
    drop(h);
    join.join().unwrap().unwrap();
}

#[test]
fn full_queue_is_reported_and_no_seq_is_lost() {
    let d = tempfile::tempdir().unwrap();
    let o = JournalOptions {
        queue_bytes: 4096,
        max_record: 1000,
        idle_wait: Duration::from_secs(60),
        ..opts()
    };
    let (h, _, join) = Journal::spawn(d.path(), o).unwrap();
    std::thread::sleep(Duration::from_millis(20)); // writer goes idle
    let rec = vec![9u8; 900];
    let mut ok = vec![];
    let mut full = false;
    for _ in 0..100 {
        match h.append(&rec) {
            Ok(s) => ok.push(s),
            Err(AppendError::Full) => {
                full = true;
                break;
            }
            Err(e) => panic!("{e}"),
        }
    }
    assert!(full, "queue never filled");
    assert!(ok.len() <= 5, "{} records fit in 4 KiB", ok.len());
    let before = h.next_seq();
    assert_eq!(before, *ok.last().unwrap() + 1, "Full used no seq");
    assert!(matches!(
        h.append(&[0; 1001]),
        Err(AppendError::TooLarge {
            len: 1001,
            max: 1000
        })
    ));
    h.wait_durable(*ok.last().unwrap(), Duration::from_secs(5))
        .unwrap();
    assert_eq!(h.queued_bytes(), 0);
    assert_eq!(h.append(&rec).unwrap(), before);
    drop(h);
    assert_eq!(join.join().unwrap().unwrap(), before);
    let (_w, rec) = Journal::open(d.path(), opts()).unwrap();
    let seqs: Vec<u64> = rec.records().map(|r| r.unwrap().seq).collect();
    assert_eq!(seqs, (1..=before).collect::<Vec<_>>());
}

#[test]
fn records_wrap_around_the_ring() {
    // A small ring forces records to straddle its end.
    let d = tempfile::tempdir().unwrap();
    let o = JournalOptions {
        queue_bytes: 1000,
        max_record: 300,
        ..small_segments(8192)
    };
    let (h, _, join) = Journal::spawn(d.path(), o).unwrap();
    for _ in 0..3000 {
        let s = h.next_seq();
        let p = payload(s);
        loop {
            match h.append(&p) {
                Ok(got) => {
                    assert_eq!(got, s);
                    break;
                }
                Err(AppendError::Full) => std::thread::yield_now(),
                Err(e) => panic!("{e}"),
            }
        }
    }
    drop(h);
    assert_eq!(join.join().unwrap().unwrap(), 3000);
    let (_w, rec) = Journal::open(d.path(), small_segments(8192)).unwrap();
    check_records(&rec, 1, 3000);
}

#[test]
fn tailer_follows_a_live_writer_across_rotation() {
    let d = tempfile::tempdir().unwrap();
    let o = JournalOptions {
        commit_interval: Duration::from_micros(200),
        idle_wait: Duration::from_micros(200),
        ..small_segments(16 * 1024)
    };
    let (h, _, join) = Journal::spawn(d.path(), o).unwrap();
    let dir = d.path().to_path_buf();
    const N: u64 = 20_000;
    let reader = std::thread::spawn(move || {
        let mut t = Tailer::new(dir, TailFrom::Start);
        let mut next = 1;
        let deadline = Instant::now() + Duration::from_secs(60);
        let mut batches = 0;
        while next <= N {
            assert!(Instant::now() < deadline, "tailer stalled at {next}");
            let b = t.next_batch(97).unwrap();
            if b.is_empty() {
                std::thread::yield_now();
                continue;
            }
            batches += 1;
            for r in b {
                assert_eq!(r.seq, next);
                assert_eq!(r.payload, payload(next), "seq {next}");
                next += 1;
            }
        }
        (t.cursor().unwrap(), batches)
    });
    for _ in 0..N {
        let s = h.next_seq();
        let p = payload(s);
        while let Err(e) = h.append(&p) {
            assert_eq!(e, AppendError::Full);
            std::thread::yield_now();
        }
        if s % 500 == 0 {
            std::thread::sleep(Duration::from_millis(1));
        }
    }
    let (cursor, batches) = reader.join().unwrap();
    assert!(batches > 10);
    drop(h);
    join.join().unwrap().unwrap();
    let (w, _) = Journal::open(d.path(), small_segments(16 * 1024)).unwrap();
    assert_eq!(cursor, w.end_cursor());
}

/// Writes a finished journal into `to` a few bytes at a time (segments in
/// order, each finished before the next exists), polling a tailer after
/// every write: it must never return a partial or wrong record.
#[test]
fn tailer_never_returns_a_partial_record() {
    let src = tempfile::tempdir().unwrap();
    write_n(src.path(), small_segments(2048), 150);
    let dst = tempfile::tempdir().unwrap();
    // Raw frames, no writer and so no watermark: read what is written.
    let mut t = Tailer::new(dst.path(), TailFrom::Start).durable_only(false);
    let mut next = 1;
    let mut step = 1usize;
    for seg in segments(src.path()) {
        let bytes = fs::read(&seg).unwrap();
        let out = dst.path().join(seg.file_name().unwrap());
        let mut f = OpenOptions::new()
            .create(true)
            .append(true)
            .open(&out)
            .unwrap();
        let mut at = 0;
        while at < bytes.len() {
            let n = step.min(bytes.len() - at);
            f.write_all(&bytes[at..at + n]).unwrap();
            at += n;
            step = step % 23 + 1;
            for r in t.next_batch(1000).unwrap() {
                assert_eq!(r.seq, next);
                assert_eq!(r.payload, payload(next));
                next += 1;
            }
        }
    }
    for r in t.next_batch(1000).unwrap() {
        assert_eq!(r.seq, next);
        next += 1;
    }
    assert_eq!(next, 151);
}

#[test]
fn tailer_waits_on_a_bad_checksum_at_the_live_end() {
    let d = tempfile::tempdir().unwrap();
    write_n(d.path(), opts(), 5);
    let seg = segments(d.path())[0].clone();
    let good = fs::read(&seg).unwrap();
    // A whole-looking last frame whose bytes are not all there yet.
    let mut b = good.clone();
    let start = last_frame_start(&seg) as usize;
    let end = b.len() - 1;
    b[end] ^= 0xff;
    fs::write(&seg, &b).unwrap();
    let mut t = Tailer::new(d.path(), TailFrom::Start);
    let r = t.next_batch(100).unwrap();
    assert_eq!(r.len(), 4);
    assert_eq!(t.cursor().unwrap().offset, start as u64);
    assert!(t.next_batch(100).unwrap().is_empty());
    fs::write(&seg, &good).unwrap(); // the write completes
    let r = t.next_batch(100).unwrap();
    assert_eq!(r.len(), 1);
    assert_eq!(r[0].seq, 5);
}

#[test]
fn tailer_resumes_from_a_saved_cursor_or_seq() {
    let d = tempfile::tempdir().unwrap();
    write_n(d.path(), small_segments(2048), 300);
    let mut t = Tailer::new(d.path(), TailFrom::Start);
    let first = t.next_batch(123).unwrap();
    assert_eq!(first.last().unwrap().seq, 123);
    // Round-trip the cursor through text and postcard.
    let c = t.cursor().unwrap();
    let text = c.to_string();
    let back: Cursor = text.parse().unwrap();
    let bytes = postcard::to_allocvec(&c).unwrap();
    assert_eq!(postcard::from_bytes::<Cursor>(&bytes).unwrap(), back);
    assert!("12".parse::<Cursor>().is_err());

    let mut t2 = Tailer::new(d.path(), TailFrom::Cursor(back));
    let rest = t2.next_batch(1000).unwrap();
    assert_eq!(rest.first().unwrap().seq, 124);
    assert_eq!(rest.last().unwrap().seq, 300);

    for s in [0u64, 1, 57, 123, 299, 300] {
        let mut t3 = Tailer::new(d.path(), TailFrom::AfterSeq(s));
        let rs = t3.next_batch(1000).unwrap();
        assert_eq!(
            rs.first().map(|r| r.seq),
            (s < 300).then_some(s + 1),
            "after {s}"
        );
        assert_eq!(rs.len() as u64, 300 - s);
    }
}

#[test]
fn tailer_waits_for_a_journal_that_does_not_exist_yet() {
    let d = tempfile::tempdir().unwrap();
    let dir = d.path().join("later");
    let mut t = Tailer::new(&dir, TailFrom::Start);
    assert!(t.next_batch(10).unwrap().is_empty());
    assert!(t.cursor().is_none());
    write_n(&dir, opts(), 3);
    assert_eq!(t.next_batch(10).unwrap().len(), 3);
}

#[test]
fn tailer_reports_a_segment_cut_back_behind_it() {
    let d = tempfile::tempdir().unwrap();
    write_n(d.path(), opts(), 10);
    let mut t = Tailer::new(d.path(), TailFrom::Start);
    assert_eq!(t.next_batch(100).unwrap().len(), 10);
    // A crash lost the last records and recovery cut the file back.
    let seg = &segments(d.path())[0];
    let start = last_frame_start(seg);
    OpenOptions::new()
        .write(true)
        .open(seg)
        .unwrap()
        .set_len(start)
        .unwrap();
    let e = t.next_batch(100).unwrap_err().to_string();
    assert!(e.contains("cut back"), "{e}");
}

#[test]
fn watermark_follows_sync() {
    let d = tempfile::tempdir().unwrap();
    let (mut w, rec) = Journal::open(d.path(), small_segments(2048)).unwrap();
    assert_eq!(rec.watermark(), Watermark::Missing);
    assert_eq!(read_watermark(d.path()).unwrap(), Watermark::Found(0));
    for s in 1..=10 {
        w.append(&payload(s)).unwrap();
    }
    w.flush().unwrap();
    assert_eq!(read_watermark(d.path()).unwrap(), Watermark::Found(0));
    assert_eq!(w.sync().unwrap(), 10);
    assert_eq!(read_watermark(d.path()).unwrap(), Watermark::Found(10));
    // Rotation syncs the finished segment, and with it the watermark.
    let seg = w.segment_index();
    let mut s = 11;
    while w.segment_index() == seg {
        w.append(&payload(s)).unwrap();
        s += 1;
    }
    assert_eq!(read_watermark(d.path()).unwrap(), Watermark::Found(s - 2));
    assert_eq!(
        fs::metadata(d.path().join(WATERMARK_FILE_NAME))
            .unwrap()
            .len(),
        16
    );
}

#[test]
fn a_missing_watermark_is_reported_and_rewritten() {
    let d = tempfile::tempdir().unwrap();
    write_n(d.path(), opts(), 20);
    fs::remove_file(d.path().join(WATERMARK_FILE_NAME)).unwrap();
    let (_w, rec) = Journal::open(d.path(), opts()).unwrap();
    assert_eq!(rec.watermark(), Watermark::Missing);
    assert_eq!(read_watermark(d.path()).unwrap(), Watermark::Found(20));
    check_records(&rec, 1, 20);
}

#[test]
fn a_stale_watermark_is_brought_up_to_date() {
    let d = tempfile::tempdir().unwrap();
    write_n(d.path(), opts(), 20);
    set_watermark(d.path(), 5);
    let (_w, rec) = Journal::open(d.path(), opts()).unwrap();
    assert_eq!(rec.watermark(), Watermark::Found(5));
    assert_eq!(rec.last_seq(), 20);
    assert_eq!(read_watermark(d.path()).unwrap(), Watermark::Found(20));
}

#[test]
fn an_unreadable_watermark_is_reported_and_rewritten() {
    // A seq of 99 (ahead of the journal) with a bad checksum must not count.
    let mut bad_crc = b"MBJW".to_vec();
    bad_crc.extend_from_slice(&99u64.to_le_bytes());
    bad_crc.extend_from_slice(&[0, 0, 0, 0]);
    for junk in [vec![], vec![1, 2, 3], vec![0; 16], bad_crc, vec![7; 40]] {
        let d = tempfile::tempdir().unwrap();
        write_n(d.path(), opts(), 20);
        fs::write(d.path().join(WATERMARK_FILE_NAME), &junk).unwrap();
        let (_w, rec) = Journal::open(d.path(), opts()).unwrap();
        assert_eq!(rec.watermark(), Watermark::Unreadable, "{junk:?}");
        assert_eq!(read_watermark(d.path()).unwrap(), Watermark::Found(20));
        assert_eq!(
            fs::metadata(d.path().join(WATERMARK_FILE_NAME))
                .unwrap()
                .len(),
            16
        );
    }
}

#[test]
fn a_watermark_ahead_of_the_disk_stops_the_open_and_changes_nothing() {
    let d = tempfile::tempdir().unwrap();
    write_n(d.path(), opts(), 20);
    let seg = segments(d.path())[0].clone();
    // The disk kept only 18 of the 20 synced records, plus a torn tail.
    let start19 = {
        let b = fs::read(&seg).unwrap();
        let mut at = 8usize;
        for _ in 0..18 {
            at += 16 + u32::from_le_bytes(b[at..at + 4].try_into().unwrap()) as usize;
        }
        at as u64
    };
    OpenOptions::new()
        .write(true)
        .open(&seg)
        .unwrap()
        .set_len(start19 + 7)
        .unwrap();
    let before = fs::read(&seg).unwrap();
    let e = Journal::open(d.path(), opts()).err().unwrap();
    match &e {
        JournalError::DurableLost {
            watermark,
            last_seq,
            ..
        } => assert_eq!((*watermark, *last_seq), (20, 18)),
        other => panic!("{other}"),
    }
    assert!(e.to_string().contains("delete durable.seq"), "{e}");
    assert_eq!(fs::read(&seg).unwrap(), before, "torn tail not cut");
    assert_eq!(read_watermark(d.path()).unwrap(), Watermark::Found(20));
    assert!(
        fs::read_dir(d.path()).unwrap().all(|e| !e
            .unwrap()
            .file_name()
            .to_string_lossy()
            .contains("torn")),
        "nothing set aside"
    );
    // Deleting the watermark is the operator's way to accept the loss.
    fs::remove_file(d.path().join(WATERMARK_FILE_NAME)).unwrap();
    let (mut w, rec) = Journal::open(d.path(), opts()).unwrap();
    assert_eq!(rec.watermark(), Watermark::Missing);
    assert_eq!(rec.last_seq(), 18);
    assert_eq!(rec.repairs().len(), 1);
    assert_eq!(w.append(b"next").unwrap(), 19);
}

#[test]
fn a_lost_newest_segment_is_caught_by_the_watermark() {
    let d = tempfile::tempdir().unwrap();
    write_n(d.path(), small_segments(4096), 200);
    let segs = segments(d.path());
    fs::remove_file(segs.last().unwrap()).unwrap();
    let e = Journal::open(d.path(), small_segments(4096)).err().unwrap();
    assert!(
        matches!(e, JournalError::DurableLost { watermark: 200, .. }),
        "{e}"
    );
}

#[test]
fn tailer_returns_only_durable_records_by_default() {
    let d = tempfile::tempdir().unwrap();
    let (mut w, _) = Journal::open(d.path(), opts()).unwrap();
    for s in 1..=10 {
        w.append(&payload(s)).unwrap();
    }
    w.sync().unwrap();
    for s in 11..=15 {
        w.append(&payload(s)).unwrap();
    }
    w.flush().unwrap(); // written, not durable

    let mut t = Tailer::new(d.path(), TailFrom::Start);
    let got: Vec<u64> = t.next_batch(100).unwrap().iter().map(|r| r.seq).collect();
    assert_eq!(got, (1..=10).collect::<Vec<_>>());
    assert_eq!(t.watermark(), Some(10));
    assert!(t.next_batch(100).unwrap().is_empty());

    let mut fast = Tailer::new(d.path(), TailFrom::Start).durable_only(false);
    assert_eq!(fast.next_batch(100).unwrap().len(), 15);

    w.sync().unwrap();
    let got: Vec<u64> = t.next_batch(100).unwrap().iter().map(|r| r.seq).collect();
    assert_eq!(got, (11..=15).collect::<Vec<_>>());
    assert_eq!(t.cursor(), Some(w.end_cursor()));
}

#[test]
fn tailer_waits_for_a_watermark() {
    let d = tempfile::tempdir().unwrap();
    write_n(d.path(), opts(), 5);
    let wm = fs::read(d.path().join(WATERMARK_FILE_NAME)).unwrap();
    fs::remove_file(d.path().join(WATERMARK_FILE_NAME)).unwrap();
    let mut t = Tailer::new(d.path(), TailFrom::Start);
    assert!(t.next_batch(10).unwrap().is_empty());
    assert_eq!(t.watermark(), None);
    fs::write(d.path().join(WATERMARK_FILE_NAME), &wm).unwrap();
    assert_eq!(t.next_batch(3).unwrap().len(), 3);
    // A watermark caught mid-rewrite (torn) keeps the last good value.
    fs::write(d.path().join(WATERMARK_FILE_NAME), &wm[..9]).unwrap();
    assert_eq!(t.next_batch(10).unwrap().len(), 2);
    assert_eq!(t.watermark(), Some(5));
}

/// Property: with a live writer syncing on its own schedule, no batch ever
/// holds a record above the watermark the tailer read for it, and that
/// watermark never runs ahead of the one on disk.
#[test]
fn tailer_never_passes_the_watermark() {
    let d = tempfile::tempdir().unwrap();
    let o = JournalOptions {
        commit_interval: Duration::from_millis(5),
        ..small_segments(32 * 1024)
    };
    let (h, _, join) = Journal::spawn(d.path(), o).unwrap();
    let dir = d.path().to_path_buf();
    const N: u64 = 30_000;
    let reader = std::thread::spawn(move || {
        let mut t = Tailer::new(&dir, TailFrom::Start);
        let mut next = 1;
        let mut batches = 0u64;
        let deadline = Instant::now() + Duration::from_secs(60);
        while next <= N {
            assert!(Instant::now() < deadline, "tailer stalled at {next}");
            let b = t.next_batch(250).unwrap();
            let wm = t.watermark().unwrap_or(0);
            if let Some(last) = b.last() {
                assert!(last.seq <= wm, "returned {} past watermark {wm}", last.seq);
                batches += 1;
            }
            match read_watermark(&dir).unwrap() {
                Watermark::Found(now) => assert!(wm <= now),
                other => panic!("{other:?}"),
            }
            for r in b {
                assert_eq!(r.seq, next);
                assert_eq!(r.payload, payload(next));
                next += 1;
            }
        }
        batches
    });
    for _ in 0..N {
        let s = h.next_seq();
        let p = payload(s);
        while let Err(e) = h.append(&p) {
            assert_eq!(e, AppendError::Full);
            std::thread::yield_now();
        }
        if s % 300 == 0 {
            std::thread::sleep(Duration::from_micros(500));
        }
    }
    assert!(reader.join().unwrap() > 5);
    drop(h);
    join.join().unwrap().unwrap();
}

//! A process killed with SIGKILL mid-stream: every record at or below the
//! last durable seq it reported must survive, intact and in order.
//!
//! The parent runs this test binary again as a child (selecting
//! `crash_child`), reads the durable seqs it prints, and kills it. SIGKILL
//! ends the process but not the OS, so this covers process crashes; torn
//! writes from power loss are covered by the truncation tests.

use std::io::{BufRead, BufReader, Write};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

use mb_journal::*;

const DIR_VAR: &str = "MB_JOURNAL_CRASH_DIR";

fn payload(seq: u64) -> Vec<u8> {
    let n = 40 + (seq * 13 % 200) as usize;
    (0..n).map(|i| (seq as usize ^ (i * 11)) as u8).collect()
}

/// Only does anything when run by the parent test.
#[test]
fn crash_child() {
    let Ok(dir) = std::env::var(DIR_VAR) else {
        return;
    };
    let o = JournalOptions {
        segment_bytes: 256 * 1024, // rotate often
        ..JournalOptions::default()
    };
    let (h, _, _join) = Journal::spawn(&dir, o).unwrap();
    let mut out = std::io::stdout().lock();
    loop {
        let s = h.next_seq();
        match h.append(&payload(s)) {
            Ok(_) => {}
            Err(AppendError::Full) => std::thread::yield_now(),
            Err(e) => panic!("{e}"),
        }
        if s % 200 == 0 {
            writeln!(out, "durable {}", h.durable_seq()).unwrap();
            out.flush().unwrap();
        }
    }
}

#[test]
fn records_durable_before_sigkill_survive() {
    let d = tempfile::tempdir().unwrap();
    for round in 0..3 {
        let mut child = Command::new(std::env::current_exe().unwrap())
            .args(["--exact", "crash_child", "--nocapture", "--test-threads=1"])
            .env(DIR_VAR, d.path())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
            .unwrap();
        let mut lines = BufReader::new(child.stdout.take().unwrap()).lines();
        let mut durable = 0u64;
        let start = Instant::now();
        let target = Duration::from_millis(150 + round * 100);
        while start.elapsed() < target || durable == 0 {
            assert!(start.elapsed() < Duration::from_secs(30), "child stalled");
            let Some(line) = lines.next() else { break };
            if let Some(n) = line.unwrap().strip_prefix("durable ") {
                durable = durable.max(n.parse().unwrap());
            }
        }
        child.kill().unwrap(); // SIGKILL
        child.wait().unwrap();
        assert!(durable > 0, "round {round}: nothing became durable");

        let (_w, rec) = Journal::open(d.path(), JournalOptions::default()).unwrap();
        assert!(
            rec.last_seq() >= durable,
            "round {round}: recovered through {} but {durable} was durable",
            rec.last_seq()
        );
        // The watermark is written before durable_seq is published, so it
        // covers everything the child reported; open brings it up to date.
        match rec.watermark() {
            Watermark::Found(w) => assert!(
                w >= durable && w <= rec.last_seq(),
                "round {round}: watermark {w}, durable {durable}, last {}",
                rec.last_seq()
            ),
            other => panic!("round {round}: watermark {other:?}"),
        }
        assert_eq!(
            read_watermark(d.path()).unwrap(),
            Watermark::Found(rec.last_seq())
        );
        let mut next = 1;
        for r in rec.records() {
            let r = r.unwrap();
            assert_eq!(r.seq, next);
            assert_eq!(r.payload, payload(r.seq), "seq {}", r.seq);
            next += 1;
        }
        assert_eq!(next - 1, rec.last_seq());
        eprintln!(
            "round {round}: durable {durable}, recovered {}, repairs {}",
            rec.last_seq(),
            rec.repairs().len()
        );
    }
}

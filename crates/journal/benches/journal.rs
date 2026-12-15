//! Caller-side append latency and group-commit throughput on the local disk.
//!
//! A helper thread deletes old segments while the benchmarks run so the
//! disk use stays bounded (the writer only holds the newest one open).

use std::path::Path;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use criterion::{Criterion, Throughput, criterion_group, criterion_main};
use mb_journal::{AppendError, Journal, JournalHandle, JournalOptions};

const RECORD: usize = 200;
/// Appends timed back to back before letting the writer catch up: fits the
/// queue, so no append in the timed loop can see `Full`.
const BURST: u64 = 16_384;

fn opts() -> JournalOptions {
    JournalOptions {
        queue_bytes: 64 * 1024 * 1024,
        ..JournalOptions::default()
    }
}

fn prune(dir: &Path, stop: Arc<AtomicBool>) -> std::thread::JoinHandle<()> {
    let dir = dir.to_path_buf();
    std::thread::spawn(move || {
        while !stop.load(Ordering::Relaxed) {
            let mut segs: Vec<_> = std::fs::read_dir(&dir)
                .unwrap()
                .filter_map(|e| e.ok().map(|e| e.path()))
                .filter(|p| p.extension().is_some_and(|x| x == "mbj"))
                .collect();
            segs.sort();
            if segs.len() > 2 {
                for p in &segs[..segs.len() - 2] {
                    let _ = std::fs::remove_file(p);
                }
            }
            std::thread::sleep(Duration::from_millis(50));
        }
    })
}

fn append_spin(h: &JournalHandle, p: &[u8]) -> u64 {
    loop {
        match h.append(p) {
            Ok(s) => return s,
            Err(AppendError::Full) => std::hint::spin_loop(),
            Err(e) => panic!("{e}"),
        }
    }
}

fn bench(c: &mut Criterion) {
    let dir = tempfile::tempdir().unwrap();
    let stop = Arc::new(AtomicBool::new(false));
    let pruner = prune(dir.path(), stop.clone());
    let (h, _, join) = Journal::spawn(dir.path(), opts()).unwrap();
    let payload = [0x5au8; RECORD];

    let mut g = c.benchmark_group("journal");
    g.throughput(Throughput::Elements(1));
    g.bench_function("append_200b_caller", |b| {
        b.iter_custom(|iters| {
            let mut total = Duration::ZERO;
            let mut left = iters;
            while left > 0 {
                let n = left.min(BURST);
                // Untimed: let the writer empty the queue.
                while h.queued_bytes() > 0 {
                    std::thread::yield_now();
                }
                let t = Instant::now();
                for _ in 0..n {
                    let r = h.append(std::hint::black_box(&payload));
                    debug_assert!(r.is_ok());
                    std::hint::black_box(r).ok();
                }
                total += t.elapsed();
                left -= n;
            }
            total
        })
    });

    g.sample_size(10);
    g.measurement_time(Duration::from_secs(8));
    g.bench_function("sustained_200b_until_durable", |b| {
        b.iter_custom(|iters| {
            h.wait_durable(h.next_seq() - 1, Duration::from_secs(60))
                .unwrap();
            let t = Instant::now();
            let mut last = 0;
            for _ in 0..iters {
                last = append_spin(&h, &payload);
            }
            h.wait_durable(last, Duration::from_secs(60)).unwrap();
            t.elapsed()
        })
    });

    g.throughput(Throughput::Elements(1));
    g.bench_function("one_record_append_to_durable", |b| {
        b.iter(|| {
            let s = append_spin(&h, &payload);
            h.wait_durable(s, Duration::from_secs(10)).unwrap();
        })
    });
    g.finish();

    drop(h);
    join.join().unwrap().unwrap();
    stop.store(true, Ordering::Relaxed);
    pruner.join().unwrap();
}

criterion_group!(benches, bench);
criterion_main!(benches);

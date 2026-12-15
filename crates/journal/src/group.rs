//! The writer thread and group commit.
//!
//! The queue is an `rtrb` ring of bytes allocated once at spawn. Each record
//! goes in as `[len: u32 LE][seq: u64 LE][payload]`, possibly wrapping
//! around the end of the ring; the writer thread copies it straight from the
//! ring into its write buffer as a frame.

use std::cell::{Cell, RefCell};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Condvar, Mutex, OnceLock};
use std::thread::{self, JoinHandle, Thread};
use std::time::{Duration, Instant};

use rtrb::{Consumer, Producer, RingBuffer};

use crate::{JournalError, JournalWriter};

/// Bytes in front of each payload in the queue.
pub(crate) const QUEUE_HEADER: usize = 12;
/// Most bytes taken from the queue before they are released back to it.
const DRAIN_MAX: usize = 1024 * 1024;

#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum AppendError {
    /// The queue has no room: the writer is behind (or the disk is stalled).
    /// Nothing was queued and no seq was used; refuse the trade.
    #[error("journal queue is full")]
    Full,
    #[error("record of {len} bytes exceeds the limit of {max}")]
    TooLarge { len: usize, max: usize },
    /// The writer thread has stopped (after an error, see
    /// [`JournalHandle::writer_error`]); nothing more can become durable.
    #[error("journal writer has stopped")]
    Closed,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum WaitError {
    #[error("timed out; durable through seq {durable}")]
    Timeout { durable: u64 },
    #[error("journal writer stopped; durable through seq {durable}")]
    Closed { durable: u64 },
}

struct Shared {
    written: AtomicU64,
    durable: AtomicU64,
    stopped: AtomicBool,
    closing: AtomicBool,
    error: Mutex<Option<String>>,
    lock: Mutex<()>,
    cv: Condvar,
    writer: OnceLock<Thread>,
}

impl Shared {
    fn nudge(&self) {
        if let Some(t) = self.writer.get() {
            t.unpark();
        }
    }

    fn notify(&self) {
        let _g = self.lock.lock().unwrap_or_else(|e| e.into_inner());
        self.cv.notify_all();
    }

    fn wait_durable(&self, seq: u64, timeout: Duration) -> Result<u64, WaitError> {
        let d = self.durable.load(Ordering::Acquire);
        if d >= seq {
            return Ok(d);
        }
        // The writer may be asleep with the record still in the queue.
        self.nudge();
        let deadline = Instant::now() + timeout;
        let mut g = self.lock.lock().unwrap_or_else(|e| e.into_inner());
        loop {
            let d = self.durable.load(Ordering::Acquire);
            if d >= seq {
                return Ok(d);
            }
            if self.stopped.load(Ordering::Acquire) {
                return Err(WaitError::Closed { durable: d });
            }
            let now = Instant::now();
            if now >= deadline {
                return Err(WaitError::Timeout { durable: d });
            }
            g = self
                .cv
                .wait_timeout(g, deadline - now)
                .unwrap_or_else(|e| e.into_inner())
                .0;
        }
    }
}

/// The appending side, owned by one thread (it is `Send`, not `Sync`).
///
/// [`JournalHandle::append`] per call: one relaxed atomic load (writer
/// stopped?), a `RefCell` borrow flag, a bounds check against the ring's
/// cached free space (one acquire load when the cache is short), a
/// zero-fill and copy of `12 + len` bytes into the preallocated ring, and one
/// release store to publish them. No allocation, no lock, no syscall; it
/// never wakes the writer thread.
pub struct JournalHandle {
    producer: RefCell<Producer<u8>>,
    next_seq: Cell<u64>,
    max_record: usize,
    shared: Arc<Shared>,
}

/// Durability progress, for other threads (`Clone + Send + Sync`).
#[derive(Clone)]
pub struct DurableWatch {
    shared: Arc<Shared>,
}

impl DurableWatch {
    /// Highest seq known to be on disk.
    pub fn durable_seq(&self) -> u64 {
        self.shared.durable.load(Ordering::Acquire)
    }

    /// Highest seq handed to the OS (visible to tailers).
    pub fn written_seq(&self) -> u64 {
        self.shared.written.load(Ordering::Acquire)
    }

    /// Blocks until `seq` is durable, the writer stops, or `timeout`
    /// passes. Wakes an idle writer first. Returns the durable seq.
    pub fn wait_durable(&self, seq: u64, timeout: Duration) -> Result<u64, WaitError> {
        self.shared.wait_durable(seq, timeout)
    }

    pub fn is_stopped(&self) -> bool {
        self.shared.stopped.load(Ordering::Acquire)
    }
}

impl JournalHandle {
    /// Queues `payload` and returns its seq. Never blocks; see the type
    /// docs for the cost. On `Err` nothing was queued and the seq is not
    /// used, so seqs on disk stay gap-free.
    #[inline]
    pub fn append(&self, payload: &[u8]) -> Result<u64, AppendError> {
        if payload.len() > self.max_record {
            return Err(AppendError::TooLarge {
                len: payload.len(),
                max: self.max_record,
            });
        }
        if self.shared.stopped.load(Ordering::Relaxed) {
            return Err(AppendError::Closed);
        }
        let mut p = self.producer.borrow_mut();
        let seq = self.next_seq.get();
        let need = QUEUE_HEADER + payload.len();
        let mut chunk = p.write_chunk(need).map_err(|_| AppendError::Full)?;
        let (a, b) = chunk.as_mut_slices();
        let mut hdr = [0u8; QUEUE_HEADER];
        hdr[0..4].copy_from_slice(&(payload.len() as u32).to_le_bytes());
        hdr[4..12].copy_from_slice(&seq.to_le_bytes());
        put(a, b, 0, &hdr);
        put(a, b, QUEUE_HEADER, payload);
        chunk.commit_all();
        self.next_seq.set(seq + 1);
        Ok(seq)
    }

    /// Seq the next successful `append` will return.
    pub fn next_seq(&self) -> u64 {
        self.next_seq.get()
    }

    pub fn durable_seq(&self) -> u64 {
        self.shared.durable.load(Ordering::Acquire)
    }

    pub fn written_seq(&self) -> u64 {
        self.shared.written.load(Ordering::Acquire)
    }

    /// See [`DurableWatch::wait_durable`].
    pub fn wait_durable(&self, seq: u64, timeout: Duration) -> Result<u64, WaitError> {
        self.shared.wait_durable(seq, timeout)
    }

    /// A handle for other threads to follow durability.
    pub fn watch(&self) -> DurableWatch {
        DurableWatch {
            shared: self.shared.clone(),
        }
    }

    /// Bytes waiting in the queue.
    pub fn queued_bytes(&self) -> usize {
        let p = self.producer.borrow();
        p.buffer().capacity() - p.slots()
    }

    /// The error that stopped the writer thread, if any.
    pub fn writer_error(&self) -> Option<String> {
        self.shared
            .error
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .clone()
    }

    /// Asks the writer to write and sync everything queued, then stop.
    /// Join the thread to wait for it. Dropping the handle does the same.
    pub fn shutdown(self) {}
}

impl Drop for JournalHandle {
    fn drop(&mut self) {
        self.shared.closing.store(true, Ordering::Release);
        self.shared.nudge();
    }
}

/// Copies `src` into the two halves of a ring chunk at `at`.
#[inline]
fn put(a: &mut [u8], b: &mut [u8], at: usize, src: &[u8]) {
    if at >= a.len() {
        let o = at - a.len();
        b[o..o + src.len()].copy_from_slice(src);
    } else if at + src.len() <= a.len() {
        a[at..at + src.len()].copy_from_slice(src);
    } else {
        let k = a.len() - at;
        a[at..].copy_from_slice(&src[..k]);
        b[..src.len() - k].copy_from_slice(&src[k..]);
    }
}

/// The bytes at `at..at + len` of the two halves, as up to two slices.
fn get<'a>(a: &'a [u8], b: &'a [u8], at: usize, len: usize) -> (&'a [u8], &'a [u8]) {
    if at >= a.len() {
        let o = at - a.len();
        (&b[o..o + len], &[])
    } else if at + len <= a.len() {
        (&a[at..at + len], &[])
    } else {
        (&a[at..], &b[..len - (a.len() - at)])
    }
}

pub(crate) fn spawn(
    w: JournalWriter,
) -> Result<(JournalHandle, JoinHandle<Result<u64, JournalError>>), JournalError> {
    let (producer, consumer) = RingBuffer::<u8>::new(w.opts.queue_bytes);
    let last = w.last_seq();
    let shared = Arc::new(Shared {
        written: AtomicU64::new(w.written_seq()),
        durable: AtomicU64::new(w.durable_seq()),
        stopped: AtomicBool::new(false),
        closing: AtomicBool::new(false),
        error: Mutex::new(None),
        lock: Mutex::new(()),
        cv: Condvar::new(),
        writer: OnceLock::new(),
    });
    let max_record = w.opts.max_record;
    let s = shared.clone();
    let join = thread::Builder::new()
        .name("mb-journal".into())
        .spawn(move || {
            let r = run(w, consumer, &s);
            if let Err(e) = &r {
                *s.error.lock().unwrap_or_else(|p| p.into_inner()) = Some(e.to_string());
            }
            s.stopped.store(true, Ordering::Release);
            s.notify();
            r
        })?;
    let _ = shared.writer.set(join.thread().clone());
    Ok((
        JournalHandle {
            producer: RefCell::new(producer),
            next_seq: Cell::new(last + 1),
            max_record,
            shared,
        },
        join,
    ))
}

/// Moves queued records into the writer. Returns how many.
fn drain(cons: &mut Consumer<u8>, w: &mut JournalWriter) -> Result<usize, JournalError> {
    let mut n = 0;
    loop {
        let avail = cons
            .slots()
            .min(DRAIN_MAX.max(QUEUE_HEADER + w.opts.max_record));
        if avail == 0 {
            return Ok(n);
        }
        let chunk = cons.read_chunk(avail).expect("slots are available");
        let (a, b) = chunk.as_slices();
        let mut pos = 0;
        // Records are committed whole, but `avail` may be capped mid-record.
        while pos + QUEUE_HEADER <= avail {
            let (h1, h2) = get(a, b, pos, QUEUE_HEADER);
            let mut h = [0u8; QUEUE_HEADER];
            h[..h1.len()].copy_from_slice(h1);
            h[h1.len()..].copy_from_slice(h2);
            let len = u32::from_le_bytes(h[0..4].try_into().unwrap()) as usize;
            let seq = u64::from_le_bytes(h[4..12].try_into().unwrap());
            if pos + QUEUE_HEADER + len > avail {
                break;
            }
            let (p1, p2) = get(a, b, pos + QUEUE_HEADER, len);
            w.push(seq, p1, p2)?;
            pos += QUEUE_HEADER + len;
            n += 1;
        }
        chunk.commit(pos);
        if pos < avail || cons.slots() == 0 {
            return Ok(n);
        }
    }
}

fn run(mut w: JournalWriter, mut cons: Consumer<u8>, s: &Shared) -> Result<u64, JournalError> {
    let interval = w.opts.commit_interval;
    let commit_bytes = w.opts.commit_bytes;
    let idle = w.opts.idle_wait;
    let mut last_sync: Option<Instant> = None;
    loop {
        // Read the flag before draining: everything appended before it was
        // set is in the queue by then.
        let closing = s.closing.load(Ordering::Acquire);
        let n = drain(&mut cons, &mut w)?;
        if n > 0 {
            w.flush()?;
            s.written.store(w.written_seq(), Ordering::Release);
        }
        if closing && cons.is_empty() {
            let d = w.sync()?;
            s.durable.store(d, Ordering::Release);
            s.notify();
            return Ok(d);
        }
        let pending = w.durable_seq() < w.written_seq();
        if pending {
            let since = last_sync.map(|t| t.elapsed());
            let due = since.is_none_or(|e| e >= interval) || w.unsynced_bytes() >= commit_bytes;
            if due {
                last_sync = Some(Instant::now());
                let d = w.sync()?;
                s.durable.store(d, Ordering::Release);
                s.notify();
                continue;
            }
        }
        if n == 0 {
            let wait = match (pending, last_sync) {
                (true, Some(t)) => interval.saturating_sub(t.elapsed()),
                _ => idle,
            };
            if !wait.is_zero() {
                thread::park_timeout(wait);
            }
        }
    }
}

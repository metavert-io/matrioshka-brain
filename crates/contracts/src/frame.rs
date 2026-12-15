//! Length-prefixed, checksummed frames: the brain→engine link and the event
//! log both use this format.
//!
//! Layout: `[u32 LE payload length][u32 LE crc32 of payload][postcard payload]`.

use std::io::{self, Read, Write};

use mb_types::{InstrumentId, Pubkey, Ts};
use serde::{Deserialize, Serialize, de::DeserializeOwned};

use crate::event::Event;
use crate::exec::{FeedPlan, PolicyCmd, PolicyStatus, PoolParams};
use crate::policy::Policy;

/// Largest payload accepted. Anything larger is treated as corruption.
pub const MAX_FRAME: usize = 4 * 1024 * 1024;
const HEADER: usize = 8;

/// Messages from the brain to the engine.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub enum ToEngine {
    /// First frame on a connection.
    Hello {
        contract: u16,
        brain_started_at: Ts,
    },
    /// Registers (or re-registers) a tracked pool.
    Instrument(InstrumentDef),
    Event(Event),
    /// The brain dropped `count` events for this connection (queue full);
    /// the engine must treat every instrument as stale until fresh data.
    Dropped {
        count: u64,
        at: Ts,
    },
    Heartbeat {
        at: Ts,
    },
    /// Load (or replace, same name) a policy. `hash` is blake3 of the
    /// policy's canonical bytes; the engine checks it.
    Policy {
        hash: [u8; 32],
        policy: Box<Policy>,
    },
    PolicyCmd {
        name: String,
        cmd: PolicyCmd,
    },
    /// The kill switch: refuse every new entry; `flatten` also closes open
    /// paper positions.
    Kill {
        engaged: bool,
        flatten: bool,
        by: String,
    },
    /// The vaults the engine's own Solana feed watches. Replaces the last.
    Feed(FeedPlan),
    /// Fee rates and supply for pricing fills in a pool.
    PoolParams(PoolParams),
    /// The accounting currency (owner setting); sent on connect and on
    /// change.
    Currency(crate::exec::Currency),
}

/// Messages from the engine to the brain.
// `Forward` is by far the most frequent message; boxing it would cost an
// allocation per feed event on the decision thread.
#[allow(clippy::large_enum_variant)]
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub enum FromEngine {
    Hello {
        contract: u16,
        engine_started_at: Ts,
    },
    Stats(Box<EngineStats>),
    /// An event from the engine's own feed, for the brain to record. While
    /// an engine with a live feed is connected, the brain's own stream of
    /// the same accounts is off.
    Forward(Event),
    /// Every policy's state; sent on change and with each `Stats`.
    Policies(Vec<PolicyStatus>),
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct InstrumentDef {
    pub id: InstrumentId,
    pub pool: Pubkey,
    pub base_mint: Pubkey,
    pub quote_mint: Pubkey,
    pub base_decimals: u8,
    pub quote_decimals: u8,
    pub dex: String,
    pub symbol: String,
}

/// Periodic engine telemetry.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct EngineStats {
    pub at: Ts,
    pub uptime_s: u64,
    pub events: u64,
    pub events_by_kind: Vec<(String, u64)>,
    pub instruments: u32,
    pub live_instruments: u32,
    pub stale_instruments: u32,
    pub dropped_reported: u64,
    pub queue_high_water: u32,
    /// Microseconds from `available_at` to processing in the engine, all events.
    pub latency_us: Percentiles,
    /// The same for streamed events only (Solana and CoinGecko WebSockets):
    /// the hot path System 1 acts on. REST batches wait on parsing and
    /// bookkeeping before they are sent, so they are kept out of this one.
    pub latency_stream_us: Percentiles,
    /// Nanoseconds spent applying one event to engine state.
    pub apply_ns: Percentiles,
    /// Nanoseconds per decision (features, model, risk) on the decision
    /// thread, for events that reached an active policy.
    pub decide_ns: Percentiles,
    /// The engine feed's stages in µs: chain (slot first seen) → receipt,
    /// receipt → decided.
    pub chain_to_receipt_us: Percentiles,
    pub receipt_to_decision_us: Percentiles,
    pub feed: FeedStats,
    pub policies_active: u32,
    pub open_positions: u32,
    /// Of those, positions of live policies (real tokens in the wallet):
    /// deploys wait until there are none.
    #[serde(default)]
    pub live_open_positions: u32,
    pub kill_engaged: bool,
    pub journal_seq: u64,
    pub journal_durable_seq: u64,
    /// The feed's hand-off to the decision thread in µs: an update pushed
    /// on the ring → the decision thread starting on it. Includes waking a
    /// parked thread; `decide_ns` starts after it.
    pub wake_us: Percentiles,
    /// Warm-keeping (dry runs of the decision path while idle): whether it
    /// is on, runs in the window, and their total time in µs.
    pub warm_on: bool,
    pub warm_runs: u64,
    pub warm_us: u64,
    /// The live executor and its reconciliation (Phase 6; appended last,
    /// as the brain and the engine are released together).
    #[serde(default)]
    pub live: LiveExecStats,
}

/// The live executor's state, for the brain to show.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct LiveExecStats {
    /// "off" (no MB_LIVE), "ok", "mismatch" (a balance changed from
    /// outside: those tokens are blocked), "degraded" (the signer or the
    /// RPC is failing).
    pub state: String,
    pub detail: String,
    /// Transactions being built, signed, sent or confirmed now.
    pub in_flight: u32,
    /// Live intents whose result isn't known yet (reconciliation is on it).
    pub unresolved: u32,
    /// Since start: transactions sent, and their results.
    pub sent: u64,
    pub landed: u64,
    pub failed: u64,
    pub not_landed: u64,
    pub unknown: u64,
    /// Tokens whose wallet balance disagrees with the live positions.
    pub mismatches: Vec<LiveMismatch>,
    /// The last reconciliation, µs (0: none yet).
    pub reconciled_at: Ts,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct LiveMismatch {
    pub asset: Pubkey,
    pub expected: u64,
    pub found: u64,
}

/// The engine's own Solana feed.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct FeedStats {
    /// "off" (no key or no plan), "up", "down", "paused" (daily budget).
    pub state: String,
    pub detail: String,
    pub accounts: u32,
    pub events: u64,
    pub forwarded: u64,
    /// Forwards dropped because the brain link was full.
    pub forward_dropped: u64,
    /// Helius usage counted by the feed since the last stats, for the
    /// brain's usage table (calls, messages, bytes, connects).
    pub usage: (u64, u64, u64, u64),
    pub credits_today: f64,
    pub daily_credits: f64,
    pub paused_until: Option<Ts>,
    /// `processed` updates that arrived for an earlier slot than the
    /// account's last: the chain switched forks and rolled back what we'd
    /// seen (since the engine started).
    pub rollbacks: u64,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Percentiles {
    pub count: u64,
    pub p50: u64,
    pub p95: u64,
    pub p99: u64,
    pub p999: u64,
    pub max: u64,
}

#[derive(Debug, thiserror::Error)]
pub enum FrameError {
    #[error("io: {0}")]
    Io(#[from] io::Error),
    #[error("frame of {0} bytes exceeds the limit")]
    TooLarge(usize),
    #[error("checksum mismatch")]
    Checksum,
    #[error("decode: {0}")]
    Decode(#[from] postcard::Error),
}

/// Encodes `msg` as one frame, appending to `out`.
pub fn encode_into<T: Serialize>(msg: &T, out: &mut Vec<u8>) -> Result<(), FrameError> {
    let start = out.len();
    out.extend_from_slice(&[0u8; HEADER]);
    let out_after = postcard::to_extend(msg, std::mem::take(out))?;
    *out = out_after;
    let len = out.len() - start - HEADER;
    if len > MAX_FRAME {
        out.truncate(start);
        return Err(FrameError::TooLarge(len));
    }
    let crc = crc32fast::hash(&out[start + HEADER..]);
    out[start..start + 4].copy_from_slice(&(len as u32).to_le_bytes());
    out[start + 4..start + 8].copy_from_slice(&crc.to_le_bytes());
    Ok(())
}

pub fn encode<T: Serialize>(msg: &T) -> Result<Vec<u8>, FrameError> {
    let mut v = Vec::with_capacity(128);
    encode_into(msg, &mut v)?;
    Ok(v)
}

pub fn write_frame<T: Serialize, W: Write>(w: &mut W, msg: &T) -> Result<(), FrameError> {
    let buf = encode(msg)?;
    w.write_all(&buf)?;
    Ok(())
}

/// Reads one frame. `Ok(None)` at a clean end of stream (no partial header).
pub fn read_frame<T: DeserializeOwned, R: Read>(
    r: &mut R,
    scratch: &mut Vec<u8>,
) -> Result<Option<T>, FrameError> {
    let mut header = [0u8; HEADER];
    if !read_exact_or_eof(r, &mut header)? {
        return Ok(None);
    }
    let len = u32::from_le_bytes(header[0..4].try_into().unwrap()) as usize;
    let crc = u32::from_le_bytes(header[4..8].try_into().unwrap());
    if len > MAX_FRAME {
        return Err(FrameError::TooLarge(len));
    }
    scratch.resize(len, 0);
    r.read_exact(scratch)?;
    if crc32fast::hash(scratch) != crc {
        return Err(FrameError::Checksum);
    }
    Ok(Some(postcard::from_bytes(scratch)?))
}

/// Decodes one frame from the front of `buf`, returning the message and the
/// bytes consumed, or `None` if `buf` does not yet hold a whole frame.
pub fn decode_prefix<T: DeserializeOwned>(buf: &[u8]) -> Result<Option<(T, usize)>, FrameError> {
    if buf.len() < HEADER {
        return Ok(None);
    }
    let len = u32::from_le_bytes(buf[0..4].try_into().unwrap()) as usize;
    if len > MAX_FRAME {
        return Err(FrameError::TooLarge(len));
    }
    if buf.len() < HEADER + len {
        return Ok(None);
    }
    let crc = u32::from_le_bytes(buf[4..8].try_into().unwrap());
    let payload = &buf[HEADER..HEADER + len];
    if crc32fast::hash(payload) != crc {
        return Err(FrameError::Checksum);
    }
    Ok(Some((postcard::from_bytes(payload)?, HEADER + len)))
}

/// Fills `buf` completely, or returns `Ok(false)` if the stream ended before
/// the first byte. A stream ending mid-buffer is an error.
fn read_exact_or_eof<R: Read>(r: &mut R, buf: &mut [u8]) -> io::Result<bool> {
    let mut filled = 0;
    while filled < buf.len() {
        match r.read(&mut buf[filled..]) {
            Ok(0) if filled == 0 => return Ok(false),
            Ok(0) => {
                return Err(io::Error::new(
                    io::ErrorKind::UnexpectedEof,
                    "partial frame header",
                ));
            }
            Ok(n) => filled += n,
            Err(e) if e.kind() == io::ErrorKind::Interrupted => {}
            Err(e) => return Err(e),
        }
    }
    Ok(true)
}

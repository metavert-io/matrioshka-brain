//! Counts what this process uses of a metered Solana provider (Helius), at
//! the two places traffic leaves and arrives: every RPC request and every
//! byte received on the WebSocket stream. The counts are drained once a
//! minute and stored, so usage survives restarts.
//!
//! Helius bills (docs, Dec 2026): 1 credit per RPC call, 10 for
//! `getProgramAccounts` and its own `getTransfersByAddress` (flat) and
//! `getTransactionsForAddress` (10 at least; 10 per 100 full transactions
//! returned, so a full page of more than 100 is under-counted here); 2 credits per 0.1 MB of uncompressed WebSocket data
//! streamed; 1 credit per WebSocket connection opened. A request refused with
//! 429 ("max usage reached") is not counted. These are the brain's own counts;
//! the provider's dashboard is the bill.

use std::sync::atomic::{AtomicU64, Ordering};

/// Bytes in the "0.1 MB" unit WebSocket data is billed in. Decimal megabytes,
/// which, if Helius means binary ones, overstates usage by under 5%.
pub const WS_BILLING_UNIT_BYTES: f64 = 100_000.0;
pub const WS_CREDITS_PER_UNIT: f64 = 2.0;
pub const WS_CREDITS_PER_CONNECT: f64 = 1.0;

/// Credits one RPC call of `method` costs.
pub fn rpc_credits(method: &str) -> u64 {
    match method {
        "getProgramAccounts" | "getTransfersByAddress" | "getTransactionsForAddress" => 10,
        _ => 1,
    }
}

/// Credits for `bytes` of streamed WebSocket data plus `connects` connections.
pub fn ws_credits(bytes: u64, connects: u64) -> f64 {
    bytes as f64 / WS_BILLING_UNIT_BYTES * WS_CREDITS_PER_UNIT
        + connects as f64 * WS_CREDITS_PER_CONNECT
}

#[derive(Debug, Default)]
pub struct UsageMeter {
    rpc_calls: AtomicU64,
    rpc_credits: AtomicU64,
    ws_messages: AtomicU64,
    ws_bytes: AtomicU64,
    ws_connects: AtomicU64,
}

/// Usage counted since the last `take`.
#[derive(Debug, Default, Clone, Copy, PartialEq)]
pub struct UsageDelta {
    pub rpc_calls: u64,
    pub rpc_credits: u64,
    pub ws_messages: u64,
    pub ws_bytes: u64,
    pub ws_connects: u64,
}

impl UsageDelta {
    pub fn is_empty(&self) -> bool {
        *self == UsageDelta::default()
    }
    pub fn ws_credits(&self) -> f64 {
        ws_credits(self.ws_bytes, self.ws_connects)
    }
}

impl UsageMeter {
    pub fn rpc_call(&self, method: &str) {
        self.rpc_calls.fetch_add(1, Ordering::Relaxed);
        self.rpc_credits
            .fetch_add(rpc_credits(method), Ordering::Relaxed);
    }
    pub fn ws_received(&self, bytes: usize) {
        self.ws_messages.fetch_add(1, Ordering::Relaxed);
        self.ws_bytes.fetch_add(bytes as u64, Ordering::Relaxed);
    }
    pub fn ws_connected(&self) {
        self.ws_connects.fetch_add(1, Ordering::Relaxed);
    }
    /// Adds WebSocket usage counted elsewhere (the engine's own feed).
    pub fn add_ws(&self, messages: u64, bytes: u64, connects: u64) {
        self.ws_messages.fetch_add(messages, Ordering::Relaxed);
        self.ws_bytes.fetch_add(bytes, Ordering::Relaxed);
        self.ws_connects.fetch_add(connects, Ordering::Relaxed);
    }
    /// Returns the counts so far and starts again from zero.
    pub fn take(&self) -> UsageDelta {
        UsageDelta {
            rpc_calls: self.rpc_calls.swap(0, Ordering::Relaxed),
            rpc_credits: self.rpc_credits.swap(0, Ordering::Relaxed),
            ws_messages: self.ws_messages.swap(0, Ordering::Relaxed),
            ws_bytes: self.ws_bytes.swap(0, Ordering::Relaxed),
            ws_connects: self.ws_connects.swap(0, Ordering::Relaxed),
        }
    }
    /// Puts counts back, e.g. when storing them failed.
    pub fn give_back(&self, d: UsageDelta) {
        self.rpc_calls.fetch_add(d.rpc_calls, Ordering::Relaxed);
        self.rpc_credits.fetch_add(d.rpc_credits, Ordering::Relaxed);
        self.ws_messages.fetch_add(d.ws_messages, Ordering::Relaxed);
        self.ws_bytes.fetch_add(d.ws_bytes, Ordering::Relaxed);
        self.ws_connects.fetch_add(d.ws_connects, Ordering::Relaxed);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn credits_follow_the_published_rates() {
        assert_eq!(rpc_credits("getMultipleAccounts"), 1);
        assert_eq!(rpc_credits("getProgramAccounts"), 10);
        assert_eq!(rpc_credits("getTransfersByAddress"), 10);
        assert_eq!(rpc_credits("getTransactionsForAddress"), 10);
        // 1 MB streamed = 10 units of 0.1 MB = 20 credits, plus 1 per connection.
        assert!((ws_credits(1_000_000, 0) - 20.0).abs() < 1e-9);
        assert!((ws_credits(1_000_000, 2) - 22.0).abs() < 1e-9);
    }

    #[test]
    fn take_drains_and_give_back_restores() {
        let m = UsageMeter::default();
        m.rpc_call("getSlot");
        m.rpc_call("getProgramAccounts");
        m.ws_connected();
        m.ws_received(500);
        m.ws_received(1500);
        let d = m.take();
        assert_eq!(
            d,
            UsageDelta {
                rpc_calls: 2,
                rpc_credits: 11,
                ws_messages: 2,
                ws_bytes: 2000,
                ws_connects: 1
            }
        );
        assert!(m.take().is_empty());
        m.give_back(d);
        assert_eq!(m.take(), d);
    }
}

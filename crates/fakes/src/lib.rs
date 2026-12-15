//! Test doubles for the network. Fake Solana (JSON-RPC and the account
//! WebSocket), CoinGecko (REST and the stream), Jupiter and Claude
//! (Messages API, streaming) servers listen on
//! 127.0.0.1 at ephemeral ports (`mb-fakes` can bind CoinGecko and Jupiter
//! elsewhere for a container), so the code paths that talk to providers
//! can be tested without keys, credits or the internet.
//!
//! Each server runs on its own thread and runtime, so blocking tests (the
//! engine's feed) and async tests (the brain) use them alike. A server stops
//! when its handle is dropped.
//!
//! The data comes from recorded mainnet fixtures (`fixtures`): one PumpSwap
//! pool as CoinGecko lists it, its account, and a swap in it, which agree
//! with each other.
//!
//! `mb-smoke` (src/bin) runs the real engine and brain against these fakes
//! and a database; see scripts/smoke.sh.

pub mod anthropic;
pub mod coingecko;
pub mod fixtures;
pub mod jupiter;
pub mod solana;

use std::net::{IpAddr, Ipv4Addr, SocketAddr};

pub use anthropic::FakeAnthropic;
pub use coingecko::FakeCoinGecko;
pub use jupiter::FakeJupiter;
pub use solana::FakeSolana;

/// A running server. Dropping it stops the server and closes its
/// connections.
pub(crate) struct Server {
    pub addr: SocketAddr,
    stop: Option<tokio::sync::oneshot::Sender<()>>,
}

impl Server {
    /// The address to reach the server at from this machine: the bound
    /// one, or 127.0.0.1 when bound to every interface.
    pub fn local(&self) -> SocketAddr {
        let mut a = self.addr;
        if a.ip().is_unspecified() {
            a.set_ip(IpAddr::V4(Ipv4Addr::LOCALHOST));
        }
        a
    }
}

impl Drop for Server {
    fn drop(&mut self) {
        if let Some(s) = self.stop.take() {
            let _ = s.send(());
        }
    }
}

pub(crate) fn serve(router: axum::Router) -> Server {
    serve_on(router, IpAddr::V4(Ipv4Addr::LOCALHOST))
}

/// As [`serve`], on `ip` (an ephemeral port). Only `mb-fakes` binds
/// anywhere but 127.0.0.1, for a container to reach it.
pub(crate) fn serve_on(router: axum::Router, ip: IpAddr) -> Server {
    let (addr_tx, addr_rx) = std::sync::mpsc::channel();
    let (stop_tx, stop_rx) = tokio::sync::oneshot::channel::<()>();
    std::thread::Builder::new()
        .name("fake-server".into())
        .spawn(move || {
            let rt = tokio::runtime::Builder::new_multi_thread()
                .worker_threads(2)
                .enable_all()
                .build()
                .expect("fake server runtime");
            rt.block_on(async move {
                let l = tokio::net::TcpListener::bind(SocketAddr::new(ip, 0))
                    .await
                    .expect("fake server binds");
                addr_tx.send(l.local_addr().unwrap()).unwrap();
                tokio::select! {
                    _ = axum::serve(l, router) => {}
                    _ = stop_rx => {}
                }
            });
            // Dropping the runtime here ends every open connection.
        })
        .expect("fake server thread");
    Server {
        addr: addr_rx.recv().expect("fake server address"),
        stop: Some(stop_tx),
    }
}

/// Polls `f` until it returns `Some`, or panics after `secs` with `what`.
pub fn wait_until<T>(secs: u64, what: &str, mut f: impl FnMut() -> Option<T>) -> T {
    let t = std::time::Instant::now();
    loop {
        if let Some(v) = f() {
            return v;
        }
        assert!(
            t.elapsed() < std::time::Duration::from_secs(secs),
            "timed out after {secs} s waiting for {what}"
        );
        std::thread::sleep(std::time::Duration::from_millis(20));
    }
}

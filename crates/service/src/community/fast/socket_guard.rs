//! A live WebSocket's heartbeat (threat model TM-1, kept out of the
//! upstream files: review REV-F9): the stream pings its client every
//! [`PING_EVERY`], lets go of one it hasn't heard from in [`SILENT_MAX`],
//! and of one that takes longer than [`SEND_MAX`] to take a message.
//! `/api/v1/stream` uses it through one-line hooks in `http_v1.rs`.

use axum::extract::ws::{Message, WebSocket};
use tokio::time::{Duration, Instant, Interval};

pub const PING_EVERY: Duration = Duration::from_secs(30);
pub const SILENT_MAX: Duration = Duration::from_secs(75);
pub const SEND_MAX: Duration = Duration::from_secs(10);

/// When the stream pings next and when it last heard its client.
pub struct Heartbeat {
    ping: Interval,
    heard: Instant,
}

impl Heartbeat {
    pub async fn start() -> Heartbeat {
        Heartbeat::every(PING_EVERY).await
    }

    /// Tests: pings every `d`.
    pub async fn every(d: Duration) -> Heartbeat {
        let mut ping = tokio::time::interval(d);
        ping.tick().await;
        Heartbeat {
            ping,
            heard: Instant::now(),
        }
    }

    /// The client sent something.
    pub fn heard(&mut self) {
        self.heard = Instant::now();
    }

    /// Waits until the next ping is due.
    pub async fn due(&mut self) {
        self.ping.tick().await;
    }

    /// Pings the client: false when it has been silent too long or the
    /// ping couldn't be sent in time (end the stream).
    pub async fn ping(&self, sock: &mut WebSocket) -> bool {
        self.heard.elapsed() <= SILENT_MAX && send(sock, Message::Ping(Default::default())).await
    }
}

/// Sends `m` within [`SEND_MAX`]: false when it couldn't (end the stream).
pub async fn send(sock: &mut WebSocket, m: Message) -> bool {
    matches!(
        tokio::time::timeout(SEND_MAX, sock.send(m)).await,
        Ok(Ok(()))
    )
}

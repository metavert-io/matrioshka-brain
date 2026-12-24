//! Expensive public reads (threat model TM-11, TM-51, SEC-G5): the
//! aggregates anyone can ask for (the record, narratives, substance,
//! culture, creators' records) are
//! - reused for a while ([`Cache`]): one answer per key and time-to-live,
//!   built once at a time per key (single flight: requests that arrive
//!   while it is being built wait for it and take its answer);
//! - read on a small pool of their own ([`State::svc`]): at most
//!   [`POOL_SIZE`] connections, so they can never take the brain's own
//!   pool, and every statement on it stops after [`STATEMENT_TIMEOUT`].
//!
//! Each visitor's requests are also counted at the edge (`web::edge`).

use std::collections::HashMap;
use std::future::Future;
use std::hash::Hash;
use std::sync::{Arc, Mutex, OnceLock};
use std::time::{Duration, Instant};

use sqlx::PgPool;
use sqlx::postgres::PgPoolOptions;

use crate::Service;

/// Connections the public reads may hold at once.
pub const POOL_SIZE: u32 = 4;
/// Any statement on the public reads' pool stops after this.
pub const STATEMENT_TIMEOUT: Duration = Duration::from_secs(8);
/// The strategy lab's replays and follows (threat model TM-52): their own
/// pool of this many connections, statements stopped after
/// [`REPLAY_TIMEOUT`], and at most [`REPLAYS_AT_ONCE`] replays at a time.
pub const REPLAY_POOL_SIZE: u32 = 2;
pub const REPLAY_TIMEOUT: Duration = Duration::from_secs(30);
pub const REPLAYS_AT_ONCE: usize = 2;

/// Answers kept for a while, built once at a time per key.
pub struct Cache<K, V> {
    ttl: Duration,
    max: usize,
    entries: Mutex<HashMap<K, (Instant, V)>>,
    flights: Mutex<HashMap<K, Arc<tokio::sync::Mutex<()>>>>,
}

impl<K: Clone + Eq + Hash, V: Clone> Cache<K, V> {
    /// Answers kept `ttl`, at most `max` of them.
    pub fn new(ttl: Duration, max: usize) -> Self {
        Cache {
            ttl,
            max,
            entries: Mutex::default(),
            flights: Mutex::default(),
        }
    }

    /// `key`'s answer if it is fresh.
    pub fn fresh(&self, key: &K) -> Option<V> {
        let e = self.entries.lock().unwrap_or_else(|e| e.into_inner());
        e.get(key)
            .filter(|(at, _)| at.elapsed() < self.ttl)
            .map(|(_, v)| v.clone())
    }

    fn put(&self, key: K, v: V) {
        let mut e = self.entries.lock().unwrap_or_else(|e| e.into_inner());
        if e.len() >= self.max && !e.contains_key(&key) {
            e.retain(|_, (at, _)| at.elapsed() < self.ttl);
            if e.len() >= self.max {
                // The oldest goes.
                if let Some(k) = e
                    .iter()
                    .min_by_key(|(_, (at, _))| *at)
                    .map(|(k, _)| k.clone())
                {
                    e.remove(&k);
                }
            }
        }
        e.insert(key, (Instant::now(), v));
    }

    /// Forgets every answer (tests; after a change that alters them).
    pub fn clear(&self) {
        self.entries
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .clear();
    }

    /// `key`'s answer: the fresh one, else built by `build` (one build at a
    /// time per key; those waiting take its answer). An error isn't kept.
    pub async fn get_or<E, F, Fut>(&self, key: K, build: F) -> Result<V, E>
    where
        F: FnOnce() -> Fut,
        Fut: Future<Output = Result<V, E>>,
    {
        if let Some(v) = self.fresh(&key) {
            return Ok(v);
        }
        let turn = self
            .flights
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .entry(key.clone())
            .or_default()
            .clone();
        let out = {
            let _t = turn.lock().await;
            match self.fresh(&key) {
                Some(v) => Ok(v),
                None => {
                    let r = build().await;
                    if let Ok(v) = &r {
                        self.put(key.clone(), v.clone());
                    }
                    r
                }
            }
        };
        let mut f = self.flights.lock().unwrap_or_else(|e| e.into_inner());
        if f.get(&key)
            .is_some_and(|x| Arc::ptr_eq(x, &turn) && Arc::strong_count(x) <= 2)
        {
            f.remove(&key);
        }
        out
    }
}

/// Public answers (by route and query) are reused this long.
pub const ANSWERS_TTL: Duration = Duration::from_secs(30);
/// Public answers kept at most.
pub const ANSWERS_KEPT: usize = 4096;

/// The public reads' pool, made on first use from the brain's own
/// connection settings, and the answers kept.
pub struct State {
    pool: OnceLock<PgPool>,
    replay_pool: OnceLock<PgPool>,
    /// Public aggregates by route and (clamped) query: narratives,
    /// substance, culture, the record, creators' and wallets' records.
    pub answers: Cache<String, serde_json::Value>,
    /// The strategy lab's replays running now, site-wide.
    pub replays: tokio::sync::Semaphore,
}

impl Default for State {
    fn default() -> Self {
        State {
            pool: OnceLock::new(),
            replay_pool: OnceLock::new(),
            answers: Cache::new(ANSWERS_TTL, ANSWERS_KEPT),
            replays: tokio::sync::Semaphore::new(REPLAYS_AT_ONCE),
        }
    }
}

/// A pool of `size` connections from `svc`'s settings whose statements
/// stop after `timeout`, made without connecting.
fn pool_like(svc: &Service, size: u32, timeout: Duration) -> PgPool {
    let opts = (*svc.store.pg.connect_options()).clone();
    PgPoolOptions::new()
        .max_connections(size)
        .acquire_timeout(Duration::from_secs(10))
        .after_connect(move |conn, _| {
            Box::pin(async move {
                sqlx::query(sqlx::AssertSqlSafe(format!(
                    "SET statement_timeout = {}",
                    timeout.as_millis()
                )))
                .execute(conn)
                .await?;
                Ok(())
            })
        })
        .connect_lazy_with(opts)
}

impl State {
    /// `svc` reading on the public reads' pool.
    pub fn svc(&self, svc: &Service) -> Service {
        let pool = self
            .pool
            .get_or_init(|| pool_like(svc, POOL_SIZE, STATEMENT_TIMEOUT));
        let mut s = svc.clone();
        s.store.pg = pool.clone();
        s
    }

    /// `svc` reading on the strategy lab's pool.
    pub fn replay_svc(&self, svc: &Service) -> Service {
        let pool = self
            .replay_pool
            .get_or_init(|| pool_like(svc, REPLAY_POOL_SIZE, REPLAY_TIMEOUT));
        let mut s = svc.clone();
        s.store.pg = pool.clone();
        s
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicUsize, Ordering};

    /// Requests at the same time share one build; an answer is reused
    /// until it is stale; an error isn't kept.
    #[tokio::test]
    async fn one_build_at_a_time_and_its_answer_shared() {
        let c = Arc::new(Cache::<String, usize>::new(Duration::from_millis(200), 10));
        let n = Arc::new(AtomicUsize::new(0));
        let mut all = vec![];
        for _ in 0..10 {
            let (c, n) = (c.clone(), n.clone());
            all.push(tokio::spawn(async move {
                c.get_or("k".to_string(), || async {
                    tokio::time::sleep(Duration::from_millis(50)).await;
                    Ok::<_, ()>(n.fetch_add(1, Ordering::SeqCst) + 1)
                })
                .await
            }));
        }
        for h in all {
            assert_eq!(h.await.unwrap(), Ok(1));
        }
        assert_eq!(n.load(Ordering::SeqCst), 1);
        assert!(c.flights.lock().unwrap().is_empty());
        let again = c
            .get_or("k".to_string(), || async { Ok::<_, ()>(99) })
            .await;
        assert_eq!(again, Ok(1), "reused while fresh");
        let e = c
            .get_or("e".to_string(), || async { Err::<usize, _>("no") })
            .await;
        assert_eq!(e, Err("no"));
        assert_eq!(c.fresh(&"e".to_string()), None);
        tokio::time::sleep(Duration::from_millis(250)).await;
        let later = c.get_or("k".to_string(), || async { Ok::<_, ()>(2) }).await;
        assert_eq!(later, Ok(2), "built again once stale");
    }

    #[tokio::test]
    async fn the_cache_holds_at_most_its_size() {
        let c = Cache::<u32, u32>::new(Duration::from_secs(60), 3);
        for k in 0..5 {
            c.get_or(k, || async move { Ok::<_, ()>(k) }).await.unwrap();
        }
        assert_eq!(c.entries.lock().unwrap().len(), 3);
        assert_eq!(c.fresh(&4), Some(4));
        assert_eq!(c.fresh(&0), None, "the oldest went");
    }
}

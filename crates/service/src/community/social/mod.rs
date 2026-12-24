//! Sharing (migration 9011): what the
//! community edition puts in front of people outside the site.
//!
//! - `share`: share cards. A holder's finished answer, on their say-so,
//!   becomes a frozen public snapshot (question, answer, charts, sources;
//!   never the wallet) under an id nobody can guess; `/s/<id>` serves the
//!   app with Open Graph and Twitter card tags so X and Telegram unfurl it,
//!   `/s/<id>.png` its 1200×630 card.
//! - `alerts`: a hot or just-graduated pool that loses most of its SOL within
//!   minutes, seen in the moves watch's own reads; shown on the Brain Cam and
//!   posted where a channel is configured.
//! - `brief`: the Brain Brief, one picture per UTC day made at 00:05 UTC for
//!   the day before from code templates; `/brief/<date>` and `.png`.
//! - `post`: the Telegram and X adapters, off until their keys exist, capped
//!   per channel; every post is recorded so the owner can take it down.
//! - `render`, `cards`: the pictures, SVG drawn in code rendered to PNG in
//!   Rust with a bundled font; `pages`: the tags put in the app's page.
//! - `http`: the routes.

pub mod alerts;
pub mod brief;
pub mod cards;
pub mod http;
pub mod pages;
pub mod post;
pub mod render;
pub mod share;

use std::collections::{HashMap, VecDeque};
use std::hash::BuildHasher as _;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, OnceLock, RwLock};
use std::time::{Duration, Instant};

use super::{Community, relay};
use crate::Service;

/// What sharing keeps in memory: the configured channels, the alerts'
/// watch, recently drawn pictures, and a bound on pictures drawn at once.
///
/// Pictures (threat model TM-12, SEC-S5): a picture is drawn once and kept
/// in memory ([`IMAGES_KEPT`]) and on disk (`<data>/community/cards/<build>/`,
/// [`IMAGES_ON_DISK`], named by what it shows, so a remade Brief or a new
/// build draws afresh). Requests for the same picture at the same time
/// wait for one drawing; at most [`DRAWING_AT_ONCE`] are drawn at once and
/// [`DRAWING_QUEUE`] wait for their turn (past that, "busy"); kept pictures
/// are looked for again once a drawing's turn comes. One visitor may start
/// at most [`DRAWS_PER_VISITOR`] fresh drawings in [`DRAW_WINDOW`].
pub struct State {
    channels: RwLock<Arc<post::Channels>>,
    pub(crate) watch: Mutex<alerts::Watch>,
    images: Mutex<VecDeque<(String, Arc<Vec<u8>>)>>,
    pub(crate) drawing: tokio::sync::Semaphore,
    /// Drawings under way, by picture: later requests wait for them.
    /// A refusal isn't shared: each waiter then tries for itself.
    flights: Mutex<HashMap<String, Flight>>,
    /// Drawings waiting for their turn.
    queued: AtomicUsize,
    /// Fresh drawings per visitor.
    draws: Mutex<relay::Visitors>,
    keys: std::collections::hash_map::RandomState,
    /// Where drawn pictures are kept on disk (`None`: memory only).
    disk: OnceLock<PathBuf>,
}

/// A drawing under way: requests for the same picture wait on it.
type Flight = Arc<tokio::sync::OnceCell<Arc<Vec<u8>>>>;

/// Pictures kept drawn in memory (share cards and briefs together).
pub const IMAGES_KEPT: usize = 48;
/// Pictures kept drawn on disk for this build.
pub const IMAGES_ON_DISK: usize = 2_000;
/// Pictures drawn at the same time.
pub const DRAWING_AT_ONCE: usize = 2;
/// Pictures waiting for a turn to be drawn, at most.
pub const DRAWING_QUEUE: usize = 16;
/// Fresh drawings one visitor may start in [`DRAW_WINDOW`].
pub const DRAWS_PER_VISITOR: usize = 30;
pub const DRAW_WINDOW: Duration = Duration::from_secs(600);

/// Why a picture wasn't given.
#[derive(Clone, Debug, PartialEq)]
pub enum Refused {
    /// Too many pictures are waiting to be drawn.
    Busy,
    /// This visitor started many drawings lately: wait this long.
    Visitor(Duration),
    Failed(String),
}

impl Default for State {
    fn default() -> State {
        State {
            channels: RwLock::new(Arc::new(post::Channels::default())),
            watch: Mutex::default(),
            images: Mutex::default(),
            drawing: tokio::sync::Semaphore::new(DRAWING_AT_ONCE),
            flights: Mutex::default(),
            queued: AtomicUsize::new(0),
            draws: Mutex::default(),
            keys: std::collections::hash_map::RandomState::new(),
            disk: OnceLock::new(),
        }
    }
}

/// A picture's file name on disk: its key (`share:<id>`,
/// `brief:<day>:<size>`) in safe characters, then `version`.
fn file_stem(key: &str) -> String {
    key.chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || c == '-' {
                c
            } else {
                '_'
            }
        })
        .collect()
}

/// What a card shows, hashed: part of its file's name.
pub fn version_of(card: &impl std::fmt::Debug) -> String {
    use sha2::{Digest, Sha256};
    let d = Sha256::digest(format!("{card:?}").as_bytes());
    d[..8].iter().map(|b| format!("{b:02x}")).collect()
}

/// Lets a waiting drawing's place in the queue go, however it ends.
struct Queued<'a>(&'a AtomicUsize);

impl Drop for Queued<'_> {
    fn drop(&mut self) {
        self.0.fetch_sub(1, Ordering::SeqCst);
    }
}

impl State {
    /// The channels posts go to (none unless their keys are set).
    pub fn channels(&self) -> Arc<post::Channels> {
        self.channels
            .read()
            .unwrap_or_else(|e| e.into_inner())
            .clone()
    }

    /// Sets the channels (`start`, from the environment; tests, fakes).
    pub fn set_channels(&self, ch: post::Channels) {
        *self.channels.write().unwrap_or_else(|e| e.into_inner()) = Arc::new(ch);
    }

    pub(crate) fn image(&self, key: &str) -> Option<Arc<Vec<u8>>> {
        let q = self.images.lock().unwrap_or_else(|e| e.into_inner());
        q.iter().find(|(k, _)| k == key).map(|(_, v)| v.clone())
    }

    pub(crate) fn keep_image(&self, key: &str, png: Arc<Vec<u8>>) {
        let mut q = self.images.lock().unwrap_or_else(|e| e.into_inner());
        q.retain(|(k, _)| k != key);
        q.push_front((key.to_string(), png));
        q.truncate(IMAGES_KEPT);
    }

    /// Forgets a picture (a share deleted, a brief remade), on disk too.
    pub(crate) fn forget_image(&self, prefix: &str) {
        let mut q = self.images.lock().unwrap_or_else(|e| e.into_inner());
        q.retain(|(k, _)| !k.starts_with(prefix));
        drop(q);
        if let Some(dir) = self.disk.get() {
            let stem = format!("{}_", file_stem(prefix));
            for e in std::fs::read_dir(dir).into_iter().flatten().flatten() {
                if e.file_name().to_string_lossy().starts_with(&stem) {
                    let _ = std::fs::remove_file(e.path());
                }
            }
        }
    }

    /// Keeps drawn pictures under `data_dir` (`community/cards/<build>`),
    /// and removes those an earlier build kept.
    pub fn keep_on_disk(&self, data_dir: &Path) {
        let root = data_dir.join("community").join("cards");
        let build = file_stem(
            crate::community::dev::version()["short"]
                .as_str()
                .unwrap_or("build"),
        );
        for e in std::fs::read_dir(&root).into_iter().flatten().flatten() {
            if e.file_name().to_string_lossy() != build.as_str() {
                let _ = std::fs::remove_dir_all(e.path());
            }
        }
        let dir = root.join(build);
        if std::fs::create_dir_all(&dir).is_ok() {
            let _ = self.disk.set(dir);
        }
    }

    fn disk_path(&self, key: &str, version: &str) -> Option<PathBuf> {
        let v = file_stem(version);
        Some(self.disk.get()?.join(format!("{}_{v}.png", file_stem(key))))
    }

    async fn read_kept(&self, key: &str, version: &str) -> Option<Arc<Vec<u8>>> {
        let p = self.disk_path(key, version)?;
        let png = tokio::fs::read(p).await.ok().filter(|b| !b.is_empty())?;
        let png = Arc::new(png);
        self.keep_image(key, png.clone());
        Some(png)
    }

    async fn write_kept(&self, key: &str, version: &str, png: Arc<Vec<u8>>) {
        let (Some(p), Some(dir)) = (self.disk_path(key, version), self.disk.get().cloned()) else {
            return;
        };
        let stem = format!("{}_", file_stem(key));
        let _ = tokio::task::spawn_blocking(move || {
            // An older version of the same picture goes.
            let mut kept = vec![];
            for e in std::fs::read_dir(&dir).into_iter().flatten().flatten() {
                let name = e.file_name().to_string_lossy().to_string();
                if name.starts_with(&stem) && e.path() != p {
                    let _ = std::fs::remove_file(e.path());
                } else if let Ok(m) = e.metadata().and_then(|m| m.modified()) {
                    kept.push((m, e.path()));
                }
            }
            if kept.len() >= IMAGES_ON_DISK {
                kept.sort();
                for (_, old) in kept.iter().take(kept.len() + 1 - IMAGES_ON_DISK) {
                    let _ = std::fs::remove_file(old);
                }
            }
            let tmp = p.with_extension("tmp");
            if std::fs::write(&tmp, png.as_slice()).is_ok() {
                let _ = std::fs::rename(&tmp, &p);
            }
        })
        .await;
    }

    /// The picture `key` (what it shows hashed as `version`): kept, else
    /// drawn with `draw` (see [`State`] for the bounds), and kept.
    pub(crate) async fn picture(
        &self,
        key: &str,
        version: &str,
        draw: impl FnOnce() -> anyhow::Result<Vec<u8>> + Send + 'static,
    ) -> Result<Arc<Vec<u8>>, Refused> {
        if let Some(p) = self.image(key) {
            return Ok(p);
        }
        let flight = self
            .flights
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .entry(key.to_string())
            .or_default()
            .clone();
        let out = flight
            .get_or_try_init(|| self.draw_once(key, version, draw))
            .await
            .cloned();
        let mut f = self.flights.lock().unwrap_or_else(|e| e.into_inner());
        if f.get(key).is_some_and(|x| Arc::ptr_eq(x, &flight)) {
            f.remove(key);
        }
        out
    }

    async fn draw_once(
        &self,
        key: &str,
        version: &str,
        draw: impl FnOnce() -> anyhow::Result<Vec<u8>> + Send + 'static,
    ) -> Result<Arc<Vec<u8>>, Refused> {
        if let Some(p) = self.read_kept(key, version).await {
            return Ok(p);
        }
        if let Some(client) = relay::visit(|v| v.client.clone()) {
            let k = self.keys.hash_one(client);
            self.draws
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .allow(k, Instant::now(), DRAW_WINDOW, DRAWS_PER_VISITOR)
                .map_err(Refused::Visitor)?;
        }
        if self.queued.fetch_add(1, Ordering::SeqCst) >= DRAWING_QUEUE {
            self.queued.fetch_sub(1, Ordering::SeqCst);
            return Err(Refused::Busy);
        }
        let waiting = Queued(&self.queued);
        let Ok(_permit) = self.drawing.acquire().await else {
            return Err(Refused::Failed("the drawing queue closed".into()));
        };
        drop(waiting);
        // Drawn while this one waited its turn?
        if let Some(p) = self.image(key) {
            return Ok(p);
        }
        if let Some(p) = self.read_kept(key, version).await {
            return Ok(p);
        }
        let png = match tokio::task::spawn_blocking(draw).await {
            Ok(Ok(p)) => Arc::new(p),
            Ok(Err(e)) => return Err(Refused::Failed(format!("{e:#}"))),
            Err(e) => return Err(Refused::Failed(e.to_string())),
        };
        self.keep_image(key, png.clone());
        self.write_kept(key, version, png.clone()).await;
        Ok(png)
    }
}

/// The site's address for links in pages, posts and cards: https, or http
/// for a local one.
pub fn site_url(c: &Community) -> String {
    c.site.origin()
}

/// The site's host as cards show it.
pub fn site_host(c: &Community) -> String {
    c.site.main.clone()
}

/// Where the built web app is (its `index.html`), as `web::serve` was given
/// it; `None` without one (the pages are then a small page of their own).
static PAGE_DIR: RwLock<Option<PathBuf>> = RwLock::new(None);

/// `web::serve`'s hook: the web app's folder, for the pages' `index.html`.
pub fn set_page_dir(dir: &std::path::Path) {
    *PAGE_DIR.write().unwrap_or_else(|e| e.into_inner()) = Some(dir.to_path_buf());
}

/// The web app's `index.html` (at most 256 KB), if there is one.
pub fn index_html() -> Option<String> {
    let dir = PAGE_DIR.read().unwrap_or_else(|e| e.into_inner()).clone()?;
    let p = dir.join("index.html");
    let meta = std::fs::metadata(&p).ok()?;
    if meta.len() > 256 * 1024 {
        return None;
    }
    std::fs::read_to_string(p).ok()
}

/// The brain's hook (`spawn_jobs`): the channels from the environment and
/// the Brain Brief's daily job.
pub fn start(svc: &Service, c: &Arc<Community>) {
    let ch = post::Channels::from_env();
    for line in ch.describe() {
        tracing::info!(channel = %line.0, state = %line.1, "community posting");
    }
    c.social.set_channels(ch);
    brief::start(svc, c);
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A drawing that counts itself and takes `ms`.
    fn drawing(
        n: &Arc<AtomicUsize>,
        ms: u64,
    ) -> impl FnOnce() -> anyhow::Result<Vec<u8>> + Send + 'static {
        let n = n.clone();
        move || {
            n.fetch_add(1, Ordering::SeqCst);
            std::thread::sleep(Duration::from_millis(ms));
            Ok(b"png".to_vec())
        }
    }

    /// Requests for the same picture at once share one drawing (SEC-S5).
    #[tokio::test]
    async fn the_same_picture_asked_at_once_is_drawn_once() {
        let st = Arc::new(State::default());
        let n = Arc::new(AtomicUsize::new(0));
        let mut all = vec![];
        for _ in 0..8 {
            let (st, d) = (st.clone(), drawing(&n, 150));
            all.push(tokio::spawn(
                async move { st.picture("share:a", "v1", d).await },
            ));
        }
        for h in all {
            assert_eq!(h.await.unwrap().unwrap().as_slice(), b"png");
        }
        assert_eq!(n.load(Ordering::SeqCst), 1);
        assert!(
            st.flights.lock().unwrap().is_empty(),
            "nothing left waiting"
        );
    }

    /// Past [`DRAWING_QUEUE`] pictures waiting for a turn, a new one is
    /// refused at once; one kept while it waited isn't drawn again.
    #[tokio::test]
    async fn the_queue_is_bounded_and_the_kept_ones_are_looked_for_again() {
        let st = Arc::new(State::default());
        let n = Arc::new(AtomicUsize::new(0));
        let held = st
            .drawing
            .acquire_many(DRAWING_AT_ONCE as u32)
            .await
            .unwrap();
        let mut waiting = vec![];
        for i in 0..DRAWING_QUEUE {
            let (st, d) = (st.clone(), drawing(&n, 0));
            waiting.push(tokio::spawn(async move {
                st.picture(&format!("share:{i}"), "v1", d).await
            }));
        }
        while st.queued.load(Ordering::SeqCst) < DRAWING_QUEUE {
            tokio::task::yield_now().await;
        }
        let more = st.picture("share:x", "v1", drawing(&n, 0)).await;
        assert_eq!(more, Err(Refused::Busy));
        // share:0 is kept by someone else while it waits: not drawn again.
        st.keep_image("share:0", Arc::new(b"kept".to_vec()));
        drop(held);
        let got: Vec<_> = futures_util::future::join_all(waiting).await;
        assert_eq!(
            got[0].as_ref().unwrap().as_ref().unwrap().as_slice(),
            b"kept"
        );
        assert_eq!(n.load(Ordering::SeqCst), DRAWING_QUEUE - 1);
        assert_eq!(st.queued.load(Ordering::SeqCst), 0);
    }

    /// Drawn pictures are kept on disk for the build, by what they show;
    /// a forgotten one is removed there too (TM-12).
    #[tokio::test]
    async fn pictures_are_kept_on_disk_and_forgotten_there_too() {
        let dir = tempfile::tempdir().unwrap();
        let n = Arc::new(AtomicUsize::new(0));
        let st = State::default();
        st.keep_on_disk(dir.path());
        st.picture("brief:2026-12-19:wide", "v1", drawing(&n, 0))
            .await
            .unwrap();
        // A new process (nothing in memory) reads it back without drawing.
        let st = State::default();
        st.keep_on_disk(dir.path());
        let p = st
            .picture("brief:2026-12-19:wide", "v1", drawing(&n, 0))
            .await
            .unwrap();
        assert_eq!((p.as_slice(), n.load(Ordering::SeqCst)), (&b"png"[..], 1));
        // What it shows changed (a remade Brief): drawn again, the old file gone.
        let st = State::default();
        st.keep_on_disk(dir.path());
        st.picture("brief:2026-12-19:wide", "v2", drawing(&n, 0))
            .await
            .unwrap();
        assert_eq!(n.load(Ordering::SeqCst), 2);
        let files = || std::fs::read_dir(st.disk.get().unwrap()).unwrap().count();
        assert_eq!(files(), 1);
        st.forget_image("brief:2026-12-19");
        assert_eq!(files(), 0);
    }

    /// One visitor may start only so many fresh drawings; kept pictures
    /// are free.
    #[tokio::test]
    async fn a_visitor_starts_only_so_many_drawings() {
        let st = State::default();
        let n = Arc::new(AtomicUsize::new(0));
        relay::with_client("198.51.100.1".into(), async {
            for i in 0..DRAWS_PER_VISITOR {
                st.picture(&format!("share:{i}"), "v1", drawing(&n, 0))
                    .await
                    .unwrap();
            }
            let r = st.picture("share:new", "v1", drawing(&n, 0)).await;
            assert!(matches!(r, Err(Refused::Visitor(_))), "{r:?}");
            assert!(st.picture("share:0", "v1", drawing(&n, 0)).await.is_ok());
        })
        .await;
        relay::with_client("198.51.100.2".into(), async {
            assert!(st.picture("share:new", "v1", drawing(&n, 0)).await.is_ok());
        })
        .await;
    }
}

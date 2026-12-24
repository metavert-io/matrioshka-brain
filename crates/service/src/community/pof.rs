//! Proof of Foresight, Phase 0: every leaf of a batch, public, so anyone
//! can see what a root on Solana commits to, recompute it, and (later) tell
//! whether the brain left anything out.
//!
//! `GET /api/anchors/{batch}/leaves?offset=&limit=` (`mb-anchor-leaves/1`):
//! - `batch`: the batch as stored (id, root, count, memo, network, state,
//!   anchor key) and, once it landed, `landing` {signature, slot,
//!   block_time (Unix seconds)} as in an `mb-proof/1` proof, with its
//!   Explorer link;
//! - `leaves`: positions `offset .. offset + limit` (default [`PAGE`], at
//!   most [`MAX_PAGE`]), each `{index, kind, ref, content, leaf, path}`:
//!   the exact bytes hashed (base64), the leaf's hash and its inclusion
//!   path to the root (as in a proof), so each leaf checks on its own and
//!   all of them recompute the root. Every leaf's bytes are served, as
//!   committed. The brain's checks of graduates carry no coin creator's
//!   address (decision A: a verdict's creator record is an allow-list of
//!   its counts and words, `mb_store::community_receipts`; migration 9036
//!   refuses a database holding a verdict leaf of an older shape), and
//!   neither do the sealed ownership maps (`ownership::hooks::sealed`); the
//!   chain itself links each coin to its creator. Memos and proposals are
//!   anchored exactly as their authors wrote them: nothing checks their
//!   text.
//! - `total` (the batch's count) and `next_offset` (`null` on the last page).
//!
//! The work a request does is bounded by its page: each batch's tree is
//! stored once (`mb_store::community_pof`: when the anchoring job writes
//! the batch, or, for an older one, the first time its leaves are asked
//! for, one such build at a time site-wide), and a page reads only its
//! leaves and the slices of the tree their paths need. Each visitor may ask
//! for [`PER_VISITOR`] pages a minute (beside the edge's own count of API
//! requests, `web::edge`); a page in range is kept [`PAGE_TTL`] (at most
//! [`PAGES_KEPT`]) in this router's own state, so per database, and never
//! one past the end. Reads run on the public reads' pool (`reads`); the
//! batch's state is read fresh each time. A landed batch's page may be kept
//! by browsers for an hour; a batch on its way, not at all. The name filter
//! passes these answers unchanged (`names::LAYER_SKIP`: what was committed
//! is shown as committed). `scripts/verify_anchor.py --batch <id>`
//! downloads every page and checks the root against the memo on Solana.

use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use axum::extract::{Path, Query, State};
use axum::http::{HeaderMap, HeaderValue, StatusCode, header};
use axum::response::{IntoResponse, Response};
use axum::routing::get;
use axum::{Json, Router};
use base64::Engine as _;
use mb_store::anchors as sa;
use mb_store::community_pof as store;
use serde::Deserialize;
use serde_json::{Value, json};

use super::Community;
use super::reads::Cache;
use super::relay;
use crate::Service;

pub const FORMAT: &str = "mb-anchor-leaves/1";
/// Leaves in a page unless asked otherwise.
pub const PAGE: usize = 500;
/// Leaves in a page at most.
pub const MAX_PAGE: usize = 1000;
/// A page's leaves are kept this long.
pub const PAGE_TTL: Duration = Duration::from_secs(600);
/// Pages kept at most (a page of 1,000 leaves can be a few megabytes, so
/// a handful; a page is cheap to build again).
pub const PAGES_KEPT: usize = 8;
/// Pages one visitor may ask for in [`PER_VISITOR_WINDOW`]: a whole batch
/// (20,000 leaves at most, 20 pages of 1,000) in one go, never a loop.
pub const PER_VISITOR: usize = 30;
pub const PER_VISITOR_WINDOW: Duration = Duration::from_secs(60);
/// A landed batch's page may be kept by a browser this long.
pub const LANDED_CACHE: &str = "public, max-age=3600";

/// The route's own state: its pages kept, each visitor's count, and one
/// tree build at a time. One per router, so per database.
pub struct PofState {
    pages: Cache<(i64, usize, usize), Value>,
    visitors: Mutex<relay::Visitors>,
    keys: std::collections::hash_map::RandomState,
    build: tokio::sync::Mutex<()>,
}

impl Default for PofState {
    fn default() -> Self {
        PofState {
            pages: Cache::new(PAGE_TTL, PAGES_KEPT),
            visitors: Mutex::default(),
            keys: std::collections::hash_map::RandomState::new(),
            build: tokio::sync::Mutex::new(()),
        }
    }
}

impl PofState {
    /// Counts a page for the visitor at `ip`; `Err(wait)` past
    /// [`PER_VISITOR`].
    pub fn admit(&self, ip: &str, now: Instant) -> Result<(), Duration> {
        use std::hash::BuildHasher as _;
        self.visitors
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .allow(self.keys.hash_one(ip), now, PER_VISITOR_WINDOW, PER_VISITOR)
    }

    /// Whether the page `(batch, offset, limit)` is kept now.
    pub fn kept(&self, batch: i64, offset: usize, limit: usize) -> bool {
        self.pages.fresh(&(batch, offset, limit)).is_some()
    }
}

#[derive(Clone)]
struct Ctx {
    svc: Service,
    c: Option<Arc<Community>>,
    st: Arc<PofState>,
}

pub fn router(svc: Service, c: Option<Arc<Community>>) -> Router {
    Router::new()
        .route("/api/anchors/{batch}/leaves", get(leaves))
        .with_state(Ctx {
            svc,
            c,
            st: Arc::default(),
        })
}

#[derive(Deserialize)]
struct Q {
    offset: Option<String>,
    limit: Option<String>,
}

fn answer(status: StatusCode, v: Value, cache: &'static str) -> Response {
    let mut r = (status, Json(v)).into_response();
    r.headers_mut()
        .insert(header::CACHE_CONTROL, HeaderValue::from_static(cache));
    r
}

fn refuse(status: StatusCode, code: &str, words: &str) -> Response {
    answer(status, json!({"error": words, "code": code}), "no-store")
}

async fn leaves(
    State(x): State<Ctx>,
    h: HeaderMap,
    Path(batch): Path<String>,
    Query(q): Query<Q>,
) -> Response {
    if let Err(wait) = x.st.admit(&relay::client_ip(&h), Instant::now()) {
        let secs = wait.as_secs().max(1);
        let mut r = answer(
            StatusCode::TOO_MANY_REQUESTS,
            json!({"error": format!("Too many pages of leaves from your address in a minute; try again in {secs} seconds."),
                   "code": "visitor_limit", "retry_after_s": secs}),
            "no-store",
        );
        if let Ok(v) = HeaderValue::try_from(secs.to_string()) {
            r.headers_mut().insert(header::RETRY_AFTER, v);
        }
        return r;
    }
    let Ok(id) = batch.parse::<i64>() else {
        return refuse(
            StatusCode::BAD_REQUEST,
            "bad_request",
            "A batch is named by its number.",
        );
    };
    let offset = match q.offset.as_deref().map(str::parse::<usize>) {
        None => 0,
        Some(Ok(n)) => n,
        Some(Err(_)) => {
            return refuse(
                StatusCode::BAD_REQUEST,
                "bad_request",
                "offset: a whole number from 0",
            );
        }
    };
    let limit = match q.limit.as_deref().map(str::parse::<usize>) {
        None => PAGE,
        Some(Ok(n)) if (1..=MAX_PAGE).contains(&n) => n,
        _ => {
            return refuse(
                StatusCode::BAD_REQUEST,
                "bad_request",
                &format!("limit: 1 to {MAX_PAGE}"),
            );
        }
    };
    let svc = match &x.c {
        Some(c) => c.reads.svc(&x.svc),
        None => x.svc.clone(),
    };
    match page(&svc, &x.st, id, offset, limit).await {
        Ok(Some((v, landed))) => answer(
            StatusCode::OK,
            v,
            if landed { LANDED_CACHE } else { "no-store" },
        ),
        Ok(None) => refuse(
            StatusCode::NOT_FOUND,
            "not_found",
            &format!("There is no batch {id}."),
        ),
        Err(e) => {
            tracing::warn!(error = %e, batch = id, "anchors: a batch's leaves couldn't be read");
            refuse(
                StatusCode::INTERNAL_SERVER_ERROR,
                "internal",
                "Something went wrong inside the brain.",
            )
        }
    }
}

/// One leaf as served: its exact bytes, its hash and its path.
fn leaf_json(r: &store::LeafRow, path: Vec<mb_anchor::Step>) -> Value {
    json!({
        "index": r.pos,
        "kind": r.kind,
        "ref": r.reference,
        "content": base64::engine::general_purpose::STANDARD.encode(&r.content),
        "leaf": mb_anchor::hex(&r.leaf),
        "path": path,
    })
}

/// Leaves `offset .. end` of batch `id` (of `total`) with their paths, from
/// the batch's stored tree (stored first if it isn't yet, one build at a
/// time).
async fn build_page(
    pg: &sqlx::PgPool,
    st: &PofState,
    id: i64,
    total: usize,
    offset: usize,
    end: usize,
) -> anyhow::Result<Value> {
    if !store::levels_stored(pg, id).await? {
        let _one = st.build.lock().await;
        store::store_levels(pg, id).await?;
    }
    let slices = store::read_slices(pg, id, &store::slices_for(total, offset, end)).await?;
    let lens = store::level_lens(total);
    let mut out = vec![];
    for r in store::leaf_page(pg, id, offset as i64, (end - offset) as i64).await? {
        let Some(path) = store::path_from(&lens, &slices, r.pos as usize) else {
            anyhow::bail!("batch {id}: leaf {}'s path isn't in its stored tree", r.pos);
        };
        out.push(leaf_json(&r, path));
    }
    Ok(Value::Array(out))
}

/// A page of batch `id`'s leaves (`mb-anchor-leaves/1`), and whether the
/// batch has landed with its block time known (the answer is then final);
/// `None` if there is no such batch. A page past the end has no leaves and
/// is never kept.
pub async fn page(
    svc: &Service,
    st: &PofState,
    id: i64,
    offset: usize,
    limit: usize,
) -> anyhow::Result<Option<(Value, bool)>> {
    let pg = &svc.store.pg;
    let Some(b) = sa::batch(pg, id).await? else {
        return Ok(None);
    };
    let total = b.count.max(0) as usize;
    let leaves = if offset < total {
        let end = offset.saturating_add(limit).min(total);
        st.pages
            .get_or((id, offset, limit), || {
                build_page(pg, st, id, total, offset, end)
            })
            .await?
    } else {
        Value::Array(vec![])
    };
    let landing = match (&b.signature, b.slot, b.state.as_str()) {
        (Some(sig), Some(slot), "landed") => Some(json!({
            "signature": sig,
            "slot": slot,
            "block_time": b.block_time.map(|t| t.timestamp()),
        })),
        _ => None,
    };
    let fin = landing.is_some() && b.block_time.is_some();
    let next = offset.saturating_add(limit);
    let v = json!({
        "format": FORMAT,
        "batch": {
            "id": b.id,
            "root": b.root,
            "count": b.count,
            "memo": b.memo,
            "network": b.network,
            "state": b.state,
            "anchor_key": b.anchor_key,
            "landing": landing,
            "explorer": match (&b.signature, b.state.as_str()) {
                (Some(s), "landed") => Some(crate::anchors::explorer(s, &b.network)),
                _ => None,
            },
        },
        "offset": offset,
        "limit": limit,
        "total": total,
        "next_offset": (next < total).then_some(next),
        "leaves": leaves,
        "how_to_check": "Each leaf: SHA-256(0x00 ‖ \"mb-anchor/1\" ‖ 0x00 ‖ kind ‖ 0x00 ‖ ref ‖ 0x00 ‖ content) is its leaf, and its path leads to the root. All of them, in order, rebuild the root (node = SHA-256(0x01 ‖ left ‖ right), an odd node moves up unchanged); the batch's Memo transaction on Solana, signed by the anchor key, must carry \"mb-anchor/1 <root> <batch> <count>\". scripts/verify_anchor.py --batch <id> does all of it.",
    });
    Ok(Some((v, fin)))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_visitor_gets_its_pages_a_minute() {
        let st = PofState::default();
        let now = Instant::now();
        for _ in 0..PER_VISITOR {
            assert!(st.admit("10.0.0.1", now).is_ok());
        }
        assert!(st.admit("10.0.0.1", now).is_err());
        assert!(st.admit("10.0.0.2", now).is_ok(), "another visitor");
        assert!(st.admit("10.0.0.1", now + PER_VISITOR_WINDOW).is_ok());
    }
}

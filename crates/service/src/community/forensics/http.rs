//! Wallet Forensics' routes. For now the section is for holders
//! ([`access`]): a wallet holding plus staking at least
//! `community.wallets.min_hold` MATRIOSHKA (the holder films' counting,
//! `siws::held_and_staked`), signed in on the site or behind a developer
//! key; partner keys, agent tokens and the owner's token always pass. Every
//! answer is read on the public reads' small pool, reused for
//! [`crate::community::reads::ANSWERS_TTL`] and built once at a time per
//! question (single flight); deep answers (every link, every transaction)
//! and bulk are for keys.
//!
//! The site (a holder's session or the owner's token; 401 signed out, 403
//! below the minimum):
//! - `GET /api/community/forensics/access` (open to anyone: whether this
//!   caller may open the section, the minimum, and the signed-in wallet's
//!   holding when it may not; the page's gate reads it before anything
//!   else),
//! - `GET /api/community/forensics` (the methods and the latest run),
//! - `GET /api/community/forensics/wallet/{address}`,
//! - `GET /api/community/forensics/wallet/{address}/together/{other}`,
//! - `GET /api/community/forensics/coin/{mint}`,
//! - `GET /api/community/forensics/life/{mint}` (a coin's whole life,
//!   `life::serve`; the community's own coin has only this),
//! - `GET /api/community/forensics/scan?channel=&tier=&family=&min_size=&sort=&limit=&offset=`
//!   (the coordination scanner, `scan::scan`),
//! - `GET /api/community/forensics/group/{id}` (one group, `scan::group`),
//! - `GET /api/community/forensics/reports?limit=` (the recent reports'
//!   bubble maps in small, `reports::list`, with what the caller may still
//!   ask for today),
//! - `POST /api/community/forensics/report` `{mint}` (ask for a coin's
//!   report: a signed-in holder, from this site's pages, or the owner) and
//!   `GET /api/community/forensics/report/{mint}` (where it stands;
//!   `request`),
//! - the validation report and the owner's validation routes (`vhttp`).
//!
//! `/api/v1` (routed in `dev::v1`; a key: 401 without one, 403 for a
//! developer key whose wallet is below the minimum):
//! - `GET /api/v1/wallets/methods`, `/api/v1/wallets/schema.json` (the
//!   schema is documentation and stays open),
//! - `GET /api/v1/wallets/{address}?deep=1`,
//! - `GET /api/v1/wallets/{address}/together/{other}`,
//! - `GET /api/v1/wallets/coins/{mint}`,
//! - `GET /api/v1/wallets/life/{mint}`,
//! - `GET /api/v1/wallets/scan?…` (the scanner) and `/api/v1/wallets/group/{id}`,
//! - `GET /api/v1/wallets/reports?limit=` (the recent reports),
//! - `GET /api/v1/wallets?addresses=a,b,…` (bulk, at most [`BULK_MAX`]).
//!
//! Every answer is `Cache-Control: private` and varies by `Authorization`
//! and `Cookie`: no shared cache may hand a holder's answer to anyone else.
//! The owner's token sees behavioural findings before they are public,
//! marked `internal`.

use std::collections::HashMap;
use std::sync::Arc;

use axum::extract::{Path, Query, State};
use axum::http::{HeaderMap, HeaderValue, StatusCode, header};
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post};
use axum::{Json, Router};
use serde::Deserialize;
use serde_json::{Value, json};

use super::reports;
use super::request::{self, Asker, Refused};
use super::scan::{self, ScanQ};
use super::serve::{self, Gate, Miss};
use crate::community::ownership::serve::Who;
use crate::community::{Community, dev, mind, relay, siws};
use crate::{Service, ServiceError};

/// Wallets one bulk request may name.
pub const BULK_MAX: usize = 20;

#[derive(Clone)]
struct Ctx {
    svc: Service,
    c: Option<Arc<Community>>,
}

pub fn router(svc: Service, c: Option<Arc<Community>>) -> Router {
    Router::new()
        .route("/api/community/forensics", get(site_methods))
        .route("/api/community/forensics/access", get(site_access))
        .route(
            "/api/community/forensics/wallet/{address}",
            get(site_wallet),
        )
        .route(
            "/api/community/forensics/wallet/{address}/together/{other}",
            get(site_pair),
        )
        .route("/api/community/forensics/coin/{mint}", get(site_coin))
        .route("/api/community/forensics/life/{mint}", get(site_life))
        .route("/api/community/forensics/scan", get(site_scan))
        .route("/api/community/forensics/group/{id}", get(site_group))
        .route("/api/community/forensics/reports", get(site_reports))
        .route("/api/community/forensics/report", post(site_ask))
        .route("/api/community/forensics/report/{mint}", get(site_report))
        .with_state(Ctx {
            svc: svc.clone(),
            c: c.clone(),
        })
        .merge(super::vhttp::router(svc, c))
}

/// Every answer: private to its caller (a holder's session, a key or the
/// owner), never kept by a shared cache.
const PRIVATE: &str = "private, max-age=60";

fn cache(mut r: Response, rule: &'static str) -> Response {
    r.headers_mut()
        .insert(header::CACHE_CONTROL, HeaderValue::from_static(rule));
    r.headers_mut().insert(
        header::VARY,
        HeaderValue::from_static("Authorization, Cookie"),
    );
    r
}

fn class(who: &Who) -> &'static str {
    match who {
        Who::Visitor(_) => "visitor",
        Who::Key(_) => "key",
        Who::Owner => "owner",
    }
}

fn error(status: u16, code: &str, words: &str) -> Response {
    let s = StatusCode::from_u16(status).unwrap_or(StatusCode::BAD_GATEWAY);
    cache(
        (s, Json(json!({"error": words, "code": code}))).into_response(),
        "no-store",
    )
}

fn miss(m: &Miss) -> Response {
    if let Miss::Failed(e) = m {
        tracing::warn!(error = %format!("{e:#}"), "forensics: an answer failed");
    }
    error(
        m.status(),
        m.code(),
        &crate::community::site::tok(&m.words()),
    )
}

fn off() -> Response {
    error(404, "off", "Wallet Forensics is off on this brain.")
}

// ---- who may read it, for now ----

/// Where a request came in: the site's pages (a holder signs in) or the
/// developers' doors (`/api/v1`, MCP: a key).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Door {
    Site,
    Api,
}

/// Why a request may not read Wallet Forensics.
#[derive(Clone, Debug, PartialEq)]
pub enum Denied {
    /// The site, without a signed-in wallet.
    SignedOut { need: f64 },
    /// `/api/v1` or MCP, without a developer key (or with a token that is
    /// no live key: `unknown`).
    NeedsKey { need: f64, unknown: bool },
    /// A live developer key that doesn't work now (its wallet stakes less
    /// than `community.dev.min_stake`, or is one of the site's own), so it
    /// identifies no one: `why` is the keys page's own words for it.
    KeyNotStaked { why: String, need: f64 },
    /// A wallet (the signed-in one, or a developer key's) below the
    /// minimum.
    Below { have: f64, need: f64, key: bool },
    /// The wallet's MATRIOSHKA (or the settings) couldn't be read.
    Unreadable(String),
}

impl Denied {
    pub fn status(&self) -> u16 {
        match self {
            Denied::SignedOut { .. } | Denied::NeedsKey { .. } => 401,
            Denied::KeyNotStaked { .. } | Denied::Below { .. } => 403,
            Denied::Unreadable(_) => 503,
        }
    }

    pub fn code(&self) -> &'static str {
        match self {
            Denied::SignedOut { .. } => "signed_out",
            Denied::NeedsKey { .. } => "needs_key",
            Denied::KeyNotStaked { .. } => "key_not_staked",
            Denied::Below { .. } => "not_holder",
            Denied::Unreadable(_) => "chain",
        }
    }

    /// In plain words, in the films' and Ask's style.
    pub fn words(&self) -> String {
        let n = |x: &f64| mind::thousands(*x);
        match self {
            Denied::SignedOut { need } => crate::community::site::tformat!(
                "Wallet Forensics is currently for MATRIOSHKA holders: sign in with a wallet holding or staking at least {} MATRIOSHKA.",
                n(need)
            ),
            Denied::NeedsKey {
                need,
                unknown: false,
            } => crate::community::site::tformat!(
                "Wallet Forensics is currently for MATRIOSHKA holders: through the API it needs a developer key (Developers → Developer keys; a key needs MATRIOSHKA staked) whose wallet holds or stakes at least {} MATRIOSHKA.",
                n(need)
            ),
            Denied::NeedsKey {
                need,
                unknown: true,
            } => crate::community::site::tformat!(
                "That developer key isn't one the brain knows (revoked, or mistyped). Wallet Forensics is currently for MATRIOSHKA holders: through the API it needs a live developer key whose wallet holds or stakes at least {} MATRIOSHKA.",
                n(need)
            ),
            Denied::KeyNotStaked { why, need } => crate::community::site::tformat!(
                "This developer key is recognised, but it isn't working now: {} Wallet Forensics is currently for wallets holding or staking at least {} MATRIOSHKA, through a working key.",
                why.trim_end(),
                n(need)
            ),
            Denied::Below { have, need, key } => crate::community::site::tformat!(
                "Wallet Forensics is currently for wallets holding or staking at least {} MATRIOSHKA; {} has {}.",
                n(need),
                if *key {
                    "this developer key's wallet"
                } else {
                    "this wallet"
                },
                n(have)
            ),
            Denied::Unreadable(w) => w.clone(),
        }
    }

    pub fn need(&self) -> Option<f64> {
        match self {
            Denied::SignedOut { need }
            | Denied::NeedsKey { need, .. }
            | Denied::KeyNotStaked { need, .. }
            | Denied::Below { need, .. } => Some(*need),
            Denied::Unreadable(_) => None,
        }
    }

    /// The same refusal for MCP's `wallets` tool.
    pub fn service_error(&self) -> ServiceError {
        match self.status() {
            401 => ServiceError::BadToken(self.words()),
            403 => ServiceError::Scope(self.words()),
            _ => ServiceError::Conflict(self.words()),
        }
    }
}

pub(super) fn denied(d: &Denied) -> Response {
    let s = StatusCode::from_u16(d.status()).unwrap_or(StatusCode::FORBIDDEN);
    cache(
        (
            s,
            Json(json!({"error": d.words(), "code": d.code(), "min_hold": d.need()})),
        )
            .into_response(),
        "no-store",
    )
}

/// The section's minimum (`community.wallets.min_hold`).
async fn min_hold(svc: &Service) -> Result<f64, Denied> {
    super::Cfg::load(&svc.store.pg)
        .await
        .map(|c| c.min_hold)
        .map_err(|e| {
            tracing::warn!(error = %format!("{e:#}"), "forensics: reading the settings failed");
            Denied::Unreadable(
                "Wallet Forensics couldn't read this just now; try again in a minute.".into(),
            )
        })
}

/// `wallet`'s MATRIOSHKA held plus staked against `need`.
async fn holds(
    svc: &Service,
    c: &Community,
    wallet: &str,
    need: f64,
    key: bool,
) -> Result<(), Denied> {
    let have = siws::held_and_staked(svc, c, wallet)
        .await
        .map_err(|e| match e {
            ServiceError::Conflict(m) => Denied::Unreadable(m),
            e => {
                tracing::warn!(error = ?e, "forensics: reading a wallet failed");
                Denied::Unreadable("The chain couldn't be read just now; try again shortly.".into())
            }
        })?;
    if crate::community::access::enough(Some(have), need, false).ok() {
        Ok(())
    } else {
        Err(Denied::Below { have, need, key })
    }
}

/// Who may read Wallet Forensics, for now: the owner's token; an agent
/// token or a partner key; through the API (and MCP) a developer key that
/// works (its wallet stakes `community.dev.min_stake`) and whose wallet
/// holds plus stakes at least `community.wallets.min_hold` MATRIOSHKA; on
/// the site a signed-in wallet (the session cookie) that does, whatever
/// developer key the request also carries (a key is the API's, review F4).
/// The caller as the answers treat them (a holder's session reads what a
/// key-less answer shows), or why not, naming a key's wallet when there is
/// one (review F3).
pub async fn access(
    svc: &Service,
    c: &Community,
    h: &HeaderMap,
    door: Door,
) -> Result<Who, Denied> {
    let who = crate::community::ownership::http::who_of(svc, h).await;
    match &who {
        Who::Owner => return Ok(who),
        Who::Key(k) if !k.starts_with("dev.") => return Ok(who),
        _ => {}
    }
    // An own copy: its owner sees everything, coordination not yet
    // validated too; anyone else reads what a visitor may.
    if !c.has_token() {
        return Ok(if crate::community::access::is_owner(svc, c, h) {
            Who::Owner
        } else {
            who
        });
    }
    let need = min_hold(svc).await?;
    if door == Door::Site {
        let Some(wallet) = siws::session(svc, c, h).await else {
            return Err(Denied::SignedOut { need });
        };
        holds(svc, c, &wallet, need, false).await?;
        return Ok(Who::Visitor(relay::client_ip(h)));
    }
    // The developers' door: a developer key, judged on its wallet.
    let Some(token) = dev::bearer(h).filter(|t| t.starts_with(dev::TOKEN_PREFIX)) else {
        return Err(Denied::NeedsKey {
            need,
            unknown: false,
        });
    };
    let Some((key, standing)) = svc.dev.key_standing(svc, token, &relay::client_ip(h)).await else {
        return Err(Denied::NeedsKey {
            need,
            unknown: true,
        });
    };
    if !standing.eligible {
        if standing.unread {
            return Err(Denied::Unreadable(
                "The brain can't read the stakes from Solana just now; try again in a minute."
                    .into(),
            ));
        }
        return Err(Denied::KeyNotStaked {
            why: standing.why.unwrap_or_else(|| {
                crate::community::site::tformat!(
                    "a key works while its wallet stakes at least {} MATRIOSHKA.",
                    mind::thousands(standing.min_stake)
                )
            }),
            need,
        });
    }
    holds(svc, c, &key.wallet, need, true).await?;
    Ok(match who {
        Who::Key(_) => who,
        _ => Who::Key(format!("dev.{}", key.id)),
    })
}

/// `GET /api/community/forensics/access`: whether this caller may open the
/// section now, for the page's gate (no forensics data).
async fn site_access(State(x): State<Ctx>, h: HeaderMap) -> Response {
    let Some(c) = x.c.clone() else { return off() };
    let wallet = siws::session(&x.svc, &c, &h).await;
    let got = access(&x.svc, &c, &h, Door::Site).await;
    let need = match &got {
        _ if !c.has_token() => None,
        Err(d) => d.need(),
        Ok(_) => min_hold(&x.svc).await.ok(),
    };
    let have = match &got {
        Err(Denied::Below { have, .. }) => Some(*have),
        _ => None,
    };
    cache(
        Json(json!({
            "format": super::FORMAT,
            "open": got.is_ok(),
            "signed_in": wallet.is_some(),
            "wallet": wallet,
            "min_hold": need,
            "have": have,
            "code": got.as_ref().err().map(|d| d.code()),
            "words": got.as_ref().err().map(|d| d.words()),
            "token": c.token_json(),
        }))
        .into_response(),
        "no-store",
    )
}

/// What one request asks (a scanner query that doesn't parse is refused
/// once the caller may read the section).
enum Q {
    Methods,
    Wallet(String),
    Pair(String, String),
    Coin(String),
    Life(String),
    Scan(Result<ScanQ, String>),
    Group(String),
    Reports(usize),
}

async fn answer(svc: &Service, c: &Community, q: Q, who: Who, deep: bool) -> Response {
    match answer_json(svc, c, q, who, deep).await {
        Ok(v) => cache(Json(v).into_response(), PRIVATE),
        Err(r) => r,
    }
}

/// A question's answer as JSON (shared by the callers of one class), or the
/// refusal to send.
async fn answer_json(
    svc: &Service,
    c: &Community,
    q: Q,
    who: Who,
    deep: bool,
) -> Result<Value, Response> {
    let key = match &q {
        Q::Methods => "forensics methods".to_string(),
        Q::Wallet(w) => format!("forensics wallet {w} {deep}"),
        Q::Pair(a, b) => format!("forensics pair {a} {b}"),
        Q::Coin(m) => format!("forensics coin {m}"),
        Q::Life(m) => format!("forensics life {m}"),
        Q::Scan(Ok(s)) => format!("forensics scan {}", s.key()),
        Q::Scan(Err(w)) => return Err(error(400, "bad_request", w)),
        Q::Group(id) => format!("forensics group {id}"),
        Q::Reports(n) => format!("forensics reports {n}"),
    };
    let key = format!("{key} {}", class(&who));
    let rsvc = c.reads.svc(svc);
    let now = c.now();
    c.reads
        .answers
        .get_or(key, || async {
            let pg = &rsvc.store.pg;
            let g = Gate::load(pg, &who, deep)
                .await
                .map_err(|e| miss(&Miss::Failed(e)))?;
            let r = match &q {
                Q::Methods => serve::methods(pg, &g).await,
                Q::Wallet(w) => serve::wallet(pg, w, &g, now).await,
                Q::Pair(a, b) => serve::pair(pg, a, b, &g).await,
                Q::Coin(m) => {
                    // By the address, and by the coin it resolves to (its
                    // mint or any of its pools), F6.
                    if serve::own_coin(c, &svc.store.pg, m).await {
                        return Err(error(
                            403,
                            "own_coin",
                            &crate::community::site::tok(super::life::serve::OWN_COIN),
                        ));
                    }
                    serve::coin(pg, m, &g, now, true).await
                }
                Q::Life(m) => super::life::serve::life(pg, c, m, &g).await,
                Q::Scan(Ok(s)) => scan::scan(pg, s, &g, now).await,
                Q::Scan(Err(w)) => Err(Miss::Bad(w.clone())),
                Q::Group(id) => scan::group(pg, id, &g, now).await,
                Q::Reports(n) => reports::list(pg, *n, &g, &c.cfg.mint)
                    .await
                    .map_err(Miss::Failed),
            };
            r.map_err(|m| miss(&m))
        })
        .await
}

/// Who asks for reports: the owner, the signed-in wallet, or a reader (a
/// key) who can't.
async fn asker(svc: &Service, c: &Community, h: &HeaderMap, who: &Who) -> Asker {
    match who {
        Who::Owner => Asker::Owner,
        Who::Key(_) => Asker::Reader,
        Who::Visitor(_) => match siws::session(svc, c, h).await {
            Some(w) => Asker::Wallet(w),
            None => Asker::Reader,
        },
    }
}

/// The recent reports: the answer everyone of the caller's class shares,
/// with the caller's own `requests` put in after it.
async fn reports_answer(
    svc: &Service,
    c: &Community,
    who: Who,
    asker: Asker,
    limit: Option<&str>,
) -> Response {
    let limit = match reports::limit_of(limit) {
        Ok(n) => n,
        Err(w) => return error(400, "bad_request", &w),
    };
    let mut v = match answer_json(svc, c, Q::Reports(limit), who, false).await {
        Ok(v) => v,
        Err(r) => return r,
    };
    let rsvc = c.reads.svc(svc);
    let pg = &rsvc.store.pg;
    let left = async {
        let cfg = crate::community::wallets::Cfg::load(pg).await?;
        request::left(pg, &asker, &cfg, c.now()).await
    }
    .await;
    v["requests"] = match left {
        Ok(l) => l,
        Err(e) => return miss(&Miss::Failed(e)),
    };
    cache(Json(v).into_response(), PRIVATE)
}

async fn site_reports(
    State(x): State<Ctx>,
    h: HeaderMap,
    Query(q): Query<HashMap<String, String>>,
) -> Response {
    let Some(c) = x.c.clone() else { return off() };
    match access(&x.svc, &c, &h, Door::Site).await {
        Ok(who) => {
            let a = asker(&x.svc, &c, &h, &who).await;
            reports_answer(&x.svc, &c, who, a, q.get("limit").map(String::as_str)).await
        }
        Err(d) => denied(&d),
    }
}

fn request_answer(r: Result<Value, Refused>) -> Response {
    match r {
        Ok(v) => cache(Json(v).into_response(), "no-store"),
        Err(e) => {
            if let Refused::Failed(e) = &e {
                tracing::warn!(error = %format!("{e:#}"), "forensics: a report request failed");
            }
            let (status, code, words) = e.say();
            error(status, code, &words)
        }
    }
}

/// `GET /api/community/forensics/report/{mint}`: where a coin's report
/// stands (never cached: the page asks again while it is made).
async fn site_report(State(x): State<Ctx>, h: HeaderMap, Path(mint): Path<String>) -> Response {
    let Some(c) = x.c.clone() else { return off() };
    let who = match access(&x.svc, &c, &h, Door::Site).await {
        Ok(who) => who,
        Err(d) => return denied(&d),
    };
    let a = asker(&x.svc, &c, &h, &who).await;
    let rsvc = c.reads.svc(&x.svc);
    request_answer(request::status(&rsvc.store.pg, &c, &mint, &a, c.now()).await)
}

#[derive(Deserialize)]
struct AskIn {
    mint: String,
}

/// `POST /api/community/forensics/report` `{mint}`. A session's request
/// must be JSON from this site, like every wallet-session POST; the owner's
/// carries the token, so only a foreign Origin is refused.
async fn site_ask(State(x): State<Ctx>, h: HeaderMap, body: axum::body::Bytes) -> Response {
    let Some(c) = x.c.clone() else { return off() };
    let owner = crate::community::ownership::http::who_of(&x.svc, &h).await == Who::Owner;
    let from_here = if owner {
        siws::check_owner_origin(&c, &h)
    } else {
        siws::check_post(&c, &h)
    };
    if let Err(e) = from_here {
        return match e {
            ServiceError::Scope(w) => error(403, "origin", &w),
            e => miss(&Miss::Failed(anyhow::anyhow!("{e:?}"))),
        };
    }
    let who = match access(&x.svc, &c, &h, Door::Site).await {
        Ok(who) => who,
        Err(d) => return denied(&d),
    };
    let Ok(b) = serde_json::from_slice::<AskIn>(&body) else {
        return error(400, "bad_request", "Send {mint}: the coin's address.");
    };
    let a = asker(&x.svc, &c, &h, &who).await;
    request_answer(request::ask(&x.svc, &c, &b.mint, &a, c.now()).await)
}

/// A site request's answer, once [`access`] lets it in.
async fn site(x: Ctx, h: HeaderMap, q: Q) -> Response {
    let Some(c) = x.c.clone() else { return off() };
    match access(&x.svc, &c, &h, Door::Site).await {
        Ok(who) => answer(&x.svc, &c, q, who, false).await,
        Err(d) => denied(&d),
    }
}

async fn site_methods(State(x): State<Ctx>, h: HeaderMap) -> Response {
    site(x, h, Q::Methods).await
}

async fn site_wallet(State(x): State<Ctx>, h: HeaderMap, Path(address): Path<String>) -> Response {
    site(x, h, Q::Wallet(address)).await
}

async fn site_pair(
    State(x): State<Ctx>,
    h: HeaderMap,
    Path((address, other)): Path<(String, String)>,
) -> Response {
    site(x, h, Q::Pair(address, other)).await
}

async fn site_life(State(x): State<Ctx>, h: HeaderMap, Path(mint): Path<String>) -> Response {
    site(x, h, Q::Life(mint)).await
}

async fn site_coin(State(x): State<Ctx>, h: HeaderMap, Path(mint): Path<String>) -> Response {
    site(x, h, Q::Coin(mint)).await
}

/// The scanner's query, checked.
fn scan_q(q: &HashMap<String, String>) -> Result<ScanQ, String> {
    ScanQ::parse(|k| q.get(k).cloned())
}

async fn site_scan(
    State(x): State<Ctx>,
    h: HeaderMap,
    Query(q): Query<HashMap<String, String>>,
) -> Response {
    site(x, h, Q::Scan(scan_q(&q))).await
}

async fn site_group(State(x): State<Ctx>, h: HeaderMap, Path(id): Path<String>) -> Response {
    site(x, h, Q::Group(id)).await
}

#[derive(Deserialize, Default)]
pub struct DeepQ {
    deep: Option<String>,
}

fn deep_of(q: &DeepQ) -> bool {
    matches!(q.deep.as_deref(), Some("1" | "true"))
}

/// The feature and the caller a `/api/v1/wallets` request may answer, or
/// the refusal to send.
pub(super) async fn v1_access(
    svc: &Service,
    h: &HeaderMap,
) -> Result<(Arc<Community>, Who), Response> {
    let Some(c) = svc.dev.community() else {
        return Err(off());
    };
    match access(svc, &c, h, Door::Api).await {
        Ok(who) => Ok((c, who)),
        Err(d) => Err(denied(&d)),
    }
}

/// `GET /api/v1/wallets/methods` (a key).
pub async fn v1_methods(State(svc): State<Service>, h: HeaderMap) -> Response {
    match v1_access(&svc, &h).await {
        Ok((c, who)) => answer(&svc, &c, Q::Methods, who, false).await,
        Err(r) => r,
    }
}

/// `GET /api/v1/wallets/{address}?deep=` (a key).
pub async fn v1_wallet(
    State(svc): State<Service>,
    h: HeaderMap,
    Path(address): Path<String>,
    Query(q): Query<DeepQ>,
) -> Response {
    match v1_access(&svc, &h).await {
        Ok((c, who)) => answer(&svc, &c, Q::Wallet(address), who, deep_of(&q)).await,
        Err(r) => r,
    }
}

/// `GET /api/v1/wallets/{address}/together/{other}` (a key).
pub async fn v1_pair(
    State(svc): State<Service>,
    h: HeaderMap,
    Path((address, other)): Path<(String, String)>,
) -> Response {
    match v1_access(&svc, &h).await {
        Ok((c, who)) => answer(&svc, &c, Q::Pair(address, other), who, false).await,
        Err(r) => r,
    }
}

/// `GET /api/v1/wallets/coins/{mint}` (a key).
pub async fn v1_coin(
    State(svc): State<Service>,
    h: HeaderMap,
    Path(mint): Path<String>,
) -> Response {
    match v1_access(&svc, &h).await {
        Ok((c, who)) => answer(&svc, &c, Q::Coin(mint), who, false).await,
        Err(r) => r,
    }
}

/// `GET /api/v1/wallets/life/{mint}` (a key).
pub async fn v1_life(
    State(svc): State<Service>,
    h: HeaderMap,
    Path(mint): Path<String>,
) -> Response {
    match v1_access(&svc, &h).await {
        Ok((c, who)) => answer(&svc, &c, Q::Life(mint), who, false).await,
        Err(r) => r,
    }
}

/// `GET /api/v1/wallets/scan?…` (a key).
pub async fn v1_scan(
    State(svc): State<Service>,
    h: HeaderMap,
    Query(q): Query<HashMap<String, String>>,
) -> Response {
    match v1_access(&svc, &h).await {
        Ok((c, who)) => answer(&svc, &c, Q::Scan(scan_q(&q)), who, false).await,
        Err(r) => r,
    }
}

/// `GET /api/v1/wallets/group/{id}` (a key).
pub async fn v1_group(
    State(svc): State<Service>,
    h: HeaderMap,
    Path(id): Path<String>,
) -> Response {
    match v1_access(&svc, &h).await {
        Ok((c, who)) => answer(&svc, &c, Q::Group(id), who, false).await,
        Err(r) => r,
    }
}

/// `GET /api/v1/wallets/reports?limit=` (a key; `requests` only for the
/// owner: a key can't ask for reports).
pub async fn v1_reports(
    State(svc): State<Service>,
    h: HeaderMap,
    Query(q): Query<HashMap<String, String>>,
) -> Response {
    match v1_access(&svc, &h).await {
        Ok((c, who)) => {
            let a = if who == Who::Owner {
                Asker::Owner
            } else {
                Asker::Reader
            };
            reports_answer(&svc, &c, who, a, q.get("limit").map(String::as_str)).await
        }
        Err(r) => r,
    }
}

#[derive(Deserialize, Default)]
pub struct BulkQ {
    addresses: Option<String>,
}

/// `GET /api/v1/wallets?addresses=` (a key).
pub async fn v1_bulk(State(svc): State<Service>, h: HeaderMap, Query(q): Query<BulkQ>) -> Response {
    let (c, who) = match v1_access(&svc, &h).await {
        Ok(x) => x,
        Err(r) => return r,
    };
    let list: Vec<String> = q
        .addresses
        .as_deref()
        .unwrap_or("")
        .split(',')
        .map(str::trim)
        .filter(|a| !a.is_empty())
        .map(String::from)
        .collect();
    if list.is_empty() || list.len() > BULK_MAX {
        return error(
            400,
            "bad_request",
            &format!("addresses is 1 to {BULK_MAX} wallets, comma-separated"),
        );
    }
    let rsvc = c.reads.svc(&svc);
    let pg = &rsvc.store.pg;
    let g = match Gate::load(pg, &who, false).await {
        Ok(g) => g,
        Err(e) => return miss(&Miss::Failed(e)),
    };
    let (mut wallets, mut missing) = (vec![], vec![]);
    for w in &list {
        match serve::wallet(pg, w, &g, c.now()).await {
            Ok(v) => wallets.push(v),
            Err(m) => missing.push(json!({"wallet": crate::community::ask::clean(w, 50), "error": m.code(), "message": m.words()})),
        }
    }
    cache(
        Json(
            json!({"format": super::FORMAT, "count": wallets.len(), "wallets": wallets,
                    "missing": missing, "sources": ["solana"]}),
        )
        .into_response(),
        PRIVATE,
    )
}

/// `GET /api/v1/wallets/schema.json`.
pub async fn v1_schema() -> Response {
    cache(Json(schema()).into_response(), "public, max-age=3600")
}

/// The JSON Schema of `ownership/2`'s answers.
pub fn schema() -> Value {
    let error_rate = json!({"type": "object", "properties": {
        "value": {"type": ["number", "null"], "description": "Measured share wrong in validation (the upper end of its 95% interval, at the deployed base rate); null: not yet measured."},
        "precision": {"type": "number"}, "n": {"type": "integer"}, "measured_at": {"type": "string"},
        "words": {"type": "string"}}, "required": ["value", "words"]});
    let link = json!({"type": "object", "properties": {
        "a": {"type": "string"}, "b": {"type": "string"},
        "type": {"enum": super::model::TYPES.iter().map(|t| t.name).collect::<Vec<_>>()},
        "channel": {"enum": ["ownership", "coordination"]},
        "family": {"type": "string"}, "strength": {"enum": ["strong", "moderate", "weak"]},
        "method": {"type": "string"}, "via": {"type": ["string", "null"]},
        "coins": {"type": "array", "items": {"type": "string"}}, "coins_count": {"type": "integer"},
        "txs": {"type": "array", "items": {"type": "string"}},
        "evidence": {"type": "array", "items": {"type": "string"}, "description": "Stored answers' hashes: GET /api/evidence/{hash}."},
        "words": {"type": "string"}, "about": {"type": "string"}, "alternative": {"type": "string"},
        "claim": {"type": "string"}, "error_rate": error_rate,
        "statistic": {"type": ["object", "null"]}, "base_rate": {"type": ["integer", "null"]},
        "tier": {"enum": ["signed", "paper_trail", "behaviour"], "description": "signed (transactions signed together, coins consolidated into one seller) ranks above every other link."},
        "path": {"type": ["array", "null"], "description": "A money-path link's transfers in order, each decoded by the brain from its transaction.",
                 "items": {"type": "object", "properties": {"from": {"type": "string"}, "to": {"type": "string"},
                     "tx": {"type": ["string", "null"], "description": "The transfer's transaction; null past the answer's transaction cap (5 without deep access)."},
                     "at": {"type": "integer"}, "amount": {"type": "string", "description": "Raw units of `mint` (lamports for SOL)."},
                     "mint": {"type": "string", "description": "What moved: SOL (So11111111111111111111111111111111111111111) or the coin's mint."},
                     "decimals": {"type": ["integer", "null"], "description": "The unit's decimals, when known (9 for SOL)."},
                     "symbol": {"type": ["string", "null"], "description": "SOL, or the coin's symbol when known."}}}},
        "found": {"description": "What else the link's method found: a receiver's class (private, deposit and its exchange), a meeting point, hops."},
        "internal": {"type": "boolean", "description": "The owner's view: visitors don't see it (not validated yet, or not published)."},
        "unvalidated": {"const": true, "description": "Present only on coordination shown to a holder before validation (the owner's setting community.wallets.holders_see_unvalidated)."}},
        "required": ["a", "b", "type", "channel", "strength", "words", "alternative", "error_rate"]});
    let group = json!({"type": "object", "properties": {
        "id": {"type": "string", "description": "Content-addressed: SHA-256 of the method version, kind and sorted members (16 hex digits)."},
        "kind": {"enum": ["ownership", "coordination"]}, "strength": {"enum": ["strong", "moderate", "weak"]},
        "size": {"type": "integer"}, "core": {"type": "array", "items": {"type": "string"}},
        "members": {"type": "array", "items": {"type": "string"}},
        "robustness": {"type": "number", "minimum": 0, "maximum": 1},
        "types": {"type": "array", "items": {"type": "string"}},
        "families": {"type": "array", "items": {"type": "string"}},
        "links": {"type": "array", "items": {"$ref": "#/$defs/link"}},
        "words": {"type": "string"}, "claim": {"type": "string"},
        "internal": {"type": "boolean"},
        "unvalidated": {"const": true, "description": "As a link's."},
        "tier": {"enum": ["signed", "paper_trail", "behaviour"], "description": "The scanner and the group answer: the group's best link tier."},
        "coins_together": {"type": "integer", "description": "The scanner and the group answer: graduates at least two members bought early (the last 60 days read)."},
        "coins_bought_together": {"type": "array", "items": {"type": "object", "properties": {"mint": {"type": "string"}, "symbol": {"type": ["string", "null"]}}}, "description": "The scanner: up to 5 of those graduates, most members first (`coins` stays the group's evidence coins)."}},
        "required": ["id", "kind", "strength", "size", "members", "robustness", "words"]});
    json!({
        "$schema": "https://json-schema.org/draft/2020-12/schema",
        "$id": "/api/v1/wallets/schema.json",
        "title": "ownership/2 (Wallet Forensics)",
        "description": "Wallet Forensics' answers (docs/ownership-2.md): a wallet, a coin, a coin's whole life, a pair, the methods, the scanner, a group or the recent reports. Behaviour alone is coordination, never ownership.",
        "type": "object",
        "properties": {
            "format": {"const": super::FORMAT},
            "kind": {"enum": ["wallet", "coin", "life", "pair", "methods", "scan", "group", "reports"]},
            "links": {"type": "array", "items": {"$ref": "#/$defs/link"}},
            "groups": {},
            "behaviour": {"type": "object", "properties": {"shown": {"type": "boolean"}, "public": {"type": "boolean"}}},
            "words": {"type": "object", "properties": {"headline": {"type": "string"}, "notes": {"type": "array", "items": {"type": "string"}}}},
            "sources": {"type": "array", "items": {"const": "solana"}}
        },
        "required": ["format", "kind", "words", "sources"],
        "$defs": {"link": link, "group": group, "error_rate": error_rate}
    })
}

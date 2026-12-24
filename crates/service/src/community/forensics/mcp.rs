//! The MCP tool `wallets` (hooks in `mcp::handle`'s `tools/list` and
//! `mcp::call`): Wallet Forensics for any agent. One tool, eight questions:
//! a wallet (`wallet`), two wallets together (`wallet` and `with`), a coin
//! (`coin`), a coin's whole life (`life`), a group (`group`, its id), the coordination scanner (`scan`,
//! its filters), the recent reports (`reports`), or the methods (none of them). Listed only when the community
//! feature is on. For now it answers only who may read the section
//! (`http::access` at the developers' door): an agent's token (`mba_`) or
//! the owner's, a partner key, or a developer key whose wallet holds plus
//! stakes at least `community.wallets.min_hold` MATRIOSHKA; a caller without
//! one is refused in words that point at Developers → Developer keys. Keys
//! answer with the same publication gate as the site (agent and developer
//! keys may ask for `deep`); the owner's token sees behavioural findings
//! before they are public, marked internal.

use std::future::Future;

use axum::extract::Request;
use axum::http::HeaderMap;
use axum::middleware::Next;
use axum::response::Response;
use serde_json::{Value, json};

use super::http::{Door, access};
use super::reports;
use super::scan::{self, ScanQ};
use super::serve::{self, Gate, Miss};
use crate::agent::Actor;
use crate::community::ownership::serve::Who;
use crate::{Service, ServiceError};

tokio::task_local! {
    /// The `/mcp` request's headers while it is handled: MCP's callers
    /// (owner, agent, public) leave developer and partner keys out, and
    /// `wallets` needs to tell them apart.
    static HEADERS: HeaderMap;
}

/// Runs `f` with `h` as the request's headers for `wallets`.
pub async fn with_headers<F: Future>(h: HeaderMap, f: F) -> F::Output {
    HEADERS.scope(h, f).await
}

/// The request's headers (none outside a request).
pub fn headers() -> HeaderMap {
    HEADERS.try_with(HeaderMap::clone).unwrap_or_default()
}

/// The `/mcp` route's layer (hook in `http::router`): each request handled
/// with its headers at hand for `wallets`.
pub async fn with_request_headers(req: Request, next: Next) -> Response {
    let h = req.headers().clone();
    with_headers(h, next.run(req)).await
}

pub const NAME: &str = "wallets";

pub fn tool() -> Value {
    json!({
        "name": NAME,
        "description": "Wallet Forensics (ownership/2), currently for MATRIOSHKA holders: it answers with an agent token, a partner key or a developer key whose wallet holds or stakes the section's minimum (see Developers, Developer keys); without one it says so. Which wallets are joined by a paper trail (funding, transfers, fees paid for each other, transactions signed together, a lookup table one controls) and which only move together (entering or selling the same coins within moments more often than chance, uncommon identical settings), from every graduate's early trading on Solana. Give `wallet` for its role, activity, groups and links; `wallet` and `with` for whether two wallets move together; `coin` for the groups among a coin's early buyers, which windows were read, the early buyers with their first buys and the links among them; `life` (a coin's mint) for its whole life: every large trade since it graduated, who holds it now with pools, stakes and locks set apart, linked holders, coins split in equal parts over many wallets, coins parked elsewhere and taken back, wallets that bought and sold out together, and in `signals` five questions (how much of the trading goes in circles, the creator's powers and who gets its fees, the first buyers and whether the creator paid them, whether the pool can be emptied, the creator's other coins; state `note`, `clear` or `unread`, which means missing, not clear) (read for the most-bought recent graduates, for coins holders asked for, and for MATRIOSHKA itself); `scan` (an object of filters, {} for the defaults) to list the latest run's groups without naming a wallet, ordered by the strength of their evidence (never a judgement of the wallets), with the coins their members bought early together; `group` (a group's id) for one group, its members and those coins; `reports` (true, or a number of them up to 60) for the newest graduates read, each with how many of its early buyers are joined by money or moving together; nothing for the method cards and the latest run. Every link has its channel (ownership or coordination), strength (strong / moderate / weak), evidence, the alternative explanation and its measured error rate (\"not yet measured\" until validated). Behavioural (coordination) findings are shown once validated, or before then when the site's owner allows it, each such link and group then marked \"unvalidated\": true. Coordination is never ownership. Schema: /api/v1/wallets/schema.json.",
        "inputSchema": {"type": "object", "properties": {
            "wallet": {"type": "string", "description": "A wallet address."},
            "with": {"type": "string", "description": "A second wallet: do the two move together?"},
            "coin": {"type": "string", "description": "A coin's mint or graduate pool."},
            "life": {"type": "string", "description": "A coin's mint or graduate pool: its whole life."},
            "group": {"type": "string", "description": "A group's id (from a wallet, a coin or the scanner)."},
            "scan": {"type": "object", "description": "The coordination scanner's filters ({} for the defaults).", "properties": {
                "channel": {"enum": ["all", "ownership", "coordination"]},
                "tier": {"enum": ["signed", "paper_trail", "behaviour"]},
                "family": {"type": "string", "description": "One evidence family (funding, transfer, timing, settings, holdings…)."},
                "min_size": {"type": "integer", "minimum": 2},
                "sort": {"enum": ["strength", "size", "coins", "recent"]},
                "limit": {"type": "integer", "minimum": 1, "maximum": 100},
                "offset": {"type": "integer", "minimum": 0}}},
            "reports": {"type": ["boolean", "integer"], "description": "The recent reports: true for the 24 newest, or how many (at most 60)."},
            "deep": {"type": "boolean", "description": "Every link and transaction (an agent key)."}
        }},
        "annotations": {"readOnlyHint": true}
    })
}

/// `tools/list`'s tools with this one added when the feature is on.
pub fn with(svc: &Service, mut tools: Value) -> Value {
    if let Some(c) = svc.dev.community()
        && let Some(a) = tools.as_array_mut()
    {
        let mut t = tool();
        // The holders' minimum is for a brain with a token.
        let about = t["description"].as_str().map(|d| {
            if c.has_token() {
                crate::community::site::tok(d)
            } else {
                d.replacen(
                    ", currently for MATRIOSHKA holders: it answers with an agent token, a partner key or a developer key whose wallet holds or stakes the section's minimum (see Developers, Developer keys); without one it says so",
                    "",
                    1,
                )
                .replace(", and for MATRIOSHKA itself", "")
            }
        });
        t["description"] = json!(about);
        a.push(t);
    }
    tools
}

fn err(m: Miss) -> ServiceError {
    match m {
        Miss::BadAddress | Miss::Bad(_) => ServiceError::BadRequest(m.words()),
        Miss::NotFound(w) => ServiceError::NotFound(w),
        Miss::Failed(e) => ServiceError::Internal(e),
    }
}

pub async fn call(svc: &Service, actor: &Actor, args: &Value) -> Result<Value, ServiceError> {
    let Some(c) = svc.dev.community() else {
        return Err(ServiceError::NotFound(
            "Wallet Forensics is off on this brain".into(),
        ));
    };
    let who = match actor {
        Actor::Owner => Who::Owner,
        Actor::Agent { name, .. } => Who::Key(format!("agent.{name}")),
        // A developer or partner key, or nothing: as `/api/v1/wallets`.
        Actor::Public => {
            let h = headers();
            access(svc, &c, &h, Door::Api)
                .await
                .map_err(|d| d.service_error())?
        }
    };
    let deep = args["deep"].as_bool().unwrap_or(false);
    let rsvc = c.reads.svc(svc);
    let pg = &rsvc.store.pg;
    let g = Gate::load(pg, &who, deep)
        .await
        .map_err(ServiceError::Internal)?;
    let s = |k: &str| args[k].as_str().map(str::trim).filter(|x| !x.is_empty());
    if s("wallet").is_none() && s("coin").is_none() {
        if let Some(m) = s("life") {
            return super::life::serve::life(pg, &c, m, &g).await.map_err(err);
        }
        if let Some(id) = s("group") {
            return scan::group(pg, id, &g, c.now()).await.map_err(err);
        }
        let r = &args["reports"];
        if r == &json!(true) || r.is_number() {
            let n = reports::limit_of(r.as_number().map(|n| n.to_string()).as_deref())
                .map_err(ServiceError::BadRequest)?;
            return reports::list(pg, n, &g, &c.cfg.mint)
                .await
                .map_err(ServiceError::Internal);
        }
        let f = &args["scan"];
        if f.is_object() || f == &json!(true) {
            // Each filter as text, numbers too (as a query string gives them).
            let q = ScanQ::parse(|k| match &f[k] {
                Value::String(x) => Some(x.clone()),
                Value::Number(n) => Some(n.to_string()),
                _ => None,
            })
            .map_err(ServiceError::BadRequest)?;
            return scan::scan(pg, &q, &g, c.now()).await.map_err(err);
        }
    }
    match (s("wallet"), s("with"), s("coin")) {
        (Some(w), Some(o), _) => serve::pair(pg, w, o, &g).await.map_err(err),
        (Some(w), None, _) => serve::wallet(pg, w, &g, c.now()).await.map_err(err),
        (None, _, Some(m)) => {
            if serve::own_coin(&c, &svc.store.pg, m).await {
                return Err(ServiceError::Scope(crate::community::site::tok(
                    super::life::serve::OWN_COIN,
                )));
            }
            serve::coin(pg, m, &g, c.now(), false).await.map_err(err)
        }
        (None, Some(_), None) => Err(ServiceError::BadRequest("`with` needs `wallet` too".into())),
        (None, None, None) => serve::methods(pg, &g).await.map_err(err),
    }
}

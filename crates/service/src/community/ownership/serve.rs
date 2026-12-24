//! One request for a token's map, the same for every interface (the site,
//! `/api/v1`, Ask, MCP, the CLI through the API):
//!
//! - `at`: a stored snapshot (`graduation`, `15m`, `1h`, `6h`), a slot (the
//!   latest stored at or before it: the chain can't be read in the past), or
//!   the latest (default).
//! - The latest is reused while it is fresh ([`FRESH`], about the length of
//!   a slot band) and at least as deep as asked: the cache per token and
//!   slot band. Otherwise a new map is built (one build per token at a time;
//!   those asking meanwhile are told it is being built), under:
//!   - the site's daily count of maps built on demand
//!     (`community.ownership.demand_per_day`, counted `ownership.demand`);
//!   - a visitor without a key: `community.ownership.per_visitor` builds in
//!     10 minutes (a salted hash of its address, in memory only), and at
//!     most `community.ownership.public_depth` deep (decision C: deeper
//!     needs a developer key);
//!   - a developer, partner or agent key: `community.ownership.per_key_per_day`
//!     builds a UTC day (counted `ownership.key.<key>`), at most
//!     `community.ownership.max_depth` deep;
//!   - every read inside the chain watch's credits (the visitors' share) and
//!     the map's own allowance.
//! - A build waits at most [`WAIT`] for its answer; past it, the answer is
//!   `building` (ask again) and the map is stored when done.
//! - The asker is charged only for a build that starts: the site's count
//!   and the build's claim come first, the visitor's or key's count last
//!   (the site's count given back when the asker is refused).
//! - Stored maps are read on the service given (the public reads' small pool
//!   for the site and `/api/v1`); counts and builds run on the main one
//!   ([`get_with`]).

use std::time::Duration as StdDuration;

use chrono::{DateTime, Duration, Utc};
use mb_store::community_ownership::{self as store, Doc, Member, NewDoc};
use serde_json::{Value, json};

use super::read::{self, BuildError, Plan};
use super::{Cfg, model};
use crate::Service;
use crate::community::{Community, is_address, mind};

/// A map built this recently is reused (and one slot band is 750 slots,
/// about five minutes).
pub const FRESH: Duration = Duration::minutes(10);
/// How long a request waits for a build.
pub const WAIT: StdDuration = StdDuration::from_secs(20);
/// The stored stages, in order.
pub const STAGES: [&str; 4] = ["graduation", "15m", "1h", "6h"];

/// Who asks.
#[derive(Clone, Debug, PartialEq)]
pub enum Who {
    /// No key: the visitor's address.
    Visitor(String),
    /// A developer, partner or agent key, by a name its builds count under.
    Key(String),
    Owner,
}

/// Which map.
#[derive(Clone, Debug, PartialEq)]
pub enum At {
    Latest,
    Stage(String),
    Slot(i64),
}

impl At {
    /// `at` as given: a stage, a slot number, `latest`/`now` or nothing.
    pub fn parse(s: Option<&str>) -> Result<At, String> {
        match s.map(str::trim).filter(|s| !s.is_empty()) {
            None | Some("latest") | Some("now") => Ok(At::Latest),
            Some(s) if STAGES.contains(&s) => Ok(At::Stage(s.to_string())),
            Some(s) => s
                .parse::<i64>()
                .ok()
                .filter(|n| *n > 0)
                .map(At::Slot)
                .ok_or_else(|| {
                    "at is a stage (graduation, 15m, 1h, 6h), a slot number, or latest".to_string()
                }),
        }
    }
}

/// A request.
#[derive(Clone, Debug)]
pub struct Ask {
    pub at: At,
    /// Holders traced (`None`: the public depth).
    pub depth: Option<usize>,
    /// Build one if none fits (else only stored maps answer).
    pub build: bool,
    pub who: Who,
}

/// The answer: a stored map, or one being built.
#[derive(Clone, Debug)]
pub enum Answer {
    Ready(Box<Doc>),
    Building { retry_s: u64 },
}

/// Why there's no map.
#[derive(Debug)]
pub enum OwnError {
    BadAddress,
    Own,
    NotFound(String),
    NotToken,
    KeyNeeded { max: usize },
    BulkNeedsKey,
    TooDeep { max: usize },
    Visitor { resets_at: DateTime<Utc> },
    DayCap { resets_at: DateTime<Utc> },
    KeyCap { resets_at: DateTime<Utc> },
    Allowance { resets_at: DateTime<Utc> },
    Off,
    Failed(String),
}

impl OwnError {
    pub fn code(&self) -> &'static str {
        match self {
            OwnError::BadAddress => "bad_address",
            OwnError::Own => "own_coin",
            OwnError::NotFound(_) => "not_found",
            OwnError::NotToken => "not_token",
            OwnError::KeyNeeded { .. } | OwnError::BulkNeedsKey => "key_needed",
            OwnError::TooDeep { .. } => "too_deep",
            OwnError::Visitor { .. } => "visitor_limit",
            OwnError::DayCap { .. } => "daily_cap",
            OwnError::KeyCap { .. } => "key_limit",
            OwnError::Allowance { .. } => "chain_allowance",
            OwnError::Off => "off",
            OwnError::Failed(_) => "unreachable",
        }
    }

    pub fn status(&self) -> u16 {
        match self {
            OwnError::BadAddress | OwnError::TooDeep { .. } => 400,
            OwnError::KeyNeeded { .. } | OwnError::BulkNeedsKey => 401,
            OwnError::NotFound(_) => 404,
            OwnError::Own | OwnError::NotToken => 422,
            OwnError::Visitor { .. } | OwnError::DayCap { .. } | OwnError::KeyCap { .. } => 429,
            OwnError::Allowance { .. } | OwnError::Off => 503,
            OwnError::Failed(_) => 502,
        }
    }

    pub fn words(&self) -> String {
        match self {
            OwnError::BadAddress => "That isn't a Solana address. Give the coin's mint (or its PumpSwap pool).".into(),
            OwnError::Own => crate::community::site::tok("The brain leaves MATRIOSHKA, the community's own coin, out of everything it looks at."),
            OwnError::NotFound(w) => w.clone(),
            OwnError::NotToken => "That address isn't a coin's mint.".into(),
            OwnError::KeyNeeded { max } => crate::community::site::tformat!(
                "Maps traced deeper than {max} holders need a developer key (Authorization: Bearer mbd_…) from a wallet with MATRIOSHKA staked; make one on the Developers page."
            ),
            OwnError::BulkNeedsKey => "Reading many maps at once needs a developer key (Authorization: Bearer mbd_…) from a wallet with MATRIOSHKA staked; one map at a time is public.".into(),
            OwnError::TooDeep { max } => format!("A map traces at most {max} holders."),
            OwnError::Visitor { .. } => "You've started the most new ownership maps allowed in 10 minutes; maps already built still answer.".into(),
            OwnError::DayCap { .. } => "The brain has built all of today's new ownership maps; maps already built still answer. It starts again at 00:00 UTC.".into(),
            OwnError::KeyCap { .. } => "This key has started all of today's new ownership maps; maps already built still answer. It starts again at 00:00 UTC.".into(),
            OwnError::Allowance { .. } => "Today's allowance for reading Solana is used up, so no new map can be built until 00:00 UTC; maps already built still answer.".into(),
            OwnError::Off => "Ownership maps are off on this brain.".into(),
            OwnError::Failed(w) => format!("The brain couldn't read Solana for this map just now ({w}). Try again in a minute."),
        }
    }

    pub fn body(&self) -> Value {
        let resets = match self {
            OwnError::Visitor { resets_at }
            | OwnError::DayCap { resets_at }
            | OwnError::KeyCap { resets_at }
            | OwnError::Allowance { resets_at } => Some(resets_at.timestamp_millis()),
            _ => None,
        };
        json!({"format": model::FORMAT, "error": self.code(), "message": self.words(), "resets_at": resets})
    }
}

/// The coin's mint and graduate pool for an address (a pool the brain
/// knows stands for its coin).
pub async fn resolve(pg: &sqlx::PgPool, coin: &str) -> anyhow::Result<(String, Option<String>)> {
    if let Some(g) = mb_store::community::graduation(pg, coin).await? {
        return Ok((g.mint, Some(g.pool)));
    }
    if let Some(m) = mb_store::community::pool_base_mint(pg, coin).await? {
        let pool = mb_store::community_viral::graduate_of_mint(pg, &m)
            .await?
            .map(|g| g.pool);
        return Ok((m, pool));
    }
    let pool = mb_store::community_viral::graduate_of_mint(pg, coin)
        .await?
        .map(|g| g.pool);
    Ok((coin.to_string(), pool))
}

/// Whether `a` is MATRIOSHKA's own (its mint, staking pools or coin pools).
pub async fn own(c: &Community, pg: &sqlx::PgPool, a: &str) -> bool {
    if a == c.cfg.mint || c.own_addresses().iter().any(|x| x == a) {
        return true;
    }
    crate::community::kept_out_pools_for(pg, Some(&c.cfg.mint))
        .await
        .map(|p| p.contains(a))
        .unwrap_or(false)
}

/// The members to store for a document: the person holders it lists, by
/// entity, in each view.
pub fn members(doc: &Value) -> Vec<Member> {
    let listed: std::collections::HashMap<&str, (&str, f64)> = doc["holders"]["list"]
        .as_array()
        .into_iter()
        .flatten()
        .filter(|h| h["kind"] == "person")
        .filter_map(|h| {
            Some((
                h["wallet"].as_str()?,
                (h["amount"].as_str()?, h["pct"].as_f64().unwrap_or(0.0)),
            ))
        })
        .collect();
    let mut out = vec![];
    for view in ["strict", "likely"] {
        for e in doc["entities"][view].as_array().into_iter().flatten() {
            let links: Vec<String> = e["links"]
                .as_array()
                .into_iter()
                .flatten()
                .filter_map(|l| l.as_str().map(String::from))
                .collect();
            for w in e["wallets"].as_array().into_iter().flatten() {
                let Some(w) = w.as_str() else { continue };
                let Some((amount, pct)) = listed.get(w) else {
                    continue;
                };
                out.push(Member {
                    view: view.into(),
                    entity: e["rank"].as_i64().unwrap_or(0) as i32,
                    wallet: w.to_string(),
                    amount: amount.to_string(),
                    pct: *pct,
                    entity_pct: e["estimated_pct"]
                        .as_f64()
                        .or_else(|| e["pct"].as_f64())
                        .unwrap_or(0.0),
                    entity_size: e["size"].as_i64().unwrap_or(1) as i32,
                    links: links.clone(),
                });
            }
        }
    }
    out
}

/// Stores a built document (with its members): its id, or the one stored
/// for that stage or band meanwhile.
pub async fn store_built(
    pg: &sqlx::PgPool,
    mint: &str,
    pool: Option<&str>,
    stage: &str,
    b: &read::Built,
    now: DateTime<Utc>,
) -> anyhow::Result<Option<Doc>> {
    let m = members(&b.doc);
    let id = store::insert(
        pg,
        &NewDoc {
            mint,
            pool,
            stage,
            slot: b.slot as i64,
            depth: b.doc["depth"].as_i64().unwrap_or(0) as i32,
            traced: b.traced as i32,
            complete: b.complete,
            built_at: now,
            doc: &b.doc,
            reads: b.reads,
            credits: b.credits as i32,
            members: &m,
        },
    )
    .await?;
    Ok(match id {
        Some(id) => store::by_id(pg, id).await?,
        None if stage == "demand" => {
            let depth = b.doc["depth"].as_i64().unwrap_or(0) as i32;
            store::in_band(pg, mint, stage, b.slot as i64, depth).await?
        }
        None => store::by_stage(pg, mint, stage).await?,
    })
}

/// A map for `coin` (see the module doc), on one service.
pub async fn get(svc: &Service, c: &Community, coin: &str, ask: Ask) -> Result<Answer, OwnError> {
    get_with(svc, svc, c, coin, ask).await
}

/// [`get`], stored maps read on `read` (the public reads' pool), the counts
/// and the build (its reads' allowance, evidence, funders, the stored map)
/// on `build` (the main pool), so builds never queue behind public pages.
pub async fn get_with(
    read: &Service,
    build: &Service,
    c: &Community,
    coin: &str,
    ask: Ask,
) -> Result<Answer, OwnError> {
    let coin = coin.trim();
    if !is_address(coin) || coin.parse::<mb_types::Pubkey>().is_err() {
        return Err(OwnError::BadAddress);
    }
    let pg = &read.store.pg;
    let fail = |e: anyhow::Error| {
        tracing::warn!(error = %e, "ownership: a request failed");
        OwnError::Failed("the database didn't answer".into())
    };
    if own(c, pg, coin).await {
        return Err(OwnError::Own);
    }
    let (mint, pool) = resolve(pg, coin).await.map_err(fail)?;
    if own(c, pg, &mint).await {
        return Err(OwnError::Own);
    }
    let cfg = Cfg::load(pg).await.map_err(fail)?;
    let now = c.now();
    let midnight = mind::next_utc_midnight(now);
    let limit = match ask.who {
        Who::Visitor(_) => cfg.public_depth,
        _ => cfg.max_depth,
    };
    let depth = ask.depth.unwrap_or(cfg.public_depth.min(limit));
    if depth > cfg.max_depth {
        return Err(OwnError::TooDeep { max: cfg.max_depth });
    }
    if depth > limit {
        return Err(OwnError::KeyNeeded { max: limit });
    }
    match &ask.at {
        At::Stage(s) => {
            return match store::by_stage(pg, &mint, s).await.map_err(fail)? {
                Some(d) => Ok(Answer::Ready(Box::new(d))),
                None => Err(OwnError::NotFound(format!(
                    "The brain has no {s} map of this coin: it keeps those for coins that graduate from pump.fun while it watches."
                ))),
            };
        }
        At::Slot(n) => {
            return match store::at_slot(pg, &mint, *n).await.map_err(fail)? {
                Some(d) => Ok(Answer::Ready(Box::new(d))),
                None => Err(OwnError::NotFound(
                    "The brain has no map of this coin from that slot or before; the chain can't be read in the past.".into(),
                )),
            };
        }
        At::Latest => {}
    }
    if let Some(d) = store::latest(pg, &mint, depth as i32, Some(now - FRESH))
        .await
        .map_err(fail)?
    {
        return Ok(Answer::Ready(Box::new(d)));
    }
    if !ask.build {
        return match store::latest(pg, &mint, 0, None).await.map_err(fail)? {
            Some(d) => Ok(Answer::Ready(Box::new(d))),
            None => Err(OwnError::NotFound(
                "The brain hasn't mapped this coin yet.".into(),
            )),
        };
    }
    if c.ownership.builds.is_building(&mint) {
        return Ok(Answer::Building { retry_s: 5 });
    }
    if let Some(w) = c.ownership.builds.failed(&mint) {
        return Err(OwnError::Failed(w));
    }
    let Some(reader) = c.check.reader().cloned() else {
        return Err(OwnError::Off);
    };
    // The caps: the site's count and the build's claim first, then the
    // asker's, so an asker is charged only for a build that starts (the
    // site's count given back when the asker is refused).
    let bpg = &build.store.pg;
    let day = now.date_naive();
    let counted = ask.who != Who::Owner;
    if counted
        && mb_store::community_narratives::outside_spend(
            bpg,
            day,
            "ownership.demand",
            1,
            cfg.demand_per_day,
        )
        .await
        .map_err(fail)?
        .is_none()
    {
        return Err(OwnError::DayCap {
            resets_at: midnight,
        });
    }
    let give_back = || async {
        if counted
            && let Err(e) = mb_store::community_narratives::outside_spend(
                bpg,
                day,
                "ownership.demand",
                -1,
                i64::MAX,
            )
            .await
        {
            tracing::warn!(error = %e, "ownership: the site's count wasn't given back");
        }
    };
    let builds = c.ownership.builds.clone();
    if !builds.start(&mint) {
        give_back().await;
        return Ok(Answer::Building { retry_s: 5 });
    }
    let refused = match &ask.who {
        Who::Visitor(ip) => {
            c.ownership
                .allow(ip, cfg.per_visitor)
                .err()
                .map(|wait| OwnError::Visitor {
                    resets_at: now + Duration::from_std(wait).unwrap_or(Duration::minutes(10)),
                })
        }
        Who::Key(k) => {
            let kind = format!("ownership.key.{}", crate::community::ask::clean(k, 60));
            match mb_store::community_narratives::outside_spend(
                bpg,
                day,
                &kind,
                1,
                cfg.per_key_per_day,
            )
            .await
            {
                Ok(Some(_)) => None,
                Ok(None) => Some(OwnError::KeyCap {
                    resets_at: midnight,
                }),
                Err(e) => Some(fail(e)),
            }
        }
        Who::Owner => None,
    };
    if let Some(e) = refused {
        builds.finish(&mint, None);
        give_back().await;
        return Err(e);
    }
    let plan = Plan {
        stage: "demand".into(),
        depth,
        max_reads: super::reads_for(depth),
        enumerate: cfg.enumerate,
        daily_credits: cfg.daily_credits,
        reuse: None,
        new_trace: 0,
    };
    // Built in its own task: stored even when the answer can't wait.
    let svc2 = build.clone();
    let (m2, p2, b2) = (mint.clone(), pool.clone(), builds.clone());
    let task = tokio::spawn(async move {
        let res = read::build(&svc2, &reader, &m2, &plan, now).await;
        let out = match res {
            Ok(b) => store_built(&svc2.store.pg, &m2, p2.as_deref(), "demand", &b, now)
                .await
                .map_err(BuildError::Failed),
            Err(e) => Err(e),
        };
        let failed = match &out {
            Ok(Some(_)) => None,
            Ok(None) => Some("the map couldn't be stored".to_string()),
            Err(BuildError::NotFound | BuildError::NotToken) => None,
            Err(e) => Some(e.to_string()),
        };
        b2.finish(&m2, failed);
        out
    });
    match tokio::time::timeout(WAIT, task).await {
        Ok(Ok(Ok(Some(d)))) => Ok(Answer::Ready(Box::new(d))),
        Ok(Ok(Ok(None))) => Err(OwnError::Failed("the map couldn't be stored".into())),
        Ok(Ok(Err(BuildError::NotFound))) => Err(OwnError::NotFound(
            "Solana has no account at that address.".into(),
        )),
        Ok(Ok(Err(BuildError::NotToken))) => Err(OwnError::NotToken),
        Ok(Ok(Err(BuildError::Paused | BuildError::Cap))) => Err(OwnError::Allowance {
            resets_at: midnight,
        }),
        Ok(Ok(Err(BuildError::Failed(e)))) => {
            tracing::warn!(error = %e, "ownership: a build failed");
            Err(OwnError::Failed("a read failed".into()))
        }
        Ok(Err(e)) => {
            builds.finish(&mint, Some("the build stopped".into()));
            tracing::warn!(error = %e, "ownership: a build stopped");
            Err(OwnError::Failed("the build stopped".into()))
        }
        Err(_) => Ok(Answer::Building { retry_s: 5 }),
    }
}

/// A stored map as answers carry it: the document, what was stored of it,
/// and only `view`'s entities when one is asked for.
pub fn shaped(d: &Doc, view: Option<&str>) -> Value {
    let mut v = d.doc.clone();
    v["stored"] = json!({
        "id": d.id, "stage": d.stage, "slot": d.slot, "band": d.band,
        "built_at": d.built_at, "reads": d.reads, "credits": d.credits,
    });
    if let Some(p) = &d.pool {
        v["pool"] = json!(p);
    }
    if let Some(view @ ("strict" | "likely")) = view
        && let Some(e) = v["entities"].as_object_mut()
    {
        e.retain(|k, _| k == view);
        v["view"] = json!(view);
    }
    v["source"] = json!(
        "Solana, read by the brain (holder accounts, their owners' accounts and transactions); docs/ownership-1.md says how to recompute it."
    );
    v["sources"] = json!(["solana"]);
    v
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn at_reads_stages_slots_and_latest() {
        assert_eq!(At::parse(None), Ok(At::Latest));
        assert_eq!(At::parse(Some("now")), Ok(At::Latest));
        assert_eq!(At::parse(Some("15m")), Ok(At::Stage("15m".into())));
        assert_eq!(At::parse(Some("483237199")), Ok(At::Slot(483_237_199)));
        assert!(At::parse(Some("2h")).is_err());
        assert!(At::parse(Some("-5")).is_err());
    }

    #[test]
    fn errors_say_why_in_words_with_a_code_and_status() {
        let e = OwnError::KeyNeeded { max: 20 };
        assert_eq!((e.code(), e.status()), ("key_needed", 401));
        assert!(e.words().contains("developer key"));
        let b = OwnError::DayCap {
            resets_at: Utc::now(),
        }
        .body();
        assert_eq!(b["error"], "daily_cap");
        assert!(b["resets_at"].is_number());
    }
}

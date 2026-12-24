//! Rounds: aligned to UTC multiples of `community.round_hours`, opened with
//! a stake snapshot and the brain's best agenda items as candidates, voted
//! on with the snapshot's weights, closed once (the tally, the quorum, the
//! winner, ties to the earliest candidate), then researched (`runner`).
//! Also the page's JSON: the overview, a wallet's own view, past rounds.

use chrono::{DateTime, Duration, TimeZone, Utc};
use mb_store::community::{self as store, Closed, NewRound, Round, TallyRow};
use serde_json::{Value, json};

use super::{Community, Params, STAKE_PROGRAM, TOKEN_2022, candidate_json, total};
use crate::{Result, Service, ServiceError, settings};

/// What the page says when a round can't be answered by an excluded wallet.
pub fn excluded_words(reason: &str) -> String {
    match reason {
        "treasury" => "The site's treasury wallet never votes, and its stakes never count.".into(),
        _ => "This wallet is left out of the vote by the site's operator, so it can't vote or ask questions.".into(),
    }
}

/// What the page says while a failing snapshot keeps the next round from
/// opening (the error itself goes in `problem_detail`).
pub const SNAPSHOT_FAILED: &str = "The brain couldn't read the stakes from Solana, so the next round hasn't opened yet. It tries again every minute.";

/// The disclosures shown with the rules.
pub const NOTICE: &str = "Staking runs on Streamflow's stake-pool program, which Streamflow can upgrade through its multisig. \
This site never holds your staked tokens. Nothing pays stakers or voters. Holding or staking the token gives no rights. \
This site is not affiliated with the token's launcher. Nothing here is advice. The brain never trades. \
The site's treasury funds its running costs and receives the MATRIOSHKA paid for Founder Badges; it belongs to and is controlled by the operator, and staking or voting gives no say over it.";

/// [`NOTICE`] with the token's name, and the badge only where there is one.
pub fn notice(badge: bool) -> String {
    let n = crate::community::site::tok(NOTICE);
    if badge {
        return n;
    }
    n.replace(
        &crate::community::site::tok(" and receives the MATRIOSHKA paid for Founder Badges"),
        "",
    )
}

pub(crate) fn num(x: f64) -> String {
    if x.fract() == 0.0 && x.abs() < 1e15 {
        let s = format!("{}", x as i64);
        // 100000 → 100,000
        let (sign, digits) = s.strip_prefix('-').map_or(("", s.as_str()), |d| ("-", d));
        let mut out = String::new();
        for (i, ch) in digits.chars().enumerate() {
            if i > 0 && (digits.len() - i) % 3 == 0 {
                out.push(',');
            }
            out.push(ch);
        }
        format!("{sign}{out}")
    } else {
        format!("{x}")
    }
}

/// The governance rules in plain sentences, with the round's numbers.
pub fn rules(p: &Params) -> Vec<String> {
    let tiers: Vec<String> = p
        .tier_weights
        .iter()
        .map(|(d, w)| (d.parse::<u32>().unwrap_or(0), *w))
        .collect::<std::collections::BTreeMap<u32, f64>>()
        .into_iter()
        .map(|(d, w)| format!("{w}× for the {d}-day pool"))
        .collect();
    vec![
        "Only tokens staked in this site's Streamflow pools vote: a stake counts when it is in one of our pools (its token and unstake period checked on chain), still open, with no unstake requested, and made before the round's snapshot.".into(),
        format!(
            "A stake's weight is its amount times its pool's tier weight ({}), summed per wallet.",
            tiers.join(", ")
        ),
        "Every round's weights come from one snapshot of the chain taken when it opens; a stake made later counts from the next round.".into(),
        format!(
            "If the votes reach {}% of the snapshot's total weight, the winner is researched; otherwise the brain researches its own top agenda item.",
            num((p.quorum_share * 1000.0).round() / 10.0)
        ),
        format!(
            "Each wallet has one vote per round, which it can change until the round closes, and voting needs a weight of at least {}.",
            num(p.min_stake)
        ),
        "No rewards: nothing pays stakers or voters.".into(),
        "These rules and their numbers are published here, and a change to them applies from the next round.".into(),
        "The site's treasury wallet never votes, and its stakes never count.".into(),
    ]
}

/// The start of the round slot holding `now`: a UTC multiple of `hours`.
pub fn slot_start(now: DateTime<Utc>, hours: i64) -> DateTime<Utc> {
    let len = hours.clamp(1, 24) * 3600;
    let t = now.timestamp();
    Utc.timestamp_opt(t - t.rem_euclid(len), 0)
        .single()
        .unwrap_or(now)
}

/// The wallets whose votes count for nothing in a round: those frozen
/// into it at open and those excluded now.
pub fn round_exclude(r: &Round, c: &Community) -> Vec<String> {
    let mut v = c.excluded_wallets();
    for w in r.settings["excluded"].as_array().into_iter().flatten() {
        if let Some(w) = w["wallet"].as_str()
            && !v.iter().any(|x| x == w)
        {
            v.push(w.to_string());
        }
    }
    v
}

/// Every address a candidate may not be about: the mint, the stake pools
/// and the pools trading the token.
pub async fn own_addresses_all(svc: &Service, c: &Community) -> anyhow::Result<Vec<String>> {
    let mut v = c.own_addresses();
    v.extend(store::pools_of_mint(&svc.store.pg, &c.cfg.mint).await?);
    Ok(v)
}

/// The round job (every minute): closes rounds that are due, prunes old
/// nonces and sessions, opens the current slot's round when none is open.
/// A failed snapshot leaves no round open; the next tick tries again.
pub async fn tick(svc: &Service, c: &Community) -> anyhow::Result<()> {
    let _one = c.tick_lock.lock().await;
    let pg = &svc.store.pg;
    let now = c.now();
    for id in store::due_to_close(pg, now).await? {
        close_round(svc, c, id, now).await?;
    }
    store::prune(pg, now).await?;
    if store::open(pg).await?.is_some() {
        return Ok(());
    }
    let st = settings::load(pg).await?;
    let params = Params::from_settings(&st);
    let start = slot_start(now, params.round_hours);
    let closes_at = start + Duration::hours(params.round_hours);
    let opens_at = match store::latest(pg).await? {
        Some(r) if r.closes_at > start => r.closes_at,
        _ => start,
    };
    if closes_at <= opens_at || closes_at <= now {
        return Ok(());
    }
    let (snapshot, weights) = match c.take_snapshot(&svc.store, &params).await {
        Ok(s) => s,
        Err(e) => {
            tracing::warn!(error = %e, "community: the stake snapshot failed");
            c.set_error(Some((SNAPSHOT_FAILED.into(), format!("{e:#}"))));
            return Ok(());
        }
    };
    let own = own_addresses_all(svc, c).await?;
    let candidates = store::agenda_candidates(pg, &c.cfg.mint, &own, 8).await?;
    let mut frozen = serde_json::to_value(&params)?;
    frozen["excluded"] = json!(c.cfg.exclude);
    let opened = store::open_round(
        pg,
        &NewRound {
            opens_at,
            closes_at,
            opened_at: now,
            settings: frozen,
            snapshot,
            weights,
            candidates,
        },
    )
    .await?;
    c.set_error(None);
    if let Some(id) = opened {
        tracing::info!(round = id, %opens_at, %closes_at, "community: round opened");
    }
    Ok(())
}

/// Closes a round once (a second call finds it closed and does nothing):
/// the tally from the votes' snapshot weights, the quorum, the winner (the
/// heaviest; ties go to the earliest candidate), and what gets researched.
pub async fn close_round(
    svc: &Service,
    c: &Community,
    id: i64,
    now: DateTime<Utc>,
) -> anyhow::Result<bool> {
    let pg = &svc.store.pg;
    let mut tx = pg.begin().await?;
    let Some(r) = store::lock_open(&mut tx, id).await? else {
        return Ok(false);
    };
    let p = Params::from_round(&r.settings);
    let exclude = round_exclude(&r, c);
    let rows = store::tally(&mut tx, id, &exclude).await?;
    let total = store::snapshot(pg, id)
        .await?
        .map(|s| s.total_weight)
        .unwrap_or(0.0);
    let current = super::total(rows.iter().map(|r| r.weight));
    let needed = p.quorum_share * total;
    let met = current > 0.0 && current >= needed;
    let mut winner: Option<&TallyRow> = None;
    for row in &rows {
        if row.weight > 0.0 && winner.is_none_or(|w| row.weight > w.weight) {
            winner = Some(row);
        }
    }
    let tally = Value::Array(
        rows.iter()
            .map(|t| {
                json!({"candidate_id": t.candidate_id, "kind": t.kind, "title": t.title,
                       "subject": t.subject, "agenda_id": t.agenda_id,
                       "weight": t.weight, "voters": t.voters})
            })
            .collect(),
    );
    let quorum = json!({"share": p.quorum_share, "needed": needed, "current": current,
                        "met": met, "total_weight": total});
    let closed = match winner.filter(|_| met) {
        Some(w) => {
            let agenda_id = if w.kind == "question" {
                Some(
                    store::put_question_item(
                        &mut tx,
                        w.candidate_id,
                        &format!("community question, round {id}: {}", w.title),
                        &json!([{"community_round": id, "candidate": w.candidate_id,
                                 "question": w.question_id}]),
                        now + Duration::days(2),
                    )
                    .await?,
                )
            } else {
                w.agenda_id
            };
            Closed {
                state: "researching".into(),
                closed_at: now,
                tally,
                quorum,
                winner_candidate_id: Some(w.candidate_id),
                research_kind: Some("winner".into()),
                research_agenda_id: agenda_id,
                research_state: "pending".into(),
                research_detail: None,
            }
        }
        None => {
            let own = own_addresses_all(svc, c).await?;
            let top = store::agenda_candidates(pg, &c.cfg.mint, &own, 1)
                .await?
                .into_iter()
                .next();
            Closed {
                state: "no_quorum".into(),
                closed_at: now,
                tally,
                quorum,
                winner_candidate_id: None,
                research_kind: top.as_ref().map(|_| "brain_top".into()),
                research_state: if top.is_some() { "pending" } else { "none" }.into(),
                research_detail: top
                    .is_none()
                    .then(|| "The brain had no open agenda item to research.".into()),
                research_agenda_id: top.map(|t| t.agenda_id),
            }
        }
    };
    let done = store::finish_close(&mut tx, id, &closed).await?;
    tx.commit().await?;
    if done {
        tracing::info!(round = id, state = %closed.state, current, needed, "community: round closed");
    }
    Ok(done)
}

/// `POST /api/community/vote {candidate_id}`: one vote per wallet per
/// round, changeable until the close, with the snapshot's weight.
pub async fn vote(svc: &Service, c: &Community, wallet: &str, candidate: i64) -> Result<Value> {
    if let Some(why) = c.exclusion(wallet) {
        return Err(ServiceError::Scope(excluded_words(why)));
    }
    let pg = &svc.store.pg;
    let r = store::open(pg)
        .await?
        .ok_or_else(|| ServiceError::Conflict("No round is open right now.".into()))?;
    let now = c.now();
    if now >= r.closes_at {
        return Err(ServiceError::Conflict(
            "This round has closed; its result is being counted.".into(),
        ));
    }
    let cand = store::candidate(pg, candidate)
        .await?
        .filter(|x| x.round_id == r.id)
        .ok_or_else(|| ServiceError::NotFound("No such candidate in this round.".into()))?;
    if cand.hidden {
        return Err(ServiceError::Conflict(
            "This candidate was removed by the site's owner.".into(),
        ));
    }
    let p = Params::from_round(&r.settings);
    let w = store::weight(pg, r.id, wallet).await?;
    if w <= 0.0 || w < p.min_stake {
        return Err(ServiceError::Scope(format!(
            "Voting needs a weight of at least {} in this round's snapshot (staked tokens × tier weight, read when the round opened); this wallet has {}.",
            num(p.min_stake),
            num(w)
        )));
    }
    if !store::upsert_vote(pg, r.id, wallet, candidate, w, now).await? {
        return Err(ServiceError::Conflict(
            "This round has closed; its result is being counted.".into(),
        ));
    }
    Ok(json!({"round": r.id, "candidate_id": candidate, "weight": w}))
}

/// `POST /api/community/candidates/{id}/hide` (owner): hides a candidate
/// of the open round; its votes stop counting.
pub async fn hide(svc: &Service, c: &Community, id: i64) -> Result<Value> {
    let pg = &svc.store.pg;
    let cand = store::candidate(pg, id)
        .await?
        .ok_or_else(|| ServiceError::NotFound(format!("no candidate {id}")))?;
    let open = store::open(pg).await?;
    if open.as_ref().map(|r| r.id) != Some(cand.round_id) {
        return Err(ServiceError::Conflict(
            "only a candidate of the open round can be hidden".into(),
        ));
    }
    let changed = store::hide_candidate(pg, id, "owner", c.now()).await?;
    Ok(json!({"candidate_id": id, "hidden": true, "changed": changed}))
}

fn snapshot_json(s: &store::Snapshot) -> Value {
    json!({"slot": s.slot, "at": s.at, "total_weight": s.total_weight, "stakers": s.stakers,
           "pools": s.pools})
}

/// `GET /api/community`: the network, our pools, the open round with its
/// candidates and quorum, the settings in force and coming, the rules.
pub async fn overview(svc: &Service, c: &Community) -> Result<Value> {
    if !c.has_token() {
        // An own copy: no token, so no pools, rounds or votes.
        return Ok(json!({
            "format": "mb-community/1",
            "enabled": true,
            "setup": super::access::setup(c).name(),
            "network": c.cfg.network.name(),
            "mint": null,
            "treasury": null,
            "excluded": [],
            "pools": [],
            "round": null,
            "candidates": [],
            "notice": null,
            "problem": null,
        }));
    }
    let pg = &svc.store.pg;
    let st = settings::load(pg).await?;
    let current = Params::from_settings(&st);
    let open = store::open(pg).await?;
    let latest = store::latest(pg).await?;
    let shown = open
        .as_ref()
        .map(|r| Params::from_round(&r.settings))
        .unwrap_or_else(|| current.clone());
    let pools_info = c.pools().await;
    if let Err(e) = &pools_info {
        tracing::warn!(error = %e, "community: reading the pools failed");
    }
    let pools: Vec<Value> = c
        .cfg
        .tiers
        .iter()
        .map(|t| {
            let info = pools_info
                .as_ref()
                .ok()
                .and_then(|p| p.pools.iter().find(|x| x.address == t.address));
            json!({
                "days": t.days,
                "address": t.address,
                "weight": shown.tier_weight(t.days),
                "total_staked": info.and_then(|i| i.total_staked),
                "verified": info.map(|i| i.ok),
                "problem": info.and_then(|i| i.reason.clone()),
            })
        })
        .collect();
    let (round, candidates, quorum) = match &open {
        Some(r) => {
            let snap = store::snapshot(pg, r.id).await?;
            let cands = store::candidates(pg, r.id, false, &round_exclude(r, c)).await?;
            let now_w = total(cands.iter().map(|x| x.vote_weight));
            let total = snap.as_ref().map(|s| s.total_weight).unwrap_or(0.0);
            let needed = shown.quorum_share * total;
            (
                json!({
                    "id": r.id,
                    "opens_at": r.opens_at,
                    "closes_at": r.closes_at,
                    "state": r.state,
                    "snapshot": snap.as_ref().map(snapshot_json),
                }),
                cands.iter().map(candidate_json).collect::<Vec<_>>(),
                json!({"share": shown.quorum_share, "needed": needed, "current": now_w,
                       "met": now_w > 0.0 && now_w >= needed}),
            )
        }
        None => (
            Value::Null,
            vec![],
            json!({"share": shown.quorum_share, "needed": null, "current": 0.0, "met": false}),
        ),
    };
    let next_round = open
        .as_ref()
        .map(|r| r.id)
        .or(latest.as_ref().map(|r| r.id))
        .unwrap_or(0)
        + 1;
    let now_v = serde_json::to_value(&current).unwrap_or(Value::Null);
    let shown_v = serde_json::to_value(&shown).unwrap_or(Value::Null);
    let changes: Vec<Value> = super::SETTING_KEYS
        .iter()
        .filter(|(f, _)| open.is_some() && now_v[f] != shown_v[f])
        .map(|(f, k)| json!({"key": k, "value": now_v[f], "from_round": next_round}))
        .collect();
    let mut settings_v = shown_v.clone();
    settings_v["changes"] = Value::Array(changes);
    let treasury = match &c.cfg.treasury {
        Some(t) => json!({"address": t, "holding": c.treasury_holding().await}),
        None => Value::Null,
    };
    // The next round opens when this one closes (none open: within a
    // minute, once the snapshot succeeds).
    let next_opens_at = open.as_ref().map(|r| r.closes_at);
    let problem = c.last_error();
    Ok(json!({
        "format": "mb-community/1",
        "enabled": true,
        "setup": super::access::setup(c).name(),
        "network": c.cfg.network.name(),
        "mint": c.cfg.mint,
        "program": STAKE_PROGRAM,
        "token_program": TOKEN_2022,
        "treasury": treasury,
        "excluded": c.cfg.exclude,
        "pools": pools,
        "round": round,
        "candidates": candidates,
        "quorum": quorum,
        "settings": settings_v,
        "rules": rules(&shown),
        "notice": notice(c.badge().is_some()),
        "next_round_at": next_opens_at,
        "problem": problem.as_ref().map(|p| &p.0),
        "problem_detail": problem.as_ref().map(|p| &p.1),
    }))
}

/// `GET /api/community/me` (session): the wallet's holding and live
/// stakes, its weight this round (the snapshot's) and next (live), what
/// it may do, its vote and question this round.
pub async fn me(svc: &Service, c: &Community, wallet: &str) -> Result<Value> {
    if !c.has_token() {
        return Ok(json!({
            "wallet": wallet,
            "owner": true,
            "holding": null,
            "stakes": [],
            "weight_this_round": 0.0,
            "weight_next_round": 0.0,
            "can_vote": false,
            "can_submit": false,
            "can_watch": false,
            "vote": null,
            "question": null,
            "excluded": null,
            "problem": null,
        }));
    }
    let pg = &svc.store.pg;
    let st = settings::load(pg).await?;
    let current = Params::from_settings(&st);
    let excluded = c.exclusion(wallet);
    let view = c.wallet_view(wallet, &current).await;
    let (mut weight, mut can_vote, mut can_submit) = (0.0, false, false);
    let (mut vote, mut question) = (Value::Null, Value::Null);
    // The entries this round's snapshot counted for this wallet.
    let mut in_snapshot: Vec<String> = vec![];
    if let Some(r) = store::open(pg).await? {
        let p = Params::from_round(&r.settings);
        if excluded.is_none() {
            weight = store::weight(pg, r.id, wallet).await?;
            in_snapshot = store::snapshot_entries(pg, r.id, wallet).await?;
        }
        let open_now = c.now() < r.closes_at;
        can_vote = open_now && excluded.is_none() && weight > 0.0 && weight >= p.min_stake;
        let used = store::questions_used(pg, r.id, wallet).await?;
        let turned_down = store::rules_refusals(pg, r.id, wallet).await?;
        can_submit = can_vote
            && used < p.questions_per_round
            && turned_down < super::screen::RULES_REFUSALS_PER_ROUND;
        if let Some(cid) = store::vote_of(pg, r.id, wallet).await? {
            vote = json!({"candidate_id": cid});
        }
        if let Some((id, state)) = store::question_of(pg, r.id, wallet).await? {
            question = json!({"id": id, "state": state});
        }
    }
    // Each stake says both: whether it counts in the open round (it is in
    // that round's snapshot) and whether it would count in the next one.
    let stake_json = |s: &super::stakes::WalletStake| {
        let mut j = json!(s);
        j["counts_this_round"] = json!(in_snapshot.contains(&s.entry));
        j
    };
    let (holding, stakes, weight_next, can_watch, problem) = match &view {
        Ok(v) => (
            json!(v.holding),
            Value::Array(v.stakes.iter().map(stake_json).collect()),
            v.weight_next,
            v.holding + v.staked >= current.min_hold_to_watch,
            Value::Null,
        ),
        Err(e) => {
            tracing::warn!(error = %e, "community: reading a wallet failed");
            (
                Value::Null,
                json!([]),
                0.0,
                false,
                json!("The chain couldn't be read just now; try again shortly."),
            )
        }
    };
    Ok(json!({
        "wallet": wallet,
        "holding": holding,
        "stakes": stakes,
        "weight_this_round": weight,
        "weight_next_round": weight_next,
        "can_vote": can_vote,
        "can_submit": can_submit,
        "can_watch": can_watch,
        "vote": vote,
        "question": question,
        "excluded": excluded.map(|w| json!({"reason": w, "words": excluded_words(w)})),
        "problem": problem,
    }))
}

/// A closed round's frozen tally weight for one candidate.
fn tally_weight(tally: Option<&Value>, candidate: i64) -> Option<f64> {
    tally?
        .as_array()?
        .iter()
        .find(|t| t["candidate_id"].as_i64() == Some(candidate))?["weight"]
        .as_f64()
}

/// The winner as the page reads it: the candidate, plus `candidate_id` and
/// `weight` (the tally's, frozen at the close; the live votes while open).
/// `null` when nothing won (below quorum, or no votes).
pub(crate) fn winner_json(c: &store::Candidate, tally: Option<&Value>) -> Value {
    let mut v = candidate_json(c);
    v["candidate_id"] = json!(c.id);
    v["weight"] = json!(tally_weight(tally, c.id).unwrap_or(c.vote_weight));
    v
}

/// One round as the history shows it: the winner, the weights each
/// candidate got, the quorum, the state and the research with its memos.
pub async fn round_json(svc: &Service, c: &Community, r: &Round) -> Result<Value> {
    let pg = &svc.store.pg;
    let winner = match r.winner_candidate_id {
        Some(id) => store::candidate(pg, id)
            .await?
            .map(|x| winner_json(&x, r.tally.as_ref()))
            .unwrap_or(Value::Null),
        None => Value::Null,
    };
    // What the research is about (a round below quorum has no winner: this
    // is the brain's own top item).
    let item = match r.research_agenda_id {
        Some(id) => store::research_item(pg, id)
            .await?
            .map(|i| json!(i))
            .unwrap_or(Value::Null),
        None => Value::Null,
    };
    let weights = match &r.tally {
        Some(t) => t.clone(),
        None => Value::Array(
            store::candidates(pg, r.id, false, &round_exclude(r, c))
                .await?
                .iter()
                .map(|x| {
                    json!({"candidate_id": x.id, "kind": x.kind, "title": x.title,
                           "subject": x.subject, "agenda_id": x.agenda_id,
                           "weight": x.vote_weight, "voters": x.voters})
                })
                .collect(),
        ),
    };
    let memos = match r.research_conversation_id {
        Some(conv) => store::session_memos(pg, &format!("chat:{conv}"))
            .await?
            .into_iter()
            .map(|m| {
                json!({"id": m.id, "title": m.title, "subject": m.subject,
                       "grounded": m.grounded, "body": m.body, "created_at": m.created_at})
            })
            .collect(),
        None => vec![],
    };
    let snap = store::snapshot(pg, r.id).await?;
    Ok(json!({
        "id": r.id,
        "opens_at": r.opens_at,
        "closes_at": r.closes_at,
        "closed_at": r.closed_at,
        "state": r.state,
        "winner": winner,
        "weights": weights,
        "quorum": r.quorum,
        "snapshot": snap.as_ref().map(snapshot_json),
        "settings": r.settings,
        "research": {
            "state": r.research_state,
            "kind": r.research_kind,
            "agenda_id": r.research_agenda_id,
            "item": item,
            "conversation_id": r.research_conversation_id,
            "attempts": r.research_attempts,
            "started_at": r.research_started_at,
            "done_at": r.research_done_at,
            "next_at": r.research_next_at,
            "memos": memos,
            "detail": r.research_detail,
        },
    }))
}

/// `GET /api/community/rounds?limit=`: the latest rounds, newest first.
pub async fn rounds(svc: &Service, c: &Community, limit: i64) -> Result<Value> {
    let mut out = vec![];
    for r in store::rounds(&svc.store.pg, limit.clamp(1, 50)).await? {
        out.push(round_json(svc, c, &r).await?);
    }
    Ok(json!({"rounds": out}))
}

/// `GET /api/community/rounds/{id}`.
pub async fn round(svc: &Service, c: &Community, id: i64) -> Result<Value> {
    let r = store::round(&svc.store.pg, id)
        .await?
        .ok_or_else(|| ServiceError::NotFound(format!("no round {id}")))?;
    round_json(svc, c, &r).await
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::settings::Settings;

    #[test]
    fn slots_align_to_utc() {
        let t = Utc.with_ymd_and_hms(2026, 12, 16, 13, 47, 5).unwrap();
        assert_eq!(
            slot_start(t, 6),
            Utc.with_ymd_and_hms(2026, 12, 16, 12, 0, 0).unwrap()
        );
        assert_eq!(
            slot_start(t, 24),
            Utc.with_ymd_and_hms(2026, 12, 16, 0, 0, 0).unwrap()
        );
        assert_eq!(
            slot_start(t, 1),
            Utc.with_ymd_and_hms(2026, 12, 16, 13, 0, 0).unwrap()
        );
        assert_eq!(
            slot_start(t, 8),
            Utc.with_ymd_and_hms(2026, 12, 16, 8, 0, 0).unwrap()
        );
    }

    #[test]
    fn eight_plain_rules() {
        let r = rules(&Params::from_settings(&Settings::defaults()));
        assert_eq!(r.len(), 8);
        assert!(
            r[1].contains(
                "1× for the 7-day pool, 1.5× for the 30-day pool, 2× for the 90-day pool"
            )
        );
        assert!(r[3].contains("5%"), "{}", r[3]);
        assert!(r[4].contains("100,000"), "{}", r[4]);
        assert_eq!(
            r[7],
            "The site's treasury wallet never votes, and its stakes never count."
        );
        assert!(NOTICE.ends_with("The site's treasury funds its running costs and receives the MATRIOSHKA paid for Founder Badges; it belongs to and is controlled by the operator, and staking or voting gives no say over it."));
        assert_eq!(num(1234567.0), "1,234,567");
        assert_eq!(num(0.5), "0.5");
    }
}

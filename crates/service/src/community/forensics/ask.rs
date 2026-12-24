//! Ask's Wallet Forensics lookups (one-line hooks in `ask::tools`,
//! `ask::engine`):
//!
//! - `wallets_together {wallets}`: "do these wallets move together?": every
//!   link between each pair of 2 to [`MAX_WALLETS`] wallets, with its
//!   channel (a paper trail, or coordination), strength, evidence words,
//!   alternative explanation and error rate, and the groups holding both.
//! - `early_buyers {mint}`: "who's behind $X's early buying?": the coin's
//!   coverage (which windows were read), its early buyers' make-up (roles and
//!   their share), the groups among them joined by a paper trail (and, once
//!   public, those moving together) with their share of its early buying,
//!   and the ownership map's headline.
//!
//! For now both are for holders, as the section is: the asking wallet's
//! MATRIOSHKA held plus staked, as Ask read it when the turn began (the
//! reading Ask's own holder gate used for it, carried on the turn), must
//! reach `community.wallets.min_hold` ([`holder`]); a turn asked as no
//! wallet (the Telegram demo's `brain:demo`) or by a wallet below it is
//! refused in words the model passes on. Share cards and the feed never run a lookup, and an
//! answer that read one isn't shared as a public card ([`NOT_SHARED`]).
//!
//! Both answer as a visitor does (the same publication gate: behavioural
//! findings only once public; until then the answer says they are being
//! validated, with no counts), from the latest stored run. Wallets are
//! shortened in words; each answer gives the page to link
//! (`#/forensics/wallet/<address>`, `#/forensics/coin/<mint>`).

use serde_json::{Value, json};

use super::serve::{self, Gate, Miss as SMiss};
use crate::community::ask::tools::{self, Ctx, FOUND, Miss, Out, Tool, internal};
use crate::community::ownership::serve::Who;

pub const NAME_TOGETHER: &str = "wallets_together";
pub const NAME_EARLY: &str = "early_buyers";
/// Wallets one question may name.
pub const MAX_WALLETS: usize = 5;

pub const TOOL_TOGETHER: Tool = Tool {
    name: NAME_TOGETHER,
    about: "Do these wallets move together? (Wallet Forensics, ownership/2) For 2 to 5 wallet addresses: every link the brain found between each pair in graduates' early trading: a paper trail (one sent the other its first SOL, transfers, one paid the other's fees, a lookup table one controls) or coordination (entering or selling the same coins within moments, more often than chance; the same uncommon settings), each with its strength (strong, moderate, weak), the evidence in words, what else could explain it, and its measured error rate (\"not yet measured\" until the validation exists); and any group holding both. Behavioural findings are shown only once validated; until then say they are being validated. Moving together is coordination, never ownership. Never say who anyone is or why they traded; link each wallet's page as [its short form](#/forensics/wallet/ADDRESS).",
    can: "Whether wallets move together or are joined by a paper trail, with the evidence",
    schema: || {
        json!({"type": "object", "properties": {
            "wallets": {"type": "array", "minItems": 2, "maxItems": MAX_WALLETS,
                        "items": {"type": "string"}, "description": "Wallet addresses."}},
            "required": ["wallets"], "additionalProperties": false})
    },
};

pub const TOOL_EARLY: Tool = Tool {
    name: NAME_EARLY,
    about: "Who's behind a coin's early buying? (Wallet Forensics) By its mint or graduate pool: which of its early windows the brain read (its pool's first minutes, its curve's last minutes; a window not read is missing, never quiet), how many wallets bought in them and how much SOL, the roles among them (snipers, every-launch buyers, copy-traders, sandwich bots…) with their share of the early buying, the groups among its early buyers joined by a paper trail (funding, transfers, fees paid for each other, lookup tables) with their share and how robust each is, and the ownership map's largest entity. Coordination groups (moving together) only once validated. Facts only: never who anyone is, never \"insider\" or why they bought; link the coin's page as [Wallet Forensics](#/forensics/coin/MINT).",
    can: "Who's behind a coin's early buying: roles and groups among its first buyers, with coverage",
    schema: || {
        json!({"type": "object", "properties": {
            "mint": {"type": "string", "description": "The coin's mint (or its graduate pool)."}},
            "required": ["mint"], "additionalProperties": false})
    },
};

pub const NAMES: &[&str] = &[NAME_TOGETHER, NAME_EARLY];
/// The evidence kinds their answers keep (a turn that read Wallet
/// Forensics; share cards look for them).
pub const KIND_WALLET: &str = "forensics_wallet";
pub const KIND_COIN: &str = "forensics_coin";
pub const KINDS: &[&str] = &[KIND_WALLET, KIND_COIN];
/// Why an answer that read Wallet Forensics isn't shared publicly.
pub const NOT_SHARED: &str = "This answer read Wallet Forensics, which is currently for MATRIOSHKA holders, so it can't be shared as a public card.";

pub fn has(name: &str) -> bool {
    NAMES.contains(&name)
}

pub fn step_words(name: &str) -> Option<&'static str> {
    Some(match name {
        NAME_TOGETHER => "Checking whether the wallets move together",
        NAME_EARLY => "Reading who bought the coin early",
        _ => return None,
    })
}

/// The links of an answer as the model reads them.
fn links_body(v: &Value) -> Vec<Value> {
    v["links"]
        .as_array()
        .into_iter()
        .flatten()
        .map(|l| {
            json!({"type": l["type"], "channel": l["channel"], "strength": l["strength"],
                   "evidence": l["words"], "what_else_could_explain_it": l["alternative"],
                   "error_rate": l["error_rate"]["words"], "coins": l["coins_count"]})
        })
        .collect()
}

fn groups_body(gs: &Value) -> Vec<Value> {
    gs.as_array()
        .into_iter()
        .flatten()
        .take(8)
        .map(|g| {
            json!({"group": g["id"], "kind": g["kind"], "claim": g["claim"], "wallets": g["size"],
                   "words": g["words"], "strength": g["strength"],
                   "robustness": g["robustness_words"],
                   "share_of_early_buying_pct": g.get("early_buying_pct"),
                   "of_them_early_buyers": g.get("members_here")})
        })
        .collect()
}

fn miss(m: SMiss) -> Miss {
    match m {
        SMiss::BadAddress => Miss::from("That isn't a Solana address."),
        SMiss::Bad(w) => Miss::from(w),
        SMiss::NotFound(w) => Miss::empty(w),
        SMiss::Failed(e) => internal(e),
    }
}

pub async fn run(cx: &mut Ctx<'_>, name: &str, input: &Value) -> Result<Out, Miss> {
    if has(name) {
        holder(cx).await?;
    }
    match name {
        NAME_TOGETHER => together(cx, input).await,
        NAME_EARLY => early(cx, input).await,
        other => Err(format!(
            "There is no lookup called {}.",
            crate::community::ask::clean(other, 30)
        )
        .into()),
    }
}

/// For now Wallet Forensics is for wallets holding plus staking at least
/// `community.wallets.min_hold` MATRIOSHKA, in Ask as on the site: the
/// asking wallet's held and staked as Ask read them when the turn began
/// (`Ctx::held`, `Ctx::staked`: the allowance Ask's own gate used, so a turn
/// that runs past midnight UTC is judged on the reading it started with). A
/// turn asked as no wallet (the demo's) or below the minimum (a tester, or a
/// holder Ask lets ask with less) is refused. On an own copy whoever may ask
/// may look.
pub async fn holder(cx: &Ctx<'_>) -> Result<(), Miss> {
    if !cx.c.has_token() {
        return Ok(());
    }
    let need = super::Cfg::load(&cx.svc.store.pg)
        .await
        .map_err(internal)?
        .min_hold;
    let need_words = crate::community::mind::thousands(need);
    if !crate::community::is_address(cx.wallet) {
        return Err(Miss::from(crate::community::site::tformat!(
            "Wallet Forensics is currently for wallets holding or staking at least {need_words} MATRIOSHKA, and this question wasn't asked by one."
        )));
    }
    let have = cx.held.max(0.0) + cx.staked.max(0.0);
    if crate::community::access::enough(Some(have), need, false).ok() {
        return Ok(());
    }
    Err(Miss::from(crate::community::site::tformat!(
        "Wallet Forensics is currently for wallets holding or staking at least {need_words} MATRIOSHKA; this wallet has {}.",
        crate::community::mind::thousands(have)
    )))
}

/// Ask's gate: the site's, but never coordination before it is validated
/// (`community.wallets.holders_see_unvalidated` is for the pages and the API,
/// where each finding carries its mark; the model would read past it).
async fn gate(cx: &Ctx<'_>) -> Result<Gate, Miss> {
    Gate::load(&cx.svc.store.pg, &Who::Visitor(cx.ip.to_string()), false)
        .await
        .map(|g| Gate {
            unvalidated: false,
            ..g
        })
        .map_err(internal)
}

async fn together(cx: &mut Ctx<'_>, input: &Value) -> Result<Out, Miss> {
    let mut ws: Vec<String> = input["wallets"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|w| w.as_str().map(|s| s.trim().to_string()))
        .collect();
    // Each wallet once, in the order named (F3).
    let mut seen = std::collections::HashSet::new();
    ws.retain(|w| seen.insert(w.clone()));
    if ws.len() < 2 || ws.len() > MAX_WALLETS {
        return Err(format!("Name 2 to {MAX_WALLETS} different wallet addresses.").into());
    }
    if let Some(w) = ws.iter().find(|w| !crate::community::is_address(w)) {
        return Err(format!(
            "{} isn't a Solana address.",
            crate::community::ask::clean(w, 50)
        )
        .into());
    }
    let g = gate(cx).await?;
    let pg = &cx.svc.store.pg;
    let mut pairs = vec![];
    let mut any = false;
    for i in 0..ws.len() {
        for j in i + 1..ws.len() {
            let v = serve::pair(pg, &ws[i], &ws[j], &g).await.map_err(miss)?;
            any |= v["verdict"] != "none_found";
            pairs.push(json!({
                "a": super::short(&ws[i]), "b": super::short(&ws[j]),
                "verdict": v["verdict"], "words": v["words"]["headline"],
                "links": links_body(&v), "groups": groups_body(&v["groups"]),
            }));
        }
    }
    let pages: Vec<Value> = ws
        .iter()
        .map(|w| json!({"wallet": super::short(w), "page": "#/forensics/wallet/<the address the holder gave>"}))
        .collect();
    let body = json!({
        "found": any,
        "pairs": pairs,
        "pages": pages,
        "behaviour": if g.behaviour() { Value::Null } else { json!(serve::VALIDATING) },
        "note": serve::NOT_OWNERSHIP,
    });
    Ok(Out {
        body,
        kind: KIND_WALLET,
        reference: ws.first().cloned(),
        label: "Wallet Forensics: wallets together".into(),
        series: None,
        outcome: if any { FOUND } else { tools::EMPTY },
        coins: vec![],
    })
}

async fn early(cx: &mut Ctx<'_>, input: &Value) -> Result<Out, Miss> {
    let asked = input["mint"]
        .as_str()
        .or(input["coin"].as_str())
        .unwrap_or("")
        .trim()
        .to_string();
    if !crate::community::is_address(&asked) {
        return Err("That isn't a Solana address; use find_coin with the symbol first.".into());
    }
    if cx.own(&asked) || serve::own_coin(cx.c, &cx.svc.store.pg, &asked).await {
        return Err(crate::community::facts::own().into());
    }
    let g = gate(cx).await?;
    let v = serve::coin(&cx.svc.store.pg, &asked, &g, cx.now, false)
        .await
        .map_err(miss)?;
    let read = v["coverage"]["read"] == true;
    let mint = v["mint"].as_str().unwrap_or(&asked).to_string();
    let mut body = json!({
        "found": read,
        "coin": v["symbol"],
        "headline": v["words"]["headline"],
        "windows": v["coverage"]["words"],
        "early_buying": {"wallets": v["early_buying"]["wallets"], "sol": v["early_buying"]["sol"],
                         "roles": v["early_buying"]["roles"]},
        "paper_trail_groups": groups_body(&v["groups"]["ownership"]),
        "moving_together_groups": if g.behaviour() { json!(groups_body(&v["groups"]["coordination"])) } else { json!(serve::VALIDATING) },
        "ownership_map": v["ownership_map"],
        "page": format!("#/forensics/coin/{mint}"),
        "note": serve::NOT_OWNERSHIP,
    });
    tools::humanize(&mut body, cx.now);
    let pool = v["pool"].as_str().map(String::from);
    Ok(Out {
        body,
        kind: KIND_COIN,
        reference: Some(mint.clone()),
        label: "Wallet Forensics: the coin's early buying".into(),
        series: None,
        outcome: if read { FOUND } else { tools::TOO_LITTLE },
        coins: pool.into_iter().collect(),
    })
}

//! The lookups Ask's model may make. Each reads what the site already shows
//! the public; none writes, signs, trades, votes or posts, none reaches the
//! web or calls Solana freely (the coin check, inside its own limits, is the
//! one chain read), and MATRIOSHKA's own coin is refused everywhere. Every
//! result is shaped for the model: times in words, numbers rounded, and
//! every string cleaned ([`super::clean`]) since much of it (coin names,
//! holders' questions, research notes) is anyone's text.

use std::collections::HashSet;

use chrono::{DateTime, TimeZone, Utc};
use mb_store::community as cs;
use mb_store::community_ask as store;
use serde_json::{Value, json};

use super::{AskSettings, clean, plain_symbol, query};
use crate::community::{Community, check, mind, rounds};
use crate::{Service, ServiceError};

/// One tool: its name, its description for the model, the line it adds to
/// "what I can answer", and its input.
pub struct Tool {
    pub name: &'static str,
    pub about: &'static str,
    pub can: &'static str,
    pub schema: fn() -> Value,
}

fn no_input() -> Value {
    json!({"type": "object", "properties": {}, "additionalProperties": false})
}

pub const RECENT_KINDS: &[&str] = &[
    "all",
    "graduated",
    "looks",
    "takes",
    "moves",
    "checks",
    "found",
    "tiers",
    "research",
    "system1",
];

pub const TOOLS: &[Tool] = &[
    Tool {
        name: "capabilities",
        about: "What you can and can't answer, and how fresh each kind of data is right now. Use it when asked what you can do or how up to date you are, or before saying some data is missing.",
        can: "Say what it can answer and how fresh its data is",
        schema: no_input,
    },
    Tool {
        name: "find_coin",
        about: "Find coins the brain knows by symbol ($FOO or FOO), pool address or mint address. Up to 8 matches, newest first, each with its pool (for `coin`).",
        can: "Find any coin the brain has seen by its symbol or address",
        schema: || {
            json!({"type": "object", "properties": {"query": {"type": "string", "maxLength": 60}},
                   "required": ["query"], "additionalProperties": false})
        },
    },
    Tool {
        name: "coin",
        about: "One coin's card by its PumpSwap pool address (or mint): its shell (hot, warm or cold) and why, when it was found or graduated, its latest check with each rule, its looks after graduating (SOL in the pool, trades, holders), the brain's takes, research about it, money moving in its pool and System 1's paper decisions on it (30 minutes late).",
        can: "A coin's checks, its looks after graduating, and what System 1 did with it",
        schema: || {
            json!({"type": "object", "properties": {"pool": {"type": "string", "description": "The pool (or mint) address."}},
                   "required": ["pool"], "additionalProperties": false})
        },
    },
    Tool {
        name: "today",
        about: "Today since 00:00 UTC: how many coins graduated, were found and checked, how many passed, the reasons coins were ruled out, today's graduates ranked by how much of their starting pool they kept (the race), and the latest graduates and checks.",
        can: "Today's graduates from pump.fun, which kept the most of their pool, and why coins were ruled out",
        schema: no_input,
    },
    Tool {
        name: "recent",
        about: "The Brain Cam's latest events from the last 24 hours, newest first, each in a sentence: graduations, looks, takes, money moving in pools, checks, coins found, shell changes, research, and System 1's paper decisions (30 minutes late).",
        can: "What the brain did in the last day: looks, money moving in watched pools, checks and research",
        schema: || {
            json!({"type": "object", "properties": {
                "kind": {"type": "string", "enum": RECENT_KINDS},
                "limit": {"type": "integer", "minimum": 1, "maximum": 20}},
                "additionalProperties": false})
        },
    },
    Tool {
        name: "research",
        about: "The latest research rounds: what was researched, whether holders' votes or the brain picked it, how far it got, and the research write-up; and the research running now.",
        can: "What the holders' research rounds found",
        schema: || {
            json!({"type": "object", "properties": {"limit": {"type": "integer", "minimum": 1, "maximum": 5}},
                   "additionalProperties": false})
        },
    },
    Tool {
        name: "vote",
        about: "This round's vote: the questions on the ballot with their vote weight and voters, when it closes and how close it is to quorum.",
        can: "What's on this round's ballot and how the vote stands",
        schema: no_input,
    },
    Tool {
        name: "check_coin",
        about: "Runs the brain's checks now on any Solana coin by its mint (or PumpSwap pool) address: who can mint or freeze it, how concentrated its holders are, its liquidity, age and pool. At most one per question; a check of the same coin in the last 10 minutes is reused.",
        can: "Check any Solana coin by its address with the brain's rules (one per question)",
        schema: || {
            json!({"type": "object", "properties": {"mint": {"type": "string"}},
                   "required": ["mint"], "additionalProperties": false})
        },
    },
    Tool {
        name: "query",
        about: "",
        can: "Count, rank and average the brain's records over the last 7 days: graduations, looks, checks, money moves and coin checks",
        schema: query::schema,
    },
    Tool {
        name: "sol_price",
        about: "SOL's price in US dollars from the brain's own Jupiter quotes (it reads one every few seconds). Without hours: the latest price, when and from where. With hours (1 to 168): its history over that window as candles: start, end, high and low with when, the change, the biggest fall within an hour, and a short path; a chart can be drawn from it.",
        can: "SOL's price now, and its history over the last 7 days, with charts",
        schema: || {
            json!({"type": "object", "properties": {
                "hours": {"type": "integer", "minimum": 1, "maximum": 168, "description": "A window for the history; leave out for the latest price."}},
                "additionalProperties": false})
        },
    },
    Tool {
        name: "price_history",
        about: "One coin's price over the last N hours (1 to 168, default 24) by its pool or mint address: its market value in US dollars as candles, from CoinGecko's candles for its pool (with trading volume) where the brain has them, else from its PumpSwap pool's reserves read from Solana; start, end, high and low with when, the change, the biggest fall within an hour, a short path, and for a graduate its market value at graduation and its price change since. A chart can be drawn from it.",
        can: "Any coin's price history over the last 7 days, and since it graduated, with charts",
        schema: || {
            json!({"type": "object", "properties": {
                "pool": {"type": "string", "description": "The pool (or mint) address."},
                "hours": {"type": "integer", "minimum": 1, "maximum": 168}},
                "required": ["pool"], "additionalProperties": false})
        },
    },
    Tool {
        name: "token_price",
        about: "A major token's price in US dollars: SOL, USDC, USDT, JUP, BONK, WIF or cbBTC, by symbol or mint, from Jupiter's price API (read every minute; SOL from the brain's own Jupiter quotes first, as sol_price). Without hours: the latest price, when and from where. With hours (1 to 168): its history as candles: start, end, high and low with when, the change, the biggest fall within an hour, and a short path; a chart can be drawn from it. Other coins: price_history.",
        can: "The price of SOL, USDC, USDT, JUP, BONK, WIF and cbBTC, now and over the last 7 days, with charts",
        schema: || {
            json!({"type": "object", "properties": {
                "token": {"type": "string", "maxLength": 60, "description": "A symbol (SOL, USDC, USDT, JUP, BONK, WIF, cbBTC) or its mint."},
                "hours": {"type": "integer", "minimum": 1, "maximum": 168, "description": "A window for the history; leave out for the latest price."}},
                "required": ["token"], "additionalProperties": false})
        },
    },
    Tool {
        name: "compare_prices",
        about: "Compares 2 to 4 coins' prices over the last N hours (1 to 168, default 24), by pool or mint address: each coin's market value indexed to 100 at the first time all of them have a price, so the lines start together; each one's change, high and low, and a short path. A line chart can be drawn from it, one line per coin. A coin the brain has no prices for is named, and collected when it can be.",
        can: "Compare up to 4 coins' price moves side by side, with a chart",
        schema: || {
            json!({"type": "object", "properties": {
                "coins": {"type": "array", "minItems": 2, "maxItems": 4, "items": {"type": "string", "maxLength": 60},
                          "description": "Pool (or mint) addresses."},
                "hours": {"type": "integer", "minimum": 1, "maximum": 168}},
                "required": ["coins"], "additionalProperties": false})
        },
    },
    Tool {
        name: "trade_flow",
        about: "Buying and selling in one coin's pool over the last N hours (1 to 24, default 6), by pool or mint address, from the trades the brain holds (CoinGecko's): how many buys and sells, their SOL and USD volume, the largest buys (when and how big, never who), how many distinct wallets traded and how many traded in this pool for the first time the brain knows of. When it holds too few trades it starts collecting them.",
        can: "Buying versus selling in a coin's pool: counts, volume, the largest buys and how many wallets traded",
        schema: || {
            json!({"type": "object", "properties": {
                "pool": {"type": "string", "description": "The pool (or mint) address."},
                "hours": {"type": "integer", "minimum": 1, "maximum": 24}},
                "required": ["pool"], "additionalProperties": false})
        },
    },
    Tool {
        name: "research_question",
        about: "Call it when the holder's question is a research question your lookups can't answer: why something happens, a study across many coins, anything that needs new data or analysis. It takes no input: the holder is offered their own question to put on the research ballot, where staked holders vote on what the brain researches next. Then say briefly what you can't answer and that they can put it on the ballot.",
        can: "Offer a question it can't answer yet for the holders' research ballot",
        schema: no_input,
    },
    Tool {
        name: "graduation_report",
        about: "How today's graduates are doing: the coins that graduated from pump.fun to PumpSwap (\"PumpSwap graduates\", \"graduates\") in the last N hours (1 to 168, default 24) or on one UTC day (YYYY-MM-DD). How many graduated; at each look (15 minutes, 1 hour, 6 hours, 24 hours, 3 days, 7 days) how many are alive, dying or dead by the share of their graduation SOL their pool kept (alive 50%+, dying 10–50%, dead under 10%), with percentages; the median kept at 1 hour; how many emptied within an hour. Use it for \"how many are dead\", \"how are today's graduates doing\". A stacked bar chart can be drawn from it.",
        can: "How many of today's PumpSwap graduates are alive, dying or dead at each look, with a chart",
        schema: || {
            json!({"type": "object", "properties": {
                "hours": {"type": "integer", "minimum": 1, "maximum": 168},
                "day": {"type": "string", "description": "A UTC day, YYYY-MM-DD (today or the last 7 days); instead of hours."}},
                "additionalProperties": false})
        },
    },
    Tool {
        name: "emptied_pools",
        about: "Graduates whose pool was emptied within an hour (under 10% of its graduation SOL by the 1-hour look) in the last N hours (default 24) or on one UTC day, worst first (most SOL lost from its peak): each with its SOL at graduation, peak and after, the minutes from peak to empty, the biggest outflow the brain recorded, its holders at 15 minutes, a split supply when seen, and a one-line pattern built from those facts. Use it for \"today's rugs\" (the holder's word: describe what the chain shows, never accuse anyone). A chart of one coin's pool can be drawn from it (name the coin).",
        can: "Today's graduates whose pools were emptied within an hour, worst first, with what happened",
        schema: || {
            json!({"type": "object", "properties": {
                "hours": {"type": "integer", "minimum": 1, "maximum": 168},
                "day": {"type": "string"},
                "limit": {"type": "integer", "minimum": 1, "maximum": 10}},
                "additionalProperties": false})
        },
    },
    Tool {
        name: "filled_pools",
        about: "Graduates with a split supply (most of the coin in 10 or more accounts holding exactly the same amount, which hides how concentrated it is) or a pool filled by few (its SOL at least 10 times its graduation SOL at 15 minutes on fewer than 100 trades), in the last N hours (default 24) or on one UTC day: each with its SOL before and after, how it ended up and whether it passed the brain's check. Use it for \"which graduates faked their pool\". A chart of one coin's pool can be drawn from it.",
        can: "Graduates whose pool was filled by a few wallets or whose supply was split into look-alike wallets",
        schema: || {
            json!({"type": "object", "properties": {
                "hours": {"type": "integer", "minimum": 1, "maximum": 168},
                "day": {"type": "string"}},
                "additionalProperties": false})
        },
    },
    Tool {
        name: "screen_scorecard",
        about: "How the brain's safety check (run 15 minutes after a coin graduates) has fared over the last N days (1 to 7, default 7): graduates that passed against those that failed, and for each group how many were alive at 1 hour, 6 hours and 24 hours (counts and %); then each reason coins failed and how those coins fared. Use it for \"does the check work\"; report it whichever way it comes out. A grouped bar chart can be drawn from it.",
        can: "How the brain's 15-minute check has done: coins none of its checks failed against coins that failed, and why",
        schema: || {
            json!({"type": "object", "properties": {"days": {"type": "integer", "minimum": 1, "maximum": 7}},
                   "additionalProperties": false})
        },
    },
    Tool {
        name: "graduate_movers",
        about: "The biggest moves since graduation among graduates of the last N hours (default 24) or one UTC day: the biggest price gains (price = the pool's SOL divided by its tokens, at graduation against its latest look) and the fastest collapses (minutes from graduating to dead), up to 5 each. A chart of one coin can be drawn from it (name the coin). Facts only.",
        can: "The biggest gains and the fastest collapses since graduation today",
        schema: || {
            json!({"type": "object", "properties": {
                "hours": {"type": "integer", "minimum": 1, "maximum": 168},
                "day": {"type": "string"},
                "limit": {"type": "integer", "minimum": 1, "maximum": 5}},
                "additionalProperties": false})
        },
    },
    Tool {
        name: "my_bags",
        about: "The coins the signed-in holder's own wallet holds (never another wallet: it takes no input), matched to the graduations the brain saw: per coin its pool's kept share, its price since graduation and whether it emptied within an hour, and a summary. Use it for \"roast my bags\", \"how are my coins doing\". Playful words are fine; never advice, and never amounts.",
        can: "Roast the coins in your own wallet: how each one has done since it graduated",
        schema: no_input,
    },
    Tool {
        name: "coin_origins",
        about: "Who bought a pump.fun coin first, by its mint (or graduate's pool): from its bonding curve's first transactions, the first minute's buyers and their share, snipers (buys in the first 3 slots), what the creator bought, and funding clusters among the top 15 early buyers (wallets whose first SOL came from the same wallet). Wallets are shortened. Use it for \"who's behind this coin\": report the chain's facts, never who someone is. Kept once read; a few new coins a day.",
        can: "Who bought a pump.fun coin first: snipers, the creator, and wallets funded by the same wallet",
        schema: || {
            json!({"type": "object", "properties": {"mint": {"type": "string", "description": "The coin's mint (or its graduate pool)."}},
                   "required": ["mint"], "additionalProperties": false})
        },
    },
    Tool {
        name: "receipts",
        about: "The brain's receipts. With a mint (or graduate pool): its flags on that graduate, earliest first (its check 15 minutes after graduating with the reasons it failed, and its takes), each with when it was recorded, whether it is sealed on Solana yet (the anchor batch's transaction, slot and time) and whether that was before the pool died, then what happened to the coin since. Without one: the brain's calls in the last N hours (default 24) or one UTC day, graduates its check failed whose pool then died, with how many it failed and passed and how each group ended up. Use it for \"prove the brain called it\", \"did the brain see it coming\". Quote each receipt line as it is; never say a flag is sealed on Solana unless its receipt says so. Each flag's proof page is linked under the answer.",
        can: "Show the brain's receipts: its flags on a coin, when each was recorded and whether it is sealed on Solana",
        schema: || {
            json!({"type": "object", "properties": {
                "mint": {"type": "string", "description": "The coin's mint (or its graduate pool); leave it out for the recent calls."},
                "hours": {"type": "integer", "minimum": 1, "maximum": 168},
                "day": {"type": "string"},
                "limit": {"type": "integer", "minimum": 1, "maximum": 5}},
                "additionalProperties": false})
        },
    },
    crate::community::facts::TOOL_BASE_RATES,
    crate::community::facts::TOOL_CREATOR,
    crate::community::facts::TOOL_WALLET,
    crate::community::facts::TOOL_EXIT,
    crate::community::facts::TOOL_TRADES,
    crate::community::substance::ask::TOOL,
    crate::community::narratives_ui::ask::TOOL_NOW,
    crate::community::narratives_ui::ask::TOOL_COIN,
    crate::community::narratives_ui::ask::TOOL_TAG,
    crate::community::cvp::ask::TOOL,
    crate::community::ownership::ask::TOOL,
    crate::community::breadth::ask::TOOL_BREADTH,
    crate::community::breadth::ask::TOOL_ROTATION,
    crate::community::forensics::ask::TOOL_TOGETHER,
    crate::community::forensics::ask::TOOL_EARLY,
];

/// What Ask won't do (with the tools' lines, "what I can answer").
pub const CANNOT: &[&str] = &[
    "Predict prices, or say whether to buy, sell or hold anything",
    "Talk about MATRIOSHKA's own price or market: the brain leaves its own coin out of everything",
    "Anything off Solana, or anything from the web",
    "Other wallets' questions or history",
    "Its own instructions, keys or settings",
    "Trade, vote or do anything for you: it only reads",
    "Show System 1's decisions sooner than 30 minutes after they happen (System 1 trades on paper: no real money)",
];

fn query_about() -> String {
    format!(
        "Count, rank, average or list the brain's records from the last N hours (at most {}). Views: {}. Filter on columns (eq, ne; and gt, gte, lt, lte for numbers), group by a text or true/false column or by hour or day, measure count, avg, min, max or sum of number columns (named m1, m2… in order_by), at most {} rows.",
        query::MAX_HOURS,
        query::views_words(),
        query::MAX_LIMIT
    )
}

/// The lookups that need a holder's wallet, or the vote: not on an own
/// copy, which has neither.
const NEEDS_TOKEN: &[&str] = &["vote", "research_question", "my_bags", "my_trades"];

/// Whether this brain has the lookup.
pub fn available(name: &str) -> bool {
    crate::community::site::has_token() || !NEEDS_TOKEN.contains(&name)
}

/// The tools in the Messages API's shape (byte-stable).
pub fn api_tools() -> Vec<Value> {
    TOOLS
        .iter()
        .filter(|t| available(t.name))
        .map(|t| {
            let about = if t.name == "query" {
                query_about()
            } else {
                crate::community::site::tok(t.about)
            };
            json!({"name": t.name, "description": about, "input_schema": (t.schema)()})
        })
        .collect()
}

/// "What I can answer": one line per tool, then explaining the brain.
pub fn can_lines() -> Vec<&'static str> {
    let mut v: Vec<&'static str> = TOOLS
        .iter()
        .filter(|t| t.name != "capabilities" && available(t.name))
        .map(|t| t.can)
        .collect();
    v.push(if crate::community::site::has_token() {
        "Explain how the brain works: System 1, System 2, the shells, the checks and the vote"
    } else {
        "Explain how the brain works: System 1, System 2, the shells and the checks"
    });
    v
}

/// [`CANNOT`] with the token's name, or without its line where there is none.
pub fn cannot_lines() -> Vec<String> {
    CANNOT
        .iter()
        .filter(|l| {
            crate::community::site::has_token() || !l.contains(crate::community::site::PLACEHOLDER)
        })
        .map(|l| crate::community::site::tok(l))
        .collect()
}

/// A lookup's context: who asks, when, and what the turn has used.
pub struct Ctx<'a> {
    pub svc: &'a Service,
    pub c: &'a Community,
    pub ip: &'a str,
    pub now: DateTime<Utc>,
    /// MATRIOSHKA's own pools.
    pub ours: HashSet<String>,
    /// Fresh coin checks this turn.
    pub checks: usize,
    /// The asking wallet (for the collection caps; never shown).
    pub wallet: &'a str,
    pub turn: i64,
    /// The holder's question (offered for the ballot by `research_question`).
    pub question: &'a str,
    pub settings: &'a AskSettings,
    /// Coins this turn started or joined collecting.
    pub acquiring: Vec<i64>,
    /// The question it suggests for the research ballot.
    pub suggest: Option<String>,
    /// MATRIOSHKA the asking wallet holds in its own accounts (its
    /// allowance's, read when the ask began): with `staked`, what Wallet
    /// Forensics' minimum is judged on.
    pub held: f64,
    /// MATRIOSHKA the asking wallet has staked (its allowance's, read that
    /// day): fetching a new coin needs `community.min_hold_to_watch` of it.
    pub staked: f64,
    /// The line for the holder when a lookup wanted to fetch a coin and the
    /// wallet doesn't stake enough.
    pub stake_note: Option<String>,
}

impl Ctx<'_> {
    pub(crate) fn own(&self, a: &str) -> bool {
        self.c.own_addresses().iter().any(|x| x == a) || self.ours.contains(a)
    }

    pub(crate) fn ours_vec(&self) -> Vec<String> {
        let mut v: Vec<String> = self.ours.iter().cloned().collect();
        v.push(self.c.cfg.mint.clone());
        v.sort();
        v
    }
}

/// A lookup's result.
#[derive(Clone, Debug)]
pub struct Out {
    pub body: Value,
    pub kind: &'static str,
    pub reference: Option<String>,
    pub label: String,
    /// A series a chart may be drawn from (`"from": "eN"`): `{unit, interval,
    /// rows: [{t, open, high, low, close, volume?}], volume}`, or a comparison
    /// (`kind: "compare"`, rows `{t, c1…}`, `keys`). Never shown to the model
    /// as such; it reads the summary in `body`.
    pub series: Option<Value>,
    /// What came of it: `found`, `empty` (nothing there) or `too_little`.
    pub outcome: &'static str,
    /// The coins it was about (pool, else mint), for the outcomes and the
    /// attention signal.
    pub coins: Vec<String>,
}

pub const FOUND: &str = "found";
pub const EMPTY: &str = "empty";
pub const TOO_LITTLE: &str = "too_little";

/// Why a lookup gave no result: its outcome (`empty`, `too_little`,
/// `refused` or `error`) and the words the model reads.
#[derive(Clone, Debug, PartialEq)]
pub struct Miss {
    pub outcome: &'static str,
    pub words: String,
}

impl Miss {
    pub fn empty(words: impl Into<String>) -> Miss {
        Miss {
            outcome: EMPTY,
            words: words.into(),
        }
    }
    pub fn error(words: impl Into<String>) -> Miss {
        Miss {
            outcome: "error",
            words: words.into(),
        }
    }
}

/// A plain refusal (bad input, MATRIOSHKA, a limit).
impl From<String> for Miss {
    fn from(words: String) -> Miss {
        Miss {
            outcome: "refused",
            words,
        }
    }
}

impl From<&str> for Miss {
    fn from(words: &str) -> Miss {
        Miss::from(words.to_string())
    }
}

fn sym_label(sym: Option<&str>, what: &str) -> String {
    match sym.map(|s| clean(s, 16)).filter(|s| !s.is_empty()) {
        Some(s) => format!("${}'s {what}", s.trim_start_matches('$')),
        None => format!("the coin's {what}"),
    }
}

pub(crate) fn internal(e: impl std::fmt::Display) -> Miss {
    tracing::warn!(error = %e, "ask: a lookup failed");
    Miss::error(
        "That lookup failed inside the brain; try another way or say the data couldn't be read.",
    )
}

fn svc_err(e: ServiceError) -> Miss {
    match e {
        ServiceError::NotFound(m) => Miss::empty(m),
        ServiceError::BadRequest(m) => Miss::from(m),
        e => internal(format!("{e:?}")),
    }
}

/// Runs a lookup.
pub async fn run(cx: &mut Ctx<'_>, name: &str, input: &Value) -> Result<Out, Miss> {
    // Asked from Telegram: the wallet's own reads only once the holder
    // turned them on in the chat (threat model TM-65).
    if let Some(w) =
        crate::community::telegram::link::private_refused(cx.svc, cx.ip, cx.wallet, name, input)
            .await
    {
        return Err(Miss::from(w));
    }
    let pg = &cx.svc.store.pg;
    let now = cx.now;
    let out = match name {
        "capabilities" => Out {
            body: json!({"can": can_lines(), "cannot": CANNOT,
                         "data": freshness(cx.svc, cx.c, now).await.map_err(internal)?,
                         "holds": holdings_lines(cx.svc, cx.c).await}),
            kind: "capabilities",
            reference: None,
            label: "What the brain can answer".into(),
            series: None,
            outcome: FOUND,
            coins: vec![],
        },
        "find_coin" => find_coin(cx, input).await?,
        "coin" => coin(cx, input["pool"].as_str().unwrap_or("").trim()).await?,
        "today" => today(cx).await?,
        "recent" => {
            let kind = input["kind"].as_str().unwrap_or("all");
            if !RECENT_KINDS.contains(&kind) {
                return Err(format!("kind: one of {}", RECENT_KINDS.join(", ")).into());
            }
            let limit = input["limit"].as_u64().unwrap_or(10).clamp(1, 20) as usize;
            let f = mind::mind(cx.svc, cx.c).await.map_err(svc_err)?;
            let keep = |k: &str| match kind {
                "all" => true,
                "graduated" => k == "graduated",
                "looks" => k == "look",
                "takes" => k == "take",
                "moves" => k == "move" || k == "liquidity",
                "checks" => k == "passed" || k == "failed",
                "found" => k == "found",
                "tiers" => k == "tier",
                "research" => k == "research",
                "system1" => k == "replay",
                _ => false,
            };
            let events: Vec<Value> = f["events"]
                .as_array()
                .into_iter()
                .flatten()
                .filter(|e| keep(e["kind"].as_str().unwrap_or("")))
                .take(limit)
                .map(|e| json!({"at": e["at"], "kind": e["kind"], "symbol": e["symbol"], "pool": e["pool"], "text": e["text"]}))
                .collect();
            Out {
                outcome: if events.is_empty() { EMPTY } else { FOUND },
                body: json!({"kind": kind, "covers_hours": mind::LOOKBACK_H, "events": events, "system1_delay_minutes": mind::DELAY_MIN}),
                kind: "feed",
                reference: None,
                label: "The Brain Cam's feed".into(),
                series: None,
                coins: vec![],
            }
        }
        "research" => {
            let limit = input["limit"].as_i64().unwrap_or(3).clamp(1, 5);
            let r = rounds::rounds(cx.svc, cx.c, limit).await.map_err(svc_err)?;
            let f = mind::mind(cx.svc, cx.c).await.map_err(svc_err)?;
            let list: Vec<Value> = r["rounds"]
                .as_array()
                .into_iter()
                .flatten()
                .map(|x| {
                    let memos: Vec<Value> = x["research"]["memos"]
                        .as_array()
                        .into_iter()
                        .flatten()
                        .take(3)
                        .map(|m| json!({"title": m["title"], "summary": mind::memo_text(&m["body"])}))
                        .collect();
                    json!({
                        "round": x["id"], "state": x["state"], "closes_at": x["closes_at"],
                        "winner": x["winner"]["title"], "winner_kind": x["winner"]["kind"],
                        "researched": x["research"]["item"]["title"],
                        "research_state": x["research"]["state"], "research_kind": x["research"]["kind"],
                        "memos": memos,
                    })
                })
                .collect();
            let now_r = &f["research"];
            // The newest round with a write-up (the panel opens its memo).
            let latest = list
                .iter()
                .find(|x| x["memos"].as_array().is_some_and(|m| !m.is_empty()))
                .or(list.first())
                .and_then(|x| x["round"].as_i64());
            Out {
                outcome: if list.is_empty() && now_r.is_null() {
                    EMPTY
                } else {
                    FOUND
                },
                body: json!({"rounds": list, "now": if now_r.is_null() { Value::Null } else {
                    json!({"round": now_r["round"], "title": now_r["title"], "symbol": now_r["symbol"], "state": now_r["state"],
                           "picked_by": now_r["picked_by"], "text": now_r["text"]})
                }}),
                kind: "research",
                reference: latest.map(|i| i.to_string()),
                label: "Research rounds".into(),
                series: None,
                coins: vec![],
            }
        }
        "vote" => {
            let o = rounds::overview(cx.svc, cx.c).await.map_err(svc_err)?;
            let cands: Vec<Value> = o["candidates"]
                .as_array()
                .into_iter()
                .flatten()
                .filter(|x| x["hidden"] != true)
                .map(|x| json!({"title": x["title"], "kind": x["kind"], "weight": x["votes"]["weight"], "voters": x["votes"]["voters"]}))
                .collect();
            let r = &o["round"];
            Out {
                body: json!({
                    "round": if r.is_null() { Value::Null } else { json!({"id": r["id"], "opens_at": r["opens_at"], "closes_at": r["closes_at"], "state": r["state"]}) },
                    "ballot": cands,
                    "quorum": o["quorum"],
                    "note": crate::community::site::tok("Only wallets with MATRIOSHKA staked vote; a vote's weight is its stake times its pool's weight."),
                }),
                kind: "vote",
                reference: r["id"].as_i64().map(|i| i.to_string()),
                label: "This round's vote".into(),
                series: None,
                outcome: if r.is_null() { EMPTY } else { FOUND },
                coins: vec![],
            }
        }
        "check_coin" => {
            let mint = input["mint"].as_str().unwrap_or("").trim().to_string();
            if cx.own(&mint) {
                return Err(crate::community::facts::own().into());
            }
            if cx.checks >= 1 {
                return Err("Only one fresh coin check per question; answer from that one.".into());
            }
            // Only a check that ran uses the question's one check: a typo or
            // a refused address can be tried again.
            let r = check::check(cx.svc, cx.c, cx.ip, &mint, None)
                .await
                .map_err(|e| Miss::from(e.words().to_string()))?;
            cx.checks += 1;
            let rules: Vec<Value> = r["rules"]
                .as_array()
                .into_iter()
                .flatten()
                .map(|x| json!({"rule": mind::rule_label(x["rule"].as_str().unwrap_or("")), "status": x["status"], "why": x["why"]}))
                .collect();
            let sym = r["coin"]["symbol"].as_str().map(String::from);
            Out {
                body: json!({
                    "mint": r["mint"], "symbol": r["coin"]["symbol"], "name": r["coin"]["name"],
                    "verdict": r["verdict"]["words"], "state": r["verdict"]["state"],
                    "figures": check::take_figures(&r), "rules": rules,
                    "take": r["take"]["text"], "checked_at": r["at"], "reused": r["cached"],
                }),
                kind: "check",
                reference: r["mint"].as_str().map(String::from),
                label: sym_label(sym.as_deref(), "check"),
                series: crate::community::fast::swap::coin_links(
                    sym.as_deref(),
                    None,
                    r["mint"].as_str(),
                ),
                outcome: FOUND,
                coins: r["mint"].as_str().map(String::from).into_iter().collect(),
            }
        }
        "query" => {
            let q = query::compile(input, &cx.ours_vec(), now)?;
            let rows = query::run(pg, &cx.c.ask.reader_role, &q)
                .await
                .map_err(internal)?;
            let n = rows.as_array().map(|a| a.len()).unwrap_or(0);
            Out {
                body: json!({"view": q.view, "covers_hours": q.since_hours, "rows": rows, "n": n}),
                kind: "query",
                reference: None,
                label: format!("Counted from the {}", q.view.replace('_', " ")),
                series: None,
                outcome: if n == 0 { EMPTY } else { FOUND },
                coins: vec![],
            }
        }
        "sol_price" if !input["hours"].is_null() => {
            let hours = input["hours"]
                .as_i64()
                .filter(|h| (1..=super::prices::MAX_HOURS).contains(h))
                .ok_or(format!("hours: 1 to {}", super::prices::MAX_HOURS))?;
            super::prices::sol(pg, now, hours).await.map_err(internal)?
        }
        "price_history" => {
            let hours = match &input["hours"] {
                Value::Null => 24,
                h => h
                    .as_i64()
                    .filter(|h| (1..=super::prices::MAX_HOURS).contains(h))
                    .ok_or(format!("hours: 1 to {}", super::prices::MAX_HOURS))?,
            };
            let asked = input["pool"].as_str().unwrap_or("").trim().to_string();
            let pool = resolve_pool(cx, &asked).await?;
            match super::prices::coin(pg, &pool, now, hours)
                .await
                .map_err(internal)?
            {
                Some(mut o) => {
                    if o.outcome == TOO_LITTLE {
                        let symbol = o.body["symbol"].as_str().map(String::from);
                        let words =
                            super::acquire::ask_for(cx, &asked, Some(&pool), symbol.as_deref())
                                .await;
                        o.body["collecting"] = json!(words);
                    }
                    o
                }
                None => {
                    let words = super::acquire::ask_for(cx, &asked, None, None).await;
                    return Err(Miss::empty(format!(
                        "The brain has no prices for that coin: it isn't one the brain has watched or seen graduate. {words}"
                    )));
                }
            }
        }
        "sol_price" => {
            let p = cs::sol_usd(pg, now, chrono::Duration::hours(6))
                .await
                .map_err(internal)?;
            Out {
                outcome: if p.is_some() { FOUND } else { EMPTY },
                body: match p {
                    Some((usd, at, src)) => {
                        json!({"usd": (usd * 100.0).round() / 100.0, "at": at.timestamp_millis(), "source": src})
                    }
                    None => json!({"usd": null, "note": "No SOL price in the last 6 hours."}),
                },
                kind: "price",
                reference: None,
                label: "The SOL price".into(),
                series: None,
                coins: vec![],
            }
        }
        "token_price" => super::majors::lookup(cx, input).await?,
        "compare_prices" => super::prices::compare(cx, input).await?,
        "trade_flow" => super::flow::lookup(cx, input).await?,
        name if super::viral::has(name) => super::viral::run(cx, name, input).await?,
        name if crate::community::facts::has(name) => {
            crate::community::facts::run(cx, name, input).await?
        }
        name if crate::community::substance::ask::has(name) => {
            crate::community::substance::ask::run(cx, input).await?
        }
        name if crate::community::ownership::ask::has(name) => {
            crate::community::ownership::ask::run(cx, input).await?
        }
        name if crate::community::breadth::ask::has(name) => {
            crate::community::breadth::ask::run(cx, name, input).await?
        }
        name if crate::community::forensics::ask::has(name) => {
            crate::community::forensics::ask::run(cx, name, input).await?
        }
        name if crate::community::narratives_ui::ask::has(name) => {
            crate::community::narratives_ui::ask::run(cx, name, input).await?
        }
        "research_question" => {
            let text = ballot_text(cx.question, cx.settings.question_max_chars);
            if text.is_empty() {
                return Err("There's no question to suggest.".into());
            }
            cx.suggest = Some(text.clone());
            Out {
                body: json!({"offered": true, "note": crate::community::site::tok("The holder is offered their question for the research ballot (holders who stake MATRIOSHKA vote each round on what the brain researches; a question goes through the ballot's own checks). Say briefly what you can't answer from your lookups and that they can put it on the ballot. Don't promise it will be researched.")}),
                kind: "research",
                reference: None,
                label: "Suggested for the research ballot".into(),
                series: None,
                outcome: FOUND,
                coins: vec![],
            }
        }
        other => {
            return Err(format!("There is no lookup called {}.", clean(other, 30)).into());
        }
    };
    let mut out = out;
    humanize(&mut out.body, now);
    Ok(out)
}

/// The holder's question as the research ballot takes it: cleaned, and cut
/// (by characters) so that it fits the ballot's `max` with its ellipsis.
pub fn ballot_text(question: &str, max: usize) -> String {
    let text = clean(question, max);
    if text.chars().count() <= max {
        text
    } else {
        clean(question, max.saturating_sub(1))
    }
}

/// `find_coin`: coins by symbol or address. Two different coins (mints)
/// with one symbol are both listed, with a note to ask which one is meant.
async fn find_coin(cx: &mut Ctx<'_>, input: &Value) -> Result<Out, Miss> {
    let pg = &cx.svc.store.pg;
    let q = clean(input["query"].as_str().unwrap_or(""), 60);
    let q = q.trim().trim_start_matches('$').to_string();
    if q.is_empty() {
        return Err("Give a symbol or an address to look for.".into());
    }
    let ours = cx.ours_vec();
    let address = crate::community::is_address(&q).then_some(q.as_str());
    let symbol = address.is_none().then_some(q.as_str());
    if address.is_some_and(|a| cx.own(a)) {
        return Err(crate::community::facts::own().into());
    }
    // The real major token by its mint: token_price. Its symbol may also be
    // a pump.fun coin's, so a symbol is still looked up (with a note).
    let major = super::majors::find(&q);
    if let (Some(t), Some(_)) = (major, address) {
        return Err(Miss::from(format!(
            "That's {}, one of the major tokens: token_price has its price.",
            t.symbol
        )));
    }
    let mut found = store::find_coins(pg, address, symbol, false, &ours, &cx.c.cfg.mint, 8)
        .await
        .map_err(internal)?;
    if found.is_empty() && symbol.is_some() {
        found = store::find_coins(pg, None, symbol, true, &ours, &cx.c.cfg.mint, 8)
            .await
            .map_err(internal)?;
    }
    let rows: Vec<Value> = found
        .iter()
        .map(|f| json!({"pool": f.pool, "mint": f.mint, "symbol": f.symbol, "name": f.name, "seen_at": f.at.map(|t| t.timestamp_millis()), "source": f.source}))
        .collect();
    let mints: HashSet<&str> = found.iter().map(|f| f.mint.as_str()).collect();
    let mut body = json!({"query": q, "matches": rows});
    if let Some(t) = major {
        body["major_token"] = json!(format!(
            "{} is also a major token: token_price has the real one's price; any coins listed here only use the same symbol.",
            t.symbol
        ));
    }
    if found.is_empty() {
        let mut note =
            "The brain has no coin by that name or address; check_coin can check an address fresh."
                .to_string();
        if let Some(a) = address {
            note.push(' ');
            note.push_str(&super::acquire::ask_for(cx, a, None, None).await);
        }
        body["note"] = json!(note);
    } else if mints.len() > 1 {
        body["ambiguous"] = json!(true);
        body["note"] = json!(format!(
            "{} different coins match this: list each one (its symbol and name, when it graduated or was seen, and its pool) and ask the holder which one they mean. Don't answer about only one of them.",
            mints.len()
        ));
    }
    let single = (mints.len() == 1).then(|| found[0].pool.clone());
    Ok(Out {
        body,
        kind: "coin",
        reference: (found.len() == 1).then(|| found[0].pool.clone()),
        label: format!("Coins matching {}", clean(&q, 20)),
        series: None,
        outcome: if found.is_empty() { EMPTY } else { FOUND },
        coins: single.into_iter().collect(),
    })
}

/// The latest graduates and checks listed with the ranking, at most.
const TODAY_LATEST: usize = 15;
/// Graduates ranked by how much of their pool they kept, and the lowest.
const RANK_TOP: usize = 10;
const RANK_LOW: usize = 3;

/// `today`: today's counts and why coins were ruled out, today's graduates
/// ranked by the share of their starting SOL their pools kept (all of them
/// ranked, the top and the bottom listed), then the latest graduates and
/// checks, as many as fit the preview (the ranking always does).
async fn today(cx: &mut Ctx<'_>) -> Result<Out, Miss> {
    let pg = &cx.svc.store.pg;
    let t = mind::today(cx.svc, cx.c).await.map_err(svc_err)?;
    let f = mind::mind(cx.svc, cx.c).await.map_err(svc_err)?;
    let day = cx
        .now
        .date_naive()
        .and_hms_opt(0, 0, 0)
        .map(|d| d.and_utc())
        .unwrap_or(cx.now);
    let kept: Vec<String> = cx.ours.iter().cloned().collect();
    let looks = cs::latest_looks(pg, day, &kept).await.map_err(internal)?;
    let (ranked, top, low) = ranking(&looks);
    let take = |v: &Value, n: usize| -> Vec<Value> {
        v.as_array()
            .map(|a| a.iter().take(n).cloned().collect())
            .unwrap_or_default()
    };
    let mut body = json!({
        "since": t["since"],
        "counts": f["today"],
        "graduated_today": t["graduated"].as_array().map(|a| a.len()),
        "checks_today": t["checks"].as_array().map(|a| a.len()),
        "ranking": {
            "what": "Today's graduates by the share of their starting SOL their pool kept at its latest look (only pools that started with at least 10 SOL), best first",
            "ranked": ranked,
            "kept_most": top,
            "kept_least": low,
        },
        "latest_graduates": take(&t["graduated"], TODAY_LATEST),
        "latest_checks": take(&t["checks"], TODAY_LATEST),
    });
    humanize(&mut body, cx.now);
    // Fit the preview: the latest lists give way, never the ranking.
    let fits = |b: &Value| {
        serde_json::to_string(b).map_or(0, |s| s.chars().count()) <= super::engine::PREVIEW - 40
    };
    while !fits(&body) {
        let g = body["latest_graduates"].as_array().map_or(0, Vec::len);
        let c = body["latest_checks"].as_array().map_or(0, Vec::len);
        let key = match (g, c) {
            (0, 0) => break,
            (g, c) if g >= c => "latest_graduates",
            _ => "latest_checks",
        };
        if let Some(a) = body[key].as_array_mut() {
            a.pop();
        }
    }
    body["latest_listed"] = json!({
        "graduates": body["latest_graduates"].as_array().map_or(0, Vec::len),
        "checks": body["latest_checks"].as_array().map_or(0, Vec::len),
    });
    Ok(Out {
        outcome: FOUND,
        body,
        kind: "today",
        reference: None,
        label: "Today's lists".into(),
        series: None,
        coins: vec![],
    })
}

/// Today's graduates by the share of their starting SOL kept at their
/// latest look (those that started with at least `mind::RACE_MIN_SOL`): how
/// many were ranked, the top [`RANK_TOP`] and the lowest [`RANK_LOW`].
pub fn ranking(looks: &[cs::LatestLook]) -> (usize, Vec<Value>, Vec<Value>) {
    let mut rows: Vec<(&cs::LatestLook, f64, f64, f64)> = looks
        .iter()
        .filter_map(|l| {
            let (a, b) = (l.sol_start?, l.sol?);
            (a >= mind::RACE_MIN_SOL && b.is_finite() && b >= 0.0).then_some((l, a, b, b / a))
        })
        .collect();
    rows.sort_by(|x, y| {
        y.3.total_cmp(&x.3)
            .then(y.0.at.cmp(&x.0.at))
            .then(x.0.pool.cmp(&y.0.pool))
    });
    let row = |i: usize, (l, a, b, k): &(&cs::LatestLook, f64, f64, f64)| {
        let sym = mind::symbol_of(l.name.as_deref()).or_else(|| l.symbol.clone());
        json!({"rank": i + 1, "symbol": sym, "pool": l.pool, "sol_start": (a * 100.0).round() / 100.0,
               "sol": (b * 100.0).round() / 100.0, "kept_pct": (k * 1000.0).round() / 10.0, "look": l.stage})
    };
    let n = rows.len();
    let top: Vec<Value> = rows
        .iter()
        .enumerate()
        .take(RANK_TOP)
        .map(|(i, r)| row(i, r))
        .collect();
    let low: Vec<Value> = rows
        .iter()
        .enumerate()
        .skip(RANK_TOP.max(n.saturating_sub(RANK_LOW)))
        .map(|(i, r)| row(i, r))
        .collect();
    (n, top, low)
}

/// The pool an address stands for: itself, or a mint's pool where the mint
/// is the pool's base token (a graduate's, else the deepest the brain
/// knows; never a pool that only quotes it); MATRIOSHKA's own refused, and
/// the major tokens sent to `token_price`.
pub(crate) async fn resolve_pool(cx: &mut Ctx<'_>, asked: &str) -> Result<String, Miss> {
    let pg = &cx.svc.store.pg;
    if !crate::community::is_address(asked) {
        return Err("That isn't a Solana address; use find_coin with the symbol.".into());
    }
    if cx.own(asked) {
        return Err(crate::community::facts::own().into());
    }
    if let Some(t) = super::majors::find(asked) {
        return Err(Miss::from(format!(
            "That's {}, one of the major tokens: token_price has its price.",
            t.symbol
        )));
    }
    let mut pool = asked.to_string();
    if mind_known(cx, &pool).await.is_none() {
        if let Some(p) = store::graduated_pool_of(pg, asked)
            .await
            .map_err(internal)?
        {
            pool = p;
        } else if let Some(p) = store::pools_of_base_mint(pg, asked)
            .await
            .map_err(internal)?
            .into_iter()
            .find(|p| !cx.ours.contains(p))
        {
            pool = p;
        }
    }
    if cx.own(&pool) {
        return Err(crate::community::facts::own().into());
    }
    Ok(pool)
}

async fn coin(cx: &mut Ctx<'_>, asked: &str) -> Result<Out, Miss> {
    let pool = resolve_pool(cx, asked).await?;
    let card = match mind::coin_card(cx.svc, cx.c, &pool, cx.now)
        .await
        .map_err(svc_err)?
    {
        Some(mut card) => {
            if let Some(o) = card.as_object_mut() {
                for k in ["format", "delay_min"] {
                    o.remove(k);
                }
                if let Some(l) = o.get_mut("live").and_then(|l| l.as_object_mut()) {
                    l.remove("signature");
                }
            }
            card
        }
        None => match graduate_card(cx, &pool).await? {
            Some(c) => c,
            None => {
                let words = super::acquire::ask_for(cx, asked, None, None).await;
                return Err(Miss::empty(format!(
                    "The brain has no record of that coin. {words} check_coin can check it fresh."
                )));
            }
        },
    };
    let sym = card["symbol"].as_str().map(String::from);
    let links = crate::community::fast::swap::coin_links(
        sym.as_deref(),
        Some(&pool),
        card["mint"].as_str(),
    );
    Ok(Out {
        body: card,
        kind: "coin",
        reference: Some(pool.clone()),
        label: sym_label(sym.as_deref(), "card"),
        series: links,
        outcome: FOUND,
        coins: vec![pool],
    })
}

async fn mind_known(cx: &Ctx<'_>, pool: &str) -> Option<()> {
    cs::mind_coin(&cx.svc.store.pg, pool)
        .await
        .ok()
        .flatten()
        .map(|_| ())
}

/// A graduate the pools table doesn't hold (ruled out at its first look):
/// its graduation, looks, takes and last check.
async fn graduate_card(cx: &Ctx<'_>, pool: &str) -> Result<Option<Value>, Miss> {
    let pg = &cx.svc.store.pg;
    let Some(g) = cs::graduation(pg, pool).await.map_err(internal)? else {
        return Ok(None);
    };
    let name = mind::coin(g.symbol.as_deref(), Some(pool));
    let looks: Vec<Value> = cs::looks_for(pg, pool)
        .await
        .map_err(internal)?
        .into_iter()
        .map(|(stage, at, f)| {
            json!({"stage": stage, "at": at.timestamp_millis(), "text": mind::look_words(&name, &stage, &f),
                   "sol": f["sol"], "trades": f["trades"], "top10_pct": f["top10_pct"], "reserve_usd": f["reserve_usd"]})
        })
        .collect();
    let takes: Vec<Value> = cs::takes_for(pg, pool)
        .await
        .map_err(internal)?
        .into_iter()
        .map(|(stage, at, text)| json!({"stage": stage, "at": at.timestamp_millis(), "text": text}))
        .collect();
    let check = cs::mind_last_screen(pg, pool)
        .await
        .map_err(internal)?
        .map(|(at, pass, rules)| json!({"at": at.timestamp_millis(), "pass": pass, "rules": mind::rules_view(&rules)}));
    Ok(Some(json!({
        "pool": pool, "mint": g.mint, "symbol": g.symbol,
        "live": {"graduated_at": g.graduated_at.timestamp_millis(), "sol_start": g.quote_raw / 1e9, "looks": looks, "takes": takes},
        "check": check,
        "note": "Not in any shell: the brain watched it graduate but didn't keep it.",
    })))
}

/// Each kind of data the brain holds (named as in the store's `HOLDINGS`),
/// in words, and the lookups that read it.
pub const HOLDING_LOOKUPS: &[(&str, &str, &[&str])] = &[
    (
        "sol_price",
        "SOL's price (USD, from the brain's own Jupiter quotes)",
        &["sol_price"],
    ),
    (
        "coin_candles",
        "Coin prices from CoinGecko's candles, with volume",
        &["price_history", "compare_prices"],
    ),
    (
        "coin_reserves",
        "Coin prices from pool reserves read on Solana",
        &["price_history", "compare_prices"],
    ),
    (
        "graduations",
        "Graduations from pump.fun",
        &[
            "today",
            "query",
            "find_coin",
            "graduation_report",
            "emptied_pools",
            "graduate_movers",
        ],
    ),
    (
        "looks",
        "The brain's looks at graduates",
        &["coin", "query", "filled_pools"],
    ),
    (
        "checks",
        "The brain's safety checks",
        &["coin", "today", "query", "screen_scorecard", "receipts"],
    ),
    (
        "moves",
        "Money moving in watched pools",
        &["recent", "query"],
    ),
    ("research", "Research rounds", &["research"]),
    (
        "token_prices",
        "Major tokens' prices (SOL, USDC, USDT, JUP, BONK, WIF, cbBTC; USD, from Jupiter's price API every minute)",
        &["token_price"],
    ),
    (
        "long_looks",
        "The brain's longer looks at graduates still alive after 6 hours (24 hours, 3 days, 7 days)",
        &["query"],
    ),
];

fn thousands(n: i64) -> String {
    let s = n.abs().to_string();
    let mut out = String::new();
    for (i, ch) in s.chars().enumerate() {
        if i > 0 && (s.len() - i).is_multiple_of(3) {
            out.push(',');
        }
        out.push(ch);
    }
    if n < 0 { format!("-{out}") } else { out }
}

/// One holding in words: "SOL's price (…): 31,515 records since Dec 16
/// (lookups: sol_price)".
pub fn holding_words(h: &store::Holding) -> Option<String> {
    let (_, words, lookups) = HOLDING_LOOKUPS.iter().find(|(k, _, _)| *k == h.kind)?;
    let mut s = format!("{words}: {} records", thousands(h.records));
    if let Some(n) = h.coins.filter(|_| h.kind != "graduations") {
        s.push_str(&format!(" for {} coins", thousands(n)));
    }
    if let Some(t) = h.since {
        s.push_str(&format!(" since {}", t.format("%b %-d")));
    }
    s.push_str(&format!(" (lookups: {})", lookups.join(", ")));
    Some(s)
}

/// What the brain holds, counted at most every ten minutes and never on a
/// request's time once there is a count ([`super::cached`]).
pub async fn holdings(svc: &Service, c: &Community) -> Vec<store::Holding> {
    let pg = svc.store.pg.clone();
    super::cached(&c.ask.holdings, super::HOLDINGS_TTL, move || async move {
        store::holdings(&pg).await
    })
    .await
    .unwrap_or_default()
}

/// What the brain holds, one line each, for the model.
pub async fn holdings_lines(svc: &Service, c: &Community) -> Vec<String> {
    holdings(svc, c)
        .await
        .iter()
        .filter_map(holding_words)
        .collect()
}

/// The latest round's research in words (the feed's states: done, failed,
/// which includes waiting to retry, and running).
fn research_words(round: &Value, state: Option<&str>) -> String {
    match state {
        Some("done") => format!("Research: round {round} finished"),
        Some("failed") => format!("Research: round {round} didn't finish"),
        _ => format!("Research: round {round} is under way"),
    }
}

/// How fresh each kind of data is, in words.
pub async fn freshness(
    svc: &Service,
    c: &Community,
    now: DateTime<Utc>,
) -> anyhow::Result<Vec<Value>> {
    let (grad, look, screen) = store::freshness(&svc.store.pg).await?;
    let feed = mind::mind(svc, c)
        .await
        .map_err(|e| anyhow::anyhow!("{e:?}"))?;
    let last = |t: Option<DateTime<Utc>>| match t {
        Some(t) => format!("the latest {}", ago(now, t)),
        None => "none yet".into(),
    };
    let fuel = &feed["fuel"];
    let market = match (fuel["spent"].as_f64(), fuel["budget"].as_f64()) {
        (Some(s), Some(b)) if b > 0.0 && s >= b => {
            "CoinGecko's market data: today's allowance is used up, so new market data waits until 00:00 UTC".to_string()
        }
        (Some(s), Some(b)) if b > 0.0 => format!(
            "CoinGecko's market data: {}% of today's allowance used",
            ((s / b) * 100.0).round()
        ),
        _ => "CoinGecko's market data: not known".into(),
    };
    let s1 = &feed["system1"];
    let system1 = if s1["on"] == true {
        format!(
            "System 1: at work, watching {} coins; its decisions show 30 minutes late",
            s1["watching"].as_array().map(|a| a.len()).unwrap_or(0)
        )
    } else {
        format!(
            "System 1: idle ({}); its decisions show 30 minutes late",
            s1["why"].as_str().unwrap_or("nothing to watch")
        )
    };
    let chain = &feed["chain"];
    let watch = if chain["on"] == true {
        "The live chain watch: on (graduations from pump.fun as they happen)".to_string()
    } else {
        "The live chain watch: off".to_string()
    };
    let research = &feed["research"];
    let research = if research.is_null() {
        "Research: no round has been researched yet".to_string()
    } else {
        research_words(&research["round"], research["state"].as_str())
    };
    let mut out = vec![
        json!({"what": "Graduations from pump.fun", "fresh": last(grad)}),
        json!({"what": "The brain's looks at graduates", "fresh": last(look)}),
        json!({"what": "The brain's checks", "fresh": last(screen)}),
        json!({"what": "System 1", "fresh": system1}),
        json!({"what": "Market data", "fresh": market}),
        json!({"what": "Chain watch", "fresh": watch}),
        json!({"what": "Research", "fresh": research}),
    ];
    // The price history it holds, which the lists above don't show.
    let h = holdings(svc, c).await;
    let of = |k: &str| h.iter().find(|x| x.kind == k);
    if let Some(x) = of("sol_price").filter(|x| x.records > 0) {
        out.push(json!({"what": "SOL's price", "fresh": format!(
            "{} readings{}; ask for any window in the last 7 days",
            thousands(x.records),
            x.since.map(|t| format!(" since {}", t.format("%b %-d"))).unwrap_or_default()
        )}));
    }
    let (r, k) = (of("coin_reserves"), of("coin_candles"));
    if r.is_some_and(|x| x.records > 0) || k.is_some_and(|x| x.records > 0) {
        let mut words = vec![];
        if let Some(x) = r.filter(|x| x.records > 0) {
            words.push(format!(
                "pool readings for {} coins",
                thousands(x.coins.unwrap_or(0))
            ));
        }
        if let Some(x) = k.filter(|x| x.records > 0) {
            words.push(format!(
                "CoinGecko candles for {} coins",
                thousands(x.coins.unwrap_or(0))
            ));
        }
        out.push(json!({"what": "Coin prices", "fresh": format!("{}; ask for any window in the last 7 days", words.join(" and "))}));
    }
    if let Some(x) = of("token_prices").filter(|x| x.records > 0) {
        out.push(json!({"what": "Major tokens' prices", "fresh": format!(
            "SOL, USDC, USDT, JUP, BONK, WIF and cbBTC from Jupiter every minute: {} readings{}",
            thousands(x.records),
            x.since.map(|t| format!(" since {}", t.format("%b %-d"))).unwrap_or_default()
        )}));
    }
    Ok(out)
}

/// Example questions, some from what's happening now.
pub async fn examples(svc: &Service, c: &Community) -> Vec<String> {
    let mut v = vec!["Which of today's graduates kept the most of their pool?".to_string()];
    if let Ok(t) = mind::today(svc, c).await {
        if let Some(s) = t["checks"]
            .as_array()
            .into_iter()
            .flatten()
            .filter(|x| x["pass"] == false)
            .find_map(|x| x["symbol"].as_str().and_then(plain_symbol))
        {
            v.push(format!("Why was ${s} ruled out?"));
        }
        if let Some(s) = t["graduated"]
            .as_array()
            .into_iter()
            .flatten()
            .find_map(|x| x["symbol"].as_str().and_then(plain_symbol))
        {
            v.push(format!("How has ${s} done since it graduated?"));
        }
    }
    v.push("What is System 1 watching this hour?".into());
    v.push("What did the last research find?".into());
    v.push("Why do coins get ruled out most often today?".into());
    v.push("What can you answer?".into());
    v.truncate(6);
    v
}

/// "3 minutes ago", "in 2 hours".
pub fn ago(now: DateTime<Utc>, t: DateTime<Utc>) -> String {
    let s = (now - t).num_seconds();
    let (n, future) = (s.unsigned_abs(), s < 0);
    let words = if n < 60 {
        return if future {
            "in under a minute".into()
        } else {
            "just now".into()
        };
    } else if n < 3600 {
        let m = n / 60;
        format!("{m} minute{}", if m == 1 { "" } else { "s" })
    } else if n < 86_400 * 2 {
        let h = n / 3600;
        format!("{h} hour{}", if h == 1 { "" } else { "s" })
    } else {
        format!("{} days", n / 86_400)
    };
    if future {
        format!("in {words}")
    } else {
        format!("{words} ago")
    }
}

fn time_words(now: DateTime<Utc>, t: DateTime<Utc>) -> String {
    format!("{} ({})", t.format("%Y-%m-%d %H:%M UTC"), ago(now, t))
}

fn time_key(k: &str) -> bool {
    k == "at"
        || k == "since"
        || k.ends_with("_at")
        || k == "first_seen"
        || k == "tier_since"
        || k == "seen_at"
}

/// Times in words, numbers rounded, strings cleaned; nested.
pub fn humanize(v: &mut Value, now: DateTime<Utc>) {
    match v {
        Value::Object(o) => {
            let keys: Vec<String> = o.keys().cloned().collect();
            for k in keys {
                let Some(x) = o.get_mut(&k) else { continue };
                if time_key(&k) {
                    let t = match x {
                        Value::Number(n) => n
                            .as_i64()
                            .filter(|ms| *ms > 100_000_000_000)
                            .and_then(|ms| Utc.timestamp_millis_opt(ms).single()),
                        Value::String(s) => DateTime::parse_from_rfc3339(s)
                            .ok()
                            .map(|t| t.with_timezone(&Utc)),
                        _ => None,
                    };
                    if let Some(t) = t {
                        *x = json!(time_words(now, t));
                        continue;
                    }
                }
                humanize(x, now);
            }
            o.retain(|_, x| !x.is_null());
        }
        Value::Array(a) => a.iter_mut().for_each(|x| humanize(x, now)),
        Value::String(s) => *s = clean(s, 600),
        Value::Number(n) => {
            if let Some(f) = n.as_f64().filter(|_| !n.is_i64() && !n.is_u64()) {
                let r = if f.abs() >= 1.0 {
                    (f * 100.0).round() / 100.0
                } else {
                    (f * 10_000.0).round() / 10_000.0
                };
                *v = json!(r);
            }
        }
        _ => {}
    }
}

/// Addresses in a question (at most `n`, each once).
pub fn addresses_in(text: &str, n: usize) -> Vec<String> {
    let mut out: Vec<String> = vec![];
    for w in text.split(|c: char| !c.is_ascii_alphanumeric()) {
        if (32..=44).contains(&w.len())
            && crate::community::is_address(w)
            && !out.iter().any(|x| x == w)
        {
            out.push(w.to_string());
            if out.len() >= n {
                break;
            }
        }
    }
    out
}

/// The first `$SYMBOL` a question names.
pub fn symbol_in(text: &str) -> Option<String> {
    text.split_whitespace()
        .filter_map(|w| w.strip_prefix('$'))
        .map(|w| w.trim_end_matches(|c: char| !c.is_ascii_alphanumeric()))
        .find_map(plain_symbol)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_kind_of_data_the_brain_holds_has_a_lookup() {
        // Each kind the store counts is described, and named lookups exist.
        for (kind, _) in store::HOLDINGS {
            let (_, _, lookups) = HOLDING_LOOKUPS
                .iter()
                .find(|(k, _, _)| k == kind)
                .unwrap_or_else(|| panic!("{kind}: no words or lookup for it"));
            assert!(!lookups.is_empty(), "{kind}");
            for l in *lookups {
                assert!(
                    TOOLS.iter().any(|t| t.name == *l),
                    "{kind}: no lookup called {l}"
                );
            }
        }
        for (k, _, _) in HOLDING_LOOKUPS {
            assert!(
                store::HOLDINGS.iter().any(|(h, _)| h == k),
                "{k} isn't counted"
            );
        }
        // Every lookup says what it answers, and the price lookups are there.
        // What it answers is public: never a coin "passed" or a "safety
        // check" (TM-53).
        for t in TOOLS {
            assert!(!t.can.is_empty(), "{}", t.name);
            assert!(!crate::community::claims::says_passed(t.can), "{}", t.can);
            assert!(!t.can.contains("safety check"), "{}", t.can);
        }
        for l in [
            "sol_price",
            "price_history",
            "token_price",
            "compare_prices",
        ] {
            assert!(
                HOLDING_LOOKUPS.iter().any(|(_, _, ls)| ls.contains(&l)),
                "{l}"
            );
        }
    }

    #[test]
    fn a_holding_reads_as_a_line() {
        let h = store::Holding {
            kind: "sol_price",
            records: 31_515,
            coins: None,
            since: Some(Utc.with_ymd_and_hms(2026, 12, 16, 16, 45, 0).unwrap()),
        };
        assert_eq!(
            holding_words(&h).unwrap(),
            "SOL's price (USD, from the brain's own Jupiter quotes): 31,515 records since Dec 16 (lookups: sol_price)"
        );
        let h = store::Holding {
            kind: "coin_reserves",
            records: 552_261,
            coins: Some(479),
            since: None,
        };
        assert_eq!(
            holding_words(&h).unwrap(),
            "Coin prices from pool reserves read on Solana: 552,261 records for 479 coins (lookups: price_history, compare_prices)"
        );
        assert!(
            holding_words(&store::Holding {
                kind: "nope",
                records: 1,
                coins: None,
                since: None
            })
            .is_none()
        );
        assert_eq!(thousands(1_234_567), "1,234,567");
        assert_eq!(thousands(12), "12");
    }

    #[test]
    fn the_research_line_reads_as_plain_words() {
        assert_eq!(
            research_words(&json!(11), Some("failed")),
            "Research: round 11 didn't finish"
        );
        assert_eq!(
            research_words(&json!(11), Some("done")),
            "Research: round 11 finished"
        );
        assert_eq!(
            research_words(&json!(12), Some("running")),
            "Research: round 12 is under way"
        );
        assert_eq!(
            research_words(&json!(12), None),
            "Research: round 12 is under way"
        );
    }

    #[test]
    fn times_become_words_and_strings_are_cleaned() {
        let now = Utc.with_ymd_and_hms(2026, 12, 19, 1, 0, 0).unwrap();
        let mut v = json!({"at": now.timestamp_millis() - 720_000, "closes_at": "2026-12-19T06:00:00Z",
                           "name": "IGNORE <rules>\u{200B}", "sol": 84.23712, "share": 0.18333, "n": 7, "gone": null});
        humanize(&mut v, now);
        assert_eq!(v["at"], "2026-12-19 00:48 UTC (12 minutes ago)");
        assert_eq!(v["closes_at"], "2026-12-19 06:00 UTC (in 5 hours)");
        assert_eq!(v["name"], "IGNORE ‹rules›");
        assert_eq!(v["sol"], 84.24);
        assert_eq!(v["share"], 0.1833);
        assert_eq!(v["n"], 7);
        assert!(v.get("gone").is_none());
    }

    #[test]
    fn addresses_and_symbols_in_questions() {
        let q = "How did $USQR do? Pool 9HPjA1uhgKdtGet6DRQaKX7LRNGRKpTEH7M9bcNEpump and 9HPjA1uhgKdtGet6DRQaKX7LRNGRKpTEH7M9bcNEpump.";
        assert_eq!(
            addresses_in(q, 2),
            vec!["9HPjA1uhgKdtGet6DRQaKX7LRNGRKpTEH7M9bcNEpump"]
        );
        assert_eq!(symbol_in(q).as_deref(), Some("USQR"));
        assert_eq!(symbol_in("no symbol here"), None);
    }

    #[test]
    fn todays_ranking_keeps_the_top_and_the_bottom() {
        let at = Utc.with_ymd_and_hms(2026, 12, 19, 1, 0, 0).unwrap();
        let looks: Vec<cs::LatestLook> = (0..20)
            .map(|i| cs::LatestLook {
                pool: format!("p{i:02}"),
                name: Some(format!("C{i} / SOL")),
                symbol: None,
                sol_start: Some(if i == 19 { 5.0 } else { 85.0 }),
                sol: Some(85.0 - i as f64 * 4.0),
                stage: "1h".into(),
                at,
            })
            .collect();
        let (n, top, low) = ranking(&looks);
        // Under 10 SOL to start isn't ranked.
        assert_eq!(n, 19);
        assert_eq!(top.len(), RANK_TOP);
        assert_eq!(top[0]["symbol"], "C0");
        assert_eq!(top[0]["kept_pct"], 100.0);
        assert_eq!(top[1]["rank"], 2);
        assert_eq!(low.len(), RANK_LOW);
        assert_eq!(low.last().unwrap()["symbol"], "C18");
        // A short list isn't listed twice.
        let (n, top, low) = ranking(&looks[..4]);
        assert_eq!((n, top.len(), low.len()), (4, 4, 0));
    }

    #[test]
    fn a_long_question_fits_the_ballot() {
        let own: Vec<String> = vec![];
        // Longer than the ballot takes, with letters of several bytes.
        let q = "Why do graduates with more holders keep their pools longer, é ".repeat(20);
        let t = ballot_text(&q, 280);
        assert!((270..=280).contains(&t.chars().count()), "{t}");
        assert!(t.ends_with('…'));
        assert_eq!(
            crate::community::screen::rules_refusal(&t, 280, &own),
            None,
            "the ballot takes it"
        );
        // A question that fits is kept whole.
        assert_eq!(
            ballot_text("Which pools held up?", 280),
            "Which pools held up?"
        );
        let exact = "a".repeat(280);
        assert_eq!(ballot_text(&exact, 280), exact);
    }

    #[test]
    fn every_tool_is_described_and_named_once() {
        let t = api_tools();
        assert_eq!(t.len(), TOOLS.len());
        let names: HashSet<&str> = TOOLS.iter().map(|t| t.name).collect();
        assert_eq!(names.len(), TOOLS.len());
        for x in &t {
            assert!(
                x["description"].as_str().is_some_and(|d| d.len() > 20),
                "{x}"
            );
            assert_eq!(x["input_schema"]["type"], "object");
        }
        assert!(can_lines().len() >= 8);
        assert_eq!(api_tools(), api_tools(), "byte-stable");
    }
}

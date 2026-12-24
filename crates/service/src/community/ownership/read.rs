//! The engine's reads: what `model` is built from, read from Solana through
//! the chain watch's reader (every call inside its daily credits) and the
//! ownership map's own allowance (`community.ownership.daily_credits`,
//! counted as `ownership.credits`), within a read budget per document.
//!
//! 1. The mint, its pump.fun bonding curve and its canonical PumpSwap pool
//!    (one `getMultipleAccounts`): the token program, supply, decimals and
//!    the curve's creator (only an initialized mint's layout: a token
//!    account or multisig isn't a token).
//! 2. The holders: every token account of the mint, owner and amount only
//!    (Helius's paginated `getProgramAccountsV2`, a memcmp on the mint and a
//!    40-byte slice, 1 credit per page of [`ENUM_LIMIT`], at most
//!    [`ENUM_PAGES`] pages); else (off, refused, or more accounts than that)
//!    the 20 largest (`getTokenLargestAccounts`) and their owners (one
//!    `getMultipleAccounts`). The slot is the answer's context, else
//!    `getSlot` right after (a map is never at slot 0).
//! 3. The [`CLASSIFY`] largest owners' own accounts (one call, no data):
//!    which program owns each, for the labels (the build fails without
//!    them: pools would count as people).
//! 4. Each traced holder (the largest first, `depth` of them, within the
//!    budget): its token account's signatures and the oldest transaction
//!    (how it got the coin, who paid), and its wallet's signatures and the
//!    oldest transaction (its first SOL: the funder; kept per wallet, so a
//!    wallet seen before costs nothing).
//! 5. Transactions two or more traced holders' accounts share (at most
//!    [`MAX_SHARED`]): transfers between them, buys in one transaction.
//!
//! Every answer that proves something (the holder lists, the owners, every
//! transaction) is kept as evidence, and so is every signature list that
//! decides a published state or figure: a third wallet's check (its count
//! and span), a holder's `busy` or `none`. A signature list that only found
//! a transaction read and kept isn't. A refresh cites the evidence of the
//! traces, shared transactions and third wallets it reuses.

use std::collections::{BTreeMap, HashMap, HashSet};

use base64::Engine;
use chrono::{DateTime, Duration, TimeZone, Utc};
use futures_util::future::join_all;
use mb_perceive::solana::meter::rpc_credits;
use mb_perceive::solana::read_u64;
use mb_perceive::solana::rpc::RawResponse;
use mb_store::community_ownership::{self as store, Funder};
use serde_json::{Value, json};

use super::labels::{self, OwnerAccount};
use super::model::{self, Acquired, Creator, Funding, Holder, How, Inputs, Shared, Trace};
use crate::Service;
use crate::community::ask::origins::{funder_in, tx_of};
use crate::community::graduations::hex;
use crate::community::live::{self, ReadError, Reader};
use crate::community::{check, facts};

/// Token accounts per enumeration page.
pub const ENUM_LIMIT: usize = 5000;
/// Pages read at most (beyond them, only the 20 largest are listed).
pub const ENUM_PAGES: usize = 4;
/// Owners whose own accounts are read for labels.
pub const CLASSIFY: usize = 100;
/// Signatures per list (the RPC's most): a longer history is `busy`.
pub const SIG_LIMIT: usize = 1000;
/// Shared transactions read at most.
pub const MAX_SHARED: usize = 8;
/// Calls made at once.
pub const AT_ONCE: usize = 8;
/// A `busy` wallet's funding is looked for again after this long.
pub const BUSY_RECHECK_DAYS: i64 = 7;
/// The allowance kind every read counts under.
pub const CREDITS_KIND: &str = "ownership.credits";

/// What to build.
#[derive(Clone, Debug)]
pub struct Plan {
    pub stage: String,
    pub depth: usize,
    /// The most reads the document may make.
    pub max_reads: i64,
    /// List every holder account (else the 20 largest).
    pub enumerate: bool,
    /// The ownership map's own daily credits.
    pub daily_credits: i64,
    /// An earlier document whose traces stand (a refresh): only holders it
    /// didn't trace are read, at most `new_trace` of them.
    pub reuse: Option<Value>,
    pub new_trace: usize,
}

/// Why a document wasn't built.
#[derive(Debug)]
pub enum BuildError {
    /// Solana has no account at the address.
    NotFound,
    /// The address isn't a token's mint.
    NotToken,
    /// The chain watch's credits for the day are spent.
    Paused,
    /// The ownership map's own credits for the day are spent.
    Cap,
    Failed(anyhow::Error),
}

impl std::fmt::Display for BuildError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            BuildError::NotFound => write!(f, "Solana has no account at that address"),
            BuildError::NotToken => write!(f, "that address isn't a token's mint"),
            BuildError::Paused => write!(f, "today's Solana reading allowance is used up"),
            BuildError::Cap => write!(f, "today's allowance for ownership maps is used up"),
            BuildError::Failed(e) => write!(f, "{e}"),
        }
    }
}

impl From<anyhow::Error> for BuildError {
    fn from(e: anyhow::Error) -> Self {
        BuildError::Failed(e)
    }
}

/// A built document and what it cost.
#[derive(Clone, Debug)]
pub struct Built {
    pub doc: Value,
    pub slot: u64,
    pub complete: bool,
    /// Every holder's balance when every account was listed (the document
    /// lists only the largest): what the changes since the snapshot before
    /// are measured against.
    pub balances: Option<HashMap<String, u64>>,
    pub traced: usize,
    pub reads: i32,
    pub credits: i64,
}

/// One read to make: method, params, and what its answer proves (kept as
/// evidence when `Some`).
type Call = (&'static str, Value, Option<&'static str>);

struct Reading<'a> {
    svc: &'a Service,
    r: &'a Reader,
    now: DateTime<Utc>,
    cap: i64,
    reads: i32,
    credits: i64,
    by_method: BTreeMap<&'static str, i64>,
    evidence: Vec<Value>,
}

/// One read's answer: its `result` (`None` when the call failed), its
/// evidence hash when kept, and, when it wasn't, the raw answer (kept later
/// if it turns out to decide something).
struct Got {
    v: Option<Value>,
    kept: Option<String>,
    raw: Option<(&'static str, Value, RawResponse)>,
}

impl Reading<'_> {
    /// Makes `calls` at once (after taking their credits from the day's
    /// allowance): each answer (see [`Got`]).
    async fn many(&mut self, calls: Vec<Call>) -> Result<Vec<Got>, BuildError> {
        let mut out = vec![];
        for chunk in calls.chunks(AT_ONCE) {
            let credits: i64 = chunk.iter().map(|(m, _, _)| rpc_credits(m) as i64).sum();
            match mb_store::community_narratives::outside_spend(
                &self.svc.store.pg,
                self.now.date_naive(),
                CREDITS_KIND,
                credits,
                self.cap,
            )
            .await?
            {
                Some(_) => {}
                None => return Err(BuildError::Cap),
            }
            let (r, now) = (self.r, self.now);
            let answers = join_all(
                chunk
                    .iter()
                    .map(|(m, p, _)| async move { r.call(m, p.clone(), now).await }),
            )
            .await;
            for ((m, p, what), res) in chunk.iter().zip(answers) {
                self.reads += 1;
                self.credits += rpc_credits(m) as i64;
                *self.by_method.entry(m).or_default() += 1;
                match res {
                    Ok(x) => {
                        // Kept one at a time: two answers alike (the same
                        // content, so the same hash) kept at once would race
                        // for one file, and one would go uncited.
                        let kept = match what {
                            Some(w) => {
                                let h = live::keep(self.svc, m, p, &x, now).await.map(|h| hex(&h));
                                if let Some(h) = &h {
                                    self.evidence.push(json!({"hash": h, "what": w}));
                                }
                                h
                            }
                            None => None,
                        };
                        out.push(Got {
                            v: Some(x.result.clone()),
                            raw: what.is_none().then(|| (*m, p.clone(), x)),
                            kept,
                        });
                    }
                    Err(ReadError::Paused) => return Err(BuildError::Paused),
                    Err(ReadError::Failed(e)) => {
                        tracing::debug!(method = m, error = %e, "ownership: a read failed");
                        out.push(Got {
                            v: None,
                            kept: None,
                            raw: None,
                        });
                    }
                }
            }
        }
        Ok(out)
    }

    async fn one(&mut self, call: Call) -> Result<Option<Value>, BuildError> {
        Ok(self.many(vec![call]).await?.pop().and_then(|g| g.v))
    }

    /// Keeps an answer read without keeping it, now that it decides
    /// something (`what`), and cites it: its evidence hash.
    async fn keep(&mut self, g: &Got, what: &'static str) -> Option<String> {
        if g.kept.is_some() {
            return g.kept.clone();
        }
        let (m, p, raw) = g.raw.as_ref()?;
        let h = hex(&live::keep(self.svc, m, p, raw, self.now).await?);
        self.evidence.push(json!({"hash": h, "what": what}));
        Some(h)
    }

    /// Cites an answer kept before (by an earlier map or read).
    fn cite(&mut self, hash: &str, what: &str) {
        if !self.evidence.iter().any(|e| e["hash"] == hash) {
            self.evidence.push(json!({"hash": hash, "what": what}));
        }
    }
}

/// What a kept signature list shows.
const ACQ_BUSY: &str = "a holder's token account's signatures (more than 1,000: its first transaction can't be reached)";
const ACQ_NONE: &str = "a holder's token account's signatures (no successful transaction)";
const FUND_BUSY: &str =
    "a holder's wallet's signatures (more than 1,000: its first funding can't be reached)";
const FUND_NONE: &str = "a holder's wallet's signatures (no successful transaction)";
const VIA: &str = "a third wallet's latest signatures (does it act for many people?)";

fn tx_params(sig: &str) -> Value {
    json!([sig, {"encoding": "json", "maxSupportedTransactionVersion": mb_types::MAX_TX_VERSION, "commitment": "confirmed"}])
}

fn sigs_params(address: &str) -> Value {
    json!([address, {"limit": SIG_LIMIT, "commitment": "confirmed"}])
}

fn b64(v: &Value) -> Option<Vec<u8>> {
    base64::engine::general_purpose::STANDARD
        .decode(v["data"][0].as_str()?)
        .ok()
}

/// A mint account's data is this long (Token-2022 mints with extensions
/// are longer: the base padded to [`ACCOUNT_LEN`], then the account type).
pub const MINT_LEN: usize = 82;
/// A token account's length, where Token-2022 keeps its account type byte.
pub const ACCOUNT_LEN: usize = 165;
/// A multisig account's length (never a mint's, in either program).
pub const MULTISIG_LEN: usize = 355;
/// Token-2022's account type byte for a mint.
const ACCOUNT_TYPE_MINT: u8 = 1;

/// The supply and decimals of a mint account owned by `program`, or `None`
/// when the account isn't an initialized mint (a token account, a multisig,
/// an uninitialized mint): classic mints are [`MINT_LEN`] bytes; Token-2022
/// mints are too, or longer with extensions and the account type byte at
/// [`ACCOUNT_LEN`] saying mint. Supply is the u64 at byte 36, decimals byte
/// 44, `is_initialized` byte 45.
pub fn mint_fields(data: &[u8], program: &str) -> Option<(u64, u8)> {
    let layout = match program {
        crate::community::TOKEN_CLASSIC => data.len() == MINT_LEN,
        crate::community::TOKEN_2022 => {
            data.len() == MINT_LEN
                || (data.len() > ACCOUNT_LEN
                    && data.len() != MULTISIG_LEN
                    && data[ACCOUNT_LEN] == ACCOUNT_TYPE_MINT)
        }
        _ => false,
    };
    if !layout || data.get(45) != Some(&1) {
        return None;
    }
    Some((read_u64(data, 36)?, *data.get(44)?))
}

/// Whether a `getTransaction` answer is a transaction that can be read (not
/// `null` for one the node no longer has, nor something that doesn't decode).
fn readable(v: &Value) -> bool {
    v.is_object() && v["meta"].is_object() && v["transaction"].is_object()
}

/// Owner and amount from a token account's 40 bytes from offset 32 (the
/// slice the reads ask for; Token and Token-2022 lay them out alike).
pub fn owner_amount(slice: &[u8]) -> Option<(String, u64)> {
    let owner = bs58::encode(slice.get(0..32)?).into_string();
    Some((owner, read_u64(slice, 32)?))
}

/// Token accounts read: (account, owner, amount).
pub type Accounts = Vec<(String, String, u64)>;

/// The token accounts in a `getProgramAccountsV2` answer (with or without
/// its context): (account, owner, amount), the context's slot, and the next
/// page's key.
pub fn enumerated(result: &Value) -> (Accounts, Option<u64>, Option<String>) {
    let body = if result["value"].is_object() {
        &result["value"]
    } else {
        result
    };
    let accounts = body["accounts"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|a| {
            let (owner, amount) = owner_amount(&b64(&a["account"])?)?;
            Some((a["pubkey"].as_str()?.to_string(), owner, amount))
        })
        .collect();
    (
        accounts,
        result["context"]["slot"].as_u64(),
        body["paginationKey"].as_str().map(String::from),
    )
}

/// Owners with their accounts added up.
pub fn aggregate(accounts: &[(String, String, u64)]) -> Vec<Holder> {
    let mut by: BTreeMap<&str, Vec<(&str, u64)>> = BTreeMap::new();
    for (a, o, n) in accounts {
        if *n > 0 {
            by.entry(o.as_str()).or_default().push((a.as_str(), *n));
        }
    }
    by.into_iter()
        .map(|(o, mut accts)| {
            accts.sort_by(|a, b| b.1.cmp(&a.1).then(a.0.cmp(b.0)));
            Holder {
                wallet: o.to_string(),
                amount: accts.iter().map(|(_, n)| *n).sum(),
                accounts: accts.iter().map(|(a, _)| a.to_string()).collect(),
                label: None,
            }
        })
        .collect()
}

/// The oldest successful signature in a list (newest first, as the RPC
/// answers): (signature, slot, time); `Err(true)` when the list is full (a
/// longer history), `Err(false)` when it has none.
pub fn oldest(sigs: &Value) -> Result<(String, u64, i64), bool> {
    let a = sigs.as_array().map(Vec::as_slice).unwrap_or(&[]);
    if a.len() >= SIG_LIMIT {
        return Err(true);
    }
    a.iter()
        .rev()
        .find(|s| s["err"].is_null())
        .and_then(|s| {
            Some((
                s["signature"].as_str()?.to_string(),
                s["slot"].as_u64().unwrap_or(0),
                s["blockTime"].as_i64().unwrap_or(0),
            ))
        })
        .ok_or(false)
}

/// Whether an address is a program's (off the ed25519 curve: no key signs
/// for it) or one of `known` (the curve, the pool, labelled holders).
fn programish(a: &str, known: &HashSet<String>) -> bool {
    known.contains(a)
        || a.parse::<solana_address::Address>()
            .is_ok_and(|x| !x.is_on_curve())
}

/// How `wallet` got the coin in a transaction (json encoding).
pub fn acquired(v: &Value, mint: &str, wallet: &str, known: &HashSet<String>) -> Option<Acquired> {
    let t = tx_of(v, mint)?;
    let mut losers: Vec<(&String, &i128)> = t
        .tokens
        .iter()
        .filter(|(o, d)| **d < 0 && o.as_str() != wallet)
        .collect();
    losers.sort_by(|a, b| a.1.cmp(b.1).then(a.0.cmp(b.0)));
    let gained = t.tokens.get(wallet).copied().unwrap_or(0) > 0;
    let (how, from) = if !gained {
        (How::Other, None)
    } else if losers.iter().any(|(o, _)| programish(o, known)) {
        (How::Buy, None)
    } else if let Some((o, _)) = losers.first() {
        (How::Transfer, Some((*o).clone()))
    } else {
        (How::Other, None)
    };
    Some(Acquired {
        sig: v["transaction"]["signatures"][0]
            .as_str()
            .map(String::from)
            .unwrap_or_default(),
        slot: t.slot,
        at: t.time,
        how,
        from,
        payer: t.payer,
    })
}

/// A shared transaction's moves of the coin.
pub fn shared(v: &Value, mint: &str, known: &HashSet<String>) -> Option<Shared> {
    let t = tx_of(v, mint)?;
    let mut moves: Vec<(String, i128)> = t.tokens.into_iter().filter(|(_, d)| *d != 0).collect();
    moves.sort();
    let bought = moves.iter().any(|(o, d)| *d < 0 && programish(o, known));
    Some(Shared {
        sig: v["transaction"]["signatures"][0]
            .as_str()
            .map(String::from)
            .unwrap_or_default(),
        slot: t.slot,
        payer: t.payer,
        moves,
        bought,
    })
}

fn at_of(t: i64) -> Option<DateTime<Utc>> {
    Utc.timestamp_opt(t, 0).single()
}

/// What a refresh takes from an earlier document.
#[derive(Debug, Default)]
pub struct Reused {
    /// Its traces, by wallet.
    pub traces: HashMap<String, Trace>,
    pub shared: Vec<Shared>,
    /// The third wallets it found acting for many people, by wallet.
    pub services: HashMap<String, model::ServiceWallet>,
    /// Its evidence for those (traces, shared transactions, third wallets),
    /// to cite again.
    pub evidence: Vec<Value>,
}

/// Traces in an earlier document, by wallet, its shared transactions, the
/// third wallets it found acting for many people and the evidence for them.
pub fn reused(doc: &Value) -> Reused {
    let mut out = HashMap::new();
    for h in doc["holders"]["list"].as_array().into_iter().flatten() {
        if h["traced"] != true {
            continue;
        }
        let Some(w) = h["wallet"].as_str() else {
            continue;
        };
        let f = &h["funding"];
        let a = &h["acquired"];
        let state = |v: &Value| match v["state"].as_str() {
            Some("known") => "known",
            Some("busy") => "busy",
            Some("none") => "none",
            _ => "unread",
        };
        let funding = (f["state"] == "known").then(|| Funding {
            from: f["from"].as_str().unwrap_or("").to_string(),
            sig: f["tx"].as_str().unwrap_or("").to_string(),
            slot: f["slot"].as_u64().unwrap_or(0),
            at: f["at"].as_i64().unwrap_or(0),
        });
        let acquired = (a["state"] == "known").then(|| Acquired {
            sig: a["tx"].as_str().unwrap_or("").to_string(),
            slot: a["slot"].as_u64().unwrap_or(0),
            at: a["at"].as_i64().unwrap_or(0),
            how: match a["how"].as_str() {
                Some("buy") => How::Buy,
                Some("transfer") => How::Transfer,
                _ => How::Other,
            },
            from: a["from"].as_str().map(String::from),
            payer: a["payer"].as_str().unwrap_or("").to_string(),
        });
        out.insert(
            w.to_string(),
            Trace {
                wallet: w.to_string(),
                funding_state: state(f),
                funding,
                acquired_state: state(a),
                acquired,
            },
        );
    }
    let shared = doc["trace"]["shared"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|s| {
            Some(Shared {
                sig: s["tx"].as_str()?.to_string(),
                slot: s["slot"].as_u64().unwrap_or(0),
                payer: s["payer"].as_str().unwrap_or("").to_string(),
                moves: s["moves"]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .filter_map(|m| {
                        Some((
                            m[0].as_str()?.to_string(),
                            m[1].as_str()?.parse::<i128>().ok()?,
                        ))
                    })
                    .collect(),
                bought: s["bought"] == true,
            })
        })
        .collect();
    let services = doc["services"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|s| {
            let w = s["wallet"].as_str()?.to_string();
            Some((
                w.clone(),
                model::ServiceWallet {
                    wallet: w,
                    transactions: s["transactions"].as_u64()? as usize,
                    span_s: s["span_s"].as_i64()?,
                    evidence: s["evidence"].as_str().map(String::from),
                },
            ))
        })
        .collect();
    let stage = doc["stage"].as_str().unwrap_or("earlier");
    let evidence = doc["reads"]["evidence"]
        .as_array()
        .into_iter()
        .flatten()
        .filter(|e| {
            e["what"].as_str().is_some_and(|w| {
                [
                    "a holder's",
                    "a transaction two holders share",
                    "a third wallet's",
                ]
                .iter()
                .any(|p| w.starts_with(p))
            })
        })
        .filter_map(|e| {
            Some(json!({"hash": e["hash"].as_str()?,
                        "what": format!("{} (read for the {stage} map)", e["what"].as_str()?)}))
        })
        .collect();
    Reused {
        traces: out,
        shared,
        services,
        evidence,
    }
}

/// Builds the document for `mint` now (see the module doc).
pub async fn build(
    svc: &Service,
    r: &Reader,
    mint: &str,
    plan: &Plan,
    now: DateTime<Utc>,
) -> Result<Built, BuildError> {
    let pg = &svc.store.pg;
    let mut x = Reading {
        svc,
        r,
        now,
        cap: plan.daily_credits,
        reads: 0,
        credits: 0,
        by_method: BTreeMap::new(),
        evidence: vec![],
    };
    // 1. The mint, its curve and its pool.
    let curve = check::bonding_curve(mint);
    let pool = check::canonical_pool(mint);
    let keys: Vec<&str> = [Some(mint), curve.as_deref(), pool.as_deref()]
        .into_iter()
        .flatten()
        .collect();
    let first = x
        .one((
            "getMultipleAccounts",
            json!([keys, {"encoding": "base64", "commitment": "confirmed"}]),
            Some("the mint, its bonding curve and its pool"),
        ))
        .await?
        .ok_or_else(|| BuildError::Failed(anyhow::anyhow!("the mint couldn't be read")))?;
    let accts = first["value"].as_array().cloned().unwrap_or_default();
    let mint_acc = accts
        .first()
        .filter(|a| !a.is_null())
        .ok_or(BuildError::NotFound)?;
    let token_program = mint_acc["owner"].as_str().unwrap_or("").to_string();
    let mdata = b64(mint_acc).unwrap_or_default();
    // Owned by a token program isn't enough: token accounts and multisigs
    // are too. Only an initialized mint's layout is read.
    let Some((supply, decimals)) = mint_fields(&mdata, &token_program) else {
        return Err(BuildError::NotToken);
    };
    let curve_data = accts
        .get(1)
        .filter(|a| a["owner"] == labels::PUMP_PROGRAM)
        .and_then(b64);
    let curve_live = curve.clone().filter(|_| curve_data.is_some());
    let pool_live = pool.clone().filter(|_| {
        accts
            .get(2)
            .is_some_and(|a| a["owner"] == labels::PUMPSWAP_PROGRAM)
    });
    let creator = match mb_store::community_facts::creator_of(pg, mint).await? {
        Some(c) => Some((c.creator, c.source)),
        None => curve_data
            .as_deref()
            .and_then(facts::creators::curve_creator)
            .map(|w| (w, "curve".to_string())),
    };
    let creator = match creator {
        Some((w, source)) => {
            let coins = mb_store::community_facts::creator_count(pg, &w).await?;
            Some(Creator {
                service: coins as usize >= facts::creators::SERVICE_COINS,
                wallet: w,
                coins,
                source,
            })
        }
        None => None,
    };

    // 2. The holders.
    let mut slot: Option<u64> = None;
    let mut accounts: Vec<(String, String, u64)> = vec![];
    let mut complete = false;
    let mut source = "getTokenLargestAccounts";
    let mut largest: Option<Value> = None;
    if plan.enumerate {
        let mut key: Option<String> = None;
        let mut got = vec![];
        let mut ok = true;
        for page in 0..ENUM_PAGES {
            let mut opts = json!({"encoding": "base64", "limit": ENUM_LIMIT, "withContext": true,
                "commitment": "confirmed",
                "filters": [{"memcmp": {"offset": 0, "bytes": mint}}],
                "dataSlice": {"offset": 32, "length": 40}});
            if let Some(k) = &key {
                opts["paginationKey"] = json!(k);
            }
            let Some(res) = x
                .one((
                    "getProgramAccountsV2",
                    json!([token_program, opts]),
                    Some("every holder account of the coin"),
                ))
                .await?
            else {
                ok = false;
                break;
            };
            let (a, s, next) = enumerated(&res);
            if page == 0 {
                slot = s;
            }
            got.extend(a);
            match next {
                Some(k) => key = Some(k),
                None => {
                    key = None;
                    break;
                }
            }
        }
        if ok && key.is_none() {
            accounts = got;
            complete = true;
            source = "getProgramAccountsV2";
        } else {
            slot = None;
        }
    }
    if !complete {
        let l = x
            .one((
                "getTokenLargestAccounts",
                json!([mint, {"commitment": "confirmed"}]),
                Some("the largest holder accounts"),
            ))
            .await?
            .ok_or_else(|| {
                BuildError::Failed(anyhow::anyhow!("the largest holders couldn't be read"))
            })?;
        slot = l["context"]["slot"].as_u64();
        let list: Vec<String> = l["value"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(|a| a["address"].as_str().map(String::from))
            .collect();
        largest = Some(l["value"].clone());
        if !list.is_empty() {
            let owners = x
                .one((
                    "getMultipleAccounts",
                    json!([list, {"encoding": "base64", "commitment": "confirmed",
                                  "dataSlice": {"offset": 32, "length": 40}}]),
                    Some("the largest holder accounts' owners"),
                ))
                .await?
                .ok_or_else(|| {
                    BuildError::Failed(anyhow::anyhow!("the holders' owners couldn't be read"))
                })?;
            for (a, acc) in list
                .iter()
                .zip(owners["value"].as_array().into_iter().flatten())
            {
                if let Some((o, n)) = b64(acc).as_deref().and_then(owner_amount) {
                    accounts.push((a.clone(), o, n));
                }
            }
        }
    }
    // The slot the holders were read at: the answer's context, else the
    // slot read right after it (never 0: a map at slot 0 would stand for
    // every later build in its band).
    let slot = match slot.filter(|s| *s > 0) {
        Some(s) => s,
        None => x
            .one((
                "getSlot",
                json!([{"commitment": "confirmed"}]),
                Some("the slot the holders were read at"),
            ))
            .await?
            .and_then(|v| v.as_u64())
            .filter(|s| *s > 0)
            .ok_or_else(|| {
                BuildError::Failed(anyhow::anyhow!(
                    "the slot the holders were read at couldn't be read"
                ))
            })?,
    };
    let accounts_listed = accounts.len();
    let mut holders = model::sorted(aggregate(&accounts));

    // 3. Labels: the largest owners' own accounts.
    let owners: Vec<String> = holders
        .iter()
        .take(CLASSIFY)
        .map(|h| h.wallet.clone())
        .collect();
    let mut owner_accts: HashMap<String, OwnerAccount> = HashMap::new();
    if !owners.is_empty() {
        // Without them, pools and lockers would count as people: the build
        // fails (as when the holders' owners can't be read) rather than
        // claim they were classified.
        let failed = || {
            BuildError::Failed(anyhow::anyhow!(
                "the largest holders' own accounts couldn't be read"
            ))
        };
        let res = x
            .one((
                "getMultipleAccounts",
                json!([owners, {"encoding": "base64", "commitment": "confirmed",
                               "dataSlice": {"offset": 0, "length": 0}}]),
                Some("the largest holders' own accounts (for labels)"),
            ))
            .await?
            .ok_or_else(failed)?;
        let values = res["value"]
            .as_array()
            .filter(|v| v.len() == owners.len())
            .ok_or_else(failed)?;
        for (w, a) in owners.iter().zip(values) {
            if let Some(p) = a["owner"].as_str() {
                owner_accts.insert(
                    w.clone(),
                    OwnerAccount {
                        program: p.to_string(),
                        executable: a["executable"] == true,
                    },
                );
            }
        }
    }
    let classified = owners.len();
    for h in &mut holders {
        h.label = labels::label(
            &h.wallet,
            owner_accts.get(&h.wallet),
            curve.as_deref(),
            pool.as_deref(),
        );
    }
    let mut known: HashSet<String> = holders
        .iter()
        .filter(|h| h.label.is_some())
        .map(|h| h.wallet.clone())
        .collect();
    known.extend(curve.iter().cloned());
    known.extend(pool.iter().cloned());

    // 4. Tracing.
    let persons: Vec<&Holder> = holders.iter().filter(|h| h.label.is_none()).collect();
    let wanted = model::to_trace(&persons, plan.depth);
    let Reused {
        traces: mut reuse,
        shared: mut shared_txs,
        services: reused_services,
        evidence: reused_evidence,
    } = plan.reuse.as_ref().map(reused).unwrap_or_default();
    for e in &reused_evidence {
        if let (Some(h), Some(w)) = (e["hash"].as_str(), e["what"].as_str()) {
            x.cite(h, w);
        }
    }
    let mut traces: Vec<Trace> = vec![];
    let mut fresh: Vec<&Holder> = vec![];
    for w in &wanted {
        if let Some(t) = reuse.remove(w) {
            traces.push(t);
        } else if (plan.reuse.is_none() || fresh.len() < plan.new_trace)
            && let Some(h) = persons.iter().find(|h| &h.wallet == w)
        {
            fresh.push(h);
        }
    }
    let fresh_wallets: Vec<String> = fresh.iter().map(|h| h.wallet.clone()).collect();
    let cached = store::funders(pg, &fresh_wallets).await?;
    let usable =
        |f: &Funder| f.state != "busy" || now - f.read_at < Duration::days(BUSY_RECHECK_DAYS);
    let mut left = plan.max_reads - x.reads as i64;
    let mut chosen: Vec<&Holder> = vec![];
    for h in &fresh {
        let need = 2 + if cached.get(&h.wallet).is_some_and(usable) {
            0
        } else {
            2
        };
        if need > left {
            break;
        }
        left -= need;
        chosen.push(h);
    }
    let budget_stopped = chosen.len() < fresh.len();
    // 4a. How each got the coin.
    let ta: Vec<String> = chosen
        .iter()
        .map(|h| h.accounts.first().cloned().unwrap_or_default())
        .collect();
    let lists = x
        .many(
            ta.iter()
                .map(|a| ("getSignaturesForAddress", sigs_params(a), None))
                .collect(),
        )
        .await?;
    let mut acq_state: HashMap<String, &'static str> = HashMap::new();
    let mut acq_sig: Vec<(String, String)> = vec![];
    let mut by_sig: HashMap<String, Vec<String>> = HashMap::new();
    for (h, g) in chosen.iter().zip(&lists) {
        let Some(l) = &g.v else {
            acq_state.insert(h.wallet.clone(), "unread");
            continue;
        };
        for s in l.as_array().into_iter().flatten() {
            if s["err"].is_null()
                && let Some(sig) = s["signature"].as_str()
            {
                by_sig
                    .entry(sig.to_string())
                    .or_default()
                    .push(h.wallet.clone());
            }
        }
        match oldest(l) {
            Ok((sig, _, _)) => acq_sig.push((h.wallet.clone(), sig)),
            // The list alone decides it: kept.
            Err(busy) => {
                x.keep(g, if busy { ACQ_BUSY } else { ACQ_NONE }).await;
                acq_state.insert(h.wallet.clone(), if busy { "busy" } else { "none" });
            }
        }
    }
    let got = x
        .many(
            acq_sig
                .iter()
                .map(|(_, s)| {
                    (
                        "getTransaction",
                        tx_params(s),
                        Some("a holder's first transaction with the coin"),
                    )
                })
                .collect(),
        )
        .await?;
    let mut acq: HashMap<String, Acquired> = HashMap::new();
    let mut read_sigs: HashSet<String> = HashSet::new();
    // The transactions read, by signature: another traced holder's account
    // may show one too (step 5 uses them without reading them again).
    let mut bodies: HashMap<String, Value> = HashMap::new();
    for ((w, s), g) in acq_sig.iter().zip(got) {
        read_sigs.insert(s.clone());
        if let Some(v) = g.v.as_ref().filter(|v| readable(v)) {
            bodies.insert(s.clone(), v.clone());
        }
        match g.v.and_then(|v| acquired(&v, mint, w, &known)) {
            Some(a) => {
                acq.insert(w.clone(), a);
            }
            None => {
                acq_state.insert(w.clone(), "unread");
            }
        }
    }
    // 4b. First SOL.
    let mut funding: HashMap<String, (&'static str, Option<Funding>)> = HashMap::new();
    let mut to_read: Vec<String> = vec![];
    for h in &chosen {
        match cached.get(&h.wallet).filter(|f| usable(f)) {
            Some(f) => {
                if let Some(e) = &f.evidence {
                    x.cite(
                        &hex(e),
                        if f.state == "known" {
                            "a holder's first funding (read before)"
                        } else {
                            "a holder's wallet's signatures (read before)"
                        },
                    );
                }
                let state = match f.state.as_str() {
                    "known" => "known",
                    "busy" => "busy",
                    _ => "none",
                };
                let fund = match (&f.funder, &f.signature) {
                    (Some(from), Some(sig)) if state == "known" => Some(Funding {
                        from: from.clone(),
                        sig: sig.clone(),
                        slot: f.slot.unwrap_or(0) as u64,
                        at: f.funded_at.map_or(0, |t| t.timestamp()),
                    }),
                    _ => None,
                };
                funding.insert(h.wallet.clone(), (state, fund));
            }
            None => to_read.push(h.wallet.clone()),
        }
    }
    let lists = x
        .many(
            to_read
                .iter()
                .map(|w| ("getSignaturesForAddress", sigs_params(w), None))
                .collect(),
        )
        .await?;
    let mut first_tx: Vec<(String, String)> = vec![];
    for (w, g) in to_read.iter().zip(&lists) {
        let Some(l) = &g.v else {
            funding.insert(w.clone(), ("unread", None));
            continue;
        };
        match oldest(l) {
            Ok((sig, _, _)) => first_tx.push((w.clone(), sig)),
            // The list alone decides it: kept, and its hash kept with the
            // wallet's state (cited when the state is used again).
            Err(busy) => {
                let state = if busy { "busy" } else { "none" };
                let ev = x.keep(g, if busy { FUND_BUSY } else { FUND_NONE }).await;
                funding.insert(w.clone(), (state, None));
                store::put_funder(
                    pg,
                    &Funder {
                        wallet: w.clone(),
                        state: state.into(),
                        funder: None,
                        signature: None,
                        slot: None,
                        funded_at: None,
                        evidence: ev.as_deref().and_then(unhex),
                        read_at: now,
                    },
                )
                .await?;
            }
        }
    }
    let got = x
        .many(
            first_tx
                .iter()
                .map(|(_, s)| {
                    (
                        "getTransaction",
                        tx_params(s),
                        Some("a holder's first funding"),
                    )
                })
                .collect(),
        )
        .await?;
    for ((w, s), Got { v, kept: ev, .. }) in first_tx.iter().zip(got) {
        // A transaction that didn't read (the call failed, the node answered
        // `null` for one it no longer has, or it doesn't decode) is
        // `unread`, and nothing is kept for the wallet: only a transaction
        // read can say it brought no SOL.
        let Some(t) = v
            .as_ref()
            .filter(|v| readable(v))
            .and_then(|v| tx_of(v, mint))
        else {
            funding.insert(w.clone(), ("unread", None));
            continue;
        };
        let from = funder_in(&t, w).filter(|f| !programish(f, &HashSet::new()));
        let f = from.map(|from| Funding {
            from,
            sig: s.clone(),
            slot: t.slot,
            at: t.time,
        });
        let state = if f.is_some() { "known" } else { "none" };
        store::put_funder(
            pg,
            &Funder {
                wallet: w.clone(),
                state: state.into(),
                funder: f.as_ref().map(|f| f.from.clone()),
                signature: f.as_ref().map(|f| f.sig.clone()),
                slot: f.as_ref().map(|f| f.slot as i64),
                funded_at: f.as_ref().and_then(|f| at_of(f.at)),
                evidence: ev.as_deref().and_then(unhex),
                read_at: now,
            },
        )
        .await?;
        funding.insert(w.clone(), (state, f));
    }
    for h in &chosen {
        let (fs, f) = funding.remove(&h.wallet).unwrap_or(("unread", None));
        let a = acq.remove(&h.wallet);
        traces.push(Trace {
            wallet: h.wallet.clone(),
            funding_state: fs,
            funding: f,
            acquired_state: if a.is_some() {
                "known"
            } else {
                acq_state.get(&h.wallet).copied().unwrap_or("unread")
            },
            acquired: a,
        });
    }

    // 5. Transactions the traced accounts share: one already read (a
    //    holder's first transaction another traced holder's account shows
    //    too) from what was read, the others read, most holders first.
    let mut cands: Vec<(usize, String)> = vec![];
    for (sig, ws) in by_sig {
        if ws.len() < 2 {
            continue;
        }
        match bodies.get(&sig) {
            Some(v) => shared_txs.extend(shared(v, mint, &known)),
            None if !read_sigs.contains(&sig) => cands.push((ws.len(), sig)),
            None => {}
        }
    }
    cands.sort_by(|a, b| b.0.cmp(&a.0).then(a.1.cmp(&b.1)));
    let balances = complete.then(|| {
        holders
            .iter()
            .map(|h| (h.wallet.clone(), h.amount))
            .collect::<HashMap<_, _>>()
    });
    let mut inputs = Inputs {
        mint: mint.to_string(),
        token_program,
        decimals,
        supply,
        slot,
        at: now,
        stage: plan.stage.clone(),
        depth: plan.depth,
        holders,
        complete,
        source: source.to_string(),
        accounts_listed,
        classified,
        creator,
        traces,
        shared: vec![],
        budget_stopped,
        largest,
        services: vec![],
    };
    // 6. Third wallets joining several holders (from the traces alone):
    //    acting for many people? Known from the earlier map or a recent
    //    check, else checked; the reads those checks need are kept back from
    //    the shared transactions, so a relayer is never left unchecked for
    //    them.
    let mut services = vec![];
    let mut check = vec![];
    for w in model::vias(&inputs) {
        if let Some(s) = reused_services.get(&w) {
            if let Some(h) = &s.evidence {
                x.cite(h, &format!("{VIA} (read before)"));
            }
            services.push(s.clone());
            continue;
        }
        match service_seen(&w) {
            Some((s, ev)) => {
                if let Some(h) = &ev {
                    x.cite(h, &format!("{VIA} (read before)"));
                }
                services.extend(s);
            }
            None => check.push(w),
        }
    }
    check.truncate(MAX_VIA_CHECKS);
    let room = (plan.max_reads - x.reads as i64 - check.len() as i64).max(0) as usize;
    let pick: Vec<String> = cands
        .into_iter()
        .take(MAX_SHARED.min(room))
        .map(|(_, s)| s)
        .collect();
    let got = x
        .many(
            pick.iter()
                .map(|s| {
                    (
                        "getTransaction",
                        tx_params(s),
                        Some("a transaction two holders share"),
                    )
                })
                .collect(),
        )
        .await?;
    for v in got.into_iter().filter_map(|g| g.v) {
        if let Some(s) = shared(&v, mint, &known) {
            shared_txs.push(s);
        }
    }
    shared_txs.sort_by(|a, b| a.sig.cmp(&b.sig));
    shared_txs.dedup_by(|a, b| a.sig == b.sig);
    inputs.shared = shared_txs;
    let room = (plan.max_reads - x.reads as i64).max(0) as usize;
    check.truncate(room);
    let lists = x
        .many(
            check
                .iter()
                .map(|w| ("getSignaturesForAddress", sigs_params(w), Some(VIA)))
                .collect(),
        )
        .await?;
    for (w, g) in check.iter().zip(lists) {
        let Some(l) = g.v else { continue };
        let s = service_of(w, &l).map(|s| model::ServiceWallet {
            evidence: g.kept.clone(),
            ..s
        });
        remember_service(w, s.clone(), g.kept);
        services.extend(s);
    }
    services.sort_by(|a, b| a.wallet.cmp(&b.wallet));
    inputs.services = services;
    let (slot, complete, traced) = (inputs.slot, inputs.complete, inputs.traces.len());
    // The model is pure and can take a while for a coin with many holders:
    // it runs off the runtime's workers.
    let mut doc = tokio::task::spawn_blocking(move || model::document(&inputs))
        .await
        .map_err(|e| BuildError::Failed(anyhow::anyhow!("the map couldn't be made: {e}")))?;
    doc["reads"] = json!({
        "calls": x.reads,
        "credits": x.credits,
        "by_method": x.by_method,
        "budget": plan.max_reads,
        "evidence": x.evidence,
    });
    if let Some(p) = &pool_live {
        doc["pool"] = json!(p);
    }
    if let Some(c) = &curve_live {
        doc["bonding_curve"] = json!(c);
    }
    Ok(Built {
        slot,
        complete,
        balances,
        traced,
        reads: x.reads,
        credits: x.credits,
        doc,
    })
}

/// Third wallets checked at most per document.
pub const MAX_VIA_CHECKS: usize = 6;
/// How long a wallet's check is reused.
pub const SERVICE_TTL: std::time::Duration = std::time::Duration::from_secs(6 * 3600);

/// A wallet's check: when, what it found, and the kept answer that shows it.
type Check = (
    std::time::Instant,
    Option<model::ServiceWallet>,
    Option<String>,
);
type Seen = std::sync::Mutex<HashMap<String, Check>>;
static SERVICES: std::sync::OnceLock<Seen> = std::sync::OnceLock::new();

/// A wallet's recent check: what it found and its evidence.
fn service_seen(w: &str) -> Option<(Option<model::ServiceWallet>, Option<String>)> {
    let m = SERVICES
        .get_or_init(Default::default)
        .lock()
        .unwrap_or_else(|e| e.into_inner());
    m.get(w)
        .filter(|(t, _, _)| t.elapsed() < SERVICE_TTL)
        .map(|(_, s, e)| (s.clone(), e.clone()))
}

fn remember_service(w: &str, s: Option<model::ServiceWallet>, evidence: Option<String>) {
    let mut m = SERVICES
        .get_or_init(Default::default)
        .lock()
        .unwrap_or_else(|e| e.into_inner());
    if m.len() > 20_000 {
        m.retain(|_, (t, _, _)| t.elapsed() < SERVICE_TTL);
    }
    m.insert(w.to_string(), (std::time::Instant::now(), s, evidence));
}

/// Whether a wallet's latest signatures (newest first) show it acting for
/// many people: a full list spanning less than [`model::SERVICE_SPAN_S`].
pub fn service_of(w: &str, sigs: &Value) -> Option<model::ServiceWallet> {
    let a = sigs.as_array()?;
    if a.len() < model::SERVICE_TXS {
        return None;
    }
    let newest = a.first()?["blockTime"].as_i64()?;
    let oldest = a.last()?["blockTime"].as_i64()?;
    let span = (newest - oldest).max(0);
    (span < model::SERVICE_SPAN_S).then(|| model::ServiceWallet {
        wallet: w.to_string(),
        transactions: a.len(),
        span_s: span,
        evidence: None,
    })
}

fn unhex(h: &str) -> Option<Vec<u8>> {
    if !h.len().is_multiple_of(2) {
        return None;
    }
    (0..h.len() / 2)
        .map(|i| u8::from_str_radix(h.get(i * 2..i * 2 + 2)?, 16).ok())
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_slice_reads_as_owner_and_amount() {
        let mut d = vec![7u8; 32];
        d.extend(12_345u64.to_le_bytes());
        let (o, n) = owner_amount(&d).unwrap();
        assert_eq!(o, bs58::encode([7u8; 32]).into_string());
        assert_eq!(n, 12_345);
        assert_eq!(owner_amount(&d[..20]), None);
    }

    #[test]
    fn the_oldest_successful_signature_or_why_not() {
        let l = json!([{"signature": "c", "slot": 3, "err": null, "blockTime": 30},
                       {"signature": "b", "slot": 2, "err": null, "blockTime": 20},
                       {"signature": "a", "slot": 1, "err": {"x": 1}, "blockTime": 10}]);
        assert_eq!(oldest(&l), Ok(("b".into(), 2, 20)));
        assert_eq!(oldest(&json!([])), Err(false));
        let full: Vec<Value> = (0..SIG_LIMIT)
            .map(|i| json!({"signature": i.to_string(), "err": null}))
            .collect();
        assert_eq!(oldest(&json!(full)), Err(true));
    }

    #[test]
    fn a_wallet_with_a_thousand_transactions_in_minutes_acts_for_many() {
        let full = |span: i64| -> Value {
            json!(
                (0..SIG_LIMIT)
                    .map(|i| json!({"signature": i.to_string(), "err": null,
                "blockTime": 10_000 - (i as i64 * span / SIG_LIMIT as i64)}))
                    .collect::<Vec<_>>()
            )
        };
        let s = service_of("R", &full(700)).unwrap();
        assert!(s.span_s < 3600 && s.transactions == 1000);
        assert_eq!(service_of("R", &full(7200)), None);
        assert_eq!(service_of("R", &json!([{"blockTime": 1}])), None);
    }

    #[test]
    fn owners_are_added_up_and_zero_accounts_dropped() {
        let a = vec![
            ("t1".into(), "W".into(), 5),
            ("t2".into(), "W".into(), 7),
            ("t3".into(), "V".into(), 0),
            ("t4".into(), "U".into(), 3),
        ];
        let h = aggregate(&a);
        assert_eq!(h.len(), 2);
        let w = h.iter().find(|h| h.wallet == "W").unwrap();
        assert_eq!(
            (w.amount, w.accounts.clone()),
            (12, vec!["t2".to_string(), "t1".into()])
        );
    }

    #[test]
    fn only_an_initialized_mints_layout_reads_as_a_mint() {
        use crate::community::{TOKEN_2022, TOKEN_CLASSIC};
        let mint = |len: usize, init: u8| {
            let mut d = vec![0u8; len];
            d[36..44].copy_from_slice(&1_000u64.to_le_bytes());
            d[44] = 6;
            d[45] = init;
            d
        };
        assert_eq!(mint_fields(&mint(82, 1), TOKEN_CLASSIC), Some((1_000, 6)));
        assert_eq!(mint_fields(&mint(82, 1), TOKEN_2022), Some((1_000, 6)));
        // A Token-2022 mint with extensions: its account type says mint.
        let mut ext = mint(234, 1);
        ext[ACCOUNT_LEN] = 1;
        assert_eq!(mint_fields(&ext, TOKEN_2022), Some((1_000, 6)));
        // Not initialized.
        assert_eq!(mint_fields(&mint(82, 0), TOKEN_CLASSIC), None);
        // A token account (its owner's bytes would read as supply and
        // decimals): classic 165 bytes; Token-2022's type byte says account.
        assert_eq!(mint_fields(&mint(165, 1), TOKEN_CLASSIC), None);
        assert_eq!(mint_fields(&mint(165, 1), TOKEN_2022), None);
        let mut acct = mint(170, 1);
        acct[ACCOUNT_LEN] = 2;
        assert_eq!(mint_fields(&acct, TOKEN_2022), None);
        // A multisig, whatever its byte 165 holds.
        let mut ms = mint(MULTISIG_LEN, 1);
        ms[ACCOUNT_LEN] = 1;
        assert_eq!(mint_fields(&ms, TOKEN_2022), None);
        assert_eq!(mint_fields(&ms, TOKEN_CLASSIC), None);
        // Another program's account.
        assert_eq!(
            mint_fields(&mint(82, 1), "11111111111111111111111111111111"),
            None
        );
        assert_eq!(mint_fields(&[], TOKEN_2022), None);
    }

    #[test]
    fn only_a_transaction_reads_as_one() {
        assert!(!readable(&Value::Null));
        assert!(!readable(&json!("x")));
        assert!(!readable(&json!({"slot": 1})));
        assert!(readable(
            &json!({"meta": {"err": null}, "transaction": {"signatures": ["s"]}})
        ));
    }

    #[test]
    fn an_enumeration_page_reads_with_or_without_its_context() {
        let mut d = vec![1u8; 32];
        d.extend(9u64.to_le_bytes());
        let data = base64::engine::general_purpose::STANDARD.encode(&d);
        let acc = json!({"pubkey": "TA", "account": {"data": [data, "base64"], "owner": "T"}});
        let (a, s, k) = enumerated(
            &json!({"context": {"slot": 77}, "value": {"accounts": [acc.clone()], "paginationKey": "next"}}),
        );
        assert_eq!((a.len(), s, k.as_deref()), (1, Some(77), Some("next")));
        assert_eq!(a[0].2, 9);
        let (a, s, k) = enumerated(&json!({"accounts": [acc], "paginationKey": null}));
        assert_eq!((a.len(), s, k), (1, None, None));
    }
}

//! What a run reads, in memory and compact: the coins with `done` windows in
//! the span (observed coverage; a coin without one is unobserved, never
//! quiet), their swaps from those windows only (no signatures: a 64-bit hash
//! of each transaction's signature is its identity; the signatures and
//! answers behind the links found are read back afterwards, `job::resolve`),
//! the fingerprints and destinations already aggregated by the database
//! (each payer's setting combinations with a count and one sample, each
//! payer's lookup tables with one sample, each sender's receivers with up to
//! five samples, the tip accounts, the signer counts of transactions whose
//! fee payer isn't the trader), the known first funders of the wallets in
//! them, lookup tables' authorities and service checks read so far, and the
//! ownership map's links for the same coins. Addresses are interned
//! (`u32`); the analysis is pure over this (`run`), and tests build tapes
//! by hand.
//!
//! At the tape's default allowance (about 520,000 transactions a day) the
//! 14-day span is about 7 million swaps: about 32 bytes each here.

use std::collections::{BTreeSet, HashMap};

use chrono::{DateTime, Duration, Utc};
use mb_store::community_forensics as store;

/// An interned address (wallet, payer, destination, table, funder).
pub type Id = u32;

/// Interned strings: one id per distinct string.
#[derive(Clone, Debug, Default)]
pub struct Names {
    list: Vec<String>,
    map: HashMap<String, u32>,
}

impl Names {
    pub fn id(&mut self, s: &str) -> u32 {
        if let Some(i) = self.map.get(s) {
            return *i;
        }
        let i = self.list.len() as u32;
        self.list.push(s.to_string());
        self.map.insert(s.to_string(), i);
        i
    }

    pub fn get(&self, s: &str) -> Option<u32> {
        self.map.get(s).copied()
    }

    pub fn name(&self, i: u32) -> &str {
        self.list.get(i as usize).map(String::as_str).unwrap_or("")
    }

    pub fn len(&self) -> usize {
        self.list.len()
    }

    pub fn is_empty(&self) -> bool {
        self.list.is_empty()
    }
}

/// A transaction's identity: FNV-1a over its signature (collisions among a
/// few million signatures are about one in a million runs, and only ever
/// merge two transactions for the MEV tags).
pub fn tx_hash(sig: &str) -> u64 {
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    for b in sig.as_bytes() {
        h ^= u64::from(*b);
        h = h.wrapping_mul(0x0100_0000_01b3);
    }
    h
}

/// A coin with at least one `done` window in the span.
#[derive(Clone, Debug, PartialEq)]
pub struct Coin {
    pub mint: String,
    pub symbol: Option<String>,
    /// Graduation's block time (unix seconds) and slot: the launch anchor
    /// every timing statistic is relative to.
    pub graduated_at: i64,
    pub anchor: i64,
    pub pool_done: bool,
    pub curve_done: bool,
    /// The coin's creator, when its ownership map names one.
    pub creator: Option<Id>,
}

/// One swap event from a `done` window.
#[derive(Clone, Debug, PartialEq)]
pub struct Swap {
    pub slot: i64,
    /// The transaction (`tx_hash` of its signature).
    pub tx: u64,
    /// Index into [`Tape::coins`].
    pub coin: u32,
    pub wallet: Id,
    pub payer: Id,
    pub ix: i16,
    pub buy: bool,
}

/// A swap a link rests on, read back after the analysis for its signature
/// and the answer it came from (`job::resolve`).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct Ref {
    pub coin: u32,
    pub wallet: Id,
    pub slot: i64,
    pub buy: bool,
}

/// A combination of settings a transaction was sent with.
#[derive(Clone, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct Combo {
    pub cu_limit: Option<i64>,
    pub cu_price: Option<i64>,
    pub tip: Option<i64>,
    /// The top-level program path and the token accounts' opening pattern
    /// (interned in [`Tape::texts`]).
    pub programs: u32,
    pub opens: u32,
}

impl Combo {
    /// A combination carries information only when some setting is chosen:
    /// a transaction with no compute price, no limit and no tip says
    /// nothing.
    pub fn informative(&self) -> bool {
        self.cu_price.is_some() || self.tip.is_some() || self.cu_limit.is_some()
    }
}

/// One payer's use of one combination: how many transactions, and one.
#[derive(Clone, Debug, PartialEq)]
pub struct ComboUse {
    pub payer: Id,
    pub combo: Combo,
    pub txs: u32,
    pub sig: String,
    pub coin: u32,
    pub ev: String,
}

/// One payer's use of one lookup table, and one transaction that used it.
#[derive(Clone, Debug, PartialEq)]
pub struct AltUse {
    pub alt: Id,
    pub payer: Id,
    pub sig: String,
    pub coin: u32,
    pub ev: String,
}

/// Where SOL went from a transaction (first hop).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum DestKind {
    SolOut,
    Tip,
    RentReturn,
}

impl DestKind {
    pub fn parse(s: &str) -> Option<DestKind> {
        Some(match s {
            "sol_out" => DestKind::SolOut,
            "tip" => DestKind::Tip,
            "rent_return" => DestKind::RentReturn,
            _ => return None,
        })
    }
}

/// One sender's payments of one kind to one receiver (tips aside): how
/// many, and up to five of them.
#[derive(Clone, Debug, PartialEq)]
pub struct DestUse {
    pub dest: Id,
    pub wallet: Id,
    pub kind: DestKind,
    pub n: u32,
    pub sigs: Vec<String>,
    pub coins: Vec<u32>,
    pub evs: Vec<String>,
}

/// A wallet's first SOL (`ownership/1`'s funders, read once and kept).
#[derive(Clone, Debug, PartialEq)]
pub struct Funding {
    pub funder: Id,
    pub at: i64,
    pub sig: String,
    pub ev: Option<String>,
}

/// A lookup table's authority as read (`None`: frozen, no authority).
#[derive(Clone, Debug, PartialEq)]
pub struct Alt {
    pub authority: Option<Id>,
    pub ev: Option<String>,
}

/// A wallet checked by the relayer rule: its latest signatures and the
/// seconds they span; `service` when 1,000 span under an hour.
#[derive(Clone, Debug, PartialEq)]
pub struct Checked {
    pub service: bool,
    pub transactions: i64,
    pub span_s: Option<i64>,
    pub ev: Option<String>,
}

/// A link from a coin's ownership map (`ownership/1`).
#[derive(Clone, Debug, PartialEq)]
pub struct Own1 {
    pub a: Id,
    pub b: Id,
    pub kind: String,
    pub strength: String,
    pub via: Option<Id>,
    pub how: Option<String>,
    pub txs: Vec<String>,
    pub coin: u32,
}

/// Everything one run reads.
#[derive(Clone, Debug, Default)]
pub struct Tape {
    pub names: Names,
    pub texts: Names,
    pub coins: Vec<Coin>,
    pub swaps: Vec<Swap>,
    pub combos: Vec<ComboUse>,
    pub alt_uses: Vec<AltUse>,
    /// Signer counts of the transactions whose fee payer isn't the trader.
    pub signers: HashMap<u64, i16>,
    pub dests: Vec<DestUse>,
    /// Jito's tip accounts seen.
    pub tips: BTreeSet<Id>,
    pub funders: HashMap<Id, Funding>,
    /// How many wallets each funder first funded (of all the brain read).
    pub funded: HashMap<Id, i64>,
    pub alts: HashMap<Id, Alt>,
    pub checked: HashMap<Id, Checked>,
    pub own1: Vec<Own1>,
    /// The span read (unix seconds, graduations in `from..to`).
    pub from: i64,
    pub to: i64,
    /// Windows the span planned that are not `done` (missing coverage).
    pub missing: i64,
    /// Older coins with `done` windows left out by the run's size cap.
    pub cut: i64,
    /// What the non-atomic methods (items 4–9) read beyond the swaps:
    /// plays with amounts and prices, longer windows, trade histories
    /// (`patterns::load`; `None`: they don't run).
    pub patterns: Option<Box<super::patterns::Data>>,
    /// What the money paths read (hidden ownership; `paths`, `trace`).
    pub paths: super::paths::Paths,
}

impl Tape {
    /// Adds a coin; its index.
    pub fn coin(&mut self, c: Coin) -> u32 {
        self.coins.push(c);
        (self.coins.len() - 1) as u32
    }

    /// Adds a swap (tests and the loader). `_sol` and `_ev` are what the
    /// tape stores; the analysis needs neither.
    #[allow(clippy::too_many_arguments)]
    pub fn swap(
        &mut self,
        coin: u32,
        wallet: &str,
        payer: &str,
        sig: &str,
        ix: i16,
        slot: i64,
        buy: bool,
        _sol: i64,
        _ev: &str,
    ) {
        let s = Swap {
            slot,
            tx: tx_hash(sig),
            coin,
            wallet: self.names.id(wallet),
            payer: self.names.id(payer),
            ix,
            buy,
        };
        self.swaps.push(s);
    }

    pub fn name(&self, id: Id) -> &str {
        self.names.name(id)
    }

    /// Whether a wallet is a service by the relayer rule (read).
    pub fn is_service(&self, id: Id) -> bool {
        self.checked.get(&id).is_some_and(|c| c.service)
    }
}

fn hex(b: &[u8]) -> String {
    b.iter().map(|x| format!("{x:02x}")).collect()
}

fn ts(t: DateTime<Utc>) -> i64 {
    t.timestamp()
}

/// Mints whose swaps are read per query (the swaps of one chunk are
/// interned as they arrive, so a run never holds the database's rows for the
/// whole span at once).
pub const CHUNK: usize = 100;

/// Block times a window can reach beyond its graduate's span (curve before,
/// pool after: at most an hour and two hours by the settings).
fn bounds(from: DateTime<Utc>, to: DateTime<Utc>) -> (DateTime<Utc>, DateTime<Utc>) {
    (from - Duration::hours(2), to + Duration::hours(3))
}

/// Reads the tape of graduates in `from..to` (their `done` windows only),
/// the newest first, at most `max_coins` of them and, past the first, only
/// while their swaps add up to at most `max_swaps` (the run's memory
/// bound; the coins left out are counted in `cut`), with everything a run
/// needs.
pub async fn load(
    pg: &sqlx::PgPool,
    from: DateTime<Utc>,
    to: DateTime<Utc>,
    max_coins: i64,
    max_swaps: i64,
) -> anyhow::Result<Tape> {
    load_with(pg, from, to, max_coins, max_swaps, false).await
}

/// The time split the validation suite makes (graduation time, unix
/// seconds): the graduation at the median of the coins ordered by time (and
/// mint); coins graduated before it are the earlier half, the rest the later
/// half. `None` with fewer than two coins.
pub fn split_time(coins: &[Coin]) -> Option<i64> {
    if coins.len() < 2 {
        return None;
    }
    let mut order: Vec<(i64, &str)> = coins
        .iter()
        .map(|c| (c.graduated_at, c.mint.as_str()))
        .collect();
    order.sort_unstable();
    Some(order[order.len() / 2].0)
}

/// [`load`] for the validation suite: the same tape, but each payer's
/// setting combinations and lookup tables are aggregated within each half
/// of [`split_time`] on its own (F5). Aggregated over the whole span, a use
/// carries the first transaction's coin, so after the split a payer's
/// later-half uses would vanish from the later half and the earlier half
/// would keep their counts. Here every use row's coin and count belong to
/// one half; the whole tape still sees the same payers and totals (every
/// reader counts payers once and sums the counts).
pub async fn load_halves(
    pg: &sqlx::PgPool,
    from: DateTime<Utc>,
    to: DateTime<Utc>,
    max_coins: i64,
    max_swaps: i64,
) -> anyhow::Result<Tape> {
    load_with(pg, from, to, max_coins, max_swaps, true).await
}

async fn load_with(
    pg: &sqlx::PgPool,
    from: DateTime<Utc>,
    to: DateTime<Utc>,
    max_coins: i64,
    max_swaps: i64,
    halves: bool,
) -> anyhow::Result<Tape> {
    let mut t = Tape {
        from: ts(from),
        to: ts(to),
        ..Tape::default()
    };
    let mut coins = store::done_coins(pg, from, to, max_coins).await?;
    t.missing = store::missing_windows(pg, from, to).await?;
    let mut total = 0i64;
    let keep = coins
        .iter()
        .take_while(|c| {
            total += c.swaps;
            total <= max_swaps
        })
        .count()
        .max(coins.len().min(1));
    t.cut = (coins.len() - keep) as i64;
    coins.truncate(keep);
    let mints: Vec<String> = coins.iter().map(|c| c.mint.clone()).collect();
    let mut index: HashMap<String, u32> = HashMap::new();
    for c in coins {
        let creator = c.creator.as_deref().map(|w| t.names.id(w));
        let i = t.coin(Coin {
            mint: c.mint.clone(),
            symbol: c.symbol,
            graduated_at: ts(c.graduated_at),
            anchor: c.slot,
            pool_done: c.pool_done,
            curve_done: c.curve_done,
            creator,
        });
        index.insert(c.mint, i);
    }
    let (lo, hi) = bounds(from, to);
    for chunk in mints.chunks(CHUNK) {
        for s in store::swaps_of(pg, chunk, lo, hi).await? {
            let Some(&coin) = index.get(&s.mint) else {
                continue;
            };
            let sw = Swap {
                slot: s.slot,
                tx: tx_hash(&s.signature),
                coin,
                wallet: t.names.id(&s.wallet),
                payer: t.names.id(&s.fee_payer),
                ix: s.ix,
                buy: s.buy,
            };
            t.swaps.push(sw);
        }
    }
    t.swaps.shrink_to_fit();
    // Fingerprints and destinations, aggregated by the database (settings
    // and tables within each half on its own when the suite asks).
    let parts: Vec<Vec<String>> = match split_time(&t.coins).filter(|_| halves) {
        Some(split) => {
            let (early, late): (Vec<&Coin>, Vec<&Coin>) =
                t.coins.iter().partition(|c| c.graduated_at < split);
            [early, late]
                .into_iter()
                .map(|h| h.into_iter().map(|c| c.mint.clone()).collect())
                .collect()
        }
        None => vec![mints.clone()],
    };
    let mut combo_rows = vec![];
    let mut alt_rows = vec![];
    for part in parts.iter().filter(|p| !p.is_empty()) {
        combo_rows.extend(store::combos_of(pg, part, lo, hi).await?);
        alt_rows.extend(store::alt_uses_of(pg, part, lo, hi).await?);
    }
    for u in combo_rows {
        let Some(&coin) = index.get(&u.mint) else {
            continue;
        };
        let combo = Combo {
            cu_limit: u.cu_limit,
            cu_price: u.cu_price_micro,
            tip: u.tip_lamports,
            programs: t.texts.id(&u.programs.join(">")),
            opens: t.texts.id(&u.opens.join(",")),
        };
        let cu = ComboUse {
            payer: t.names.id(&u.fee_payer),
            combo,
            txs: u.txs.clamp(0, u32::MAX as i64) as u32,
            sig: u.signature,
            coin,
            ev: hex(&u.evidence),
        };
        t.combos.push(cu);
    }
    for u in alt_rows {
        let Some(&coin) = index.get(&u.mint) else {
            continue;
        };
        let au = AltUse {
            alt: t.names.id(&u.alt),
            payer: t.names.id(&u.fee_payer),
            sig: u.signature,
            coin,
            ev: hex(&u.evidence),
        };
        t.alt_uses.push(au);
    }
    for (sig, n) in store::signers_of(pg, &mints, lo, hi).await? {
        t.signers.insert(tx_hash(&sig), n);
    }
    for d in store::dest_uses_of(pg, &mints, lo, hi).await? {
        let Some(kind) = DestKind::parse(&d.kind) else {
            continue;
        };
        let du = DestUse {
            dest: t.names.id(&d.dest),
            wallet: t.names.id(&d.wallet),
            kind,
            n: d.n.clamp(0, u32::MAX as i64) as u32,
            sigs: d.signatures,
            coins: d
                .mints
                .iter()
                .filter_map(|m| index.get(m).copied())
                .collect(),
            evs: d.evidence.iter().map(|e| hex(e)).collect(),
        };
        t.dests.push(du);
    }
    for d in store::tips_of(pg, &mints, lo, hi).await? {
        let id = t.names.id(&d);
        t.tips.insert(id);
    }
    load_rest(pg, &mut t, &mints, &index).await?;
    load_paths(pg, &mut t, &index).await?;
    Ok(t)
}

/// Funding steps a run follows back at most (the setting's ceiling).
pub const PATH_LEVELS: usize = 6;

/// The money paths' reads that bear on this tape, put on it (`trace` adds
/// to them as it reads): the funding of its wallets and of their funders
/// level by level, their outflows, the receivers those paid, the coins sent
/// to them, and the transactions behind all of these decoded by the brain.
/// Reads are looked up by address, so a run never loads the whole cache.
pub async fn load_paths(
    pg: &sqlx::PgPool,
    t: &mut Tape,
    index: &HashMap<String, u32>,
) -> anyhow::Result<()> {
    use mb_store::community_forensics_paths as ps;
    let mut wallets: BTreeSet<Id> = BTreeSet::new();
    for s in &t.swaps {
        wallets.insert(s.wallet);
        wallets.insert(s.payer);
    }
    let names = |t: &Tape, ids: &BTreeSet<Id>| -> Vec<String> {
        ids.iter().map(|i| t.name(*i).to_string()).collect()
    };
    let traders = names(t, &wallets);
    // Funding, level by level (the ownership map's funders included).
    let mut seen: BTreeSet<Id> = wallets.clone();
    let mut frontier: BTreeSet<Id> = wallets.clone();
    frontier.extend(t.funders.values().map(|f| f.funder));
    for _ in 0..=PATH_LEVELS {
        if frontier.is_empty() {
            break;
        }
        let ask = names(t, &frontier);
        seen.extend(frontier.iter().copied());
        frontier.clear();
        for r in ps::reads_of(pg, "funding", &ask).await? {
            put_read(t, index, &r);
            let id = t.names.id(&r.address);
            if let Some(Some(s)) = t.paths.funding.get(&id) {
                let f = s.funder;
                if !seen.contains(&f) {
                    frontier.insert(f);
                }
            }
        }
        for w in &ask {
            let Some(id) = t.names.get(w) else { continue };
            if let Some(f) = t.funders.get(&id).map(|f| f.funder)
                && !seen.contains(&f)
            {
                frontier.insert(f);
            }
        }
    }
    for r in ps::reads_of(pg, "outflow", &traders).await? {
        put_read(t, index, &r);
    }
    let paid: Vec<String> = t
        .paths
        .outflows
        .values()
        .flatten()
        .map(|(f, _)| f.to.clone())
        .collect::<BTreeSet<String>>()
        .into_iter()
        .collect();
    for r in ps::reads_of(pg, "receiver", &paid).await? {
        put_read(t, index, &r);
    }
    for r in ps::reads_of(pg, "coin_in", &traders).await? {
        put_read(t, index, &r);
    }
    let mut sigs: BTreeSet<String> = BTreeSet::new();
    for s in t.paths.funding.values().flatten() {
        sigs.insert(s.sig.clone());
    }
    for (f, _) in t.paths.outflows.values().flatten() {
        sigs.insert(f.sig.clone());
    }
    for (f, _) in t.paths.coin_in.values().flatten() {
        sigs.insert(f.sig.clone());
    }
    let sigs: Vec<String> = sigs.into_iter().collect();
    for r in ps::reads_of(pg, "tx", &sigs).await? {
        put_read(t, index, &r);
    }
    // How many wallets each funder on the paths first funded, by the
    // brain's own count (the ownership maps'), for those the map's funders
    // didn't bring: a funder of many is a hub wherever a path meets it.
    let mut more: Vec<String> = t
        .paths
        .funding
        .values()
        .flatten()
        .map(|s| s.funder)
        .filter(|f| !t.funded.contains_key(f))
        .collect::<BTreeSet<Id>>()
        .into_iter()
        .map(|f| t.name(f).to_string())
        .collect();
    more.sort();
    for (f, n) in mb_store::community_breadth::funded_counts(pg, &more).await? {
        let id = t.names.id(&f);
        t.funded.insert(id, n);
    }
    Ok(())
}

/// One stored read onto the tape.
pub fn put_read(
    t: &mut Tape,
    index: &HashMap<String, u32>,
    r: &mb_store::community_forensics_paths::ReadRow,
) {
    use super::paths::{Checked, Flow, SWEEP_MIN_LAMPORTS, Step, first_funding};
    let flows: Vec<Flow> = r
        .rows
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(Flow::from_compact)
        .collect();
    let ev = r.evidence.first().cloned().unwrap_or_default();
    // A read that failed or came back empty: unread, read again once due.
    if r.state == "failed" {
        let key = r
            .key
            .strip_prefix(mb_store::community_forensics_paths::FAILED_KEY)
            .unwrap_or(&r.key);
        t.paths.failed.insert(
            (r.kind.clone(), r.address.clone(), key.to_string()),
            super::paths::Failure {
                tries: r.facts["tries"].as_u64().unwrap_or(1).min(u32::MAX as u64) as u32,
                at: r.read_at.timestamp(),
            },
        );
        return;
    }
    match r.kind.as_str() {
        "funding" => {
            let id = t.names.id(&r.address);
            let step = if r.state == "ok" {
                first_funding(&r.address, &flows).map(|f| Step {
                    funder: t.names.id(&f.from),
                    sig: f.sig.clone(),
                    at: f.at,
                    lamports: f.amount,
                    ev: Some(ev.clone()),
                    raw: false,
                })
            } else {
                None
            };
            t.paths.funding.insert(id, step);
        }
        "outflow" => {
            let id = t.names.id(&r.address);
            let fs: Vec<(Flow, String)> = flows
                .into_iter()
                .filter(|f| {
                    f.from == r.address && f.sol() && f.top && f.amount >= SWEEP_MIN_LAMPORTS
                })
                .map(|f| (f, ev.clone()))
                .collect();
            for (f, _) in &fs {
                t.names.id(&f.to);
            }
            t.paths.outflows.insert(id, fs);
        }
        "receiver" => {
            let id = t.names.id(&r.address);
            let rec = super::exchanges::Recv {
                address: r.address.clone(),
                flows,
                sigs: r.facts["signatures"].as_u64().unwrap_or(0) as usize,
                span_s: r.facts["span_s"].as_i64(),
                memos: r.facts["memos"].as_u64().unwrap_or(0) as usize,
                ev: r.evidence.clone(),
            };
            t.paths.receivers.insert(id, rec);
        }
        "coin_in" => {
            let Some(&coin) = index.get(&r.key) else {
                return;
            };
            let id = t.names.id(&r.address);
            let fs: Vec<(Flow, String)> = flows
                .into_iter()
                .filter(|f| f.to == r.address)
                .map(|f| (f, ev.clone()))
                .collect();
            for (f, _) in &fs {
                t.names.id(&f.from);
            }
            t.paths.coin_in.insert((id, coin), fs);
        }
        // Only a transaction read and found: one the node didn't have
        // (state `none`) is unread, never a contradiction.
        "tx" if r.state == "ok" => {
            let deltas = r.facts["deltas"]
                .as_array()
                .into_iter()
                .flatten()
                .filter_map(|m| {
                    Some((
                        (m[0].as_str()?.to_string(), m[1].as_str()?.to_string()),
                        m[2].as_str()?.parse::<i128>().ok()?,
                    ))
                })
                .collect();
            let signers = r.facts["signers"]
                .as_array()
                .into_iter()
                .flatten()
                .filter_map(|x| x.as_str().map(String::from))
                .collect();
            let decimals = r.facts["decimals"]
                .as_object()
                .into_iter()
                .flatten()
                .filter_map(|(m, d)| Some((m.clone(), u8::try_from(d.as_u64()?).ok()?)))
                .collect();
            t.paths.txs.insert(
                r.address.clone(),
                Checked {
                    deltas,
                    signers,
                    ok: r.facts["ok"] == serde_json::Value::Bool(true),
                    ev: Some(ev),
                    decimals,
                },
            );
        }
        _ => {}
    }
}

/// Funders, lookup tables, service checks and the ownership maps' links.
async fn load_rest(
    pg: &sqlx::PgPool,
    t: &mut Tape,
    mints: &[String],
    index: &HashMap<String, u32>,
) -> anyhow::Result<()> {
    // The wallets that traded: their first funders, and how many each
    // funder funded.
    let mut traders: Vec<String> = t
        .swaps
        .iter()
        .map(|s| s.wallet)
        .collect::<BTreeSet<Id>>()
        .into_iter()
        .map(|w| t.names.name(w).to_string())
        .collect();
    traders.sort();
    let funders = mb_store::community_ownership::funders(pg, &traders).await?;
    let mut fs: Vec<String> = vec![];
    for (w, f) in funders {
        let (Some(funder), Some(at), true) = (f.funder.clone(), f.funded_at, f.state == "known")
        else {
            continue;
        };
        fs.push(funder.clone());
        let id = t.names.id(&w);
        let fid = t.names.id(&funder);
        t.funders.insert(
            id,
            Funding {
                funder: fid,
                at: ts(at),
                sig: f.signature.unwrap_or_default(),
                ev: f.evidence.as_deref().map(hex),
            },
        );
    }
    fs.sort();
    fs.dedup();
    for (f, n) in mb_store::community_breadth::funded_counts(pg, &fs).await? {
        let id = t.names.id(&f);
        t.funded.insert(id, n);
    }
    // Lookup tables' authorities and service checks read so far.
    let mut alts: Vec<String> = t
        .alt_uses
        .iter()
        .map(|u| t.names.name(u.alt).to_string())
        .collect();
    alts.sort();
    alts.dedup();
    for a in store::alts(pg, &alts).await? {
        let id = t.names.id(&a.alt);
        let authority = a.authority.as_deref().map(|w| t.names.id(w));
        t.alts.insert(
            id,
            Alt {
                authority,
                ev: a.evidence.as_deref().map(hex),
            },
        );
    }
    for c in store::services(pg).await? {
        let id = t.names.id(&c.wallet);
        t.checked.insert(
            id,
            Checked {
                service: c.service,
                transactions: c.transactions as i64,
                span_s: c.span_s,
                ev: c.evidence.as_deref().map(hex),
            },
        );
    }
    // The ownership maps' links for the same coins (and the services their
    // builds found).
    for d in store::own1_links(pg, mints).await? {
        let Some(&coin) = index.get(&d.mint) else {
            continue;
        };
        for s in d.services {
            let id = t.names.id(&s);
            t.checked.entry(id).or_insert(Checked {
                service: true,
                transactions: crate::community::ownership::model::SERVICE_TXS as i64,
                span_s: None,
                ev: None,
            });
        }
        for l in d.links {
            let (Some(a), Some(b), Some(kind), Some(strength)) = (
                l["a"].as_str(),
                l["b"].as_str(),
                l["type"].as_str(),
                l["strength"].as_str(),
            ) else {
                continue;
            };
            let own = Own1 {
                a: t.names.id(a),
                b: t.names.id(b),
                kind: kind.to_string(),
                strength: strength.to_string(),
                via: l["via"].as_str().map(|v| t.names.id(v)),
                how: l["how"].as_str().map(String::from),
                txs: l["txs"]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .filter_map(|x| x.as_str().map(String::from))
                    .collect(),
                coin,
            };
            t.own1.push(own);
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_intern_once() {
        let mut n = Names::default();
        let a = n.id("A");
        let b = n.id("B");
        assert_eq!(n.id("A"), a);
        assert_ne!(a, b);
        assert_eq!(n.name(b), "B");
        assert_eq!(n.get("C"), None);
        assert_eq!(n.len(), 2);
    }

    #[test]
    fn a_swap_is_small_and_transactions_hash_apart() {
        assert!(
            std::mem::size_of::<Swap>() <= 32,
            "{}",
            std::mem::size_of::<Swap>()
        );
        assert_ne!(tx_hash("a"), tx_hash("b"));
        assert_eq!(tx_hash("sig"), tx_hash("sig"));
    }
}

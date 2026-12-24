//! `ownership/2`'s links (docs/ownership-2.md): every type with its channel
//! (ownership: a non-behavioural paper trail; coordination: behaviour), its
//! family (what kind of evidence it is, for counting independent signal
//! types), how its strength is set (strong / moderate / weak; never
//! "certain"), the method that finds it, and the alternative explanation
//! every answer states beside it. Pure: no reads, no clock.

use std::collections::BTreeSet;

use super::tape::{Id, Ref};

/// Ownership (a paper trail: funding, transfers, co-signed transactions,
/// lookup-table authority) or coordination (behaviour: timing, settings,
/// holdings). Coordination alone is never called one owner.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Channel {
    Ownership,
    Coordination,
}

impl Channel {
    pub fn word(self) -> &'static str {
        match self {
            Channel::Ownership => "ownership",
            Channel::Coordination => "coordination",
        }
    }
}

/// How strongly the evidence supports the link's own claim (for
/// coordination: that the wallets act together; for ownership: that one
/// operator is behind both). Each will carry a measured error rate once the
/// validation report exists; until then "not yet measured".
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Strength {
    Weak,
    Moderate,
    Strong,
}

impl Strength {
    pub fn word(self) -> &'static str {
        match self {
            Strength::Strong => "strong",
            Strength::Moderate => "moderate",
            Strength::Weak => "weak",
        }
    }

    pub fn parse(s: &str) -> Option<Strength> {
        Some(match s {
            "strong" => Strength::Strong,
            "moderate" => Strength::Moderate,
            "weak" => Strength::Weak,
            _ => return None,
        })
    }
}

/// One link type.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Type {
    pub name: &'static str,
    pub channel: Channel,
    /// The kind of evidence: two links of different families are two
    /// signal types (decision C counts them; the validation report must show
    /// they are independent).
    pub family: &'static str,
    /// The method that finds it (a method card).
    pub method: &'static str,
    /// What it means, in plain words.
    pub about: &'static str,
    /// How its strength is set.
    pub strength: &'static str,
    /// What else could explain it (stated beside every link).
    pub alternative: &'static str,
}

pub const TYPES: &[Type] = &[
    Type {
        name: "funded",
        channel: Channel::Ownership,
        family: "funding",
        method: "funding",
        about: "one wallet sent the other its first SOL",
        strength: "strong, unless the funder first funded many wallets (then no link)",
        alternative: "anyone can send a wallet its first SOL: a friend, a payment, a giveaway",
    },
    Type {
        name: "shared_funder",
        channel: Channel::Ownership,
        family: "funding",
        method: "funding",
        about: "both wallets got their first SOL from the same third wallet within 72 hours",
        strength: "moderate; a funder of many wallets (an exchange, a faucet) makes no link",
        alternative: "a small service or a person paying several people can fund wallets close together",
    },
    Type {
        name: "sent",
        channel: Channel::Ownership,
        family: "transfer",
        method: "destinations",
        about: "one wallet sent the other SOL or the coin",
        strength: "strong when the receiver gets from three wallets or fewer, else moderate",
        alternative: "a payment, a gift or a trade settled between two people",
    },
    Type {
        name: "rent_to",
        channel: Channel::Ownership,
        family: "transfer",
        method: "destinations",
        about: "one wallet closed token accounts and sent their rent to the other",
        strength: "strong when the receiver gets from three wallets or fewer, else moderate",
        alternative: "some trading apps send closed accounts' rent to their own fee wallet",
    },
    Type {
        name: "shared_destination",
        channel: Channel::Ownership,
        family: "transfer",
        method: "destinations",
        about: "both wallets sent SOL or rent to the same third wallet",
        strength: "moderate once the receiver is checked not to act for many people, weak until then",
        alternative: "an exchange or a service can collect from several customers into one address",
    },
    Type {
        name: "shared_sender",
        channel: Channel::Ownership,
        family: "transfer",
        method: "ownership_map",
        about: "both wallets first got the coin from the same third wallet",
        strength: "moderate",
        alternative: "a distribution (an airdrop, a giveaway) sends the coin to many people",
    },
    Type {
        name: "paid_for",
        channel: Channel::Ownership,
        family: "co_signed",
        method: "fingerprints",
        about: "one wallet paid the fee of the other's trade (both signed it)",
        strength: "strong when the payer paid for three traders or fewer, else moderate",
        alternative: "a relayer or a trading service can pay its users' fees",
    },
    Type {
        name: "same_tx",
        channel: Channel::Ownership,
        family: "co_signed",
        method: "ownership_map",
        about: "both wallets got the coin in one transaction",
        strength: "strong",
        alternative: "a tool can put several people's trades in one transaction",
    },
    Type {
        name: "alt_authority",
        channel: Channel::Ownership,
        family: "alt_authority",
        method: "fingerprints",
        about: "one wallet's trades use an address lookup table the other controls",
        strength: "strong when three payers or fewer use the table, else moderate",
        alternative: "a table's owner can share it with others (a bot service does for its users)",
    },
    Type {
        name: "shared_alt_authority",
        channel: Channel::Ownership,
        family: "alt_authority",
        method: "fingerprints",
        about: "both wallets' trades use lookup tables controlled by the same third wallet",
        strength: "moderate",
        alternative: "a bot service makes tables for its users",
    },
    Type {
        name: "co_entry",
        channel: Channel::Coordination,
        family: "timing",
        method: "co_trading",
        about: "both wallets entered the same coins within a few slots of each other, more often than chance allows",
        strength: "by the false-discovery-adjusted chance (q): strong at q ≤ 0.001 with 10 coins or more, moderate at q ≤ 0.01, weak up to the run's level; weak at most when both use the same trading software",
        alternative: "both may react to the same public signal (a launch, a listing, a post) with fast tools; timing shows coordination, never one owner",
    },
    Type {
        name: "co_exit",
        channel: Channel::Coordination,
        family: "timing",
        method: "co_trading",
        about: "both wallets sold the same coins within a few slots of each other, more often than chance allows",
        strength: "as co_entry",
        alternative: "both may sell on the same price move or the same alert",
    },
    Type {
        name: "follows",
        channel: Channel::Coordination,
        family: "timing",
        method: "co_trading",
        about: "one wallet entered the same coins a steady few slots after the other",
        strength: "weak",
        alternative: "a copy-trading bot following a wallet it doesn't own",
    },
    Type {
        name: "same_slot",
        channel: Channel::Coordination,
        family: "timing",
        method: "ownership_map",
        about: "both wallets bought the coin in the same slot",
        strength: "weak",
        alternative: "busy slots put unrelated buys together, and snipers buy every launch at once",
    },
    Type {
        name: "same_settings",
        channel: Channel::Coordination,
        family: "settings",
        method: "fingerprints",
        about: "both wallets' trades were sent with the same uncommon settings (compute limit and price, tip, programs, how token accounts were opened)",
        strength: "moderate when three payers or fewer use the combination, weak up to the software threshold; common combinations are software, not links",
        alternative: "wallets set up with the same trading software and the same custom settings",
    },
    Type {
        name: "shared_alt",
        channel: Channel::Coordination,
        family: "settings",
        method: "fingerprints",
        about: "both wallets' trades use the same address lookup table, whose controller isn't linked",
        strength: "moderate when three payers or fewer use it, else weak",
        alternative: "a shared lookup table usually means shared trading software",
    },
    Type {
        name: "shared_payer",
        channel: Channel::Coordination,
        family: "settings",
        method: "fingerprints",
        about: "the same third wallet paid the fees of both wallets' trades",
        strength: "weak",
        alternative: "a relayer or a trading service can pay fees for its users",
    },
    Type {
        name: "split",
        channel: Channel::Coordination,
        family: "holdings",
        method: "ownership_map",
        about: "both wallets hold the same amount, part of a supply split into copies",
        strength: "weak",
        alternative: "some tools split one buy into equal parts for anyone",
    },
    // Non-atomic co-movement (items 4–8, `patterns`): behaviour only.
    Type {
        name: "co_excite",
        channel: Channel::Coordination,
        family: "timing",
        method: "excitation",
        about: "one wallet traded the same coins within a lag of the other (seconds to minutes, not the same moment), in more coins than the coins' own crowds and the wallets' own timing allow",
        strength: "moderate at q ≤ 0.001 with 8 coins or more that survives leaving any coin out, else weak; never strong on its own",
        alternative: "both may react, with different delays, to the same signals (a post, an alert, a price move) without acting together",
    },
    Type {
        name: "rare_overlap",
        channel: Channel::Coordination,
        family: "overlap",
        method: "overlap",
        about: "both wallets traded the same uncommon coins, on several days, more often than their activity and the coins' popularity allow",
        strength: "moderate at q ≤ 0.001 with 8 coins or more that survives leaving any day out, else weak",
        alternative: "both may follow the same niche (one narrative, one caller, one launchpad) without acting together",
    },
    Type {
        name: "same_playbook",
        channel: Channel::Coordination,
        family: "playbook",
        method: "playbooks",
        about: "both wallets played the same coins the same uncommon way (entry timing, size, buys, exit timing, gain, share sold), more often than the coins' crowds and their own habits allow",
        strength: "moderate at q ≤ 0.001 with 8 coins or more that survives leaving any coin out, else weak; playbooks many wallets repeat are software and count nothing",
        alternative: "the same trading app or strategy, set up the same way by different people",
    },
    Type {
        name: "exit_level",
        channel: Channel::Coordination,
        family: "price",
        method: "lifecycle",
        about: "both wallets first sold the same coins at the same price level (within 2%) but at different moments",
        strength: "moderate at q ≤ 0.001 with 8 coins or more that survives leaving any coin out, else weak",
        alternative: "the same take-profit or stop-loss setting in a trading app, or round price levels many traders watch",
    },
    Type {
        name: "split_buy",
        channel: Channel::Coordination,
        family: "holdings",
        method: "lifecycle",
        about: "both wallets bought the same coins within minutes with amounts that split one amount (equal parts, or parts that add up to a round amount)",
        strength: "moderate at q ≤ 0.001 with 8 coins or more that survives leaving any coin out, else weak; amounts many wallets use count nothing",
        alternative: "people who size trades the same way, or a tool that splits buys for its users",
    },
    Type {
        name: "same_lifecycle",
        channel: Channel::Coordination,
        family: "lifecycle",
        method: "lifecycle",
        about: "both wallets started or stopped trading within hours of each other, rarer than among all wallets read (asked only of pairs other evidence names)",
        strength: "weak",
        alternative: "a market event (a new launchpad, a crash) starts and stops many wallets at once",
    },
    Type {
        name: "same_rhythm",
        channel: Channel::Coordination,
        family: "rhythm",
        method: "rhythm",
        about: "both wallets trade in the same hours, with the same gaps and the same pauses, more alike than pairs of all wallets read (asked only of pairs other evidence names)",
        strength: "weak",
        alternative: "people in one time zone keep the same hours; bots never pause",
    },
    // Hidden ownership (items 1–3; spec §4a–§4c).
    Type {
        name: "co_signed",
        channel: Channel::Ownership,
        family: "co_signed",
        method: "co_signed",
        about: "both wallets signed one transaction: each traded in it, or both signed a transfer the brain decoded",
        strength: "strong; moderate when either wallet signed transactions with more than three others; none when a wallet signed with many",
        alternative: "a tool or custodial bot holding several people's keys can sign for all of them in one transaction",
    },
    Type {
        name: "consolidated",
        channel: Channel::Ownership,
        family: "consolidated",
        method: "co_signed",
        about: "one wallet sent the coin to another, which then sold it, and at least one other wallet did the same into the same seller",
        strength: "strong when the seller got the coin from three wallets or fewer, else moderate; none from many",
        alternative: "a desk or a market maker can collect tokens from clients and sell them on their behalf",
    },
    Type {
        name: "funded_via",
        channel: Channel::Ownership,
        family: "funding",
        method: "money_paths",
        about: "both wallets' first SOL traces back to the same wallet through a few private wallets (every transfer on the path shown)",
        strength: "moderate when each side is at most two transfers long and every wallet the money passed through funded three wallets or fewer; weak otherwise; never through an exchange, a service or a wallet that funded many",
        alternative: "money changes hands: a common source a few transfers back can be a payment app, an OTC desk or a faucet the registry doesn't know",
    },
    Type {
        name: "funded_back",
        channel: Channel::Ownership,
        family: "funding",
        method: "money_paths",
        about: "one wallet's SOL reached the other's first SOL a few transfers back, through private wallets (every transfer on the path shown)",
        strength: "weak: at least three transfers on one side; never through an exchange, a service or a wallet that funded many",
        alternative: "money changes hands: a payment a few transfers back can have gone through people who don't know each other",
    },
    Type {
        name: "common_sweep",
        channel: Channel::Ownership,
        family: "transfer",
        method: "money_paths",
        about: "both wallets sent SOL to the same wallet, read and found to be neither an exchange, a deposit address nor a service",
        strength: "strong when that wallet was paid by three wallets or fewer, moderate up to five, weak below the hub threshold",
        alternative: "a person or a group collecting payments from several people (a shared purchase, a pool) receives from each of them",
    },
    Type {
        name: "same_deposit",
        channel: Channel::Ownership,
        family: "deposit",
        method: "exchange_deposits",
        about: "both wallets paid into the same exchange deposit address (one that forwards what it receives to one exchange), at an exchange checked to give each customer its own address",
        strength: "strong when the deposit address was paid by three wallets or fewer, moderate up to five; none past five",
        alternative: "a customer's deposit address can be paid by others (a payment, a withdrawal from elsewhere), and an address made to look like one (forwarding to an exchange) links whoever pays it",
    },
];

/// A type by name.
pub fn of(name: &str) -> Option<&'static Type> {
    TYPES.iter().find(|t| t.name == name)
}

/// Types whose ends differ (`a` funded `b`, `a` paid for `b`, `b` uses
/// `a`'s table, `b` follows `a`): two links of one of these between the
/// same wallets in opposite directions are two links.
pub const DIRECTED: [&str; 8] = [
    "funded",
    "funded_back",
    "sent",
    "rent_to",
    "paid_for",
    "alt_authority",
    "follows",
    "consolidated",
];

/// The signed tier, ranked above every other link (item
/// 3): transactions several wallets signed and coins consolidated into one
/// seller.
pub const SIGNED: [&str; 2] = ["co_signed", "consolidated"];

/// A type's rank: 0 the signed tier, 1 other paper trails, 2 behaviour.
pub fn tier(kind: &str) -> u8 {
    if SIGNED.contains(&kind) {
        0
    } else if of(kind).is_some_and(|t| t.channel == Channel::Ownership) {
        1
    } else {
        2
    }
}

/// A tier in words.
pub fn tier_word(kind: &str) -> &'static str {
    match tier(kind) {
        0 => "signed",
        1 => "paper_trail",
        _ => "behaviour",
    }
}

/// The strengths a type can take (its error rate is measured at each).
pub fn strengths(kind: &str) -> &'static [Strength] {
    use Strength::{Moderate as M, Strong as S, Weak as W};
    match kind {
        "funded" | "sent" | "rent_to" | "paid_for" | "same_tx" | "alt_authority" | "co_signed"
        | "consolidated" | "same_deposit" => &[S, M],
        "shared_funder" | "shared_sender" | "shared_alt_authority" => &[M],
        "shared_destination" | "same_settings" | "shared_alt" | "funded_via" => &[M, W],
        "funded_back" => &[W],
        "co_entry" | "co_exit" | "common_sweep" => &[S, M, W],
        "co_excite" | "rare_overlap" | "same_playbook" | "exit_level" | "split_buy" => &[M, W],
        _ => &[W],
    }
}

/// The method cards: what each method does, how it is checked, its known
/// failure modes and the alternative explanation.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Method {
    pub name: &'static str,
    pub title: &'static str,
    pub does: &'static str,
    pub checked: &'static str,
    pub fails: &'static str,
}

pub const METHODS: &[Method] = &[
    Method {
        name: "co_trading",
        title: "Moving together (timing)",
        does: "Counts the coins two wallets entered (or sold) within a few slots of each other in graduates' early windows, against what chance gives when each wallet's timing is shuffled only inside a small window around its own moment (narrow near the launch, wider later), and keeps pairs whose excess survives a false-discovery-rate control.",
        checked: "On synthetic tapes with no planted structure the method finds (almost) nothing; on planted pairs it finds them. On real wallets its error rate comes from the validation report: wallets joined by a paper trail, with every funding-derived input hidden, on later graduates than any fitting, by activity.",
        fails: "Bots reacting to the same public signal, copy-traders (tested for: a steady lead is reported as following, not moving together), and launch-time crowds (left out).",
    },
    Method {
        name: "fingerprints",
        title: "How trades were sent",
        does: "Compares how transactions were built: who paid the fee, the address lookup tables used and who controls them, and the compute, tip and program settings, each with how many wallets use it (its base rate). Settings common to many wallets are a trading app's defaults (software), never a link.",
        checked: "Base rates are counted from the tape itself on every run.",
        fails: "Trading apps and bot templates share settings and tables; relayers pay fees for many users.",
    },
    Method {
        name: "destinations",
        title: "Where SOL went",
        does: "Follows SOL and closed accounts' rent from the trades' transactions to their first destination; two wallets paying the same receiver are linked only if the receiver doesn't act for many people.",
        checked: "Receivers paid by many wallets are left out; others are checked on chain (the relayer rule) before their links count as moderate.",
        fails: "Exchanges collect from many customers; this isn't checked per exchange.",
    },
    Method {
        name: "funding",
        title: "Who sent the first SOL",
        does: "Each wallet's first incoming SOL, read once and kept (the ownership map's funders); a funder of many wallets makes no link.",
        checked: "The funding transaction is kept as evidence.",
        fails: "Exchanges and faucets fund many unrelated wallets (left out by their count).",
    },
    Method {
        name: "ownership_map",
        title: "The ownership map's links",
        does: "The links ownership/1 found between a coin's largest holders (funding, transfers, fee payers, one transaction or slot, split supplies), carried over with their transactions.",
        checked: "As documented in ownership/1.",
        fails: "Same-slot buying and split balances are behaviour (coordination), not a paper trail.",
    },
    Method {
        name: "excitation",
        title: "Moving together, minutes apart",
        does: "Counts the coins in which one wallet traded within a lag of the other (5 s to 5 min, entries near entries and exits near exits), against what chance gives when one wallet's moment is replaced by a random moment of the coin's own crowd (so bursts where many wallets pile in count for little) or by its own usual timing; the best lag is kept with a correction for trying several, and a false-discovery-rate control. A steady, tight lead is reported as following (copy-trading), not moving together.",
        checked: "On synthetic tapes with crowds that pile into price moves, bots with steady reaction times and copy-traders, it finds (almost) nothing; operators trading minutes apart are found. Its error rate on real wallets needs the masked-funding validation (not yet measured).",
        fails: "Wallets reacting with different delays to the same outside signal (a post or an alert the tape can't see); coins where only two wallets trade.",
    },
    Method {
        name: "overlap",
        title: "The same uncommon coins",
        does: "Weighs the coins two wallets both traded by how few wallets traded them (Adamic-Adar) and compares the total with what the two would share if one of them had picked as many coins, by popularity, among those that graduated while it was active; the shared coins must span two days or more.",
        checked: "On synthetic tapes where wallets pick coins by popularity in bursts of activity, it finds (almost) nothing; planted pairs sharing uncommon coins are found.",
        fails: "Shared interests: one narrative, one caller channel or one launchpad followed by several people.",
    },
    Method {
        name: "playbooks",
        title: "The same way of playing a coin",
        does: "Sums up each wallet's play in each coin (how soon it entered, how much SOL, how many buys, how soon it first sold, at what gain, how much it sold) and counts the coins in which two wallets played the same way, against the coin's crowd and each wallet's own habits. Playbooks that many wallets repeat are trading apps' or bots' defaults: software, never evidence.",
        checked: "Base rates are counted on every run; on synthetic tapes with template bots and crowds it finds (almost) nothing.",
        fails: "Two people using the same app with the same custom settings.",
    },
    Method {
        name: "lifecycle",
        title: "Same price levels, split buys, same lifetimes",
        does: "Exits at the same price level at different moments (against the coin's crowd and each wallet's take-profit habits); buys within minutes that split one amount (equal parts, or parts adding up to a round amount; amounts many wallets use don't count); and, for pairs other evidence names, wallets starting or stopping within hours of each other (never from funding or wallet creation).",
        checked: "On synthetic crowds it finds (almost) nothing; planted operators are found.",
        fails: "App take-profit defaults, round price levels, buy-size habits, market-wide events.",
    },
    Method {
        name: "rhythm",
        title: "Operator rhythm",
        does: "From trade histories read for candidate wallets: their active hours, the gaps between their trades and the long pauses they share, compared with every other pair of wallets read (asked only of pairs other evidence names).",
        checked: "The base rate is the population's own, measured on every run.",
        fails: "Time zones and routines are shared by many people; bots never pause.",
    },
    Method {
        name: "groups",
        title: "Groups",
        does: "Joins wallets into groups from moderate or strong links only: a core of wallets all linked to each other, then wallets linked to at least two of the core; groups never merge through one link, have a size cap, and carry a leave-one-out score (does the group hold if any one member, coin or transaction is left out).",
        checked: "A collapse alarm watches for links joining most wallets into one component (the known failure of naive clustering).",
        fails: "A shared service missed by the hub checks can join unrelated wallets.",
    },
    Method {
        name: "co_signed",
        title: "Signed together, and consolidated then sold",
        does: "The strongest tier, ranked above every other link: transactions in which several wallets each traded (every one of them had to sign), the signers of transfers the brain read again, and a coin sent by several wallets to one that then sold it.",
        checked: "Signatures are checked against the transaction's own required signers; a transaction with more trading wallets than signatures (a program acting for one of them) links nobody; a consolidation needs each transfer decoded by the brain from the transaction itself.",
        fails: "Custodial bots and tools holding several people's keys; desks selling for clients.",
    },
    Method {
        name: "money_paths",
        title: "Money paths (a few hops)",
        does: "For candidates only (wallets in behavioural or fingerprint links, the strongest first), follows each wallet's first SOL back a few hops and the SOL it sent on one hop, stopping at exchanges (a labelled registry), services (the relayer rule) and wallets that funded or were paid by many. Two wallets whose funding meets (or one of whose first SOL traces back to the other), or who sent SOL to the same private wallet, are linked, with every transfer on the way.",
        checked: "Helius's transfer lists are only searched: every transfer a link shows is read again from its transaction and decoded by the brain before the link counts.",
        fails: "A common source a few hops back can be a payment app or desk the registry doesn't know; only the newest 100 transfers of a receiver are read.",
    },
    Method {
        name: "exchange_deposits",
        title: "Exchange deposit addresses",
        does: "An address that forwards what it receives, in full and within a day, to one exchange's wallets is that exchange's deposit address (Victor 2020's test). Two wallets paying into one are linked only for an exchange listed by the owner whose check shows its Solana deposit addresses are per customer; shared or memo-told deposits never link.",
        checked: "The per-exchange check samples deposits sweeping into the exchange's labelled hot wallets (at least five deposit addresses, none told apart by memo, the median paid by three wallets or fewer); every answer is kept.",
        fails: "A customer's address paid by others, and addresses made to look like deposits (forwarding to an exchange) to join someone else's wallets; capped at five payers.",
    },
];

/// A link between two addresses: `from` and `to` as its type reads ("from
/// funded to"; undirected types keep the smaller id first).
#[derive(Clone, Debug, PartialEq)]
pub struct Link {
    pub from: Id,
    pub to: Id,
    pub kind: &'static str,
    pub strength: Strength,
    pub via: Option<Id>,
    /// Coins (indexes into the tape) the evidence comes from.
    pub coins: BTreeSet<u32>,
    /// Transactions that show it (signatures).
    pub txs: BTreeSet<String>,
    /// The stored answers (evidence hashes, hex) they were read from.
    pub evs: BTreeSet<String>,
    /// How many wallets use what the link shares (a table's, a setting's,
    /// a receiver's or a payer's users): its base rate.
    pub base: Option<usize>,
    /// For co-trading links: the statistic.
    pub stat: Option<Stat>,
    /// Whether the shared third wallet was read by the relayer rule
    /// (`Some(false)`: read, not a service; `None`: not read).
    pub via_checked: Option<bool>,
    /// Swaps the link rests on, whose transactions and answers are read
    /// back after the analysis (into `txs` and `evs`).
    pub refs: BTreeSet<Ref>,
    /// A pattern method's own facts (items 4–8: its lag, weights,
    /// playbooks, similarities), stored with the link.
    pub facts: Option<serde_json::Value>,
    /// The transfers a money-path link follows, in order.
    pub path: Vec<PathHop>,
    /// What else the link's method found (a receiver's class, a meeting
    /// point, an exchange).
    pub extra: serde_json::Value,
}

/// One transfer on a money path: `from` sent `to` SOL (or the coin):
/// `amount` raw units of `mint` (lamports for SOL), with the token's
/// decimals and symbol where known.
#[derive(Clone, Debug, PartialEq)]
pub struct PathHop {
    pub from: Id,
    pub to: Id,
    pub sig: String,
    pub at: i64,
    pub amount: u64,
    pub mint: String,
    pub decimals: Option<u8>,
    pub symbol: Option<String>,
}

/// A co-trading link's statistic.
#[derive(Clone, Debug, PartialEq)]
pub struct Stat {
    pub shared: usize,
    pub support: usize,
    pub expected: f64,
    pub p: f64,
    pub q: f64,
    pub stratum: usize,
    pub same_slot: usize,
    pub from_first: usize,
    pub to_first: usize,
    pub delta: i64,
    /// Survives leaving any one of its coins out.
    pub robust: bool,
}

impl Link {
    pub fn new(from: Id, to: Id, kind: &'static str, strength: Strength) -> Link {
        Link {
            from,
            to,
            kind,
            strength,
            via: None,
            coins: BTreeSet::new(),
            txs: BTreeSet::new(),
            evs: BTreeSet::new(),
            base: None,
            stat: None,
            via_checked: None,
            refs: BTreeSet::new(),
            facts: None,
            path: vec![],
            extra: serde_json::Value::Null,
        }
    }

    pub fn ty(&self) -> &'static Type {
        of(self.kind).unwrap_or(&TYPES[0])
    }

    pub fn channel(&self) -> Channel {
        self.ty().channel
    }

    /// The unordered pair.
    pub fn pair(&self) -> (Id, Id) {
        (self.from.min(self.to), self.from.max(self.to))
    }

    /// Whether its ends differ ([`DIRECTED`]).
    pub fn directed(&self) -> bool {
        DIRECTED.contains(&self.kind)
    }

    /// The merge key: the ends (in order for a directed type), type, via.
    pub fn key(&self) -> (Id, Id, &'static str, Option<Id>) {
        let (a, b) = if self.directed() {
            (self.from, self.to)
        } else {
            self.pair()
        };
        (a, b, self.kind, self.via)
    }

    /// Joins another link with the same key into this one.
    pub fn absorb(&mut self, o: Link) {
        self.strength = self.strength.max(o.strength);
        self.coins.extend(o.coins);
        self.txs.extend(o.txs);
        self.evs.extend(o.evs);
        self.refs.extend(o.refs);
        self.base = match (self.base, o.base) {
            (Some(a), Some(b)) => Some(a.max(b)),
            (a, b) => a.or(b),
        };
        if self.stat.is_none() {
            self.stat = o.stat;
        }
        if self.facts.is_none() {
            self.facts = o.facts;
        }
        if self.path.is_empty() {
            self.path = o.path;
        }
        if self.extra.is_null() {
            self.extra = o.extra;
        }
        self.via_checked = match (self.via_checked, o.via_checked) {
            (Some(a), Some(b)) => Some(a && b),
            (a, b) => a.or(b),
        };
    }
}

/// Words for a link, wallets shortened by `short`.
pub fn words(l: &Link, short: &dyn Fn(Id) -> String, coins_in_span: usize) -> String {
    let (a, b) = (short(l.from), short(l.to));
    let via = l.via.map(short).unwrap_or_default();
    let base = l
        .base
        .map(|n| {
            format!(
                " ({n} wallet{} use{} it)",
                if n == 1 { "" } else { "s" },
                if n == 1 { "s" } else { "" }
            )
        })
        .unwrap_or_default();
    match l.kind {
        "funded" => format!("{a} sent {b} its first SOL"),
        "shared_funder" => {
            format!("{a} and {b} got their first SOL from the same wallet ({via}) within 72 hours")
        }
        "sent" => format!("{a} sent {b} SOL or the coin"),
        "rent_to" => format!("{a} sent the rent of its closed token accounts to {b}"),
        "shared_destination" => format!("{a} and {b} both sent SOL or rent to {via}{base}"),
        "shared_sender" => format!("{a} and {b} both first got the coin from {via}"),
        "paid_for" => format!("{a} paid the fee of {b}'s trade{base}"),
        "same_tx" => format!("{a} and {b} got the coin in one transaction"),
        "alt_authority" => format!("{b}'s trades use a lookup table {a} controls{base}"),
        "shared_alt_authority" => {
            format!("{a} and {b} use lookup tables controlled by the same wallet ({via})")
        }
        "co_entry" | "co_exit" => {
            let s = l.stat.as_ref();
            let (k, d, e) =
                s.map(|s| (s.support, s.delta, s.expected))
                    .unwrap_or((l.coins.len(), 0, 0.0));
            let verb = if l.kind == "co_entry" {
                "entered"
            } else {
                "sold"
            };
            let shared = s.map(|s| s.shared).unwrap_or(k);
            format!(
                "{a} and {b} {verb} {k} of the {shared} coins both traded within {d} slot{} of each other (chance alone: about {e:.1}; {coins_in_span} coins read)",
                if d == 1 { "" } else { "s" }
            )
        }
        "follows" => {
            let n = l.coins.len();
            format!("{b} entered {n} of the same coins a few slots after {a}, steadily")
        }
        "same_slot" => format!("{a} and {b} bought the coin in the same slot"),
        "same_settings" => format!("{a} and {b} sent trades with the same uncommon settings{base}"),
        "shared_alt" => format!("{a} and {b} use the same lookup table ({via}){base}"),
        "shared_payer" => format!("{via} paid the fees of both {a}'s and {b}'s trades"),
        "split" => format!("{a} and {b} hold the same amount, part of a split supply"),
        "co_excite" => {
            let s = l.stat.as_ref();
            let (k, n, e) = s.map(|s| (s.support, s.shared, s.expected)).unwrap_or((
                l.coins.len(),
                l.coins.len(),
                0.0,
            ));
            let lag = l
                .facts
                .as_ref()
                .and_then(|f| f["scale_s"].as_f64())
                .unwrap_or(0.0);
            format!(
                "{a} and {b} traded {k} of the {n} coins both traded within {lag:.0} s of each other (chance alone: about {e:.1}; {coins_in_span} coins read)"
            )
        }
        "rare_overlap" => {
            let f = l.facts.clone().unwrap_or_default();
            format!(
                "{a} and {b} both traded {} uncommon coins over {} days (the rarest traded by {} wallets)",
                f["shared_coins"], f["days"], f["rarest_popularity"]
            )
        }
        "same_playbook" => {
            let k = l.stat.as_ref().map_or(l.coins.len(), |s| s.support);
            format!("{a} and {b} played {k} of the same coins the same uncommon way")
        }
        "exit_level" => {
            let k = l.stat.as_ref().map_or(l.coins.len(), |s| s.support);
            format!(
                "{a} and {b} first sold {k} of the same coins at the same price level, at different moments"
            )
        }
        "split_buy" => {
            let k = l.stat.as_ref().map_or(l.coins.len(), |s| s.support);
            format!(
                "{a} and {b} bought {k} of the same coins within minutes with amounts that split one amount"
            )
        }
        "same_lifecycle" => {
            format!("{a} and {b} started or stopped trading within hours of each other")
        }
        "same_rhythm" => {
            format!("{a} and {b} trade in the same hours, with the same gaps and pauses")
        }
        "co_signed" => format!("{a} and {b} signed the same transaction"),
        "consolidated" => {
            // `base` counts every sender, this link's own wallet included.
            let others = l.base.unwrap_or(2).saturating_sub(1).max(1);
            format!(
                "{a} sent the coin to {b}, which sold it; {others} other wallet{} did the same into {b}",
                if others == 1 { "" } else { "s" }
            )
        }
        "funded_via" => {
            let n = l.path.len();
            format!("{a}'s and {b}'s first SOL both trace back to {via} ({n} transfers in all)")
        }
        "funded_back" => {
            let n = l.path.len();
            format!("{b}'s first SOL traces back to {a}, {n} transfers back")
        }
        "common_sweep" => format!("{a} and {b} both sent SOL to {via}{base}"),
        "same_deposit" => {
            let ex = l.extra["receiver"]["exchange"]
                .as_str()
                .and_then(super::exchanges::exchange)
                .map(|e| e.name)
                .unwrap_or("an exchange");
            format!("{a} and {b} both paid into the same {ex} deposit address ({via}){base}")
        }
        _ => format!("{a} and {b} are linked"),
    }
}

/// The strength of a co-trading link from its adjusted chance and support.
pub fn stat_strength(q: f64, support: usize) -> Strength {
    if q <= 0.001 && support >= 10 {
        Strength::Strong
    } else if q <= 0.01 {
        Strength::Moderate
    } else {
        Strength::Weak
    }
}

/// The strength of a link through something `n` wallets use: strong at
/// three or fewer, moderate below the hub threshold.
pub fn private_strength(n: usize) -> Strength {
    if n <= 3 {
        Strength::Strong
    } else {
        Strength::Moderate
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_type_is_documented_once_with_an_alternative() {
        let mut names: Vec<&str> = TYPES.iter().map(|t| t.name).collect();
        names.sort_unstable();
        let n = names.len();
        names.dedup();
        assert_eq!(n, names.len());
        for t in TYPES {
            assert!(!t.alternative.is_empty(), "{}", t.name);
            assert!(
                METHODS.iter().any(|m| m.name == t.method),
                "{} has a method card",
                t.name
            );
            // No certainty or intent words anywhere.
            for w in [t.about, t.strength, t.alternative] {
                let l = w.to_lowercase();
                for bad in ["certain", "insider", "scam", "fraud", "manipulat"] {
                    assert!(!l.contains(bad), "{}: {bad}", t.name);
                }
            }
        }
        for t in [
            "co_entry",
            "co_exit",
            "follows",
            "same_slot",
            "same_settings",
            "shared_alt",
            "shared_payer",
            "split",
        ] {
            assert_eq!(of(t).unwrap().channel, Channel::Coordination, "{t}");
        }
        for t in [
            "funded",
            "sent",
            "paid_for",
            "same_tx",
            "alt_authority",
            "co_signed",
            "consolidated",
            "funded_via",
            "funded_back",
            "common_sweep",
            "same_deposit",
        ] {
            assert_eq!(of(t).unwrap().channel, Channel::Ownership, "{t}");
        }
        // Item 3: the signed tier ranks above every other link.
        assert_eq!((tier("co_signed"), tier("consolidated")), (0, 0));
        assert_eq!((tier("funded"), tier("same_deposit")), (1, 1));
        assert_eq!(tier("co_entry"), 2);
        assert_eq!(tier_word("co_signed"), "signed");
        assert!(DIRECTED.contains(&"consolidated"));
    }

    #[test]
    fn strengths_follow_their_rules_and_links_merge() {
        assert_eq!(stat_strength(0.0005, 12), Strength::Strong);
        assert_eq!(stat_strength(0.0005, 6), Strength::Moderate);
        assert_eq!(stat_strength(0.03, 20), Strength::Weak);
        assert_eq!(private_strength(3), Strength::Strong);
        assert_eq!(private_strength(4), Strength::Moderate);
        let mut a = Link::new(2, 1, "sent", Strength::Moderate);
        a.txs.insert("t1".into());
        let mut b = Link::new(2, 1, "sent", Strength::Strong);
        b.txs.insert("t2".into());
        b.base = Some(2);
        assert_eq!(a.key(), b.key());
        a.absorb(b);
        assert_eq!(a.strength, Strength::Strong);
        assert_eq!(a.txs.len(), 2);
        assert_eq!(a.pair(), (1, 2));
        let w = words(&a, &|i| format!("W{i}"), 10);
        assert_eq!(w, "W2 sent W1 SOL or the coin");
        // F11: opposite directions of a directed type are two links; an
        // undirected type is one either way.
        let back = Link::new(1, 2, "sent", Strength::Strong);
        assert_ne!(a.key(), back.key());
        let x = Link::new(1, 2, "co_entry", Strength::Weak);
        let y = Link::new(2, 1, "co_entry", Strength::Weak);
        assert_eq!(x.key(), y.key());
        // F13: every type's strengths include the ones its rule can give.
        assert_eq!(
            strengths("same_settings"),
            &[Strength::Moderate, Strength::Weak]
        );
        assert_eq!(strengths("co_entry").len(), 3);
        for t in TYPES {
            assert!(!strengths(t.name).is_empty(), "{}", t.name);
        }
    }

    /// Review F15: a consolidation's words count the other senders, not the
    /// link's own wallet.
    #[test]
    fn consolidated_words_count_the_others() {
        let sh = |i: Id| format!("W{i}");
        let mut l = Link::new(1, 9, "consolidated", Strength::Strong);
        l.base = Some(2);
        assert_eq!(
            words(&l, &sh, 1),
            "W1 sent the coin to W9, which sold it; 1 other wallet did the same into W9"
        );
        l.base = Some(4);
        assert!(words(&l, &sh, 1).ends_with("; 3 other wallets did the same into W9"));
        l.base = None;
        assert!(words(&l, &sh, 1).contains("; 1 other wallet did"));
    }
}

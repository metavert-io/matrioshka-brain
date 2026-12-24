//! `mb narratives` (owner): the narratives' look-back, which reads what came
//! before the narratives' reader's window so they don't start from nothing.
//!
//! - `mb narratives backfill plan [--days 14]`: what a look-back would read
//!   and cost (coins, model dollars, Solana credits, fetches, culture
//!   reads); a dry run, nothing read or written.
//! - `mb narratives backfill start [--days 14]`: starts it (or resumes a
//!   stopped one, or extends a finished one to more days). Nothing runs
//!   until this.
//! - `mb narratives backfill status`: how far it got and why it waits.
//! - `mb narratives backfill stop`: stops it; its progress stays.
//! - `mb narratives breadth [<slug>] [--days N]` and `mb narratives rotation
//!   [--level big|culture]` (anyone): narrative breadth (`breadth.rs`).
//!
//! And the narratives by a measure: `mb narratives now|coins|volume`
//! (`narr_views.rs`).

use clap::Subcommand;
use serde_json::{Value, json};

use crate::share::{plain, utc};
use crate::{Api, print};

#[derive(Subcommand, Debug, PartialEq)]
pub enum NarrativesCmd {
    /// The look-back over the days before the oldest stored graduation.
    Backfill {
        #[command(subcommand)]
        cmd: BackfillCmd,
    },
    /// How broad narratives' early buying is (anyone): every narrative, or one by its slug.
    Breadth(crate::breadth::BreadthArgs),
    /// Where narratives' early buyers went from last week to this week (anyone).
    Rotation(crate::breadth::RotationArgs),
    /// The narratives ranked by a measure (narr_views.rs).
    Now {
        #[arg(long, default_value_t = 7, value_parser = clap::value_parser!(i64).range(1..=28))]
        days: i64,
        #[arg(long, default_value = "people", value_parser = crate::narr_views::BY)]
        by: String,
        #[arg(long, default_value_t = 20)]
        limit: usize,
    },
    /// A narrative's coins sized by a measure (narr_views.rs).
    Coins {
        slug: String,
        #[arg(long, default_value_t = 7, value_parser = clap::value_parser!(i64).range(1..=28))]
        days: i64,
        #[arg(long, default_value = "people", value_parser = crate::narr_views::BY)]
        by: String,
        #[arg(long, default_value_t = 30, value_parser = clap::value_parser!(i64).range(1..=60))]
        top: i64,
    },
    /// The volume reads: settings, today's calls, the latest reads (narr_views.rs).
    Volume,
}

#[derive(Subcommand, Debug, PartialEq)]
pub enum BackfillCmd {
    /// What a look-back would read and cost (nothing is read or written).
    Plan {
        #[arg(long, default_value_t = 14)]
        days: i64,
    },
    /// Starts (or resumes, or extends) the look-back.
    Start {
        #[arg(long, default_value_t = 14)]
        days: i64,
    },
    /// How far it got and why it waits.
    Status,
    /// Stops it (its progress stays; start resumes it).
    Stop,
}

const BASE: &str = "/community/owner/narratives/backfill";

pub async fn narratives(api: &Api, json: bool, cmd: NarrativesCmd) -> anyhow::Result<()> {
    let cmd = match cmd {
        NarrativesCmd::Backfill { cmd } => cmd,
        NarrativesCmd::Breadth(a) => return crate::breadth::breadth(api, json, a).await,
        NarrativesCmd::Rotation(a) => return crate::breadth::rotation(api, json, a).await,
        other => return crate::narr_views::run(api, json, other).await,
    };
    match cmd {
        BackfillCmd::Plan { days } => {
            let v = api.get(&format!("{BASE}/plan?days={days}")).await?;
            print(json, &v, print_plan);
        }
        BackfillCmd::Start { days } => {
            let v = api
                .post(&format!("{BASE}/start"), json!({"days": days}))
                .await?;
            print(json, &v, print_status);
        }
        BackfillCmd::Status => {
            let v = api.get(BASE).await?;
            print(json, &v, print_status);
        }
        BackfillCmd::Stop => {
            let v = api.post(&format!("{BASE}/stop"), json!({})).await?;
            print(json, &v, print_status);
        }
    }
    Ok(())
}

fn print_plan(v: &Value) {
    println!("{}", plain(&v["words"]));
    println!(
        "window: {} to {} ({})",
        utc(&v["window"]["from"]),
        utc(&v["window"]["to"]),
        plain(&v["window"]["anchor"])
    );
    println!(
        "stored graduates older than the reader's window, to read: {}",
        plain(&v["stored"]["to_read"])
    );
    let ch = &v["chain"];
    println!(
        "chain: about {} graduations a day ({}), {} transactions a graduation; about {} graduates in the window, {} to find ({} days back)",
        plain(&ch["graduations_a_day"]),
        plain(&ch["rate_from"]),
        plain(&ch["transactions_a_graduation"]),
        plain(&ch["graduates_estimated"]),
        plain(&ch["graduates_to_find"]),
        plain(&ch["days_covered"])
    );
    println!(
        "  credits: about {} over about {} days ({} a day; the look-back stops each day at {} of the day's {}); the whole window would take {}",
        plain(&ch["credits"]),
        plain(&ch["days"]),
        plain(&ch["credits_a_day"]),
        plain(&ch["stops_at_day_total"]),
        plain(&ch["daily_cap"]),
        plain(&ch["whole_window"]["credits"])
    );
    let m = &v["model"];
    println!(
        "model: {} coins at about ${} each ({}): ${} for all; budget ${} reads {} over {} days ({} a day), {} left unread; ${} would read them all",
        plain(&m["coins"]),
        plain(&m["per_coin_usd"]),
        plain(&m["cost_from"]),
        plain(&m["cost_usd"]),
        plain(&m["budget_usd"]),
        plain(&m["will_read"]),
        plain(&m["days"]),
        plain(&m["per_day"]),
        plain(&m["left_unread"]),
        plain(&m["budget_for_all_usd"])
    );
    println!(
        "fetches: about {} ({} a day)",
        plain(&v["fetches"]["estimated"]),
        plain(&v["fetches"]["per_day"])
    );
    println!(
        "culture: {} Wikipedia lists, about {} series reads",
        plain(&v["culture"]["wikipedia_lists"]),
        plain(&v["culture"]["series_reads"])
    );
    println!(
        "substance: {} (about {} coins claiming software)",
        if v["substance"]["on"] == true {
            "on"
        } else {
            "off"
        },
        plain(&v["substance"]["claims_estimated"])
    );
    println!("nothing was read or written");
}

fn print_status(v: &Value) {
    println!("{}", plain(&v["words"]));
    if v["run"].is_null() {
        return;
    }
    let r = &v["run"];
    println!(
        "state: {}; window {} to {}; started {} by {}",
        plain(&r["state"]),
        utc(&r["window_from"]),
        utc(&r["anchor_at"]),
        utc(&r["started_at"]),
        plain(&r["started_by"])
    );
    if !r["waiting"].is_null() {
        println!("waiting: {}", plain(&r["waiting"]));
    }
    let ch = &v["chain"];
    println!(
        "chain: {} (reached {}); {} signatures, {} transactions, {} unreadable; {} graduates found, {} named; {} of {} credits today",
        if ch["done"] == true {
            "done"
        } else {
            "paging back"
        },
        utc(&ch["reached"]),
        plain(&ch["signatures"]),
        plain(&ch["transactions"]),
        plain(&ch["unreadable"]),
        plain(&ch["graduates_found"]),
        plain(&ch["names_read"]),
        plain(&ch["credits_today"]),
        plain(&ch["allowance"])
    );
    let l = &v["later"];
    println!(
        "pools read later: {} ({} alive, {} dying, {} dead)",
        plain(&l["read"]),
        plain(&l["alive"]),
        plain(&l["dying"]),
        plain(&l["dead"])
    );
    let rd = &v["reading"];
    println!(
        "read: {} stored ({} left), {} found on chain ({} left); today {} of {}; ${} of ${}",
        plain(&rd["stored"]["read"]),
        plain(&rd["stored"]["left"]),
        plain(&rd["chain"]["read"]),
        plain(&rd["chain"]["left"]),
        plain(&rd["today"]),
        plain(&rd["per_day"]),
        plain(&rd["spent_usd"]),
        plain(&rd["budget_usd"])
    );
    if v["culture"].is_object() {
        println!(
            "culture: Wikipedia lists {} left of {}; series read: Wikipedia {}, GDELT {}",
            plain(&v["culture"]["wikipedia_lists"]["left"]),
            plain(&v["culture"]["wikipedia_lists"]["days"]),
            plain(&v["culture"]["series"]["wikipedia"]),
            plain(&v["culture"]["series"]["gdelt"])
        );
    }
    println!(
        "substance: {}; {} checked, {} claim software",
        if v["substance"]["on"] == true {
            "on"
        } else {
            "off"
        },
        plain(&v["substance"]["checked"]),
        plain(&v["substance"]["claim_software"])
    );
}

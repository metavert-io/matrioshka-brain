//! `mb wallets …`: Wallet Forensics (`ownership/2`) through the
//! `GET /api/v1/wallets/…` routes. For now the section is for MATRIOSHKA
//! holders, so every command needs a token: the owner's (`MB_OWNER_TOKEN`),
//! an agent's (`MB_AGENT_TOKEN`), or a developer key (`--dev-key`,
//! `MB_DEV_KEY`) whose wallet holds plus stakes at least
//! `community.wallets.min_hold` MATRIOSHKA; without one the brain says so
//! (401), and below the minimum (403).
//!
//! - `mb wallets show <address> [--deep]`: a wallet's role, activity in
//!   graduates' early windows, its groups and links with their evidence,
//!   strength, error rate and alternative explanation (`--deep`: every
//!   link and transaction);
//! - `mb wallets together <a> <b>`: do two wallets move together?;
//! - `mb wallets coin <mint>`: which windows were read, the early buyers'
//!   roles and the groups among them;
//! - `mb wallets methods`: the method cards and the latest run;
//! - `mb wallets scan [--channel all|ownership|coordination] [--tier
//!   signed|paper_trail|behaviour] [--family F] [--min-size N] [--sort
//!   strength|size|coins|recent] [--limit N] [--offset N]`: the coordination
//!   scanner, the latest run's groups ordered by the strength of their
//!   evidence with the coins their members bought early together;
//! - `mb wallets group <id>`: one group, its members and those coins;
//! - `mb wallets life <mint>`: a coin's whole life since it graduated.
//! - `mb wallets reports [--limit N]`: the newest graduates whose early
//!   trading has been read, with how many of their buyers are joined by
//!   money or moving together;
//! - `mb wallets validation [--md]`: the latest validation report (what was
//!   measured, on what data, the error rates, failure examples); `--md`
//!   prints its Markdown page (`/api/v1/wallets/validation.md`; before any
//!   pass, the page says so), `--json` the whole JSON answer;
//! - `mb wallets validate` (owner): a validation pass now;
//! - `mb wallets pairs --out <dir>` (owner): the latest training export
//!   (`pairs.csv` and `pairs.meta.json`) for `make pairs` in `trainer/`;
//! - `mb wallets model [install <dir>]` (owner): the pairwise model, or
//!   install the trainer's artifact.
//!
//! Words shorten wallets; `--json` prints the whole answer.

use anyhow::Context;
use base64::Engine;
use clap::Subcommand;
use serde_json::{Value, json};

use crate::share::plain;
use crate::{Api, print};

#[derive(Subcommand, Debug, PartialEq)]
pub enum WalletsCmd {
    /// A wallet: role, activity, groups and links.
    Show {
        address: String,
        /// Every link and transaction.
        #[arg(long)]
        deep: bool,
    },
    /// Do two wallets move together, or share a paper trail?
    Together { a: String, b: String },
    /// A coin: which early windows were read, its early buyers' roles and groups.
    Coin { mint: String },
    /// A coin's whole life: trading in circles, the creator's powers, fees and other coins, the first buyers, whether the pool can be emptied; who holds it now, linked holders, equal splits, parked coins, wallets selling out together.
    Life { mint: String },
    /// The methods, how they're checked, and the latest run.
    Methods,
    /// The coordination scanner: the latest run's groups, filtered, ordered by the strength of their evidence.
    Scan {
        /// all, ownership (paper trails) or coordination (moving together).
        #[arg(long, value_parser = ["all", "ownership", "coordination"])]
        channel: Option<String>,
        /// The groups' best link tier.
        #[arg(long, value_parser = ["signed", "paper_trail", "behaviour"])]
        tier: Option<String>,
        /// One evidence family (funding, transfer, timing, settings, holdings…).
        #[arg(long, value_parser = family)]
        family: Option<String>,
        /// Groups of at least this many wallets (default 2).
        #[arg(long)]
        min_size: Option<u32>,
        #[arg(long, value_parser = ["strength", "size", "coins", "recent"])]
        sort: Option<String>,
        /// Groups per page (default 24, at most 100).
        #[arg(long)]
        limit: Option<u32>,
        #[arg(long)]
        offset: Option<u32>,
    },
    /// A group: its members, links and the coins they bought early together.
    Group {
        /// The group's id, as the scanner or a wallet's answer gives it.
        #[arg(value_parser = group_id)]
        id: String,
    },
    /// The recent reports: the newest graduates read, and how many of their early buyers are linked.
    Reports {
        /// How many (default 24, at most 60).
        #[arg(long)]
        limit: Option<u32>,
    },
    /// The latest validation report: what was measured, on what data, the error rates.
    Validation {
        /// Print the report's Markdown page.
        #[arg(long)]
        md: bool,
    },
    /// Run a validation pass now (owner).
    Validate,
    /// Write the latest training export to <dir>/pairs.csv and pairs.meta.json (owner).
    Pairs {
        #[arg(long)]
        out: String,
    },
    /// The pairwise model (owner): show it, or `install <dir>` (the trainer's model/).
    Model {
        #[command(subcommand)]
        cmd: Option<ModelCmd>,
    },
}

#[derive(Subcommand, Debug, PartialEq)]
pub enum ModelCmd {
    /// Install an artifact directory written by `make pairs` (its model/).
    Install { dir: String },
}

/// A family name as the scanner takes it (letters and underscores; the
/// brain says which it knows).
fn family(s: &str) -> Result<String, String> {
    if !s.is_empty() && s.len() <= 40 && s.chars().all(|c| c.is_ascii_lowercase() || c == '_') {
        Ok(s.to_string())
    } else {
        Err("a family is a word like timing, settings or funding".into())
    }
}

/// The request's path.
/// A group id as the brain makes them (letters, digits, `_` and `-`, at
/// most 64): anything else is refused before it reaches a URL.
fn group_id(s: &str) -> Result<String, String> {
    let ok = !s.is_empty()
        && s.len() <= 64
        && s.chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-');
    if ok {
        Ok(s.to_string())
    } else {
        Err("a group id is letters, digits, _ and - (at most 64), as the scanner gives it".into())
    }
}

/// Seconds from graduation in words: before it (on the bonding curve) when
/// negative, never a spreadsheet-escaped number; `none` when there is none.
fn from_graduation(v: &Value) -> String {
    match v.as_f64() {
        Some(s) if s < 0.0 => format!("{} s before graduation", -s),
        Some(s) => format!("{s} s after graduation"),
        None => "none".into(),
    }
}

pub fn path(c: &WalletsCmd) -> String {
    match c {
        WalletsCmd::Scan {
            channel,
            tier,
            family,
            min_size,
            sort,
            limit,
            offset,
        } => {
            let mut q: Vec<String> = vec![];
            for (k, v) in [
                ("channel", channel.clone()),
                ("tier", tier.clone()),
                ("family", family.clone()),
                ("min_size", min_size.map(|x| x.to_string())),
                ("sort", sort.clone()),
                ("limit", limit.map(|x| x.to_string())),
                ("offset", offset.map(|x| x.to_string())),
            ] {
                if let Some(v) = v {
                    q.push(format!("{k}={v}"));
                }
            }
            if q.is_empty() {
                "/v1/wallets/scan".into()
            } else {
                format!("/v1/wallets/scan?{}", q.join("&"))
            }
        }
        WalletsCmd::Group { id } => format!("/v1/wallets/group/{id}"),
        WalletsCmd::Reports { limit } => match limit {
            Some(n) => format!("/v1/wallets/reports?limit={n}"),
            None => "/v1/wallets/reports".into(),
        },
        WalletsCmd::Show { address, deep } => {
            format!(
                "/v1/wallets/{address}{}",
                if *deep { "?deep=1" } else { "" }
            )
        }
        WalletsCmd::Together { a, b } => format!("/v1/wallets/{a}/together/{b}"),
        WalletsCmd::Coin { mint } => format!("/v1/wallets/coins/{mint}"),
        WalletsCmd::Life { mint } => format!("/v1/wallets/life/{mint}"),
        WalletsCmd::Methods => "/v1/wallets/methods".into(),
        WalletsCmd::Validation { .. } => "/v1/wallets/validation".into(),
        WalletsCmd::Validate => "/community/owner/forensics/validate".into(),
        WalletsCmd::Pairs { .. } => "/community/owner/forensics/pairs".into(),
        WalletsCmd::Model { .. } => "/community/owner/forensics/model".into(),
    }
}

/// The install request for an artifact directory: its three files.
pub fn install_body(dir: &std::path::Path) -> anyhow::Result<Value> {
    let read = |f: &str| {
        std::fs::read(dir.join(f)).with_context(|| format!("reading {f} in {}", dir.display()))
    };
    let manifest = String::from_utf8(read("manifest.toml")?).context("manifest.toml isn't text")?;
    let vectors =
        String::from_utf8(read("test_vectors.json")?).context("test_vectors.json isn't text")?;
    let model = base64::engine::general_purpose::STANDARD.encode(read("model.bin")?);
    // The trainer's report sits beside model/.
    let report = dir
        .parent()
        .map(|p| p.join("report.json"))
        .and_then(|p| std::fs::read_to_string(p).ok())
        .and_then(|t| serde_json::from_str::<Value>(&t).ok())
        .unwrap_or(Value::Null);
    Ok(json!({"manifest": manifest, "model": model, "test_vectors": vectors, "report": report}))
}

/// The report's Markdown page's path.
pub const VALIDATION_MD: &str = "/v1/wallets/validation.md";

/// The Markdown of a JSON validation answer: its page, or (no page, as
/// before any pass) a page with its headline.
pub fn markdown_of(v: &Value) -> String {
    match v["markdown"].as_str().filter(|m| !m.trim().is_empty()) {
        Some(m) => m.to_string(),
        None => format!(
            "# Wallet Forensics: validation report\n\n{}\n",
            v["headline"]
                .as_str()
                .unwrap_or("No validation report yet.")
        ),
    }
}

/// The report's Markdown page (F13): `GET /api/v1/wallets/validation.md`,
/// or from a brain without that route the JSON answer's page or headline.
async fn validation_md(api: &Api) -> anyhow::Result<String> {
    let mut r = api.http.get(format!("{}/api{VALIDATION_MD}", api.base));
    if let Some(t) = &api.token {
        r = r.bearer_auth(t);
    }
    let res = r
        .send()
        .await
        .with_context(|| format!("is the brain running at {}?", api.base))?;
    let status = res.status();
    if status.is_success() {
        return Ok(res.text().await?);
    }
    let v: Value = res.json().await.unwrap_or(Value::Null);
    if status.as_u16() != 404 || v["code"] == "off" {
        anyhow::bail!(
            "{status}: {}",
            v["error"].as_str().unwrap_or("request failed")
        );
    }
    Ok(markdown_of(
        &api.get(&path(&WalletsCmd::Validation { md: false }))
            .await?,
    ))
}

pub async fn wallets(api: &Api, json: bool, c: WalletsCmd) -> anyhow::Result<()> {
    let p = path(&c);
    match &c {
        // The page as text; with --json the whole JSON answer instead.
        WalletsCmd::Validation { md: true } if !json => {
            let text = validation_md(api).await?;
            print!("{text}");
            if !text.ends_with('\n') {
                println!();
            }
            return Ok(());
        }
        WalletsCmd::Validate => {
            let v = api.post(&p, json!({})).await?;
            print(json, &v, |v| println!("{}", plain(&v["words"])));
            return Ok(());
        }
        WalletsCmd::Model {
            cmd: Some(ModelCmd::Install { dir }),
        } => {
            let v = api
                .post(&p, install_body(std::path::Path::new(dir))?)
                .await?;
            print(json, &v, |v| {
                println!("installed {} ({})", plain(&v["name"]), plain(&v["hash"]));
                println!("{}", plain(&v["words"]));
            });
            return Ok(());
        }
        _ => {}
    }
    let v = api.get(&p).await?;
    match c {
        WalletsCmd::Validation { .. } => print(json, &v, print_validation),
        WalletsCmd::Pairs { out } => {
            let dir = std::path::Path::new(&out);
            std::fs::create_dir_all(dir)?;
            let csv = base64::engine::general_purpose::STANDARD
                .decode(v["csv"].as_str().unwrap_or(""))
                .context("the export's CSV isn't base64")?;
            std::fs::write(dir.join("pairs.csv"), &csv)?;
            std::fs::write(
                dir.join("pairs.meta.json"),
                serde_json::to_string_pretty(&v["meta"])? + "\n",
            )?;
            print(
                json,
                &json!({"report": v["report"], "rows": v["rows"], "dir": out}),
                |x| {
                    println!(
                        "wrote {} rows from validation report {} to {}/pairs.csv (train: cd trainer && make pairs PAIRS={}/pairs.csv)",
                        plain(&x["rows"]),
                        plain(&x["report"]),
                        plain(&x["dir"]),
                        plain(&x["dir"])
                    )
                },
            );
        }
        WalletsCmd::Model { .. } => print(json, &v, |v| println!("{}", plain(&v["words"]))),
        WalletsCmd::Validate => {}
        WalletsCmd::Show { .. } => print(json, &v, print_wallet),
        WalletsCmd::Together { .. } => print(json, &v, print_pair),
        WalletsCmd::Coin { .. } => print(json, &v, print_coin),
        WalletsCmd::Life { .. } => print(json, &v, print_life),
        WalletsCmd::Methods => print(json, &v, print_methods),
        WalletsCmd::Scan { .. } => print(json, &v, print_scan),
        WalletsCmd::Group { .. } => print(json, &v, print_group),
        WalletsCmd::Reports { .. } => print(json, &v, print_reports),
    }
    Ok(())
}

fn notes(v: &Value) {
    for n in v["words"]["notes"].as_array().into_iter().flatten() {
        println!("Note: {}", plain(n));
    }
}

fn print_links(v: &Value) {
    for l in v.as_array().into_iter().flatten() {
        println!(
            "  [{} {} {}] {}",
            plain(&l["channel"]),
            plain(&l["type"]),
            plain(&l["strength"]),
            plain(&l["words"])
        );
        println!(
            "      error rate: {}; could also be: {}",
            plain(&l["error_rate"]["words"]),
            plain(&l["alternative"])
        );
    }
}

fn print_groups(v: &Value) {
    for g in v.as_array().into_iter().flatten() {
        let share = g
            .get("early_buying_pct")
            .filter(|x| x.is_number())
            .map(|x| format!(", {}% of its early buying", plain(x)))
            .unwrap_or_default();
        println!(
            "  group {} ({}, {}, {} wallets{share}): {}",
            plain(&g["id"]),
            plain(&g["kind"]),
            plain(&g["strength"]),
            plain(&g["size"]),
            plain(&g["words"])
        );
        println!("      robustness: {}", plain(&g["robustness_words"]));
    }
}

fn print_wallet(v: &Value) {
    println!("{}  ({})", plain(&v["wallet"]), plain(&v["role"]));
    println!("{}", plain(&v["words"]["headline"]));
    let a = &v["activity"];
    println!(
        "  {} coins, {} buys, {} sells, {} SOL in, {} SOL out (last {} days of early windows)",
        plain(&a["coins"]),
        plain(&a["buys"]),
        plain(&a["sells"]),
        plain(&a["sol_in"]),
        plain(&a["sol_out"]),
        plain(&a["days"])
    );
    for r in v["roles"].as_array().into_iter().flatten() {
        println!("  role {}: {}", plain(&r["role"]), plain(&r["about"]));
    }
    if v["groups"].as_array().is_some_and(|g| !g.is_empty()) {
        println!("Groups:");
        print_groups(&v["groups"]);
    }
    if v["links"].as_array().is_some_and(|g| !g.is_empty()) {
        println!("Links:");
        print_links(&v["links"]);
    }
    notes(v);
}

fn print_pair(v: &Value) {
    println!("{}", plain(&v["words"]["headline"]));
    print_links(&v["links"]);
    print_groups(&v["groups"]);
    notes(v);
}

fn print_coin(v: &Value) {
    println!(
        "{}  {}",
        plain(&v["mint"]),
        v["symbol"]
            .as_str()
            .map(|s| format!("${s}"))
            .unwrap_or_default()
    );
    println!("{}", plain(&v["words"]["headline"]));
    for w in v["coverage"]["words"].as_array().into_iter().flatten() {
        println!("  {}", plain(w));
    }
    for r in v["early_buying"]["roles"].as_array().into_iter().flatten() {
        println!(
            "  {} wallets tagged {}: {}% of the early buying",
            plain(&r["wallets"]),
            plain(&r["role"]),
            plain(&r["early_buying_pct"])
        );
    }
    for k in ["ownership", "coordination"] {
        if v["groups"][k].as_array().is_some_and(|g| !g.is_empty()) {
            println!("Groups ({k}):");
            print_groups(&v["groups"][k]);
        }
    }
    notes(v);
}

fn print_scan(v: &Value) {
    println!("{}", plain(&v["words"]["headline"]));
    for g in v["items"].as_array().into_iter().flatten() {
        let coins: Vec<String> = g["coins_bought_together"]
            .as_array()
            .into_iter()
            .flatten()
            .map(|c| match c["symbol"].as_str() {
                Some(s) => format!("${s}"),
                None => plain(&c["mint"]),
            })
            .collect();
        println!(
            "  group {} ({}, {}, {}, {} wallets): {} coins together, {} SOL in{}",
            plain(&g["id"]),
            plain(&g["tier"]),
            plain(&g["kind"]),
            plain(&g["strength"]),
            plain(&g["size"]),
            plain(&g["coins_together"]),
            plain(&g["sol_in"]),
            if coins.is_empty() {
                String::new()
            } else {
                format!(" ({})", coins.join(", "))
            }
        );
        let members: Vec<String> = g["members_info"]
            .as_array()
            .into_iter()
            .flatten()
            .map(|m| format!("{} {}", plain(&m["short"]), plain(&m["role"])))
            .collect();
        println!("      {}", members.join(", "));
        if g["unvalidated"] == true {
            println!("      not yet validated");
        } else if g["internal"] == true {
            println!("      internal: only the owner sees it");
        }
    }
    let fams: Vec<String> = v["families"]
        .as_array()
        .into_iter()
        .flatten()
        .map(|f| format!("{} {}", plain(&f["family"]), plain(&f["groups"])))
        .collect();
    if !fams.is_empty() {
        println!("Families: {}", fams.join(", "));
    }
    let shown = v["items"].as_array().map(|x| x.len()).unwrap_or(0);
    let from = v["filters"]["offset"].as_u64().unwrap_or(0);
    if shown > 0 {
        println!(
            "Showing {}-{} of {} (--offset, --limit for more).",
            from + 1,
            from + shown as u64,
            plain(&v["total"])
        );
    }
    notes(v);
}

fn print_life(v: &Value) {
    println!("{}", plain(&v["words"]["headline"]));
    println!("  read {}", plain(&v["built_at"]));
    for s in v["signals"].as_array().into_iter().flatten() {
        println!(
            "  {} {}: {}",
            if s["state"] == "note" { "!" } else { "-" },
            plain(&s["title"]),
            plain(&s["value"])
        );
        println!("      {}", plain(&s["words"]));
        for f in s["facts"].as_array().into_iter().flatten() {
            println!("      {}: {}", plain(&f["label"]), plain(&f["value"]));
        }
    }
    for f in v["findings"].as_array().into_iter().flatten() {
        println!("  {}", plain(&f["title"]));
        println!("      {}", plain(&f["words"]));
        println!("      could also be: {}", plain(&f["alternative"]));
        for t in f["txs"].as_array().into_iter().flatten().take(4) {
            println!("      tx {}", plain(t));
        }
    }
    println!("Not holders (programs):");
    for p in v["programs"].as_array().into_iter().flatten() {
        println!(
            "  {} {}%: {}",
            plain(&p["address"]),
            plain(&p["pct"]),
            plain(&p["name"])
        );
    }
    notes(v);
}

fn print_reports(v: &Value) {
    println!("{}", plain(&v["words"]["headline"]));
    let joined = |x: &Value| {
        format!(
            "{} wallets in {} clusters",
            plain(&x["wallets"]),
            plain(&x["clusters"])
        )
    };
    for r in v["items"].as_array().into_iter().flatten() {
        println!(
            "  {} {} ({}): {} early buyers; money flow: {}; moving together: {}{}",
            plain(&r["mint"]),
            r["symbol"]
                .as_str()
                .map(|s| format!("${s}"))
                .unwrap_or_default(),
            plain(&r["graduated_at"]),
            plain(&r["buyers"]),
            joined(&r["money"]),
            if r["together"].is_object() {
                joined(&r["together"])
            } else {
                "being validated".into()
            },
            if r["mint"] == v["featured"] {
                "  FEATURED"
            } else {
                ""
            }
        );
    }
    notes(v);
}

fn print_group(v: &Value) {
    println!("{}", plain(&v["words"]["headline"]));
    let g = &v["group"];
    println!(
        "  group {} ({}, {}): {}",
        plain(&g["id"]),
        plain(&g["tier"]),
        plain(&g["kind"]),
        plain(&g["words"])
    );
    println!("      robustness: {}", plain(&g["robustness_words"]));
    println!("Members:");
    for m in v["members_info"].as_array().into_iter().flatten() {
        println!(
            "  {} ({}): {} SOL in over {} coins together, first buy (median): {}",
            plain(&m["wallet"]),
            plain(&m["role"]),
            plain(&m["sol_in"]),
            plain(&m["coins"]),
            from_graduation(&m["first_s"])
        );
    }
    if v["coins"].as_array().is_some_and(|c| !c.is_empty()) {
        println!("Coins they bought early together:");
    }
    for c in v["coins"].as_array().into_iter().flatten() {
        let buys: Vec<String> = c["members"]
            .as_array()
            .into_iter()
            .flatten()
            .map(|m| {
                format!(
                    "{} {}",
                    short(m["wallet"].as_str().unwrap_or("")),
                    from_graduation(&m["first_s"])
                )
            })
            .collect();
        println!(
            "  {} {}: {}",
            plain(&c["mint"]),
            c["symbol"]
                .as_str()
                .map(|s| format!("${s}"))
                .unwrap_or_default(),
            buys.join(", ")
        );
    }
    if g["links"].as_array().is_some_and(|g| !g.is_empty()) {
        println!("Links:");
        print_links(&g["links"]);
    }
    notes(v);
}

/// A wallet shortened for words ("8ESb…vwrr").
fn short(a: &str) -> String {
    let n = a.chars().count();
    if n <= 12 {
        return a.to_string();
    }
    let head: String = a.chars().take(4).collect();
    let tail: String = a.chars().skip(n - 4).collect();
    format!("{head}…{tail}")
}

fn print_validation(v: &Value) {
    if v["state"] == "none" {
        println!("{}", plain(&v["headline"]));
        return;
    }
    println!(
        "Validation report {} ({}, {}): {}",
        plain(&v["id"]),
        plain(&v["state"]),
        plain(&v["measured_at"]),
        plain(&v["headline"])
    );
    for r in v["reasons"].as_array().into_iter().flatten() {
        println!("  not enough: {}", plain(r));
    }
    for c in v["cells"].as_array().into_iter().flatten() {
        if c["flagged"].as_u64().unwrap_or(0) == 0 {
            continue;
        }
        println!(
            "  {} {}: {} flagged, precision {} (labelled {}), recall {}{}",
            plain(&c["type"]),
            plain(&c["strength"]),
            plain(&c["flagged"]),
            if c["enough"] == true {
                plain(&c["precision"])
            } else {
                "not enough".into()
            },
            plain(&c["labelled_precision"]),
            plain(&c["recall"]),
            if c["passed"] == true {
                "  ABOVE THE BAR"
            } else {
                ""
            }
        );
    }
    for x in v["independence"].as_array().into_iter().flatten() {
        println!(
            "  families {}: {}",
            plain(&x["families"]),
            plain(&x["verdict"])
        );
    }
    if v["model"]["hash"].is_string() {
        println!(
            "  pairwise model {}: {}",
            plain(&v["model"]["name"]),
            if v["model"]["passed"] == true {
                "passed"
            } else {
                "not passed"
            }
        );
    }
    println!("  Markdown: mb wallets validation --md");
}

fn print_methods(v: &Value) {
    println!("{}", plain(&v["words"]["headline"]));
    for m in v["methods"].as_array().into_iter().flatten() {
        println!("- {} ({})", plain(&m["title"]), plain(&m["error_rate"]));
        println!("  {}", plain(&m["does"]));
    }
    if let Some(s) = v["summary"].as_object() {
        println!(
            "Latest run {}: {} coins, {} wallets",
            plain(&s["run"]["id"]),
            plain(&s["coins"]),
            plain(&s["wallets"])
        );
    }
    notes(v);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn paths_follow_the_routes() {
        assert_eq!(
            path(&WalletsCmd::Show {
                address: "W".into(),
                deep: false
            }),
            "/v1/wallets/W"
        );
        assert_eq!(
            path(&WalletsCmd::Show {
                address: "W".into(),
                deep: true
            }),
            "/v1/wallets/W?deep=1"
        );
        assert_eq!(
            path(&WalletsCmd::Together {
                a: "A".into(),
                b: "B".into()
            }),
            "/v1/wallets/A/together/B"
        );
        assert_eq!(
            path(&WalletsCmd::Coin { mint: "M".into() }),
            "/v1/wallets/coins/M"
        );
        assert_eq!(
            path(&WalletsCmd::Life { mint: "M".into() }),
            "/v1/wallets/life/M"
        );
        assert_eq!(path(&WalletsCmd::Methods), "/v1/wallets/methods");
        assert_eq!(
            path(&WalletsCmd::Scan {
                channel: None,
                tier: None,
                family: None,
                min_size: None,
                sort: None,
                limit: None,
                offset: None
            }),
            "/v1/wallets/scan"
        );
        assert_eq!(
            path(&WalletsCmd::Scan {
                channel: Some("coordination".into()),
                tier: Some("behaviour".into()),
                family: Some("timing".into()),
                min_size: Some(3),
                sort: Some("coins".into()),
                limit: Some(10),
                offset: Some(20)
            }),
            "/v1/wallets/scan?channel=coordination&tier=behaviour&family=timing&min_size=3&sort=coins&limit=10&offset=20"
        );
        assert_eq!(
            path(&WalletsCmd::Group {
                id: "0123abcd".into()
            }),
            "/v1/wallets/group/0123abcd"
        );
        assert!(family("timing").is_ok() && family("a&b=c").is_err() && family("").is_err());
        assert_eq!(short("8ESbQ1111111111111111111111111111vwrr"), "8ESb…vwrr");
        assert_eq!(
            path(&WalletsCmd::Validation { md: true }),
            "/v1/wallets/validation"
        );
        assert_eq!(
            path(&WalletsCmd::Validate),
            "/community/owner/forensics/validate"
        );
        assert_eq!(
            path(&WalletsCmd::Model { cmd: None }),
            "/community/owner/forensics/model"
        );
    }

    #[test]
    fn an_artifact_directory_becomes_an_install_request() {
        let d = tempfile::tempdir().unwrap();
        let m = d.path().join("model");
        std::fs::create_dir_all(&m).unwrap();
        std::fs::write(m.join("manifest.toml"), "contract = 1\n").unwrap();
        std::fs::write(m.join("model.bin"), [0u8, 1, 2]).unwrap();
        std::fs::write(m.join("test_vectors.json"), "{}").unwrap();
        std::fs::write(d.path().join("report.json"), "{\"artifact_hash\": \"h\"}").unwrap();
        let b = install_body(&m).unwrap();
        assert_eq!(b["manifest"], "contract = 1\n");
        assert_eq!(b["model"], "AAEC");
        assert_eq!(b["report"]["artifact_hash"], "h");
        assert!(install_body(d.path()).is_err(), "no manifest there");
    }
}

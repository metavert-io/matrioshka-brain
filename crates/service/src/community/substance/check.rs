//! One coin's substance check, its class and its words, and the pass that
//! runs them (see the module doc of `substance` for the classes).
//!
//! A check, in order (stopping early where nothing more is needed):
//! 1. The coin's own words: its description and links as the narratives'
//!    reading kept them (the metadata's evidence; nothing fetched again).
//!    No software claim and no GitHub link: `pure`, with no outside read.
//! 2. pump.fun's fee sharing on Solana (`chain`): who its creator fees go
//!    to, and for a GitHub account, what it has claimed.
//! 3. The coin's website page: its root only (`https://<host>/`, never the
//!    link's path or query, which a page could echo back), its own host,
//!    ≤ 256 KB, `text/html`; read only for GitHub links and the mint (not
//!    counted when the URL that answered carries it), never given to a
//!    model, kept as evidence as what was taken from it, not its HTML.
//! 4. The repo: linked from its words, else from its website, else a repo
//!    of a linked or fee-receiving GitHub account whose homepage is the
//!    coin's website. Then its files, README, commits before the coin,
//!    weeks with commits, outside issues and pull requests before the
//!    coin, and the accounts behind its commits (`github`).
//! 5. The model's reading of the README and files against the claim
//!    (`read`), when nothing in them is aimed at AI readers.
//! 6. The class ([`classify`]) and the words ([`words`]), from the facts.
//!
//! Fails closed (SEC-G1, TM-77): a README or file names aimed at AI readers
//! count against the repo, and code the model didn't read against the
//! claim isn't counted. History is judged by GitHub's own clock (the repo's
//! creation, outside issues and pull requests, verified commits' accounts),
//! never by commit dates, which the committer sets.

use chrono::{DateTime, Duration, Utc};
use mb_store::community_substance::{self as store, FeeAccount, Substance, ToCheck};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use super::find::{self, Link};
use super::github::{self, Gh, GhError, Repo};
use super::{Cfg, chain, read};
use crate::Service;
use crate::community::fetch::{self, FetchError, Rules};
use crate::community::narratives::distill;
use crate::community::narratives::model::CallError;
use crate::community::{Community, names};

/// Coins checked per pass (a pass a minute).
pub const PER_PASS: i64 = 4;
/// Tries for a coin whose check failed (an hour apart).
pub const MAX_CHECKS: i32 = 3;
/// GitHub calls one check may need at most: a check starts only with this
/// many left in the hour.
pub const NEEDS_CALLS: i64 = 12;
/// The day's count of coins checked with outside reads.
pub const COIN_KIND: &str = "substance.coins";
/// The day's count of website pages read.
pub const SITE_KIND: &str = "substance.website";
pub const SITE_BYTES: usize = 256 * 1024;
/// A repo bigger than this (KB) has its top level read, not its whole tree.
pub const WHOLE_TREE_KB: i64 = 300_000;
/// An account at least this old when the coin started counts as older.
pub const OLDER_DAYS: i64 = 180;
/// A repo GitHub says was made less than this many days before the coin is
/// too new for its code to count as the project's own (copy sign `new`;
/// SEC-G1, TM-76: commit dates can be backdated, GitHub's can't).
pub const NEW_DAYS: f64 = 7.0;
/// Commit authors besides the owner whose accounts are read.
pub const AUTHORS_READ: usize = 2;
/// The longest words.
pub const WORDS_MAX: usize = 600;

/// A GitHub account behind a share of the coin's creator fees.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct FeeGithub {
    pub user_id: String,
    pub login: Option<String>,
    /// SOL claimed in all, from every coin that pays the account.
    pub claimed_sol: f64,
    pub last_claimed: Option<i64>,
    /// Coins the brain has seen paying it.
    pub coins_seen: i64,
    /// Whether it owns the linked repo, or made commits to it.
    pub owns_repo: bool,
    pub commits_to_repo: bool,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct FeeShare {
    pub account: String,
    pub share_pct: f64,
    pub github: Option<FeeGithub>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct FeeFacts {
    pub config: String,
    pub active: bool,
    /// The coin's admin gave up changing the shares.
    pub locked: bool,
    pub shares: Vec<FeeShare>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct AccountFacts {
    pub login: String,
    /// Its age in days when the coin started.
    pub age_days: i64,
    pub created_at: i64,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct RepoFacts {
    pub full_name: String,
    pub url: String,
    pub owner: String,
    pub owner_id: i64,
    pub owner_kind: String,
    pub created_at: i64,
    pub pushed_at: Option<i64>,
    pub fork_of: Option<String>,
    pub stars: i64,
    pub forks: i64,
    pub language: Option<String>,
    pub archived: bool,
    pub found_in: String,
    pub has_code: bool,
    pub source_files: Option<usize>,
    pub files: usize,
    pub whole_tree: bool,
    pub manifests: Vec<String>,
    pub readme: bool,
    /// The README or file names hold text aimed at AI readers.
    pub aimed_at_ai: bool,
    /// Days from the repo's creation (GitHub's clock) to the coin's start;
    /// below 0 when the repo came after.
    pub predates_days: f64,
    pub commits_before: i32,
    pub commits_capped: bool,
    pub commit_days_before: i32,
    pub weeks_active_before: Option<i32>,
    pub contributors_before: i32,
    pub accounts: Vec<AccountFacts>,
    pub older_accounts: i32,
    pub outside_issues_before: Option<i64>,
    pub outside_prs_before: Option<i64>,
    /// Where the project names this coin's mint: readme, description,
    /// homepage, topics, site.
    pub names_mint_in: Vec<String>,
    pub names_ticker: bool,
    /// The repo's homepage is the coin's website.
    pub homepage_is_site: bool,
    /// `mint` (the repo names the mint) or `site` (the repo's home site
    /// does), else none.
    pub two_way: Option<String>,
    /// Signs the code isn't the project's own: fork, all_at_once, after,
    /// clones (with `clones_of`).
    pub copy: Vec<String>,
    pub clones_of: Option<String>,
    pub activity: String,
}

/// Everything a check found (stored as `facts`).
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Facts {
    pub claims_software: Option<bool>,
    /// Its description and links were read (else only its name).
    pub text_read: bool,
    pub graduated: bool,
    /// GitHub accounts and repos its own words link.
    pub links: Vec<String>,
    pub website: Option<String>,
    pub website_read: Option<String>,
    pub site_names_mint: bool,
    pub x_bio: String,
    pub fee: Option<FeeFacts>,
    pub fee_read: Option<String>,
    pub repo: Option<RepoFacts>,
    /// Why no repo, when none: none_linked, not_found, unreadable.
    pub repo_missing: Option<String>,
    /// The repo it links, when it couldn't be read.
    pub repo_tried: Option<String>,
    pub model: Option<String>,
    pub notes: Vec<String>,
}

/// The class from the facts and the model's reading (see `substance`).
pub fn classify(f: &Facts, v: Option<&read::Verdict>) -> &'static str {
    // A link to a repo is a claim; a link to an account (a person's page)
    // isn't.
    let claims = f.claims_software == Some(true) || f.links.iter().any(|l| l.contains('/'));
    if !claims {
        return "pure";
    }
    let Some(r) = &f.repo else {
        return "claims_no_code";
    };
    // Fails closed (SEC-G1, TM-77): text aimed at AI readers counts
    // against, and with a README or files to read, code counts only once
    // the model read them and found nothing against the claim.
    if r.aimed_at_ai {
        return "claims_no_code";
    }
    let read_ok = match v {
        Some(v) => !v.against(),
        None => !r.readme && r.files == 0,
    };
    let own = r.has_code && r.copy.is_empty() && read_ok;
    if !own {
        return "claims_no_code";
    }
    if r.two_way.is_some() {
        "developer"
    } else {
        "code"
    }
}

/// How much hard-to-fake history the repo had before the coin, by
/// GitHub's own clock only (SEC-G1): the repo's age, outside issues and
/// pull requests, and older accounts (the owner's, and those behind
/// verified commits). Commit dates and weeks with commits are the
/// committer's word, so they weigh nothing here.
pub fn activity(r: &RepoFacts) -> &'static str {
    let outside = r.outside_issues_before.unwrap_or(0) + r.outside_prs_before.unwrap_or(0);
    let age = r.predates_days;
    if age < 1.0 && outside == 0 {
        "none"
    } else if age >= OLDER_DAYS as f64 && (r.older_accounts >= 2 || outside >= 3) {
        "strong"
    } else if age >= 30.0 || outside >= 1 {
        "some"
    } else {
        "thin"
    }
}

fn days_words(d: f64) -> String {
    let d = d.abs();
    if d < 1.0 {
        "less than a day".into()
    } else if d < 1.5 {
        "1 day".into()
    } else {
        format!("{} days", d.round() as i64)
    }
}

/// A count with its noun ("1 commit", "3 commits").
fn n_of(n: i64, one: &str, many: &str) -> String {
    format!("{n} {}", if n == 1 { one } else { many })
}

/// "4,745.5" (one decimal, thousands separated).
pub fn sol_words(sol: f64) -> String {
    let r = (sol * 10.0).round() / 10.0;
    let whole = r.trunc() as i64;
    let frac = ((r - whole as f64).abs() * 10.0).round() as i64;
    let mut s = whole.abs().to_string();
    let mut i = s.len() as i64 - 3;
    while i > 0 {
        s.insert(i as usize, ',');
        i -= 3;
    }
    let s = if frac > 0 { format!("{s}.{frac}") } else { s };
    if whole < 0 { format!("-{s}") } else { s }
}

/// A name from outside as the words may show it (else a plain stand-in):
/// never a blocked one, nor one with a web address in it, so a creator's
/// own domain is "its website" in the site's words (threat model TM-79).
fn shown_or(name: &str, instead: &str) -> String {
    if names::blocked(name) || names::url_like(name) || names::scrub(name) != name {
        instead.to_string()
    } else {
        name.to_string()
    }
}

/// The words, built from the facts (at most [`WORDS_MAX`] characters).
pub fn words(class: &str, f: &Facts, v: Option<&read::Verdict>) -> String {
    let before = if f.graduated {
        "before the coin graduated"
    } else {
        "before the brain saw it trading"
    };
    let mut s: Vec<String> = vec![];
    let repo_name = f
        .repo
        .as_ref()
        .map(|r| shown_or(&r.full_name, "the linked repo"));
    match class {
        "pure" => {
            s.push("Pure narrative: it doesn't claim to be software, and its own words link no GitHub repo.".into());
            if !f.text_read {
                s.push(
                    "Only its name and ticker could be read, not its description or links.".into(),
                );
            }
        }
        "claims_no_code" => {
            let head = super::class_label("claims_no_code");
            match &f.repo {
                None => s.push(match f.repo_missing.as_deref() {
                    Some("not_found") => format!(
                        "{head}: the GitHub repo it links{} doesn't exist or isn't public.",
                        f.repo_tried
                            .as_deref()
                            .map(|t| shown_or(t, ""))
                            .filter(|t| !t.is_empty())
                            .map(|t| format!(", {t},"))
                            .unwrap_or_default()
                    ),
                    Some("unreadable") => {
                        format!("{head}: the GitHub repo it links couldn't be read.")
                    }
                    _ => format!(
                        "{head}: it says it is software, but no GitHub repo is linked from its own words{}.",
                        if f.website_read.as_deref() == Some("read") {
                            " or its website"
                        } else {
                            ""
                        }
                    ),
                }),
                Some(r) => {
                    let name = repo_name.clone().unwrap_or_default();
                    let why = if r.copy.iter().any(|c| c == "fork") {
                        format!(
                            "{name} is a fork of {}, made {} {before}.",
                            r.fork_of
                                .as_deref()
                                .map(|p| shown_or(p, "another repo"))
                                .unwrap_or_else(|| "another repo".into()),
                            days_words(r.predates_days)
                        )
                    } else if r.copy.iter().any(|c| c == "after") {
                        format!(
                            "{name} was made {} after {}.",
                            days_words(r.predates_days),
                            if f.graduated {
                                "the coin graduated"
                            } else {
                                "the brain saw it trading"
                            }
                        )
                    } else if r.aimed_at_ai {
                        format!("the README or file names of {name} hold text aimed at AI readers, so its code isn't counted.")
                    } else if r.copy.iter().any(|c| c == "all_at_once") {
                        format!(
                            "the code in {name} arrived all at once, in {} on one day, {} {before}.",
                            n_of(r.commits_before as i64, "commit", "commits"),
                            days_words(r.predates_days)
                        )
                    } else if r.copy.iter().any(|c| c == "new") {
                        format!(
                            "GitHub says {name} was made only {} {before}, too recently for its code to count as the project's own.",
                            days_words(r.predates_days)
                        )
                    } else if r.copy.iter().any(|c| c == "clones") {
                        format!(
                            "the README of {name} says to clone another repo, {}.",
                            r.clones_of
                                .as_deref()
                                .map(|p| shown_or(p, "elsewhere"))
                                .unwrap_or_else(|| "elsewhere".into())
                        )
                    } else if !r.has_code {
                        format!(
                            "{name} has no source code, only {} of text, pictures and settings.",
                            n_of(r.files as i64, "file", "files")
                        )
                    } else if v.is_none() {
                        let why = match f.model.as_deref() {
                            Some(m) if m.starts_with("not asked: ") => {
                                m["not asked: ".len()..].to_string()
                            }
                            Some("an unreadable answer") => "its reading came back unreadable".into(),
                            Some(m) if m.starts_with("failed") => "its reading failed".into(),
                            _ => "it wasn't read".into(),
                        };
                        format!(
                            "{name} has source code, but it wasn't read against what the coin claims ({why}), so it isn't counted yet."
                        )
                    } else if v.is_some_and(|v| v.template && v.confidence != "low") {
                        format!("{name} reads as a starter template or a copy with nothing added (the model's reading of its README and files).")
                    } else {
                        format!("the code in {name} reads as something other than what the coin claims (the model's reading of its README and files).")
                    };
                    s.push(format!("{head}: {why}"));
                }
            }
        }
        "code" | "developer" => {
            let r = f.repo.as_ref();
            let name = repo_name.clone().unwrap_or_default();
            if class == "developer" {
                let r = r.expect("developer needs a repo");
                let head = super::class_label("developer");
                if r.two_way.as_deref() == Some("site") {
                    s.push(format!(
                        "{head}: the project's own site ({}), the home of {name}, names this coin's mint.",
                        f.website
                            .as_deref()
                            .map(|w| shown_or(w, "its website"))
                            .unwrap_or_else(|| "its website".into())
                    ));
                } else {
                    let wh: Vec<&str> = r
                        .names_mint_in
                        .iter()
                        .filter(|w| *w != "site")
                        .map(|w| match w.as_str() {
                            "readme" => "README",
                            "description" => "description",
                            "homepage" => "homepage",
                            _ => "topics",
                        })
                        .collect();
                    s.push(format!(
                        "{head}: {name} names this coin's mint in its {}.",
                        wh.join(" and ")
                    ));
                }
                // TM-76: what naming the mint shows, and what it doesn't.
                s.push(
                    "That shows where the project points; it says nothing about who created the coin."
                        .into(),
                );
            } else {
                s.push(format!(
                    "{}: {name} has source code.",
                    super::class_label("code")
                ));
            }
            if let Some(r) = r {
                let mut bits = vec![];
                if r.predates_days >= 0.0 {
                    bits.push(format!(
                        "The repo was made {} {before}",
                        days_words(r.predates_days)
                    ));
                }
                // Commit dates are the committer's word (SEC-G1): said as such.
                bits.push(if r.commits_before == 0 {
                    "no commits are dated before it".into()
                } else {
                    format!(
                        "{}{} on {} are dated before it (dates their authors set)",
                        r.commits_before,
                        if r.commits_capped {
                            "+ commits"
                        } else if r.commits_before == 1 {
                            " commit"
                        } else {
                            " commits"
                        },
                        n_of(r.commit_days_before as i64, "day", "days")
                    )
                });
                let year = |a: &AccountFacts| {
                    chrono::DateTime::from_timestamp_millis(a.created_at)
                        .map(|t| t.format("%Y").to_string())
                        .unwrap_or_default()
                };
                if let Some(o) = r
                    .accounts
                    .iter()
                    .find(|a| a.login.eq_ignore_ascii_case(&r.owner))
                {
                    bits.push(format!("owned by an account made in {}", year(o)));
                }
                if r.contributors_before > 0 {
                    bits.push(format!(
                        "{} with verified commits",
                        n_of(r.contributors_before as i64, "account", "accounts")
                    ));
                }
                s.push(format!("{}.", bits.join("; ")));
                if class == "code" {
                    s.push("Nothing from the project names this coin's mint, so it may only use the project's name.".into());
                    if r.names_ticker {
                        s.push("Its README names the coin's ticker, but other coins can share a ticker.".into());
                    }
                }
            }
        }
        _ => {}
    }
    if let Some(fee) = &f.fee {
        for sh in &fee.shares {
            let Some(g) = &sh.github else { continue };
            let who = g
                .login
                .as_deref()
                .map(|l| shown_or(l, "a GitHub account"))
                .map(|l| format!("GitHub account {l}"))
                .unwrap_or_else(|| format!("GitHub account #{}", g.user_id));
            let claimed = if g.claimed_sol > 0.0 {
                format!(
                    "that account has claimed {} SOL in fees in all, from every coin that pays it",
                    sol_words(g.claimed_sol)
                )
            } else {
                "that account has never claimed its fees".into()
            };
            let seen = if g.coins_seen > 1 {
                format!(" (the brain has seen {} coins paying it)", g.coins_seen)
            } else {
                String::new()
            };
            s.push(format!(
                "{}% of its creator fees go to {who} on pump.fun; {claimed}{seen}.",
                sol_words(sh.share_pct)
            ));
            break;
        }
    }
    let mut out = String::new();
    for x in s {
        let next = if out.is_empty() {
            x.clone()
        } else {
            format!("{out} {x}")
        };
        if next.chars().count() > WORDS_MAX {
            break;
        }
        out = next;
    }
    names::scrub(&out).into_owned()
}

/// What a check came to.
#[derive(Debug, PartialEq)]
pub enum Outcome {
    Done(&'static str),
    Failed(String),
    /// A cap or budget was reached: the pass stops.
    Paused(String),
}

/// The coin's description and links from the metadata the narratives kept.
async fn coin_text(svc: &Service, x: &ToCheck) -> Option<distill::Meta> {
    let h = <[u8; 32]>::try_from(x.metadata_hash.as_deref()?).ok()?;
    let bytes = svc.store.evidence.read(&h).await.ok()?;
    let v: Value = serde_json::from_slice(&bytes).ok()?;
    v.is_object().then(|| distill::meta_of(&v))
}

/// The website page's rules: its own host (with or without `www.`).
pub fn site_rules(host: &str) -> Rules {
    Rules {
        hosts: find::site_hosts(host),
        max_bytes: SITE_BYTES,
        timeout: std::time::Duration::from_secs(8),
        types: vec!["text/html".into(), "application/xhtml+xml".into()],
        max_redirects: 2,
    }
}

fn ms(t: DateTime<Utc>) -> i64 {
    t.timestamp_millis()
}

/// A search for outside issues or pull requests before the coin.
fn search_path(r: &Repo, kind: &str, before: DateTime<Utc>) -> String {
    format!(
        "/search/issues?q=repo:{}/{}+is:{kind}+-author:{}+created:%3C{}&per_page=1",
        r.owner,
        r.name,
        r.owner,
        before.format("%Y-%m-%dT%H:%M:%SZ")
    )
}

/// Reads the repo and fills its facts (see the module doc, step 4).
#[allow(clippy::too_many_arguments)]
async fn repo_facts(
    gh: &mut Gh<'_>,
    r: &Repo,
    found_in: &str,
    x: &ToCheck,
    f: &Facts,
    now: DateTime<Utc>,
) -> Result<(RepoFacts, Option<String>, Vec<String>), GhError> {
    let start = x.started_at;
    let link = r.url();
    // Files: the whole tree, or the top level of a big repo.
    let tree_path = |whole: bool| {
        format!(
            "/repos/{}/{}/git/trees/{}{}",
            r.owner,
            r.name,
            r.default_branch,
            if whole { "?recursive=1" } else { "" }
        )
    };
    let mut tree = github::Tree::default();
    if r.size_kb <= WHOLE_TREE_KB {
        match gh
            .api(&tree_path(true), "The repo's files", Some(&link))
            .await
        {
            Ok(v) => tree = github::tree_of(&v, true),
            Err(GhError::TooLarge) => {}
            Err(GhError::NotFound) => {}
            Err(e) => return Err(e),
        }
    }
    if tree.entries.is_empty() || !tree.whole {
        match gh
            .api(&tree_path(false), "The repo's top-level files", Some(&link))
            .await
        {
            Ok(v) => tree = github::tree_of(&v, false),
            Err(GhError::NotFound) => {}
            Err(e) => return Err(e),
        }
    }
    let lay = github::layout(&tree);
    // README.
    let mut readme = String::new();
    if let Some(p) = &lay.readme {
        match gh.raw(&r.owner, &r.name, &r.default_branch, p).await {
            Ok(t) => readme = t,
            Err(GhError::Limited) => return Err(GhError::Limited),
            Err(_) => {}
        }
    }
    // Commits dated before the coin.
    let commits = gh
        .api(
            &format!(
                "/repos/{}/{}/commits?per_page=100&until={}",
                r.owner,
                r.name,
                start.format("%Y-%m-%dT%H:%M:%SZ")
            ),
            "Commits before the coin",
            Some(&format!("{link}/commits")),
        )
        .await;
    let commits = match commits {
        Ok(v) => github::commits_of(&v),
        Err(GhError::NotFound) => vec![],
        Err(GhError::Failed(_)) => vec![],
        Err(e) => return Err(e),
    };
    let mut days: Vec<chrono::NaiveDate> = commits.iter().map(|c| c.at.date_naive()).collect();
    days.sort();
    days.dedup();
    // The accounts behind commits: only verified ones (an unsigned commit
    // names whatever account its email matches: SEC-G1, TM-76).
    let mut authors: Vec<String> = vec![];
    for c in commits.iter().filter(|c| c.verified) {
        if let Some(a) = &c.author
            && !a.ends_with("[bot]")
            && !authors.iter().any(|x| x.eq_ignore_ascii_case(a))
        {
            authors.push(a.clone());
        }
    }
    // Weeks with commits (GitHub's last 52 weeks).
    let weeks = if start > now - Duration::weeks(51) {
        match gh
            .api(
                &format!("/repos/{}/{}/stats/participation", r.owner, r.name),
                "Weeks with commits",
                Some(&format!("{link}/graphs/commit-activity")),
            )
            .await
        {
            Ok(v) => github::weeks_active(&v, now, r.created_at, start),
            Err(GhError::Limited) => return Err(GhError::Limited),
            Err(_) => None,
        }
    } else {
        None
    };
    // Outside issues and pull requests before the coin.
    let mut outside_issues = None;
    let mut outside_prs = None;
    for k in ["issue", "pr"] {
        let path = search_path(r, k, start);
        let label = if k == "issue" {
            "Issues from others before the coin"
        } else {
            "Pull requests from others before the coin"
        };
        match gh.api(&path, label, Some(&format!("{link}/issues"))).await {
            Ok(v) => {
                let t = github::search_total(&v);
                if k == "issue" {
                    outside_issues = t;
                } else {
                    outside_prs = t;
                }
            }
            Err(GhError::Limited) => return Err(GhError::Limited),
            Err(_) => {}
        }
    }
    // The accounts: the owner, and a few other authors before the coin.
    let mut logins = vec![r.owner.clone()];
    for a in &authors {
        if logins.len() > AUTHORS_READ {
            break;
        }
        if !logins.iter().any(|l| l.eq_ignore_ascii_case(a)) {
            logins.push(a.clone());
        }
    }
    let mut accounts = vec![];
    for l in &logins {
        match gh
            .api(
                &format!("/users/{l}"),
                "A GitHub account",
                Some(&format!("https://github.com/{l}")),
            )
            .await
        {
            Ok(v) => {
                if let Some(a) = github::account_of(&v) {
                    accounts.push(AccountFacts {
                        login: a.login,
                        age_days: (start - a.created_at).num_days(),
                        created_at: ms(a.created_at),
                    });
                }
            }
            Err(GhError::Limited) => return Err(GhError::Limited),
            Err(_) => {}
        }
    }
    // Who the commit authors were (the owner counts when they committed).
    let contributors = authors.len() as i32;
    let older = accounts
        .iter()
        .filter(|a| {
            a.age_days >= OLDER_DAYS
                && (authors.iter().any(|x| x.eq_ignore_ascii_case(&a.login))
                    || (authors.is_empty() && a.login.eq_ignore_ascii_case(&r.owner)))
        })
        .count() as i32;
    // Whether the project names this coin.
    let mut names_mint_in = vec![];
    for (w, t) in [
        ("readme", readme.as_str()),
        ("description", r.description.as_str()),
        ("homepage", r.homepage.as_str()),
    ] {
        if find::names_mint(t, &x.mint) {
            names_mint_in.push(w.to_string());
        }
    }
    if find::names_mint(&r.topics.join(" "), &x.mint) {
        names_mint_in.push("topics".into());
    }
    let homepage_is_site = f
        .website
        .as_deref()
        .is_some_and(|w| !r.homepage.is_empty() && find::same_site(&r.homepage, w));
    if homepage_is_site && f.site_names_mint {
        names_mint_in.push("site".into());
    }
    let two_way = if names_mint_in.iter().any(|w| w != "site") {
        Some("mint".to_string())
    } else if names_mint_in.iter().any(|w| w == "site") {
        Some("site".to_string())
    } else {
        None
    };
    let names_ticker = x
        .symbol
        .as_deref()
        .is_some_and(|t| find::names_ticker(&readme, t) || find::names_ticker(&r.description, t));
    // Signs it isn't the project's own code.
    let predates = (start - r.created_at).num_minutes() as f64 / 1440.0;
    let mut copy = vec![];
    if r.fork {
        copy.push("fork".to_string());
    }
    if predates < 0.0 {
        copy.push("after".into());
    }
    let own = Link {
        owner: r.owner.clone(),
        repo: Some(r.name.clone()),
    };
    // The README's scans (up to 1 MiB of outside text) run off the async
    // runtime; a scan that broke counts as text aimed at AI readers.
    let (clones, aimed) = {
        let (readme, own) = (readme.clone(), own.clone());
        let files = github::layout_lines(&tree, read::LAYOUT_LINES).join("\n");
        tokio::task::spawn_blocking(move || {
            (
                find::clones_other(&readme, &own),
                read::injection(&read::sent(&readme)).is_some()
                    || read::injection(&files).is_some(),
            )
        })
        .await
        .unwrap_or((None, true))
    };
    if clones.is_some() && predates < 30.0 && !r.fork {
        copy.push("clones".into());
    }
    let fresh_dump = (0.0..7.0).contains(&predates)
        && commits.len() <= 3
        && days.len() <= 1
        && match lay.source_files {
            Some(n) => n >= 10,
            None => lay.has_code,
        };
    if fresh_dump {
        copy.push("all_at_once".into());
    } else if (0.0..NEW_DAYS).contains(&predates) {
        // Made on GitHub less than a week before the coin, however its
        // commits are dated (SEC-G1).
        copy.push("new".into());
    }
    let mut rf = RepoFacts {
        full_name: r.full_name(),
        url: link.clone(),
        owner: r.owner.clone(),
        owner_id: r.owner_id,
        owner_kind: r.owner_type.clone(),
        created_at: ms(r.created_at),
        pushed_at: r.pushed_at.map(ms),
        fork_of: r.parent.clone(),
        stars: r.stars,
        forks: r.forks,
        language: r.language.clone(),
        archived: r.archived,
        found_in: found_in.to_string(),
        has_code: lay.has_code,
        source_files: lay.source_files,
        files: lay.files,
        whole_tree: lay.whole,
        manifests: lay.manifests.iter().take(5).cloned().collect(),
        readme: !readme.is_empty(),
        aimed_at_ai: aimed,
        predates_days: (predates * 10.0).round() / 10.0,
        commits_before: commits.len() as i32,
        commits_capped: commits.len() >= 100,
        commit_days_before: days.len() as i32,
        weeks_active_before: weeks,
        contributors_before: contributors,
        accounts,
        older_accounts: older,
        outside_issues_before: outside_issues,
        outside_prs_before: outside_prs,
        names_mint_in,
        names_ticker,
        homepage_is_site,
        two_way,
        copy,
        clones_of: clones.map(|c| c.name()),
        activity: String::new(),
    };
    rf.activity = activity(&rf).to_string();
    let files = github::layout_lines(&tree, read::LAYOUT_LINES);
    Ok((rf, (!readme.is_empty()).then_some(readme), files))
}

/// Checks one coin (see the module doc) and stores what it found.
/// `forced`: the owner asked (no other check is due for it).
pub async fn check_coin(
    svc: &Service,
    c: &Community,
    cfg: &Cfg,
    x: &ToCheck,
    now: DateTime<Utc>,
) -> anyhow::Result<Outcome> {
    let pg = &svc.store.pg;
    let mut f = Facts {
        claims_software: x.claims_software,
        graduated: x.graduated,
        x_bio: "not read: there is no free access to X".into(),
        ..Default::default()
    };
    let meta = coin_text(svc, x).await;
    f.text_read = meta.is_some();
    let meta = meta.unwrap_or_default();
    let words_text = format!(
        "{} {}",
        meta.description.as_deref().unwrap_or(""),
        meta.links.join(" ")
    );
    let links = find::github_links(&words_text);
    f.links = links.iter().map(Link::name).collect();
    let site = find::website(&meta.links);
    f.website = site.as_ref().map(|(_, h)| h.clone());
    let base = Substance {
        mint: x.mint.clone(),
        pool: x.pool.clone(),
        started_at: x.started_at,
        checked_at: now,
        ..Default::default()
    };
    // 1. Pure: nothing to read.
    if classify(&f, None) == "pure" {
        let w = words("pure", &f, None);
        store::put(
            pg,
            &Substance {
                state: "done".into(),
                class: Some("pure".into()),
                claims: Some(false),
                facts: serde_json::to_value(&f)?,
                words: w,
                evidence: json!([]),
                ..base
            },
        )
        .await?;
        return Ok(Outcome::Done("pure"));
    }
    // The day's and the hour's room.
    let token = c.substance.token();
    let mut gh = Gh::new(svc, c.substance.fetcher(), token, cfg, now);
    if gh.left().await? < NEEDS_CALLS {
        return Ok(Outcome::Paused(
            "GitHub's reads for this hour are used up".into(),
        ));
    }
    if mb_store::community_narratives::outside_spend(
        pg,
        now.date_naive(),
        COIN_KIND,
        1,
        cfg.per_day,
    )
    .await?
    .is_none()
    {
        return Ok(Outcome::Paused(
            "today's substance checks are used up".into(),
        ));
    }
    let mut evidence: Vec<Value> = vec![];
    let mut chain_reads = 0;
    let mut fetches = 0;
    // 2. Fee sharing.
    let mut fee_logins: Vec<(String, String)> = vec![]; // (user id, account)
    match c.check.extras() {
        None => f.fee_read = Some("not read: Solana isn't being read here".into()),
        Some(r) => match chain::read(svc, r, &x.mint, cfg.chain_reads_per_day, now).await {
            Err(why) => f.fee_read = Some(format!("not read: {why}")),
            Ok(read) => {
                chain_reads = read.reads;
                evidence.extend(read.evidence);
                f.fee_read = Some(if read.fees.is_some() {
                    "read".into()
                } else {
                    "none".into()
                });
                if let Some(fees) = read.fees {
                    let mut shares = vec![];
                    for s in &fees.shares {
                        let github = match &s.github {
                            None => None,
                            Some(g) => {
                                let known = store::fee_account(pg, &s.account).await?;
                                store::put_fee_account(
                                    pg,
                                    &FeeAccount {
                                        account: s.account.clone(),
                                        user_id: g.user_id.clone(),
                                        platform: g.platform as i16,
                                        login: None,
                                        total_claimed: g.total_claimed.min(i64::MAX as u64) as i64,
                                        last_claimed: g.last_claimed,
                                        read_at: now,
                                    },
                                )
                                .await?;
                                store::link_fee(pg, &x.mint, &s.account, s.share_bps as i32, now)
                                    .await?;
                                fee_logins.push((g.user_id.clone(), s.account.clone()));
                                Some(FeeGithub {
                                    user_id: g.user_id.clone(),
                                    login: known.and_then(|k| k.login),
                                    claimed_sol: (g.total_claimed as f64 / 1e9 * 10.0).round()
                                        / 10.0,
                                    last_claimed: g.last_claimed.map(ms),
                                    coins_seen: store::coins_paying(pg, &s.account).await?,
                                    owns_repo: false,
                                    commits_to_repo: false,
                                })
                            }
                        };
                        shares.push(FeeShare {
                            account: s.account.clone(),
                            share_pct: s.share_bps as f64 / 100.0,
                            github,
                        });
                    }
                    f.fee = Some(FeeFacts {
                        config: fees.config.clone(),
                        active: fees.sharing.active,
                        locked: fees.sharing.admin_revoked,
                        shares,
                    });
                }
            }
        },
    }
    // 3. The website's page.
    let mut site_text: Option<String> = None;
    if let Some((url, host)) = &site {
        if !cfg.website_reads {
            f.website_read = Some("not read: turned off".into());
        } else {
            let fetcher = c.substance.fetcher();
            match fetcher
                .get_within(
                    pg,
                    SITE_KIND,
                    cfg.website_per_day,
                    now,
                    url,
                    &site_rules(host),
                )
                .await
            {
                Ok(got) => {
                    fetches += 1;
                    let t = String::from_utf8_lossy(&got.bytes).into_owned();
                    // The mint counts only from the page itself, never from
                    // an echo of the URL that was read.
                    f.site_names_mint = find::page_names_mint(&t, &x.mint, &got.url);
                    // What was taken from the page, not the page (the site
                    // doesn't republish outside HTML).
                    let h = fetch::keep_parsed(
                        svc,
                        SITE_KIND,
                        &got,
                        json!({
                            "names_mint": f.site_names_mint,
                            "mint_at": f.site_names_mint.then(|| t.find(&x.mint)).flatten(),
                            "github": find::github_links(&t).iter().map(Link::name).collect::<Vec<_>>(),
                        }),
                        now,
                    )
                    .await;
                    evidence.push(json!({"kind": "website", "label": "The coin's website",
                        "url": got.url, "evidence": h.map(|h| crate::community::graduations::hex(&h))}));
                    f.website_read = Some("read".into());
                    site_text = Some(t);
                }
                Err(e) => {
                    if !matches!(e, FetchError::DailyCap | FetchError::NotAllowed(_)) {
                        fetches += 1;
                    }
                    f.website_read = Some(format!("not read: {e}"));
                }
            }
        }
    }
    // 4. The repo.
    let coin_names: Vec<&str> = [x.name.as_deref(), x.symbol.as_deref()]
        .into_iter()
        .flatten()
        .collect();
    let mut candidates: Vec<(Link, &str)> = links
        .iter()
        .filter(|l| l.repo.is_some())
        .map(|l| (l.clone(), "the coin's own words"))
        .collect();
    let site_links = site_text
        .as_deref()
        .map(find::github_links)
        .unwrap_or_default();
    if candidates.is_empty()
        && let Some((_, host)) = &site
        && let Some(l) = find::site_repo(&site_links, host, &coin_names)
    {
        candidates.push((l, "the coin's website"));
    }
    let mut outcome_err: Option<GhError> = None;
    // Accounts to look through for a repo whose homepage is the website.
    if candidates.is_empty()
        && let Some((_, host)) = &site
    {
        let mut accounts: Vec<String> = links
            .iter()
            .chain(site_links.iter())
            .filter(|l| l.repo.is_none())
            .map(|l| l.owner.clone())
            .collect();
        for (uid, account) in &fee_logins {
            if accounts.len() >= 2 {
                break;
            }
            match gh
                .api(
                    &format!("/user/{uid}"),
                    "The fee account's GitHub user",
                    None,
                )
                .await
            {
                Ok(v) => {
                    if let Some(a) = github::account_of(&v) {
                        let _ = sqlx::query(
                            "UPDATE community_substance_fee_accounts SET login = $2 WHERE account = $1",
                        )
                        .bind(account)
                        .bind(&a.login)
                        .execute(pg)
                        .await;
                        if let Some(fee) = f.fee.as_mut() {
                            for s in fee.shares.iter_mut() {
                                if let Some(g) = s.github.as_mut().filter(|g| &g.user_id == uid) {
                                    g.login = Some(a.login.clone());
                                }
                            }
                        }
                        accounts.push(a.login);
                    }
                }
                Err(GhError::Limited) => {
                    outcome_err = Some(GhError::Limited);
                    break;
                }
                Err(_) => {}
            }
        }
        accounts.dedup_by(|a, b| a.eq_ignore_ascii_case(b));
        for a in accounts.iter().take(2) {
            if outcome_err.is_some() {
                break;
            }
            match gh
                .api(
                    &format!("/users/{a}/repos?per_page=100&sort=pushed"),
                    "The account's repos",
                    Some(&format!("https://github.com/{a}")),
                )
                .await
            {
                Ok(v) => {
                    if let Some((o, n)) = github::repo_with_home(&v, host) {
                        candidates.push((
                            Link {
                                owner: o,
                                repo: Some(n),
                            },
                            "a linked account's repo whose homepage is the coin's website",
                        ));
                        break;
                    }
                }
                Err(GhError::Limited) => outcome_err = Some(GhError::Limited),
                Err(_) => {}
            }
        }
    }
    let mut repo: Option<(Repo, &str)> = None;
    if outcome_err.is_none() {
        for (l, wh) in candidates.iter().take(2) {
            let (o, n) = (l.owner.as_str(), l.repo.as_deref().unwrap_or(""));
            match gh
                .api(
                    &format!("/repos/{o}/{n}"),
                    "The repo",
                    Some(&format!("https://github.com/{o}/{n}")),
                )
                .await
            {
                Ok(v) => match github::repo_of(&v) {
                    Some(r) => {
                        repo = Some((r, wh));
                        break;
                    }
                    None => {
                        f.repo_missing = Some("unreadable".into());
                        f.repo_tried = Some(l.name());
                    }
                },
                Err(GhError::NotFound) => {
                    f.repo_missing = Some("not_found".into());
                    f.repo_tried = Some(l.name());
                }
                Err(GhError::Limited) => {
                    outcome_err = Some(GhError::Limited);
                    break;
                }
                Err(_) => {
                    f.repo_missing = Some("unreadable".into());
                    f.repo_tried = Some(l.name());
                }
            }
        }
    }
    let mut verdict: Option<read::Verdict> = None;
    if outcome_err.is_none()
        && let Some((r, wh)) = &repo
    {
        match repo_facts(&mut gh, r, wh, x, &f, now).await {
            Ok((mut rf, readme, files)) => {
                // Does a fee-receiving GitHub account own the repo or commit to it?
                if let Some(fee) = f.fee.as_mut() {
                    for s in fee.shares.iter_mut() {
                        if let Some(g) = s.github.as_mut() {
                            g.owns_repo = g.user_id == r.owner_id.to_string();
                            if g.owns_repo && g.login.is_none() {
                                g.login = Some(r.owner.clone());
                                let _ = sqlx::query(
                                    "UPDATE community_substance_fee_accounts SET login = $2 WHERE account = $1",
                                )
                                .bind(&s.account)
                                .bind(&r.owner)
                                .execute(pg)
                                .await;
                            }
                            g.commits_to_repo = g.login.as_deref().is_some_and(|l| {
                                rf.accounts.iter().any(|a| a.login.eq_ignore_ascii_case(l))
                            });
                        }
                    }
                }
                // 5. The model's reading.
                if rf.aimed_at_ai {
                    f.model = Some(
                        "not asked: the README or file names hold text aimed at AI readers".into(),
                    );
                } else if readme.is_none() && files.is_empty() {
                    f.model = Some("not asked: nothing to read".into());
                } else {
                    let claim = read::Claim {
                        name: x.name.clone().unwrap_or_default(),
                        ticker: x.symbol.clone().unwrap_or_default(),
                        description: meta.description.clone().unwrap_or_default(),
                        about: if x.shown {
                            x.about.clone().unwrap_or_default()
                        } else {
                            String::new()
                        },
                    };
                    let readme = readme.unwrap_or_default();
                    let body = read::body(&claim, &readme, &files);
                    let input_hash = svc
                        .store
                        .evidence
                        .put(mb_store::NewEvidence {
                            source: "community_substance",
                            endpoint: "read",
                            params: json!({"mint": x.mint, "repo": rf.full_name}),
                            status: 200,
                            fetched_at: now,
                            latency_ms: None,
                            items: 1,
                            bytes: &serde_json::to_vec(&body)?,
                        })
                        .await
                        .ok();
                    match super::model::call(svc, c, cfg, &x.mint, &body, now).await {
                        Ok(reply) => {
                            let source = format!("{readme} {}", files.join(" "));
                            verdict = read::verdict(&reply.json, &source);
                            f.model = Some(if verdict.is_some() {
                                "read".into()
                            } else {
                                "an unreadable answer".into()
                            });
                            evidence.push(json!({"kind": "model", "label": "The model's reading of the README and files",
                                "evidence": input_hash.map(|h| crate::community::graduations::hex(&h))}));
                        }
                        Err(CallError::NotNow(why)) => f.model = Some(format!("not asked: {why}")),
                        Err(CallError::Failed(why)) => f.model = Some(format!("failed: {why}")),
                    }
                }
                rf.activity = activity(&rf).to_string();
                f.repo = Some(rf);
            }
            Err(e) => outcome_err = Some(e),
        }
    } else if candidates.is_empty() && f.repo_missing.is_none() {
        f.repo_missing = Some("none_linked".into());
    }
    evidence.append(&mut gh.evidence);
    let calls = gh.calls + gh.raws;
    if let Some(e) = outcome_err {
        let why = e.to_string();
        let paused = e == GhError::Limited;
        if x.prev_state.as_deref() == Some("done") {
            // A second look that didn't finish keeps the first.
            store::end_recheck(pg, &x.mint, &why).await?;
            return Ok(if paused {
                Outcome::Paused(why)
            } else {
                Outcome::Failed(why)
            });
        }
        store::put(
            pg,
            &Substance {
                state: "failed".into(),
                claims: Some(true),
                facts: serde_json::to_value(&f)?,
                evidence: json!(evidence),
                github_calls: calls,
                chain_reads,
                fetches,
                error: Some(why.clone()),
                ..base
            },
        )
        .await?;
        return Ok(if e == GhError::Limited {
            Outcome::Paused(why)
        } else {
            Outcome::Failed(why)
        });
    }
    let class = classify(&f, verdict.as_ref());
    let w = words(class, &f, verdict.as_ref());
    let again = (x.prev_state.is_none() && cfg.recheck_hours > 0)
        .then(|| now + Duration::hours(cfg.recheck_hours));
    store::put(
        pg,
        &Substance {
            state: "done".into(),
            class: Some(class.into()),
            claims: Some(true),
            repo_url: f.repo.as_ref().map(|r| r.url.clone()),
            repo_created: f
                .repo
                .as_ref()
                .and_then(|r| DateTime::from_timestamp_millis(r.created_at)),
            facts: serde_json::to_value(&f)?,
            verdict: verdict.as_ref().map(read::Verdict::json),
            words: w,
            evidence: json!(evidence),
            github_calls: calls,
            chain_reads,
            fetches,
            next_at: again,
            ..base
        },
    )
    .await?;
    Ok(Outcome::Done(class))
}

/// MATRIOSHKA's own mint and pools: never checked.
async fn ours(svc: &Service, c: &Community) -> anyhow::Result<Vec<String>> {
    let mut v = c.own_addresses();
    v.extend(crate::community::kept_out_pools_for(&svc.store.pg, Some(&c.cfg.mint)).await?);
    Ok(v)
}

/// One pass: up to [`PER_PASS`] coins due, within the caps; stops at the
/// first cap reached. The number checked.
pub async fn pass(svc: &Service, c: &Community) -> anyhow::Result<usize> {
    let Ok(_one) = c.substance.running.try_lock() else {
        return Ok(0);
    };
    let now = c.now();
    let cfg = super::Cfg::load(svc).await?;
    if cfg.per_day <= 0 {
        return Ok(0);
    }
    let pg = &svc.store.pg;
    let ours = ours(svc, c).await?;
    let mut due = store::to_check(
        pg,
        now - Duration::days(cfg.window_days.max(1)),
        now,
        &ours,
        MAX_CHECKS,
        PER_PASS * 4,
    )
    .await?;
    // The owner's look-back: coins read later, which the window leaves out.
    let more = PER_PASS * 4 - due.len() as i64;
    due.extend(
        crate::community::narratives::backfill::substance_due(svc, &ours, MAX_CHECKS, more, now)
            .await?,
    );
    let mut n = 0;
    let mut outside = 0;
    for x in &due {
        if x.pool.as_ref().is_some_and(|p| ours.contains(p)) {
            continue;
        }
        let pure = x.claims_software != Some(true);
        if !pure && outside >= PER_PASS {
            continue;
        }
        let outcome = match check_coin(svc, c, &cfg, x, now).await {
            Ok(o) => o,
            Err(e) => {
                // An error inside the brain for this coin: kept as a failed
                // check (tried again later, a few times), so it never holds
                // up the others; if even that can't be stored, stop.
                let why = format!("{e:#}");
                tracing::warn!(mint = %x.mint, error = %why, "substance: a check broke");
                let failed = Substance {
                    mint: x.mint.clone(),
                    pool: x.pool.clone(),
                    started_at: x.started_at,
                    state: "failed".into(),
                    facts: json!({}),
                    evidence: json!([]),
                    error: Some("the check broke inside the brain".into()),
                    checked_at: now,
                    ..Default::default()
                };
                if x.prev_state.as_deref() == Some("done") {
                    store::end_recheck(pg, &x.mint, "the check broke inside the brain").await?;
                } else {
                    store::put(pg, &failed).await?;
                }
                outside += 1;
                continue;
            }
        };
        match outcome {
            Outcome::Done(class) => {
                n += 1;
                if class != "pure" {
                    outside += 1;
                }
            }
            Outcome::Failed(why) => {
                tracing::info!(mint = %x.mint, why, "substance: a check failed");
                n += 1;
                outside += 1;
            }
            Outcome::Paused(why) => {
                tracing::info!(why, "substance: paused");
                break;
            }
        }
    }
    Ok(n)
}

/// The owner's "check now" for one coin (by its mint or pool): its check,
/// whatever is due, within the same caps.
pub async fn check_now(
    svc: &Service,
    c: &Community,
    coin: &str,
) -> anyhow::Result<Result<&'static str, String>> {
    let _one = c.substance.running.lock().await;
    let pg = &svc.store.pg;
    let Some(mint) = store::mint_of(pg, coin).await? else {
        return Ok(Err(
            "The brain hasn't read what this coin is about yet (it reads coins with real trading)."
                .into(),
        ));
    };
    if ours(svc, c).await?.contains(&mint) {
        return Ok(Err(crate::community::facts::own()));
    }
    let Some(mut x) = store::to_check_one(pg, &mint).await? else {
        return Ok(Err(
            "The brain hasn't read what this coin is about yet.".into()
        ));
    };
    // A check now is never the first of two.
    if x.prev_state.is_none() {
        x.prev_state = Some("owner".into());
    }
    let cfg = super::Cfg::load(svc).await?;
    Ok(match check_coin(svc, c, &cfg, &x, c.now()).await? {
        Outcome::Done(class) => Ok(class),
        Outcome::Failed(why) | Outcome::Paused(why) => Err(why),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn repo() -> RepoFacts {
        RepoFacts {
            full_name: "example-dev/three.ws".into(),
            url: "https://github.com/example-dev/three.ws".into(),
            owner: "example-dev".into(),
            has_code: true,
            predates_days: 110.4,
            commits_before: 100,
            commits_capped: true,
            commit_days_before: 9,
            weeks_active_before: Some(3),
            contributors_before: 1,
            accounts: vec![AccountFacts {
                login: "example-dev".into(),
                age_days: 3480,
                created_at: 1_476_732_117_000,
            }],
            older_accounts: 1,
            outside_issues_before: Some(0),
            outside_prs_before: Some(0),
            ..Default::default()
        }
    }

    fn claims() -> Facts {
        Facts {
            claims_software: Some(true),
            text_read: true,
            graduated: true,
            ..Default::default()
        }
    }

    fn verdict(matches: &str, template: bool, confidence: &str) -> read::Verdict {
        read::Verdict {
            matches: matches.into(),
            template,
            copy_said: false,
            copy_of: None,
            what_it_is: None,
            held: None,
            confidence: confidence.into(),
        }
    }

    /// TM-79: a creator's domain, or a repo named like one, is never
    /// printed in the site's words.
    #[test]
    fn a_web_address_from_outside_is_never_in_the_words() {
        let mut f = claims();
        let mut r = repo();
        r.two_way = Some("site".into());
        f.repo = Some(r);
        f.website = Some("claim-freesol.com".into());
        let w = words("developer", &f, None);
        assert!(!w.contains("freesol"), "{w}");
        assert!(w.contains("the project's own site (its website)"), "{w}");
        let mut r = repo();
        r.full_name = "freesol.com/claim".into();
        f.repo = Some(r);
        let w = words("code", &f, None);
        assert!(!w.contains("freesol"), "{w}");
        assert!(
            w.starts_with("Links a repo with code: the linked repo has source code."),
            "{w}"
        );
        assert_eq!(
            shown_or("example-dev/three.ws", "x"),
            "example-dev/three.ws"
        );
        assert_eq!(shown_or("www.drop", "x"), "x");
    }

    #[test]
    fn classes_follow_the_facts() {
        // No claim, no link: pure. A repo link alone is a claim; an
        // account's isn't.
        let pure = Facts::default();
        assert_eq!(classify(&pure, None), "pure");
        let linked = Facts {
            links: vec!["a/b".into()],
            ..Default::default()
        };
        assert_eq!(classify(&linked, None), "claims_no_code");
        let person = Facts {
            links: vec!["ExampleHolder".into()],
            ..Default::default()
        };
        assert_eq!(classify(&person, None), "pure");
        // Claims, no repo.
        assert_eq!(classify(&claims(), None), "claims_no_code");
        // Real code, not named back: code; named back: developer.
        let mut f = claims();
        f.repo = Some(repo());
        assert_eq!(classify(&f, None), "code");
        f.repo.as_mut().unwrap().two_way = Some("mint".into());
        assert_eq!(classify(&f, None), "developer");
        // The model can only take substance away, and only when sure.
        assert_eq!(
            classify(&f, Some(&verdict("no", false, "high"))),
            "claims_no_code"
        );
        assert_eq!(
            classify(&f, Some(&verdict("no", false, "low"))),
            "developer"
        );
        assert_eq!(
            classify(&f, Some(&verdict("yes", true, "medium"))),
            "claims_no_code"
        );
        // A fork, a copy, code made after the coin or too new, no source:
        // no code of its own.
        for sign in ["fork", "all_at_once", "after", "clones", "new"] {
            let mut g = f.clone();
            g.repo.as_mut().unwrap().copy = vec![sign.into()];
            assert_eq!(classify(&g, None), "claims_no_code", "{sign}");
        }
        let mut g = f.clone();
        g.repo.as_mut().unwrap().has_code = false;
        assert_eq!(classify(&g, None), "claims_no_code");
        // Fees to a GitHub account that claims never make a coin developer.
        let mut g = claims();
        g.repo = Some(repo());
        g.fee = Some(FeeFacts {
            shares: vec![FeeShare {
                account: "x".into(),
                share_pct: 100.0,
                github: Some(FeeGithub {
                    user_id: "22895867".into(),
                    login: Some("example-dev".into()),
                    claimed_sol: 4745.5,
                    owns_repo: true,
                    commits_to_repo: true,
                    coins_seen: 2,
                    last_claimed: None,
                }),
            }],
            ..Default::default()
        });
        assert_eq!(classify(&g, None), "code");
    }

    /// SEC-G1, TM-77: fails closed. Text aimed at AI readers counts
    /// against, and code with a README or files the model didn't read
    /// isn't counted.
    #[test]
    fn unread_or_ai_aimed_code_never_counts() {
        let mut f = claims();
        let mut r = repo();
        r.two_way = Some("mint".into());
        r.readme = true;
        r.files = 7;
        f.repo = Some(r);
        // The model read it and found nothing against: developer.
        assert_eq!(
            classify(&f, Some(&verdict("yes", false, "high"))),
            "developer"
        );
        // No reading (no budget, a failed call, an unreadable answer).
        assert_eq!(classify(&f, None), "claims_no_code");
        f.model = Some("not asked: today's budget for reading repos is used up".into());
        let w = words("claims_no_code", &f, None);
        assert_eq!(
            w,
            "Claims software, no code counted: example-dev/three.ws has source code, but it wasn't read against what the coin claims (today's budget for reading repos is used up), so it isn't counted yet."
        );
        // Aimed at AI readers: never sent, and it counts against, even
        // with a "yes" from some earlier reading.
        f.repo.as_mut().unwrap().aimed_at_ai = true;
        assert_eq!(
            classify(&f, Some(&verdict("yes", false, "high"))),
            "claims_no_code"
        );
        assert_eq!(
            words("claims_no_code", &f, None),
            "Claims software, no code counted: the README or file names of example-dev/three.ws hold text aimed at AI readers, so its code isn't counted."
        );
        // Too new by GitHub's clock, however its commits are dated.
        let mut n = claims();
        n.repo = Some(RepoFacts {
            full_name: "evil/coded".into(),
            has_code: true,
            predates_days: 2.8,
            commits_before: 40,
            commit_days_before: 20,
            copy: vec!["new".into()],
            ..Default::default()
        });
        assert_eq!(classify(&n, None), "claims_no_code");
        assert_eq!(
            words("claims_no_code", &n, None),
            "Claims software, no code counted: GitHub says evil/coded was made only 3 days before the coin graduated, too recently for its code to count as the project's own."
        );
    }

    #[test]
    fn activity_weighs_only_what_github_timed() {
        let mut r = repo();
        assert_eq!(activity(&r), "some", "110 days old by GitHub's clock");
        r.outside_prs_before = Some(3);
        assert_eq!(activity(&r), "some", "not yet 180 days old");
        r.predates_days = 400.0;
        assert_eq!(activity(&r), "strong");
        let thin = RepoFacts {
            predates_days: 10.0,
            commits_before: 2,
            commit_days_before: 1,
            weeks_active_before: Some(1),
            ..Default::default()
        };
        assert_eq!(activity(&thin), "thin");
        assert_eq!(activity(&RepoFacts::default()), "none");
        // SEC-G1: backdated commits over many weeks weigh nothing on a
        // repo GitHub made yesterday.
        let backdated = RepoFacts {
            predates_days: 0.5,
            commits_before: 100,
            commit_days_before: 60,
            weeks_active_before: Some(30),
            ..Default::default()
        };
        assert_eq!(activity(&backdated), "none");
    }

    #[test]
    fn words_say_what_was_found_and_nothing_more() {
        let mut f = claims();
        f.repo = Some(repo());
        f.fee = Some(FeeFacts {
            shares: vec![FeeShare {
                account: "x".into(),
                share_pct: 100.0,
                github: Some(FeeGithub {
                    user_id: "22895867".into(),
                    login: Some("example-dev".into()),
                    claimed_sol: 4745.5,
                    coins_seen: 2,
                    ..Default::default()
                }),
            }],
            ..Default::default()
        });
        let w = words("code", &f, None);
        assert!(
            w.starts_with("Links a repo with code: example-dev/three.ws has source code."),
            "{w}"
        );
        assert!(w.contains("made 110 days before the coin graduated"), "{w}");
        assert!(
            w.contains("100+ commits on 9 days are dated before it (dates their authors set)"),
            "{w}"
        );
        assert!(w.contains("owned by an account made in 2016"), "{w}");
        assert!(w.contains("1 account with verified commits"), "{w}");
        assert!(w.contains("may only use the project's name"), "{w}");
        assert!(w.contains("100% of its creator fees go to GitHub account example-dev on pump.fun; that account has claimed 4,745.5 SOL in fees in all, from every coin that pays it (the brain has seen 2 coins paying it)."), "{w}");
        f.repo.as_mut().unwrap().two_way = Some("mint".into());
        f.repo.as_mut().unwrap().names_mint_in = vec!["readme".into()];
        let w = words("developer", &f, None);
        // TM-76: says what was checked, and what that doesn't show.
        assert!(
            w.starts_with(
                "Its project names this coin: example-dev/three.ws names this coin's mint in its README. That shows where the project points; it says nothing about who created the coin."
            ),
            "{w}"
        );
        for class in ["pure", "claims_no_code", "code", "developer"] {
            let w = words(class, &f, None).to_lowercase();
            assert!(w.chars().count() <= WORDS_MAX);
            for bad in [
                "scam",
                "fake",
                "rug",
                "behind this coin",
                "made this coin",
                "launched",
                "developer involved",
                "should",
                "safe",
            ] {
                assert!(!w.contains(bad), "{class}: {bad}: {w}");
            }
        }
        let mut fork = claims();
        fork.repo = Some(RepoFacts {
            full_name: "example-fork/three.ws".into(),
            fork_of: Some("example-dev/three.ws".into()),
            copy: vec!["fork".into()],
            predates_days: 1.2,
            has_code: true,
            ..Default::default()
        });
        assert_eq!(
            words("claims_no_code", &fork, None),
            "Claims software, no code counted: example-fork/three.ws is a fork of example-dev/three.ws, made 1 day before the coin graduated."
        );
        let mut none = claims();
        none.repo_missing = Some("none_linked".into());
        none.website_read = Some("read".into());
        assert_eq!(
            words("claims_no_code", &none, None),
            "Claims software, no code counted: it says it is software, but no GitHub repo is linked from its own words or its website."
        );
        // A repo name the name filter hides is never written.
        let mut bad = claims();
        bad.repo = Some(RepoFacts {
            full_name: "someone/NaziFrog".into(),
            has_code: true,
            ..Default::default()
        });
        assert!(
            words("code", &bad, None)
                .starts_with("Links a repo with code: the linked repo has source code.")
        );
        assert_eq!(sol_words(4745.509), "4,745.5");
        assert_eq!(sol_words(1234567.0), "1,234,567");
        assert_eq!(sol_words(0.04), "0");
    }
}

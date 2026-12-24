//! GitHub through the allow-listed fetcher: its API (`api.github.com`, JSON)
//! and raw files (`raw.githubusercontent.com`, the README), nothing else.
//!
//! - The token (`GITHUB_TOKEN`, a read-only one) goes only to
//!   api.github.com, as `Authorization: Bearer`; the fetcher drops it on any
//!   redirect to another host. Never logged, never stored.
//! - Every API call takes one from this hour's count
//!   (`community.substance.github_per_hour`, or `…_token` with a token)
//!   before it is made; raw files from the day's (`per_day` × 2). GitHub's
//!   own 403/429 stops the pass until the next one.
//! - Only public repos are read: a repo's own answer must say
//!   `private: false` and `visibility: public`, or nothing of it is kept
//!   and it counts as not found; every later read of a repo (its files,
//!   commits, stats, README, searches in it) is refused unless its answer
//!   was seen public in the same check; private repos are dropped from an
//!   account's list before anything is kept. A token that could see a
//!   private repo can't make the site publish it.
//! - Every answer is kept as evidence as what the check takes from it
//!   ([`kept`]: no names, emails, messages, bios or bodies of people's
//!   commits, issues or profiles), with the answer's size and SHA-256
//!   (`fetch::keep_parsed`). The README is kept as it is (the project's own
//!   public document, and the model's input).
//!
//! The parsers below read only the fields the check uses, and check every
//! name against GitHub's rules before it is used anywhere.

use std::collections::HashSet;

use chrono::{DateTime, Duration, Timelike, Utc};
use serde_json::{Value, json};

use super::Cfg;
use super::find::{owner_ok, repo_ok};
use crate::Service;
use crate::community::fetch::{self, FetchError, Fetcher, Rules};

pub const API: &str = "api.github.com";
pub const RAW: &str = "raw.githubusercontent.com";
/// The most an API answer may be (a big repo's whole file tree is more: its
/// top level is read instead).
pub const API_BYTES: usize = 1024 * 1024;
/// The most a README may be.
pub const README_BYTES: usize = 1024 * 1024;
/// The day's count the raw reads are taken from.
pub const RAW_KIND: &str = "substance.raw";

pub fn api_rules() -> Rules {
    Rules {
        hosts: vec![API.into()],
        max_bytes: API_BYTES,
        timeout: std::time::Duration::from_secs(15),
        types: vec!["application/json".into()],
        max_redirects: 2,
    }
}

pub fn raw_rules() -> Rules {
    Rules {
        hosts: vec![RAW.into()],
        max_bytes: README_BYTES,
        timeout: std::time::Duration::from_secs(15),
        types: vec!["text/plain".into(), "application/octet-stream".into()],
        max_redirects: 1,
    }
}

/// This hour's count of API calls (`community_outside_reads`, per UTC day
/// and kind).
pub fn hour_kind(now: DateTime<Utc>) -> String {
    format!("substance.github.h{:02}", now.hour())
}

/// Why a GitHub read gave nothing.
#[derive(Clone, Debug, PartialEq)]
pub enum GhError {
    NotFound,
    /// This hour's calls are used up, or GitHub said to slow down: stop the
    /// pass.
    Limited,
    TooLarge,
    Failed(String),
}

impl std::fmt::Display for GhError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            GhError::NotFound => write!(f, "not found on GitHub"),
            GhError::Limited => write!(f, "GitHub's reads for this hour are used up"),
            GhError::TooLarge => write!(f, "too large to read"),
            GhError::Failed(w) => write!(f, "{w}"),
        }
    }
}

/// GitHub for one check: counts its calls and keeps the evidence.
pub struct Gh<'a> {
    svc: &'a Service,
    fetcher: Fetcher,
    token: Option<String>,
    cap: i64,
    raw_cap: i64,
    now: DateTime<Utc>,
    pub calls: i32,
    pub raws: i32,
    pub evidence: Vec<Value>,
    /// Repos (`owner/repo`, lowercased) whose own answer said public.
    public: HashSet<String>,
}

/// A repo's own answer says it is public: `private: false` and
/// `visibility: public` (SEC-S1).
pub fn is_public(v: &Value) -> bool {
    v["private"].as_bool() == Some(false) && v["visibility"].as_str() == Some("public")
}

/// The repo (`owner/repo`, lowercased) an API path reads, and whether it is
/// the repo's own answer (`/repos/o/r`) rather than a later read of it
/// (`/repos/o/r/…`, `/search/issues?q=repo:o/r…`).
pub fn repo_in_path(path: &str) -> Option<(String, bool)> {
    if let Some(rest) = path.strip_prefix("/repos/") {
        let rest = rest.split(['?', '#']).next().unwrap_or("");
        let mut parts = rest.splitn(3, '/');
        let (o, r) = (parts.next()?, parts.next()?);
        let own = parts.next().is_none_or(str::is_empty);
        return Some((format!("{o}/{r}").to_ascii_lowercase(), own));
    }
    if let Some(q) = path.strip_prefix("/search/") {
        let i = q.find("repo:")?;
        let name: String = q[i + 5..]
            .chars()
            .take_while(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '.' | '_' | '/'))
            .collect();
        return Some((name.to_ascii_lowercase(), false));
    }
    None
}

impl<'a> Gh<'a> {
    pub fn new(
        svc: &'a Service,
        fetcher: Fetcher,
        token: Option<String>,
        cfg: &Cfg,
        now: DateTime<Utc>,
    ) -> Gh<'a> {
        let cap = cfg.github_cap(token.is_some());
        Gh {
            svc,
            fetcher,
            token,
            cap,
            raw_cap: cfg.per_day.saturating_mul(2),
            now,
            calls: 0,
            raws: 0,
            evidence: vec![],
            public: HashSet::new(),
        }
    }

    /// API calls left this hour.
    pub async fn left(&self) -> anyhow::Result<i64> {
        let used = mb_store::community_narratives::outside_count(
            &self.svc.store.pg,
            self.now.date_naive(),
            &hour_kind(self.now),
        )
        .await?;
        Ok((self.cap - used).max(0))
    }

    fn err(e: FetchError) -> GhError {
        match e {
            FetchError::DailyCap => GhError::Limited,
            FetchError::Status(404) | FetchError::Status(410) | FetchError::Status(451) => {
                GhError::NotFound
            }
            FetchError::Status(403) | FetchError::Status(429) => GhError::Limited,
            FetchError::TooLarge => GhError::TooLarge,
            e => GhError::Failed(e.to_string()),
        }
    }

    /// One API call (`path` after the host, already checked), its JSON.
    pub async fn api(
        &mut self,
        path: &str,
        label: &str,
        link: Option<&str>,
    ) -> Result<Value, GhError> {
        // A later read of a repo only after its own answer said public.
        if let Some((repo, false)) = repo_in_path(path)
            && !self.public.contains(&repo)
        {
            return Err(GhError::NotFound);
        }
        let url = format!("https://{API}{path}");
        let auth = self.token.as_ref().map(|t| format!("Bearer {t}"));
        let mut headers: Vec<(&str, &str)> = vec![("x-github-api-version", "2022-11-28")];
        if let Some(a) = auth.as_deref() {
            headers.push(("authorization", a));
        }
        let got = self
            .fetcher
            .get_within_with(
                &self.svc.store.pg,
                &hour_kind(self.now),
                self.cap,
                self.now,
                &url,
                &api_rules(),
                &headers,
            )
            .await;
        if !matches!(
            got,
            Err(FetchError::DailyCap) | Err(FetchError::NotAllowed(_))
        ) {
            self.calls += 1;
        }
        let got = got.map_err(Self::err)?;
        let mut v: Value = serde_json::from_slice(&got.bytes)
            .map_err(|_| GhError::Failed("an unreadable answer".into()))?;
        match repo_in_path(path) {
            // A repo that isn't public: nothing of it is kept or read.
            Some((_, true)) if !is_public(&v) => return Err(GhError::NotFound),
            Some((repo, true)) => {
                self.public.insert(repo);
                if let Some(r) = repo_of(&v) {
                    self.public.insert(r.full_name().to_ascii_lowercase());
                }
            }
            _ => {}
        }
        if let Some(list) = v.as_array_mut()
            && path.starts_with("/users/")
            && path.contains("/repos")
        {
            // An account's list: private repos dropped before anything.
            list.retain(|r| {
                r["private"].as_bool() != Some(true)
                    && r["visibility"].as_str().is_none_or(|x| x == "public")
            });
        }
        let hash =
            fetch::keep_parsed(self.svc, "substance.github", &got, kept(path, &v), self.now).await;
        self.evidence.push(json!({
            "kind": "github", "label": label, "url": link,
            "evidence": hash.map(|h| crate::community::graduations::hex(&h)),
        }));
        Ok(v)
    }

    /// A raw file of a repo (the README), as text.
    pub async fn raw(
        &mut self,
        owner: &str,
        repo: &str,
        branch: &str,
        path: &str,
    ) -> Result<String, GhError> {
        if !owner_ok(owner) || !repo_ok(repo) || !ref_ok(branch) || !path_ok(path) {
            return Err(GhError::Failed("not a name GitHub uses".into()));
        }
        if !self
            .public
            .contains(&format!("{owner}/{repo}").to_ascii_lowercase())
        {
            return Err(GhError::NotFound);
        }
        let url = format!("https://{RAW}/{owner}/{repo}/{branch}/{path}");
        let got = self
            .fetcher
            .get_within(
                &self.svc.store.pg,
                RAW_KIND,
                self.raw_cap,
                self.now,
                &url,
                &raw_rules(),
            )
            .await;
        if !matches!(
            got,
            Err(FetchError::DailyCap) | Err(FetchError::NotAllowed(_))
        ) {
            self.raws += 1;
        }
        let got = got.map_err(Self::err)?;
        let hash = fetch::keep(self.svc, "substance.readme", &got, self.now).await;
        self.evidence.push(json!({
            "kind": "readme", "label": "The repo's README",
            "url": format!("https://github.com/{owner}/{repo}/blob/{branch}/{path}"),
            "evidence": hash.map(|h| crate::community::graduations::hex(&h)),
        }));
        Ok(String::from_utf8_lossy(&got.bytes).into_owned())
    }
}

/// What is kept as evidence of an API answer read at `path`: only the
/// fields the check's parsers read. Commits keep their hash, dates and
/// account login (never the author's name, email or message); accounts
/// their login, id, kind, age and counts (never a name, email, bio, place
/// or site); searches their totals (never an issue's title, body or
/// author); a tree its paths.
pub fn kept(path: &str, v: &Value) -> Value {
    let pick = |x: &Value, keys: &[&str]| -> Value {
        let mut o = serde_json::Map::new();
        for k in keys {
            if let Some(y) = x.get(*k) {
                o.insert((*k).to_string(), y.clone());
            }
        }
        Value::Object(o)
    };
    let each = |f: &dyn Fn(&Value) -> Value| -> Value {
        Value::Array(v.as_array().into_iter().flatten().map(f).collect())
    };
    let p = path.split('?').next().unwrap_or("");
    let parts: Vec<&str> = p.trim_start_matches('/').split('/').collect();
    match parts.as_slice() {
        ["repos", _, _] => {
            let mut o = pick(
                v,
                &[
                    "id",
                    "name",
                    "full_name",
                    "description",
                    "homepage",
                    "created_at",
                    "pushed_at",
                    "fork",
                    "stargazers_count",
                    "forks_count",
                    "default_branch",
                    "size",
                    "archived",
                    "language",
                    "topics",
                    "private",
                    "visibility",
                ],
            );
            o["owner"] = pick(&v["owner"], &["login", "id", "type"]);
            if v["parent"].is_object() {
                o["parent"] = pick(&v["parent"], &["full_name"]);
            }
            o
        }
        ["repos", _, _, "git", "trees", ..] => json!({
            "truncated": v["truncated"],
            "tree": v["tree"].as_array().into_iter().flatten()
                .map(|e| pick(e, &["path", "type"])).collect::<Vec<_>>(),
        }),
        ["repos", _, _, "commits"] => each(&|c| {
            json!({
                "sha": c["sha"],
                "commit": {"author": {"date": c["commit"]["author"]["date"]},
                           "committer": {"date": c["commit"]["committer"]["date"]}},
                "author": {"login": c["author"]["login"]},
            })
        }),
        ["repos", _, _, "stats", "participation"] => pick(v, &["all"]),
        ["search", ..] => pick(v, &["total_count", "incomplete_results"]),
        ["users", _] | ["user", _] => pick(
            v,
            &[
                "login",
                "id",
                "type",
                "created_at",
                "public_repos",
                "followers",
            ],
        ),
        ["users", _, "repos"] => each(&|r| {
            let mut o = pick(r, &["name", "homepage", "fork", "private", "visibility"]);
            o["owner"] = pick(&r["owner"], &["login"]);
            o
        }),
        _ => json!({}),
    }
}

/// A branch name as a URL may carry it.
pub fn ref_ok(s: &str) -> bool {
    !s.is_empty()
        && s.len() <= 100
        && !s.contains("..")
        && s.chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '_' | '-' | '/'))
}

/// A file's path as a URL may carry it.
pub fn path_ok(s: &str) -> bool {
    !s.is_empty()
        && s.len() <= 200
        && !s.contains("..")
        && !s.starts_with('/')
        && s.chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '_' | '-' | '/'))
}

fn time(v: &Value) -> Option<DateTime<Utc>> {
    v.as_str()
        .and_then(|s| DateTime::parse_from_rfc3339(s).ok())
        .map(|t| t.with_timezone(&Utc))
}

/// A repo as GitHub describes it.
#[derive(Clone, Debug, PartialEq)]
pub struct Repo {
    pub id: i64,
    pub owner: String,
    pub owner_id: i64,
    pub owner_type: String,
    pub name: String,
    pub description: String,
    pub homepage: String,
    pub created_at: DateTime<Utc>,
    pub pushed_at: Option<DateTime<Utc>>,
    pub fork: bool,
    pub parent: Option<String>,
    pub stars: i64,
    pub forks: i64,
    pub default_branch: String,
    pub size_kb: i64,
    pub archived: bool,
    pub language: Option<String>,
    pub topics: Vec<String>,
}

impl Repo {
    pub fn full_name(&self) -> String {
        format!("{}/{}", self.owner, self.name)
    }
    pub fn url(&self) -> String {
        format!("https://github.com/{}/{}", self.owner, self.name)
    }
}

pub fn repo_of(v: &Value) -> Option<Repo> {
    let owner = v["owner"]["login"].as_str()?.to_string();
    let name = v["name"].as_str()?.to_string();
    if !owner_ok(&owner) || !repo_ok(&name) {
        return None;
    }
    let s = |x: &Value| x.as_str().unwrap_or("").to_string();
    Some(Repo {
        id: v["id"].as_i64()?,
        owner,
        owner_id: v["owner"]["id"].as_i64().unwrap_or(0),
        owner_type: s(&v["owner"]["type"]),
        name,
        description: s(&v["description"]),
        homepage: s(&v["homepage"]),
        created_at: time(&v["created_at"])?,
        pushed_at: time(&v["pushed_at"]),
        fork: v["fork"].as_bool().unwrap_or(false),
        parent: v["parent"]["full_name"]
            .as_str()
            .filter(|p| {
                p.split_once('/')
                    .is_some_and(|(o, r)| owner_ok(o) && repo_ok(r))
            })
            .map(String::from),
        stars: v["stargazers_count"].as_i64().unwrap_or(0),
        forks: v["forks_count"].as_i64().unwrap_or(0),
        default_branch: v["default_branch"]
            .as_str()
            .filter(|b| ref_ok(b))
            .unwrap_or("main")
            .to_string(),
        size_kb: v["size"].as_i64().unwrap_or(0),
        archived: v["archived"].as_bool().unwrap_or(false),
        language: v["language"].as_str().map(|l| l.chars().take(40).collect()),
        topics: v["topics"]
            .as_array()
            .map(|a| {
                a.iter()
                    .filter_map(|t| t.as_str())
                    .take(20)
                    .map(|t| t.chars().take(50).collect())
                    .collect()
            })
            .unwrap_or_default(),
    })
}

/// A repo's files: every path (a whole tree), or its top level.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Tree {
    /// (path, is a folder)
    pub entries: Vec<(String, bool)>,
    pub whole: bool,
}

pub fn tree_of(v: &Value, whole: bool) -> Tree {
    let entries = v["tree"]
        .as_array()
        .map(|a| {
            a.iter()
                .filter_map(|e| {
                    let p = e["path"].as_str()?;
                    (p.len() <= 300).then(|| (p.to_string(), e["type"] == "tree"))
                })
                .collect()
        })
        .unwrap_or_default();
    Tree {
        entries,
        whole: whole && v["truncated"].as_bool() != Some(true),
    }
}

const SOURCE: &[&str] = &[
    "rs", "ts", "tsx", "js", "jsx", "mjs", "cjs", "py", "go", "sol", "move", "c", "h", "cc", "cpp",
    "hpp", "cs", "java", "kt", "swift", "rb", "php", "scala", "ex", "exs", "erl", "hs", "ml",
    "clj", "dart", "lua", "zig", "nim", "vue", "svelte", "sh", "jl", "cairo", "circom", "ipynb",
    "m", "mm", "fs", "r",
];
const MANIFESTS: &[&str] = &[
    "package.json",
    "cargo.toml",
    "go.mod",
    "pyproject.toml",
    "requirements.txt",
    "setup.py",
    "pom.xml",
    "build.gradle",
    "build.gradle.kts",
    "gemfile",
    "composer.json",
    "anchor.toml",
    "makefile",
    "cmakelists.txt",
    "deno.json",
    "foundry.toml",
    "hardhat.config.ts",
    "hardhat.config.js",
    "move.toml",
    "pubspec.yaml",
    "mix.exs",
];
const SOURCE_DIRS: &[&str] = &[
    "src",
    "lib",
    "app",
    "apps",
    "api",
    "packages",
    "programs",
    "crates",
    "contracts",
    "cmd",
    "pkg",
    "server",
    "client",
    "backend",
    "frontend",
    "sdk",
    "services",
    "core",
    "agent",
    "agents",
    "bot",
];
const VENDORED: &[&str] = &[
    "node_modules/",
    "vendor/",
    "dist/",
    "build/",
    "third_party/",
    ".git/",
];

/// What a repo's files say about its code.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Layout {
    /// Source files (a whole tree), else `None`.
    pub source_files: Option<usize>,
    pub files: usize,
    pub manifests: Vec<String>,
    pub source_dirs: Vec<String>,
    /// The README at the top, when there is one.
    pub readme: Option<String>,
    pub whole: bool,
    /// Whether real source code is there: a whole tree with at least 3
    /// source files (or 1 and a manifest); a top level with a manifest and
    /// a source folder, or 3 source files.
    pub has_code: bool,
}

fn ext(p: &str) -> String {
    p.rsplit('/')
        .next()
        .and_then(|f| f.rsplit_once('.').map(|(_, e)| e.to_ascii_lowercase()))
        .unwrap_or_default()
}

pub fn layout(t: &Tree) -> Layout {
    let mut l = Layout {
        whole: t.whole,
        ..Default::default()
    };
    let mut src = 0;
    for (p, dir) in &t.entries {
        let lower = p.to_ascii_lowercase();
        if VENDORED
            .iter()
            .any(|v| lower.starts_with(v) || lower.contains(&format!("/{v}")))
        {
            continue;
        }
        let top = !p.contains('/');
        if *dir {
            if top && SOURCE_DIRS.contains(&lower.as_str()) {
                l.source_dirs.push(p.clone());
            }
            continue;
        }
        l.files += 1;
        let file = lower.rsplit('/').next().unwrap_or("");
        if MANIFESTS.contains(&file) && l.manifests.len() < 10 {
            l.manifests.push(p.clone());
        }
        if top
            && l.readme.is_none()
            && (file == "readme.md" || file == "readme" || file.starts_with("readme."))
        {
            l.readme = Some(p.clone());
        }
        if SOURCE.contains(&ext(p).as_str()) {
            src += 1;
        }
    }
    if t.whole {
        l.source_files = Some(src);
        l.has_code = src >= 3 || (src >= 1 && !l.manifests.is_empty());
    } else {
        l.has_code = (!l.manifests.is_empty() && !l.source_dirs.is_empty()) || src >= 3;
    }
    l
}

/// The file layout as the model reads it: folders marked with `/`, at most
/// `max` lines, shallow paths first.
pub fn layout_lines(t: &Tree, max: usize) -> Vec<String> {
    let mut v: Vec<&(String, bool)> = t.entries.iter().collect();
    v.sort_by_key(|(p, _)| (p.matches('/').count(), p.clone()));
    v.into_iter()
        .take(max)
        .map(|(p, d)| if *d { format!("{p}/") } else { p.clone() })
        .collect()
}

/// A commit: when (its author's date, as the committer gave it) and by
/// whom (the GitHub account it was linked to, if any), and whether GitHub
/// verified its signature (only then is the account link more than the
/// committer's word).
#[derive(Clone, Debug, PartialEq)]
pub struct Commit {
    pub at: DateTime<Utc>,
    pub author: Option<String>,
    pub verified: bool,
}

pub fn commits_of(v: &Value) -> Vec<Commit> {
    v.as_array()
        .map(|a| {
            a.iter()
                .filter_map(|c| {
                    Some(Commit {
                        at: time(&c["commit"]["author"]["date"])
                            .or_else(|| time(&c["commit"]["committer"]["date"]))?,
                        author: c["author"]["login"]
                            .as_str()
                            .filter(|l| owner_ok(l.trim_end_matches("[bot]")))
                            .map(String::from),
                        verified: c["commit"]["verification"]["verified"] == true,
                    })
                })
                .collect()
        })
        .unwrap_or_default()
}

/// Weeks with at least one commit from `from` to `to`, from GitHub's
/// participation stats (52 weekly counts, the last being the week of
/// `fetched`); `None` when GitHub hadn't computed them, or the window is
/// older than a year.
pub fn weeks_active(
    v: &Value,
    fetched: DateTime<Utc>,
    from: DateTime<Utc>,
    to: DateTime<Utc>,
) -> Option<i32> {
    let all = v["all"].as_array()?;
    if all.len() != 52 || to < fetched - Duration::weeks(52) {
        return None;
    }
    let mut n = 0;
    for (i, c) in all.iter().enumerate() {
        let end = fetched - Duration::weeks((51 - i) as i64);
        let start = end - Duration::weeks(1);
        if end > from && start < to && c.as_i64().unwrap_or(0) > 0 {
            n += 1;
        }
    }
    Some(n)
}

/// A GitHub account.
#[derive(Clone, Debug, PartialEq)]
pub struct Account {
    pub login: String,
    pub id: i64,
    pub kind: String,
    pub created_at: DateTime<Utc>,
    pub public_repos: i64,
    pub followers: i64,
}

pub fn account_of(v: &Value) -> Option<Account> {
    let login = v["login"].as_str()?.to_string();
    if !owner_ok(login.trim_end_matches("[bot]")) {
        return None;
    }
    Some(Account {
        login,
        id: v["id"].as_i64()?,
        kind: v["type"].as_str().unwrap_or("").chars().take(20).collect(),
        created_at: time(&v["created_at"])?,
        public_repos: v["public_repos"].as_i64().unwrap_or(0),
        followers: v["followers"].as_i64().unwrap_or(0),
    })
}

/// A search's total (`total_count`), when the search was complete.
pub fn search_total(v: &Value) -> Option<i64> {
    if v["incomplete_results"].as_bool() == Some(true) {
        return None;
    }
    v["total_count"].as_i64()
}

/// An account's repo whose homepage is `site` (the coin's website).
pub fn repo_with_home(v: &Value, site_host: &str) -> Option<(String, String)> {
    v.as_array()?.iter().find_map(|r| {
        let home = r["homepage"].as_str()?;
        let name = r["name"].as_str()?;
        let owner = r["owner"]["login"].as_str()?;
        (owner_ok(owner)
            && repo_ok(name)
            && !r["fork"].as_bool().unwrap_or(false)
            && super::find::same_site(home, site_host))
        .then(|| (owner.to_string(), name.to_string()))
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::TimeZone;

    fn fx(name: &str) -> Value {
        let p = format!(
            "{}/tests/fixtures/community/substance/{name}",
            env!("CARGO_MANIFEST_DIR")
        );
        serde_json::from_str(&std::fs::read_to_string(p).unwrap()).unwrap()
    }

    #[test]
    fn real_answers_parse() {
        let r = repo_of(&fx("gh-repo-three.json")).unwrap();
        assert_eq!(r.full_name(), "example-dev/three.ws");
        assert_eq!(r.owner_id, 22_895_867);
        assert_eq!(r.homepage, "https://three.ws");
        assert_eq!(r.created_at.to_rfc3339(), "2026-01-08T20:46:03+00:00");
        assert!(!r.fork);
        assert_eq!(r.default_branch, "main");
        let f = repo_of(&fx("gh-repo-fork.json")).unwrap();
        assert!(f.fork);
        assert_eq!(f.parent.as_deref(), Some("example-dev/three.ws"));

        let top = tree_of(&fx("gh-tree-three.json"), false);
        let l = layout(&top);
        assert!(!l.whole);
        assert_eq!(l.source_files, None);
        assert_eq!(l.readme.as_deref(), Some("README.md"));
        assert!(l.source_dirs.contains(&"api".to_string()));
        assert!(
            l.manifests.contains(&"package.json".to_string()),
            "{:?}",
            l.manifests
        );
        assert!(l.has_code);

        // A real plugin repo: Markdown and settings, no source code.
        let plugin = tree_of(&fx("gh-tree-plugin.json"), true);
        let l = layout(&plugin);
        assert!(l.whole);
        assert_eq!(l.source_files, Some(0));
        assert!(!l.has_code);
        assert!(
            layout_lines(&plugin, 5)
                .iter()
                .all(|p| !p.contains('/') || p.ends_with('/'))
        );

        let cs = commits_of(&fx("gh-commits-three.json"));
        assert_eq!(cs.len(), 100);
        assert!(
            cs.iter()
                .all(|c| c.author.as_deref() == Some("example-dev"))
        );
        assert_eq!(cs[99].at.to_rfc3339(), "2026-04-20T10:31:29+00:00");

        let a = account_of(&fx("gh-user-example-dev.json")).unwrap();
        assert_eq!(a.login, "example-dev");
        assert_eq!(a.created_at.to_rfc3339(), "2016-10-17T19:21:57+00:00");
        assert_eq!(
            account_of(&fx("gh-userid-6174313.json")).unwrap().login,
            "ExampleHolder"
        );
        assert_eq!(search_total(&fx("gh-search-none.json")), Some(0));
        assert_eq!(
            search_total(&json!({"total_count": 3, "incomplete_results": true})),
            None
        );

        assert_eq!(
            repo_with_home(&fx("gh-repos-example-dev.json"), "three.ws"),
            Some(("example-dev".to_string(), "three.ws".to_string()))
        );
        assert_eq!(
            repo_with_home(&fx("gh-repos-example-dev.json"), "nowhere.example"),
            None
        );
    }

    #[test]
    fn weeks_come_from_participation() {
        // Recorded 20 Dec 2026: the repo was made on 8 Jan, but its commits
        // start in the week of 20 Apr, so 3 weeks had commits before the
        // coin (29 Apr).
        let fetched = Utc.with_ymd_and_hms(2026, 12, 20, 11, 50, 0).unwrap();
        let from = Utc.with_ymd_and_hms(2026, 1, 8, 20, 46, 3).unwrap();
        let to = Utc.with_ymd_and_hms(2026, 4, 29, 5, 30, 0).unwrap();
        let w = weeks_active(&fx("gh-participation-three.json"), fetched, from, to).unwrap();
        assert_eq!(w, 3);
        assert_eq!(weeks_active(&json!({}), fetched, from, to), None);
        assert_eq!(
            weeks_active(
                &fx("gh-participation-three.json"),
                fetched,
                from - Duration::weeks(60),
                to - Duration::weeks(60)
            ),
            None
        );
    }

    #[test]
    fn only_public_repos_are_read() {
        assert!(is_public(&fx("gh-repo-three.json")));
        for (private, visibility) in [
            (json!(true), json!("private")),
            (json!(false), json!("internal")),
            (json!(true), json!("public")),
            (json!(null), json!("public")),
            (json!(false), json!(null)),
        ] {
            let mut v = fx("gh-repo-three.json");
            v["private"] = private;
            v["visibility"] = visibility;
            assert!(!is_public(&v), "{v}");
        }
        assert_eq!(
            repo_in_path("/repos/Example-dev/three.ws"),
            Some(("example-dev/three.ws".into(), true))
        );
        assert_eq!(
            repo_in_path("/repos/a/b/git/trees/main?recursive=1"),
            Some(("a/b".into(), false))
        );
        assert_eq!(
            repo_in_path("/repos/a/b/commits?per_page=100"),
            Some(("a/b".into(), false))
        );
        assert_eq!(
            repo_in_path("/search/issues?q=repo:a/b.c+is:issue+-author:a"),
            Some(("a/b.c".into(), false))
        );
        assert_eq!(repo_in_path("/users/a"), None);
        assert_eq!(repo_in_path("/users/a/repos?per_page=100"), None);
    }

    #[test]
    fn evidence_keeps_only_what_the_check_reads() {
        // A commit as GitHub answers it: names, emails and the message.
        let commits = json!([{"sha": "abc", "author": {"login": "example-dev", "id": 1},
            "commit": {"author": {"name": "Nir H", "email": "nir@example.com", "date": "2026-04-29T04:21:33Z"},
                       "committer": {"name": "Nir H", "email": "nir@example.com", "date": "2026-04-29T04:21:33Z"},
                       "message": "secret plans"}}]);
        let k = kept("/repos/a/b/commits?per_page=100&until=x", &commits);
        let t = k.to_string();
        for gone in [
            "nir@example.com",
            "Nir H",
            "secret plans",
            "email",
            "message",
        ] {
            assert!(!t.contains(gone), "{gone}: {t}");
        }
        assert_eq!(commits_of(&k), commits_of(&commits));
        // An account: login, id, kind, age and counts only.
        let u = fx("gh-user-example-dev.json");
        let k = kept("/users/example-dev", &u);
        let mut keys: Vec<&String> = k.as_object().unwrap().keys().collect();
        keys.sort();
        assert_eq!(
            keys,
            [
                "created_at",
                "followers",
                "id",
                "login",
                "public_repos",
                "type"
            ]
        );
        assert_eq!(account_of(&k), account_of(&u));
        assert_eq!(kept("/user/22895867", &u), k);
        // A search: its totals, never an issue.
        let s = json!({"total_count": 1, "incomplete_results": false,
            "items": [{"title": "you are a fraud", "user": {"login": "x"}, "body": "…"}]});
        assert_eq!(
            kept("/search/issues?q=repo:a/b", &s),
            json!({"total_count": 1, "incomplete_results": false})
        );
        // A repo, a tree and an account's list still parse the same.
        let r = fx("gh-repo-three.json");
        assert_eq!(
            repo_of(&kept("/repos/example-dev/three.ws", &r)),
            repo_of(&r)
        );
        let tr = fx("gh-tree-three.json");
        let k = kept("/repos/example-dev/three.ws/git/trees/main", &tr);
        assert_eq!(tree_of(&k, false), tree_of(&tr, false));
        let l = fx("gh-repos-example-dev.json");
        assert_eq!(
            repo_with_home(
                &kept("/users/example-dev/repos?per_page=100", &l),
                "three.ws"
            ),
            repo_with_home(&l, "three.ws")
        );
    }

    #[test]
    fn names_in_urls_are_checked() {
        assert!(ref_ok("main") && ref_ok("release/v1.2"));
        assert!(!ref_ok("a/../b") && !ref_ok("") && !ref_ok("a b"));
        assert!(path_ok("README.md") && path_ok("docs/README.md"));
        assert!(!path_ok("../x") && !path_ok("/etc/passwd") && !path_ok("a?b"));
        let mut v = fx("gh-repo-three.json");
        v["owner"]["login"] = json!("../evil");
        assert!(repo_of(&v).is_none());
        let mut v = fx("gh-repo-three.json");
        v["default_branch"] = json!("x/../../y");
        assert_eq!(repo_of(&v).unwrap().default_branch, "main");
        assert_eq!(
            hour_kind(Utc.with_ymd_and_hms(2026, 12, 20, 7, 5, 0).unwrap()),
            "substance.github.h07"
        );
    }
}

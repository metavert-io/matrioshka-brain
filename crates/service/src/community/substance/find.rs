//! Finding a coin's code from its own words (pure functions, no network):
//! GitHub links in its description, its links and its website's page; the
//! website worth reading; whether a project's text names a mint or a
//! ticker; README lines that clone another repo.
//!
//! Every name taken from outside text is checked against GitHub's own
//! rules (an owner of letters, digits and single hyphens, at most 39; a
//! repo of letters, digits, `.`, `_` and `-`, at most 100) before it goes
//! into a URL, so nothing else ever reaches the fetcher's path.

/// A GitHub account or repo named by a link.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Link {
    pub owner: String,
    pub repo: Option<String>,
}

impl Link {
    /// `owner/repo`, or `owner` for an account.
    pub fn name(&self) -> String {
        match &self.repo {
            Some(r) => format!("{}/{r}", self.owner),
            None => self.owner.clone(),
        }
    }

    pub fn same(&self, o: &Link) -> bool {
        self.owner.eq_ignore_ascii_case(&o.owner)
            && match (&self.repo, &o.repo) {
                (Some(a), Some(b)) => a.eq_ignore_ascii_case(b),
                (None, None) => true,
                _ => false,
            }
    }
}

/// Paths under github.com that aren't accounts.
const RESERVED: &[&str] = &[
    "about",
    "account",
    "apps",
    "blog",
    "codespaces",
    "collections",
    "contact",
    "copilot",
    "customer-stories",
    "dashboard",
    "enterprise",
    "events",
    "explore",
    "features",
    "git-guides",
    "home",
    "issues",
    "join",
    "login",
    "logout",
    "marketplace",
    "mobile",
    "new",
    "nonprofit",
    "notifications",
    "organizations",
    "orgs",
    "pricing",
    "pulls",
    "readme",
    "resources",
    "search",
    "security",
    "sessions",
    "settings",
    "signup",
    "site",
    "solutions",
    "sponsors",
    "team",
    "topics",
    "trending",
    "users",
];

/// A GitHub login: letters, digits and single hyphens, not at either end,
/// at most 39.
pub fn owner_ok(s: &str) -> bool {
    !s.is_empty()
        && s.len() <= 39
        && s.chars().all(|c| c.is_ascii_alphanumeric() || c == '-')
        && !s.starts_with('-')
        && !s.ends_with('-')
        && !s.contains("--")
}

/// A repo's name: letters, digits, `.`, `_`, `-`, at most 100, not `.`/`..`.
pub fn repo_ok(s: &str) -> bool {
    !s.is_empty()
        && s.len() <= 100
        && s != "."
        && s != ".."
        && s.chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '_' | '-'))
}

fn stop(c: char) -> bool {
    c.is_whitespace()
        || matches!(
            c,
            '"' | '\''
                | '<'
                | '>'
                | '('
                | ')'
                | '['
                | ']'
                | '{'
                | '}'
                | '#'
                | '?'
                | ','
                | ';'
                | '`'
                | '|'
                | '\\'
                | '*'
        )
}

/// The most of a path after `github.com/` read (an owner, a slash and a
/// repo fit well within it): reading to the end of the text for every
/// `github.com/` would take time growing with its square (TM-78).
pub const PATH_MAX: usize = 300;
/// The most links taken from one text (the check uses the first few).
pub const LINKS_MAX: usize = 64;
/// Of a README, what is scanned for a `git clone` of another repo: its
/// first 64 KB, lines of at most 4 KB.
pub const CLONE_SCAN_BYTES: usize = 64 * 1024;
pub const CLONE_LINE_BYTES: usize = 4 * 1024;

/// The account or repo a path after `github.com/` names, if it is one.
fn link_from_path(path: &str) -> Option<Link> {
    let path: String = path
        .chars()
        .take(PATH_MAX)
        .take_while(|c| !stop(*c))
        .collect();
    let mut parts = path.split('/').filter(|p| !p.is_empty());
    let mut owner = parts.next()?.to_string();
    if owner.eq_ignore_ascii_case("orgs") {
        owner = parts.next()?.to_string();
        return owner_ok(&owner).then_some(Link { owner, repo: None });
    }
    if RESERVED.iter().any(|r| owner.eq_ignore_ascii_case(r)) || !owner_ok(&owner) {
        return None;
    }
    let repo = parts.next().map(|r| {
        let r = r.trim_end_matches(['.', ':']);
        r.strip_suffix(".git").unwrap_or(r).to_string()
    });
    match repo {
        Some(r) if repo_ok(&r) => Some(Link {
            owner,
            repo: Some(r),
        }),
        Some(_) => Some(Link { owner, repo: None }),
        None => Some(Link { owner, repo: None }),
    }
}

/// Every GitHub account and repo linked in `text` (github.com and
/// www.github.com only; gists, raw files and look-alike hosts aren't), and
/// GitHub Pages sites (`owner.github.io/repo` names that repo,
/// `owner.github.io` the account), each once, in order; at most
/// [`LINKS_MAX`]. Time grows with the text's length, whatever it holds.
pub fn github_links(text: &str) -> Vec<Link> {
    let mut out: Vec<Link> = vec![];
    let mut push = |l: Link| {
        if !out.iter().any(|x| x.same(&l)) {
            out.push(l);
        }
        out.len() < LINKS_MAX
    };
    let lower = text.to_ascii_lowercase();
    let mut from = 0;
    let mut room = true;
    while room && let Some(i) = lower[from..].find("github.com/") {
        let at = from + i;
        from = at + "github.com/".len();
        // The host must be github.com itself or www.github.com, at the
        // start of a URL (after `://`) or of a word: never a path's part.
        let before = &lower[..at];
        let host_start = before
            .rfind(|c: char| !(c.is_ascii_alphanumeric() || c == '.' || c == '-'))
            .map_or(0, |j| j + 1);
        let sub = &before[host_start..];
        if !(sub.is_empty() || sub == "www.") {
            continue;
        }
        let head = &before[..host_start];
        match head.chars().last() {
            None => {}
            Some('/') if head.ends_with("://") => {}
            Some('/') | Some('@') | Some(':') | Some('%') => continue,
            Some(_) => {}
        }
        if let Some(l) = link_from_path(&text[from..]) {
            room = push(l);
        }
    }
    let mut from = 0;
    while room && let Some(i) = lower[from..].find(".github.io") {
        let at = from + i;
        from = at + ".github.io".len();
        let before = &text[..at];
        let start = before
            .rfind(|c: char| !(c.is_ascii_alphanumeric() || c == '-'))
            .map_or(0, |j| j + 1);
        let owner = &before[start..];
        let head = &text[..start];
        match head.chars().last() {
            None => {}
            Some('/') if head.ends_with("://") => {}
            Some('/') | Some('.') | Some('@') | Some(':') | Some('%') => continue,
            Some(_) => {}
        }
        if !owner_ok(owner) {
            continue;
        }
        let rest = &text[from..];
        let repo = rest
            .strip_prefix('/')
            .map(|p| {
                p.chars()
                    .take(PATH_MAX)
                    .take_while(|c| !stop(*c) && *c != '/')
                    .collect::<String>()
            })
            .filter(|r| repo_ok(r) && !r.contains('.') || r_ok_dotted(r));
        room = push(Link {
            owner: owner.to_string(),
            repo: Some(repo.unwrap_or_else(|| format!("{owner}.github.io"))),
        });
    }
    out
}

/// A Pages path segment that looks like a repo even with a dot (a file like
/// `index.html` isn't one).
fn r_ok_dotted(r: &str) -> bool {
    repo_ok(r)
        && r.contains('.')
        && !r.rsplit('.').next().is_some_and(|ext| {
            matches!(
                ext.to_ascii_lowercase().as_str(),
                "html" | "htm" | "js" | "css" | "png" | "jpg" | "svg" | "json" | "md" | "pdf"
            )
        })
}

/// Hosts that are someone's page on a platform, never a coin's own website.
const NOT_A_SITE: &[&str] = &[
    "x.com",
    "twitter.com",
    "t.me",
    "telegram.me",
    "telegram.org",
    "discord.gg",
    "discord.com",
    "github.com",
    "gist.github.com",
    "instagram.com",
    "tiktok.com",
    "youtube.com",
    "youtu.be",
    "facebook.com",
    "reddit.com",
    "pump.fun",
    "dexscreener.com",
    "linktr.ee",
    "medium.com",
    "warpcast.com",
    "bsky.app",
];

/// The coin's own website among its links: the first https link whose host
/// isn't a social or trading platform. Returns the URL to read and its host.
/// The URL is always the site's root, `https://<host>/`: never the link's
/// path, query or fragment, which the coin's creator chooses and a page may
/// echo back (a search page answering `?s=<mint>` would then "name" the
/// mint on a real project's site).
pub fn website(links: &[String]) -> Option<(String, String)> {
    links.iter().find_map(|l| {
        let u = reqwest::Url::parse(l.trim()).ok()?;
        if u.scheme() != "https" {
            return None;
        }
        let host = u.host_str()?.trim_end_matches('.').to_ascii_lowercase();
        if host.parse::<std::net::IpAddr>().is_ok() || !host.contains('.') {
            return None;
        }
        let bare = host.strip_prefix("www.").unwrap_or(&host);
        if NOT_A_SITE
            .iter()
            .any(|n| bare == *n || bare.ends_with(&format!(".{n}")))
            || bare.ends_with(".github.io")
        {
            return None;
        }
        Some((format!("https://{host}/"), host))
    })
}

/// The hosts a website's page may be read from: its own, with and without
/// `www.` (a redirect between them is common).
pub fn site_hosts(host: &str) -> Vec<String> {
    let bare = host.strip_prefix("www.").unwrap_or(host);
    vec![bare.to_string(), format!("www.{bare}")]
}

/// Whether a URL's host is `host` (with or without `www.`).
pub fn same_site(url: &str, host: &str) -> bool {
    let norm = |h: &str| {
        h.trim_end_matches('.')
            .to_ascii_lowercase()
            .trim_start_matches("www.")
            .to_string()
    };
    let with_scheme = if url.contains("://") {
        url.to_string()
    } else {
        format!("https://{url}")
    };
    reqwest::Url::parse(&with_scheme)
        .ok()
        .and_then(|u| u.host_str().map(norm))
        .is_some_and(|h| !h.is_empty() && h == norm(host))
}

/// Letters and digits of `s`, lowercased (to compare names).
pub fn squash(s: &str) -> String {
    s.chars()
        .filter(|c| c.is_ascii_alphanumeric())
        .map(|c| c.to_ascii_lowercase())
        .collect()
}

/// Of the repos a website's page links, the coin's: the only one, or the
/// one named like the site, the coin's name or its ticker. `None` when
/// that can't be told (a page linking the libraries it uses, say).
pub fn site_repo(links: &[Link], host: &str, coin_names: &[&str]) -> Option<Link> {
    let repos: Vec<&Link> = links.iter().filter(|l| l.repo.is_some()).collect();
    if repos.len() == 1 {
        return Some(repos[0].clone());
    }
    let label = host
        .strip_prefix("www.")
        .unwrap_or(host)
        .split('.')
        .next()
        .unwrap_or("");
    let mut want: Vec<String> = vec![
        squash(host.strip_prefix("www.").unwrap_or(host)),
        squash(label),
    ];
    want.extend(coin_names.iter().map(|n| squash(n)));
    want.retain(|w| w.len() >= 3);
    let fits: Vec<&&Link> = repos
        .iter()
        .filter(|l| want.contains(&squash(l.repo.as_deref().unwrap_or(""))))
        .collect();
    (fits.len() == 1).then(|| (*fits[0]).clone())
}

/// Whether `text` names `mint` (exactly: base58 is case-sensitive).
pub fn names_mint(text: &str, mint: &str) -> bool {
    mint.len() >= 32 && text.contains(mint)
}

/// Whether a page read from `url` names `mint` by itself: the mint is in
/// `text`, and not in the URL that answered (which the page could have
/// echoed back).
pub fn page_names_mint(text: &str, mint: &str, url: &str) -> bool {
    names_mint(text, mint) && !names_mint(url, mint) && !names_mint(&decoded(url), mint)
}

/// `s` with its `%XX` escapes decoded (bytes that aren't UTF-8 replaced).
fn decoded(s: &str) -> String {
    let b = s.as_bytes();
    let mut out = Vec::with_capacity(b.len());
    let mut i = 0;
    while i < b.len() {
        let hex = |c: u8| (c as char).to_digit(16);
        if b[i] == b'%'
            && i + 2 < b.len()
            && let (Some(h), Some(l)) = (hex(b[i + 1]), hex(b[i + 2]))
        {
            out.push((h * 16 + l) as u8);
            i += 3;
            continue;
        }
        out.push(b[i]);
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

/// Whether `text` names `$TICKER` (the dollar sign, then the ticker, then
/// no more letters or digits; a ticker of at least 3 characters).
pub fn names_ticker(text: &str, ticker: &str) -> bool {
    let t = ticker.trim().trim_start_matches('$');
    if t.chars().count() < 3 || !t.chars().all(|c| c.is_ascii_alphanumeric()) {
        return false;
    }
    let want = format!("${}", t.to_ascii_lowercase());
    let lower = text.to_ascii_lowercase();
    let mut from = 0;
    while let Some(i) = lower[from..].find(&want) {
        let end = from + i + want.len();
        if !lower[end..]
            .chars()
            .next()
            .is_some_and(|c| c.is_ascii_alphanumeric())
        {
            return true;
        }
        from = end;
    }
    false
}

/// Another repo a README tells you to clone (`git clone …github.com/o/r`),
/// other than `own`: a sign the code was copied from it. Only the README's
/// first [`CLONE_SCAN_BYTES`] are read, lines of at most
/// [`CLONE_LINE_BYTES`] (a real install line is short).
pub fn clones_other(readme: &str, own: &Link) -> Option<Link> {
    let mut end = readme.len().min(CLONE_SCAN_BYTES);
    while !readme.is_char_boundary(end) {
        end -= 1;
    }
    readme[..end]
        .lines()
        .filter(|l| l.len() <= CLONE_LINE_BYTES)
        .filter(|l| l.to_ascii_lowercase().contains("git clone"))
        .flat_map(github_links)
        .find(|l| l.repo.is_some() && !l.same(own))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn l(owner: &str, repo: Option<&str>) -> Link {
        Link {
            owner: owner.into(),
            repo: repo.map(String::from),
        }
    }

    #[test]
    fn github_links_are_read_from_text() {
        let t = "Code: https://github.com/example-dev/three.ws and https://www.github.com/Foo-Bar/x_y.git, \
                 also (github.com/solo) and https://github.com/example-dev/three.ws/tree/main/api";
        assert_eq!(
            github_links(t),
            vec![
                l("example-dev", Some("three.ws")),
                l("Foo-Bar", Some("x_y")),
                l("solo", None),
            ]
        );
        // Accounts, orgs, query strings and fragments.
        assert_eq!(
            github_links("https://github.com/ExampleHolder"),
            vec![l("ExampleHolder", None)]
        );
        assert_eq!(
            github_links("https://github.com/orgs/metavert-io/repositories"),
            vec![l("metavert-io", None)]
        );
        assert_eq!(
            github_links("https://github.com/a/b?tab=readme#top"),
            vec![l("a", Some("b"))]
        );
        // Not GitHub: look-alikes, gists, raw files, reserved paths, bad names.
        for bad in [
            "https://notgithub.com/a/b",
            "https://github.com.evil.io/a/b",
            "https://evil.io/github.com/a/b",
            "https://gist.github.com/a/123",
            "https://raw.githubusercontent.com/a/b/main/x",
            "https://github.com/features/copilot",
            "https://github.com/sponsors/x",
            "https://github.com/-bad-/x",
            "https://github.com/a--b/x",
            "git@github.com:a/b.git",
            "https://github.com/",
        ] {
            assert!(github_links(bad).is_empty(), "{bad}");
        }
        // Path tricks never reach a name.
        assert_eq!(
            github_links("https://github.com/a/..%2f..%2fetc"),
            vec![l("a", None)]
        );
        // Pages sites name their repo.
        assert_eq!(
            github_links("see https://example-dev.github.io/three.ws/ and https://solo.github.io/"),
            vec![
                l("example-dev", Some("three.ws")),
                l("solo", Some("solo.github.io"))
            ]
        );
        assert_eq!(
            github_links("https://solo.github.io/index.html"),
            vec![l("solo", Some("solo.github.io"))]
        );
    }

    #[test]
    fn the_website_is_the_first_link_of_its_own() {
        let links = vec![
            "https://x.com/trythreews/status/1".to_string(),
            "https://t.me/x".to_string(),
            "http://plain.example".to_string(),
            "https://three.ws/".to_string(),
        ];
        assert_eq!(
            website(&links),
            Some(("https://three.ws/".to_string(), "three.ws".to_string()))
        );
        assert_eq!(website(&["https://github.com/a/b".to_string()]), None);
        assert_eq!(website(&["https://www.pump.fun/x".to_string()]), None);
        assert_eq!(website(&["https://1.2.3.4/".to_string()]), None);
        assert_eq!(website(&["https://a.github.io/".to_string()]), None);
        // Only ever the root: the creator's path, query, fragment and port
        // are dropped (a page could echo them back).
        let mint = "FeMbDoX7R1Psc4GEcvJdsbNbZA3bfztcyDCatJVJpump";
        assert_eq!(
            website(&[format!("https://realproject.example/?s={mint}")]),
            Some((
                "https://realproject.example/".to_string(),
                "realproject.example".to_string()
            ))
        );
        assert_eq!(
            website(&[format!("https://WWW.Real.example:8443/search/{mint}#top")]),
            Some((
                "https://www.real.example/".to_string(),
                "www.real.example".to_string()
            ))
        );
        assert_eq!(site_hosts("www.three.ws"), vec!["three.ws", "www.three.ws"]);
        assert!(same_site("https://three.ws", "www.three.ws"));
        assert!(same_site("three.ws/docs", "three.ws"));
        assert!(!same_site("https://evil-three.ws", "three.ws"));
        assert!(!same_site("", "three.ws"));
    }

    #[test]
    fn a_page_linking_many_repos_names_none_unless_one_fits() {
        let one = vec![l("example-dev", Some("three.ws")), l("example-dev", None)];
        assert_eq!(site_repo(&one, "three.ws", &[]), Some(one[0].clone()));
        let many = vec![
            l("vercel", Some("next.js")),
            l("example-dev", Some("three.ws")),
            l("mrdoob", Some("three.js")),
        ];
        assert_eq!(
            site_repo(&many, "three.ws", &[]),
            Some(l("example-dev", Some("three.ws")))
        );
        assert_eq!(site_repo(&many, "example.com", &["nothing"]), None);
        let named = vec![l("a", Some("hatcat")), l("b", Some("lib"))];
        assert_eq!(
            site_repo(&named, "x.io", &["Hat Cat"]),
            Some(l("a", Some("hatcat")))
        );
    }

    #[test]
    fn mints_and_tickers_are_named_exactly() {
        let mint = "FeMbDoX7R1Psc4GEcvJdsbNbZA3bfztcyDCatJVJpump";
        assert!(names_mint(&format!("CA: `{mint}`"), mint));
        assert!(!names_mint(&mint.to_lowercase(), mint));
        assert!(!names_mint("anything", "short"));
        // A page that names the mint only because its URL did isn't counted.
        assert!(page_names_mint(
            &format!("CA {mint}"),
            mint,
            "https://a.example/"
        ));
        assert!(!page_names_mint(
            &format!("Results for {mint}"),
            mint,
            &format!("https://a.example/?s={mint}")
        ));
        let escaped: String = mint.chars().map(|c| format!("%{:02X}", c as u32)).collect();
        assert!(!page_names_mint(
            &format!("Results for {mint}"),
            mint,
            &format!("https://a.example/x?q={escaped}")
        ));
        assert!(names_ticker("`$THREE` is the token", "three"));
        assert!(names_ticker("buy $three.", "$THREE"));
        assert!(!names_ticker("$THREEWS", "three"));
        assert!(!names_ticker("THREE", "three"));
        assert!(!names_ticker("$AI", "AI"), "too short to tell");
    }

    /// TM-78: a text made of `github.com/` over and over (or of many
    /// different accounts) is read in time that grows with its length, not
    /// its square. Before the bound, a 256 KB page took about 3 × 10⁹ steps
    /// and a 1 MiB README about 4.5 × 10¹⁰; and every distinct account was
    /// compared with every other.
    #[test]
    fn hostile_text_is_scanned_in_linear_time() {
        let quick = |what: &str, started: std::time::Instant| {
            let t = started.elapsed();
            assert!(t < std::time::Duration::from_secs(2), "{what}: {t:?}");
        };
        // A 256 KB page (a website's cap): the repeated host, a run with no
        // stop character, and thousands of different accounts.
        let t = std::time::Instant::now();
        // (Plain `github.com/` repeated is skipped early, a `/` coming
        // before each host; any other character between them isn't.)
        let page = "=github.com/".repeat(21_000);
        assert!(page.len() <= 256 * 1024);
        assert!(github_links(&page).is_empty());
        quick("a page of =github.com/", t);
        let t = std::time::Instant::now();
        let run = format!("github.com/{}", "a".repeat(256_000));
        assert!(github_links(&run).is_empty());
        quick("a run without stops", t);
        let t = std::time::Instant::now();
        let many: String = (0..20_000).map(|i| format!(" github.com/u{i}")).collect();
        assert_eq!(github_links(&many).len(), LINKS_MAX);
        quick("many accounts", t);
        let t = std::time::Instant::now();
        let pages = "x.github.io/".repeat(20_000);
        assert_eq!(github_links(&pages).len(), 1);
        quick("Pages sites", t);
        // A 1 MiB README of one `git clone` line, and many short ones.
        let t = std::time::Instant::now();
        let readme = format!("git clone {}", "=github.com/".repeat(87_500));
        assert!(readme.len() > 1_000_000);
        let own = l("me", Some("bot"));
        assert_eq!(clones_other(&readme, &own), None);
        let lines = "git clone https://github.com/x/y github.com/github.com/\n".repeat(20_000);
        assert_eq!(clones_other(&lines, &own), Some(l("x", Some("y"))));
        quick("a README", t);
    }

    #[test]
    fn a_readme_cloning_another_repo_is_seen() {
        let own = l("me", Some("bot"));
        let r = "## Install\n```\ngit clone https://github.com/other/agent.git\n```\nhttps://github.com/me/bot";
        assert_eq!(clones_other(r, &own), Some(l("other", Some("agent"))));
        assert_eq!(
            clones_other("git clone https://github.com/ME/bot", &own),
            None
        );
        assert_eq!(
            clones_other("see https://github.com/other/agent", &own),
            None
        );
    }
}

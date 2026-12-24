//! What the bot says, in plain text (no markup: Telegram shows it as
//! written). Coin names go through the name filter; wallets are shortened;
//! every fact ends with where to see it on the site.

use serde_json::Value;

use crate::community::{names, short_wallet};

/// Telegram's limit is 4,096 characters; the bot keeps well under it.
pub const MAX_MESSAGE: usize = 3800;

pub const NOT_ADVICE: &str = "Facts from Solana, not advice.";

/// /help, for a private chat or a group.
pub fn help(private: bool, site: &str) -> String {
    if !private {
        return format!(
            "I'm the Matrioshka Brain's bot.\n/check <mint> runs the brain's checks on a coin.\nEverything else (asking the brain, watchlists) works in a private chat with me.\n{site}"
        );
    }
    format!(
        "I'm the Matrioshka Brain's bot. What I can do:\n\
/check <mint> - the brain's checks on a coin\n\
/ask <question> - ask the brain (uses your wallet's daily asks)\n\
/watch <mint> - add a coin to your watchlist\n\
/unwatch <mint or number> - take one off\n\
/watches - your watchlist\n\
/link <code> - link your wallet (make the code at {site}/#/telegram)\n\
/unlink - unlink it\n\
/private on - let /ask here read your wallet's own coins and trades (off until you turn it on; /private off turns it off)\n\n\
Asking and watchlists need your wallet linked. Watchlists are for wallets that stake MATRIOSHKA; their alerts come here by message.\n\
{NOT_ADVICE}"
    )
}

pub fn private_only(bot: Option<&str>) -> String {
    match bot {
        Some(u) => format!("That one works in a private chat with me: https://t.me/{u}"),
        None => "That one works in a private chat with me.".into(),
    }
}

pub fn link_first(site: &str) -> String {
    format!(
        "Link your wallet first: sign in at {site}/#/telegram, make a code, and send it here as /link <code>."
    )
}

pub fn linked(wallet: &str) -> String {
    format!(
        "Linked to the wallet {}. Watchlist alerts will come here, and /ask uses this wallet's daily asks. Send /unlink to undo it.",
        short_wallet(wallet)
    )
}

pub fn bad_code(site: &str) -> String {
    format!(
        "That code isn't valid: it may have expired (codes last 10 minutes) or been used. Make a new one at {site}/#/telegram."
    )
}

pub const LINK_LOCKED: &str =
    "Too many wrong codes. Wait an hour, then make a new code on the site and send it here.";

/// To the chat a wallet was linked to before, when another chat links it.
pub fn link_replaced(wallet: &str, by: Option<&str>, site: &str) -> String {
    let who = by
        .map(|u| crate::community::ask::clean(u, 40))
        .filter(|u| !u.is_empty())
        .map(|u| format!(" (@{u})"))
        .unwrap_or_default();
    format!(
        "The wallet {} is now linked to another Telegram chat{who}, so this chat is unlinked. If that wasn't you, sign in at {site}/#/telegram and unlink it, then make a new code.",
        short_wallet(wallet)
    )
}

/// Whether wallet lookups are on in this chat, in words.
pub fn private_state(on: bool) -> String {
    if on {
        "On: /ask here may read your wallet's own coins, trades and holding. Send /private off to turn it off.".into()
    } else {
        "Off: /ask here won't read your wallet's own coins, trades or holding. Send /private on to allow it.".into()
    }
}

pub const UNLINKED: &str =
    "Unlinked. Alerts won't come here any more, and /ask needs a link again.";
pub const NOT_LINKED: &str = "This chat isn't linked to a wallet.";
pub const TOO_FAST: &str = "That's a lot of commands at once. Give it a minute and try again.";
pub const UNKNOWN: &str = "I don't know that one. Send /help to see what I can do.";
pub const NOT_COMMAND: &str = "Send /help to see what I can do.";
pub const ASKING: &str = "Asking the brain…";
pub const ASK_TIMEOUT: &str =
    "The brain is still working on that one. The answer will be in your history on the site.";

/// A coin's name for the bot: `$SYMBOL` through the name filter
/// (`names::ticker`), else the mint shortened.
pub fn coin(symbol: Option<&str>, mint: &str) -> String {
    match symbol.and_then(crate::community::ask::plain_symbol) {
        Some(s) if names::ticker(&s) == s.as_str() => format!("${s}"),
        _ => format!("the coin {}", short_wallet(mint)),
    }
}

/// A coin check's result in a few lines.
pub fn check(v: &Value, site: &str) -> String {
    let mint = v["mint"].as_str().unwrap_or("");
    let mut out = vec![];
    let sym = v["coin"]["symbol"].as_str();
    // `names::shown`: a blocked name, or one with a web address in it
    // (Telegram makes a bare domain a link), isn't written (TM-60).
    let name = v["coin"]["name"]
        .as_str()
        .map(|n| crate::community::ask::clean(&names::shown(n), 40))
        .filter(|n| !n.is_empty() && n != names::HIDDEN);
    let head = match (coin(sym, mint), name) {
        (c, Some(n)) if c.starts_with('$') => format!("{c} ({n})"),
        (c, _) => {
            let mut c = c;
            if let Some(f) = c.get_mut(..1) {
                f.make_ascii_uppercase();
            }
            c
        }
    };
    out.push(head);
    if let Some(l) = narrative_line(&v["tags"], site) {
        out.push(l);
    }
    if let Some(l) = substance_line(&v["substance"]) {
        out.push(l);
    }
    if let Some(w) = v["verdict"]["words"].as_str() {
        out.push(crate::community::ask::clean(w, 200));
    }
    let mut facts = vec![];
    if let Some(sol) = v["pool"]["sol"].as_f64() {
        facts.push(format!(
            "pool: {} SOL",
            crate::community::social::alerts::sol_words(sol)
        ));
    }
    if let Some(t) = v["holders"]["top10_pct"].as_f64() {
        facts.push(format!("top 10 holders: {t}%"));
    }
    if let Some(n) = v["trades"]["count"].as_i64() {
        let more = if v["trades"]["more"] == true { "+" } else { "" };
        facts.push(format!("{n}{more} trades"));
    }
    if !facts.is_empty() {
        out.push(facts.join(" · "));
    }
    if crate::community::is_address(mint) {
        out.push(format!("The whole check: {site}/#/check/{mint}"));
    }
    out.push(NOT_ADVICE.into());
    out.join("\n")
}

/// The coin's substance class in words (the brain's own labels, never text
/// from the item): "Code behind it: Links a repo with code".
fn substance_line(v: &Value) -> Option<String> {
    let k = v["class"].as_str()?;
    crate::community::substance::CLASSES.contains(&k).then(|| {
        format!(
            "Code behind it: {}",
            crate::community::substance::class_label(k)
        )
    })
}

/// Whether `s` at `i` starts a citation marker (`[e3]`, `[e3, e4]`): its
/// length.
fn citation_at(s: &str) -> Option<usize> {
    let rest = s.strip_prefix('[')?;
    let end = rest.find(']')?;
    let inner = &rest[..end];
    let ok = !inner.is_empty()
        && inner.split(',').all(|p| {
            let p = p.trim();
            p.len() >= 2 && p.starts_with('e') && p[1..].chars().all(|c| c.is_ascii_digit())
        });
    ok.then_some(end + 2)
}

/// An answer's text for Telegram: chart blocks and citation markers out,
/// bold marks out, the site's own links written as addresses.
pub fn plain(answer: &str, site: &str) -> String {
    // Chart (and any) fenced blocks.
    let mut text = String::new();
    let mut fenced = false;
    for line in answer.lines() {
        if line.trim_start().starts_with("```") {
            fenced = !fenced;
            continue;
        }
        if !fenced {
            text.push_str(line);
            text.push('\n');
        }
    }
    let mut out = String::with_capacity(text.len());
    let mut i = 0;
    while i < text.len() {
        let rest = &text[i..];
        if let Some(n) = citation_at(rest) {
            // " [e2]." → ".": the space before it goes too.
            if out.ends_with(' ') {
                out.pop();
            }
            i += n;
            continue;
        }
        // [label](#/path) → label (site/#/path)
        if rest.starts_with('[')
            && let Some(close) = rest.find("](")
            && let Some(end) = rest[close + 2..].find(')')
        {
            let label = &rest[1..close];
            let target = &rest[close + 2..close + 2 + end];
            if target.starts_with("#/") && !label.contains('[') {
                out.push_str(label);
                out.push_str(" (");
                out.push_str(site);
                out.push('/');
                out.push_str(target);
                out.push(')');
                i += close + 3 + end;
                continue;
            }
        }
        if rest.starts_with("**") {
            i += 2;
            continue;
        }
        let ch = rest.chars().next().unwrap_or(' ');
        out.push(ch);
        i += ch.len_utf8();
    }
    // At most one blank line in a row.
    let mut tidy = String::new();
    let mut blank = 0;
    for line in out.lines() {
        if line.trim().is_empty() {
            blank += 1;
            if blank > 1 {
                continue;
            }
        } else {
            blank = 0;
        }
        tidy.push_str(line.trim_end());
        tidy.push('\n');
    }
    tidy.trim().to_string()
}

/// An Ask answer (the `answer` event) as the bot sends it.
pub fn answer(v: &Value, site: &str) -> String {
    if let Some(h) = v["held_back"].as_str().filter(|h| !h.is_empty()) {
        return format!(
            "{}\n\nAsk again at {site}/#/ask",
            crate::community::ask::clean(h, 600)
        );
    }
    let body = plain(v["text"].as_str().unwrap_or(""), site);
    let mut out = if body.is_empty() {
        "The brain didn't write an answer to that one.".to_string()
    } else {
        body
    };
    if v["flagged"].as_array().is_some_and(|f| !f.is_empty()) {
        out.push_str("\n\n(Some figures couldn't be checked against what the brain read: see them marked on the site.)");
    }
    let tags = match v["tags"].as_array() {
        Some(t) if !t.is_empty() => v["tags"].clone(),
        _ => Value::Array(crate::community::narratives_ui::attach::answer_tags(
            &v["evidence"],
        )),
    };
    if let Some(l) = narrative_line(&tags, site) {
        out.push_str(&format!("\n\n{l}"));
    }
    let charts = v["charts"].as_array().is_some_and(|c| !c.is_empty());
    out.push_str(&format!(
        "\n\n{} {site}/#/ask\n{NOT_ADVICE}",
        if charts {
            "With its charts and sources:"
        } else {
            "With its sources:"
        }
    ));
    let max = MAX_MESSAGE - 20;
    if out.chars().count() > max {
        let cut: String = out.chars().take(max).collect();
        return format!("{cut}…");
    }
    out
}

/// The narrative tags as one line with the narrative's page: "Narratives:
/// Celebrities & people · Pope Leo (site/#/narratives/pope-leo)".
pub fn narrative_line(tags: &Value, site: &str) -> Option<String> {
    let tags: Vec<Value> = tags
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(crate::community::narratives_ui::attach::tag_of)
        .take(crate::community::narratives_ui::attach::PER_ITEM)
        .collect();
    let line = crate::community::narratives_ui::attach::tags_line(&tags)?;
    // The most specific tag's page: the cultural tag, else the big narrative.
    let page = tags
        .iter()
        .rev()
        .find_map(|t| t["slug"].as_str())
        .map(|s| format!(" ({site}/#/narratives/{s})"))
        .unwrap_or_default();
    Some(format!("{line}{page}"))
}

/// A watchlist alert's DM.
pub fn dm(words: &str, mint: &str, site: &str) -> String {
    let link = if crate::community::is_address(mint) {
        format!("\nThe coin: {site}/#/check/{mint}")
    } else {
        String::new()
    };
    format!("Watchlist alert: {words}{link}\nYour watchlist: {site}/#/watch\n{NOT_ADVICE}")
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    const SITE: &str = "https://pump.example";
    const MINT: &str = "8n3E1vXxfoeRGKXpdhMUQpzXJjV9S6MpVijdWLF7Q1VD";

    #[test]
    fn answers_lose_their_marks_and_keep_their_words() {
        let a = "**12 of 40** graduates are dead [e1]. See [the check](#/check/MINT) [e2, e3].\n\n\n```chart\n{\"type\":\"bar\"}\n```\n- one\n- two";
        assert_eq!(
            plain(a, SITE),
            "12 of 40 graduates are dead. See the check (https://pump.example/#/check/MINT).\n\n- one\n- two"
        );
        // Brackets that aren't citations stay.
        assert_eq!(plain("a [note] b", SITE), "a [note] b");
        // An outside link is never written as one (the answer checks removed
        // those already; here it stays as plain words).
        assert_eq!(
            plain("[x](https://evil.example)", SITE),
            "[x](https://evil.example)"
        );
    }

    #[test]
    fn an_answer_ends_with_where_to_see_it() {
        let v = json!({"text": "Most died [e1].", "flagged": [], "charts": [{"type": "bar"}]});
        let t = answer(&v, SITE);
        assert!(t.starts_with("Most died."));
        assert!(t.contains("With its charts and sources: https://pump.example/#/ask"));
        assert!(t.ends_with(NOT_ADVICE));
        let held = json!({"text": "", "held_back": "It read like advice, so it was held back."});
        assert!(answer(&held, SITE).starts_with("It read like advice"));
        let flagged = json!({"text": "x", "flagged": [{"kind": "number"}]});
        assert!(answer(&flagged, SITE).contains("couldn't be checked"));
        let long = json!({"text": "word ".repeat(2000)});
        assert!(answer(&long, SITE).chars().count() <= MAX_MESSAGE);
    }

    #[test]
    fn a_check_reads_in_a_few_lines() {
        let v = json!({"mint": MINT, "coin": {"symbol": "ROCK", "name": "Rock Coin"},
                       "verdict": {"words": "Passes the brain's checks"},
                       "pool": {"sol": 85.11}, "holders": {"top10_pct": 23.4},
                       "trades": {"count": 512, "more": true}});
        assert_eq!(
            check(&v, SITE),
            format!(
                "$ROCK (Rock Coin)\nPasses the brain's checks\npool: 85.1 SOL · top 10 holders: 23.4% · 512+ trades\nThe whole check: {SITE}/#/check/{MINT}\n{NOT_ADVICE}"
            )
        );
        let v =
            json!({"mint": MINT, "coin": {"symbol": null}, "verdict": {"words": "Ruled out: x"}});
        assert!(check(&v, SITE).starts_with("The coin 8n3E…VD\nRuled out: x"));
    }

    #[test]
    fn checks_and_answers_name_their_narratives() {
        let tags = json!([{"slug": "people", "label": "Celebrities & people", "parent": null, "color": "#ec4899"},
                          {"slug": "pope-leo", "label": "Pope Leo", "parent": "people", "color": "#ec4899"}]);
        let v = json!({"mint": MINT, "coin": {"symbol": "LEO"}, "verdict": {"words": "Passes"}, "tags": tags});
        assert!(
            check(&v, SITE).starts_with(&format!(
                "$LEO\nNarratives: Celebrities & people · Pope Leo ({SITE}/#/narratives/pope-leo)\nPasses"
            )),
            "{}",
            check(&v, SITE)
        );
        // Its substance class, in the brain's own words only.
        let mut sub = v.clone();
        sub["substance"] = json!({"class": "code", "label": "ignored"});
        assert!(
            check(&sub, SITE).contains("\nCode behind it: Links a repo with code\nPasses"),
            "{}",
            check(&sub, SITE)
        );
        sub["substance"] = json!({"class": "<b>made-up</b>"});
        assert!(!check(&sub, SITE).contains("Code behind it"));
        // An answer's own tags, else its evidence's.
        let a = json!({"text": "It's about the pope [e1].", "flagged": [], "charts": [],
                       "evidence": [{"id": "e1", "cited": true, "tags": [tags[0]]}]});
        assert!(answer(&a, SITE).contains(&format!(
            "\n\nNarrative: Celebrities & people ({SITE}/#/narratives/people)\n\n"
        )));
        let mut b = a.clone();
        b["tags"] = tags.clone();
        assert!(answer(&b, SITE).contains("Narratives: Celebrities & people · Pope Leo"));
        // Without tags, nothing changes; a hidden label stays hidden.
        let plain = json!({"text": "x", "flagged": [], "charts": []});
        assert!(!answer(&plain, SITE).contains("Narrative"));
        assert_eq!(
            narrative_line(&json!([{"slug": "x", "label": "", "color": null}]), SITE),
            None
        );
    }

    #[test]
    fn help_and_dms_say_what_they_are() {
        assert!(help(true, SITE).contains("/watch <mint>"));
        assert!(!help(false, SITE).contains("/watch"));
        let d = dm("$FOO's pool lost 99% of its SOL", MINT, SITE);
        assert!(d.starts_with("Watchlist alert: $FOO's pool"));
        assert!(d.contains(&format!("{SITE}/#/check/{MINT}")));
        assert!(d.ends_with(NOT_ADVICE));
        assert_eq!(coin(Some("FOO"), MINT), "$FOO");
        assert_eq!(coin(None, MINT), "the coin 8n3E…VD");
    }

    /// TM-60: a check never writes a coin's name or symbol with a web
    /// address in it (Telegram would make it a link), nor a blocked one.
    #[test]
    fn a_check_never_writes_a_web_address_or_a_blocked_name() {
        for (symbol, name) in [
            ("FREE", "claim freesol.com"),
            ("FREE", "www.airdrop now"),
            ("FREE", "https://drop.example"),
            ("FREE", "Hitler Cat"),
            ("HITLER", "Rock"),
            ("freesol.com", "Rock"),
        ] {
            let v = json!({"mint": MINT, "coin": {"symbol": symbol, "name": name},
                           "verdict": {"words": "Passes"}});
            let t = check(&v, SITE);
            for bad in ["freesol", "www.", "drop.example", "Hitler", "HITLER"] {
                assert!(!t.contains(bad), "{t}");
            }
            assert!(!t.contains(names::HIDDEN), "{t}");
        }
        let v = json!({"mint": MINT, "coin": {"symbol": "FREE", "name": "claim freesol.com"}});
        assert!(
            check(&v, SITE).starts_with("$FREE\n"),
            "{}",
            check(&v, SITE)
        );
        let v = json!({"mint": MINT, "coin": {"symbol": "HITLER", "name": "Rock Coin"}});
        assert!(
            check(&v, SITE).starts_with("The coin 8n3E…VD\n"),
            "{}",
            check(&v, SITE)
        );
        assert_eq!(coin(Some("HITLER"), MINT), "the coin 8n3E…VD");
    }
}

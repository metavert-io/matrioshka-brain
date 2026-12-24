//! Share cards: a holder's finished answer, when
//! they choose to share it, frozen into a public snapshot (`mb-share/1`)
//! under an id of 16 random bytes (22 url-safe characters).
//!
//! What goes in, all of it built here in code from the stored turn:
//! - the question, checked like answers: the same removals as the answer
//!   (HTML, images, outside links and web addresses), one normalisation,
//!   cut to [`QUESTION_MAX`]; a question that repeats a stretch of the
//!   model's rules is refused ([`Refusal::Leak`]);
//! - the checked answer (again through the same removals), its charts, the
//!   evidence's labels and links, its flagged numbers and its sources;
//! - its headline: the first line and that line's headline number.
//!
//! Never the wallet: the asker's address, in full or shortened either way
//! (`Ab12…yz`, `Ab12…wxyz`), is replaced everywhere in the snapshot, and
//! nothing else about the asker is kept. An answer that read the wallet's own
//! coins (`my_bags`) keeps its coins but no amounts: every figure that isn't
//! a percentage or a small count is masked, in the question as in the
//! answer, and only percentage charts stay. The evidence's chain links are
//! checked again and any pointing at the wallet are left out.
//!
//! Size-bounded: at most [`MAX_SNAPSHOT`] bytes (charts are dropped first;
//! still larger, it isn't shared).

use chrono::{DateTime, Utc};
use serde_json::{Value, json};

use crate::community::ask::{self, answer};
use mb_store::community_share::{ShareRow, TurnToShare};

pub const FORMAT: &str = "mb-share/1";
/// Shares a wallet may make a UTC day (deleting one doesn't give it back).
pub const PER_DAY: i64 = 20;
/// The longest question a share shows.
pub const QUESTION_MAX: usize = 280;
/// The largest snapshot kept (bytes of JSON).
pub const MAX_SNAPSHOT: usize = 48 * 1024;
/// The lookups whose answers are about the asker's own wallet.
pub const WALLET_LOOKUPS: &[&str] = &["my_bags", "my_trades"];
/// Evidence kinds those lookups' results carry.
pub const WALLET_KINDS: &[&str] = &["bags", "my_bags", "holdings", "wallet"];
/// What the asker's wallet becomes in a shared answer.
pub const NO_WALLET: &str = "a wallet";
/// What a masked amount reads as.
pub const MASK: &str = "•••";

/// A new share id: 16 random bytes, base64url without padding.
pub fn new_id() -> String {
    use base64::Engine as _;
    let b: [u8; 16] = rand::random();
    base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(b)
}

/// Whether `s` is shaped like a share id.
pub fn valid_id(s: &str) -> bool {
    s.len() == 22
        && s.bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
}

/// Why an answer can't be shared.
#[derive(Clone, Debug, PartialEq)]
pub enum Refusal {
    /// Not a finished answer (still running, failed, or held back).
    NotFinished,
    /// The question repeats the model's rules.
    Leak,
    /// Too big even without its charts.
    TooBig,
}

impl Refusal {
    pub fn words(&self) -> &'static str {
        match self {
            Refusal::NotFinished => "Only a finished answer can be shared.",
            Refusal::Leak => "This question can't be shared.",
            Refusal::TooBig => "This answer is too long to share.",
        }
    }
}

/// The asker's wallet in every form it may be written: in full, and
/// shortened 4…2 and 4…4 (with an ellipsis or three dots).
fn wallet_forms(wallet: &str) -> Vec<String> {
    let mut v = vec![wallet.to_string()];
    let n = wallet.chars().count();
    if n > 8 {
        let head: String = wallet.chars().take(4).collect();
        for tail_n in [4usize, 2] {
            let tail: String = wallet.chars().skip(n - tail_n).collect();
            v.push(format!("{head}…{tail}"));
            v.push(format!("{head}...{tail}"));
        }
    }
    v
}

/// `s` with the wallet replaced by [`NO_WALLET`].
pub fn without_wallet(s: &str, wallet: &str) -> String {
    let mut out = s.to_string();
    if wallet.is_empty() {
        return out;
    }
    for f in wallet_forms(wallet) {
        out = out.replace(&f, NO_WALLET);
    }
    out
}

/// Every string in `v` without the wallet (keys stay).
fn scrub(v: &mut Value, wallet: &str) {
    match v {
        Value::String(s) => {
            if s.contains(&wallet.chars().take(4).collect::<String>()) {
                *s = without_wallet(s, wallet);
            }
        }
        Value::Array(a) => a.iter_mut().for_each(|x| scrub(x, wallet)),
        Value::Object(o) => o.values_mut().for_each(|x| scrub(x, wallet)),
        _ => {}
    }
}

/// Amounts masked: every figure that isn't a percentage or a small count
/// (0–12, no multiplier) becomes [`MASK`] (for answers about a wallet's own
/// coins).
pub fn mask_amounts(s: &str) -> String {
    let b: Vec<char> = s.chars().collect();
    let mut out = String::with_capacity(s.len());
    let mut i = 0;
    while i < b.len() {
        let c = b[i];
        let prev = if i > 0 { Some(b[i - 1]) } else { None };
        if !c.is_ascii_digit() || prev.is_some_and(|p| p.is_alphanumeric() || p == '_') {
            out.push(c);
            i += 1;
            continue;
        }
        let start = i;
        while i < b.len()
            && (b[i].is_ascii_digit()
                || ((b[i] == ',' || b[i] == '.')
                    && b.get(i + 1).is_some_and(|d| d.is_ascii_digit())))
        {
            i += 1;
        }
        // Part of a word or an address (`3cEeny`, `2X6Eq`): left alone.
        if b.get(i)
            .is_some_and(|d| d.is_alphabetic() && !"kKMB".contains(*d))
        {
            while i < b.len() && b[i].is_alphanumeric() {
                i += 1;
            }
            out.extend(&b[start..i]);
            continue;
        }
        let digits: String = b[start..i].iter().collect();
        let mut j = i;
        let mult = b.get(j).is_some_and(|d| "kKMB".contains(*d))
            && b.get(j + 1).is_none_or(|d| !d.is_alphanumeric());
        if mult {
            j += 1;
        }
        let pct = b.get(j) == Some(&'%');
        let small =
            !mult && !digits.contains([',', '.']) && digits.parse::<u32>().is_ok_and(|n| n <= 12);
        if pct || small {
            out.push_str(&digits);
            if mult {
                out.push(b[i]);
            }
        } else {
            out.push_str(MASK);
        }
        i = j;
    }
    out
}

/// A line without the panel's markup: list marks, bold, citations, links
/// (their text kept).
fn plain_line(s: &str) -> String {
    let mut t = s.trim().to_string();
    for lead in ["- ", "• ", "* "] {
        if let Some(r) = t.strip_prefix(lead) {
            t = r.to_string();
        }
    }
    t = t.trim_start_matches('#').trim().replace("**", "");
    // [text](#/x) → text
    let mut out = String::new();
    let mut rest = t.as_str();
    while let Some(o) = rest.find('[') {
        out.push_str(&rest[..o]);
        let after = &rest[o..];
        match after.find(']') {
            Some(c) => {
                let inner = &after[1..c];
                let tail = &after[c + 1..];
                let cite = !inner.is_empty()
                    && inner.split(',').all(|p| {
                        let p = p.trim();
                        p.len() >= 2
                            && p.starts_with('e')
                            && p[1..].chars().all(|d| d.is_ascii_digit())
                    });
                if cite {
                    if out.ends_with(' ') {
                        out.pop();
                    }
                    rest = tail;
                } else if tail.starts_with('(') && tail.contains(')') {
                    out.push_str(inner);
                    rest = &tail[tail.find(')').unwrap_or(0) + 1..];
                } else {
                    out.push('[');
                    rest = &after[1..];
                }
            }
            None => {
                out.push_str(after);
                rest = "";
            }
        }
    }
    out.push_str(rest);
    out.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// The words a headline number may carry after it.
const UNIT_WORDS: &[&str] = &[
    "SOL",
    "coins",
    "graduates",
    "wallets",
    "minutes",
    "hours",
    "trades",
    "pools",
];

/// An answer's headline: its first line (plain, at most 220 characters, the
/// first sentence when it is long) and that line's headline number, as
/// written: its first percentage, else its first figure past a small count,
/// with a unit word that follows it ("5,066 SOL").
pub fn headline(text: &str) -> (Option<String>, String) {
    let first = text
        .split('\n')
        .map(plain_line)
        .find(|l| !l.is_empty() && l.chars().any(|c| c.is_alphanumeric()))
        .unwrap_or_default();
    let mut line = first.clone();
    if line.chars().count() > 220
        && let Some(p) = line.find(". ")
        && p >= 40
    {
        line.truncate(p + 1);
    }
    let line = ask::clean(&line, 220);
    let nums = answer::numbers_in(&line);
    // A number right after a threshold word ("under 10%", "at least 50
    // SOL") is a definition, not a finding: never the card's big number.
    let finding = |n: &&answer::Num| !after_threshold(&line, &n.text);
    let pick = nums.iter().filter(finding).find(|n| n.pct).or_else(|| {
        nums.iter()
            .filter(finding)
            .find(|n| n.value > 12.0 || n.text.contains('.'))
    });
    let number = pick.map(|n| {
        let after = line
            .find(&n.text)
            .map(|p| &line[p + n.text.len()..])
            .unwrap_or("");
        let word: String = after
            .trim_start()
            .chars()
            .take_while(|c| c.is_alphanumeric())
            .collect();
        if !n.pct && after.starts_with(' ') && UNIT_WORDS.contains(&word.as_str()) {
            format!("{} {word}", n.text)
        } else {
            n.text.clone()
        }
    });
    (number, line)
}

/// Whether `num` first appears in `line` right after a threshold word.
fn after_threshold(line: &str, num: &str) -> bool {
    const WORDS: [&str; 10] = [
        "under",
        "below",
        "over",
        "above",
        "least",
        "most",
        "than",
        "within",
        "threshold",
        "means",
    ];
    let Some(p) = line.find(num) else {
        return false;
    };
    let before: Vec<String> = line[..p]
        .split(|c: char| !c.is_alphanumeric())
        .filter(|w| !w.is_empty())
        .map(str::to_lowercase)
        .collect();
    before
        .iter()
        .rev()
        .take(3)
        .any(|w| WORDS.contains(&w.as_str()))
}

/// An evidence item's chain links for a snapshot: checked again as the
/// answer's were (`viral::links_of`: real addresses and signatures, a flag's
/// proof record), without any that point at the asker's wallet (a link left
/// with nothing but its label goes).
fn links_without(links: &Value, wallet: &str) -> Value {
    let checked = crate::community::ask::viral::links_of(Some(&json!({ "links": links })));
    Value::Array(
        checked
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(|l| {
                let mut l = l.clone();
                let o = l.as_object_mut()?;
                if !wallet.is_empty() && o.get("wallet").and_then(Value::as_str) == Some(wallet) {
                    o.remove("wallet");
                }
                (o.len() > 1).then_some(l)
            })
            .collect(),
    )
}

/// Whether a turn's answer read the asker's own wallet.
pub fn reads_wallet(t: &TurnToShare, used_wallet_lookup: bool) -> bool {
    used_wallet_lookup
        || t.evidence.as_array().into_iter().flatten().any(|e| {
            e["kind"]
                .as_str()
                .is_some_and(|k| WALLET_KINDS.contains(&k))
        })
}

/// The snapshot of a finished answer, made for sharing by `wallet` (its
/// asker). `bags`: the answer read the wallet's own coins.
pub fn snapshot(t: &TurnToShare, wallet: &str, bags: bool) -> Result<Value, Refusal> {
    let text = t.answer.as_deref().unwrap_or("").trim();
    if t.state != "done" || text.is_empty() || t.held_back.is_some() {
        return Err(Refusal::NotFinished);
    }
    // The question, checked like an answer.
    let q = ask::clean_lines(&answer::preview_text(&t.question), QUESTION_MAX);
    if answer::leaks(&q, crate::community::ask::engine::RULES) {
        return Err(Refusal::Leak);
    }
    // About the wallet's own coins: amounts the holder typed go too.
    let q = if bags { mask_amounts(&q) } else { q };
    let mut a = ask::clean_lines(&answer::preview_text(text), answer::MAX_ANSWER);
    if bags {
        a = mask_amounts(&a);
    }
    let (mut number, line) = headline(&a);
    if bags {
        number = number.filter(|n| n.contains('%'));
    }
    let mut charts = crate::community::ask::http::charts_of(t.chart.as_ref());
    if bags && let Value::Array(cs) = &mut charts {
        cs.retain(|c| c["unit"] == "pct");
    }
    let evidence: Vec<Value> = t
        .evidence
        .as_array()
        .into_iter()
        .flatten()
        .filter(|e| {
            !(bags
                && e["kind"]
                    .as_str()
                    .is_some_and(|k| WALLET_KINDS.contains(&k)))
                && e["ref"].as_str() != Some(wallet)
        })
        .map(|e| {
            let mut o = json!({"id": e["id"], "kind": e["kind"], "ref": e["ref"],
                   "label": ask::clean(e["label"].as_str().unwrap_or(""), 60),
                   "cited": e["cited"], "sources": e["sources"]});
            let links = links_without(&e["links"], wallet);
            if links.as_array().is_some_and(|l| !l.is_empty()) {
                o["links"] = links;
            }
            let tags: Vec<Value> = e["tags"]
                .as_array()
                .into_iter()
                .flatten()
                .filter_map(crate::community::narratives_ui::attach::tag_of)
                .collect();
            if !tags.is_empty() {
                o["tags"] = json!(tags);
            }
            o
        })
        .collect();
    let tags =
        crate::community::narratives_ui::attach::answer_tags(&Value::Array(evidence.clone()));
    let sources = crate::community::ask::engine::sources_in(&Value::Array(evidence.clone()));
    let flagged = if bags {
        // The flagged numbers are figures as written: masked with them.
        json!([])
    } else {
        t.flagged.clone()
    };
    let about = t
        .about
        .as_deref()
        .filter(|a| *a != wallet && crate::community::is_address(a));
    let mut v = json!({
        "format": FORMAT,
        "asked_at": t.at.timestamp_millis(),
        "question": q,
        "about": about,
        "answer": a,
        "headline": {"number": number, "line": line},
        "charts": charts,
        "evidence": evidence,
        "flagged": flagged,
        "sources": sources,
        "tags": tags,
        "bags": bags,
    });
    scrub(&mut v, wallet);
    // Size-bounded: charts go first.
    while serde_json::to_vec(&v).map_or(usize::MAX, |b| b.len()) > MAX_SNAPSHOT {
        match v["charts"].as_array_mut() {
            Some(cs) if !cs.is_empty() => {
                cs.pop();
            }
            _ => return Err(Refusal::TooBig),
        }
    }
    Ok(v)
}

/// A share's public form: its snapshot with its id, when it was made, and
/// its addresses. Never the wallet.
pub fn public_json(r: &ShareRow) -> Value {
    let mut v = r.snapshot.clone();
    if let Some(o) = v.as_object_mut() {
        o.insert("id".into(), json!(r.id));
        o.insert("created_at".into(), json!(r.created_at.timestamp_millis()));
        o.insert("url".into(), json!(format!("/s/{}", r.id)));
        o.insert("image".into(), json!(format!("/s/{}.png", r.id)));
    }
    v
}

/// A share in a list (the sharer's, or the owner's with the wallet
/// shortened).
pub fn summary_json(r: &ShareRow, owner: bool) -> Value {
    let mut v = json!({
        "id": r.id,
        "created_at": r.created_at.timestamp_millis(),
        "question": r.snapshot["question"],
        "url": format!("/s/{}", r.id),
        "image": format!("/s/{}.png", r.id),
        "bags": r.snapshot["bags"],
    });
    if owner {
        v["wallet"] = json!(crate::community::short_wallet(&r.wallet));
    }
    v
}

/// What a share's card shows.
pub fn card_of(r: &ShareRow, site: &str) -> super::cards::ShareCard {
    let s = &r.snapshot;
    super::cards::ShareCard {
        question: s["question"].as_str().unwrap_or("").to_string(),
        number: s["headline"]["number"].as_str().map(String::from),
        line: s["headline"]["line"].as_str().unwrap_or("").to_string(),
        chart: s["charts"].as_array().and_then(|c| c.first()).cloned(),
        date: date_words(r.created_at),
        site: site.to_string(),
        sources: s["sources"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(|v| v.as_str().map(String::from))
            .collect(),
        kicker: match s["kind"].as_str() {
            Some("lab") => Some(crate::community::lab::share::KICKER.to_string()),
            Some("narrative") => Some(crate::community::narratives_viz::card::KICKER.to_string()),
            _ => None,
        },
        tags: s["tags"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(crate::community::narratives_ui::attach::tag_of)
            .filter_map(|t| {
                Some((
                    t["label"].as_str()?.to_string(),
                    t["color"].as_str().unwrap_or("").to_string(),
                ))
            })
            .collect(),
    }
}

/// "19 Dec 2026" (UTC).
pub fn date_words(t: DateTime<Utc>) -> String {
    t.format("%-d %b %Y").to_string()
}

/// The page's title and description for a share.
pub fn og_words(r: &ShareRow) -> (String, String) {
    let s = &r.snapshot;
    let q = ask::clean(s["question"].as_str().unwrap_or(""), 110);
    let line = ask::clean(s["headline"]["line"].as_str().unwrap_or(""), 200);
    // A narrative card's title is its own.
    if s["kind"] == "narrative" {
        return (crate::community::narratives_viz::card::og_title(s), line);
    }
    // A lab run's title carries its sample (TM-72).
    let what = if s["kind"] == "lab" {
        let lab = json!({"summary": s["lab"]["summary"], "window": s["lab"]["window"]});
        format!(
            "{} · {}",
            crate::community::lab::share::TITLE,
            crate::community::lab::share::sample_count(&lab)
        )
    } else {
        "Ask the Brain".to_string()
    };
    let title = if q.is_empty() {
        what.to_string()
    } else {
        format!("“{q}” · {what}")
    };
    (title, line)
}

#[cfg(test)]
mod tests {
    use super::*;

    const W: &str = "G4cTukYjX485ryFmabFRAJDXyoDiMQ2HvG4QDjchs1Rh";

    fn turn(answer: &str) -> TurnToShare {
        TurnToShare {
            id: 7,
            at: DateTime::from_timestamp(1_797_600_000, 0).unwrap(),
            question: "How many of today's graduates are dead?".into(),
            about: None,
            answer: Some(answer.into()),
            state: "done".into(),
            evidence: json!([{"id": "e1", "kind": "query", "ref": null, "label": "Graduates today", "cited": true, "sources": ["solana"]}]),
            flagged: json!([]),
            chart: None,
            held_back: None,
        }
    }

    #[test]
    fn ids_are_long_random_and_url_safe() {
        let a = new_id();
        assert!(valid_id(&a), "{a}");
        assert_ne!(a, new_id());
        assert!(!valid_id("short") && !valid_id(&format!("{}/", &a[..21])));
    }

    #[test]
    fn a_snapshot_never_holds_the_wallet() {
        let mut t = turn(&format!(
            "Your wallet {W} (G4cT…Rh, G4cT…s1Rh) asked. Of **212** coins, 62% are dead [e1]."
        ));
        t.question = format!("What does {W} hold? see https://evil.example/claim <b>x</b>");
        t.about = Some(W.into());
        t.evidence = json!([{"id": "e1", "kind": "coin", "ref": W, "label": format!("Wallet {W}"), "cited": true}]);
        let v = snapshot(&t, W, false).unwrap();
        let all = v.to_string();
        assert!(
            !all.contains(W) && !all.contains("G4cT…") && !all.contains("G4cT..."),
            "{all}"
        );
        assert!(v["question"].as_str().unwrap().contains(NO_WALLET));
        assert!(
            !all.contains("evil.example") && !all.contains("<b>"),
            "{all}"
        );
        assert_eq!(v["about"], Value::Null);
        assert_eq!(v["evidence"].as_array().unwrap().len(), 0);
        assert_eq!(v["format"], FORMAT);
    }

    #[test]
    fn only_finished_answers_are_shared_and_leaks_are_refused() {
        let mut t = turn("Fine.");
        t.state = "running".into();
        assert_eq!(snapshot(&t, W, false), Err(Refusal::NotFinished));
        let mut t = turn("Fine.");
        t.held_back = Some("advice".into());
        assert_eq!(snapshot(&t, W, false), Err(Refusal::NotFinished));
        assert_eq!(snapshot(&turn("  "), W, false), Err(Refusal::NotFinished));
        let mut t = turn("Fine.");
        t.question = crate::community::ask::engine::RULES
            .chars()
            .take(400)
            .collect();
        assert_eq!(snapshot(&t, W, false), Err(Refusal::Leak));
        // Long questions are cut.
        let mut t = turn("Fine.");
        t.question = "why ".repeat(200);
        let v = snapshot(&t, W, false).unwrap();
        assert!(v["question"].as_str().unwrap().chars().count() <= QUESTION_MAX + 1);
    }

    #[test]
    fn a_threshold_is_never_the_cards_big_number() {
        // The 12-19 hook answer: the first line names the definition.
        let (n, _) = headline(
            "Over the last 24 hours, 779 coins graduated; dead means the pool kept under 10% of its starting SOL, and 255 of 740 (34.5%) were dead at 1 hour.",
        );
        assert_eq!(n.as_deref(), Some("34.5%"));
        let (n, _) = headline("Coins with at least 50 SOL: 12 of them, all alive.");
        assert_ne!(n.as_deref(), Some("50 SOL"));
    }

    #[test]
    fn headlines_take_the_first_line_and_its_number() {
        assert_eq!(
            headline("Of **212** coins that graduated today, 131 (62%) are dead [e1].\n\n- more"),
            (
                Some("62%".into()),
                "Of 212 coins that graduated today, 131 (62%) are dead.".into()
            )
        );
        assert_eq!(
            headline("- $USQR's pool fell from 5,066 SOL to 0.4 in 6 minutes [e2, e3]."),
            (
                Some("5,066 SOL".into()),
                "$USQR's pool fell from 5,066 SOL to 0.4 in 6 minutes.".into()
            )
        );
        assert_eq!(
            headline("See [the check](#/check/abc) for 3 coins."),
            (None, "See the check for 3 coins.".into())
        );
        assert_eq!(headline(""), (None, String::new()));
    }

    #[test]
    fn a_bags_answer_keeps_its_coins_but_no_amounts() {
        assert_eq!(
            mask_amounts(
                "You hold 1,234,567 $FOO worth 3.2 SOL ($412.50), 2.5M $BAR; 4 of 7 emptied (57%). 3cEeny and 15m."
            ),
            "You hold ••• $FOO worth ••• SOL ($•••), ••• $BAR; 4 of 7 emptied (57%). 3cEeny and 15m."
        );
        let mut t = turn(
            "You hold 7 coins that graduated; 4 emptied within an hour. $FOO: 1,200,000 tokens, kept 3%.",
        );
        t.chart = Some(json!([
            {"type": "bar", "title": "Kept", "unit": "pct", "xKey": "c", "series": [{"key": "k", "label": "Kept"}], "data": [{"c": "FOO", "k": 3}, {"c": "BAR", "k": 40}]},
            {"type": "bar", "title": "Amounts", "unit": "count", "xKey": "c", "series": [{"key": "n", "label": "Tokens"}], "data": [{"c": "FOO", "n": 1200000}, {"c": "BAR", "n": 5}]}
        ]));
        t.evidence = json!([{"id": "e1", "kind": "bags", "ref": W, "label": "Your coins"}, {"id": "e2", "kind": "coin", "ref": "Pool111", "label": "$FOO"}]);
        t.flagged = json!([{"kind": "number", "detail": "1,200,000"}]);
        let v = snapshot(&t, W, true).unwrap();
        let s = v.to_string();
        assert!(!s.contains("1,200,000") && !s.contains("1200000"), "{s}");
        assert!(v["answer"].as_str().unwrap().contains("You hold 7 coins"));
        assert_eq!(v["charts"].as_array().unwrap().len(), 1);
        assert_eq!(v["evidence"].as_array().unwrap().len(), 1);
        assert_eq!(v["flagged"], json!([]));
        assert_eq!(v["bags"], true);
        // Its headline number is a percentage or nothing.
        assert!(
            v["headline"]["number"].is_null()
                || v["headline"]["number"].as_str().unwrap().ends_with('%')
        );
        assert!(reads_wallet(&t, false));
        assert!(!reads_wallet(&turn("x"), false));
        assert!(reads_wallet(&turn("x"), true));
    }

    /// Amounts the holder typed in the question are masked too: in the
    /// snapshot, the card and the page's title (review F3).
    #[test]
    fn a_bags_question_shows_no_amounts_either() {
        let mut t = turn("You hold 7 coins that graduated; 4 emptied within an hour.");
        t.question = "Roast my bags: I hold 1,200,000 $FOO, 2.5M $BAR and 3.5 SOL".into();
        let v = snapshot(&t, W, true).unwrap();
        let q = v["question"].as_str().unwrap().to_string();
        assert_eq!(q, "Roast my bags: I hold ••• $FOO, ••• $BAR and ••• SOL");
        let r = ShareRow {
            id: new_id(),
            wallet: W.into(),
            turn: Some(7),
            created_at: t.at,
            snapshot: v,
            bytes: 0,
        };
        assert_eq!(card_of(&r, "x").question, q);
        let (title, _) = og_words(&r);
        assert!(
            !title.contains("1,200,000") && !title.contains("3.5"),
            "{title}"
        );
        // Not about the wallet's coins: the question is kept as asked.
        let v = snapshot(&t, W, false).unwrap();
        assert!(v["question"].as_str().unwrap().contains("1,200,000"));
    }

    /// The evidence's chain links reach the shared page (the coin's card, its
    /// pool and token, its graduation, the flag's proof and seal), checked
    /// again, without any link to the sharer's wallet (review F4).
    #[test]
    fn a_snapshot_keeps_the_checked_chain_links_but_not_the_wallet_s() {
        let a = |n: u8| bs58::encode([n; 32]).into_string();
        let (pool, pool2, mint, other) = (a(1), a(2), a(3), a(4));
        let sig = bs58::encode([7u8; 64]).into_string();
        let seal = bs58::encode([9u8; 64]).into_string();
        let mut t = turn("Of 7 coins, 2 were dead at the hour [e1]. The brain flagged $FOO [e2].");
        t.evidence = json!([
            {"id": "e1", "kind": "graduates", "ref": null, "label": "Graduates", "cited": true, "sources": ["solana"],
             "links": [
                {"label": "$USQR", "pool": pool, "mint": mint, "tx": sig},
                {"label": "Creator G4cT…s1Rh", "wallet": W},
                {"label": "A buyer", "wallet": other},
                {"label": "bad", "pool": "javascript:alert(1)"},
             ]},
            {"id": "e2", "kind": "receipts", "ref": null, "label": "Calls", "cited": true, "sources": ["solana"],
             "links": [{"label": "$FOO", "pool": pool2, "proof": "community:screen.12", "seal": seal},
                       {"label": "$BAR", "pool": pool2, "proof": "https://evil.example", "seal": "nope"}]},
        ]);
        let v = snapshot(&t, W, false).unwrap();
        assert_eq!(
            v["evidence"][0]["links"],
            json!([
                {"label": "$USQR", "pool": pool, "mint": mint, "tx": sig},
                {"label": "A buyer", "wallet": other},
            ])
        );
        assert_eq!(
            v["evidence"][1]["links"],
            json!([
                {"label": "$FOO", "pool": pool2, "proof": "community:screen.12", "seal": seal},
                {"label": "$BAR", "pool": pool2},
            ])
        );
        assert!(!v.to_string().contains(W));
        // Evidence without links carries none.
        let v = snapshot(&turn("Fine [e1]."), W, false).unwrap();
        assert!(v["evidence"][0].get("links").is_none());
    }

    #[test]
    fn snapshots_are_size_bounded() {
        let big_chart = json!({"type": "line", "title": "x", "xKey": "t", "series": [{"key": "v", "label": "v"}],
            "data": (0..120).map(|i| json!({"t": i, "v": i as f64 * 1.123_456_789, "pad": "x".repeat(300)})).collect::<Vec<_>>()});
        let mut t = turn("Short answer.");
        t.chart = Some(json!([big_chart.clone(), big_chart]));
        let v = snapshot(&t, W, false).unwrap();
        assert!(serde_json::to_vec(&v).unwrap().len() <= MAX_SNAPSHOT);
        assert!(v["charts"].as_array().unwrap().len() < 2);
    }
}

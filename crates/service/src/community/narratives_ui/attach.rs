//! Tags on every surface (item 23): an item that names a coin, by its mint
//! or its pool, gets `tags`, the tag JSON shape (`{"slug","label","parent",
//! "color"}`), its big narrative first, then its cultural tag when it has
//! one. One read for a whole answer (`tags_by_address`); an item without
//! tags is left as it was (no empty list), so the shapes other code and
//! tests rely on hold. Labels pass the name filter again on the way out.
//! A failed read leaves everything untagged (logged): tags never break a
//! surface.

use std::collections::HashMap;

use mb_store::community_narratives_ui::{self as store, TagRef};
use serde_json::{Value, json};

use crate::Service;
use crate::community::names;

/// At most this many tags an item carries.
pub const PER_ITEM: usize = 2;
/// At most this many an answer (or a share card) carries.
pub const PER_ANSWER: usize = 4;

/// A tag as surfaces carry it (the label through the name filter).
pub fn tag_json(t: &TagRef) -> Value {
    json!({"slug": t.slug, "label": names::shown(&t.label), "parent": t.parent, "color": t.color})
}

/// The tags of each address (pool or mint), as JSON; empty on failure.
pub async fn by_address(svc: &Service, addrs: &[String]) -> HashMap<String, Vec<Value>> {
    let mut addrs: Vec<String> = addrs
        .iter()
        .filter(|a| !a.is_empty() && a.len() <= 64)
        .cloned()
        .collect();
    addrs.sort();
    addrs.dedup();
    if addrs.is_empty() {
        return HashMap::new();
    }
    match store::tags_by_address(&svc.store.pg, &addrs).await {
        Ok(m) => m
            .into_iter()
            .map(|(k, v)| (k, v.iter().take(PER_ITEM).map(tag_json).collect()))
            .collect(),
        Err(e) => {
            tracing::warn!(error = %format!("{e:#}"), "narratives: reading tags failed");
            HashMap::new()
        }
    }
}

/// Both addresses an item names (a coin may be tagged by its mint while the
/// item carries its pool, or the other way).
fn addrs_of(v: &Value) -> Vec<String> {
    ["mint", "pool"]
        .iter()
        .filter_map(|k| v.get(*k).and_then(Value::as_str))
        .filter(|s| !s.is_empty() && s.len() <= 64)
        .map(String::from)
        .collect()
}

/// The items at `path` (a JSON pointer without its leading slash; `""` the
/// root): an array's objects, or the object itself.
fn each_mut(root: &mut Value, path: &str, f: &mut impl FnMut(&mut Value)) {
    let at = if path.is_empty() {
        Some(root)
    } else {
        root.pointer_mut(&format!("/{path}"))
    };
    match at {
        Some(Value::Array(a)) => a.iter_mut().filter(|x| x.is_object()).for_each(f),
        Some(o @ Value::Object(_)) => f(o),
        _ => {}
    }
}

/// Adds `tags` to every item at each of `paths` that names a tagged coin.
pub async fn at_paths(svc: &Service, root: &mut Value, paths: &[&str]) {
    let mut addrs = vec![];
    for p in paths {
        each_mut(root, p, &mut |x| addrs.extend(addrs_of(x)));
    }
    if addrs.is_empty() {
        return;
    }
    let map = by_address(svc, &addrs).await;
    if map.is_empty() {
        return;
    }
    for p in paths {
        each_mut(root, p, &mut |x| {
            if let Some(t) = addrs_of(x).iter().find_map(|a| map.get(a)) {
                x["tags"] = json!(t);
            }
        });
    }
}

/// The Brain Cam's feed (`mb-mind/1`): its events (the captions, the
/// ticker, takes, verdicts, moves), research, the race, System 1's coins and
/// its last call, the graduates waiting for their first look. Not the
/// shells' hundreds of coins (the scene draws dots, not words).
pub async fn mind(svc: &Service, v: &mut Value) {
    at_paths(
        svc,
        v,
        &[
            "events",
            "research",
            "race",
            "system1/watching",
            "system1/last",
            "chain/waiting",
        ],
    )
    .await;
}

/// A coin's card (`mb-mind-coin/1`): the coin itself.
pub async fn card(svc: &Service, v: &mut Value) {
    at_paths(svc, v, &[""]).await;
}

/// Today's lists (`mb-mind-today/1`).
pub async fn today(svc: &Service, v: &mut Value) {
    at_paths(svc, v, &["graduated", "found", "checks"]).await;
}

/// A coin check (the site's, `/api/v1/checks`, the Telegram bot's, Ask's
/// `check_coin`): the coin itself, by its mint.
pub async fn check(svc: &Service, v: &mut Value) {
    at_paths(svc, v, &[""]).await;
}

/// Live alerts (`/api/community/alerts`).
pub async fn alerts(svc: &Service, v: &mut Value) {
    at_paths(svc, v, &["alerts"]).await;
}

/// `/api/v1/graduations`.
pub async fn graduations(svc: &Service, v: &mut Value) {
    at_paths(svc, v, &["graduations"]).await;
}

/// What staked holders ask about today (`mb-asked/1`).
pub async fn asked(svc: &Service, v: &mut Value) {
    at_paths(svc, v, &["coins"]).await;
}

/// A tag from stored JSON, checked: the shape and a slug's characters.
pub fn tag_of(v: &Value) -> Option<Value> {
    let slug = v["slug"].as_str()?;
    let ok = !slug.is_empty()
        && slug.len() <= 40
        && slug
            .chars()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-');
    let label = v["label"].as_str().filter(|l| !l.trim().is_empty())?;
    ok.then(|| {
        json!({"slug": slug, "label": names::shown(&crate::community::ask::clean(label, 24)),
               "parent": v["parent"].as_str(), "color": v["color"].as_str()})
    })
}

/// An answer's tags from its evidence: the cited items' first (all of them
/// when none is cited), each tag once, big narratives before cultural tags
/// keeping first-seen order within each, at most [`PER_ANSWER`].
pub fn answer_tags(evidence: &Value) -> Vec<Value> {
    let items: Vec<&Value> = evidence
        .as_array()
        .map(|a| a.iter().collect())
        .unwrap_or_default();
    let cited: Vec<&Value> = items
        .iter()
        .copied()
        .filter(|e| e["cited"] == true)
        .collect();
    let from = if cited.is_empty() { items } else { cited };
    let mut out: Vec<Value> = vec![];
    for e in from {
        for t in e["tags"].as_array().into_iter().flatten() {
            if let Some(t) = tag_of(t)
                && !out.iter().any(|o| o["slug"] == t["slug"])
            {
                out.push(t);
            }
        }
    }
    out.sort_by_key(|t| !t["parent"].is_null());
    out.truncate(PER_ANSWER);
    out
}

/// One line naming tags, for posts and the bot: "Narrative: AI & agents ·
/// Pope Leo" (`None` without tags).
pub fn tags_line(tags: &[Value]) -> Option<String> {
    let labels: Vec<String> = tags
        .iter()
        .filter_map(|t| t["label"].as_str())
        .map(|l| crate::community::ask::clean(l, 24))
        .filter(|l| !l.is_empty() && !names::blocked(l))
        .collect();
    match labels.len() {
        0 => None,
        1 => Some(format!("Narrative: {}", labels[0])),
        _ => Some(format!("Narratives: {}", labels.join(" · "))),
    }
}

/// A post's text with its coin's tags (read now) on a line before the
/// link's line, when the coin has tags.
pub async fn post_with_tags(svc: &Service, text: String, addrs: &[&str]) -> String {
    let addrs: Vec<String> = addrs.iter().map(|a| a.to_string()).collect();
    let map = by_address(svc, &addrs).await;
    let tags = addrs
        .iter()
        .find_map(|a| map.get(a))
        .cloned()
        .unwrap_or_default();
    with_line(text, tags_line(&tags))
}

/// A post's text with its tags' line put in before `marker` (the demo bot's
/// "The answer: …" tail), when there are tags and it still fits in `max`
/// characters.
pub fn with_tags_before(text: String, marker: &str, tags: &Value, max: usize) -> String {
    let tags: Vec<Value> = tags
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(tag_of)
        .collect();
    let Some(line) = tags_line(&tags) else {
        return text;
    };
    match text.find(marker) {
        Some(i) if text.chars().count() + line.chars().count() < max => {
            format!("{}\n{line}{}", &text[..i], &text[i..])
        }
        _ => text,
    }
}

/// `text` with `line` put in before its last line (a post's link), or at
/// the end.
pub fn with_line(text: String, line: Option<String>) -> String {
    let Some(line) = line else { return text };
    match text.rsplit_once(". ") {
        // Alerts end "… Facts from Solana, not advice. <link>".
        Some((head, tail)) if tail.starts_with("http") => format!("{head}. {line}. {tail}"),
        _ => format!("{text}\n{line}"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn t(slug: &str, label: &str, parent: Option<&str>) -> Value {
        json!({"slug": slug, "label": label, "parent": parent, "color": "#ec4899"})
    }

    #[test]
    fn an_answer_takes_its_cited_evidence_tags_big_first() {
        let ev = json!([
            {"id": "e1", "cited": false, "tags": [t("ai", "AI & agents", None)]},
            {"id": "e2", "cited": true, "tags": [t("people", "Celebrities & people", None), t("pope-leo", "Pope Leo", Some("people"))]},
            {"id": "e3", "cited": true, "tags": [t("pope-leo", "Pope Leo", Some("people")), t("animals", "Animals", None)]},
        ]);
        let slugs: Vec<String> = answer_tags(&ev)
            .iter()
            .map(|t| t["slug"].as_str().unwrap().to_string())
            .collect();
        assert_eq!(slugs, vec!["people", "animals", "pope-leo"]);
        // None cited: every item's.
        let ev = json!([{"id": "e1", "tags": [t("ai", "AI & agents", None)]}, {"id": "e2"}]);
        assert_eq!(answer_tags(&ev).len(), 1);
        // A malformed tag is dropped; at most four.
        let ev = json!([{"id": "e1", "tags": [
            {"slug": "Not A Slug", "label": "x"}, {"slug": "a", "label": ""},
            t("a", "A", None), t("b", "B", None), t("c", "C", None), t("d", "D", None), t("e", "E", None)
        ]}]);
        let got = answer_tags(&ev);
        assert_eq!(got.len(), 4);
        assert_eq!(got[0]["slug"], "a");
        assert!(answer_tags(&Value::Null).is_empty());
    }

    #[test]
    fn tags_read_as_one_plain_line() {
        assert_eq!(tags_line(&[]), None);
        assert_eq!(
            tags_line(&[t("ai", "AI & agents", None)]).as_deref(),
            Some("Narrative: AI & agents")
        );
        assert_eq!(
            tags_line(&[
                t("people", "Celebrities & people", None),
                t("pope-leo", "Pope Leo", Some("people"))
            ])
            .as_deref(),
            Some("Narratives: Celebrities & people · Pope Leo")
        );
        let post = "$USQR's pool lost 99% of its SOL in 4 minutes: 5,066 → 0.4 SOL. Facts from Solana, not advice. https://x.io/#/check/m".to_string();
        assert_eq!(
            with_line(post.clone(), Some("Narrative: Animals".into())),
            "$USQR's pool lost 99% of its SOL in 4 minutes: 5,066 → 0.4 SOL. Facts from Solana, not advice. Narrative: Animals. https://x.io/#/check/m"
        );
        assert_eq!(with_line(post.clone(), None), post);
        assert_eq!(with_line("a b".into(), Some("L".into())), "a b\nL");
        let demo = "Q?\nLine.\nThe answer: https://x/s/1\nAsk your own: https://x/#/ask\nFacts, not advice.".to_string();
        let tags = json!([
            t("people", "Celebrities & people", None),
            t("pope-leo", "Pope Leo", Some("people"))
        ]);
        assert_eq!(
            with_tags_before(demo.clone(), "\nThe answer: ", &tags, 1000),
            "Q?\nLine.\nNarratives: Celebrities & people · Pope Leo\nThe answer: https://x/s/1\nAsk your own: https://x/#/ask\nFacts, not advice."
        );
        assert_eq!(
            with_tags_before(demo.clone(), "\nThe answer: ", &tags, 60),
            demo,
            "too long: left out"
        );
        assert_eq!(
            with_tags_before(demo.clone(), "\nThe answer: ", &json!([]), 1000),
            demo
        );
    }

    #[test]
    fn items_are_found_by_mint_or_pool_anywhere_asked() {
        let mut v = json!({"events": [{"pool": "p1"}, {"mint": "m2", "pool": "p2"}, "x"], "research": {"pool": "p3"},
                           "system1": {"last": null}});
        let mut seen = vec![];
        for p in ["events", "research", "system1/last", "nope"] {
            each_mut(&mut v, p, &mut |x| seen.push(addrs_of(x).first().cloned()));
        }
        assert_eq!(
            seen,
            vec![
                Some("p1".to_string()),
                Some("m2".to_string()),
                Some("p3".to_string())
            ]
        );
        assert_eq!(addrs_of(&v["events"][1]), vec!["m2", "p2"]);
    }
}

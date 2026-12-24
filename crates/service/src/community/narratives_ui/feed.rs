//! The developers' feed's `tags` events (`/api/v1/feed`, kind reserved by
//! T-FAST for the narratives): one per coin the brain reads (what it is
//! about and its tags), as the readings are stored, followed every
//! [`super::FEED_EVERY`] from where the last pass left off (a cursor in
//! `community_cursors`; the first pass starts from now, history isn't
//! replayed). A coin read without tags (a retired tag, say) makes none.
//! MATRIOSHKA's own coin never.

use chrono::{DateTime, Utc};
use mb_store::community as cs;
use mb_store::community_narratives as nstore;
use mb_store::community_narratives_ui as store;
use serde_json::{Value, json};

use crate::Service;
use crate::community::Community;
use crate::community::fast::verdict::shown_symbol;

const CURSOR: &str = "narratives_ui.tags";
/// Readings taken per pass.
const BATCH: i64 = 200;

/// The cursor as stored: `us:<microseconds>|<mint>`, the exact place of the
/// last reading handled (the database keeps microseconds), so the next pass
/// reads strictly after it: an idle pass reads nothing, and readings that
/// share a millisecond are each delivered once (REV-F15). A cursor in the
/// older `<milliseconds>|<mint>` form still reads.
fn cursor_of(s: &str) -> Option<(DateTime<Utc>, String)> {
    let (t, mint) = s.split_once('|')?;
    let at = match t.strip_prefix("us:") {
        Some(us) => DateTime::from_timestamp_micros(us.parse().ok()?)?,
        None => DateTime::from_timestamp_millis(t.parse().ok()?)?,
    };
    Some((at, mint.to_string()))
}

fn cursor_str(at: DateTime<Utc>, mint: &str) -> String {
    format!("us:{}|{mint}", at.timestamp_micros())
}

/// Where the next pass reads from (tests).
#[doc(hidden)]
pub async fn cursor(svc: &Service) -> anyhow::Result<Option<(DateTime<Utc>, String)>> {
    Ok(cs::cursor(&svc.store.pg, CURSOR)
        .await?
        .as_deref()
        .and_then(cursor_of))
}

/// One pass: the events made.
pub async fn tail(svc: &Service, c: &Community) -> anyhow::Result<usize> {
    let pg = &svc.store.pg;
    let Some((at, mint)) = cs::cursor(pg, CURSOR).await?.as_deref().and_then(cursor_of) else {
        let start = store::latest_tagged(pg)
            .await?
            .map(|(at, m)| cursor_str(at, &m))
            .unwrap_or_else(|| cursor_str(c.now(), ""));
        cs::set_cursor(pg, CURSOR, &start).await?;
        return Ok(0);
    };
    let rows = store::tagged_after(pg, at, &mint, BATCH).await?;
    let Some(last) = rows.last() else {
        return Ok(0);
    };
    let last = cursor_str(last.at, &last.mint);
    let mints: Vec<String> = rows.iter().map(|r| r.mint.clone()).collect();
    let tags = nstore::tag_refs(pg, "coin", &mints).await?;
    let own = c.cfg.mint.clone();
    let published = c.now();
    let mut n = 0;
    for r in &rows {
        if r.mint == own {
            continue;
        }
        let Some(t) = tags.get(&r.mint).filter(|t| !t.is_empty()) else {
            continue;
        };
        let mut t = t.clone();
        t.sort_by_key(|x| (x.layer != "big") as u8);
        let body = json!({
            "symbol": shown_symbol(r.symbol.as_deref()),
            "about": crate::community::narratives::distill::about_shown(r.about.as_deref(), true),
            "claims_software": r.claims_software,
            "tags": t.iter().take(super::attach::PER_ITEM).map(super::attach::tag_json).collect::<Vec<Value>>(),
            "page": t.iter().find(|x| x.layer == "culture").or(t.first()).map(|x| format!("#/narratives/{}", x.slug)),
            "latency": {"read_at": r.at.timestamp_millis(), "published_at": published.timestamp_millis(),
                        "ms": {"published": (published - r.at).num_milliseconds()}},
        });
        if crate::community::fast::events::publish(
            svc,
            c,
            "tags",
            &r.mint,
            r.pool.as_deref(),
            Some(&r.mint),
            body,
        )
        .await
        .is_some()
        {
            n += 1;
        }
    }
    cs::set_cursor(pg, CURSOR, &last).await?;
    Ok(n)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// REV-F15: the cursor keeps the exact microsecond, and an older
    /// millisecond cursor still reads.
    #[test]
    fn the_cursor_keeps_the_exact_place() {
        let at = DateTime::from_timestamp_micros(1_797_600_000_123_456).unwrap();
        let s = cursor_str(at, "mint1");
        assert_eq!(s, "us:1797600000123456|mint1");
        assert_eq!(cursor_of(&s), Some((at, "mint1".to_string())));
        let (t, m) = cursor_of("1797600000122|mint1").unwrap();
        assert_eq!(
            (t.timestamp_millis(), m.as_str()),
            (1_797_600_000_122, "mint1")
        );
        assert!(cursor_of("nope").is_none() && cursor_of("us:x|m").is_none());
        assert_eq!(cursor_of("us:5|").unwrap().1, "");
    }
}

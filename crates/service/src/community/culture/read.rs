//! The radar's reads: each list when due, within its source's daily cap;
//! access tokens for the key-gated sources (held in memory, never kept);
//! the followed tags' series; old reads pruned.
//!
//! A list is due `community.culture.every_min` minutes after its last read
//! (twice that after an HTTP 429), and only while its cap has room;
//! Wikipedia's top list only until yesterday's (UTC) is in. Every read is a
//! `community_culture_reads` row; a good one keeps its items as evidence
//! (`sources::kept`) and stores them as trends with a point each.
//!
//! Series, for the cultural tags the radar follows (`tracked_tags`: those
//! with coins in the last 14 days or trends in the last 3, the most taken
//! part in first, at most `community.culture.tracked_tags`), each source
//! every `community.culture.series_every_h` hours: GDELT's news volume for
//! the tag's label and aliases (one request every 6 seconds at most, an
//! hour's pause after a 429), and its Wikipedia article's views by day (the
//! article from a linked Wikipedia trend, else Wikipedia's search when its
//! first answer reads the same as the label or an alias; looked for again
//! after a week when none).

use std::time::Duration as StdDuration;

use chrono::{DateTime, Duration, NaiveDate, Utc};
use mb_perceive::Priority;
use mb_store::NewEvidence;
use mb_store::community_culture::{self as store, NewItem, NewRead, Tracked};
use mb_store::community_narratives as narratives_store;
use serde::Serialize;
use serde_json::{Value, json};

use super::sources::{self, Kind, Read};
use super::{Cfg, Keys};
use crate::Service;
use crate::community::Community;
use crate::community::fetch::{FetchError, Fetched, Request};

/// Slack on every "due" (a pass a minute).
pub const SLACK_S: i64 = 30;
/// Series reads a pass at most, per source.
pub const GDELT_PER_PASS: usize = 1;
pub const WIKIPEDIA_PER_PASS: usize = 3;
/// GDELT's pace and its pause after a 429.
pub const GDELT_GAP: StdDuration = StdDuration::from_secs(6);
pub const GDELT_PAUSE: StdDuration = StdDuration::from_secs(3600);
/// Days of a Wikipedia article's views read.
pub const WIKIPEDIA_DAYS: i64 = 60;
/// Days before a tag with no article found is looked up again.
pub const ARTICLE_RETRY_DAYS: i64 = 7;
/// Days a read is kept (series twice that).
pub const KEEP_DAYS: i64 = 60;
/// Days a trend may wait for the model before it is skipped.
pub const LINK_WITHIN_DAYS: i64 = 3;

/// The count a source's reads go under (`community_outside_reads`).
pub fn kind(source: &str) -> String {
    format!("culture.{source}")
}

/// The day of Wikipedia's top list wanted at `now`: yesterday (UTC).
pub fn wanted_day(now: DateTime<Utc>) -> NaiveDate {
    (now - Duration::days(1)).date_naive()
}

/// Why `source` isn't read now (`None`: it may be).
pub fn off_why(cfg: &Cfg, keys: &Keys, source: &str) -> Option<String> {
    if sources::source(source).is_none() {
        return Some("not a source the radar knows".into());
    }
    if cfg.cap(source) <= 0 {
        return Some("turned off (its daily cap is 0)".into());
    }
    // Said without naming the keys: these words are public (TM-85).
    if !keys.missing(source).is_empty() {
        return Some("not connected".into());
    }
    None
}

/// What one read of a list did.
#[derive(Clone, Debug, Default, PartialEq, Serialize)]
pub struct ListRead {
    pub source: String,
    pub ok: bool,
    pub items: usize,
    pub new: usize,
    /// Why nothing was read, in plain words.
    pub why: Option<String>,
}

/// Whether today's reads of `source` have room.
async fn room(svc: &Service, cfg: &Cfg, source: &str, now: DateTime<Utc>) -> anyhow::Result<bool> {
    let used =
        narratives_store::outside_count(&svc.store.pg, now.date_naive(), &kind(source)).await?;
    Ok(used < cfg.cap(source))
}

/// Whether `source`'s list is due at `now`.
pub async fn due(
    svc: &Service,
    cfg: &Cfg,
    source: &str,
    now: DateTime<Utc>,
) -> anyhow::Result<bool> {
    let pg = &svc.store.pg;
    if !room(svc, cfg, source, now).await? {
        return Ok(false);
    }
    if source == "wikipedia" && store::day_read(pg, source, wanted_day(now)).await? {
        return Ok(false);
    }
    let every = Duration::minutes(cfg.every_min.max(1));
    Ok(match store::last_read(pg, source, "list", None).await? {
        None => true,
        Some(r) => {
            let gap = if r.status == Some(429) {
                every * 2
            } else {
                every
            };
            now - r.at >= gap - Duration::seconds(SLACK_S)
        }
    })
}

/// Every list that is due (see the module doc).
pub async fn list_pass(
    svc: &Service,
    c: &Community,
    cfg: &Cfg,
    now: DateTime<Utc>,
) -> anyhow::Result<usize> {
    let keys = c.culture.keys();
    let mut n = 0;
    for s in sources::SOURCES.iter().filter(|s| s.kind == Kind::List) {
        if off_why(cfg, &keys, s.name).is_some() || !due(svc, cfg, s.name, now).await? {
            continue;
        }
        let r = read_list(svc, c, cfg, s.name, now).await?;
        if !r.ok {
            tracing::info!(
                source = s.name,
                why = r.why.as_deref().unwrap_or(""),
                "culture: a list wasn't read"
            );
        }
        n += 1;
    }
    Ok(n)
}

/// Stores what a read kept as evidence: its hash.
#[allow(clippy::too_many_arguments)]
async fn keep(
    svc: &Service,
    source: &str,
    what: &str,
    url: &str,
    at: DateTime<Utc>,
    ms: Option<u64>,
    items: usize,
    kept: &Value,
) -> Option<Vec<u8>> {
    let bytes = serde_json::to_vec(kept).ok()?;
    svc.store
        .evidence
        .put(NewEvidence {
            source: "community_culture",
            endpoint: source,
            params: json!({"url": url, "what": what}),
            status: 200,
            fetched_at: at,
            latency_ms: ms.map(|m| m.min(i32::MAX as u64) as i32),
            items: items.min(i32::MAX as usize) as i32,
            bytes: &bytes,
        })
        .await
        .map_err(|e| tracing::warn!(error = %e, "culture: evidence not kept"))
        .ok()
        .map(|h| h.to_vec())
}

fn status_of(e: &FetchError) -> Option<i32> {
    match e {
        FetchError::Status(s) => Some(*s as i32),
        _ => None,
    }
}

/// Records a read that gave nothing.
#[allow(clippy::too_many_arguments)]
async fn failed(
    svc: &Service,
    source: &str,
    what: Read,
    r#ref: Option<&str>,
    url: &str,
    now: DateTime<Utc>,
    status: Option<i32>,
    why: &str,
) -> anyhow::Result<()> {
    store::add_read(
        &svc.store.pg,
        &NewRead {
            source: source.into(),
            what: what.word().into(),
            r#ref: r#ref.map(String::from),
            at: now,
            ok: false,
            status,
            url: url.into(),
            error: Some(why.chars().take(200).collect()),
            ..Default::default()
        },
    )
    .await?;
    Ok(())
}

/// An answer's bytes, its status and how long it took (ms).
type Answer = (Vec<u8>, u16, Option<u64>);

/// An access token for `source` (Reddit, Twitch): held in memory until it
/// lapses; asked for within the source's cap. Its answer is never kept.
async fn token(
    svc: &Service,
    c: &Community,
    cfg: &Cfg,
    source: &str,
    keys: &Keys,
    now: DateTime<Utc>,
) -> Result<String, String> {
    if let Some(t) = c.culture.token(source) {
        return Ok(t);
    }
    let (id, secret) = match source {
        "reddit" => (
            keys.get("REDDIT_CLIENT_ID"),
            keys.get("REDDIT_CLIENT_SECRET"),
        ),
        "twitch" => (
            keys.get("TWITCH_CLIENT_ID"),
            keys.get("TWITCH_CLIENT_SECRET"),
        ),
        _ => (None, None),
    };
    let (Some(id), Some(secret)) = (id, secret) else {
        return Err("no key".into());
    };
    let (url, req) = match source {
        "reddit" => (
            sources::REDDIT_TOKEN_URL,
            Request {
                post: true,
                url: sources::REDDIT_TOKEN_URL.into(),
                form: vec![("grant_type".into(), "client_credentials".into())],
                basic: Some((id.into(), secret.into())),
                ..Default::default()
            },
        ),
        _ => (
            sources::TWITCH_TOKEN_URL,
            Request {
                post: true,
                url: sources::TWITCH_TOKEN_URL.into(),
                form: vec![
                    ("client_id".into(), id.into()),
                    ("client_secret".into(), secret.into()),
                    ("grant_type".into(), "client_credentials".into()),
                ],
                ..Default::default()
            },
        ),
    };
    let f = c.culture.fetcher();
    let got = f
        .send_within(
            &svc.store.pg,
            &kind(source),
            cfg.cap(source),
            now,
            &req,
            &sources::rules(source, Read::Token),
        )
        .await;
    let read = |ok: bool, status: Option<i32>, error: Option<String>| NewRead {
        source: source.into(),
        what: "token".into(),
        at: now,
        ok,
        status,
        url: url.into(),
        error,
        ..Default::default()
    };
    match got {
        Ok(g) => {
            let t = serde_json::from_slice::<Value>(&g.bytes)
                .ok()
                .and_then(|v| sources::token(&v));
            let _ = store::add_read(
                &svc.store.pg,
                &read(
                    t.is_some(),
                    Some(g.status as i32),
                    t.is_none().then(|| "no token in the answer".into()),
                ),
            )
            .await;
            let (t, secs) = t.ok_or("no token in the answer")?;
            c.culture.set_token(source, t.clone(), secs);
            Ok(t)
        }
        Err(e) => {
            let _ = store::add_read(
                &svc.store.pg,
                &read(false, status_of(&e), Some(e.to_string())),
            )
            .await;
            Err(format!("its access token: {e}"))
        }
    }
}

/// Reads one source's list now (the job when it's due; the owner's
/// `read`), within its cap.
pub async fn read_list(
    svc: &Service,
    c: &Community,
    cfg: &Cfg,
    source: &str,
    now: DateTime<Utc>,
) -> anyhow::Result<ListRead> {
    let pg = &svc.store.pg;
    let keys = c.culture.keys();
    let mut out = ListRead {
        source: source.into(),
        ..Default::default()
    };
    if let Some(why) = off_why(cfg, &keys, source) {
        out.why = Some(why);
        return Ok(out);
    }
    if sources::source(source).map(|s| s.kind) != Some(Kind::List) {
        out.why = Some("read per narrative, not as a list".into());
        return Ok(out);
    }
    let day = wanted_day(now);
    let url = match source {
        "google_trends" => sources::google_trends_url(&cfg.geo),
        "wikipedia" => sources::wikipedia_top_url(day),
        "bluesky" => sources::BLUESKY_URL.into(),
        "polymarket" => sources::POLYMARKET_URL.into(),
        "kalshi" => sources::KALSHI_URL.into(),
        "coingecko" => "coingecko:/search/trending".into(),
        "youtube" => sources::youtube_url(&cfg.geo),
        "reddit" => sources::REDDIT_URL.into(),
        "twitch" => sources::TWITCH_URL.into(),
        _ => unreachable!("every list source has a URL"),
    };
    // The answer's bytes, its status and how long it took.
    let got: Result<Answer, (Option<i32>, String)> = if source == "coingecko" {
        match narratives_store::outside_spend(
            pg,
            now.date_naive(),
            &kind(source),
            1,
            cfg.cap(source),
        )
        .await?
        {
            None => Err((None, FetchError::DailyCap.to_string())),
            Some(_) => match svc
                .cg
                .get(
                    "/search/trending",
                    "/search/trending",
                    &[],
                    Priority::Backfill,
                )
                .await
            {
                Ok(f) => Ok((
                    serde_json::to_vec(&f.json).unwrap_or_default(),
                    f.status,
                    Some(f.latency_ms as u64),
                )),
                Err(mb_perceive::coingecko::FetchError::Denied(d)) => {
                    Err((None, format!("waiting for CoinGecko's budget ({d})")))
                }
                Err(e) => Err((None, format!("CoinGecko: {e}"))),
            },
        }
    } else {
        let headers: Result<Vec<(String, String)>, String> = match source {
            "youtube" => Ok(vec![(
                "X-Goog-Api-Key".into(),
                keys.get("YOUTUBE_API_KEY").unwrap_or("").into(),
            )]),
            "reddit" => token(svc, c, cfg, source, &keys, now)
                .await
                .map(|t| vec![("Authorization".into(), format!("bearer {t}"))]),
            "twitch" => token(svc, c, cfg, source, &keys, now).await.map(|t| {
                vec![
                    (
                        "Client-Id".into(),
                        keys.get("TWITCH_CLIENT_ID").unwrap_or("").into(),
                    ),
                    ("Authorization".into(), format!("Bearer {t}")),
                ]
            }),
            _ => Ok(vec![]),
        };
        match headers {
            Err(why) => Err((None, why)),
            Ok(h) => {
                let f = c.culture.fetcher();
                let rules = sources::rules(source, Read::List);
                let r: Result<Fetched, FetchError> = if h.is_empty() {
                    f.get_within(pg, &kind(source), cfg.cap(source), now, &url, &rules)
                        .await
                } else {
                    f.send_within(
                        pg,
                        &kind(source),
                        cfg.cap(source),
                        now,
                        &Request::get(url.clone(), h),
                        &rules,
                    )
                    .await
                };
                match r {
                    Ok(g) => Ok((g.bytes, g.status, Some(g.ms))),
                    Err(e) => {
                        if matches!(e, FetchError::Status(401 | 403)) {
                            c.culture.forget_token(source);
                        }
                        Err((status_of(&e), e.to_string()))
                    }
                }
            }
        }
    };
    let (bytes, status, ms) = match got {
        Ok(x) => x,
        Err((status, why)) => {
            failed(svc, source, Read::List, None, &url, now, status, &why).await?;
            out.why = Some(why);
            return Ok(out);
        }
    };
    let parsed: Option<(Vec<NewItem>, Option<NaiveDate>)> = if source == "google_trends" {
        Some((
            sources::google_trends(&String::from_utf8_lossy(&bytes), &cfg.geo),
            None,
        ))
    } else {
        serde_json::from_slice::<Value>(&bytes)
            .ok()
            .map(|v| match source {
                "wikipedia" => {
                    let (d, items) = sources::wikipedia_top(&v);
                    (items, d)
                }
                "bluesky" => (sources::bluesky(&v), None),
                "polymarket" => (sources::polymarket(&v), None),
                "kalshi" => (sources::kalshi(&v), None),
                "coingecko" => (sources::coingecko(&v), None),
                "youtube" => (sources::youtube(&v), None),
                "reddit" => (sources::reddit(&v), None),
                "twitch" => (sources::twitch(&v), None),
                _ => (vec![], None),
            })
    };
    let Some((items, data_day)) = parsed else {
        failed(
            svc,
            source,
            Read::List,
            None,
            &url,
            now,
            Some(status as i32),
            "an unreadable answer",
        )
        .await?;
        out.why = Some("an unreadable answer".into());
        return Ok(out);
    };
    let kept = sources::kept(source, &url, now, &items, &bytes);
    let ev = keep(svc, source, "list", &url, now, ms, items.len(), &kept).await;
    let stored = store::upsert_trends(pg, source, now, &items, ev.as_deref()).await?;
    // A list with nothing in it is a failed read (TM-82): an unofficial
    // endpoint that changed its format answers like that, and a good read
    // of nothing would hide it.
    let empty = items.is_empty().then(|| EMPTY_LIST.to_string());
    store::add_read(
        pg,
        &NewRead {
            source: source.into(),
            what: "list".into(),
            at: now,
            ok: empty.is_none(),
            error: empty.clone(),
            status: Some(status as i32),
            items: items.len() as i32,
            url,
            ms: ms.map(|m| m.min(i32::MAX as u64) as i32),
            raw_bytes: Some(bytes.len().min(i32::MAX as usize) as i32),
            raw_hash: Some(sources::sha256(&bytes)),
            evidence: ev,
            data_day: data_day.or((source == "wikipedia").then_some(day)),
            ..Default::default()
        },
    )
    .await?;
    out.ok = empty.is_none();
    out.why = empty;
    out.items = items.len();
    out.new = stored.iter().filter(|x| x.1).count();
    Ok(out)
}

/// Why a list read with nothing in it counts as failed.
pub const EMPTY_LIST: &str = "an empty list (the source may have changed its format)";

// ---- series ----

/// What one series read did.
#[derive(Clone, Debug, Default, PartialEq, Serialize)]
pub struct SeriesRead {
    pub slug: String,
    pub source: String,
    pub ok: bool,
    pub points: usize,
    pub why: Option<String>,
}

async fn series_due(
    svc: &Service,
    cfg: &Cfg,
    source: &str,
    slug: &str,
    now: DateTime<Utc>,
) -> anyhow::Result<bool> {
    if !room(svc, cfg, source, now).await? {
        return Ok(false);
    }
    Ok(
        match store::last_read(&svc.store.pg, source, "series", Some(slug)).await? {
            None => true,
            Some(r) => {
                now - r.at
                    >= Duration::hours(cfg.series_every_h.max(1)) - Duration::seconds(SLACK_S)
            }
        },
    )
}

/// The followed tags' series that are due (see the module doc).
pub async fn series_pass(
    svc: &Service,
    c: &Community,
    cfg: &Cfg,
    now: DateTime<Utc>,
) -> anyhow::Result<usize> {
    if cfg.tracked_tags <= 0 {
        return Ok(0);
    }
    let keys = c.culture.keys();
    let tags = store::tracked_tags(
        &svc.store.pg,
        now - Duration::days(14),
        now - Duration::days(3),
        cfg.tracked_tags,
    )
    .await?;
    let (mut gdelt, mut wiki, mut n) = (GDELT_PER_PASS, WIKIPEDIA_PER_PASS, 0);
    for t in &tags {
        if gdelt > 0
            && off_why(cfg, &keys, "gdelt").is_none()
            && series_due(svc, cfg, "gdelt", &t.slug, now).await?
        {
            if !c.culture.gdelt_slot(GDELT_GAP) {
                gdelt = 0;
            } else {
                read_gdelt(svc, c, cfg, t, now).await?;
                gdelt -= 1;
                n += 1;
            }
        }
        if wiki > 0
            && off_why(cfg, &keys, "wikipedia").is_none()
            && series_due(svc, cfg, "wikipedia", &t.slug, now).await?
        {
            if read_wikipedia(svc, c, cfg, t, now).await?.ok {
                n += 1;
            }
            wiki -= 1;
        }
        if gdelt == 0 && wiki == 0 {
            break;
        }
    }
    Ok(n)
}

/// A tag's news volume from GDELT (the caller holds GDELT's slot).
pub async fn read_gdelt(
    svc: &Service,
    c: &Community,
    cfg: &Cfg,
    t: &Tracked,
    now: DateTime<Utc>,
) -> anyhow::Result<SeriesRead> {
    let mut out = SeriesRead {
        slug: t.slug.clone(),
        source: "gdelt".into(),
        ..Default::default()
    };
    let Some(q) = sources::gdelt_query(&t.label, &t.aliases) else {
        let why = "no words specific enough to count in the news";
        failed(
            svc,
            "gdelt",
            Read::Series,
            Some(&t.slug),
            "",
            now,
            None,
            why,
        )
        .await?;
        out.why = Some(why.into());
        return Ok(out);
    };
    let url = sources::gdelt_url(&q);
    let pg = &svc.store.pg;
    let got = c
        .culture
        .fetcher()
        .get_within(
            pg,
            &kind("gdelt"),
            cfg.cap("gdelt"),
            now,
            &url,
            &sources::rules("gdelt", Read::Series),
        )
        .await;
    let g = match got {
        Ok(g) => g,
        Err(e) => {
            if matches!(e, FetchError::Status(429)) {
                c.culture.gdelt_pause(GDELT_PAUSE);
            }
            failed(
                svc,
                "gdelt",
                Read::Series,
                Some(&t.slug),
                &url,
                now,
                status_of(&e),
                &e.to_string(),
            )
            .await?;
            out.why = Some(e.to_string());
            return Ok(out);
        }
    };
    let Ok(v) = serde_json::from_slice::<Value>(&g.bytes) else {
        failed(
            svc,
            "gdelt",
            Read::Series,
            Some(&t.slug),
            &url,
            now,
            Some(g.status as i32),
            "an unreadable answer",
        )
        .await?;
        out.why = Some("an unreadable answer".into());
        return Ok(out);
    };
    let points = sources::gdelt(&v);
    let title = format!("News articles mentioning {q}");
    let kept = sources::kept_series("gdelt", &url, now, &q, &points, &g.bytes);
    let ev = keep(
        svc,
        "gdelt",
        "series",
        &url,
        now,
        Some(g.ms),
        points.len(),
        &kept,
    )
    .await;
    store::put_series(
        pg,
        &t.slug,
        "gdelt",
        &points,
        "articles",
        sources::span_of(&points),
        &title,
        Some(&url),
        ev.as_deref(),
        now,
    )
    .await?;
    store::add_read(
        pg,
        &NewRead {
            source: "gdelt".into(),
            what: "series".into(),
            r#ref: Some(t.slug.clone()),
            at: now,
            ok: true,
            status: Some(g.status as i32),
            items: points.len() as i32,
            url,
            ms: Some(g.ms.min(i32::MAX as u64) as i32),
            raw_bytes: Some(g.bytes.len() as i32),
            raw_hash: Some(sources::sha256(&g.bytes)),
            evidence: ev,
            ..Default::default()
        },
    )
    .await?;
    out.ok = true;
    out.points = points.len();
    Ok(out)
}

/// A tag's Wikipedia article: stored, else looked up (see the module doc).
async fn article_of(
    svc: &Service,
    c: &Community,
    cfg: &Cfg,
    t: &Tracked,
    now: DateTime<Utc>,
) -> anyhow::Result<Option<String>> {
    let pg = &svc.store.pg;
    match store::article(pg, &t.slug).await? {
        Some((Some(a), _, _)) => return Ok(Some(a)),
        Some((None, _, at)) if now - at < Duration::days(ARTICLE_RETRY_DAYS) => return Ok(None),
        _ => {}
    }
    let url = sources::wikipedia_search_url(&t.label);
    let got = c
        .culture
        .fetcher()
        .get_within(
            pg,
            &kind("wikipedia"),
            cfg.cap("wikipedia"),
            now,
            &url,
            &sources::rules("wikipedia", Read::Lookup),
        )
        .await;
    let found = match got {
        Ok(g) => {
            store::add_read(
                pg,
                &NewRead {
                    source: "wikipedia".into(),
                    what: "lookup".into(),
                    r#ref: Some(t.slug.clone()),
                    at: now,
                    ok: true,
                    status: Some(g.status as i32),
                    items: 1,
                    url,
                    ..Default::default()
                },
            )
            .await?;
            serde_json::from_slice::<Value>(&g.bytes)
                .ok()
                .and_then(|v| sources::wikipedia_search(&v))
        }
        Err(e) => {
            failed(
                svc,
                "wikipedia",
                Read::Lookup,
                Some(&t.slug),
                &url,
                now,
                status_of(&e),
                &e.to_string(),
            )
            .await?;
            return Ok(None);
        }
    };
    let key = crate::community::narratives::tags::key;
    let same = found.filter(|title| {
        let k = key(title);
        !k.is_empty() && (k == key(&t.label) || t.aliases.iter().any(|a| key(a) == k))
    });
    store::put_article(pg, &t.slug, same.as_deref(), "search", now).await?;
    Ok(same)
}

/// A tag's Wikipedia article's views by day (the last 60 days).
pub async fn read_wikipedia(
    svc: &Service,
    c: &Community,
    cfg: &Cfg,
    t: &Tracked,
    now: DateTime<Utc>,
) -> anyhow::Result<SeriesRead> {
    let mut out = SeriesRead {
        slug: t.slug.clone(),
        source: "wikipedia".into(),
        ..Default::default()
    };
    let pg = &svc.store.pg;
    let Some(article) = article_of(svc, c, cfg, t, now).await? else {
        let why = "no Wikipedia article reads the same as this narrative";
        failed(
            svc,
            "wikipedia",
            Read::Series,
            Some(&t.slug),
            "",
            now,
            None,
            why,
        )
        .await?;
        out.why = Some(why.into());
        return Ok(out);
    };
    let to = wanted_day(now);
    let url = sources::wikipedia_article_url(&article, to - Duration::days(WIKIPEDIA_DAYS - 1), to);
    let got = c
        .culture
        .fetcher()
        .get_within(
            pg,
            &kind("wikipedia"),
            cfg.cap("wikipedia"),
            now,
            &url,
            &sources::rules("wikipedia", Read::Series),
        )
        .await;
    let g = match got {
        Ok(g) => g,
        Err(e) => {
            failed(
                svc,
                "wikipedia",
                Read::Series,
                Some(&t.slug),
                &url,
                now,
                status_of(&e),
                &e.to_string(),
            )
            .await?;
            out.why = Some(e.to_string());
            return Ok(out);
        }
    };
    let points = serde_json::from_slice::<Value>(&g.bytes)
        .map(|v| sources::wikipedia_daily(&v))
        .unwrap_or_default();
    let title = format!("Wikipedia: {}", article.replace('_', " "));
    let kept = sources::kept_series("wikipedia", &url, now, &article, &points, &g.bytes);
    let ev = keep(
        svc,
        "wikipedia",
        "series",
        &url,
        now,
        Some(g.ms),
        points.len(),
        &kept,
    )
    .await;
    store::put_series(
        pg,
        &t.slug,
        "wikipedia",
        &points,
        "views",
        86_400,
        &title,
        Some(&sources::wikipedia_page(&article)),
        ev.as_deref(),
        now,
    )
    .await?;
    store::add_read(
        pg,
        &NewRead {
            source: "wikipedia".into(),
            what: "series".into(),
            r#ref: Some(t.slug.clone()),
            at: now,
            ok: true,
            status: Some(g.status as i32),
            items: points.len() as i32,
            url,
            ms: Some(g.ms.min(i32::MAX as u64) as i32),
            raw_bytes: Some(g.bytes.len() as i32),
            raw_hash: Some(sources::sha256(&g.bytes)),
            evidence: ev,
            ..Default::default()
        },
    )
    .await?;
    out.ok = true;
    out.points = points.len();
    Ok(out)
}

/// Once a UTC day: reads, points and series past their days dropped,
/// trends that waited too long for the model skipped.
pub async fn prune_pass(svc: &Service, now: DateTime<Utc>) -> anyhow::Result<u64> {
    let pg = &svc.store.pg;
    let cursor = "culture:prune";
    let today = now.date_naive().to_string();
    if mb_store::community::cursor(pg, cursor).await?.as_deref() == Some(today.as_str()) {
        return Ok(0);
    }
    mb_store::community::set_cursor(pg, cursor, &today).await?;
    let a = store::prune(pg, now, KEEP_DAYS).await?;
    let b = store::skip_stale(pg, now - Duration::days(LINK_WITHIN_DAYS)).await?;
    Ok(a + b)
}

//! The daily Brain Brief: one picture per UTC day,
//! made at 00:05 UTC for the day before, from the stored data in code (no
//! model): how many coins graduated; the share dead at one hour (of that
//! day's graduates) and at 24 hours (of the day before's, whose 24-hour
//! looks are all in by then); the worst emptied pool; the biggest survivor;
//! SOL's move over the day (the brain's Jupiter quotes); the research under
//! way; the day's narratives (`narratives_viz::brief`: the top three big
//! narratives by people, how their shares moved, an emerging one; left out
//! with too few coins). The definitions are the spec's: kept = the pool's SOL at a look ÷
//! its SOL at graduation; dead = kept under 10%, alive = at least 50%; a
//! coin is dead at a stage when that stage's look, or an earlier one, saw it
//! dead, unless that stage's look saw it with 10% or more (as `ask_survival`
//! reads it). The facts are stored (`community_briefs`); the pictures are
//! drawn from them, square (1200×1200) and wide (1200×675).

use std::sync::Arc;

use chrono::{DateTime, Datelike, Duration, NaiveDate, TimeZone, Timelike, Utc};
use mb_store::community_share::{self as store, GradLooks};
use serde_json::{Value, json};

use super::cards::{BriefCard, group};
use crate::Service;
use crate::community::Community;

/// The minute past midnight (UTC) the brief is made.
pub const AT_MINUTE: u32 = 5;
pub const DEAD: f64 = 0.10;
pub const ALIVE: f64 = 0.50;
/// The looks' stages, in order.
pub const STAGES: [&str; 6] = ["15m", "1h", "6h", "24h", "3d", "7d"];

fn rank(stage: &str) -> usize {
    STAGES
        .iter()
        .position(|s| *s == stage)
        .unwrap_or(usize::MAX)
}

/// A graduate's looks: (stage, sol), oldest first.
fn looks(g: &GradLooks) -> Vec<(String, f64)> {
    g.looks
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|l| Some((l["stage"].as_str()?.to_string(), l["sol"].as_f64()?)))
        .collect()
}

/// Alive (true) or dead (false) at `stage`, or not known yet (`ask_survival`'s
/// rule).
pub fn alive_at(g: &GradLooks, stage: &str) -> Option<bool> {
    if g.sol_start <= 0.0 {
        return None;
    }
    let ls = looks(g);
    if ls
        .iter()
        .any(|(s, sol)| s == stage && *sol >= DEAD * g.sol_start)
    {
        return Some(true);
    }
    if ls
        .iter()
        .any(|(s, sol)| rank(s) <= rank(stage) && *sol < DEAD * g.sol_start)
    {
        return Some(false);
    }
    None
}

fn pct(n: i64, of: i64) -> f64 {
    if of == 0 {
        0.0
    } else {
        (n as f64 / of as f64 * 1000.0).round() / 10.0
    }
}

fn dead_share(gs: &[GradLooks], stage: &str) -> Option<(i64, i64)> {
    let known: Vec<bool> = gs.iter().filter_map(|g| alive_at(g, stage)).collect();
    if known.is_empty() {
        return None;
    }
    Some((
        known.iter().filter(|a| !**a).count() as i64,
        known.len() as i64,
    ))
}

fn coin(g: &GradLooks) -> Value {
    json!({"pool": g.pool, "mint": g.mint,
           "symbol": g.symbol.as_deref().map(|s| crate::community::ask::clean(s, 24))})
}

/// The facts of `day`'s brief from its graduates (`today`), the day
/// before's (`before`), SOL's candles over the day (open, close) and the
/// research under way (round, title).
pub fn facts(
    day: NaiveDate,
    today: &[GradLooks],
    before: &[GradLooks],
    sol: Option<(f64, f64)>,
    research: Option<(i64, String)>,
) -> Value {
    let dead_1h = dead_share(today, "1h");
    let dead_24h = dead_share(before, "24h");
    // Worst emptied: dead within the hour, from the highest SOL it held then.
    let worst = today
        .iter()
        .filter(|g| alive_at(g, "1h") == Some(false))
        .map(|g| {
            let early: Vec<f64> = looks(g)
                .into_iter()
                .filter(|(s, _)| rank(s) <= rank("1h"))
                .map(|(_, sol)| sol)
                .collect();
            let peak = early.iter().copied().fold(g.sol_start, f64::max);
            let low = early.iter().copied().fold(f64::INFINITY, f64::min);
            (g, peak, low)
        })
        .filter(|(_, _, low)| low.is_finite())
        .max_by(|a, b| a.1.total_cmp(&b.1).then_with(|| b.0.pool.cmp(&a.0.pool)));
    // Biggest survivor: alive at its latest look, with the most SOL then.
    let survivor = today
        .iter()
        .filter_map(|g| {
            let (stage, sol) = looks(g).into_iter().max_by_key(|(s, _)| rank(s))?;
            (g.sol_start > 0.0 && sol >= ALIVE * g.sol_start && rank(&stage) >= rank("1h"))
                .then_some((g, stage, sol))
        })
        .max_by(|a, b| a.2.total_cmp(&b.2).then_with(|| b.0.pool.cmp(&a.0.pool)));
    json!({
        "day": day.to_string(),
        "graduates": today.len(),
        "dead_1h": dead_1h.map(|(d, of)| json!({"dead": d, "of": of, "pct": pct(d, of)})),
        "dead_24h": dead_24h.map(|(d, of)| json!({"day": (day - Duration::days(1)).to_string(), "dead": d, "of": of, "pct": pct(d, of)})),
        "worst": worst.map(|(g, peak, low)| {
            let mut c = coin(g);
            c["from_sol"] = json!(round2(peak));
            c["to_sol"] = json!(round2(low));
            c
        }),
        "survivor": survivor.map(|(g, stage, sol)| {
            let mut c = coin(g);
            c["sol"] = json!(round2(sol));
            c["kept_pct"] = json!((sol / g.sol_start * 1000.0).round() / 10.0);
            c["stage"] = json!(stage);
            c
        }),
        "sol": sol.filter(|(o, c)| *o > 0.0 && *c > 0.0).map(|(o, c)| json!({
            "open": round2(o), "close": round2(c), "change_pct": ((c / o - 1.0) * 1000.0).round() / 10.0,
            "source": "jupiter"})),
        "research": research.map(|(round, title)| json!({"round": round, "title": crate::community::ask::clean(&title, 120)})),
        "definitions": {"dead": "the pool kept under 10% of the SOL it graduated with", "alive": "it kept at least 50%"},
    })
}

fn round2(x: f64) -> f64 {
    (x * 100.0).round() / 100.0
}

fn stage_words(stage: &str) -> &'static str {
    match stage {
        "15m" => "15-minute",
        "1h" => "1-hour",
        "6h" => "6-hour",
        "24h" => "24-hour",
        "3d" => "3-day",
        "7d" => "7-day",
        _ => "latest",
    }
}

fn coin_name(v: &Value) -> String {
    super::alerts::coin_words(v["symbol"].as_str(), v["pool"].as_str().unwrap_or(""))
}

fn pct_words(p: f64) -> String {
    format!("{}%", (p.round() as i64))
}

fn day_of(v: &Value) -> Option<NaiveDate> {
    v.as_str()
        .and_then(|s| NaiveDate::parse_from_str(s, "%Y-%m-%d").ok())
}

/// The brief's words, from its facts (code templates; every number is one
/// of the facts).
pub fn card(f: &Value, site: &str) -> BriefCard {
    let mut f = f.clone();
    crate::community::names::scrub_json(&mut f);
    let f = &f;
    let day = day_of(&f["day"]);
    let date = day.map_or_else(String::new, |d| d.format("%A %-d %B %Y").to_string());
    let n = f["graduates"].as_i64().unwrap_or(0);
    let mut tiles = vec![];
    match f["dead_1h"].as_object() {
        Some(d) => tiles.push((
            pct_words(d["pct"].as_f64().unwrap_or(0.0)),
            "dead within an hour".to_string(),
            format!(
                "{} of {} coins",
                group(d["dead"].as_f64().unwrap_or(0.0)),
                group(d["of"].as_f64().unwrap_or(0.0))
            ),
        )),
        None => tiles.push((
            "–".into(),
            "dead within an hour".into(),
            "no hour-old looks yet".into(),
        )),
    }
    match f["dead_24h"].as_object() {
        Some(d) => tiles.push((
            pct_words(d["pct"].as_f64().unwrap_or(0.0)),
            "dead at 24 hours".to_string(),
            format!(
                "{} of {} from {}",
                group(d["dead"].as_f64().unwrap_or(0.0)),
                group(d["of"].as_f64().unwrap_or(0.0)),
                day_of(&d["day"]).map_or_else(
                    || "the day before".into(),
                    |d| d.format("%-d %b").to_string()
                )
            ),
        )),
        None => tiles.push((
            "–".into(),
            "dead at 24 hours".into(),
            "no day-old looks yet".into(),
        )),
    }
    let mut rows = vec![];
    if let Some(w) = f["worst"].as_object().map(|_| &f["worst"]) {
        rows.push((
            "Worst emptied".to_string(),
            format!(
                "{}: its pool's SOL went from {} to {} within the hour.",
                coin_name(w),
                super::alerts::sol_words(w["from_sol"].as_f64().unwrap_or(0.0)),
                super::alerts::sol_words(w["to_sol"].as_f64().unwrap_or(0.0))
            ),
        ));
    }
    if let Some(s) = f["survivor"].as_object().map(|_| &f["survivor"]) {
        rows.push((
            "Biggest survivor".to_string(),
            format!(
                "{}: {} SOL in its pool at its {} look, {} of what it graduated with.",
                coin_name(s),
                super::alerts::sol_words(s["sol"].as_f64().unwrap_or(0.0)),
                stage_words(s["stage"].as_str().unwrap_or("")),
                pct_words(s["kept_pct"].as_f64().unwrap_or(0.0))
            ),
        ));
    }
    // The day's narratives, when there was enough to say.
    rows.extend(crate::community::narratives_viz::brief::row(f));
    if let Some(s) = f["sol"].as_object() {
        let ch = s["change_pct"].as_f64().unwrap_or(0.0);
        rows.push((
            "SOL over the day".to_string(),
            format!(
                "${:.2} → ${:.2} ({}{ch:.1}%), from Jupiter's quotes.",
                s["open"].as_f64().unwrap_or(0.0),
                s["close"].as_f64().unwrap_or(0.0),
                if ch > 0.0 { "+" } else { "" }
            ),
        ));
    }
    if let Some(r) = f["research"].as_object() {
        rows.push((
            "Researching".to_string(),
            r["title"].as_str().unwrap_or("").to_string(),
        ));
    }
    BriefCard {
        date,
        graduates: group(n as f64),
        tiles,
        rows,
        note: "Dead: the pool kept under 10% of the SOL it graduated with.".into(),
        site: site.to_string(),
    }
}

/// The brief's one-line summary (the page's description and the post).
pub fn summary(f: &Value) -> String {
    let mut f = f.clone();
    crate::community::names::scrub_json(&mut f);
    let f = &f;
    let n = f["graduates"].as_i64().unwrap_or(0);
    let mut s = format!(
        "{} coin{} graduated from pump.fun",
        group(n as f64),
        if n == 1 { "" } else { "s" }
    );
    if let Some(d) = f["dead_1h"].as_object() {
        s.push_str(&format!(
            "; {} were dead within an hour ({} of {})",
            pct_words(d["pct"].as_f64().unwrap_or(0.0)),
            group(d["dead"].as_f64().unwrap_or(0.0)),
            group(d["of"].as_f64().unwrap_or(0.0))
        ));
    }
    s.push('.');
    if let Some(w) = f["worst"].as_object().map(|_| &f["worst"]) {
        s.push_str(&format!(
            " Worst: {} {} → {} SOL.",
            coin_name(w),
            super::alerts::sol_words(w["from_sol"].as_f64().unwrap_or(0.0)),
            super::alerts::sol_words(w["to_sol"].as_f64().unwrap_or(0.0))
        ));
    }
    s
}

/// The day's title: "Brain Brief · 18 Dec 2026".
pub fn title(day: NaiveDate) -> String {
    format!("Brain Brief · {}", day.format("%-d %b %Y"))
}

/// Computes a day's facts from the database.
pub async fn gather(svc: &Service, day: NaiveDate) -> anyhow::Result<Value> {
    let pg = &svc.store.pg;
    let start = Utc.from_utc_datetime(&day.and_hms_opt(0, 0, 0).expect("midnight"));
    let end = start + Duration::days(1);
    let today = store::graduates_with_looks(pg, start, end).await?;
    let before = store::graduates_with_looks(pg, start - Duration::days(1), start).await?;
    let candles = mb_store::community_ask::sol_candles(pg, start, end, 3600).await?;
    let sol = match (candles.first(), candles.last()) {
        (Some(a), Some(b)) => Some((a.open, b.close)),
        _ => None,
    };
    let research = mb_store::community::mind_research(pg)
        .await?
        .map(|r| (r.round, r.title));
    let mut f = facts(day, &today, &before, sol, research);
    f["narratives"] = crate::community::narratives_viz::brief::gather(svc, day).await?;
    Ok(f)
}

/// Makes the brief for `day` if it hasn't been made (stored), then posts
/// it to each configured channel that has no post of it yet ([`post`]), so
/// a brief stored by a run that stopped before posting, or while posting
/// was off, is posted by a later run. True when this call made it.
pub async fn make(
    svc: &Service,
    c: &Community,
    day: NaiveDate,
    now: DateTime<Utc>,
) -> anyhow::Result<bool> {
    let pg = &svc.store.pg;
    let (facts, made) = match store::brief(pg, day).await? {
        Some(b) => (b.facts, false),
        None => {
            let f = gather(svc, day).await?;
            if store::put_brief(pg, day, &f, now).await? {
                c.social.forget_image(&format!("brief:{day}"));
                tracing::info!(day = %day, "community: the Brain Brief is made");
                (f, true)
            } else {
                // Stored at the same moment by another run: that one's.
                match store::brief(pg, day).await? {
                    Some(b) => (b.facts, false),
                    None => return Ok(false),
                }
            }
        }
    };
    post(svc, c, day, &facts, now).await?;
    Ok(made)
}

/// Posts a stored brief (the wide picture) to each configured channel that
/// has no post of it yet and room in its caps, when the owner has posting
/// on; `claim_post` keeps it to one post a channel. The picture is drawn
/// only when there is somewhere to post it: `None` when there wasn't
/// (posting off, no channel, every channel posted or full).
pub async fn post(
    svc: &Service,
    c: &Community,
    day: NaiveDate,
    facts: &Value,
    now: DateTime<Utc>,
) -> anyhow::Result<Option<Vec<super::post::Outcome>>> {
    let pg = &svc.store.pg;
    let ch = c.social.channels();
    if !ch.any() || !super::post::posting_on(svc).await {
        return Ok(None);
    }
    let had = store::posts_of(pg, "brief", &day.to_string()).await?;
    let mut due = false;
    for name in ch.names() {
        if had.iter().any(|p| p.channel == name) {
            continue;
        }
        let (hour, today) = store::channel_counts(pg, name, now).await?;
        if hour < super::post::PER_HOUR && today < super::post::PER_DAY {
            due = true;
        }
    }
    if !due {
        return Ok(None);
    }
    let b = card(facts, &super::site_host(c));
    let png = tokio::task::spawn_blocking(move || super::cards::brief_png(&b, true)).await??;
    let text = crate::community::narratives_viz::brief::caption(
        &format!("{}: {}", title(day), summary(facts)),
        facts,
        &format!("{}/brief/{day}", super::site_url(c)),
        super::post::MAX_POST,
    );
    Ok(Some(
        super::post::post_all(svc, &ch, "brief", &day.to_string(), &text, Some(&png), now).await,
    ))
}

/// The day whose brief is due at `now` (the day before, from 00:05 UTC).
pub fn due(now: DateTime<Utc>) -> Option<NaiveDate> {
    (now.hour() > 0 || now.minute() >= AT_MINUTE).then(|| now.date_naive() - Duration::days(1))
}

/// The brief's job: every minute, the day before's brief once it's due.
pub fn start(svc: &Service, c: &Arc<Community>) {
    let (svc, c) = (svc.clone(), c.clone());
    tokio::spawn(async move {
        tokio::time::sleep(std::time::Duration::from_secs(50)).await;
        let mut tick = tokio::time::interval(std::time::Duration::from_secs(60));
        tick.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
        loop {
            tick.tick().await;
            let now = c.now();
            if let Some(day) = due(now)
                && let Err(e) = make(&svc, &c, day, now).await
            {
                tracing::warn!(error = %e, "community: making the Brain Brief failed");
            }
        }
    });
}

/// A brief as the API serves it.
pub fn brief_json(b: &store::BriefRow, site: &str) -> Value {
    let card = card(&b.facts, site);
    json!({
        "day": b.day.to_string(),
        "made_at": b.made_at.timestamp_millis(),
        "facts": b.facts,
        "title": title(b.day),
        "summary": summary(&b.facts),
        "words": {
            "date": card.date, "graduates": card.graduates,
            "tiles": card.tiles.iter().map(|(a, b, c)| json!({"figure": a, "what": b, "of": c})).collect::<Vec<_>>(),
            "rows": card.rows.iter().map(|(a, b)| json!({"label": a, "text": b})).collect::<Vec<_>>(),
            "note": card.note,
        },
        "url": format!("/brief/{}", b.day),
        "image": format!("/brief/{}.png", b.day),
        "image_wide": format!("/brief/{}.png?size=wide", b.day),
    })
}

/// The day a date in a path names (`2026-12-18`, within the brain's years).
pub fn parse_day(s: &str) -> Option<NaiveDate> {
    let d = NaiveDate::parse_from_str(s, "%Y-%m-%d").ok()?;
    (2024..=2100).contains(&d.year()).then_some(d)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn g(pool: &str, symbol: &str, start: f64, looks: &[(&str, f64)]) -> GradLooks {
        GradLooks {
            pool: pool.into(),
            mint: format!("{pool}mint"),
            symbol: Some(symbol.into()),
            graduated_at: Utc.with_ymd_and_hms(2026, 12, 18, 3, 0, 0).unwrap(),
            sol_start: start,
            looks: json!(
                looks
                    .iter()
                    .map(|(s, sol)| json!({"stage": s, "sol": sol, "at": 0}))
                    .collect::<Vec<_>>()
            ),
        }
    }

    fn day() -> NaiveDate {
        NaiveDate::from_ymd_opt(2026, 12, 18).unwrap()
    }

    #[test]
    fn dead_and_alive_follow_the_looks() {
        let rug = g("p1", "USQR", 85.0, &[("15m", 5068.0), ("1h", 0.46)]);
        assert_eq!(alive_at(&rug, "15m"), Some(true));
        assert_eq!(alive_at(&rug, "1h"), Some(false));
        assert_eq!(
            alive_at(&rug, "24h"),
            Some(false),
            "dead earlier stays dead"
        );
        let fresh = g("p2", "NEW", 85.0, &[("15m", 90.0)]);
        assert_eq!(alive_at(&fresh, "1h"), None, "not looked at yet");
        // Seen again with 10% or more at that stage: alive then.
        let back = g("p3", "BACK", 85.0, &[("15m", 2.0), ("1h", 40.0)]);
        assert_eq!(alive_at(&back, "1h"), Some(true));
    }

    #[test]
    fn the_brief_s_facts_and_words() {
        let today = vec![
            g(
                "p1",
                "USQR",
                85.0,
                &[("15m", 5068.0), ("1h", 0.46), ("6h", 0.4)],
            ),
            g("p2", "SMOL", 85.0, &[("15m", 60.0), ("1h", 3.0)]),
            g(
                "p3",
                "KEPT",
                85.0,
                &[("15m", 120.0), ("1h", 300.0), ("6h", 412.0)],
            ),
            g("p4", "MEH", 85.0, &[("15m", 80.0), ("1h", 50.0)]),
            g("p5", "LATE", 85.0, &[("15m", 85.0)]),
        ];
        let before = vec![
            g("q1", "A", 85.0, &[("15m", 1.0)]),
            g(
                "q2",
                "B",
                85.0,
                &[("15m", 90.0), ("1h", 80.0), ("6h", 70.0), ("24h", 60.0)],
            ),
            g(
                "q3",
                "C",
                85.0,
                &[("15m", 90.0), ("1h", 80.0), ("6h", 70.0)],
            ),
        ];
        let f = facts(
            day(),
            &today,
            &before,
            Some((187.2, 191.05)),
            Some((41, "Do checked coins last longer?".into())),
        );
        assert_eq!(f["graduates"], 5);
        assert_eq!(f["dead_1h"], json!({"dead": 2, "of": 4, "pct": 50.0}));
        assert_eq!(
            f["dead_24h"],
            json!({"day": "2026-12-17", "dead": 1, "of": 2, "pct": 50.0})
        );
        assert_eq!(f["worst"]["symbol"], "USQR");
        assert_eq!(
            (
                f["worst"]["from_sol"].as_f64(),
                f["worst"]["to_sol"].as_f64()
            ),
            (Some(5068.0), Some(0.46))
        );
        assert_eq!(f["survivor"]["symbol"], "KEPT");
        assert_eq!(f["survivor"]["stage"], "6h");
        assert_eq!(f["survivor"]["kept_pct"], 484.7);
        assert_eq!(f["sol"]["change_pct"], 2.1);
        let c = card(&f, "pump-matrioshka.metavert.io");
        assert_eq!(c.date, "Friday 18 December 2026");
        assert_eq!(c.graduates, "5");
        assert_eq!(
            c.tiles[0],
            (
                "50%".into(),
                "dead within an hour".into(),
                "2 of 4 coins".into()
            )
        );
        assert_eq!(c.tiles[1].2, "1 of 2 from 17 Dec");
        assert_eq!(
            c.rows[0].1,
            "$USQR: its pool's SOL went from 5,068 to 0.46 within the hour."
        );
        assert_eq!(
            c.rows[1].1,
            "$KEPT: 412 SOL in its pool at its 6-hour look, 485% of what it graduated with."
        );
        assert_eq!(
            c.rows[2].1,
            "$187.20 → $191.05 (+2.1%), from Jupiter's quotes."
        );
        assert_eq!(c.rows[3].1, "Do checked coins last longer?");
        assert_eq!(
            summary(&f),
            "5 coins graduated from pump.fun; 50% were dead within an hour (2 of 4). Worst: $USQR 5,068 → 0.46 SOL."
        );
        // Every number in the words is one of the facts (as rounded), the
        // day, or a stage.
        fn all(v: &Value, out: &mut Vec<f64>) {
            match v {
                Value::Number(n) => out.extend(n.as_f64()),
                Value::Array(a) => a.iter().for_each(|x| all(x, out)),
                Value::Object(o) => o.values().for_each(|x| all(x, out)),
                _ => {}
            }
        }
        let mut known = vec![17.0, 18.0, 6.0, 24.0];
        all(&f, &mut known);
        let words = format!("{} {:?} {:?}", summary(&f), c.tiles, c.rows);
        for n in crate::community::ask::answer::numbers_in(&words) {
            assert!(
                known.iter().any(|k| (k - n.value).abs() <= 0.5),
                "{} is not one of the facts",
                n.text
            );
        }
    }

    #[test]
    fn a_quiet_day_still_has_a_brief() {
        let f = facts(day(), &[], &[], None, None);
        assert_eq!(f["graduates"], 0);
        assert!(f["dead_1h"].is_null() && f["worst"].is_null() && f["sol"].is_null());
        let c = card(&f, "x");
        assert_eq!(c.tiles[0].0, "–");
        assert!(c.rows.is_empty());
        assert_eq!(summary(&f), "0 coins graduated from pump.fun.");
    }

    #[test]
    fn the_brief_is_due_from_five_past_midnight() {
        let at = |h, m| Utc.with_ymd_and_hms(2026, 12, 19, h, m, 0).unwrap();
        assert_eq!(due(at(0, 4)), None);
        assert_eq!(due(at(0, 5)), Some(day()));
        assert_eq!(due(at(13, 0)), Some(day()));
        assert_eq!(parse_day("2026-12-18"), Some(day()));
        assert_eq!(parse_day("2026-13-01"), None);
        assert_eq!(parse_day("1999-01-01"), None);
        assert_eq!(parse_day("../etc"), None);
    }
}

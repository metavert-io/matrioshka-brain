use super::*;
use chrono::TimeZone;

fn t(d: u32, h: u32) -> DateTime<Utc> {
    Utc.with_ymd_and_hms(2026, 12, d, h, 0, 0).unwrap()
}

fn tag(slug: &str, kind: &str, parent: Option<&str>, status: &str) -> Tag {
    Tag {
        slug: slug.into(),
        kind: kind.into(),
        label: slug.replace('-', " "),
        description: String::new(),
        aliases: vec![],
        parent: parent.map(String::from),
        status: status.into(),
        merged_into: None,
        color: Some("#ec4899".into()),
        sort: 1,
        proposed_by: "seed".into(),
        created_at: t(1, 0),
        updated_at: t(1, 0),
    }
}

fn window(slug: &str, people: i32, buyers: i32) -> WindowStats {
    WindowStats {
        slug: slug.into(),
        participation: people,
        buyers,
        creators: people - buyers,
        coins: 3,
        graduations: 2,
        ..Default::default()
    }
}

fn order(slug: &str, lead: Option<f64>, pump_at: DateTime<Utc>) -> Order {
    Order {
        slug: slug.into(),
        at: t(20, 12),
        culture_at: lead.map(|l| pump_at - Duration::minutes((l * 60.0) as i64)),
        culture_source: lead.map(|_| "wikipedia".into()),
        culture_title: lead.map(|_| "A title from outside".into()),
        culture_url: None,
        pump_at: Some(pump_at),
        pump_mint: Some("mint".into()),
        lead_hours: lead,
        words: String::new(),
    }
}

fn heat(rows: &[(&str, &str, u32)]) -> HashMap<String, BTreeMap<String, BTreeSet<NaiveDate>>> {
    let reads: Vec<(String, String, NaiveDate)> = rows
        .iter()
        .map(|(s, src, d)| (s.to_string(), src.to_string(), t(*d, 0).date_naive()))
        .collect();
    source_days(&reads, &[], t(1, 0))
}

#[test]
fn the_parts_and_the_score_follow_the_formula() {
    // Culture: source-days per day, at most 1.
    assert_eq!(culture_part(0, 7), 0.0);
    assert!((culture_part(5, 7) - 5.0 / 7.0).abs() < 1e-9);
    assert_eq!(culture_part(30, 7), 1.0);
    // Pump: log10(1 + people) ÷ 3, the steps the page names.
    assert_eq!(round2(pump_part(1)), 0.1);
    assert_eq!(round2(pump_part(10)), 0.35);
    assert_eq!(round2(pump_part(100)), 0.67);
    assert_eq!(pump_part(1000), 1.0);
    assert_eq!(pump_part(50_000), 1.0);
    assert_eq!(pump_part(0), 0.0);
    // Timing: 0.5 to 1 by how far culture came first (48 hours: all of it).
    assert_eq!(timing_part(Some(First::Culture), Some(48.0)), 1.0);
    assert_eq!(timing_part(Some(First::Culture), Some(100.0)), 1.0);
    assert_eq!(timing_part(Some(First::Culture), Some(24.0)), 0.75);
    for f in [
        First::Pump,
        First::Together,
        First::NotKnown,
        First::NoSignal,
    ] {
        assert_eq!(timing_part(Some(f), Some(-30.0)), 0.5, "{f:?}");
    }
    assert_eq!(timing_part(None, None), 0.5);
    // 100 × √(culture × Pump) × timing.
    let p = parts(7, 7, 999, Some(First::Culture), Some(48.0));
    assert_eq!(score(&p), 100);
    let p = parts(5, 7, 100, Some(First::Culture), Some(24.0));
    let want = 100.0 * ((5.0 / 7.0) * (101f64.log10() / 3.0)).sqrt() * 0.75;
    assert_eq!(score(&p), want.round() as i64);
    assert_eq!(score(&p), 52);
    // No culture, or no people: nothing to match.
    assert_eq!(
        score(&parts(0, 7, 5000, Some(First::Culture), Some(48.0))),
        0
    );
    assert_eq!(score(&parts(7, 7, 0, None, None)), 0);
    // The formula says the same numbers.
    for w in [
        "100 × √(culture × Pump) × timing",
        "1,000 or more 1",
        "48 hours",
        "0.5",
    ] {
        assert!(FORMULA.contains(w), "{w}");
        assert!(FORMULA_SHORT.contains(w.split(' ').next().unwrap()), "{w}");
    }
    assert!(FORMULA_SHORT.chars().count() <= 600);
}

#[test]
fn which_came_first_is_as_the_radar_saw_it() {
    let since = Some(t(10, 0));
    assert_eq!(first_of(Some(30.0), Some(t(15, 0)), since), First::Culture);
    assert_eq!(first_of(Some(-2.0), Some(t(15, 0)), since), First::Pump);
    assert_eq!(first_of(Some(0.4), Some(t(15, 0)), since), First::Together);
    assert_eq!(first_of(None, Some(t(15, 0)), since), First::NoSignal);
    // TM-80: a first coin from before the radar read anything is never
    // "Pump first", whatever the hours say.
    assert_eq!(
        first_of(Some(-200.0), Some(t(5, 0)), since),
        First::NotKnown
    );
    assert_eq!(first_of(Some(-2.0), Some(t(15, 0)), None), First::NotKnown);
    assert_eq!(
        first_words(Some(First::Culture), Some(54.0), Some("wikipedia"), since),
        "Culture first by 54 hours, as the radar saw it (Wikipedia)."
    );
    assert_eq!(
        first_words(Some(First::Pump), Some(-100.0), None, since),
        "Pump first by 4 days, as the radar saw it."
    );
    assert_eq!(
        first_words(Some(First::NotKnown), None, None, since),
        "Isn't known: its first coin with real trading came before the radar started reading on Dec 10."
    );
    assert!(first_words(None, None, None, since).starts_with("Not worked out yet"));
}

#[test]
fn strengths_and_records_in_words() {
    assert_eq!(
        strength_words(Some(1_240_000.0), "views").as_deref(),
        Some("1,240,000 views")
    );
    assert_eq!(
        strength_words(Some(500_000.0), "searches").as_deref(),
        Some("500,000+ searches")
    );
    assert_eq!(
        strength_words(Some(52_000.4), "usd_24h").as_deref(),
        Some("$52,000 traded in 24 hours")
    );
    assert_eq!(
        strength_words(Some(3.0), "place").as_deref(),
        Some("#3 trending")
    );
    assert_eq!(
        strength_words(Some(12.0), "news_articles").as_deref(),
        Some("12 news articles")
    );
    assert_eq!(strength_words(None, "views"), None);
    assert_eq!(strength_words(Some(f64::NAN), "views"), None);
    // TM-80: too few to say under 5, counts only under 20, a rate from 20.
    assert_eq!(record_words(0, 0), "nothing judged yet");
    assert_eq!(record_words(3, 4), "too few to say yet (4 judged)");
    assert_eq!(record_words(4, 5), "came first 4 of 5 times");
    assert_eq!(record_words(15, 19), "came first 15 of 19 times");
    assert!(!record_words(15, 19).contains('%'));
    assert_eq!(record_words(9, 20), "came first 9 of 20 times (45%)");
    assert_eq!(record_pct(15, 19), None);
    assert_eq!(record_pct(9, 20), Some(45));
    let recs = records(&json!([
        {"source": "wikipedia", "tries": 7, "hits": 4, "waiting": 1},
        {"source": "google_trends", "tries": 25, "hits": 30},
        {"source": "made-up", "tries": 99, "hits": 1},
    ]));
    assert_eq!(recs.len(), 2, "unknown sources are dropped");
    assert_eq!(recs[0]["pct"], Value::Null);
    assert_eq!(recs[0]["words"], "came first 4 of 7 times");
    assert_eq!(recs[1]["hits"], 25, "hits never exceed tries");
    assert_eq!(recs[1]["pct"], 100);
}

#[test]
fn source_days_count_each_source_once_a_day_with_series_rises() {
    let reads = vec![
        (
            "pope".to_string(),
            "google_trends".to_string(),
            t(15, 0).date_naive(),
        ),
        (
            "pope".to_string(),
            "google_trends".to_string(),
            t(16, 0).date_naive(),
        ),
        (
            "pope".to_string(),
            "wikipedia".to_string(),
            t(16, 0).date_naive(),
        ),
    ];
    // Wikipedia's views: a flat base, then a rise on the 16th (the same day
    // its list held the article: still one source-day) and the 18th
    // staying up (the same rise).
    let series: Vec<SeriesPoint> = [
        (9, 100.0),
        (10, 100.0),
        (11, 100.0),
        (12, 100.0),
        (16, 5000.0),
        (18, 6000.0),
    ]
    .iter()
    .map(|(d, v)| SeriesPoint {
        slug: "pope".into(),
        source: "wikipedia".into(),
        at: t(*d, 0),
        value: *v,
        unit: "views".into(),
        span_s: 86_400,
        title: "Pope".into(),
        url: None,
        evidence: None,
    })
    .collect();
    let h = source_days(&reads, &series, t(13, 0));
    let pope = &h["pope"];
    assert_eq!(pope["google_trends"].len(), 2);
    assert_eq!(pope["wikipedia"].len(), 1);
    // A rise before the window doesn't count.
    let h = source_days(&[], &series, t(17, 0));
    assert!(!h.contains_key("pope"));
}

#[test]
fn only_narratives_with_real_buyers_are_compared() {
    let tags = vec![
        tag("people", "big", None, "active"),
        tag("pope-leo", "culture", Some("people"), "active"),
        tag("hat-cat", "culture", Some("people"), "active"),
        tag("ghost", "culture", Some("people"), "active"),
        tag("waiting", "culture", Some("people"), "pending"),
        tag("quiet", "culture", Some("people"), "active"),
    ];
    let windows = vec![
        window("people", 900, 800),
        window("pope-leo", 140, 120),
        window("hat-cat", 30, 25),
        // Hot in culture, coins but no real buyers: the held-back corner.
        window("ghost", 4, 0),
        // A model-made tag waiting for review (TM-68).
        window("waiting", 400, 380),
        // Real buyers, never linked to culture: scored 0, no dot.
        window("quiet", 50, 40),
    ];
    let h = heat(&[
        ("pope-leo", "wikipedia", 15),
        ("pope-leo", "wikipedia", 16),
        ("pope-leo", "google_trends", 16),
        ("hat-cat", "bluesky", 17),
        ("ghost", "google_trends", 15),
        ("ghost", "google_trends", 16),
        ("ghost", "wikipedia", 16),
        ("ghost", "bluesky", 17),
        ("waiting", "google_trends", 17),
    ]);
    let linked: HashSet<String> = ["pope-leo", "hat-cat", "ghost", "waiting"]
        .iter()
        .map(|s| s.to_string())
        .collect();
    let orders: HashMap<String, Order> = [
        (
            "pope-leo".to_string(),
            order("pope-leo", Some(30.0), t(16, 6)),
        ),
        (
            "hat-cat".to_string(),
            order("hat-cat", Some(-5.0), t(17, 0)),
        ),
    ]
    .into_iter()
    .collect();
    let d = assemble(
        7,
        t(20, 12),
        Some(t(10, 0)),
        &tags,
        &windows,
        &h,
        &linked,
        &orders,
    );
    let slugs: Vec<&str> = d.narratives.iter().map(|n| n.tag.slug.as_str()).collect();
    assert_eq!(slugs, vec!["pope-leo", "hat-cat", "quiet"]);
    assert!(d.get("ghost").is_none(), "no real buyers: never compared");
    assert!(d.get("waiting").is_none(), "a pending tag never shows");
    assert!(d.get("people").is_none(), "big narratives get no score");
    let pope = d.get("pope-leo").unwrap();
    assert_eq!(pope.heat, 3);
    assert_eq!(pope.first, Some(First::Culture));
    assert_eq!(pope.parts.timing, 0.5 + 0.5 * 30.0 / 48.0);
    assert!(pope.score > d.get("hat-cat").unwrap().score);
    let quiet = d.get("quiet").unwrap();
    assert!(!quiet.linked);
    assert_eq!(quiet.score, 0);
    assert_eq!(d.plotted().count(), 2);
    // Too few dots to split.
    assert_eq!(d.split, None);
    assert!(d.narratives.iter().all(|n| n.quadrant.is_none()));
    let j = match_json(pope);
    assert_eq!(j["score"], pope.score);
    assert_eq!(j["first"], "culture");
    assert_eq!(j["parts"]["culture"], 0.43);
}

#[test]
fn quadrants_split_at_the_medians_and_leave_the_held_back_corner_unlabelled() {
    let split = Some((3.0, 100.0));
    assert_eq!(quadrant(5, 200, split), Some("both_hot"));
    assert_eq!(quadrant(1, 200, split), Some("pump_alone"));
    assert_eq!(quadrant(0, 50, split), Some("fading"));
    assert_eq!(
        quadrant(5, 50, split),
        None,
        "hot in culture, quiet on Pump: no label"
    );
    assert_eq!(quadrant(5, 200, None), None);
    // Culture at 0 is never hot, whatever the median.
    assert_eq!(quadrant(0, 200, Some((0.0, 100.0))), Some("pump_alone"));
    assert_eq!(median(&[]), 0.0);
    assert_eq!(median(&[3.0, 1.0, 2.0]), 2.0);
    assert_eq!(median(&[4.0, 1.0, 2.0, 3.0]), 2.5);
    assert_eq!(quadrant_words("pump_alone"), Some("Pump alone"));
    for (_, w) in QUADRANTS {
        assert!(!w.contains("tip") && !w.contains("buy"));
    }

    let tags: Vec<Tag> = std::iter::once(tag("people", "big", None, "active"))
        .chain(
            ["a", "b", "c", "d"]
                .iter()
                .map(|s| tag(s, "culture", Some("people"), "active")),
        )
        .collect();
    let windows = vec![
        window("a", 500, 400),
        window("b", 400, 300),
        window("c", 20, 10),
        window("d", 10, 5),
    ];
    let h = heat(&[
        ("a", "wikipedia", 15),
        ("a", "wikipedia", 16),
        ("a", "bluesky", 16),
        ("c", "wikipedia", 15),
        ("c", "bluesky", 15),
        ("c", "google_trends", 16),
        ("c", "kalshi", 17),
        ("d", "bluesky", 15),
    ]);
    let linked: HashSet<String> = ["b"].iter().map(|s| s.to_string()).collect();
    let d = assemble(
        7,
        t(20, 12),
        Some(t(10, 0)),
        &tags,
        &windows,
        &h,
        &linked,
        &HashMap::new(),
    );
    assert_eq!(d.plotted().count(), 4);
    assert_eq!(d.split, Some((2.0, 210.0)));
    let q = |s: &str| d.get(s).unwrap().quadrant;
    assert_eq!(q("a"), Some("both_hot"));
    assert_eq!(q("b"), Some("pump_alone"));
    assert_eq!(q("c"), None);
    assert_eq!(q("d"), Some("fading"));
}

#[test]
fn the_ranking_gains_culture_match_from_its_own_numbers() {
    let v = json!({"days": 7, "narratives": [
        {"tag": {"slug": "pope-leo"}, "participation": 140, "buyers": 120, "creators": 20, "graduations": 3, "coins": 4},
        {"tag": {"slug": "ghost"}, "participation": 4, "buyers": 0},
        {"tag": {}},
    ]});
    let w = windows_of(&v);
    assert_eq!(w.len(), 2);
    assert_eq!(
        (w[0].participation, w[0].buyers, w[0].graduations),
        (140, 120, 3)
    );
    assert_eq!(w[1].buyers, 0);
}

#[test]
fn by_big_narrative_the_same_rules_hold_and_other_stays_out() {
    let tags = vec![
        tag("sports", "big", None, "active"),
        tag("gaming", "big", None, "active"),
        tag("politics", "big", None, "active"),
        tag("other", "big", None, "active"),
        tag("draft-big", "big", None, "pending"),
        tag("hat-cat", "culture", Some("gaming"), "active"),
    ];
    let windows = vec![
        window("sports", 900, 800),
        window("gaming", 300, 250),
        // The held-back corner: hot in culture, no coins with real buyers.
        window("politics", 12, 0),
        window("other", 500, 400),
        window("draft-big", 400, 300),
        window("hat-cat", 200, 150),
    ];
    let h = heat(&[
        ("sports", "polymarket", 15),
        ("sports", "kalshi", 15),
        ("sports", "polymarket", 16),
        ("gaming", "twitch", 17),
        ("politics", "google_trends", 15),
        ("politics", "bluesky", 16),
        ("other", "youtube", 16),
        ("draft-big", "youtube", 16),
    ]);
    let d = assemble_at(
        Layer::Big,
        7,
        t(20, 12),
        Some(t(10, 0)),
        &tags,
        &windows,
        &h,
        &HashSet::new(),
        &HashMap::new(),
    );
    assert_eq!(d.layer, Layer::Big);
    let slugs: Vec<&str> = d.plotted().map(|n| n.tag.slug.as_str()).collect();
    assert_eq!(slugs, vec!["sports", "gaming"]);
    assert!(
        d.get("politics").is_none(),
        "no real buyers: never compared"
    );
    assert!(d.get("other").is_none(), "Other is no narrative to match");
    assert!(d.get("draft-big").is_none(), "a pending tag never shows");
    assert!(
        d.get("hat-cat").is_none(),
        "cultural tags aren't this level"
    );
    let sports = d.get("sports").unwrap();
    assert_eq!(sports.heat, 3);
    assert!(sports.big.is_none(), "a big narrative is its own");
    // Which came first not worked out (no first coin): timing at its floor.
    assert_eq!(sports.parts.timing, 0.5);
    assert_eq!(
        sports.score,
        score(&parts(3, 7, 900, None, None)),
        "the same formula"
    );
    // The page carries a big narrative as its own big narrative (colour, filter).
    assert_eq!(big_of(sports, Layer::Big).unwrap()["slug"], "sports");
    assert_eq!(big_of(sports, Layer::Culture), None);
    // The cultural level is unchanged by it.
    let c = assemble(
        7,
        t(20, 12),
        Some(t(10, 0)),
        &tags,
        &windows,
        &heat(&[("hat-cat", "wikipedia", 15)]),
        &HashSet::new(),
        &HashMap::new(),
    );
    assert_eq!(c.layer, Layer::Culture);
    assert_eq!(
        c.plotted().map(|n| n.tag.slug.as_str()).collect::<Vec<_>>(),
        vec!["hat-cat"]
    );
    assert!(compared_at(
        Layer::Big,
        &tag("sports", "big", None, "active")
    ));
    assert!(!compared_at(
        Layer::Big,
        &tag("other", "big", None, "active")
    ));
    assert!(!compared_at(
        Layer::Culture,
        &tag("x", "culture", Some("sports"), "pending")
    ));
}

#[test]
fn the_big_level_says_its_real_reason() {
    use super::big::Reason;
    // No cultural tag active (all pending): they wait for review.
    let pending = [
        tag("sports", "big", None, "active"),
        tag("x", "culture", Some("sports"), "pending"),
    ];
    assert_eq!(Reason::of(&pending), Reason::Pending);
    assert_eq!(Reason::of(&pending[..1]), Reason::Pending);
    assert_eq!(Reason::Pending.key(), "pending");
    assert!(
        Reason::Pending
            .words()
            .starts_with("By big narrative until cultural narratives are reviewed:")
    );
    // Active cultural tags, none comparable in these days: never "reviewed".
    let active = [
        tag("sports", "big", None, "active"),
        tag("x", "culture", Some("sports"), "active"),
    ];
    assert_eq!(Reason::of(&active), Reason::NoneComparable);
    assert_eq!(Reason::NoneComparable.key(), "none_comparable");
    let w = Reason::NoneComparable.words();
    assert!(
        w.starts_with("By big narrative until a cultural narrative can be compared: none yet had both a trend the radar linked to it and coins with real buyers in these days"),
        "{w}"
    );
    assert!(!w.contains("review"), "{w}");
    // The formula holds for both.
    assert!(!super::big::FORMULA.contains("review"));
    assert!(super::big::FORMULA_SHORT.chars().count() <= 600);
}

#[test]
fn which_came_first_for_a_big_narrative_is_not_known_before_the_radar() {
    // Its first coin came before the radar started reading: TM-80.
    let o = crate::community::culture::leads::order(
        "sports",
        &[],
        Some(("mint", t(5, 0))),
        Some(t(10, 0)),
        t(20, 12),
    )
    .unwrap();
    assert_eq!(first_of_order(&o, Some(t(10, 0))), First::NotKnown);
    assert_eq!(timing_part(Some(First::NotKnown), o.lead_hours), 0.5);
}

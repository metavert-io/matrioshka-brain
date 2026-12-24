//! The pictures: a shared answer's card (1200×630, for X's and Telegram's
//! link previews) and the daily Brain Brief (1200×1200 and 1200×675), drawn
//! with [`render`]. Every word and number comes from code: the share's
//! frozen snapshot (its question, its answer's first line or headline
//! number, its first chart) or the brief's facts. Nothing here reads the
//! database, the network or the clock.

use serde_json::Value;

use super::render::{self, Anchor, Svg, Weight, drawable, fit, ink, wrap};

/// A share card's size.
pub const SHARE_W: u32 = 1200;
pub const SHARE_H: u32 = 630;
/// The Brain Brief's sizes: square, and wide (16:9).
pub const BRIEF_SQUARE: (u32, u32) = (1200, 1200);
pub const BRIEF_WIDE: (u32, u32) = (1200, 675);

/// What a share card shows.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ShareCard {
    pub question: String,
    /// The answer's headline number as written ("62%"), when it has one.
    pub number: Option<String>,
    /// The answer's first line.
    pub line: String,
    /// The answer's first chart (as checked by the server), if any.
    pub chart: Option<Value>,
    /// "19 Dec 2026"
    pub date: String,
    /// The site's host, shown at the foot.
    pub site: String,
    /// Who the answer's data came from (`coingecko`, `solana`, `jupiter`:
    /// the snapshot's sources), credited beside the chart.
    pub sources: Vec<String>,
    /// The line at the top (`None`: "Matrioshka · Ask the Brain"; a strategy
    /// lab share says it is one).
    pub kicker: Option<String>,
    /// The answer's narrative tags (label, colour), big narrative first:
    /// small chips beside the date (`narratives_ui`).
    pub tags: Vec<(String, String)>,
}

/// The credit line for a card's data sources, as the web app words them
/// (`components/ui.tsx`): `None` when there are none it knows.
pub fn credit_words(sources: &[String]) -> Option<String> {
    let words: Vec<&str> = ["coingecko", "solana", "jupiter", "github"]
        .iter()
        .filter(|k| sources.iter().any(|s| s == *k))
        .map(|k| match *k {
            "coingecko" => "Data from CoinGecko / GeckoTerminal",
            "solana" => "Solana mainnet",
            "github" => "Code facts from GitHub",
            _ => "Prices from Jupiter",
        })
        .collect();
    (!words.is_empty()).then(|| words.join(" · "))
}

fn header(s: &mut Svg, kicker: &str, right: &str) {
    s.mark(60.0, 40.0, 48.0, ink::TEXT);
    s.kicker(122.0, 73.0, 20.0, ink::GOLD, kicker);
    let w = s.w as f32;
    s.text(
        w - 64.0,
        73.0,
        22.0,
        Weight::Regular,
        ink::MUTED,
        Anchor::End,
        &drawable(right, 40),
    );
}

fn footer(s: &mut Svg, site: &str, note: &str) {
    let (w, h) = (s.w as f32, s.h as f32);
    s.line(64.0, h - 74.0, w - 64.0, h - 74.0, ink::LINE, 2.0);
    s.text(
        64.0,
        h - 34.0,
        22.0,
        Weight::SemiBold,
        ink::MUTED,
        Anchor::Start,
        &drawable(site, 60),
    );
    s.text(
        w - 64.0,
        h - 34.0,
        20.0,
        Weight::Regular,
        ink::FAINT,
        Anchor::End,
        note,
    );
}

/// The SVG of a share card.
pub fn share_svg(c: &ShareCard) -> String {
    let mut s = Svg::new(SHARE_W, SHARE_H, ink::BG);
    let kicker = c.kicker.as_deref().unwrap_or("Matrioshka · Ask the Brain");
    header(&mut s, kicker, &c.date);
    tag_chips(&mut s, &c.tags, kicker, &c.date);
    let chart = c.chart.as_ref().filter(|v| drawable_chart(v));
    let col = if chart.is_some() { 548.0 } else { 1072.0 };
    let q = drawable(&c.question, 300);
    let mut y = 150.0;
    if !q.is_empty() {
        for l in wrap(&format!("“{q}”"), 36.0, Weight::SemiBold, col, 3) {
            s.text(
                64.0,
                y,
                36.0,
                Weight::SemiBold,
                ink::TEXT,
                Anchor::Start,
                &l,
            );
            y += 46.0;
        }
        y += 24.0;
    }
    let line = drawable(&c.line, 400);
    match c
        .number
        .as_deref()
        .map(|n| drawable(n, 24))
        .filter(|n| !n.is_empty())
    {
        Some(n) => {
            y += 66.0;
            let n = fit(&n, 88.0, Weight::Bold, col);
            s.text(64.0, y, 88.0, Weight::Bold, ink::GOLD, Anchor::Start, &n);
            y += 50.0;
            let room = (((SHARE_H as f32 - 110.0) - y) / 38.0).floor().max(1.0) as usize;
            for l in wrap(&line, 28.0, Weight::Regular, col, room.min(3)) {
                s.text(
                    64.0,
                    y,
                    28.0,
                    Weight::Regular,
                    ink::MUTED,
                    Anchor::Start,
                    &l,
                );
                y += 38.0;
            }
        }
        None => {
            y += 10.0;
            let room = (((SHARE_H as f32 - 110.0) - y) / 42.0).floor().max(1.0) as usize;
            for l in wrap(&line, 32.0, Weight::Regular, col, room.min(5)) {
                s.text(64.0, y, 32.0, Weight::Regular, ink::TEXT, Anchor::Start, &l);
                y += 42.0;
            }
        }
    }
    if let Some(ch) = chart {
        s.rect(648.0, 122.0, 488.0, 394.0, ink::PANEL, 16.0);
        draw_chart(&mut s, ch, 672.0, 140.0, 440.0, 360.0);
    }
    // Who the data came from, under the chart (or the words without one).
    if let Some(credit) = credit_words(&c.sources) {
        let (x, w) = if chart.is_some() {
            (648.0, 488.0)
        } else {
            (64.0, 1072.0)
        };
        s.text(
            x,
            540.0,
            16.0,
            Weight::Regular,
            ink::FAINT,
            Anchor::Start,
            &fit(&credit, 16.0, Weight::Regular, w),
        );
    }
    footer(
        &mut s,
        &c.site,
        "Facts from what the brain read · not advice",
    );
    s.finish()
}

/// The narrative tags as quiet chips in the header, between the kicker and
/// the date, right-aligned to the date: a dot in the tag's colour (its big
/// narrative's), the label, a hairline border in the colour. Chips that
/// don't fit are left out from the last (the big narrative stays).
fn tag_chips(s: &mut Svg, tags: &[(String, String)], kicker: &str, date: &str) {
    const SIZE: f32 = 18.0;
    const H: f32 = 32.0;
    const GAP: f32 = 10.0;
    let w = s.w as f32;
    let left = 122.0
        + render::width(&kicker.to_uppercase(), 20.0, Weight::SemiBold)
        + kicker.chars().count() as f32 * 20.0 * 0.18
        + 28.0;
    let right = w - 64.0 - render::width(&drawable(date, 40), 22.0, Weight::Regular) - 24.0;
    let chips: Vec<(String, String, f32)> = tags
        .iter()
        .take(2)
        .filter_map(|(label, color)| {
            let l = fit(&drawable(label, 24), SIZE, Weight::SemiBold, 240.0);
            let ok = color.len() == 7
                && color.starts_with('#')
                && color[1..].chars().all(|c| c.is_ascii_hexdigit());
            let color = if ok {
                color.to_lowercase()
            } else {
                ink::MUTED.to_string()
            };
            (!l.is_empty()).then(|| {
                let cw = render::width(&l, SIZE, Weight::SemiBold) + 44.0;
                (l, color, cw)
            })
        })
        .collect();
    let mut n = chips.len();
    while n > 0 && chips[..n].iter().map(|c| c.2 + GAP).sum::<f32>() - GAP > right - left {
        n -= 1;
    }
    let mut x = right - (chips[..n].iter().map(|c| c.2 + GAP).sum::<f32>() - GAP);
    for (label, color, cw) in &chips[..n] {
        let y = 73.0 - 22.0;
        s.rect(x, y, *cw, H, ink::PANEL, H / 2.0);
        s.raw(&format!(
            r#"<rect x="{x:.1}" y="{y:.1}" width="{cw:.1}" height="{H:.1}" rx="{:.1}" fill="none" stroke="{}" stroke-opacity="0.55" stroke-width="1.5"/>"#,
            H / 2.0,
            render::esc(color)
        ));
        s.circle(x + 16.0, y + H / 2.0, 5.0, color);
        s.text(
            x + 28.0,
            73.0 - 3.0,
            SIZE,
            Weight::SemiBold,
            ink::TEXT,
            Anchor::Start,
            label,
        );
        x += cw + GAP;
    }
}

/// A share card as PNG.
pub fn share_png(c: &ShareCard) -> anyhow::Result<Vec<u8>> {
    render::png(&share_svg(c))
}

// ---- charts ----

fn num(v: &Value) -> Option<f64> {
    v.as_f64().filter(|x| x.is_finite())
}

fn key(v: &Value, k: &str) -> Option<String> {
    v[k].as_str().map(String::from)
}

/// Whether a chart is one the card can draw (a known type with at least two
/// points).
pub fn drawable_chart(v: &Value) -> bool {
    let n = v["data"].as_array().map_or(0, |a| a.len());
    matches!(
        v["type"].as_str(),
        Some("bar" | "line" | "area" | "candle" | "donut" | "scatter" | "heatmap")
    ) && n >= 2
}

/// A number for an axis or label, by the chart's unit.
pub fn short_number(x: f64, unit: Option<&str>) -> String {
    let a = x.abs();
    let body = if a >= 1e9 {
        format!("{:.1}B", x / 1e9)
    } else if a >= 1e6 {
        format!("{:.1}M", x / 1e6)
    } else if a >= 1e4 {
        format!("{:.1}k", x / 1e3)
    } else if a >= 100.0 || a == 0.0 {
        group(x.round())
    } else if a >= 1.0 {
        trim(format!("{x:.2}"))
    } else {
        // Small values keep two significant digits.
        let digits = (-a.log10()).ceil() as usize + 1;
        trim(format!("{x:.digits$}"))
    };
    match unit {
        Some("usd") => {
            if x < 0.0 {
                format!("-${}", body.trim_start_matches('-'))
            } else {
                format!("${body}")
            }
        }
        Some("pct") => format!("{body}%"),
        Some("sol") => format!("{body} SOL"),
        _ => body,
    }
}

fn trim(s: String) -> String {
    if s.contains('.') {
        s.trim_end_matches('0').trim_end_matches('.').to_string()
    } else {
        s
    }
}

/// 5066 → "5,066".
pub fn group(x: f64) -> String {
    let neg = x < 0.0;
    let digits = format!("{}", x.abs().round() as u64);
    let mut out = String::new();
    for (i, c) in digits.chars().enumerate() {
        if i > 0 && (digits.len() - i) % 3 == 0 {
            out.push(',');
        }
        out.push(c);
    }
    if neg { format!("-{out}") } else { out }
}

/// Draws `ch` in the box (x, y, w, h): its title, the marks, and a legend
/// at the foot for two or more series.
pub fn draw_chart(s: &mut Svg, ch: &Value, x: f32, y: f32, w: f32, h: f32) {
    let title = drawable(ch["title"].as_str().unwrap_or(""), 80);
    let mut top = y;
    if !title.is_empty() {
        s.text(
            x,
            y + 22.0,
            22.0,
            Weight::SemiBold,
            ink::TEXT,
            Anchor::Start,
            &fit(&title, 22.0, Weight::SemiBold, w),
        );
        top += 44.0;
    }
    let unit = ch["unit"].as_str();
    let data = ch["data"].as_array().cloned().unwrap_or_default();
    let series = series_of(ch);
    let kind = ch["type"].as_str().unwrap_or("");
    let keyed = matches!(kind, "bar" | "line" | "area") && series.len() >= 2;
    let bottom = if keyed { y + h - 30.0 } else { y + h };
    let area = (x, top, w, bottom - top);
    match kind {
        "bar" => bars(s, ch, &data, unit, area),
        "line" | "area" => lines(s, ch, &data, unit, area, kind == "area"),
        "candle" => candles(s, &data, unit, area),
        "donut" => donut(s, ch, &data, area),
        "scatter" => scatter(s, ch, &data, area),
        "heatmap" => heatmap(s, ch, &data, area),
        _ => {}
    }
    if keyed {
        legend(s, &series, (x, y + h - 4.0, w));
    }
}

/// The series a bar or line chart draws: (field, label), at most four.
fn series_of(ch: &Value) -> Vec<(String, String)> {
    ch["series"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|s| {
            let k = s["key"].as_str()?.to_string();
            let l = s["label"].as_str().unwrap_or(&k).to_string();
            Some((k, l))
        })
        .take(4)
        .collect()
}

fn range(vals: impl Iterator<Item = f64>, zero: bool) -> Option<(f64, f64)> {
    let (mut lo, mut hi) = (f64::INFINITY, f64::NEG_INFINITY);
    for v in vals {
        lo = lo.min(v);
        hi = hi.max(v);
    }
    if !lo.is_finite() {
        return None;
    }
    if zero {
        lo = lo.min(0.0);
        hi = hi.max(0.0);
    }
    if hi - lo < 1e-12 {
        hi = lo + 1.0;
    }
    Some((lo, hi))
}

/// The value axis: its top and bottom values at the left edge, a faint line
/// at each; the plot's area to the right.
fn axis(
    s: &mut Svg,
    (x, y, w, h): (f32, f32, f32, f32),
    lo: f64,
    hi: f64,
    unit: Option<&str>,
) -> (f32, f32, f32, f32) {
    let hi_t = short_number(hi, unit);
    let lo_t = short_number(lo, unit);
    let lw = render::width(&hi_t, 16.0, Weight::Regular).max(render::width(
        &lo_t,
        16.0,
        Weight::Regular,
    )) + 10.0;
    let px = x + lw;
    let pw = (w - lw).max(10.0);
    let ph = (h - 30.0).max(10.0);
    s.text(
        x,
        y + 12.0,
        16.0,
        Weight::Regular,
        ink::MUTED,
        Anchor::Start,
        &hi_t,
    );
    s.text(
        x,
        y + ph,
        16.0,
        Weight::Regular,
        ink::MUTED,
        Anchor::Start,
        &lo_t,
    );
    s.line(px, y + 6.0, px + pw, y + 6.0, ink::LINE, 1.0);
    s.line(px, y + ph, px + pw, y + ph, ink::LINE, 1.0);
    (px, y + 6.0, pw, ph - 6.0)
}

fn scale(v: f64, lo: f64, hi: f64, top: f32, h: f32) -> f32 {
    top + h - ((v - lo) / (hi - lo)) as f32 * h
}

fn bars(s: &mut Svg, ch: &Value, data: &[Value], unit: Option<&str>, area: (f32, f32, f32, f32)) {
    let xk = key(ch, "xKey").unwrap_or_default();
    let series = series_of(ch);
    if series.is_empty() {
        return;
    }
    let rows: Vec<&Value> = data.iter().take(24).collect();
    // Stacked (as the web app draws it): each row's series one on another,
    // the positive ones up from zero and the negative ones down, so the axis
    // runs to the largest stack.
    let stacked = ch["stacked"] == true && series.len() >= 2;
    let stack = |r: &Value| {
        series
            .iter()
            .filter_map(|(k, _)| num(&r[k.as_str()]))
            .fold((0.0, 0.0), |(neg, pos), v| {
                if v < 0.0 {
                    (neg + v, pos)
                } else {
                    (neg, pos + v)
                }
            })
    };
    let ends: Vec<f64> = if stacked {
        rows.iter()
            .flat_map(|r| {
                let (neg, pos) = stack(r);
                [neg, pos]
            })
            .collect()
    } else {
        rows.iter()
            .flat_map(|r| series.iter().filter_map(|(k, _)| num(&r[k.as_str()])))
            .collect()
    };
    let Some((lo, hi)) = range(ends.into_iter(), true) else {
        return;
    };
    let (px, py, pw, ph) = axis(s, area, lo, hi, unit);
    let slot = pw / rows.len() as f32;
    let bw = if stacked {
        (slot * 0.72).max(1.0)
    } else {
        (slot * 0.72 / series.len() as f32).max(1.0)
    };
    let zero = scale(0.0, lo, hi, py, ph);
    let diverging = series.len() == 1 && lo < 0.0;
    for (i, r) in rows.iter().enumerate() {
        let (mut neg, mut pos) = (0.0, 0.0);
        for (j, (k, _)) in series.iter().enumerate() {
            let Some(v) = num(&r[k.as_str()]) else {
                continue;
            };
            let color = if diverging {
                if v < 0.0 { ink::DOWN } else { ink::UP }
            } else {
                ink::SERIES[j % 4]
            };
            if stacked {
                let base = if v < 0.0 { &mut neg } else { &mut pos };
                let (y0, y1) = (
                    scale(*base, lo, hi, py, ph),
                    scale(*base + v, lo, hi, py, ph),
                );
                *base += v;
                if v == 0.0 {
                    continue;
                }
                let bx = px + slot * i as f32 + slot * 0.14;
                s.rect(bx, y0.min(y1), bw, (y0 - y1).abs().max(1.0), color, 0.0);
                continue;
            }
            let yv = scale(v, lo, hi, py, ph);
            let bx = px + slot * i as f32 + slot * 0.14 + bw * j as f32;
            s.rect(bx, yv.min(zero), bw, (zero - yv).abs().max(1.0), color, 2.0);
        }
        if rows.len() <= 8 {
            let label = drawable(&text_of(&r[xk.as_str()]), 20);
            let l = fit(&label, 15.0, Weight::Regular, slot - 4.0);
            s.text(
                px + slot * (i as f32 + 0.5),
                py + ph + 24.0,
                15.0,
                Weight::Regular,
                ink::MUTED,
                Anchor::Middle,
                &l,
            );
        }
    }
}

fn legend(s: &mut Svg, series: &[(String, String)], (x, ly, w): (f32, f32, f32)) {
    let mut lx = x;
    for (j, (_, label)) in series.iter().enumerate() {
        let l = fit(
            &drawable(label, 30),
            15.0,
            Weight::Regular,
            w / series.len() as f32 - 24.0,
        );
        s.rect(lx, ly - 12.0, 12.0, 12.0, ink::SERIES[j % 4], 2.0);
        s.text(
            lx + 18.0,
            ly,
            15.0,
            Weight::Regular,
            ink::MUTED,
            Anchor::Start,
            &l,
        );
        lx += render::width(&l, 15.0, Weight::Regular) + 40.0;
    }
}

fn text_of(v: &Value) -> String {
    match v {
        Value::String(s) => s.clone(),
        Value::Number(n) => n.to_string(),
        _ => String::new(),
    }
}

fn lines(
    s: &mut Svg,
    ch: &Value,
    data: &[Value],
    unit: Option<&str>,
    area: (f32, f32, f32, f32),
    fill: bool,
) {
    let series = series_of(ch);
    if series.is_empty() {
        return;
    }
    let rows: Vec<&Value> = data.iter().take(120).collect();
    let Some((lo, hi)) = range(
        rows.iter()
            .flat_map(|r| series.iter().filter_map(|(k, _)| num(&r[k.as_str()]))),
        false,
    ) else {
        return;
    };
    let (px, py, pw, ph) = axis(s, area, lo, hi, unit);
    let xs = x_positions(ch, &rows);
    for (j, (k, _)) in series.iter().enumerate() {
        let pts: Vec<(f32, f32)> = rows
            .iter()
            .enumerate()
            .filter_map(|(i, r)| {
                num(&r[k.as_str()]).map(|v| (px + pw * xs[i], scale(v, lo, hi, py, ph)))
            })
            .collect();
        if pts.len() < 2 {
            continue;
        }
        let mut d = String::new();
        for (i, (x, y)) in pts.iter().enumerate() {
            d.push_str(&format!("{}{x:.1} {y:.1} ", if i == 0 { "M" } else { "L" }));
        }
        let color = ink::SERIES[j % 4];
        if fill && j == 0 {
            let (x0, _) = pts[0];
            let (x1, _) = pts[pts.len() - 1];
            let a = format!("{d}L{x1:.1} {:.1} L{x0:.1} {:.1} Z", py + ph, py + ph);
            s.path(&a, "none", 0.0, color, 0.18);
        }
        s.path(d.trim_end(), color, 3.0, "none", 0.0);
    }
}

/// Where each row sits across the plot, 0 to 1: by its time for a time
/// chart (`time`, every row's `xKey` a number: graduates' looks at 15
/// minutes, an hour, six hours and days apart keep their spacing), else
/// evenly by its place.
fn x_positions(ch: &Value, rows: &[&Value]) -> Vec<f32> {
    let n = rows.len().max(2) - 1;
    let even = || (0..rows.len()).map(|i| i as f32 / n as f32).collect();
    if ch["time"] != true {
        return even();
    }
    let xk = key(ch, "xKey").unwrap_or_else(|| "t".into());
    let ts: Option<Vec<f64>> = rows.iter().map(|r| num(&r[xk.as_str()])).collect();
    match ts {
        Some(ts) if ts.len() >= 2 => {
            let (lo, hi) = ts
                .iter()
                .fold((f64::INFINITY, f64::NEG_INFINITY), |(a, b), t| {
                    (a.min(*t), b.max(*t))
                });
            if hi - lo <= 0.0 {
                return even();
            }
            ts.iter().map(|t| ((t - lo) / (hi - lo)) as f32).collect()
        }
        _ => even(),
    }
}

fn candles(s: &mut Svg, data: &[Value], unit: Option<&str>, area: (f32, f32, f32, f32)) {
    let rows: Vec<(f64, f64, f64, f64)> = data
        .iter()
        .take(120)
        .filter_map(|r| {
            Some((
                num(&r["open"])?,
                num(&r["high"])?,
                num(&r["low"])?,
                num(&r["close"])?,
            ))
        })
        .collect();
    let Some((lo, hi)) = range(rows.iter().flat_map(|c| [c.1, c.2]), false) else {
        return;
    };
    let (px, py, pw, ph) = axis(s, area, lo, hi, unit);
    let slot = pw / rows.len().max(1) as f32;
    let bw = (slot * 0.6).max(1.0);
    for (i, (o, hgh, low, c)) in rows.iter().enumerate() {
        let cx = px + slot * (i as f32 + 0.5);
        let color = if c >= o { ink::UP } else { ink::DOWN };
        s.line(
            cx,
            scale(*hgh, lo, hi, py, ph),
            cx,
            scale(*low, lo, hi, py, ph),
            color,
            1.5,
        );
        let (y1, y2) = (scale(*o, lo, hi, py, ph), scale(*c, lo, hi, py, ph));
        s.rect(
            cx - bw / 2.0,
            y1.min(y2),
            bw,
            (y1 - y2).abs().max(1.0),
            color,
            0.0,
        );
    }
}

fn donut(s: &mut Svg, ch: &Value, data: &[Value], (x, y, w, h): (f32, f32, f32, f32)) {
    let nk = key(ch, "nameKey").unwrap_or_default();
    let vk = key(ch, "valueKey").unwrap_or_default();
    let slices: Vec<(String, f64)> = data
        .iter()
        .take(12)
        .filter_map(|r| {
            Some((
                text_of(&r[nk.as_str()]),
                num(&r[vk.as_str()]).filter(|v| *v > 0.0)?,
            ))
        })
        .collect();
    let total: f64 = slices.iter().map(|s| s.1).sum();
    if total <= 0.0 {
        return;
    }
    let r = (h.min(w * 0.5) / 2.0 - 8.0).max(20.0);
    let (cx, cy) = (x + r + 4.0, y + h / 2.0);
    let mut a0 = -std::f64::consts::FRAC_PI_2;
    let (r1, r0) = (r as f64, r as f64 * 0.58);
    let p = |a: f64, rr: f64| (cx as f64 + rr * a.cos(), cy as f64 + rr * a.sin());
    for (i, (_, v)) in slices.iter().enumerate() {
        let a1 = a0 + v / total * std::f64::consts::TAU;
        let color = ink::SERIES[i % 4];
        // Each edge in two arcs through the slice's middle: an arc whose
        // ends meet (a slice of nearly or all of the ring) is never drawn,
        // two halves always are.
        let am = (a0 + a1) / 2.0;
        let (x0, y0) = p(a0, r1);
        let (xm, ym) = p(am, r1);
        let (x1, y1) = p(a1, r1);
        let (x2, y2) = p(a1, r0);
        let (xn, yn) = p(am, r0);
        let (x3, y3) = p(a0, r0);
        let d = format!(
            "M{x0:.1} {y0:.1} A{r1:.1} {r1:.1} 0 0 1 {xm:.1} {ym:.1} A{r1:.1} {r1:.1} 0 0 1 {x1:.1} {y1:.1} L{x2:.1} {y2:.1} A{r0:.1} {r0:.1} 0 0 0 {xn:.1} {yn:.1} A{r0:.1} {r0:.1} 0 0 0 {x3:.1} {y3:.1} Z"
        );
        // One slice is the whole ring: no seam drawn across it.
        if slices.len() == 1 {
            s.path(&d, "none", 0.0, color, 1.0);
        } else {
            s.path(&d, ink::BG, 2.0, color, 1.0);
        }
        a0 = a1;
    }
    let lx = cx + r + 24.0;
    let lw = x + w - lx;
    for (i, (name, v)) in slices.iter().take(6).enumerate() {
        let ly = y + 24.0 + i as f32 * 30.0;
        s.rect(lx, ly - 12.0, 12.0, 12.0, ink::SERIES[i % 4], 2.0);
        let pct = format!("{:.0}%", v / total * 100.0);
        let label = fit(
            &format!("{} · {pct}", drawable(name, 30)),
            16.0,
            Weight::Regular,
            lw - 20.0,
        );
        s.text(
            lx + 18.0,
            ly,
            16.0,
            Weight::Regular,
            ink::MUTED,
            Anchor::Start,
            &label,
        );
    }
}

fn scatter(s: &mut Svg, ch: &Value, data: &[Value], area: (f32, f32, f32, f32)) {
    let xk = key(ch, "xKey").unwrap_or_default();
    let yk = key(ch, "yKey").unwrap_or_default();
    let pts: Vec<(f64, f64)> = data
        .iter()
        .take(60)
        .filter_map(|r| Some((num(&r[xk.as_str()])?, num(&r[yk.as_str()])?)))
        .collect();
    let (Some((xl, xh)), Some((yl, yh))) = (
        range(pts.iter().map(|p| p.0), false),
        range(pts.iter().map(|p| p.1), false),
    ) else {
        return;
    };
    let (px, py, pw, ph) = axis(s, area, yl, yh, ch["unit"].as_str());
    for (vx, vy) in pts {
        let cx = px + ((vx - xl) / (xh - xl)) as f32 * pw;
        s.circle(cx, scale(vy, yl, yh, py, ph), 5.0, ink::SERIES[0]);
    }
}

fn heatmap(s: &mut Svg, ch: &Value, data: &[Value], (x, y, w, h): (f32, f32, f32, f32)) {
    let xk = key(ch, "xKey").unwrap_or_default();
    let yk = key(ch, "yKey").unwrap_or_default();
    let vk = key(ch, "valueKey").unwrap_or_default();
    let mut xs: Vec<String> = vec![];
    let mut ys: Vec<String> = vec![];
    let mut cells = vec![];
    for r in data.iter().take(24 * 12) {
        let (cx, cy) = (text_of(&r[xk.as_str()]), text_of(&r[yk.as_str()]));
        let Some(v) = num(&r[vk.as_str()]) else {
            continue;
        };
        if !xs.contains(&cx) {
            xs.push(cx.clone());
        }
        if !ys.contains(&cy) {
            ys.push(cy.clone());
        }
        cells.push((cx, cy, v));
    }
    let Some((lo, hi)) = range(cells.iter().map(|c| c.2), false) else {
        return;
    };
    let (cw, chh) = (w / xs.len().max(1) as f32, h / ys.len().max(1) as f32);
    for (cx, cy, v) in cells {
        let i = xs.iter().position(|a| a == &cx).unwrap_or(0);
        let j = ys.iter().position(|a| a == &cy).unwrap_or(0);
        let t = ((v - lo) / (hi - lo)).clamp(0.0, 1.0);
        let shade = format!("rgba(51,140,237,{:.2})", 0.12 + 0.88 * t);
        s.rect(
            x + cw * i as f32 + 1.0,
            y + chh * j as f32 + 1.0,
            cw - 2.0,
            chh - 2.0,
            &shade,
            2.0,
        );
    }
}

// ---- the Brain Brief ----

/// The brief's words (from `brief::words`): each line already in plain
/// words, numbers included.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct BriefCard {
    /// "Thursday 18 December 2026"
    pub date: String,
    pub graduates: String,
    /// The big tiles: (figure, what it is, of what).
    pub tiles: Vec<(String, String, String)>,
    /// The rows under them: (label, words).
    pub rows: Vec<(String, String)>,
    /// The definition the tiles use ("Dead: …").
    pub note: String,
    pub site: String,
}

const BRIEF_NOTE: &str = "Facts from Solana and the brain's looks · not advice";

/// The square brief (1200×1200).
pub fn brief_square_svg(b: &BriefCard) -> String {
    let (w, h) = BRIEF_SQUARE;
    let mut s = Svg::new(w, h, ink::BG);
    header(&mut s, "Matrioshka · Brain Brief", "UTC day");
    s.text(
        64.0,
        150.0,
        44.0,
        Weight::SemiBold,
        ink::TEXT,
        Anchor::Start,
        &fit(&drawable(&b.date, 60), 44.0, Weight::SemiBold, 1072.0),
    );
    s.text(
        64.0,
        296.0,
        136.0,
        Weight::Bold,
        ink::GOLD,
        Anchor::Start,
        &fit(&drawable(&b.graduates, 20), 136.0, Weight::Bold, 1072.0),
    );
    s.text(
        64.0,
        344.0,
        28.0,
        Weight::Regular,
        ink::MUTED,
        Anchor::Start,
        "coins graduated from pump.fun to PumpSwap",
    );
    let tw = (1072.0 - 32.0) / 2.0;
    for (i, (fig, what, of)) in b.tiles.iter().take(2).enumerate() {
        tile(
            &mut s,
            64.0 + i as f32 * (tw + 32.0),
            380.0,
            tw,
            220.0,
            fig,
            what,
            of,
        );
    }
    s.text(
        64.0,
        640.0,
        20.0,
        Weight::Regular,
        ink::FAINT,
        Anchor::Start,
        &fit(&drawable(&b.note, 120), 20.0, Weight::Regular, 1072.0),
    );
    let mut y = 700.0;
    // Five rows (the day's narratives among them) a size smaller.
    let (size, lh) = if b.rows.len() > 4 {
        (26.0, 32.0)
    } else {
        (28.0, 35.0)
    };
    for (label, words) in b.rows.iter().take(5) {
        y = row(
            &mut s,
            (64.0, y, 1072.0),
            label,
            words,
            size,
            lh,
            h as f32 - 96.0,
        );
    }
    footer(&mut s, &b.site, BRIEF_NOTE);
    s.finish()
}

/// The wide brief (1200×675).
pub fn brief_wide_svg(b: &BriefCard) -> String {
    let (w, h) = BRIEF_WIDE;
    let mut s = Svg::new(w, h, ink::BG);
    header(&mut s, "Matrioshka · Brain Brief", &b.date);
    s.text(
        64.0,
        230.0,
        110.0,
        Weight::Bold,
        ink::GOLD,
        Anchor::Start,
        &fit(&drawable(&b.graduates, 20), 110.0, Weight::Bold, 480.0),
    );
    s.text(
        64.0,
        270.0,
        24.0,
        Weight::Regular,
        ink::MUTED,
        Anchor::Start,
        "coins graduated from pump.fun",
    );
    for (i, (fig, what, of)) in b.tiles.iter().take(2).enumerate() {
        tile(
            &mut s,
            64.0 + i as f32 * 250.0,
            300.0,
            230.0,
            190.0,
            fig,
            what,
            of,
        );
    }
    for (i, l) in wrap(&drawable(&b.note, 120), 18.0, Weight::Regular, 480.0, 2)
        .iter()
        .enumerate()
    {
        s.text(
            64.0,
            522.0 + i as f32 * 24.0,
            18.0,
            Weight::Regular,
            ink::FAINT,
            Anchor::Start,
            l,
        );
    }
    let mut y = 140.0;
    let (size, lh) = if b.rows.len() > 4 {
        (22.0, 27.0)
    } else {
        (24.0, 30.0)
    };
    for (label, words) in b.rows.iter().take(5) {
        y = row(
            &mut s,
            (600.0, y, 536.0),
            label,
            words,
            size,
            lh,
            h as f32 - 90.0,
        );
    }
    footer(&mut s, &b.site, BRIEF_NOTE);
    s.finish()
}

/// A figure tile: the figure, what it is (up to two lines), and of what.
#[allow(clippy::too_many_arguments)]
fn tile(s: &mut Svg, x: f32, y: f32, w: f32, h: f32, fig: &str, what: &str, of: &str) {
    s.rect(x, y, w, h, ink::PANEL, 18.0);
    let (big, mid, small) = if w > 400.0 {
        (88.0, 28.0, 20.0)
    } else {
        (64.0, 20.0, 16.0)
    };
    let inner = w - 48.0;
    let fy = y + 24.0 + big * 0.86;
    s.text(
        x + 24.0,
        fy,
        big,
        Weight::Bold,
        ink::DOWN,
        Anchor::Start,
        &fit(&drawable(fig, 12), big, Weight::Bold, inner),
    );
    let mut ly = fy + mid + 12.0;
    for l in wrap(&drawable(what, 60), mid, Weight::SemiBold, inner, 2) {
        s.text(
            x + 24.0,
            ly,
            mid,
            Weight::SemiBold,
            ink::TEXT,
            Anchor::Start,
            &l,
        );
        ly += mid + 4.0;
    }
    let oy = (ly - mid - 4.0 + small + 12.0).min(y + h - 16.0);
    s.text(
        x + 24.0,
        oy,
        small,
        Weight::Regular,
        ink::MUTED,
        Anchor::Start,
        &fit(&drawable(of, 80), small, Weight::Regular, inner),
    );
}

/// A labelled row: the label, then the words in at most two lines (fewer
/// when the picture's foot is near: never past `max_y`). The next row's y.
#[allow(clippy::too_many_arguments)]
fn row(
    s: &mut Svg,
    (x, y, w): (f32, f32, f32),
    label: &str,
    words: &str,
    size: f32,
    lh: f32,
    max_y: f32,
) -> f32 {
    let first = y + size + 8.0;
    if first > max_y {
        return y;
    }
    s.kicker(x, y, 17.0, ink::TEAL, label);
    let room = (((max_y - first) / lh).floor() as usize + 1).min(2);
    let mut ly = first;
    for l in wrap(&drawable(words, 200), size, Weight::Regular, w, room) {
        s.text(x, ly, size, Weight::Regular, ink::TEXT, Anchor::Start, &l);
        ly += lh;
    }
    ly - lh + size + 14.0
}

pub fn brief_png(b: &BriefCard, wide: bool) -> anyhow::Result<Vec<u8>> {
    render::png(&if wide {
        brief_wide_svg(b)
    } else {
        brief_square_svg(b)
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn size(png: &[u8]) -> (u32, u32) {
        (
            u32::from_be_bytes(png[16..20].try_into().unwrap()),
            u32::from_be_bytes(png[20..24].try_into().unwrap()),
        )
    }

    fn card(chart: Option<Value>) -> ShareCard {
        ShareCard {
            question: "How many of today's graduates are already dead?".into(),
            number: Some("62%".into()),
            line: "Of 212 coins that graduated today, 131 (62%) are dead: their pools kept less than 10% of their SOL.".into(),
            chart,
            date: "19 Dec 2026".into(),
            site: "pump-matrioshka.metavert.io".into(),
            sources: vec![],
            kicker: None,
            tags: vec![],
        }
    }

    /// The rects a drawing has: (x, y, width, height, fill).
    fn rects(svg: &str) -> Vec<(f32, f32, f32, f32, String)> {
        svg.split("<rect ")
            .skip(1)
            .map(|r| {
                let r = format!(" {}", &r[..r.find("/>").unwrap()]);
                let attr = |k: &str| {
                    let i = r.find(&format!(" {k}=\"")).unwrap();
                    let rest = &r[i..];
                    let a = rest.find('"').unwrap() + 1;
                    let b = rest[a..].find('"').unwrap();
                    rest[a..a + b].to_string()
                };
                let f = |k: &str| attr(k).parse::<f32>().unwrap();
                (f("x"), f("y"), f("width"), f("height"), attr("fill"))
            })
            .collect()
    }

    /// The numbers of the first path with `fill` (its `d`).
    fn path_numbers(svg: &str, fill: &str) -> Vec<f32> {
        let at = svg.find(&format!("fill=\"{fill}\" fill-opacity")).unwrap();
        let d0 = svg[..at].rfind("d=\"").unwrap() + 3;
        let d1 = d0 + svg[d0..].find('"').unwrap();
        svg[d0..d1]
            .split(|c: char| c.is_ascii_alphabetic() || c == ' ')
            .filter_map(|n| n.parse().ok())
            .collect()
    }

    /// The share card's data sources are credited beside its chart, as the
    /// web app credits them (review F9).
    #[test]
    fn a_card_credits_its_data_sources() {
        let line = json!({"type": "line", "title": "SOL", "xKey": "t", "time": true, "unit": "usd",
            "series": [{"key": "close", "label": "Price"}],
            "data": [{"t": 1, "close": 190.1}, {"t": 2, "close": 191.4}]});
        let c = ShareCard {
            sources: vec!["coingecko".into(), "solana".into()],
            ..card(Some(line))
        };
        let svg = share_svg(&c);
        assert!(
            svg.contains("Data from CoinGecko / GeckoTerminal · Solana mainnet"),
            "{svg}"
        );
        assert_eq!(size(&share_png(&c).unwrap()), (SHARE_W, SHARE_H));
        assert_eq!(
            credit_words(&["jupiter".into(), "made-up".into()]).as_deref(),
            Some("Prices from Jupiter")
        );
        assert_eq!(credit_words(&[]), None);
        // The substance lookup's GitHub reads are credited.
        assert_eq!(
            credit_words(&["github".into(), "solana".into()]).as_deref(),
            Some("Solana mainnet · Code facts from GitHub")
        );
        // Without sources, no credit line.
        assert!(!share_svg(&card(None)).contains("Data from"));
    }

    /// A time chart's points sit by their times, not their places: looks
    /// 15 minutes, an hour and six hours after graduating (review F8).
    #[test]
    fn time_series_points_sit_by_their_timestamps() {
        let rows = [
            json!({"t": 0, "v": 1}),
            json!({"t": 900_000, "v": 2}),
            json!({"t": 3_600_000, "v": 3}),
            json!({"t": 21_600_000, "v": 4}),
        ];
        let refs: Vec<&Value> = rows.iter().collect();
        let time = json!({"type": "line", "xKey": "t", "time": true});
        let near = |a: &[f32], b: &[f32]| {
            a.len() == b.len() && a.iter().zip(b).all(|(x, y)| (x - y).abs() < 1e-6)
        };
        let xs = x_positions(&time, &refs);
        assert!(
            near(&xs, &[0.0, 900.0 / 21_600.0, 3_600.0 / 21_600.0, 1.0]),
            "{xs:?}"
        );
        // A chart over categories (or without numbers to place by) is even.
        let even = x_positions(&json!({"type": "line", "xKey": "t"}), &refs);
        assert!(near(&even, &[0.0, 1.0 / 3.0, 2.0 / 3.0, 1.0]), "{even:?}");
        let words = [json!({"t": "15m", "v": 1}), json!({"t": "1h", "v": 2})];
        let refs: Vec<&Value> = words.iter().collect();
        assert_eq!(x_positions(&time, &refs), vec![0.0, 1.0]);
        // Drawn: the second point is near the first, not a third of the way.
        let ch = json!({"type": "line", "title": "SOL in the pool", "xKey": "t", "time": true, "unit": "sol",
            "series": [{"key": "v", "label": "SOL"}], "data": rows});
        let svg = share_svg(&card(Some(ch)));
        let n = path_numbers(&svg, "none");
        let (x0, x1, x3) = (n[0], n[2], n[6]);
        assert!((x1 - x0) / (x3 - x0) < 0.06, "{n:?}");
    }

    /// A stacked bar chart stacks (the graduation report's alive, dying and
    /// dead), and a donut of one slice is a whole ring (review F18).
    #[test]
    fn stacked_bars_stack_and_a_one_slice_donut_is_a_ring() {
        let bars = json!({"type": "bar", "title": "At each look", "xKey": "stage", "stacked": true, "unit": "count",
            "series": [{"key": "alive", "label": "Alive"}, {"key": "dead", "label": "Dead"}],
            "data": [{"stage": "15m", "alive": 150, "dead": 30}, {"stage": "1h", "alive": 90, "dead": 110}]});
        let svg = share_svg(&card(Some(bars.clone())));
        // The axis runs to the tallest stack (200), not the tallest bar (150).
        assert!(svg.contains(">200</text>"), "{svg}");
        let marks: Vec<_> = rects(&svg)
            .into_iter()
            .filter(|r| r.4 == ink::SERIES[0] || r.4 == ink::SERIES[1])
            .filter(|r| r.2 > 20.0)
            .collect();
        assert_eq!(marks.len(), 4, "{marks:?}");
        // Each look's two parts share their x, one on the other.
        assert_eq!(marks[0].0, marks[1].0, "{marks:?}");
        assert!(
            (marks[1].1 + marks[1].3 - marks[0].1).abs() < 0.2,
            "{marks:?}"
        );
        let (a, b) = (marks[0].3 + marks[1].3, marks[2].3 + marks[3].3);
        assert!(
            (a / b - 0.9).abs() < 0.01,
            "stacks of 180 and 200: {marks:?}"
        );
        // Not stacked: side by side.
        let mut side = bars;
        side["stacked"] = json!(false);
        let r: Vec<_> = rects(&share_svg(&card(Some(side))))
            .into_iter()
            .filter(|r| r.4 == ink::SERIES[0] || r.4 == ink::SERIES[1])
            .collect();
        assert_ne!(r[0].0, r[1].0);

        // One slice: the ring is drawn all round.
        let one = json!({"type": "donut", "title": "Who holds it", "nameKey": "who", "valueKey": "pct",
            "data": [{"who": "Pool", "pct": 100}, {"who": "Nobody", "pct": 0}]});
        let pm = render::pixmap(&share_svg(&card(Some(one)))).unwrap();
        // The donut's middle is at (672 + r + 4, 140 + 44 + h / 2): sample
        // the ring left, right, above and below it.
        let (top, h): (f32, f32) = (140.0 + 44.0, 360.0 - 44.0);
        let r = (h.min(440.0 * 0.5) / 2.0 - 8.0).max(20.0);
        let (cx, cy) = (672.0 + r + 4.0, top + h / 2.0);
        let ring = r * 0.79;
        for (dx, dy) in [(-ring, 0.0), (ring, 0.0), (0.0, -ring), (0.0, ring)] {
            let px = pm.pixel((cx + dx) as u32, (cy + dy) as u32).unwrap();
            assert!(
                px.blue() > 200 && px.red() < 100,
                "the ring at ({dx}, {dy}) is {px:?}"
            );
        }
        // Its hole stays empty.
        let mid = pm.pixel(cx as u32, cy as u32).unwrap();
        assert!(mid.blue() < 100, "{mid:?}");
    }

    #[test]
    fn a_share_card_is_1200_by_630_with_or_without_a_chart() {
        let bars = json!({"type": "bar", "title": "Alive, dying, dead at each look", "xKey": "stage",
            "series": [{"key": "alive", "label": "Alive"}, {"key": "dead", "label": "Dead"}],
            "data": [{"stage": "15m", "alive": 150, "dead": 30}, {"stage": "1h", "alive": 90, "dead": 110}], "unit": "count"});
        for c in [
            card(None),
            card(Some(bars)),
            card(Some(
                json!({"type": "line", "title": "SOL", "xKey": "t", "time": true,
                "series": [{"key": "close", "label": "Price"}],
                "data": [{"t": 1, "close": 190.1}, {"t": 2, "close": 191.4}, {"t": 3, "close": 189.0}], "unit": "usd"}),
            )),
            card(Some(
                json!({"type": "candle", "title": "$WIF", "interval": "1h",
                "data": [{"t": 1, "open": 1.0, "high": 1.3, "low": 0.9, "close": 1.2}, {"t": 2, "open": 1.2, "high": 1.25, "low": 0.5, "close": 0.6}]}),
            )),
            card(Some(
                json!({"type": "donut", "title": "Who holds it", "nameKey": "who", "valueKey": "pct",
                "data": [{"who": "Pool", "pct": 40}, {"who": "Top 10", "pct": 35}, {"who": "Others", "pct": 25}]}),
            )),
            card(Some(
                json!({"type": "scatter", "xKey": "a", "yKey": "b", "data": [{"a": 1, "b": 2}, {"a": 2, "b": 5}, {"a": 3, "b": 1}]}),
            )),
            card(Some(
                json!({"type": "heatmap", "xKey": "h", "yKey": "d", "valueKey": "n",
                "data": [{"h": "0", "d": "Mon", "n": 3}, {"h": "1", "d": "Mon", "n": 9}, {"h": "0", "d": "Tue", "n": 1}]}),
            )),
            ShareCard {
                number: None,
                ..card(None)
            },
            ShareCard {
                question: String::new(),
                line: String::new(),
                number: None,
                ..card(None)
            },
        ] {
            let png = share_png(&c).unwrap();
            assert_eq!(size(&png), (SHARE_W, SHARE_H));
        }
    }

    #[test]
    fn a_card_wears_its_narrative_tags_quietly() {
        let c = ShareCard {
            tags: vec![
                ("Celebrities & people".into(), "#EC4899".into()),
                ("Pope Leo".into(), "#ec4899".into()),
            ],
            ..card(None)
        };
        let svg = share_svg(&c);
        assert!(svg.contains(">Celebrities &amp; people</text>"), "{svg}");
        assert!(svg.contains(">Pope Leo</text>"));
        assert!(
            svg.contains(r##"fill="#ec4899""##),
            "the dot in the tag's colour"
        );
        // Each chip sits between the kicker and the date, without overlap.
        let chips: Vec<_> = rects(&svg)
            .into_iter()
            .filter(|r| r.4 == ink::PANEL && r.3 == 32.0)
            .collect();
        assert_eq!(chips.len(), 2);
        assert!(chips[0].0 + chips[0].2 < chips[1].0);
        assert!(chips[1].0 + chips[1].2 < SHARE_W as f32 - 64.0 - 100.0);
        assert!(chips[0].0 > 400.0, "after the kicker: {chips:?}");
        assert_eq!(size(&share_png(&c).unwrap()), (SHARE_W, SHARE_H));
        // A bad colour is the muted one; markup stays text; a long label is cut.
        let c = ShareCard {
            tags: vec![
                ("</text><script>".into(), "red\"/><x".into()),
                ("x".repeat(80), "#abcdef".into()),
            ],
            ..card(None)
        };
        let svg = share_svg(&c);
        assert!(!svg.contains("<script") && !svg.contains("<x"), "{svg}");
        assert!(svg.contains(&format!("fill=\"{}\"", ink::MUTED)));
        assert_eq!(size(&share_png(&c).unwrap()), (SHARE_W, SHARE_H));
        // Without tags, no chips.
        assert!(!share_svg(&card(None)).contains("stroke-opacity=\"0.55\""));
    }

    #[test]
    fn card_text_cannot_become_markup() {
        let c = ShareCard {
            question: r#"</text><image href="https://evil.example/x.png"/><text>"#.into(),
            line: "a & b < c > d \" ' \u{202E}".into(),
            number: Some("<script>".into()),
            ..card(None)
        };
        let svg = share_svg(&c);
        assert!(!svg.contains("<image") && !svg.contains("<script"), "{svg}");
        assert!(svg.contains("&lt;/text&gt;&lt;image"));
        assert!(!svg.contains('\u{202E}'));
        // It still parses and renders.
        assert_eq!(size(&share_png(&c).unwrap()), (SHARE_W, SHARE_H));
        // A chart's title and labels too.
        let svg = share_svg(&card(Some(
            json!({"type": "bar", "title": "<a>", "xKey": "x",
            "series": [{"key": "v", "label": "</text>"}, {"key": "w", "label": "w"}],
            "data": [{"x": "<b>", "v": 1, "w": 2}, {"x": "c", "v": 2, "w": 1}]}),
        )));
        assert!(!svg.contains("<a>") && !svg.contains("<b>") && !svg.contains("</text></text>"));
    }

    /// Writes sample pictures to `MB_CARD_PREVIEW_DIR` to look at by eye:
    /// `MB_CARD_PREVIEW_DIR=/tmp/cards cargo test -p mb-service --lib cards_preview -- --ignored`.
    #[test]
    #[ignore]
    fn cards_preview() {
        let Ok(dir) = std::env::var("MB_CARD_PREVIEW_DIR") else {
            return;
        };
        let bars = json!({"type": "bar", "title": "Alive, dying and dead at each look", "xKey": "stage", "unit": "count",
            "series": [{"key": "alive", "label": "Alive"}, {"key": "dying", "label": "Dying"}, {"key": "dead", "label": "Dead"}],
            "data": [{"stage": "15m", "alive": 150, "dying": 30, "dead": 32}, {"stage": "1h", "alive": 50, "dying": 31, "dead": 131},
                     {"stage": "6h", "alive": 30, "dying": 20, "dead": 160}]});
        std::fs::write(
            format!("{dir}/share-chart.png"),
            share_png(&card(Some(bars))).unwrap(),
        )
        .unwrap();
        std::fs::write(
            format!("{dir}/share-plain.png"),
            share_png(&ShareCard {
                number: None,
                ..card(None)
            })
            .unwrap(),
        )
        .unwrap();
        let b = BriefCard {
            date: "Friday 18 December 2026".into(),
            graduates: "212".into(),
            tiles: vec![
                ("66%".into(), "dead within an hour".into(), "136 of 205 with an hour's look".into()),
                ("79%".into(), "dead at 24 hours".into(), "150 of 190 from 17 Dec".into()),
            ],
            rows: vec![
                ("Worst emptied".into(), "$USQR: its pool's SOL went from 5,068 to 0.46 within the hour.".into()),
                ("Biggest survivor".into(), "$KEPT: 412 SOL in its pool at its 6-hour look, 485% of what it graduated with.".into()),
                ("SOL over the day".into(), "$187.20 → $191.05 (+2.1%), from Jupiter's quotes.".into()),
                ("Researching".into(), "Do coins that pass the brain's checks at 15 minutes keep more of their pool a day later?".into()),
            ],
            note: "Dead: the pool kept under 10% of the SOL it graduated with.".into(),
            site: "pump-matrioshka.metavert.io".into(),
        };
        std::fs::write(
            format!("{dir}/brief-square.png"),
            brief_png(&b, false).unwrap(),
        )
        .unwrap();
        std::fs::write(
            format!("{dir}/brief-wide.png"),
            brief_png(&b, true).unwrap(),
        )
        .unwrap();
    }

    #[test]
    fn numbers_read_short() {
        assert_eq!(short_number(5066.0, Some("sol")), "5,066 SOL");
        assert_eq!(short_number(0.4612, Some("sol")), "0.46 SOL");
        assert_eq!(short_number(0.0000123, Some("usd")), "$0.000012");
        assert_eq!(short_number(1_234_567.0, Some("usd")), "$1.2M");
        assert_eq!(short_number(62.0, Some("pct")), "62%");
        assert_eq!(short_number(12_500.0, None), "12.5k");
        assert_eq!(group(-1234567.0), "-1,234,567");
    }

    #[test]
    fn the_brief_draws_square_and_wide() {
        let b = BriefCard {
            date: "Thursday 18 December 2026".into(),
            graduates: "212".into(),
            tiles: vec![
                (
                    "66%".into(),
                    "dead within an hour".into(),
                    "136 of 205 with an hour's look".into(),
                ),
                (
                    "79%".into(),
                    "dead at 24 hours".into(),
                    "150 of Dec 17's 190".into(),
                ),
            ],
            rows: vec![
                (
                    "Worst emptied".into(),
                    "$USQR: its pool's SOL went from 5,068 to 0.46 within the hour.".into(),
                ),
                (
                    "Biggest survivor".into(),
                    "$KEPT: 412 SOL in its pool at 6 hours, 485% of what it started with.".into(),
                ),
                (
                    "SOL".into(),
                    "$187.20 → $191.05 over the day (+2.1%).".into(),
                ),
                (
                    "Researching".into(),
                    "Do coins that pass the brain's checks last longer?".into(),
                ),
            ],
            note: "Dead: the pool kept under 10% of the SOL it graduated with.".into(),
            site: "pump-matrioshka.metavert.io".into(),
        };
        assert_eq!(size(&brief_png(&b, false).unwrap()), BRIEF_SQUARE);
        assert_eq!(size(&brief_png(&b, true).unwrap()), BRIEF_WIDE);
        let empty = BriefCard {
            date: "x".into(),
            graduates: "0".into(),
            ..Default::default()
        };
        assert_eq!(size(&brief_png(&empty, true).unwrap()), BRIEF_WIDE);
    }
}

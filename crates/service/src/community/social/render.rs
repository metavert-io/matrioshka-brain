//! The share-card renderer: pictures drawn as SVG in code and rendered to
//! PNG with resvg (pure Rust: no browser, no network, no file read at run
//! time). The only font is the bundled Urbanist (SIL Open Font License,
//! `assets/fonts/OFL.txt`), measured with skrifa so text is wrapped and cut
//! in code; the SVG parser is given no other font and no way to load an
//! image.
//!
//! Every string drawn passes through [`drawable`] (one normalisation,
//! `ask::normalize`; characters the font can't draw left out; whitespace
//! made single spaces; a length cap) and [`esc`] (XML escaping), so text
//! from outside the brain (a holder's question, a coin's symbol) can never
//! become markup.

use std::fmt::Write as _;
use std::sync::{Arc, OnceLock};

use resvg::tiny_skia;
use resvg::usvg;
use skrifa::instance::{LocationRef, Size};
use skrifa::{FontRef, MetadataProvider};

pub const FAMILY: &str = "Urbanist";

static REGULAR: &[u8] = include_bytes!("../../../assets/fonts/Urbanist-Regular.ttf");
static SEMIBOLD: &[u8] = include_bytes!("../../../assets/fonts/Urbanist-SemiBold.ttf");
static BOLD: &[u8] = include_bytes!("../../../assets/fonts/Urbanist-Bold.ttf");

/// The longest string any one text element takes before it is cut.
pub const MAX_TEXT: usize = 600;

/// The palette (the Brain Cam's night look).
pub mod ink {
    pub const BG: &str = "#0b0d14";
    pub const PANEL: &str = "#141824";
    pub const LINE: &str = "#262b3a";
    pub const TEXT: &str = "#f2f3f6";
    pub const MUTED: &str = "#9aa1b2";
    pub const FAINT: &str = "#6b7284";
    pub const GOLD: &str = "#f6b24a";
    pub const TEAL: &str = "#38d9c8";
    pub const UP: &str = "#2fbf6b";
    pub const DOWN: &str = "#eb6263";
    pub const SERIES: [&str; 4] = ["#338ced", "#e76624", "#00a888", "#d28e05"];
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Weight {
    Regular,
    SemiBold,
    Bold,
}

impl Weight {
    fn css(self) -> u16 {
        match self {
            Weight::Regular => 400,
            Weight::SemiBold => 600,
            Weight::Bold => 700,
        }
    }
    fn data(self) -> &'static [u8] {
        match self {
            Weight::Regular => REGULAR,
            Weight::SemiBold => SEMIBOLD,
            Weight::Bold => BOLD,
        }
    }
}

struct Fonts {
    db: Arc<usvg::fontdb::Database>,
    faces: [FontRef<'static>; 3],
}

fn fonts() -> &'static Fonts {
    static F: OnceLock<Fonts> = OnceLock::new();
    F.get_or_init(|| {
        let mut db = usvg::fontdb::Database::new();
        for w in [Weight::Regular, Weight::SemiBold, Weight::Bold] {
            db.load_font_data(w.data().to_vec());
        }
        let face = |w: Weight| FontRef::new(w.data()).expect("the bundled font parses");
        Fonts {
            db: Arc::new(db),
            faces: [
                face(Weight::Regular),
                face(Weight::SemiBold),
                face(Weight::Bold),
            ],
        }
    })
}

fn face(w: Weight) -> &'static FontRef<'static> {
    let f = fonts();
    match w {
        Weight::Regular => &f.faces[0],
        Weight::SemiBold => &f.faces[1],
        Weight::Bold => &f.faces[2],
    }
}

/// Whether the bundled font draws `c`.
pub fn has_glyph(c: char) -> bool {
    face(Weight::Regular).charmap().map(c).is_some()
}

/// Text made safe to draw: one normalisation, characters the font can't
/// draw (emoji, other scripts, controls) left out, whitespace runs made one
/// space, at most `max` characters (an ellipsis when cut).
pub fn drawable(s: &str, max: usize) -> String {
    let norm = crate::community::ask::normalize(s);
    let mut out = String::new();
    let mut n = 0;
    let mut space = false;
    for c in norm.chars() {
        let c = if c.is_whitespace() || c.is_control() {
            ' '
        } else {
            c
        };
        if c == ' ' {
            if space || out.is_empty() {
                continue;
            }
            space = true;
        } else {
            if !has_glyph(c) {
                continue;
            }
            space = false;
        }
        if n >= max.min(MAX_TEXT) {
            let mut t = out.trim_end().to_string();
            t.push('…');
            return t;
        }
        out.push(c);
        n += 1;
    }
    out.trim_end().to_string()
}

/// XML escaping for text and attribute values.
pub fn esc(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for c in s.chars() {
        match c {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&apos;"),
            c => out.push(c),
        }
    }
    out
}

/// The width of `text` at `size` px (advances only; no kerning, so a little
/// wide: wrapping errs on the safe side).
pub fn width(text: &str, size: f32, w: Weight) -> f32 {
    let f = face(w);
    let cm = f.charmap();
    let gm = f.glyph_metrics(Size::new(size), LocationRef::default());
    text.chars()
        .map(|c| {
            cm.map(c)
                .and_then(|g| gm.advance_width(g))
                .unwrap_or(size * 0.5)
        })
        .sum()
}

/// `text` cut to fit `max_w` with an ellipsis.
pub fn fit(text: &str, size: f32, w: Weight, max_w: f32) -> String {
    if width(text, size, w) <= max_w {
        return text.to_string();
    }
    let mut chars: Vec<char> = text.chars().collect();
    while !chars.is_empty() {
        chars.pop();
        let t: String = chars.iter().collect::<String>().trim_end().to_string() + "…";
        if width(&t, size, w) <= max_w {
            return t;
        }
    }
    "…".into()
}

/// `text` wrapped into at most `lines` lines of `max_w`; the last line cut
/// with an ellipsis when there is more.
pub fn wrap(text: &str, size: f32, w: Weight, max_w: f32, lines: usize) -> Vec<String> {
    let mut out: Vec<String> = vec![];
    let mut cur = String::new();
    let words: Vec<&str> = text.split(' ').filter(|w| !w.is_empty()).collect();
    let mut i = 0;
    while i < words.len() {
        let word = words[i];
        let next = if cur.is_empty() {
            word.to_string()
        } else {
            format!("{cur} {word}")
        };
        if width(&next, size, w) <= max_w {
            cur = next;
            i += 1;
            continue;
        }
        if cur.is_empty() {
            // One word longer than the line: cut it.
            cur = fit(word, size, w, max_w);
            i += 1;
        }
        out.push(std::mem::take(&mut cur));
        if out.len() == lines {
            break;
        }
    }
    if !cur.is_empty() && out.len() < lines {
        out.push(cur);
        i = words.len();
    }
    if i < words.len()
        && let Some(last) = out.last_mut()
    {
        *last = fit(&format!("{last}…"), size, w, max_w);
        if !last.ends_with('…') {
            last.push('…');
        }
    }
    out
}

/// An SVG drawing under way.
pub struct Svg {
    pub w: u32,
    pub h: u32,
    body: String,
}

/// Where a text element is anchored.
#[derive(Clone, Copy)]
pub enum Anchor {
    Start,
    Middle,
    End,
}

impl Svg {
    pub fn new(w: u32, h: u32, bg: &str) -> Svg {
        let mut s = Svg {
            w,
            h,
            body: String::new(),
        };
        s.rect(0.0, 0.0, w as f32, h as f32, bg, 0.0);
        s
    }

    pub fn raw(&mut self, svg: &str) {
        self.body.push_str(svg);
    }

    pub fn rect(&mut self, x: f32, y: f32, w: f32, h: f32, fill: &str, rx: f32) {
        let _ = write!(
            self.body,
            r#"<rect x="{x:.1}" y="{y:.1}" width="{:.1}" height="{:.1}" rx="{rx:.1}" fill="{}"/>"#,
            w.max(0.0),
            h.max(0.0),
            esc(fill)
        );
    }

    pub fn stroke_rect(&mut self, x: f32, y: f32, w: f32, h: f32, stroke: &str, rx: f32) {
        let _ = write!(
            self.body,
            r#"<rect x="{x:.1}" y="{y:.1}" width="{:.1}" height="{:.1}" rx="{rx:.1}" fill="none" stroke="{}" stroke-width="2"/>"#,
            w.max(0.0),
            h.max(0.0),
            esc(stroke)
        );
    }

    pub fn line(&mut self, x1: f32, y1: f32, x2: f32, y2: f32, stroke: &str, width: f32) {
        let _ = write!(
            self.body,
            r#"<line x1="{x1:.1}" y1="{y1:.1}" x2="{x2:.1}" y2="{y2:.1}" stroke="{}" stroke-width="{width:.1}"/>"#,
            esc(stroke)
        );
    }

    /// A path from points: a line through them (`fill` none) or a closed
    /// area.
    pub fn path(&mut self, d: &str, stroke: &str, width: f32, fill: &str, opacity: f32) {
        let _ = write!(
            self.body,
            r#"<path d="{}" fill="{}" fill-opacity="{opacity:.2}" stroke="{}" stroke-width="{width:.1}" stroke-linejoin="round" stroke-linecap="round"/>"#,
            esc(d),
            esc(fill),
            esc(stroke)
        );
    }

    pub fn circle(&mut self, cx: f32, cy: f32, r: f32, fill: &str) {
        let _ = write!(
            self.body,
            r#"<circle cx="{cx:.1}" cy="{cy:.1}" r="{r:.1}" fill="{}"/>"#,
            esc(fill)
        );
    }

    /// One line of text (already [`drawable`]; escaped here).
    #[allow(clippy::too_many_arguments)]
    pub fn text(
        &mut self,
        x: f32,
        y: f32,
        size: f32,
        w: Weight,
        fill: &str,
        anchor: Anchor,
        text: &str,
    ) {
        let a = match anchor {
            Anchor::Start => "start",
            Anchor::Middle => "middle",
            Anchor::End => "end",
        };
        let _ = write!(
            self.body,
            r#"<text x="{x:.1}" y="{y:.1}" font-family="{FAMILY}" font-size="{size:.1}" font-weight="{}" fill="{}" text-anchor="{a}">{}</text>"#,
            w.css(),
            esc(fill),
            esc(text)
        );
    }

    /// Letter-spaced capitals (a kicker).
    pub fn kicker(&mut self, x: f32, y: f32, size: f32, fill: &str, text: &str) {
        let _ = write!(
            self.body,
            r#"<text x="{x:.1}" y="{y:.1}" font-family="{FAMILY}" font-size="{size:.1}" font-weight="600" fill="{}" letter-spacing="{:.1}">{}</text>"#,
            esc(fill),
            size * 0.18,
            esc(&text.to_uppercase())
        );
    }

    /// The site's mark (the web app's `Mark`), `size` px square at (x, y).
    pub fn mark(&mut self, x: f32, y: f32, size: f32, color: &str) {
        let k = size / 64.0;
        let _ = write!(
            self.body,
            r##"<g transform="translate({x:.1} {y:.1}) scale({k:.4})"><circle cx="32" cy="32" r="7.5" fill="#d97706"/><path d="M44.56 28.64A13 13 0 1 1 35.36 19.44" fill="none" stroke="{c}" stroke-width="3"/><path d="M51.80 26.69A20.5 20.5 0 1 1 37.31 12.20" fill="none" stroke="{c}" stroke-width="2.5" stroke-dasharray="5.4 2.6"/><path d="M59.05 24.75A28 28 0 1 1 39.25 4.95" fill="none" stroke="{c}" stroke-width="2" stroke-dasharray="2.2 2.6"/></g>"##,
            c = esc(color)
        );
    }

    pub fn finish(&self) -> String {
        format!(
            r#"<svg xmlns="http://www.w3.org/2000/svg" width="{w}" height="{h}" viewBox="0 0 {w} {h}">{}</svg>"#,
            self.body,
            w = self.w,
            h = self.h
        )
    }
}

/// The largest picture drawn (pixels a side).
pub const MAX_SIDE: u32 = 2400;

/// An SVG drawing rendered to PNG at its own size. Text uses the bundled
/// font only; images are never loaded.
pub fn png(svg: &str) -> anyhow::Result<Vec<u8>> {
    Ok(pixmap(svg)?.encode_png()?)
}

/// An SVG drawing rendered to pixels at its own size (as [`png`] draws it).
pub fn pixmap(svg: &str) -> anyhow::Result<tiny_skia::Pixmap> {
    let resolver = usvg::FontdbResolver::new({
        let db = fonts().db.clone();
        move || db
    });
    let opt = usvg::Options {
        font_family: FAMILY.into(),
        ..Default::default()
    };
    let resolvers = usvg::Resolvers {
        image_href: usvg::ImageHrefResolver {
            resolve_data: Box::new(|_, _, _, _| None),
            resolve_string: Box::new(|_, _, _| None),
        },
        font: &resolver,
    };
    let tree = usvg::Tree::from_str(svg, &opt, &resolvers)?;
    let size = tree.size().to_int_size();
    let (w, h) = (size.width(), size.height());
    anyhow::ensure!(
        w > 0 && h > 0 && w <= MAX_SIDE && h <= MAX_SIDE,
        "a picture of {w}×{h}"
    );
    let mut pixmap = tiny_skia::Pixmap::new(w, h).ok_or_else(|| anyhow::anyhow!("no pixmap"))?;
    resvg::render(
        &tree,
        tiny_skia::Transform::identity(),
        &mut pixmap.as_mut(),
    );
    Ok(pixmap)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn text_is_cleaned_and_escaped() {
        // Markup stays text; invisible characters, emoji and controls go.
        let t = drawable("<b>$WIF</b> 🚀 \u{200B}to\u{0007} the moon", 80);
        assert_eq!(t, "<b>$WIF</b> to the moon");
        assert_eq!(esc(&t), "&lt;b&gt;$WIF&lt;/b&gt; to the moon");
        assert_eq!(drawable("a  \n\t b", 10), "a b");
        assert_eq!(
            drawable(&"x".repeat(50), 10),
            format!("{}…", "x".repeat(10))
        );
        assert!(has_glyph('→') && has_glyph('…') && has_glyph('·'));
    }

    #[test]
    fn wrapping_fits_and_cuts() {
        let s =
            "How many of today's graduates are already dead, and how fast did their pools empty?";
        let lines = wrap(s, 40.0, Weight::SemiBold, 500.0, 2);
        assert_eq!(lines.len(), 2);
        for l in &lines {
            assert!(width(l, 40.0, Weight::SemiBold) <= 500.0, "{l}");
        }
        assert!(lines[1].ends_with('…'), "{lines:?}");
        let all = wrap(s, 20.0, Weight::Regular, 2000.0, 3);
        assert_eq!(all, vec![s.to_string()]);
        // A word longer than a line is cut, not left to overflow.
        let long = wrap(&"W".repeat(200), 30.0, Weight::Bold, 300.0, 2);
        assert!(long.iter().all(|l| width(l, 30.0, Weight::Bold) <= 300.0));
    }

    #[test]
    fn an_svg_renders_to_a_png_of_its_size_without_reading_anything() {
        let mut s = Svg::new(320, 200, ink::BG);
        s.mark(10.0, 10.0, 48.0, ink::TEXT);
        s.text(
            20.0,
            120.0,
            28.0,
            Weight::Bold,
            ink::GOLD,
            Anchor::Start,
            "62% → 0.4 SOL",
        );
        let png = png(&s.finish()).unwrap();
        assert_eq!(&png[..8], b"\x89PNG\r\n\x1a\n");
        let w = u32::from_be_bytes(png[16..20].try_into().unwrap());
        let h = u32::from_be_bytes(png[20..24].try_into().unwrap());
        assert_eq!((w, h), (320, 200));
        // An image reference (a file, a URL) is never loaded.
        let sneaky = r#"<svg xmlns="http://www.w3.org/2000/svg" xmlns:xlink="http://www.w3.org/1999/xlink" width="10" height="10"><image href="/etc/passwd" width="10" height="10"/><image xlink:href="https://example.com/x.png" width="10" height="10"/></svg>"#;
        assert!(png_ok(sneaky));
        // Nothing too big is drawn.
        assert!(
            super::png(r#"<svg xmlns="http://www.w3.org/2000/svg" width="9000" height="10"/>"#)
                .is_err()
        );
    }

    fn png_ok(svg: &str) -> bool {
        png(svg).is_ok()
    }

    #[test]
    fn text_is_drawn_with_the_bundled_font() {
        // Some ink where the text is, none where it isn't.
        let mut s = Svg::new(200, 60, "#000000");
        s.text(
            10.0,
            45.0,
            40.0,
            Weight::Bold,
            "#ffffff",
            Anchor::Start,
            "WWW",
        );
        let tree = usvg::Tree::from_str(
            &s.finish(),
            &usvg::Options::default(),
            &usvg::Resolvers {
                font: &usvg::FontdbResolver::new({
                    let db = fonts().db.clone();
                    move || db
                }),
                ..Default::default()
            },
        )
        .unwrap();
        let mut pm = tiny_skia::Pixmap::new(200, 60).unwrap();
        resvg::render(&tree, tiny_skia::Transform::identity(), &mut pm.as_mut());
        let lit = pm.pixels().iter().filter(|p| p.red() > 128).count();
        assert!(lit > 200, "{lit} pixels of text");
    }
}

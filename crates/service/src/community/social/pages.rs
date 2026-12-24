//! The pages X and Telegram unfurl: the web app's own `index.html` with
//! Open Graph and Twitter card tags put in its head on the server (every
//! value escaped), so a link to `/s/<id>` or `/brief/<date>` shows its card.
//! Nothing else changes: the page's scripts are the app's own files (the
//! Content-Security-Policy allows no inline script, and none is added); the
//! app reads the address and shows the share or the brief. Without a built
//! app (a brain with no web folder) a small page of its own carries the same
//! tags and a link to the site.

use super::render::esc;

/// What a page says about itself.
#[derive(Clone, Debug, PartialEq)]
pub struct Og {
    pub title: String,
    pub description: String,
    /// Absolute addresses.
    pub url: String,
    pub image: String,
    pub image_w: u32,
    pub image_h: u32,
    pub image_alt: String,
}

fn tags(og: &Og) -> String {
    let (t, d) = (esc(&og.title), esc(&og.description));
    let mut s = String::new();
    let meta_p = |s: &mut String, k: &str, v: &str| {
        s.push_str(&format!("<meta property=\"{k}\" content=\"{v}\" />\n"));
    };
    let meta_n = |s: &mut String, k: &str, v: &str| {
        s.push_str(&format!("<meta name=\"{k}\" content=\"{v}\" />\n"));
    };
    meta_n(&mut s, "description", &d);
    meta_p(&mut s, "og:type", "article");
    meta_p(&mut s, "og:site_name", "Matrioshka");
    meta_p(&mut s, "og:title", &t);
    meta_p(&mut s, "og:description", &d);
    meta_p(&mut s, "og:url", &esc(&og.url));
    meta_p(&mut s, "og:image", &esc(&og.image));
    meta_p(&mut s, "og:image:type", "image/png");
    meta_p(&mut s, "og:image:width", &og.image_w.to_string());
    meta_p(&mut s, "og:image:height", &og.image_h.to_string());
    meta_p(&mut s, "og:image:alt", &esc(&og.image_alt));
    meta_n(&mut s, "twitter:card", "summary_large_image");
    meta_n(&mut s, "twitter:title", &t);
    meta_n(&mut s, "twitter:description", &d);
    meta_n(&mut s, "twitter:image", &esc(&og.image));
    meta_n(&mut s, "twitter:image:alt", &esc(&og.image_alt));
    s
}

/// Removes the first `<tag …>…</tag>` (or the first element starting with
/// `open`) from `html`, case as written by Vite.
fn drop_between(html: &str, open: &str, close: &str) -> String {
    match html.find(open) {
        Some(a) => match html[a..].find(close) {
            Some(b) => format!("{}{}", &html[..a], &html[a + b + close.len()..]),
            None => html.to_string(),
        },
        None => html.to_string(),
    }
}

/// The page: `index` (the app's `index.html`) with its title and description
/// replaced and the tags added before `</head>`; or a small page of its own
/// when there's no app (or its page has no head).
pub fn page(index: Option<&str>, og: &Og, site: &str) -> String {
    let title = format!("<title>{}</title>\n", esc(&og.title));
    if let Some(html) = index
        && let Some(head_end) = html.find("</head>")
    {
        let mut h = html[..head_end].to_string();
        h = drop_between(&h, "<title>", "</title>");
        h = drop_between(&h, "<meta name=\"description\"", ">");
        return format!("{h}{title}{}{}", tags(og), &html[head_end..]);
    }
    format!(
        "<!doctype html>\n<html lang=\"en\">\n<head>\n<meta charset=\"UTF-8\" />\n<meta name=\"viewport\" content=\"width=device-width, initial-scale=1.0\" />\n{title}{}</head>\n<body>\n<main>\n<h1>{}</h1>\n<p>{}</p>\n<p><img src=\"{}\" alt=\"{}\" width=\"600\" /></p>\n<p><a href=\"{}/#/braincam\">Open the Brain Cam</a></p>\n</main>\n</body>\n</html>\n",
        tags(og),
        esc(&og.title),
        esc(&og.description),
        esc(&og.image),
        esc(&og.image_alt),
        esc(site),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    const INDEX: &str = r#"<!doctype html>
<html lang="en">
  <head>
    <meta charset="UTF-8" />
    <link rel="icon" type="image/svg+xml" href="/favicon.svg" />
    <meta name="viewport" content="width=device-width, initial-scale=1.0" />
    <meta name="description" content="Matrioshka: a two-speed brain." />
    <title>Matrioshka</title>
    <script type="module" crossorigin src="/assets/index-AbC123.js"></script>
    <link rel="stylesheet" crossorigin href="/assets/index-XyZ.css">
  </head>
  <body>
    <div id="root"></div>
  </body>
</html>"#;

    fn og(title: &str) -> Og {
        Og {
            title: title.into(),
            description: "Of 212 coins, 62% are dead.".into(),
            url: "https://pump-matrioshka.metavert.io/s/abc".into(),
            image: "https://pump-matrioshka.metavert.io/s/abc.png".into(),
            image_w: 1200,
            image_h: 630,
            image_alt: "The answer's card".into(),
        }
    }

    #[test]
    fn the_app_s_page_gets_the_tags_and_keeps_its_scripts() {
        let p = page(
            Some(INDEX),
            &og("“How many are dead?” · Ask the Brain"),
            "https://x",
        );
        assert!(p.contains(
            r#"<meta property="og:title" content="“How many are dead?” · Ask the Brain" />"#
        ));
        assert!(p.contains(r#"<meta property="og:image" content="https://pump-matrioshka.metavert.io/s/abc.png" />"#));
        assert!(p.contains(r#"<meta name="twitter:card" content="summary_large_image" />"#));
        assert!(p.contains(
            r#"<script type="module" crossorigin src="/assets/index-AbC123.js"></script>"#
        ));
        assert_eq!(p.matches("<title>").count(), 1);
        assert_eq!(p.matches("name=\"description\"").count(), 1);
        assert!(!p.contains("a two-speed brain"));
        // No inline script was added: the only script is the app's file.
        assert_eq!(p.matches("<script").count(), 1);
        assert!(p.find("og:title").unwrap() < p.find("</head>").unwrap());
    }

    #[test]
    fn every_value_is_escaped() {
        let p = page(
            Some(INDEX),
            &Og {
                description: r#""/><script>alert(1)</script><meta x=""#.into(),
                ..og(r#"</title><script>alert(1)</script>"#)
            },
            "https://x",
        );
        assert!(!p.contains("<script>alert"), "{p}");
        assert!(p.contains("&lt;/title&gt;&lt;script&gt;"));
        assert!(p.contains("&quot;/&gt;&lt;script&gt;"));
        assert_eq!(p.matches("<script").count(), 1);
    }

    #[test]
    fn without_the_app_a_small_page_carries_the_same_tags() {
        for index in [None, Some("<html><body>no head</body></html>")] {
            let p = page(
                index,
                &og("<b>Brief</b>"),
                "https://pump-matrioshka.metavert.io",
            );
            assert!(p.starts_with("<!doctype html>"));
            assert!(p.contains("og:image") && p.contains("twitter:card"));
            assert!(!p.contains("<b>") && !p.contains("<script"));
            assert!(p.contains(r#"href="https://pump-matrioshka.metavert.io/#/braincam""#));
        }
    }
}

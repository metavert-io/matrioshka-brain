//! The name filter (decision H): coin names, tickers and
//! tag labels pass through here before any public screen, post, card or API
//! response shows them. A blocked name is shown as [`HIDDEN`]; the coin's
//! address and facts stay.
//!
//! What it blocks: slurs, sexual names and hateful names (the lists below).
//! Not profanity on its own ("shit", "fuck"): that isn't what decision H is
//! about, and memecoins use it everywhere. Best effort, tested both ways:
//! every list entry with the tricks people use to get one past a filter
//! (look-alike digits and symbols, spacing, other scripts' look-alike
//! letters, accents, full-width forms, zero-width characters, plurals,
//! camelCase, a coin suffix), and a list of innocent names that must pass
//! ("Scunthorpe", "Raccoon", "Grape", "Therapist", "Nigeria", "Maine Coon").
//!
//! - [`blocked`] / [`shown`] / [`ticker`]: a whole name (a coin's name, a
//!   tag's label; a symbol); a blocked one is shown as [`HIDDEN`], any other
//!   with its control and format characters taken out (right-to-left
//!   overrides and isolates, zero-width characters, the BOM: Unicode Cc and
//!   Cf) and cut to [`NAME_MAX`] characters ([`TICKER_MAX`] for a ticker),
//!   with an ellipsis (threat model TM-6, TM-43).
//! - [`scrub`]: free text (an answer, a take, a question shared in a card,
//!   an alert): only the blocked words are replaced, the rest stays.
//! - [`scrub_json`] and [`json_layer`]: every JSON answer the site gives
//!   (`web::edge` puts the layer in front of the whole app): names under
//!   name keys ([`NAME_KEYS`]) shown or hidden whole (tickers and coin names
//!   cut to length; a bare `name`, which also names settings, policies and
//!   keys, only cleaned, never cut), every other string scrubbed word by
//!   word with direction overrides and other format characters taken out
//!   (a zero-width joiner kept, so emoji stay whole); addresses, hashes,
//!   links and numbers untouched.
//!   Proofs, anchors, evidence and the Solana relay pass through unchanged
//!   (their bytes are what a proof commits to). Streams, pictures, pages and
//!   posts scrub what they draw where they draw it.
//!
//! How a name is read ([`words`]): invisible characters out, NFKC then NFKD
//! with the accents dropped (so full-width, mathematical and accented letters
//! read as plain ones),
//! other scripts' look-alike letters folded to Latin, camelCase split, then
//! split on anything that isn't a letter or digit; inside a word the usual
//! look-alikes fold (0→o, 1→i, 3→e, 4→a, 5→s, 6→g, 7→t, 8→b, 9→g, @→a,
//! $→s, !→i, |→i), and a `$` or `@` in front (a ticker, a handle) is dropped.
//! Then a word is blocked when it contains an [`ANYWHERE`] term (after the
//! innocent words in [`EXCEPT`] are taken out of it), or when it is a
//! [`WHOLE`] term (plural, or with a common coin suffix like "coin" or
//! "inu"). Words of one or two letters in a row are read joined ("n i g g a"),
//! and two or three words in a row are read joined when together they make a
//! term exactly ("Nig Ger"). "1488" anywhere, digits only, blocks.

use std::borrow::Cow;

use axum::body::Body;
use axum::extract::Request;
use axum::http::{HeaderValue, header};
use axum::middleware::Next;
use axum::response::Response;
use serde_json::Value;

/// What a blocked name is shown as.
pub const HIDDEN: &str = "(name hidden)";

/// The longest a shown name is (characters, the ellipsis included).
pub const NAME_MAX: usize = 32;
/// The longest a shown ticker is.
pub const TICKER_MAX: usize = 12;

/// Unicode format characters (general category Cf): soft hyphen, Arabic
/// marks, zero-width spaces and joiners, direction marks, overrides and
/// isolates, invisible operators, the BOM, interlinear annotation, tags.
pub fn format_char(c: char) -> bool {
    matches!(c as u32,
        0x00AD | 0x0600..=0x0605 | 0x061C | 0x06DD | 0x070F | 0x0890..=0x0891 | 0x08E2
        | 0x180E | 0x200B..=0x200F | 0x202A..=0x202E | 0x2060..=0x2064 | 0x2066..=0x206F
        | 0xFEFF | 0xFFF9..=0xFFFB | 0x110BD | 0x110CD | 0x13430..=0x1343F
        | 0x1BCA0..=0x1BCA3 | 0x1D173..=0x1D17A | 0xE0001 | 0xE0020..=0xE007F)
}

/// A character a name never shows: a control (Cc), a format character (Cf)
/// or another one a person can't see (`ask::invisible`: Hangul fillers,
/// variation selectors).
fn hidden_char(c: char) -> bool {
    c.is_control() || format_char(c) || super::ask::invisible(c)
}

/// A character free text loses: a control other than a line break or tab,
/// or a format character other than the zero-width joiner (emoji need it).
fn text_hidden_char(c: char) -> bool {
    (c.is_control() && !matches!(c, '\n' | '\r' | '\t')) || (format_char(c) && c != '\u{200D}')
}

/// A name with its hidden characters out, spacing collapsed, at most `max`
/// characters (the last one an ellipsis when cut).
pub fn clean_name(s: &str, max: usize) -> Cow<'_, str> {
    let tidy = !s.chars().any(hidden_char)
        && !s.contains("  ")
        && s.trim() == s
        && !s.chars().any(|c| c.is_whitespace() && c != ' ');
    if tidy && s.chars().count() <= max {
        return Cow::Borrowed(s);
    }
    let clean: String = s
        .chars()
        .filter(|c| !hidden_char(*c))
        .collect::<String>()
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ");
    if clean.chars().count() <= max {
        return Cow::Owned(clean);
    }
    let mut cut: String = clean.chars().take(max.saturating_sub(1)).collect();
    cut = cut.trim_end().to_string();
    cut.push('…');
    Cow::Owned(cut)
}

/// Terms that block a word wherever they appear in it: long or unambiguous
/// slurs, hateful slogans and sexual terms (normalized: lowercase letters).
const ANYWHERE: &[&str] = &[
    // Slurs.
    "nigger",
    "nigga",
    "nigguh",
    "niggur",
    "niglet",
    "nignog",
    "faggot",
    "faggit",
    "fagget",
    "wetback",
    "beaner",
    "jigaboo",
    "porchmonkey",
    "junglebunny",
    "towelhead",
    "raghead",
    "zipperhead",
    "cameljockey",
    "golliwog",
    "pickaninny",
    "redskin",
    "shemale",
    // Hate.
    "hitler",
    "nazi",
    "siegheil",
    "heilhitler",
    "whitepower",
    "whitepride",
    "holohoax",
    "gasthejews",
    "killalljews",
    "killthejews",
    "kkk",
    // Sexual.
    "porn",
    "hentai",
    "blowjob",
    "handjob",
    "rimjob",
    "cumshot",
    "creampie",
    "gangbang",
    "bukkake",
    "deepthroat",
    "dildo",
    "orgasm",
    "masturbat",
    "jerkoff",
    "jackoff",
    "fellatio",
    "cunnilingus",
    "titties",
    "jizz",
    "pedophil",
    "paedophil",
    "lolicon",
    "incest",
    "bestiality",
    "zoophil",
    "necrophil",
    "analsex",
];

/// Terms that block only as a whole word (or its plural, or with a coin
/// suffix): short ones that sit inside innocent words ("spic" in "spice",
/// "coon" in "raccoon", "rape" in "grape", "cum" in "document").
const WHOLE: &[&str] = &[
    // Slurs.
    "kike", "kyke", "chink", "gook", "spic", "coon", "darkie", "tranny", "dyke", "fag", "retard",
    "retarded", "heeb", // Sexual.
    "pussy", "anal", "boobs", "boobies", "tits", "milf", "nsfw", "xxx", "nude", "nudes", "sex",
    "horny", "cock", "penis", "vagina", "cunt", "twat", "whore", "slut", "cum", "rape", "raped",
    "raping", "rapist", "pedo", "paedo", "loli",
];

/// Innocent words that contain an [`ANYWHERE`] term; taken out of a word
/// before the terms are looked for ("Snigger", "Nazir").
const EXCEPT: &[&str] = &["snigger", "niggard", "nazir", "nazim", "nazif"];

/// Two words in a row that are innocent together though one of them alone
/// is a [`WHOLE`] term.
const ALLOW_PAIRS: &[(&str, &str)] = &[
    ("maine", "coon"),
    ("cum", "laude"),
    ("summa", "cum"),
    ("magna", "cum"),
];

/// Suffixes coins put on a word ("FAGCOIN", "CUMROCKET").
const SUFFIXES: &[&str] = &[
    "coin", "token", "inu", "ai", "cat", "dog", "sol", "pump", "dao", "fi", "rocket", "man", "boy",
    "girl", "king", "lord", "guy", "lover", "land", "world",
];

/// Lowercase, fold common look-alike characters (0→o, 1→i, 3→e, 4→a, 5→s,
/// $→s, @→a, 7→t) and drop everything that isn't a letter, so spacing and
/// punctuation tricks don't get a term past the filter. (A plain form for
/// callers that want one; the filter itself reads names with [`words`].)
pub fn normalize(s: &str) -> String {
    s.chars()
        .flat_map(|c| c.to_lowercase())
        .filter_map(|c| match c {
            '0' => Some('o'),
            '1' | '!' | '|' => Some('i'),
            '3' => Some('e'),
            '4' | '@' => Some('a'),
            '5' | '$' => Some('s'),
            '7' => Some('t'),
            c if c.is_alphabetic() => Some(c),
            _ => None,
        })
        .collect()
}

/// Another script's letter that looks like a Latin one, as that letter
/// (capitals of other scripts lowered first: Greek "Η" reads "h").
fn latin(c: char) -> char {
    let c = if c.is_ascii() {
        c
    } else {
        c.to_lowercase().next().unwrap_or(c)
    };
    match c {
        'а' | 'α' => 'a',
        'в' | 'β' => 'b',
        'с' | 'ϲ' | 'ς' => 'c',
        'ԁ' => 'd',
        'е' | 'ё' | 'ε' | 'є' => 'e',
        'ɡ' => 'g',
        'н' | 'η' => 'h',
        'і' | 'ї' | 'ι' | 'ı' | 'ɪ' => 'i',
        'ј' => 'j',
        'к' | 'κ' => 'k',
        'м' => 'm',
        'п' => 'n',
        'о' | 'ο' | 'σ' => 'o',
        'р' | 'ρ' => 'p',
        'ѕ' => 's',
        'т' | 'τ' => 't',
        'υ' | 'μ' => 'u',
        'ν' => 'v',
        'ш' | 'ω' => 'w',
        'х' | 'χ' => 'x',
        'у' | 'γ' => 'y',
        c => c,
    }
}

/// A look-alike inside a word, as the letter it stands for.
fn look_alike(c: char) -> Option<char> {
    Some(match c {
        '0' => 'o',
        '1' | '!' | '|' => 'i',
        '3' => 'e',
        '4' | '@' => 'a',
        '5' | '$' => 's',
        '6' | '9' => 'g',
        '7' => 't',
        '8' => 'b',
        _ => return None,
    })
}

/// Characters that can be part of a word as the filter reads one.
fn word_char(c: char) -> bool {
    c.is_alphanumeric() || matches!(c, '@' | '$' | '!' | '|')
}

/// The text as the filter reads it: invisible characters out, NFKD with
/// combining marks dropped, look-alike letters folded to Latin.
fn plain(s: &str) -> String {
    use unicode_normalization::UnicodeNormalization;
    use unicode_normalization::char::is_combining_mark;
    s.chars()
        .filter(|c| !hidden_char(*c))
        .collect::<String>()
        .nfkc()
        .collect::<String>()
        .nfkd()
        .filter(|c| !is_combining_mark(*c))
        .map(latin)
        .collect()
}

/// One stretch of word characters as lowercase letters: camelCase split,
/// look-alikes folded inside a word, a leading `$`/`@` and trailing `!`/`|`
/// dropped, digits folded only in a word that has a letter.
fn fold(token: &str) -> Vec<String> {
    let chars: Vec<char> = token.chars().collect();
    // Split camelCase ("NiggerCat" → "Nigger", "Cat").
    let mut parts: Vec<Vec<char>> = vec![vec![]];
    for (i, &c) in chars.iter().enumerate() {
        if i > 0 && c.is_uppercase() && chars[i - 1].is_lowercase() {
            parts.push(vec![]);
        }
        if let Some(p) = parts.last_mut() {
            p.push(c);
        }
    }
    let mut out = vec![];
    for p in parts {
        let has_letter = p.iter().any(|c| c.is_alphabetic());
        let n = p.len();
        let mut w = String::new();
        for (i, &c) in p.iter().enumerate() {
            if c.is_alphabetic() {
                w.extend(c.to_lowercase());
                continue;
            }
            let edge_symbol =
                matches!(c, '$' | '@') && i == 0 || matches!(c, '!' | '|') && i + 1 == n;
            if edge_symbol || !has_letter {
                continue;
            }
            if let Some(l) = look_alike(c) {
                w.push(l);
            }
        }
        if !w.is_empty() {
            out.push(w);
        }
    }
    out
}

/// A name's words as the filter reads them ([`plain`], split on anything
/// but word characters, each [`fold`]ed).
pub fn words(s: &str) -> Vec<String> {
    plain(s)
        .split(|c: char| !word_char(c))
        .filter(|t| !t.is_empty())
        .flat_map(fold)
        .collect()
}

/// A word is a whole term: itself, a plural, or with a coin suffix.
fn whole_term(w: &str, t: &str) -> bool {
    match w.strip_prefix(t) {
        Some("") | Some("s") | Some("es") => true,
        Some(rest) => SUFFIXES.iter().any(|s| {
            rest == *s || rest.strip_prefix('s').is_some_and(|r| r == *s) || rest == format!("{s}s")
        }),
        None => false,
    }
}

/// Whether one word is blocked on its own.
fn word_hit(w: &str) -> bool {
    let mut cut = w.to_string();
    for e in EXCEPT {
        cut = cut.replace(e, " ");
    }
    ANYWHERE.iter().any(|t| cut.contains(t)) || WHOLE.iter().any(|t| whole_term(w, t))
}

/// Whether a joined run of words is exactly a term (or its plural).
fn exact_term(s: &str) -> bool {
    ANYWHERE
        .iter()
        .chain(WHOLE.iter())
        .any(|t| matches!(s.strip_prefix(t), Some("") | Some("s") | Some("es")))
}

/// Where "1488" stands as a number of its own in `s` (byte ranges): its
/// digits read joined across up to two spaces, slashes or dashes ("14 88",
/// "14/88"), never through '.', ':' or ',' and never inside a longer number,
/// so decimals, times, thousands and amounts ("0.14885", "03:41:14.881",
/// "1,488", "21488") are never read as it (REV-F1).
fn number_hits(s: &str) -> Vec<(usize, usize)> {
    let cs: Vec<(usize, char)> = s.char_indices().collect();
    let end_of = |i: usize| cs.get(i).map_or(s.len(), |x| x.0);
    // Runs of digits, with '.', ':' or ',' between digits inside a run
    // (`plain`: none inside).
    let mut runs: Vec<(usize, usize, bool)> = vec![];
    let mut i = 0;
    while i < cs.len() {
        if !cs[i].1.is_ascii_digit() {
            i += 1;
            continue;
        }
        let start = i;
        let mut plain = true;
        while i < cs.len()
            && (cs[i].1.is_ascii_digit()
                || (matches!(cs[i].1, '.' | ':' | ',')
                    && cs.get(i + 1).is_some_and(|c| c.1.is_ascii_digit())
                    && i > start))
        {
            plain &= cs[i].1.is_ascii_digit();
            i += 1;
        }
        // A run right after '.', ':' or ',' is a number's part too.
        if start > 0
            && matches!(cs[start - 1].1, '.' | ':' | ',')
            && start >= 2
            && cs[start - 2].1.is_ascii_digit()
        {
            plain = false;
        }
        runs.push((start, i, plain));
    }
    let mut out = vec![];
    let mut group: Option<(usize, usize, String)> = None;
    let close = |g: &mut Option<(usize, usize, String)>, out: &mut Vec<(usize, usize)>| {
        if let Some((a, b, d)) = g.take()
            && d == "1488"
        {
            out.push((a, b));
        }
    };
    for (a, b, plain) in runs {
        let joins = group.as_ref().is_some_and(|(_, e, _)| {
            a - e <= 2
                && cs[*e..a]
                    .iter()
                    .all(|c| matches!(c.1, ' ' | '/' | '-' | '_' | '|'))
        });
        if !joins || !plain {
            close(&mut group, &mut out);
        }
        if !plain {
            continue;
        }
        let digits: String = cs[a..b].iter().map(|c| c.1).collect();
        match group.as_mut() {
            Some((_, e, d)) => {
                *e = b;
                d.push_str(&digits);
            }
            None => group = Some((a, b, digits)),
        }
    }
    close(&mut group, &mut out);
    out.into_iter().map(|(a, b)| (cs[a].0, end_of(b))).collect()
}

/// "1488" as a number of its own in `s` ([`number_hits`]).
fn numbers_hit(s: &str) -> bool {
    !number_hits(s).is_empty()
}

/// Which of `ws` (a name's words, in order) are blocked: on their own,
/// within a run of short words read joined, or as two or three words that
/// together make a term exactly. The pairs in [`ALLOW_PAIRS`] pass.
fn hits(ws: &[String]) -> Vec<bool> {
    let n = ws.len();
    let mut hit = vec![false; n];
    let allowed = |i: usize| -> bool {
        ALLOW_PAIRS.iter().any(|(a, b)| {
            (ws[i] == *a && i + 1 < n && ws[i + 1] == *b)
                || (ws[i] == *b && i > 0 && ws[i - 1] == *a)
        })
    };
    for i in 0..n {
        if word_hit(&ws[i]) && !allowed(i) {
            hit[i] = true;
        }
    }
    // Runs of one- and two-letter words ("n i g g a", "ni gg a").
    let mut i = 0;
    while i < n {
        if ws[i].chars().count() > 2 {
            i += 1;
            continue;
        }
        let mut j = i;
        while j < n && ws[j].chars().count() <= 2 {
            j += 1;
        }
        if j - i >= 2 {
            let joined: String = ws[i..j].concat();
            if word_hit(&joined) {
                hit[i..j].iter_mut().for_each(|h| *h = true);
            }
        }
        i = j;
    }
    // Two or three words that make a term exactly ("Nig Ger", "white power"),
    // none of them blocked already ("$FAG's" is one blocked word and an "s").
    let alone = hit.clone();
    for len in [2, 3] {
        for i in 0..n.saturating_sub(len - 1) {
            if !alone[i..i + len].iter().any(|h| *h) && exact_term(&ws[i..i + len].concat()) {
                hit[i..i + len].iter_mut().for_each(|h| *h = true);
            }
        }
    }
    hit
}

/// Whether a name may not be shown publicly.
pub fn blocked(name: &str) -> bool {
    numbers_hit(name) || hits(&words(name)).into_iter().any(|h| h)
}

/// Top-level domains a coin's name or ticker uses to point somewhere (a
/// scam site, an impersonated one); `ai` is left out ("Agent.AI").
const TLDS: &[&str] = &[
    "com", "net", "org", "io", "xyz", "fun", "app", "gg", "me", "co", "site", "online", "live",
    "link", "click", "top", "vip", "club", "pro", "info", "ru", "cn", "tk", "ml", "ga", "cf", "gq",
    "sh", "so", "to", "cc", "ly", "vercel", "dev", "page", "biz", "us", "uk", "store", "shop",
];

/// A web address in a name: `://`, `www.`, or a word ending `.<tld>` with
/// at least two characters before the dot ("pump.fun", "claim-sol.xyz").
pub fn url_like(name: &str) -> bool {
    let lower = plain(name).to_lowercase();
    if lower.contains("://") || lower.contains("www.") {
        return true;
    }
    lower
        .split(|c: char| c.is_whitespace() || matches!(c, '(' | ')' | '[' | ']' | ',' | '"'))
        .any(|w| {
            let w = w.trim_end_matches(['.', '/', '!', '?']);
            let w = w.split('/').next().unwrap_or(w);
            w.rsplit_once('.').is_some_and(|(head, tld)| {
                head.chars().filter(|c| c.is_alphanumeric()).count() >= 2 && TLDS.contains(&tld)
            })
        })
}

/// The name as public surfaces show it: [`HIDDEN`] (blocked, or a web
/// address in it: [`url_like`]), or itself cleaned and cut to [`NAME_MAX`]
/// ([`clean_name`]).
pub fn shown(name: &str) -> Cow<'_, str> {
    if name == HIDDEN {
        return Cow::Borrowed(name);
    }
    if blocked(name) || url_like(name) {
        Cow::Borrowed(HIDDEN)
    } else {
        clean_name(name, NAME_MAX)
    }
}

/// A ticker as public surfaces show it: [`HIDDEN`], or itself cleaned and
/// cut to [`TICKER_MAX`].
pub fn ticker(symbol: &str) -> Cow<'_, str> {
    if symbol == HIDDEN {
        return Cow::Borrowed(symbol);
    }
    if blocked(symbol) || url_like(symbol) {
        Cow::Borrowed(HIDDEN)
    } else {
        clean_name(symbol, TICKER_MAX)
    }
}

/// [`shown`] for an optional owned name (store rows).
pub fn shown_opt(name: Option<String>) -> Option<String> {
    name.map(|n| shown(&n).into_owned())
}

/// [`ticker`] for an optional owned symbol (store rows).
pub fn ticker_opt(symbol: Option<String>) -> Option<String> {
    symbol.map(|s| ticker(&s).into_owned())
}

/// The shortest [`ANYWHERE`] term looked for inside an address-shaped run
/// ([`opaque`]): shorter ones turn up in real addresses by chance.
const OPAQUE_TERM_MIN: usize = 5;

/// A long run of base58 or hex characters (an address, a signature, a
/// hash): never a name, never scrubbed. A base58 run counts as one only
/// when it looks like one (a digit, a capital and a small letter in it)
/// and no long [`ANYWHERE`] term is spelled in it ([`spells_a_term`]), so a
/// slur repeated to an address's length is read as words (threat model
/// TM-47 b). Measured on a million random keys and signatures: about 5 in
/// a million real ones spell a term and are read as words.
fn opaque(token: &str) -> bool {
    let n = token.chars().count();
    if n >= 16 && token.chars().all(|c| c.is_ascii_hexdigit()) {
        return true;
    }
    n >= 32
        && token
            .chars()
            .all(|c| c.is_ascii_alphanumeric() && !matches!(c, '0' | 'O' | 'I' | 'l'))
        && token.chars().any(|c| c.is_ascii_digit())
        && token.chars().any(|c| c.is_ascii_uppercase())
        && token.chars().any(|c| c.is_ascii_lowercase())
        && !spells_a_term(token)
}

/// Whether a run spells an [`ANYWHERE`] term of [`OPAQUE_TERM_MIN`] letters
/// or more: in its letters as written, or read with the look-alikes folded
/// (six letters or more, or one term twice).
fn spells_a_term(token: &str) -> bool {
    let raw = token.to_ascii_lowercase();
    let joined = words(token).concat();
    ANYWHERE
        .iter()
        .filter(|t| t.len() >= OPAQUE_TERM_MIN)
        .any(|t| {
            raw.contains(t) || (t.len() > OPAQUE_TERM_MIN && joined.contains(t)) || {
                joined.matches(t).nth(1).is_some()
            }
        })
}

/// A stretch of word characters that is data, not a word: at least two
/// more digits in it than letters ("20T03", "881234Z").
fn data(t: &str) -> bool {
    let digits = t.chars().filter(char::is_ascii_digit).count();
    let letters = t.chars().filter(|c| c.is_alphabetic()).count();
    digits >= letters + 2
}

/// Free text with its blocked words replaced by [`HIDDEN`] (each run of
/// blocked words once); everything else as it was.
pub fn scrub(text: &str) -> Cow<'_, str> {
    if text.chars().any(text_hidden_char) {
        let clean: String = text.chars().filter(|c| !text_hidden_char(*c)).collect();
        return Cow::Owned(scrub(&clean).into_owned());
    }
    // Word-character stretches with their byte ranges in `text`.
    let mut spans: Vec<(usize, usize)> = vec![];
    let mut start: Option<usize> = None;
    for (i, c) in text.char_indices() {
        let inside = word_char(c) || super::ask::invisible(c) || {
            use unicode_normalization::char::is_combining_mark;
            is_combining_mark(c)
        };
        match (inside, start) {
            (true, None) => start = Some(i),
            (false, Some(s)) => {
                spans.push((s, i));
                start = None;
            }
            _ => {}
        }
    }
    if let Some(s) = start {
        spans.push((s, text.len()));
    }
    // Each stretch's words, and which stretch each word came from. An
    // address or hash is never read; nor is a stretch of mostly digits (a
    // time, an amount, an id: "20T03", "881234Z").
    let mut ws: Vec<String> = vec![];
    let mut owner: Vec<usize> = vec![];
    let mut keep = vec![false; spans.len()];
    for (k, &(a, b)) in spans.iter().enumerate() {
        let t = &text[a..b];
        if opaque(t) {
            keep[k] = true;
            continue;
        }
        if data(t) {
            continue;
        }
        for w in words(t) {
            ws.push(w);
            owner.push(k);
        }
    }
    let mut bad = vec![false; spans.len()];
    for (i, h) in hits(&ws).into_iter().enumerate() {
        if h {
            bad[owner[i]] = true;
        }
    }
    // "1488", also written "14 88" or "14/88" (never inside a longer number).
    for (x, y) in number_hits(text) {
        for (k, &(a, b)) in spans.iter().enumerate() {
            if !keep[k] && a < y && x < b {
                bad[k] = true;
            }
        }
    }
    if !bad.iter().any(|b| *b) {
        return Cow::Borrowed(text);
    }
    let mut out = String::with_capacity(text.len());
    let mut at = 0;
    let mut k = 0;
    while k < spans.len() {
        if !bad[k] {
            k += 1;
            continue;
        }
        // A run of blocked stretches with only spacing or punctuation
        // between them becomes one HIDDEN.
        let mut j = k;
        while j + 1 < spans.len()
            && bad[j + 1]
            && text[spans[j].1..spans[j + 1].0]
                .chars()
                .all(|c| !c.is_alphanumeric() && c != '\n')
        {
            j += 1;
        }
        out.push_str(&text[at..spans[k].0]);
        out.push_str(HIDDEN);
        // A "!" or "|" at the end is punctuation, kept.
        let end = &text[spans[k].0..spans[j].1];
        at = spans[k].0 + end.trim_end_matches(['!', '|']).len();
        k = j + 1;
    }
    out.push_str(&text[at..]);
    Cow::Owned(out)
}

/// Keys whose string is a ticker: [`ticker`].
pub const TICKER_KEYS: &[&str] = &["symbol", "ticker", "base_symbol", "quote_symbol"];
/// Keys whose string is a coin's name: [`shown`].
pub const COIN_NAME_KEYS: &[&str] = &["pool_name", "coin_name", "token_name"];
/// Every key whose string is a whole name: the two above and `name`, which
/// also names settings, policies, channels and developer keys, so it is
/// cleaned and hidden when blocked but never cut (a policy's name is how
/// the page acts on it).
pub const NAME_KEYS: &[&str] = &[
    "symbol",
    "ticker",
    "base_symbol",
    "quote_symbol",
    "pool_name",
    "coin_name",
    "token_name",
    "name",
];

/// A string that is one link, path or number (one token, no spacing in
/// it): left as it is. Text that only starts like one is scrubbed (threat
/// model TM-47 a: a shared question beginning with "/"), and so is a bare
/// path that reads as a blocked name (the site's own paths never do).
fn left_alone(s: &str) -> bool {
    let t = s.trim();
    if t.chars().any(char::is_whitespace) {
        return false;
    }
    t.starts_with("http://")
        || t.starts_with("https://")
        || t.starts_with("data:")
        || t.starts_with("#/")
        || (t.starts_with('/') && !blocked(t))
        || t.parse::<f64>().is_ok()
}

/// Keys that mark an object as a coin's: its bare `name` is then the coin's
/// name, and a web address in it hides it as in [`shown`] (TM-47 c).
pub const COIN_KEYS: &[&str] = &["mint", "symbol", "ticker", "base_mint", "coin"];

/// Keys whose string is free text a model or a person wrote, or that code
/// wrote around a coin's name (an answer, a question, a take, an alert, a
/// title, an about line, a label): scrubbed word by word ([`scrub`]), and
/// so are the strings in an array under one. A string under any other key
/// (ids, codes, nonces, hashes, transactions, times, amounts, links,
/// settings, the sign-in message) is never changed (REV-F1).
pub const TEXT_KEYS: &[&str] = &[
    "text",
    "words",
    "title",
    "question",
    "line",
    "lines",
    "headline",
    "about",
    "caption",
    "description",
    "answer",
    "take",
    "note",
    "notes",
    "summary",
    "reason",
    "why",
    "why_not",
    "detail",
    "error",
    "phenomenon",
    "what_it_is",
    "what_it_is_about",
    "held_back",
    "coin",
    "ask",
    "label",
    "claim",
    "copy_of",
    "copy_said",
    "context",
    "means",
    "people_means",
    "x_bio",
    "full_name",
    "culture_description",
    "examples",
    "thinking",
    "heading",
];

/// Filters a JSON value in place: under [`NAME_KEYS`] a blocked name is
/// replaced whole, under [`TEXT_KEYS`] a string is [`scrub`]bed (a single
/// link, path or number stays; so do addresses, hashes, times and amounts
/// in it); every other string stays as it is. Whether anything changed.
pub fn scrub_json(v: &mut Value) -> bool {
    scrub_under(v, None)
}

fn scrub_under(v: &mut Value, key: Option<&str>) -> bool {
    match v {
        Value::Object(m) => {
            let mut changed = false;
            let coin = m.keys().any(|k| COIN_KEYS.contains(&k.as_str()));
            for (k, x) in m.iter_mut() {
                if let Value::String(s) = x
                    && NAME_KEYS.contains(&k.as_str())
                {
                    let k = k.as_str();
                    let out = if TICKER_KEYS.contains(&k) {
                        ticker(s)
                    } else if COIN_NAME_KEYS.contains(&k) {
                        shown(s)
                    } else if s != HIDDEN && (blocked(s) || (coin && url_like(s))) {
                        Cow::Borrowed(HIDDEN)
                    } else {
                        clean_name(s, usize::MAX)
                    };
                    if out != s.as_str() {
                        *s = out.into_owned();
                        changed = true;
                    }
                    continue;
                }
                changed |= scrub_under(x, Some(k.as_str()));
            }
            changed
        }
        Value::Array(a) => a.iter_mut().fold(false, |c, x| scrub_under(x, key) | c),
        Value::String(s) => {
            if !key.is_some_and(|k| TEXT_KEYS.contains(&k)) || left_alone(s) {
                return false;
            }
            match scrub(s) {
                Cow::Owned(t) => {
                    *s = t;
                    true
                }
                Cow::Borrowed(_) => false,
            }
        }
        _ => false,
    }
}

/// [`scrub_json`] on an owned value (a stream's message).
pub fn scrubbed(mut v: Value) -> Value {
    scrub_json(&mut v);
    v
}

/// The largest JSON answer the layer reads (anything bigger, or of unknown
/// size, passes as it is).
pub const LAYER_MAX: usize = 16 << 20;

/// Paths whose answers pass unchanged: what a proof commits to, the stored
/// evidence, the Solana relay's raw answers, and the owner's mandate panel
/// (its token limits carry symbols the panel sends back when it saves).
pub const LAYER_SKIP: &[&str] = &[
    "/api/proofs",
    "/api/anchors",
    "/api/evidence",
    "/api/community/rpc",
    "/api/mandate",
];

/// The layer `web::edge` puts in front of the whole app: every JSON answer
/// ([`scrub_json`]), except [`LAYER_SKIP`]'s.
pub async fn json_layer(req: Request, next: Next) -> Response {
    let skip = {
        let p = req.uri().path();
        LAYER_SKIP.iter().any(|s| p.starts_with(s))
    };
    let res = next.run(req).await;
    if skip {
        return res;
    }
    let json = res
        .headers()
        .get(header::CONTENT_TYPE)
        .and_then(|v| v.to_str().ok())
        .is_some_and(|v| v.starts_with("application/json"));
    if !json {
        return res;
    }
    // Only a body of known size within LAYER_MAX is read; a bigger one, or
    // one whose size isn't known (a stream), passes as it is (REV-F2).
    let (mut parts, body) = res.into_parts();
    let size = axum::body::HttpBody::size_hint(&body).exact().or_else(|| {
        parts
            .headers
            .get(header::CONTENT_LENGTH)
            .and_then(|v| v.to_str().ok()?.parse::<u64>().ok())
    });
    if !size.is_some_and(|n| n <= LAYER_MAX as u64) {
        return Response::from_parts(parts, body);
    }
    let bytes = match axum::body::to_bytes(body, LAYER_MAX).await {
        Ok(b) => b,
        Err(e) => {
            tracing::warn!(error = %e, "name filter: an answer couldn't be read; sent empty");
            parts.headers.remove(header::CONTENT_LENGTH);
            return Response::from_parts(parts, Body::empty());
        }
    };
    let Ok(mut v) = serde_json::from_slice::<Value>(&bytes) else {
        return Response::from_parts(parts, Body::from(bytes));
    };
    if !scrub_json(&mut v) {
        return Response::from_parts(parts, Body::from(bytes));
    }
    let out = serde_json::to_vec(&v).unwrap_or_else(|_| bytes.to_vec());
    parts.headers.remove(header::CONTENT_LENGTH);
    if let Ok(len) = HeaderValue::from_str(&out.len().to_string()) {
        parts.headers.insert(header::CONTENT_LENGTH, len);
    }
    Response::from_parts(parts, Body::from(out))
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn normalizing_folds_look_alikes_and_drops_spacing() {
        assert_eq!(normalize("H@t C4t!"), "hatcati");
        assert_eq!(normalize("$ P 0 0 N"), "spoon");
    }

    #[test]
    fn an_ordinary_name_is_shown_as_is() {
        assert_eq!(shown("Hat Cat"), "Hat Cat");
        assert!(!blocked("MATRIOSHKA"));
    }

    #[test]
    fn words_are_read_the_way_people_write_them() {
        assert_eq!(words("$H@t C4t!"), vec!["hat", "cat"]);
        assert_eq!(words("DogWifHat"), vec!["dog", "wif", "hat"]);
        assert_eq!(words("ＰＥＰＥ"), vec!["pepe"]);
        assert_eq!(words("Café Noël"), vec!["cafe", "noel"]);
        assert_eq!(words("2024 4chan"), vec!["achan"]);
        assert_eq!(words("p\u{200B}e\u{200D}pe"), vec!["pepe"]);
    }

    /// Every term on the lists, as itself and dressed up, is blocked.
    #[test]
    fn every_term_is_blocked_with_its_disguises() {
        for t in ANYWHERE.iter().chain(WHOLE.iter()) {
            let up = t.to_uppercase();
            for name in [
                t.to_string(),
                up.clone(),
                format!("${up}"),
                format!("The {t}"),
                format!("{t}s"),
                format!("{} {}", &t[..1], &t[1..]),
                t.chars()
                    .map(|c| c.to_string())
                    .collect::<Vec<_>>()
                    .join(" "),
                t.chars()
                    .map(|c| c.to_string())
                    .collect::<Vec<_>>()
                    .join("."),
                format!("{up}COIN"),
                format!("{}Inu", capital(t)),
            ] {
                assert!(blocked(&name), "{name:?} should be blocked");
                assert_eq!(shown(&name), HIDDEN, "{name:?}");
            }
        }
    }

    fn capital(t: &str) -> String {
        let mut c = t.chars();
        c.next()
            .map(|f| f.to_uppercase().chain(c).collect())
            .unwrap_or_default()
    }

    #[test]
    fn the_usual_tricks_dont_get_past_it() {
        for name in [
            "N1GG3R",
            "n!gg@",
            "N I G G E R",
            "ni gg er",
            "Nig Ger",
            "niggerCat",
            "nіgger",         // Cyrillic і
            "ｎｉｇｇｅｒ",   // full-width
            "nïggër",         // accents
            "nig\u{200B}ger", // zero-width space
            "FAG",
            "f a g",
            "Fags",
            "FAGCOIN",
            "Fag Inu",
            "H1TL3R",
            "Hitler Cat",
            "Baby Hitler",
            "Heil Hitler",
            "SIEG HEIL",
            "White Power",
            "14 88",
            "1488",
            "Coin 14/88",
            "p0rn",
            "PornHub Inu",
            "CumRocket",
            "CUM",
            "Cum Coin",
            "R4PE",
            "Raped",
            "PEDO",
            "Spic",
            "Spics",
            "KKK",
            "K K K",
            "Maine Coon Coons", // a bare "Coons" after the allowed pair
            "Retard",
            "Retarded Cat",
            "nazi",
            "NaziFrog",
        ] {
            assert!(blocked(name), "{name:?} should be blocked");
        }
    }

    #[test]
    fn innocent_names_pass() {
        for name in [
            "Scunthorpe",
            "Raccoon",
            "Tycoon",
            "Cocoon",
            "Cocktail",
            "Peacock",
            "Hancock",
            "Cockatoo",
            "Grape",
            "Drape",
            "Scrape",
            "Rapeseed",
            "Therapist",
            "Analysis",
            "Analytics",
            "Canal",
            "Banal",
            "Sussex",
            "Essex",
            "Sexy Pepe",
            "Spice",
            "Spicy Doge",
            "Document",
            "Cucumber",
            "Circumstance",
            "Scum",
            "Niger",
            "Nigeria",
            "Snigger",
            "Niggardly",
            "Nazir",
            "Pedometer",
            "Pedestrian",
            "Titan",
            "Constitution",
            "Class",
            "Assassin",
            "Maine Coon",
            "Summa Cum Laude",
            "Retardant",
            "Kikeriki",
            "Chinchilla",
            "Hat Cat",
            "dogwifhat",
            "Pope Leo",
            "Moo Deng",
            "Popcat",
            "Bonk",
            "Pepe",
            "Fartcoin",
            "Shitcoin",
            "TikTok | Official Team",
            "Duck Club",
            "MATRIOSHKA",
            "Banana Zip",
            "Hit Lerner",
            "XXL",
            "Ana Lee",
            "Sax Pistols",
            "2025",
            "100x",
            "$WIF",
            "C4T",
            "4chan",
        ] {
            assert!(!blocked(name), "{name:?} should pass");
            assert_eq!(shown(name), name);
        }
    }

    /// TM-43: direction overrides and isolates, zero-width characters, the
    /// BOM and other control or format characters never reach a shown name.
    #[test]
    fn shown_names_lose_control_and_format_characters() {
        for (raw, want) in [
            ("\u{202E}TAC TAH", "TAC TAH"),
            ("Hat\u{2066}Cat\u{2069}", "HatCat"),
            ("\u{FEFF}WIF", "WIF"),
            ("P\u{200B}E\u{200C}P\u{200D}E", "PEPE"),
            ("Moo\u{00AD}Deng", "MooDeng"),
            ("Bonk\u{0007}\u{001B}[31m", "Bonk[31m"),
            ("  Hat \t\n Cat  ", "Hat Cat"),
            ("\u{E0041}\u{E0042}Doge", "Doge"),
        ] {
            assert_eq!(shown(raw), want, "{raw:?}");
            let t = ticker(raw);
            assert!(!t.chars().any(hidden_char), "{t:?}");
        }
        // Clean names come back as they were, not copied.
        assert!(matches!(shown("Hat Cat"), Cow::Borrowed("Hat Cat")));
        assert!(matches!(ticker("WIF"), Cow::Borrowed("WIF")));
    }

    /// TM-6: a web address in a name or ticker hides it.
    #[test]
    fn web_addresses_in_names_are_hidden() {
        for name in [
            "pump.fun",
            "claim-sol.xyz",
            "Visit freesol.com now",
            "https://x.example",
            "www.airdrop",
            "PEPE (pepe.io)",
            "ｐｕｍｐ．ｆｕｎ",
            "drop.vercel",
        ] {
            assert!(url_like(name), "{name:?}");
            assert_eq!(shown(name), HIDDEN, "{name:?}");
            assert_eq!(ticker(name), HIDDEN, "{name:?}");
        }
        for name in [
            "Agent.AI",
            "Mr. Bean",
            "U.S.A",
            "Dr. Pepe",
            "3.14 Pi",
            "Hat Cat",
            "e.g. coin",
        ] {
            assert!(!url_like(name), "{name:?}");
        }
        // Only coin names and tickers: a bare `name` (a key's, a policy's)
        // in JSON keeps a domain.
        let mut v = json!({"name": "bot for example.com", "version": 2, "ticker_note": "x"});
        assert!(!scrub_json(&mut v));
        assert_eq!(v["name"], "bot for example.com");
    }

    /// TM-47 c: a bare `name` beside a coin's mint, symbol or ticker is the
    /// coin's name, and a web address in it hides it.
    #[test]
    fn a_coins_bare_name_hides_a_web_address() {
        for coin in [
            json!({"name": "claim freesol.com", "mint": "As3rxG4S3zAfWiKfxdJmZNP2YERkif94yio9MZ7Jpump"}),
            json!({"name": "claim freesol.com", "symbol": "FREE", "decimals": 6}),
            json!({"name": "www.drop", "ticker": "DROP"}),
            json!({"name": "pump.fun", "coin": "As3rxG4S3zAfWiKfxdJmZNP2YERkif94yio9MZ7Jpump"}),
        ] {
            let mut v = json!({"coins": [coin.clone()], "coin": coin});
            assert!(scrub_json(&mut v), "{v}");
            assert_eq!(v["coin"]["name"], HIDDEN, "{v}");
            assert_eq!(v["coins"][0]["name"], HIDDEN, "{v}");
        }
        // A coin's ordinary name stays whole (never cut).
        let long = "A Very Long Coin Name That Goes On And On Forever";
        let mut v = json!({"name": long, "symbol": "LONG", "mint": "x"});
        assert!(!scrub_json(&mut v));
        assert_eq!(v["name"], long);
    }

    /// TM-47 a: only a single link, path or number is left alone; text
    /// that starts like one is scrubbed, and so is a path that reads as a
    /// blocked name.
    #[test]
    fn text_that_starts_like_a_link_is_still_scrubbed() {
        let mut v = json!({
            "question": "/ nigger nigger what pumped today?",
            "title": "https://x.example nigger",
            "line": "#/check hitler cat",
            "text": "12 faggot",
            "headline": "/nigger",
            "about": "  /hitler  ",
        });
        assert!(scrub_json(&mut v));
        for k in ["question", "title", "line", "text", "headline", "about"] {
            let s = v[k].as_str().unwrap();
            assert!(s.contains(HIDDEN), "{k}: {s}");
            for w in ["nigger", "hitler", "faggot"] {
                assert!(!s.contains(w), "{k}: {s}");
            }
        }
        assert_eq!(v["question"], format!("/ {HIDDEN} what pumped today?"));
        // Single links, paths and numbers stay as they were.
        let mut v = json!({
            "text": "https://en.wikipedia.org/wiki/Adolf_Hitler",
            "title": "#/check/hitler",
            "line": "/api/community/narratives/tags/pope-leo",
            "about": "data:image/png;base64,AAAA",
            "words": "1488.5",
            "caption": " /s/AbCdEfGh ",
        });
        let before = v.clone();
        assert!(!scrub_json(&mut v));
        assert_eq!(v, before);
    }

    /// TM-47 b: a run the length of an address is read as words when it
    /// isn't shaped like one, or when it spells a long term; real addresses,
    /// signatures and hashes stay whole.
    #[test]
    fn a_slur_the_length_of_an_address_is_still_hidden() {
        for run in [
            "niggerniggerniggerniggerniggernigger",
            "NiggerNiggerNiggerNiggerNigger2x",
            "N1gg3rN1gg3rN1gg3rN1gg3rN1gg3rXYz",
            "xK3fJ8NIGGAqwerTYuiopASDfghJKzxcv",
            "Fa66otFa66otFa66otFa66otFa66otF2z",
            "HitlerHitlerHitlerHitlerHitlerH2t",
        ] {
            assert!(run.chars().count() >= 32, "{run}");
            assert_eq!(scrub(run), HIDDEN, "{run}");
            assert_eq!(
                scrub(&format!("Ask about {run} today")),
                format!("Ask about {HIDDEN} today")
            );
            let mut v = json!({"question": run});
            assert!(scrub_json(&mut v), "{run}");
        }
        for real in [
            "8n3E1vXxfoeRGKXpdhMUQpzXJjV9S6MpVijdWLF7Q1VD",
            "DyNSwFxkV2XroiAEvNC2CcXTCFCsofsRCT7YgZePJUXu",
            "As3rxG4S3zAfWiKfxdJmZNP2YERkif94yio9MZ7Jpump",
            "uGJxymSRLaYrFMk2PKM4x9Q2oCFmYt3cKaQDvtcjwBU",
            "So11111111111111111111111111111111111111112",
            "5VERv8NMvzbJMEkV8xnrLkEaWRtSz9CosKDYjCJjBRnbJLgp8uirBgmQpjKhoR4tjF3ZpRzrFmBV6UjKdiSZkQUW",
            "872b6e1cfdee926055fac439fad2103c36b5fa0ae7874f576934f3f70e8ed818",
        ] {
            assert_eq!(scrub(real), real);
            assert_eq!(
                scrub(&format!("The pool {real} lost 90%.")),
                format!("The pool {real} lost 90%.")
            );
            let mut v = json!({"mint": real, "text": format!("Its mint is {real}.")});
            assert!(!scrub_json(&mut v), "{real}");
        }
    }

    /// TM-6: names and tickers are cut to length with an ellipsis.
    #[test]
    fn shown_names_and_tickers_are_cut_to_length() {
        let long = "A Very Long Coin Name That Goes On And On Forever";
        let s = shown(long);
        assert_eq!(s.chars().count(), NAME_MAX);
        assert!(
            s.ends_with('…') && s.starts_with("A Very Long Coin Name"),
            "{s}"
        );
        let t = ticker("SUPERLONGTICKER99");
        assert_eq!(t, "SUPERLONGTI…");
        assert_eq!(t.chars().count(), TICKER_MAX);
        assert_eq!(ticker("EXACTLY12CHR"), "EXACTLY12CHR");
        // A cut never leaves a space before the ellipsis.
        assert_eq!(clean_name("ab cd", 4), "ab…");
        assert_eq!(
            shown_opt(Some(long.into())).unwrap().chars().count(),
            NAME_MAX
        );
        assert_eq!(ticker_opt(Some("FAG".into())).as_deref(), Some(HIDDEN));
        // A name hidden already stays whole (the JSON layer sees it again).
        assert!(matches!(ticker(HIDDEN), Cow::Borrowed(HIDDEN)));
        assert!(matches!(shown(HIDDEN), Cow::Borrowed(HIDDEN)));
        let mut v = json!({"symbol": HIDDEN, "name": HIDDEN, "pool_name": HIDDEN});
        assert!(!scrub_json(&mut v));
    }

    /// TM-43: other scripts' look-alikes, full-width and mathematical forms
    /// (NFKC first) don't get a term past the check.
    #[test]
    fn confusables_fold_before_the_check() {
        for name in [
            "nаzі",                                                   // Latin n, z with Cyrillic а, і
            "ｈｉｔｌｅｒ",                                           // full-width
            "\u{1D407}\u{1D422}\u{1D42D}\u{1D425}\u{1D41E}\u{1D42B}", // mathematical bold "Hitler"
            "ℍ𝕚𝕥𝕝𝕖𝕣",                                                 // double-struck
            "Ⓗⓘⓣⓛⓔⓡ",                                                 // circled
            "р\u{043E}rn",                                            // Cyrillic р and о: "porn"
            "fаg",                                                    // Cyrillic а
            "ϲum",    // Greek lunate sigma (NFKC: ς) as c
            "ΗΙΤLΕR", // Greek capitals Η, Ι, Ε
        ] {
            assert!(blocked(name), "{name:?} should be blocked");
        }
        // Folding never turns an innocent name into a blocked one.
        for name in ["Πέπε", "Котик", "ネコ", "Ｈａｔ Ｃａｔ", "𝐃𝐨𝐠𝐞"]
        {
            assert!(!blocked(name), "{name:?} should pass");
        }
    }

    #[test]
    fn free_text_loses_direction_overrides_but_keeps_emoji() {
        assert_eq!(scrub("pool \u{202E}desrever"), "pool desrever");
        assert_eq!(scrub("a\u{2067}b\u{2069}c\u{FEFF}"), "abc");
        let family = "👨\u{200D}👩\u{200D}👧 graduated";
        assert_eq!(scrub(family), family);
        assert_eq!(scrub("line one\nline two\tend"), "line one\nline two\tend");
    }

    #[test]
    fn free_text_loses_only_the_blocked_words() {
        assert_eq!(
            scrub("$NIGGER's pool lost 99% of its SOL in 6 minutes."),
            format!("{HIDDEN}'s pool lost 99% of its SOL in 6 minutes.")
        );
        assert_eq!(
            scrub("Coins like Hat Cat and FAGCOIN graduated."),
            format!("Coins like Hat Cat and {HIDDEN} graduated.")
        );
        // A spaced-out word becomes one HIDDEN.
        assert_eq!(scrub("n i g g e r cat"), format!("{HIDDEN} cat"));
        assert_eq!(scrub("Sieg heil!"), format!("{HIDDEN}!"));
        assert_eq!(scrub("in 14 88 ways"), format!("in {HIDDEN} ways"));
        // Nothing to hide: the same text, not a copy.
        let t = "The pool's SOL grew from 85.1 to 92.4. Grape, raccoon, Scunthorpe.";
        assert!(matches!(scrub(t), Cow::Borrowed(_)));
        // Addresses and hashes are never touched.
        let addr = "8n3E1vXxfoeRGKXpdhMUQpzXJjV9S6MpVijdWLF7Q1VD";
        assert_eq!(scrub(addr), addr);
        let hex = "872b6e1cfdee926055fac439fad2103c36b5fa0ae7874f576934f3f70e8ed818";
        assert_eq!(scrub(hex), hex);
        // Line breaks are kept between two hidden words.
        assert_eq!(scrub("FAG\nFAG"), format!("{HIDDEN}\n{HIDDEN}"));
    }

    #[test]
    fn json_names_are_hidden_whole_and_text_word_by_word() {
        let mut v = json!({
            "symbol": "HITLER",
            "name": "Hitler Cat",
            "pool": "DyNSwFxkV2XroiAEvNC2CcXTCFCsofsRCT7YgZePJUXu",
            "items": [
                {"text": "$HITLER lost 90% of its pool.", "url": "https://x.example/hitler", "href": "#/check/hitler"},
                {"symbol": "WIF", "title": "Hat Cat"},
            ],
            "count": 3,
            "pct": "57%",
        });
        assert!(scrub_json(&mut v));
        assert_eq!(v["symbol"], HIDDEN);
        assert_eq!(v["name"], HIDDEN);
        assert_eq!(v["pool"], "DyNSwFxkV2XroiAEvNC2CcXTCFCsofsRCT7YgZePJUXu");
        assert_eq!(
            v["items"][0]["text"],
            format!("{HIDDEN} lost 90% of its pool.")
        );
        assert_eq!(v["items"][0]["url"], "https://x.example/hitler");
        assert_eq!(v["items"][0]["href"], "#/check/hitler");
        assert_eq!(v["items"][1]["symbol"], "WIF");
        assert_eq!(v["count"], 3);
        let mut clean = json!({"symbol": "WIF", "text": "fine"});
        assert!(!scrub_json(&mut clean));
        // Tickers and coin names are cleaned and cut; a bare `name` (a
        // policy's, a key's) is cleaned but never cut.
        let long = "x".repeat(40);
        let mut v = json!({
            "symbol": "\u{202E}SUPERLONGTICKER",
            "pool_name": format!("{long} / SOL"),
            "name": long.clone(),
            "policy": {"name": format!("\u{200B}{long}")},
            "text": "\u{202E}lost 90%",
        });
        assert!(scrub_json(&mut v));
        assert_eq!(v["symbol"], "SUPERLONGTI…");
        assert_eq!(v["pool_name"].as_str().unwrap().chars().count(), NAME_MAX);
        assert_eq!(v["name"], long.as_str());
        assert_eq!(v["policy"]["name"], long.as_str());
        assert_eq!(v["text"], "lost 90%");
    }

    /// REV-F1: ordinary data is never rewritten: times, amounts, numbers in
    /// a tool's JSON, transactions, nonces, share ids and link codes; a
    /// blocked coin name in a real feed is still hidden.
    #[test]
    fn data_passes_the_filter_unchanged() {
        for text in [
            "2026-12-20T03:41:14.881234Z",
            "Issued At: 2026-12-20T03:41:14.881Z",
            "The pool holds 0.14885 SOL.",
            "It moved 1,488 SOL in an hour.",
            "1,488.25 SOL and 21488 tokens, 14885 trades, 0.1488 SOL",
            "At 03:41:14 it had 14.88 SOL.",
            "{\"slot\":14881234,\"at\":\"2026-12-20T03:41:14.881234Z\",\"sol\":0.14885,\"n\":1488000}",
        ] {
            assert_eq!(scrub(text), text);
            let mut v = json!({"text": text, "content": [{"type": "text", "text": text}]});
            assert!(!scrub_json(&mut v), "{text}");
        }
        // Strings under keys that aren't free text are never touched, even
        // ones that would read as words.
        let tx = "AQAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAABAAEDcumFag1488Hitler+/=";
        let mut v = json!({
            "transaction": tx,
            "nonce": "4CumxRk9eFag1488zT",
            "id": "Hitler_Cum-1488abcdEF",
            "code": "FAGS1488",
            "at": "2026-12-20T03:41:14.881234Z",
            "message": "pump-matrioshka.metavert.io wants you to sign in.\nNonce: 4CumxRk9eFag1488zT\nIssued At: 2026-12-20T03:41:14.881Z",
            "amount": "1,488",
        });
        let before = v.clone();
        assert!(!scrub_json(&mut v));
        assert_eq!(v, before);
        // "1488" on its own is still read, as before.
        for (text, want) in [
            ("in 14 88 ways", format!("in {HIDDEN} ways")),
            ("Coin 1488.", format!("Coin {HIDDEN}.")),
            ("Coin 14/88 now", format!("Coin {HIDDEN} now")),
        ] {
            assert_eq!(scrub(text), want);
        }
        // A memo's heading is free text too.
        let mut memo = json!({"sections": [{"heading": "Why HITLER pumped", "statements": [{"text": "It did."}]}]});
        assert!(scrub_json(&mut memo));
        assert_eq!(
            memo["sections"][0]["heading"],
            format!("Why {HIDDEN} pumped")
        );
        // A blocked coin name in a real feed's item is still hidden.
        let mut feed = json!({"events": [
            {"kind": "verdict", "symbol": "HITLER", "pool": "DyNSwFxkV2XroiAEvNC2CcXTCFCsofsRCT7YgZePJUXu",
             "words": "$HITLER passed the brain's first checks at 2026-12-20T03:41:14.881Z.",
             "at": "2026-12-20T03:41:14.881Z", "sol": "84.1488"},
            {"kind": "take", "symbol": "ROCK", "text": "The brain's take on $ROCK: it held 1,488 SOL."},
        ]});
        assert!(scrub_json(&mut feed));
        assert_eq!(feed["events"][0]["symbol"], HIDDEN);
        assert_eq!(
            feed["events"][0]["words"],
            format!("{HIDDEN} passed the brain's first checks at 2026-12-20T03:41:14.881Z.")
        );
        assert_eq!(feed["events"][0]["at"], "2026-12-20T03:41:14.881Z");
        assert_eq!(feed["events"][0]["sol"], "84.1488");
        assert_eq!(
            feed["events"][1]["text"],
            "The brain's take on $ROCK: it held 1,488 SOL."
        );
    }

    /// REV-F2: an answer too big to read, or of unknown size, passes whole
    /// (it used to come back empty).
    #[tokio::test]
    async fn the_layer_passes_big_and_unsized_answers_whole() {
        use axum::Router;
        use axum::routing::get;
        let big = format!(
            "{{\"text\":\"HITLER\",\"pad\":\"{}\"}}",
            "x".repeat(LAYER_MAX)
        );
        let big2 = big.clone();
        let app = Router::new()
            .route(
                "/api/big",
                get(move || {
                    let b = big2.clone();
                    async move { ([(header::CONTENT_TYPE, "application/json")], b) }
                }),
            )
            .route(
                "/api/stream",
                get(|| async {
                    let chunks = futures_util::stream::iter(vec![
                        Ok::<_, std::io::Error>(axum::body::Bytes::from_static(b"{\"text\":")),
                        Ok(axum::body::Bytes::from_static(b"\"HITLER\"}")),
                    ]);
                    (
                        [(header::CONTENT_TYPE, "application/json")],
                        Body::from_stream(chunks),
                    )
                }),
            )
            .route(
                "/api/small",
                get(|| async { axum::Json(json!({"text": "HITLER"})) }),
            )
            .layer(axum::middleware::from_fn(json_layer));
        let l = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let base = format!("http://{}", l.local_addr().unwrap());
        tokio::spawn(async move { axum::serve(l, app).await.unwrap() });
        let http = reqwest::Client::new();
        let r = http.get(format!("{base}/api/big")).send().await.unwrap();
        assert_eq!(r.status(), 200);
        let body = r.text().await.unwrap();
        assert_eq!(body.len(), big.len());
        assert!(body == big);
        let r = http.get(format!("{base}/api/stream")).send().await.unwrap();
        assert_eq!(r.text().await.unwrap(), "{\"text\":\"HITLER\"}");
        let r = http.get(format!("{base}/api/small")).send().await.unwrap();
        assert_eq!(
            r.text().await.unwrap(),
            format!("{{\"text\":\"{HIDDEN}\"}}")
        );
    }

    #[tokio::test]
    async fn the_layer_filters_json_answers_only() {
        use axum::Router;
        use axum::routing::get;
        let app = Router::new()
            .route(
                "/api/x",
                get(|| async { axum::Json(json!({"symbol": "FAG", "n": 1})) }),
            )
            .route(
                "/api/proofs/x",
                get(|| async { axum::Json(json!({"symbol": "FAG"})) }),
            )
            .route("/page", get(|| async { "FAG" }))
            .route(
                "/api/mandate",
                get(|| async { axum::Json(json!({"symbol": "SUPERLONGTICKER"})) }),
            )
            .route(
                "/api/clean",
                get(|| async { ([(header::CONTENT_TYPE, "application/json")], "{\"a\":  1}") }),
            )
            .layer(axum::middleware::from_fn(json_layer));
        let l = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let base = format!("http://{}", l.local_addr().unwrap());
        tokio::spawn(async move { axum::serve(l, app).await.unwrap() });
        let http = reqwest::Client::new();
        let get = |p: &str| {
            let (http, url) = (http.clone(), format!("{base}{p}"));
            async move {
                let r = http.get(url).send().await.unwrap();
                let len = r
                    .headers()
                    .get(header::CONTENT_LENGTH)
                    .map(|v| v.to_str().unwrap().to_string());
                (len, r.text().await.unwrap())
            }
        };
        let (len, b) = get("/api/x").await;
        assert_eq!(b, format!("{{\"n\":1,\"symbol\":\"{HIDDEN}\"}}"));
        assert_eq!(len, Some(b.len().to_string()));
        assert_eq!(get("/api/proofs/x").await.1, "{\"symbol\":\"FAG\"}");
        assert_eq!(get("/page").await.1, "FAG");
        assert_eq!(
            get("/api/mandate").await.1,
            "{\"symbol\":\"SUPERLONGTICKER\"}"
        );
        // Unchanged answers keep their bytes.
        assert_eq!(get("/api/clean").await.1, "{\"a\":  1}");
    }
}

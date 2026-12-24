//! A watchlist alert's words, made in code from its facts: what the chain
//! shows, never what anyone should do, never who someone is. A wallet that
//! holds fewer tokens "sold or sent them elsewhere": a balance read can't
//! tell which.

use super::coin_name;
use crate::community::moves::window_words;
use crate::community::social::alerts::{Fall, sol_words, words as fall_words};

/// A count of tokens in words: "950", "12.3K", "4.5M", "1.02B".
pub fn token_words(x: f64) -> String {
    let a = x.abs();
    let (v, unit) = if a >= 1e9 {
        (x / 1e9, "B")
    } else if a >= 1e6 {
        (x / 1e6, "M")
    } else if a >= 1e3 {
        (x / 1e3, "K")
    } else {
        return format!("{}", x.round() as i64);
    };
    let s = if v.abs() >= 100.0 {
        format!("{v:.0}")
    } else if v.abs() >= 10.0 {
        format!("{v:.1}")
    } else {
        format!("{v:.2}")
    };
    let s = if s.contains('.') {
        s.trim_end_matches('0').trim_end_matches('.').to_string()
    } else {
        s
    };
    format!("{s}{unit}")
}

/// A share as words: "0.4%", "12%", "less than 0.1%".
pub fn pct_words(p: f64) -> String {
    if p < 0.1 {
        "less than 0.1%".into()
    } else if p < 10.0 {
        let s = format!("{p:.1}");
        format!("{}%", s.trim_end_matches('0').trim_end_matches('.'))
    } else {
        format!("{}%", p.floor() as i64)
    }
}

/// How long ago in words: "10 minutes", "an hour", "6 hours".
pub fn since_words(s: i64) -> String {
    if s < 5400 {
        let m = ((s as f64) / 60.0).round().max(1.0) as i64;
        if m == 60 {
            return "an hour".into();
        }
        format!("{m} {}", if m == 1 { "minute" } else { "minutes" })
    } else {
        let h = ((s as f64) / 3600.0).round() as i64;
        format!("{h} hours")
    }
}

fn capitalized(s: &str) -> String {
    let mut c = s.chars();
    match c.next() {
        Some(f) => f.to_uppercase().chain(c).collect(),
        None => String::new(),
    }
}

/// The pool lost a share of its SOL within a window: "$USQR's pool lost 99%
/// of its SOL in 4 minutes: 5,066 → 0.4 SOL" (the live alerts' own words).
pub fn drain(symbol: Option<&str>, pool: &str, from: f64, to: f64, window_s: i64) -> String {
    let s = symbol.filter(|s| !crate::community::names::blocked(s));
    fall_words(s, pool, &Fall { from, to, window_s })
}

/// SOL left the pool between two reads: "24 SOL left $FOO's pool in 15
/// seconds (28% of its SOL): 85.1 → 61.1 SOL".
pub fn pulled(symbol: Option<&str>, pool: &str, before: f64, after: f64, window_s: i64) -> String {
    let who = coin_name(symbol, pool);
    let whose = if who.starts_with('$') {
        format!("{who}'s pool")
    } else {
        who.replacen("The pool", "the pool", 1)
    };
    let out = (before - after).max(0.0);
    let share = if before > 0.0 {
        (out / before * 100.0).floor() as i64
    } else {
        0
    };
    format!(
        "{} SOL left {whose} in {} ({share}% of its SOL): {} → {} SOL",
        sol_words(out),
        window_words(window_s),
        sol_words(before),
        sol_words(after)
    )
}

/// The creator's wallet holds fewer tokens: "$FOO's creator wallet holds 40%
/// fewer tokens than 10 minutes ago: 12.3M → 7.4M (0.5% of the supply), sold
/// or sent elsewhere".
pub fn creator(
    symbol: Option<&str>,
    pool: &str,
    before: f64,
    after: f64,
    supply: Option<f64>,
    ago_s: i64,
) -> String {
    let who = coin_name(symbol, pool);
    let whose = if who.starts_with('$') {
        format!("{who}'s creator wallet")
    } else {
        format!(
            "The creator wallet of {}",
            who.replacen("The pool", "the pool", 1)
        )
    };
    let less = if before > 0.0 {
        ((before - after) / before * 100.0).floor() as i64
    } else {
        0
    };
    let of_supply = match supply.filter(|s| *s > 0.0) {
        Some(s) => format!(
            " ({} of the supply)",
            pct_words((before - after) / s * 100.0)
        ),
        None => String::new(),
    };
    if after <= 0.0 {
        return format!(
            "{whose} holds none of its tokens now, after {} {} ago{of_supply}: sold or sent elsewhere",
            token_words(before),
            since_words(ago_s)
        );
    }
    format!(
        "{whose} holds {less}% fewer tokens than {} ago: {} → {}{of_supply}, sold or sent elsewhere",
        since_words(ago_s),
        token_words(before),
        token_words(after)
    )
}

/// Some of the largest holders hold fewer tokens: "3 of $FOO's 10 largest
/// holders hold fewer tokens than 10 minutes ago: 4.2% of the supply moved
/// out, sold or sent elsewhere".
pub fn holders(
    symbol: Option<&str>,
    pool: &str,
    n: usize,
    of: usize,
    moved: f64,
    supply: Option<f64>,
    ago_s: i64,
) -> String {
    let who = coin_name(symbol, pool);
    let whose = if who.starts_with('$') {
        format!("{who}'s")
    } else {
        format!("{}'s", who.replacen("The pool", "the pool", 1))
    };
    let amount = match supply.filter(|s| *s > 0.0) {
        Some(s) => format!("{} of the supply", pct_words(moved / s * 100.0)),
        None => format!("{} tokens", token_words(moved)),
    };
    let head = if n == 1 {
        format!("One of {whose} {of} largest holders holds")
    } else {
        format!("{n} of {whose} {of} largest holders hold")
    };
    format!(
        "{head} fewer tokens than {} ago: {amount} moved out, sold or sent elsewhere",
        since_words(ago_s)
    )
}

/// The split-supply copies are moving: "$FOO's split supply is moving: the 19
/// same-size wallets the brain samples (of about 2,000) hold 60% fewer
/// tokens than 10 minutes ago".
pub fn split(
    symbol: Option<&str>,
    pool: &str,
    sampled: usize,
    about: Option<i64>,
    before: f64,
    after: f64,
    ago_s: i64,
) -> String {
    let who = coin_name(symbol, pool);
    let whose = if who.starts_with('$') {
        format!("{who}'s")
    } else {
        format!("{}'s", who.replacen("The pool", "the pool", 1))
    };
    let less = if before > 0.0 {
        ((before - after) / before * 100.0).floor() as i64
    } else {
        0
    };
    let of = match about {
        Some(a) if a > sampled as i64 => format!(
            " (of about {})",
            crate::community::social::cards::group(a as f64)
        ),
        _ => String::new(),
    };
    let head = capitalized(&format!("{whose} split supply is moving"));
    format!(
        "{head}: the {sampled} same-size wallets the brain samples{of} hold {less}% fewer tokens than {} ago",
        since_words(ago_s)
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    const POOL: &str = "51BDEhAbcdefghijklmnopqrstuvwxyz12345678";

    #[test]
    fn amounts_read_plainly() {
        assert_eq!(token_words(950.0), "950");
        assert_eq!(token_words(12_345.0), "12.3K");
        assert_eq!(token_words(4_500_000.0), "4.5M");
        assert_eq!(token_words(7_000_000.0), "7M");
        assert_eq!(token_words(1_020_000_000.0), "1.02B");
        assert_eq!(token_words(250_000_000.0), "250M");
        assert_eq!(pct_words(0.04), "less than 0.1%");
        assert_eq!(pct_words(0.46), "0.5%");
        assert_eq!(pct_words(4.0), "4%");
        assert_eq!(pct_words(12.9), "12%");
        assert_eq!(since_words(600), "10 minutes");
        assert_eq!(since_words(3600), "an hour");
        assert_eq!(since_words(30), "1 minute");
        assert_eq!(since_words(6 * 3600), "6 hours");
    }

    #[test]
    fn each_kind_says_what_the_chain_shows() {
        assert_eq!(
            drain(Some("USQR"), POOL, 5066.0, 0.4, 240),
            "$USQR's pool lost 99% of its SOL in 4 minutes: 5,066 → 0.4 SOL"
        );
        assert_eq!(
            pulled(Some("FOO"), POOL, 85.1, 61.1, 15),
            "24 SOL left $FOO's pool in 15 seconds (28% of its SOL): 85.1 → 61.1 SOL"
        );
        assert_eq!(
            pulled(None, POOL, 100.0, 70.0, 15),
            "30 SOL left the pool 51BD…78 in 15 seconds (30% of its SOL): 100 → 70 SOL"
        );
        assert_eq!(
            creator(Some("FOO"), POOL, 12_300_000.0, 7_400_000.0, Some(1e9), 600),
            "$FOO's creator wallet holds 39% fewer tokens than 10 minutes ago: 12.3M → 7.4M (0.5% of the supply), sold or sent elsewhere"
        );
        assert_eq!(
            creator(Some("FOO"), POOL, 12_300_000.0, 0.0, None, 600),
            "$FOO's creator wallet holds none of its tokens now, after 12.3M 10 minutes ago: sold or sent elsewhere"
        );
        assert_eq!(
            holders(Some("FOO"), POOL, 3, 10, 42_000_000.0, Some(1e9), 600),
            "3 of $FOO's 10 largest holders hold fewer tokens than 10 minutes ago: 4.2% of the supply moved out, sold or sent elsewhere"
        );
        assert_eq!(
            holders(Some("FOO"), POOL, 1, 10, 5_000_000.0, None, 600),
            "One of $FOO's 10 largest holders holds fewer tokens than 10 minutes ago: 5M tokens moved out, sold or sent elsewhere"
        );
        assert_eq!(
            split(
                Some("FOO"),
                POOL,
                19,
                Some(2000),
                9_466_000.0,
                3_786_000.0,
                600
            ),
            "$FOO's split supply is moving: the 19 same-size wallets the brain samples (of about 2,000) hold 60% fewer tokens than 10 minutes ago"
        );
        assert_eq!(
            split(None, POOL, 12, None, 100.0, 50.0, 600),
            "The pool 51BD…78's split supply is moving: the 12 same-size wallets the brain samples hold 50% fewer tokens than 10 minutes ago"
        );
        // No advice words, ever.
        for w in [
            pulled(Some("FOO"), POOL, 85.1, 61.1, 15),
            creator(Some("FOO"), POOL, 10.0, 1.0, None, 60),
            holders(Some("FOO"), POOL, 2, 10, 1.0, None, 60),
        ] {
            for bad in ["buy", "hold on", "sell now", "safe", "scam", "rug"] {
                assert!(!w.to_lowercase().contains(bad), "{w}");
            }
        }
    }
}

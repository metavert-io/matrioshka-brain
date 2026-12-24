//! How the site words a coin none of its checks failed (threat model TM-7,
//! TM-53). "Passed the brain's checks" reads as a safety rating, yet every
//! fact the checks read (authorities, holders, the pool) is in the coin
//! creator's hands, so a creator can meet them on purpose. A pass is said as
//! what it is: no failed check among the automated checks run, not a safety
//! rating. Every public sentence about a pass is built from these words.

/// Said beside every pass.
pub const NOT_A_RATING: &str = "not a safety rating";

/// The fixed note on every verdict body (the developers' feed and
/// `GET /api/community/verdicts/{pool}`), so a bot reading `pass` reads this
/// too.
pub const VERDICT_NOTE: &str = "Automated chain checks only. They read facts the coin's creator controls (authorities, holders, the pool), so a creator can meet them on purpose. pass: true means no check failed among those run; it is not a safety rating and not advice.";

/// "check" or "checks".
pub fn checks(n: usize) -> &'static str {
    if n == 1 { "check" } else { "checks" }
}

/// "no failed check among 4 automated chain checks" (`chain`: every check
/// read only Solana) or "… among 9 automated checks".
pub fn none_failed(n: usize, chain: bool) -> String {
    format!(
        "no failed check among {n} automated {}{}",
        if chain { "chain " } else { "" },
        checks(n)
    )
}

/// [`none_failed`] with its first letter in capitals, for a sentence's
/// start.
pub fn none_failed_cap(n: usize, chain: bool) -> String {
    let mut s = none_failed(n, chain);
    if let Some(f) = s.get_mut(..1) {
        f.make_ascii_uppercase();
    }
    s
}

/// Whether a public sentence calls a coin "passed" or says it "passes" a
/// check (what TM-53 removes). Tests use it on every sentence about a pass.
pub fn says_passed(s: &str) -> bool {
    let l = s.to_lowercase();
    l.split(|c: char| !c.is_alphanumeric())
        .any(|w| w == "passed" || w == "passes" || w == "pass")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_pass_reads_as_no_failed_check() {
        assert_eq!(
            none_failed(4, true),
            "no failed check among 4 automated chain checks"
        );
        assert_eq!(
            none_failed_cap(1, false),
            "No failed check among 1 automated check"
        );
        assert!(!says_passed(&none_failed(4, true)));
        assert!(says_passed("$X passed the brain's first checks."));
        assert!(says_passed("Passes the brain's checks"));
        assert!(!says_passed("a passenger"));
    }
}

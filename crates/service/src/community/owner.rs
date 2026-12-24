//! The owner token's guards (threat model TM-3).
//!
//! - At start the brain refuses an owner token shorter than
//!   [`MIN_OWNER_TOKEN`] characters, or one made of a handful of characters
//!   repeated ([`token_ok`]); none at all leaves owner actions off, as
//!   before.
//! - A visitor (the client address every per-visitor limit counts) whose
//!   wrong owner tokens reach [`OWNER_TRIES`] in [`OWNER_TRIES_WINDOW`] is
//!   refused even the right one until the window lets another try in. A
//!   request counts once however many times it is checked, and the right
//!   token never counts. Agent, developer and partner keys (`mba_`, `mbd_`,
//!   `mbc_`) are not owner tries: they have their own checks.

use std::hash::BuildHasher as _;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use super::relay::{self, Visitors};

/// The shortest owner token the brain starts with.
pub const MIN_OWNER_TOKEN: usize = 32;
/// Wrong owner tokens one visitor may send in [`OWNER_TRIES_WINDOW`].
pub const OWNER_TRIES: usize = 10;
pub const OWNER_TRIES_WINDOW: Duration = Duration::from_secs(15 * 60);

/// Whether `t` will do as the owner token: empty (owner actions off), or at
/// least [`MIN_OWNER_TOKEN`] characters with at least 10 different ones.
pub fn token_ok(t: &str) -> Result<(), String> {
    if t.is_empty() {
        return Ok(());
    }
    let distinct = t.chars().collect::<std::collections::HashSet<_>>().len();
    if t.chars().count() < MIN_OWNER_TOKEN || distinct < 10 {
        return Err(format!(
            "MB_OWNER_TOKEN must be a random string of at least {MIN_OWNER_TOKEN} characters (e.g. `openssl rand -hex 32`)"
        ));
    }
    Ok(())
}

/// Whether a presented bearer is a try at the owner token (not one of the
/// keys that have their own checks).
pub fn owner_try(t: &str) -> bool {
    !["mba_", "mbd_", "mbc_"].iter().any(|p| t.starts_with(p))
}

/// Wrong owner tokens per visitor.
#[derive(Clone)]
pub struct Tries(
    Arc<Mutex<Visitors>>,
    std::collections::hash_map::RandomState,
);

impl Default for Tries {
    fn default() -> Self {
        Tries(
            Arc::default(),
            std::collections::hash_map::RandomState::new(),
        )
    }
}

impl Tries {
    /// Whether `presented` opens the owner's routes, `right` saying whether
    /// it is the owner's token: refused while the request's visitor has
    /// used up its tries, and a wrong one counted (once a request).
    pub fn check(&self, right: impl FnOnce() -> bool) -> bool {
        let Some(client) = relay::visit(|v| v.client.clone()) else {
            // Not through the HTTP edge (the process itself, tests).
            return right();
        };
        let key = self.1.hash_one(&client);
        let now = Instant::now();
        let mut v = self.0.lock().unwrap_or_else(|e| e.into_inner());
        if v.over(key, now, OWNER_TRIES_WINDOW, OWNER_TRIES) {
            return false;
        }
        if right() {
            return true;
        }
        let first = relay::visit(|x| !x.owner_try_counted.replace(true)).unwrap_or(true);
        if first {
            let _ = v.allow(key, now, OWNER_TRIES_WINDOW, OWNER_TRIES);
        }
        false
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn short_or_repetitive_tokens_are_refused() {
        assert!(token_ok("").is_ok(), "none: owner actions off");
        assert!(token_ok("owner").is_err());
        assert!(
            token_ok(&"ab".repeat(20)).is_err(),
            "two characters repeated"
        );
        assert!(token_ok("0123456789abcdef0123456789abcde").is_err(), "31");
        assert!(token_ok("0123456789abcdef0123456789abcdef").is_ok());
        assert!(owner_try("0123456789abcdef"));
        assert!(!owner_try("mba_x") && !owner_try("mbd_x") && !owner_try("mbc_x"));
    }

    #[tokio::test]
    async fn a_visitor_with_too_many_wrong_tokens_is_refused_the_right_one() {
        let t = Tries::default();
        let req = |client: &str, right: bool| {
            let t = t.clone();
            let client = client.to_string();
            async move {
                relay::with_client(client, async move {
                    // Checked twice in one request: counted once.
                    let a = t.check(|| right);
                    let b = t.check(|| right);
                    assert_eq!(a, b);
                    a
                })
                .await
            }
        };
        assert!(req("198.51.100.1", true).await, "the right token opens");
        for _ in 0..OWNER_TRIES {
            assert!(!req("198.51.100.1", false).await);
        }
        assert!(
            !req("198.51.100.1", true).await,
            "locked: even the right token is refused"
        );
        assert!(
            req("198.51.100.2", true).await,
            "another visitor isn't locked out"
        );
        // Outside a request (the process itself): only the token counts.
        assert!(t.check(|| true));
    }
}

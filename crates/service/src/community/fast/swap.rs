//! "Open on Jupiter" (decision D): a plain link
//! to Jupiter's swap page for a coin, `https://jup.ag/swap/SOL-<mint>`, on
//! coin cards, Check a coin and Ask answers about a coin. No referral fee
//! unless the deployment sets one (threat model TM-54: never a runtime
//! setting, which anyone holding the owner token could change): the
//! environment's [`REFERRAL_ACCOUNT_ENV`] and [`REFERRAL_FEE_ENV`] (then
//! jup.ag's `referrer` and `feeBps`, as its referral guide gives them), and
//! then every link says what the site earns ("the site earns 0.5% on swaps
//! through this link"). Never wording that recommends trading: the link
//! only opens the page. `community.swap.links` false hides the links.

use serde_json::{Value, json};

use crate::settings::Settings;

pub const FORMAT: &str = "mb-swap/1";
/// The deployment's Jupiter referral account (a Solana address), if any.
pub const REFERRAL_ACCOUNT_ENV: &str = "MB_COMMUNITY_SWAP_REFERRAL_ACCOUNT";
/// Its fee in basis points (1 to 255; without it, or at 0, no referral).
pub const REFERRAL_FEE_ENV: &str = "MB_COMMUNITY_SWAP_REFERRAL_FEE_BPS";
/// Jupiter's swap page for SOL to a coin (the coin's mint is appended).
pub const BASE: &str = "https://jup.ag/swap/SOL-";

/// The links' settings.
#[derive(Clone, Debug, PartialEq)]
pub struct Swap {
    pub on: bool,
    pub referral: Option<(String, i64)>,
}

impl Swap {
    /// The settings and the deployment's referral (its environment).
    pub fn from_settings(st: &Settings) -> Swap {
        Swap::new(
            st,
            std::env::var(REFERRAL_ACCOUNT_ENV).ok().as_deref(),
            std::env::var(REFERRAL_FEE_ENV).ok().as_deref(),
        )
    }

    /// From the settings and a referral as the deployment gives it: an
    /// address and a fee of 1 to 255 basis points, else none.
    pub fn new(st: &Settings, account: Option<&str>, fee_bps: Option<&str>) -> Swap {
        let account = account
            .map(str::trim)
            .filter(|a| crate::community::is_address(a))
            .map(String::from);
        let fee = fee_bps
            .and_then(|f| f.trim().parse::<i64>().ok())
            .filter(|f| (1..=255).contains(f));
        Swap {
            on: st.get("community.swap.links").as_bool().unwrap_or(true),
            referral: account.zip(fee),
        }
    }

    /// "The site earns 0.5% on swaps through this link." (with a referral).
    pub fn earns_words(&self) -> Option<String> {
        self.referral.as_ref().map(|(_, bps)| {
            let pct = *bps as f64 / 100.0;
            let pct = if (pct * 10.0).fract() == 0.0 {
                format!("{pct:.1}")
            } else {
                format!("{pct:.2}")
            };
            format!(
                "The site earns {}% on swaps through this link.",
                pct.trim_end_matches('0').trim_end_matches('.')
            )
        })
    }

    /// The link for a coin, or `None` (links off, or not a mint address).
    pub fn url(&self, mint: &str) -> Option<String> {
        if !self.on || !crate::community::is_address(mint) {
            return None;
        }
        Some(match &self.referral {
            None => format!("{BASE}{mint}"),
            Some((a, bps)) => format!("{BASE}{mint}?referrer={a}&feeBps={bps}"),
        })
    }

    /// `GET /api/community/swap`.
    pub fn json(&self) -> Value {
        json!({
            "format": FORMAT,
            "on": self.on,
            "venue": "Jupiter",
            "base": BASE,
            "referral": self.referral.as_ref().map(|(a, bps)| json!({"account": a, "fee_bps": bps,
                "words": self.earns_words()})),
        })
    }
}

/// The chain links an Ask lookup about one coin carries (`ask::viral::
/// links_of` checks them), so its answer shows the coin's card, Solscan and
/// the Jupiter link under it: `None` without an address.
pub fn coin_links(symbol: Option<&str>, pool: Option<&str>, mint: Option<&str>) -> Option<Value> {
    let ok = |a: Option<&str>| {
        a.filter(|a| crate::community::is_address(a))
            .map(String::from)
    };
    let (pool, mint) = (ok(pool), ok(mint));
    if pool.is_none() && mint.is_none() {
        return None;
    }
    let label = symbol
        .and_then(|s| crate::community::live::clean(s, 16))
        .map(|s| format!("${}", crate::community::names::shown(&s)))
        .unwrap_or_else(|| "The coin".into());
    Some(json!({"links": [{"label": label, "pool": pool, "mint": mint}]}))
}

#[cfg(test)]
mod tests {
    use super::*;

    const MINT: &str = "8n3E1vXxfoeRGKXpdhMUQpzXJjV9S6MpVijdWLF7Q1VD";

    #[test]
    fn a_plain_link_by_default() {
        let s = Swap::from_settings(&Settings::defaults());
        assert_eq!(
            s,
            Swap {
                on: true,
                referral: None
            }
        );
        assert_eq!(
            s.url(MINT).unwrap(),
            format!("https://jup.ag/swap/SOL-{MINT}")
        );
        assert_eq!(s.url("<script>"), None, "only a real address");
        let v = s.json();
        assert_eq!(v["referral"], Value::Null);
        assert_eq!(v["base"], BASE);
    }

    #[test]
    fn a_coins_links_carry_only_addresses() {
        let pool = "DyNSwFxkV2XroiAEvNC2CcXTCFCsofsRCT7YgZePJUXu";
        let v = coin_links(Some("ROCK"), Some(pool), Some(MINT)).unwrap();
        assert_eq!(
            v,
            json!({"links": [{"label": "$ROCK", "pool": pool, "mint": MINT}]})
        );
        let v = coin_links(None, Some("<x>"), Some(MINT)).unwrap();
        assert_eq!(v["links"][0]["pool"], Value::Null);
        assert_eq!(v["links"][0]["label"], "The coin");
        assert_eq!(coin_links(Some("X"), None, Some("nope")), None);
    }

    /// TM-54: a referral only from the deployment's config, never a
    /// runtime setting, and every link then says what the site earns.
    #[test]
    fn a_referral_only_from_deploy_config_and_said() {
        let mut st = Settings::defaults();
        let acct = "G4cTukYjX485ryFmabFRAJDXyoDiMQ2HvG4QDjchs1Rh";
        // The old settings are gone: owner-token holders can't set one.
        st.values
            .insert("community.swap.referral_account".into(), json!(acct));
        st.values
            .insert("community.swap.referral_fee_bps".into(), json!(50));
        assert_eq!(Swap::new(&st, None, None).referral, None);
        assert!(
            crate::settings::validate("community.swap.referral_account", &json!(acct)).is_err()
        );
        assert!(crate::settings::validate("community.swap.referral_fee_bps", &json!(50)).is_err());
        let s = Swap::new(&st, Some(acct), Some("50"));
        assert_eq!(
            s.url(MINT).unwrap(),
            format!("https://jup.ag/swap/SOL-{MINT}?referrer={acct}&feeBps=50")
        );
        assert_eq!(
            s.json()["referral"]["words"],
            "The site earns 0.5% on swaps through this link."
        );
        assert_eq!(
            Swap::new(&st, Some(acct), Some("25"))
                .earns_words()
                .unwrap(),
            "The site earns 0.25% on swaps through this link."
        );
        // No fee, a bad fee or a bad account: plain links.
        for (a, f) in [
            (Some(acct), None),
            (Some(acct), Some("0")),
            (Some(acct), Some("300")),
            (Some("nope"), Some("50")),
        ] {
            assert_eq!(Swap::new(&st, a, f).referral, None, "{a:?} {f:?}");
        }
        st.values
            .insert("community.swap.links".into(), json!(false));
        assert_eq!(Swap::new(&st, Some(acct), Some("50")).url(MINT), None);
    }
}

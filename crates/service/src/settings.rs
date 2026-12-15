//! Owner settings and the mandate: values the owner changes at run time
//! (`mb settings set`, `mb mandate set`, the owner API). Stored in the
//! `settings` table; a key without a stored value has its default. Every key
//! is validated before it is stored, so a bad value never reaches the code
//! that reads it.

use serde::Serialize;
use serde_json::{Value, json};
use sqlx::PgPool;

/// One setting: its key, what it does and its default.
pub struct Key {
    pub key: &'static str,
    pub about: &'static str,
    pub default: fn() -> Value,
    pub check: fn(&Value) -> Result<(), String>,
}

fn int_in(v: &Value, lo: i64, hi: i64) -> Result<(), String> {
    match v.as_i64() {
        Some(n) if (lo..=hi).contains(&n) => Ok(()),
        _ => Err(format!("expected a whole number from {lo} to {hi}")),
    }
}

fn num_in(v: &Value, lo: f64, hi: f64) -> Result<(), String> {
    match v.as_f64() {
        Some(n) if n.is_finite() && n >= lo && n <= hi => Ok(()),
        _ => Err(format!("expected a number from {lo} to {hi}")),
    }
}

pub const KEYS: &[Key] = &[
    Key {
        key: "mandate.max_generated",
        about: "Most agent-proposed policies active at once (hand-loaded policies don't count).",
        default: || json!(5),
        check: |v| int_in(v, 0, 50),
    },
    Key {
        key: "mandate.templates",
        about: "Templates (policy files in policies/) agents may propose from.",
        default: || json!(["momentum"]),
        check: |v| match v.as_array() {
            Some(a) if a.iter().all(|x| x.as_str().is_some_and(|s| !s.is_empty())) => Ok(()),
            _ => Err("expected a list of template names".into()),
        },
    },
    Key {
        key: "mandate.max_notional_quote",
        about: "Largest open position total (SOL) one agent-proposed policy may allow.",
        default: || json!(1.5),
        check: |v| num_in(v, 0.0, 1000.0),
    },
    Key {
        key: "mandate.max_quote_per_trade",
        about: "Largest entry (SOL) one agent-proposed policy may size.",
        default: || json!(0.5),
        check: |v| num_in(v, 0.0, 100.0),
    },
    Key {
        key: "mandate.daily_loss_quote",
        about: "Largest daily loss (SOL) one agent-proposed policy may allow before it stops entering.",
        default: || json!(1.5),
        check: |v| num_in(v, 0.0, 1000.0),
    },
    Key {
        key: "mandate.default_expiry_h",
        about: "Lifetime (hours) given to a proposal that names no expiry.",
        default: || json!(2.0),
        check: |v| num_in(v, 0.05, 168.0),
    },
    Key {
        key: "mandate.max_expiry_h",
        about: "Longest lifetime (hours) a proposal may ask for.",
        default: || json!(6.0),
        check: |v| num_in(v, 0.05, 720.0),
    },
    Key {
        key: "mandate.liquidity_floor_usd",
        about: "Every agent-proposed policy suspends itself when its pool's quote reserve falls below this (USD).",
        default: || json!(10_000.0),
        check: |v| num_in(v, 0.0, 10_000_000.0),
    },
    Key {
        key: "mandate.sim_hours",
        about: "Hours of recorded data a proposal is replayed on before it loads.",
        default: || json!(6.0),
        check: |v| num_in(v, 0.25, 48.0),
    },
    Key {
        key: "accounting.currency",
        about: "The currency results are judged in: \"sol\" or \"usdc\". P&L, loss limits and sizing follow it; in USDC mode every entry and exit converts between USDC and SOL in its own transaction (a Jupiter hop, not modelled). Positions keep the currency they were opened in.",
        default: || json!("sol"),
        check: |v| match v.as_str() {
            Some("sol") | Some("usdc") => Ok(()),
            _ => Err("expected \"sol\" or \"usdc\"".into()),
        },
    },
    Key {
        key: "agenda.lease_s",
        about: "How long (seconds) an agent holds an agenda item it claimed.",
        default: || json!(900),
        check: |v| int_in(v, 30, 86_400),
    },
    Key {
        key: "calibration.devnet_signature",
        about: "The devnet run that passed (a transaction signature from the scripted run). The calibration trades need it.",
        default: || Value::Null,
        check: |v| match v {
            Value::Null => Ok(()),
            Value::String(s)
                if (64..=88).contains(&s.len())
                    && s.chars()
                        .all(|c| c.is_ascii_alphanumeric() && !"0OIl".contains(c)) =>
            {
                Ok(())
            }
            _ => Err("expected a transaction signature (base58) or null".into()),
        },
    },
    Key {
        key: "signer.exit_reserve_sol",
        about: "What exits may spend on tips and priority fees past the signer's daily SOL limit (SOL a day), so a position can still be closed on a spent day. The brain writes it into the signer's mandate and reloads it.",
        default: || json!(0.06),
        check: |v| num_in(v, 0.0, 1.0),
    },
    Key {
        key: "approvals.expiry_hours",
        about: "How long (hours) an agent's request for the owner's approval waits before it expires.",
        default: || json!(24),
        check: |v| num_in(v, 0.05, 720.0),
    },
    Key {
        key: "chat.model",
        about: "The Claude model the built-in chat uses for new conversations (one whose prices the brain knows: claude-sonnet-5-5, claude-sonnet-5, claude-opus-5-5 or claude-fable-5-2).",
        default: || json!("claude-sonnet-5-5"),
        check: |v| match v.as_str() {
            Some(m) if crate::chat::PRICES.iter().any(|p| p.model == m) => Ok(()),
            _ => Err(format!(
                "expected one of {}",
                crate::chat::PRICES
                    .iter()
                    .map(|p| p.model)
                    .collect::<Vec<_>>()
                    .join(", ")
            )),
        },
    },
    Key {
        key: "chat.daily_usd",
        about: "The built-in chat's daily spend cap (USD, a UTC day). At or over it the chat makes no more model calls until 00:00 UTC.",
        default: || json!(5.0),
        check: |v| num_in(v, 0.0, 1000.0),
    },
    Key {
        key: "anchor.every_min",
        about: "Proof of foresight: minutes between anchoring runs (each run puts one batch of new records on Solana in a Memo transaction, if there are any). Off unless MB_ANCHOR=1 and the signer holds an anchor key.",
        default: || json!(10),
        check: |v| int_in(v, 1, 1440),
    },
    Key {
        key: "screen.rules",
        about: "The screen's rules (null: the built-in set). {\"rules\": [{\"name\", \"expr\", \"fail\"}]}",
        default: || Value::Null,
        check: |v| {
            if v.is_null() {
                return Ok(());
            }
            let c: crate::screen::Config =
                serde_json::from_value(v.clone()).map_err(|e| e.to_string())?;
            c.compile().map(|_| ()).map_err(|e| e.to_string())
        },
    },
];

pub fn key(k: &str) -> Option<&'static Key> {
    KEYS.iter().find(|x| x.key == k)
}

/// Checks a value for a key.
pub fn validate(k: &str, v: &Value) -> Result<(), String> {
    let key = key(k).ok_or_else(|| {
        format!(
            "unknown setting {k}; known: {}",
            KEYS.iter().map(|x| x.key).collect::<Vec<_>>().join(", ")
        )
    })?;
    (key.check)(v)
}

/// Every setting's effective value: stored if valid, else the default.
#[derive(Clone, Debug, Serialize)]
pub struct Settings {
    pub values: serde_json::Map<String, Value>,
}

impl Settings {
    pub fn defaults() -> Self {
        Settings {
            values: KEYS
                .iter()
                .map(|k| (k.key.to_string(), (k.default)()))
                .collect(),
        }
    }

    pub fn get(&self, k: &str) -> &Value {
        self.values.get(k).unwrap_or(&Value::Null)
    }

    pub fn f64(&self, k: &str) -> f64 {
        self.get(k).as_f64().unwrap_or(f64::NAN)
    }

    pub fn i64(&self, k: &str) -> i64 {
        self.get(k).as_i64().unwrap_or(0)
    }

    pub fn strings(&self, k: &str) -> Vec<String> {
        self.get(k)
            .as_array()
            .map(|a| {
                a.iter()
                    .filter_map(|x| x.as_str().map(String::from))
                    .collect()
            })
            .unwrap_or_default()
    }

    /// The screen config in force: the owner's, else the built-in one.
    pub fn screen(&self) -> crate::screen::Config {
        serde_json::from_value(self.get("screen.rules").clone()).unwrap_or_default()
    }
}

/// Reads the settings. A stored value that no longer validates (say, after
/// a key's range changed) is ignored, with a warning, in favour of the default.
pub async fn load(pg: &PgPool) -> anyhow::Result<Settings> {
    let mut s = Settings::defaults();
    for (k, v, _, _) in mb_store::mind::settings(pg).await? {
        match validate(&k, &v) {
            Ok(()) => {
                s.values.insert(k, v);
            }
            Err(e) => tracing::warn!(key = k, error = e, "stored setting ignored"),
        }
    }
    Ok(s)
}

/// The accounting currency setting as the engine's type.
/// `signer.exit_reserve_sol` in lamports.
pub fn exit_reserve_lamports(st: &Settings) -> u64 {
    let sol = st.f64("signer.exit_reserve_sol");
    if sol.is_finite() && sol >= 0.0 {
        (sol * 1e9).round() as u64
    } else {
        mb_swig::mandate::default_exit_reserve()
    }
}

pub fn currency(st: &Settings) -> mb_contracts::exec::Currency {
    match st.get("accounting.currency").as_str() {
        Some("usdc") => mb_contracts::exec::Currency::Usdc,
        _ => mb_contracts::exec::Currency::Sol,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn defaults_validate() {
        for k in KEYS {
            assert_eq!(validate(k.key, &(k.default)()), Ok(()), "{}", k.key);
        }
        let d = Settings::defaults();
        assert_eq!(d.i64("mandate.max_generated"), 5);
        assert_eq!(d.strings("mandate.templates"), vec!["momentum".to_string()]);
        assert_eq!(d.screen(), crate::screen::Config::default());
    }

    #[test]
    fn bad_values_are_refused() {
        assert!(validate("mandate.max_generated", &json!(-1)).is_err());
        assert!(validate("mandate.max_generated", &json!(2.5)).is_err());
        assert!(validate("mandate.templates", &json!("momentum")).is_err());
        assert!(validate("mandate.max_notional_quote", &json!("lots")).is_err());
        assert!(validate("agenda.lease_s", &json!(5)).is_err());
        assert_eq!(Settings::defaults().f64("approvals.expiry_hours"), 24.0);
        assert!(validate("approvals.expiry_hours", &json!(0)).is_err());
        assert!(validate("approvals.expiry_hours", &json!(1.5)).is_ok());
        let sig = "5".repeat(87);
        assert!(validate("calibration.devnet_signature", &json!(sig)).is_ok());
        assert!(validate("calibration.devnet_signature", &json!("yes")).is_err());
        assert_eq!(exit_reserve_lamports(&Settings::defaults()), 60_000_000);
        assert!(validate("signer.exit_reserve_sol", &json!(0.25)).is_ok());
        assert!(validate("signer.exit_reserve_sol", &json!(-0.1)).is_err());
        assert!(validate("signer.exit_reserve_sol", &json!(5)).is_err());
        let mut st = Settings::defaults();
        st.values
            .insert("signer.exit_reserve_sol".into(), json!(0.1));
        assert_eq!(exit_reserve_lamports(&st), 100_000_000);
        assert!(validate("calibration.devnet_signature", &json!("0".repeat(87))).is_err());
        assert!(validate("nope", &json!(1)).unwrap_err().contains("known:"));
        assert!(validate("chat.model", &json!("claude-opus-5-5")).is_ok());
        assert!(validate("chat.model", &json!("gpt-5")).is_err());
        assert!(validate("chat.daily_usd", &json!(-1)).is_err());
        assert_eq!(Settings::defaults().f64("chat.daily_usd"), 5.0);
        assert_eq!(Settings::defaults().i64("anchor.every_min"), 10);
        assert!(validate("anchor.every_min", &json!(0)).is_err());
        assert!(validate("anchor.every_min", &json!(2.5)).is_err());
        assert!(validate("anchor.every_min", &json!(60)).is_ok());
        assert!(
            validate(
                "screen.rules",
                &json!({"rules": [{"name": "x", "expr": "bogus_fact > 1", "fail": "f"}]})
            )
            .is_err()
        );
        assert!(
            validate(
                "screen.rules",
                &json!({"rules": [{"name": "x", "expr": "reserve_usd > 1", "fail": "f"}]})
            )
            .is_ok()
        );
    }
}

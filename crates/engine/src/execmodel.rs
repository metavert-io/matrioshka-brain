//! The engine's cost and landing models, from its environment.
//!
//! - Costs: `MB_COSTS_JSON` (a whole `CostModel`, e.g. the calibration
//!   ledger's `fit.costs`), else the pessimistic defaults with any of
//!   `MB_COST_BASE_FEE`, `MB_COST_PRIORITY_DEFAULT`,
//!   `MB_COST_PRIORITY_PERCENTILE`, `MB_COST_TIP`,
//!   `MB_COST_TOKEN_ACCOUNT_RENT` in place of a field.
//! - Landing: `MB_LANDING_JSON` (a whole `LandingModel`, e.g. the ledger's
//!   `fit.landing`), else `MB_LANDING=fixed` (a fixed `MB_FILL_LATENCY_MS`
//!   and nothing else), else the pessimistic defaults.
//!
//! A JSON model that doesn't parse or doesn't make sense is an error: the
//! engine refuses to start rather than quietly trade on another model.

use mb_contracts::exec::{CostModel, LandingModel};

pub fn from_env(get: impl Fn(&str) -> Option<String>) -> Result<(CostModel, LandingModel), String> {
    let get = |k: &str| get(k).filter(|v| !v.trim().is_empty());
    let costs = match get("MB_COSTS_JSON") {
        Some(j) => {
            let c: CostModel =
                serde_json::from_str(&j).map_err(|e| format!("MB_COSTS_JSON: {e}"))?;
            if c.priority_percentile > 100 {
                return Err("MB_COSTS_JSON: priority_percentile is over 100".into());
            }
            c
        }
        None => {
            let d = CostModel::PESSIMISTIC;
            let n = |k: &str, d: u64| get(k).and_then(|v| v.parse().ok()).unwrap_or(d);
            CostModel {
                base_fee: n("MB_COST_BASE_FEE", d.base_fee),
                priority_default: n("MB_COST_PRIORITY_DEFAULT", d.priority_default),
                priority_percentile: n("MB_COST_PRIORITY_PERCENTILE", 90).min(100) as u8,
                tip: n("MB_COST_TIP", d.tip),
                token_account_rent: n("MB_COST_TOKEN_ACCOUNT_RENT", d.token_account_rent),
            }
        }
    };
    let landing = match get("MB_LANDING_JSON") {
        Some(j) => {
            let l: LandingModel =
                serde_json::from_str(&j).map_err(|e| format!("MB_LANDING_JSON: {e}"))?;
            if l.delay_us[0] < 0 || l.delay_us.windows(2).any(|w| w[0] > w[1]) {
                return Err("MB_LANDING_JSON: delay_us must be non-negative and rising".into());
            }
            if l.fail_bps > 10_000 || l.exit_sandwich_bps > 10_000 || l.impact_half_life_us < 0 {
                return Err("MB_LANDING_JSON: a rate is over 100% or a time is negative".into());
            }
            l
        }
        None if get("MB_LANDING").as_deref() == Some("fixed") => {
            let ms = get("MB_FILL_LATENCY_MS")
                .and_then(|v| v.parse::<i64>().ok())
                .unwrap_or(400);
            LandingModel::fixed(ms * 1000)
        }
        None => LandingModel::PESSIMISTIC,
    };
    Ok((costs, landing))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashMap;

    fn run(vars: &[(&str, &str)]) -> Result<(CostModel, LandingModel), String> {
        let m: HashMap<String, String> = vars
            .iter()
            .map(|(k, v)| (k.to_string(), v.to_string()))
            .collect();
        from_env(|k| m.get(k).cloned())
    }

    #[test]
    fn defaults_are_pessimistic() {
        let (c, l) = run(&[]).unwrap();
        assert_eq!(c, CostModel::PESSIMISTIC);
        assert_eq!(l, LandingModel::PESSIMISTIC);
    }

    #[test]
    fn fixed_landing_and_cost_fields_still_work() {
        let (c, l) = run(&[
            ("MB_LANDING", "fixed"),
            ("MB_FILL_LATENCY_MS", "250"),
            ("MB_COST_TIP", "7"),
        ])
        .unwrap();
        assert_eq!(l, LandingModel::fixed(250_000));
        assert_eq!(c.tip, 7);
        assert_eq!(c.base_fee, CostModel::PESSIMISTIC.base_fee);
    }

    #[test]
    fn a_fitted_model_loads_from_json_and_wins() {
        let mut fitted = LandingModel::PESSIMISTIC;
        fitted.delay_us = [300_000, 500_000, 900_000, 1_400_000];
        fitted.fail_bps = 150;
        let costs = CostModel {
            tip: 0,
            ..CostModel::PESSIMISTIC
        };
        let lj = serde_json::to_string(&fitted).unwrap();
        let cj = serde_json::to_string(&costs).unwrap();
        let (c, l) = run(&[
            ("MB_LANDING_JSON", &lj),
            ("MB_COSTS_JSON", &cj),
            ("MB_LANDING", "fixed"),
            ("MB_COST_TIP", "99"),
        ])
        .unwrap();
        assert_eq!(l, fitted);
        assert_eq!(c, costs);
    }

    #[test]
    fn a_bad_json_model_refuses_to_start() {
        assert!(run(&[("MB_LANDING_JSON", "{")]).is_err());
        let mut l = LandingModel::PESSIMISTIC;
        l.delay_us = [900_000, 500_000, 900_000, 1_000_000];
        let lj = serde_json::to_string(&l).unwrap();
        let e = run(&[("MB_LANDING_JSON", &lj)]).unwrap_err();
        assert!(e.contains("rising"), "{e}");
        l = LandingModel::PESSIMISTIC;
        l.fail_bps = 20_000;
        let lj = serde_json::to_string(&l).unwrap();
        assert!(run(&[("MB_LANDING_JSON", &lj)]).is_err());
        let mut c = serde_json::to_value(CostModel::PESSIMISTIC).unwrap();
        c["priority_percentile"] = 150.into();
        assert!(run(&[("MB_COSTS_JSON", &c.to_string())]).is_err());
        // An empty value is no value.
        assert_eq!(
            run(&[("MB_LANDING_JSON", " ")]).unwrap().1,
            LandingModel::PESSIMISTIC
        );
    }
}

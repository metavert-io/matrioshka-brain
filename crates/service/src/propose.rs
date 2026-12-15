//! Policy proposals: an agent names a template, a pool and changes; the
//! brain builds the policy, adds the default invalidations and an expiry,
//! and checks it against the owner's mandate. Pure: the service supplies
//! the facts (the screen, the generated count, fees) and runs the replay.
//!
//! Provenance (who proposed it, from which memo, screen and evidence) is kept
//! in the brain's `proposals` table, keyed by the policy's name and hash, not
//! in the engine's policy contract: the engine never needs it, and the
//! contract stays v1.

use mb_contracts::policy::{POLICY_CONTRACT, Policy, Selector};
use mb_types::{InstrumentId, Ts};
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value, json};

use crate::settings::Settings;

const HOUR_US: i64 = 3_600_000_000;

/// Templates agents may build from: the policy files in `policies/`,
/// compiled in so the brain needs no files at run time.
pub const TEMPLATES: &[(&str, &str)] =
    &[("momentum", include_str!("../../../policies/momentum.toml"))];

pub fn template_text(name: &str) -> Option<&'static str> {
    TEMPLATES.iter().find(|t| t.0 == name).map(|t| t.1)
}

/// A template as policy JSON, with the defaults a policy file may leave out.
pub fn template(name: &str) -> Result<Value, String> {
    let text = template_text(name).ok_or_else(|| {
        format!(
            "no template named {name}; templates: {}",
            TEMPLATES.iter().map(|t| t.0).collect::<Vec<_>>().join(", ")
        )
    })?;
    let t: toml::Value = toml::from_str(text).map_err(|e| format!("template {name}: {e}"))?;
    let mut v = serde_json::to_value(t).map_err(|e| e.to_string())?;
    let o = v.as_object_mut().ok_or("a template is a table")?;
    o.entry("contract").or_insert(json!(POLICY_CONTRACT));
    o.entry("mode").or_insert(json!("paper"));
    o.entry("description").or_insert(json!(""));
    o.entry("model").or_insert(Value::Null);
    if let Some(i) = o.get_mut("invalidations").and_then(|i| i.as_object_mut()) {
        i.entry("rules").or_insert(json!([]));
    }
    if let Some(x) = o.get_mut("exit").and_then(|i| i.as_object_mut()) {
        x.entry("rule").or_insert(json!(""));
    }
    o.insert("valid_from".into(), json!(0));
    o.insert("expires_at".into(), json!(0));
    Ok(v)
}

/// What an agent sends.
#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct ProposeIn {
    pub template: String,
    /// The pool to trade (its address).
    pub pool: String,
    /// Changes to the template: `entry`, `description`, `latency_budget_ms`,
    /// and fields of `exit`, `size`, `limits` and `invalidations`.
    #[serde(default)]
    pub overrides: Map<String, Value>,
    /// Lifetime in hours (the mandate's default when left out).
    #[serde(default)]
    pub expiry_h: Option<f64>,
    #[serde(default)]
    pub memo_id: Option<i64>,
    #[serde(default)]
    pub agenda_id: Option<i64>,
    #[serde(default)]
    pub session: Option<String>,
    #[serde(default)]
    pub model: Option<String>,
    /// Check and replay without loading or recording it as accepted.
    #[serde(default)]
    pub dry_run: bool,
    /// Enters a rule-search candidate in the paper tournament: its id as
    /// `mb search` names it (8 hex characters); its numbers go in
    /// `overrides`. The policy is named `<template>-<pool>-s<id>` and takes
    /// one of the tournament's places.
    #[serde(default)]
    pub search_candidate: Option<String>,
    /// Set by `model.enter` only (never from an agent's JSON): the policy
    /// uses this registered model.
    #[serde(skip)]
    pub entrant: Option<Entrant>,
}

/// A registered model a proposal enters in the paper tournament.
#[derive(Clone, Debug, PartialEq)]
pub struct Entrant {
    /// The artifact hash (64 hex).
    pub hash: String,
    /// The manifest's name.
    pub name: String,
    /// Enter when `score >= threshold`.
    pub threshold: f64,
    /// The template the model's labels came from (its provenance).
    pub trained_on: Option<String>,
}

/// The name a proposal's policy gets: one per template and pool
/// ([`policy_name`]), and for a model entrant one per model too, so several
/// models can trade the same pool beside the rules-only policy.
pub fn proposal_name(p: &ProposeIn) -> String {
    let base = policy_name(&p.template, &p.pool);
    match (&p.entrant, &p.search_candidate) {
        (Some(e), _) => format!("{base}-{}", &e.hash[..e.hash.len().min(8)]),
        (None, Some(id)) => {
            let id: String = id
                .chars()
                .filter(|c| c.is_ascii_hexdigit())
                .take(8)
                .collect();
            format!("{base}-s{}", id.to_ascii_lowercase())
        }
        (None, None) => base,
    }
}

/// The owner's limits on agent-proposed policies.
#[derive(Clone, Debug, Serialize)]
pub struct Mandate {
    pub templates: Vec<String>,
    pub max_generated: i64,
    pub max_notional_quote: f64,
    pub max_quote_per_trade: f64,
    pub daily_loss_quote: f64,
    pub default_expiry_h: f64,
    pub max_expiry_h: f64,
    pub liquidity_floor_usd: f64,
    pub sim_hours: f64,
}

impl Mandate {
    pub fn from(s: &Settings) -> Self {
        Mandate {
            templates: s.strings("mandate.templates"),
            max_generated: s.i64("mandate.max_generated"),
            max_notional_quote: s.f64("mandate.max_notional_quote"),
            max_quote_per_trade: s.f64("mandate.max_quote_per_trade"),
            daily_loss_quote: s.f64("mandate.daily_loss_quote"),
            default_expiry_h: s.f64("mandate.default_expiry_h"),
            max_expiry_h: s.f64("mandate.max_expiry_h"),
            liquidity_floor_usd: s.f64("mandate.liquidity_floor_usd"),
            sim_hours: s.f64("mandate.sim_hours"),
        }
    }
}

/// Facts about the pool and the brain the service looks up.
#[derive(Clone, Debug, Default)]
pub struct Facts {
    pub instrument: Option<InstrumentId>,
    /// PumpSwap pool quoted in SOL (the only kind the engine trades).
    pub tradeable: bool,
    /// The latest screen: (id, passed, hours old).
    pub screen: Option<(i64, bool, f64)>,
    /// The token's current top-10 holder share (percent), if known.
    pub top10_pct: Option<f64>,
    /// Generated policies active now, other than this pool's.
    pub generated_active: i64,
    /// The pool's fees (bps, one way: LP + protocol + creator).
    pub fee_bps: f64,
    pub version: u32,
    pub now: Ts,
}

/// One check, pass or fail, with its reason.
#[derive(Clone, Debug, Serialize, PartialEq)]
pub struct Check {
    pub check: String,
    pub pass: bool,
    pub detail: String,
}

fn check(name: &str, pass: bool, detail: String) -> Check {
    Check {
        check: name.into(),
        pass,
        detail,
    }
}

/// The name a pool's generated policy has: one per template and pool, so a
/// new proposal for the same pool is a new version, not another policy.
pub fn policy_name(template: &str, pool: &str) -> String {
    let short: String = pool
        .chars()
        .filter(|c| c.is_ascii_alphanumeric())
        .take(8)
        .collect();
    format!("{template}-{short}")
}

const OVERRIDABLE: &[(&str, &[&str])] = &[
    ("entry", &[]),
    ("description", &[]),
    ("latency_budget_ms", &[]),
    (
        "exit",
        &["take_profit_pct", "stop_loss_pct", "max_hold_s", "rule"],
    ),
    ("size", &["quote_per_trade"]),
    (
        "limits",
        &[
            "max_positions",
            "max_notional_quote",
            "max_entries_per_hour",
            "max_slippage_bps",
            "min_liquidity_quote",
            "daily_loss_quote",
        ],
    ),
    (
        "invalidations",
        &[
            "max_ref_gap_pct",
            "reserve_drop_pct",
            "reserve_drop_window_s",
            "rules",
        ],
    ),
];

/// Applies the overrides to a template, refusing any field outside
/// [`OVERRIDABLE`] (the name, instruments, mode, model and times are the
/// brain's to set).
pub fn apply_overrides(base: &mut Value, over: &Map<String, Value>) -> Result<(), String> {
    for (k, v) in over {
        let Some((_, fields)) = OVERRIDABLE.iter().find(|x| x.0 == k) else {
            return Err(format!(
                "overrides.{k} can't be changed; allowed: {}",
                OVERRIDABLE
                    .iter()
                    .map(|x| x.0)
                    .collect::<Vec<_>>()
                    .join(", ")
            ));
        };
        if fields.is_empty() {
            base[k] = v.clone();
            continue;
        }
        let o = v
            .as_object()
            .ok_or_else(|| format!("overrides.{k} must be an object"))?;
        for (f, fv) in o {
            if !fields.contains(&f.as_str()) {
                return Err(format!(
                    "overrides.{k}.{f} can't be changed; allowed: {}",
                    fields.join(", ")
                ));
            }
            base[k][f] = fv.clone();
        }
    }
    Ok(())
}

/// The invalidation rules every generated policy carries, with what each
/// is for. A rule the agent already wrote is not added twice.
pub fn default_rules(m: &Mandate, f: &Facts) -> Vec<(String, &'static str)> {
    let top10 = f
        .top10_pct
        .filter(|x| x.is_finite())
        .map(|x| (x + 15.0).min(95.0))
        .unwrap_or(60.0);
    vec![
        (
            "mint_authority == 1 or freeze_authority == 1".into(),
            "authority change: the mint or freeze authority comes back",
        ),
        (
            format!("quote_reserve_usd < {}", fmt_num(m.liquidity_floor_usd)),
            "liquidity floor: the pool's quote reserve falls below the mandate's floor",
        ),
        (
            format!("top10_pct > {}", fmt_num(top10)),
            "holder concentration: the top-10 share jumps 15 points above today's",
        ),
    ]
}

fn fmt_num(x: f64) -> String {
    let r = (x * 100.0).round() / 100.0;
    if r.fract() == 0.0 {
        format!("{r:.0}")
    } else {
        format!("{r}")
    }
}

/// The result of building a proposal.
#[derive(Clone, Debug, Serialize)]
pub struct Built {
    pub policy: Option<Policy>,
    pub checks: Vec<Check>,
    pub defaults_added: Vec<String>,
    pub warnings: Vec<String>,
}

impl Built {
    pub fn passed(&self) -> bool {
        self.policy.is_some() && self.checks.iter().all(|c| c.pass)
    }
}

/// Builds the policy and runs every mandate check. The policy is returned
/// even when a check fails (so the agent sees what it would have been),
/// unless it couldn't be built at all.
pub fn build(p: &ProposeIn, m: &Mandate, f: &Facts) -> Built {
    let mut checks = vec![];
    let mut defaults_added = vec![];
    let allowed = m.templates.contains(&p.template);
    checks.push(check(
        "template",
        allowed,
        if allowed {
            format!("{} is allowed", p.template)
        } else {
            format!(
                "{} is not in the mandate's templates ({})",
                p.template,
                m.templates.join(", ")
            )
        },
    ));
    let failed = |checks: Vec<Check>, why: String| Built {
        policy: None,
        checks: [checks, vec![check("built", false, why)]].concat(),
        defaults_added: vec![],
        warnings: vec![],
    };
    let mut v = match template(&p.template) {
        Ok(v) => v,
        Err(e) => return failed(checks, e),
    };
    if let Err(e) = apply_overrides(&mut v, &p.overrides) {
        return failed(checks, e);
    }
    let Some(iid) = f.instrument else {
        return failed(checks, format!("unknown pool {}", p.pool));
    };
    let expiry_h = p.expiry_h.unwrap_or(m.default_expiry_h);
    v["name"] = json!(proposal_name(p));
    let mut warnings_extra = vec![];
    if let Some(e) = &p.entrant {
        // The model is the entry: its labels sampled every decision point
        // and exited by the template's rules. An agent's own entry
        // condition, if given, is a further gate.
        let gate = format!("score >= {}", e.threshold);
        v["entry"] = json!(match p.overrides.get("entry").and_then(|x| x.as_str()) {
            Some(own) if !own.trim().is_empty() => format!("({own}) and {gate}"),
            _ => gate,
        });
        v["model"] = json!(e.hash);
        if !p.overrides.contains_key("description") {
            v["description"] = json!(format!(
                "Paper entrant: model {} ({}), enter when its score >= {}; exits, size and limits from {}",
                e.name,
                &e.hash[..e.hash.len().min(12)],
                e.threshold,
                p.template
            ));
        }
        if let Some(t) = &e.trained_on
            && *t != p.template
        {
            warnings_extra.push(format!(
                "the model was trained on labels from {t}'s exits; this policy exits by {}",
                p.template
            ));
        }
    }
    if let Some(id) = &p.search_candidate
        && !p.overrides.contains_key("description")
    {
        v["description"] = json!(format!(
            "Paper entrant: rule-search candidate {id} on {}",
            p.template
        ));
    }
    v["version"] = json!(f.version);
    v["instruments"] = json!({"ids": [iid.0]});
    v["valid_from"] = json!(f.now);
    v["expires_at"] = json!(f.now + (expiry_h.max(0.0) * HOUR_US as f64) as i64);
    // Defaults the agent can't turn off.
    let inv = &mut v["invalidations"];
    if inv["max_ref_gap_pct"].as_f64().unwrap_or(0.0) <= 0.0 {
        inv["max_ref_gap_pct"] = json!(5.0);
        defaults_added.push("max_ref_gap_pct = 5: gap to the CoinGecko price".into());
    }
    if inv["reserve_drop_pct"].as_f64().unwrap_or(0.0) <= 0.0 {
        inv["reserve_drop_pct"] = json!(30.0);
        inv["reserve_drop_window_s"] = json!(60);
        defaults_added.push("reserve_drop_pct = 30 within 60 s: the drained-pool check".into());
    }
    let mut rules: Vec<String> = inv["rules"]
        .as_array()
        .map(|a| {
            a.iter()
                .filter_map(|x| x.as_str().map(String::from))
                .collect()
        })
        .unwrap_or_default();
    for (r, why) in default_rules(m, f) {
        if !rules
            .iter()
            .any(|x| x.replace(' ', "") == r.replace(' ', ""))
        {
            defaults_added.push(format!("{r}: {why}"));
            rules.push(r);
        }
    }
    inv["rules"] = json!(rules);
    let policy: Policy = match serde_json::from_value(v) {
        Ok(p) => p,
        Err(e) => return failed(checks, format!("not a policy: {e}")),
    };
    if let Err(e) = policy.validate() {
        return failed(checks, e);
    }

    checks.push(check(
        "tradeable",
        f.tradeable,
        if f.tradeable {
            "a PumpSwap pool quoted in SOL".into()
        } else {
            "the engine trades PumpSwap pools quoted in SOL only".into()
        },
    ));
    checks.push(match f.screen {
        Some((id, true, age)) if age <= 6.0 => {
            check("screen", true, format!("screen {id} passed {age:.1} h ago"))
        }
        Some((id, true, age)) => check(
            "screen",
            false,
            format!("screen {id} passed but is {age:.1} h old; ask for a new one (screen.request)"),
        ),
        Some((id, false, _)) => check(
            "screen",
            false,
            format!("the latest screen ({id}) failed; describe screen {id} for its reasons"),
        ),
        None => check(
            "screen",
            false,
            "the pool has not been screened; ask for one (screen.request)".into(),
        ),
    });
    let le = |name: &str, x: f64, max: f64, what: &str| {
        check(
            name,
            x <= max,
            format!(
                "{what} {} (mandate allows up to {})",
                fmt_num(x),
                fmt_num(max)
            ),
        )
    };
    checks.push(le(
        "size",
        policy.size.quote_per_trade,
        m.max_quote_per_trade,
        "quote_per_trade",
    ));
    checks.push(le(
        "notional",
        policy.limits.max_notional_quote,
        m.max_notional_quote,
        "max_notional_quote",
    ));
    checks.push(le(
        "daily_loss",
        policy.limits.daily_loss_quote,
        m.daily_loss_quote,
        "daily_loss_quote",
    ));
    let exp_ok = expiry_h > 0.0 && expiry_h <= m.max_expiry_h;
    checks.push(check(
        "expiry",
        exp_ok,
        format!(
            "expires in {} h (mandate allows up to {} h)",
            fmt_num(expiry_h),
            fmt_num(m.max_expiry_h)
        ),
    ));
    // Agents propose paper policies only: live trading is the owner's.
    let paper = policy.mode == mb_contracts::policy::Mode::Paper;
    checks.push(check(
        "paper",
        paper,
        if paper {
            "paper trading".into()
        } else {
            "agents propose paper policies only; live trading is the owner's".into()
        },
    ));
    let room = f.generated_active < m.max_generated;
    checks.push(check(
        "generated",
        room,
        format!(
            "{} other generated policies active (mandate allows {})",
            f.generated_active, m.max_generated
        ),
    ));
    if let Some(id) = &p.search_candidate {
        let ok = id.len() == 8 && id.chars().all(|c| c.is_ascii_hexdigit());
        checks.push(check(
            "search_candidate",
            ok,
            if ok {
                format!("rule-search candidate {id}")
            } else {
                format!("{id:?}: a candidate's id is the 8 hex characters `mb search` names it by")
            },
        ));
    }
    // Tournament entrants trade at the template's size, so their results
    // per trade compare with the incumbent's.
    if p.entrant.is_some() || p.search_candidate.is_some() {
        let want = template(&p.template)
            .ok()
            .and_then(|t| t["size"]["quote_per_trade"].as_f64());
        let ok = want.is_some_and(|w| (w - policy.size.quote_per_trade).abs() < 1e-12);
        checks.push(check(
            "same_size",
            ok,
            format!(
                "an entrant trades at {}'s size ({} SOL); this one at {}",
                p.template,
                want.map_or_else(|| "?".into(), fmt_num),
                fmt_num(policy.size.quote_per_trade)
            ),
        ));
    }
    let mut warnings = warnings(&policy, f.fee_bps);
    warnings.extend(warnings_extra);
    Built {
        policy: Some(policy),
        checks,
        defaults_added,
        warnings,
    }
}

/// Warnings that don't refuse: a stop or target within reach of the round
/// trip's fees and slippage, and so on.
pub fn warnings(p: &Policy, fee_bps: f64) -> Vec<String> {
    let mut w = vec![];
    // Fees both ways (slippage comes on top).
    let fees_pct = 2.0 * fee_bps / 100.0;
    if p.exit.stop_loss_pct <= fees_pct * 3.0 {
        w.push(format!(
            "stop_loss_pct {} is within 3× the round trip's fees ({} %): fees and noise will trigger it",
            fmt_num(p.exit.stop_loss_pct),
            fmt_num(fees_pct)
        ));
    }
    if p.exit.take_profit_pct <= fees_pct * 2.0 {
        w.push(format!(
            "take_profit_pct {} barely covers the round trip's fees ({} %)",
            fmt_num(p.exit.take_profit_pct),
            fmt_num(fees_pct)
        ));
    }
    if let Selector::Tier(t) = &p.instruments {
        w.push(format!("trades a whole tier ({t}), not one pool"));
    }
    w
}

#[cfg(test)]
mod tests {
    use super::*;

    fn mandate() -> Mandate {
        Mandate::from(&Settings::defaults())
    }

    fn facts() -> Facts {
        Facts {
            instrument: Some(InstrumentId(42)),
            tradeable: true,
            screen: Some((7, true, 0.5)),
            top10_pct: Some(30.0),
            generated_active: 0,
            fee_bps: 30.0,
            version: 1,
            now: 1_000 * HOUR_US,
        }
    }

    fn input() -> ProposeIn {
        serde_json::from_value(
            json!({"template": "momentum", "pool": "72cbfKmisjquy17EC2ALbWYPJioVUG7qwt2is94wc2hY"}),
        )
        .unwrap()
    }

    fn failing(b: &Built) -> Vec<String> {
        b.checks
            .iter()
            .filter(|c| !c.pass)
            .map(|c| c.check.clone())
            .collect()
    }

    #[test]
    fn the_template_builds_a_one_pool_policy_with_expiry_and_defaults() {
        let b = build(&input(), &mandate(), &facts());
        assert!(b.passed(), "{:?}", b.checks);
        // Paper, checked: agents never propose live trading.
        assert!(
            b.checks.iter().any(|c| c.check == "paper" && c.pass),
            "{:?}",
            b.checks
        );
        let p = b.policy.unwrap();
        assert_eq!(p.name, "momentum-72cbfKmi");
        assert_eq!(p.instruments, Selector::Ids(vec![InstrumentId(42)]));
        assert_eq!(p.valid_from, 1_000 * HOUR_US);
        assert_eq!(p.expires_at, 1_002 * HOUR_US, "the mandate's default 2 h");
        let rules = &p.invalidations.rules;
        assert!(rules.contains(&"mint_authority == 1 or freeze_authority == 1".to_string()));
        assert!(rules.contains(&"quote_reserve_usd < 10000".to_string()));
        assert!(rules.contains(&"top10_pct > 45".to_string()));
        assert_eq!(b.defaults_added.len(), 3, "{:?}", b.defaults_added);
        assert!(p.invalidations.max_ref_gap_pct > 0.0);
        assert!(p.invalidations.reserve_drop_pct > 0.0);
    }

    #[test]
    fn disabled_invalidations_are_turned_back_on() {
        let mut i = input();
        i.overrides = serde_json::from_value(json!({
            "invalidations": {"max_ref_gap_pct": 0.0, "reserve_drop_pct": 0.0,
                              "rules": ["mint_authority == 1 or freeze_authority == 1"]}
        }))
        .unwrap();
        let b = build(&i, &mandate(), &facts());
        let p = b.policy.unwrap();
        assert_eq!(p.invalidations.max_ref_gap_pct, 5.0);
        assert_eq!(p.invalidations.reserve_drop_pct, 30.0);
        assert_eq!(
            p.invalidations
                .rules
                .iter()
                .filter(|r| r.contains("mint_authority"))
                .count(),
            1,
            "an agent's own copy of a default isn't doubled"
        );
    }

    #[test]
    fn each_check_refuses_with_its_reason() {
        let m = mandate();
        let cases: Vec<(&str, ProposeIn, Facts)> = vec![
            (
                "tradeable",
                input(),
                Facts {
                    tradeable: false,
                    ..facts()
                },
            ),
            (
                "screen",
                input(),
                Facts {
                    screen: None,
                    ..facts()
                },
            ),
            (
                "screen",
                input(),
                Facts {
                    screen: Some((7, false, 0.1)),
                    ..facts()
                },
            ),
            (
                "screen",
                input(),
                Facts {
                    screen: Some((7, true, 9.0)),
                    ..facts()
                },
            ),
            (
                "size",
                {
                    let mut x = input();
                    x.overrides = serde_json::from_value(json!({"size": {"quote_per_trade": 0.9}, "limits": {"max_notional_quote": 1.5}})).unwrap();
                    x
                },
                facts(),
            ),
            (
                "notional",
                {
                    let mut x = input();
                    x.overrides =
                        serde_json::from_value(json!({"limits": {"max_notional_quote": 5.0}}))
                            .unwrap();
                    x
                },
                facts(),
            ),
            (
                "daily_loss",
                {
                    let mut x = input();
                    x.overrides =
                        serde_json::from_value(json!({"limits": {"daily_loss_quote": 9.0}}))
                            .unwrap();
                    x
                },
                facts(),
            ),
            (
                "expiry",
                {
                    let mut x = input();
                    x.expiry_h = Some(48.0);
                    x
                },
                facts(),
            ),
            (
                "generated",
                input(),
                Facts {
                    generated_active: 5,
                    ..facts()
                },
            ),
        ];
        for (want, i, f) in cases {
            let b = build(&i, &m, &f);
            assert_eq!(failing(&b), vec![want.to_string()], "{:?}", b.checks);
            assert!(!b.passed());
        }
        let mut m2 = mandate();
        m2.templates = vec!["other".into()];
        let b = build(&input(), &m2, &facts());
        assert_eq!(failing(&b), vec!["template"]);
        assert!(b.checks[0].detail.contains("not in the mandate"));
    }

    #[test]
    fn fields_outside_the_overridable_set_are_refused() {
        for o in [
            json!({"name": "x"}),
            json!({"instruments": {"tier": "hot"}}),
            json!({"expires_at": 0}),
            json!({"exit": {"bogus": 1}}),
            json!({"model": "abc"}),
            json!({"mode": "live"}),
        ] {
            let mut i = input();
            i.overrides = serde_json::from_value(o.clone()).unwrap();
            let b = build(&i, &mandate(), &facts());
            assert!(b.policy.is_none(), "{o} slipped through");
            assert!(!b.passed());
        }
        assert!(
            serde_json::from_value::<ProposeIn>(
                json!({"template": "momentum", "pool": "x", "live": true})
            )
            .is_err(),
            "unknown top-level fields are refused"
        );
    }

    #[test]
    fn an_unknown_pool_or_template_cannot_build() {
        let b = build(
            &input(),
            &mandate(),
            &Facts {
                instrument: None,
                ..facts()
            },
        );
        assert!(b.policy.is_none());
        let mut i = input();
        i.template = "nope".into();
        let mut m = mandate();
        m.templates.push("nope".into());
        assert!(build(&i, &m, &facts()).policy.is_none());
    }

    #[test]
    fn a_stop_inside_the_fees_is_warned_about() {
        let mut i = input();
        i.overrides =
            serde_json::from_value(json!({"exit": {"stop_loss_pct": 1.0, "take_profit_pct": 1.0}}))
                .unwrap();
        let b = build(&i, &mandate(), &facts());
        assert!(b.passed(), "a warning doesn't refuse");
        assert_eq!(b.warnings.len(), 2, "{:?}", b.warnings);
        assert!(b.warnings[0].contains("stop_loss_pct 1"));
        let ok = build(&input(), &mandate(), &facts());
        assert!(ok.warnings.is_empty(), "{:?}", ok.warnings);
    }

    /// The policy the engine's tests replay (`crates/engine/tests/data/`)
    /// is exactly what a proposal builds, so "the engine honours proposals"
    /// is tested on the real thing. `MB_BLESS=1` rewrites it.
    #[test]
    fn the_engine_fixture_is_what_a_proposal_builds() {
        let path = concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../engine/tests/data/proposed_policy.json"
        );
        let i: ProposeIn = serde_json::from_value(json!({
            "template": "momentum", "pool": "T1pool", "expiry_h": 0.025,
            "overrides": {"entry": "price_usd > 0"}
        }))
        .unwrap();
        let f = Facts {
            instrument: Some(InstrumentId(1)),
            now: 1_796_000_000_000_000,
            ..facts()
        };
        let b = build(&i, &mandate(), &f);
        assert!(b.passed(), "{:?}", b.checks);
        let got = serde_json::to_string_pretty(&b.policy.unwrap()).unwrap() + "\n";
        if std::env::var("MB_BLESS").is_ok() {
            std::fs::write(path, &got).unwrap();
        }
        let want = std::fs::read_to_string(path).expect("run with MB_BLESS=1 to create it");
        assert_eq!(
            got, want,
            "the proposal changed: rerun with MB_BLESS=1 and check the engine tests"
        );
    }

    #[test]
    fn an_entrant_enters_on_its_score_with_the_templates_exits() {
        let mut i = input();
        i.entrant = Some(Entrant {
            hash: "ab12cd34".repeat(8),
            name: "gbdt-net-positive".into(),
            threshold: 0.41,
            trained_on: Some("momentum".into()),
        });
        let b = build(&i, &mandate(), &facts());
        assert!(b.passed(), "{:?}", b.checks);
        assert!(b.warnings.is_empty(), "{:?}", b.warnings);
        let p = b.policy.unwrap();
        assert_eq!(p.name, "momentum-72cbfKmi-ab12cd34");
        assert_eq!(p.model.as_deref(), Some("ab12cd34".repeat(8).as_str()));
        assert_eq!(p.entry, "score >= 0.41");
        assert_eq!(p.exit.take_profit_pct, 12.0, "the template's exits");
        assert_eq!(b.defaults_added.len(), 3, "the default invalidations too");
        assert!(p.description.contains("gbdt-net-positive"));
        // The agent's own entry is a further gate; a different template
        // than the labels' is warned about.
        i.overrides =
            serde_json::from_value(json!({"entry": "quote_reserve_usd > 20000"})).unwrap();
        i.entrant.as_mut().unwrap().trained_on = Some("breakout".into());
        let b = build(&i, &mandate(), &facts());
        let p = b.policy.unwrap();
        assert_eq!(p.entry, "(quote_reserve_usd > 20000) and score >= 0.41");
        assert_eq!(b.warnings.len(), 1, "{:?}", b.warnings);
        assert!(b.warnings[0].contains("breakout"));
        // An agent can't set the entrant itself.
        assert!(
            serde_json::from_value::<ProposeIn>(
                json!({"template": "momentum", "pool": "x", "entrant": {"hash": "x"}})
            )
            .is_err()
        );
    }

    #[test]
    fn a_search_candidate_enters_at_the_templates_size() {
        let mut i = input();
        i.search_candidate = Some("1a2B3c4d".into());
        assert!(
            proposal_name(&i).ends_with("-s1a2b3c4d"),
            "{}",
            proposal_name(&i)
        );
        i.overrides = serde_json::from_value(json!({"entry": "ret_5m > 0.041"})).unwrap();
        let b = build(&i, &mandate(), &facts());
        assert!(failing(&b).is_empty(), "{:?}", b.checks);
        let p = b.policy.unwrap();
        assert!(p.description.contains("rule-search candidate 1a2B3c4d"));
        // Another size: refused.
        i.overrides = serde_json::from_value(json!({"size": {"quote_per_trade": 0.25}})).unwrap();
        let b = build(&i, &mandate(), &facts());
        assert_eq!(failing(&b), vec!["same_size"]);
        // A malformed id.
        i.overrides = Default::default();
        i.search_candidate = Some("xyz".into());
        assert_eq!(
            failing(&build(&i, &mandate(), &facts())),
            vec!["search_candidate"]
        );
        // An ordinary proposal may change the size.
        i.search_candidate = None;
        i.overrides = serde_json::from_value(json!({"size": {"quote_per_trade": 0.25}})).unwrap();
        assert!(failing(&build(&i, &mandate(), &facts())).is_empty());
    }

    #[test]
    fn names_are_stable_per_pool_and_valid() {
        assert_eq!(
            policy_name("momentum", "abc-DEF_123456789"),
            "momentum-abcDEF12"
        );
        let n = policy_name("momentum", "72cbfKmisjquy17EC2ALbWYPJioVUG7qwt2is94wc2hY");
        assert!(n.chars().all(|c| c.is_ascii_alphanumeric() || c == '-'));
    }
}

//! `mb shadow` (shadow mode's agreement report: paper intents simulated on
//! mainnet, never signed or sent) and `mb measure` (round trips to the RPC
//! and senders).

use serde_json::Value;

use crate::{Api, print};

pub async fn shadow(api: &Api, json: bool, hours: Option<i64>) -> anyhow::Result<()> {
    let path = match hours {
        Some(h) => format!("/shadow?hours={h}"),
        None => "/shadow".into(),
    };
    let v = api.get(&path).await?;
    print(json, &v, print_shadow);
    Ok(())
}

pub async fn measure(api: &Api, json: bool, now: bool) -> anyhow::Result<()> {
    let v = if now {
        api.post("/measure", serde_json::json!({})).await?
    } else {
        api.get("/measure").await?
    };
    print(json, &v, print_measure);
    Ok(())
}

fn f(x: &Value, digits: usize) -> String {
    x.as_f64()
        .map(|v| format!("{v:.digits$}"))
        .unwrap_or_else(|| "-".into())
}

fn counts(v: &Value) -> String {
    let m = v.as_object().cloned().unwrap_or_default();
    if m.is_empty() {
        return "none".into();
    }
    m.iter()
        .map(|(k, n)| format!("{k} {n}"))
        .collect::<Vec<_>>()
        .join(", ")
}

pub fn print_shadow(v: &Value) {
    println!(
        "SHADOW MODE (PAPER; nothing signed or sent), last {} h",
        v["window_hours"]
    );
    let s = &v["state"];
    if s["enabled"] == Value::Bool(true) {
        println!(
            "  on: payer {}, {} of {} simulations in the last hour, {} RPC calls since start, {} dropped",
            s["payer"].as_str().unwrap_or("?"),
            s["last_hour"],
            s["per_hour"],
            s["rpc_calls"],
            s["dropped"]
        );
    } else if s.is_object() {
        println!("  off: {}", s["off_reason"].as_str().unwrap_or("?"));
    }
    println!(
        "  shadowed {}  simulated {}  ok {}  failed {}  success {}  paper/chain disagree {}",
        v["shadowed"],
        v["simulated"],
        v["ok"],
        v["failed"],
        v["success_rate"]
            .as_f64()
            .map(|r| format!("{:.1}%", r * 100.0))
            .unwrap_or_else(|| "-".into()),
        v["disagreements"]
    );
    println!("  failures: {}", counts(&v["failures"]));
    println!("  skipped:  {}", counts(&v["skipped"]));
    println!("  errors:   {}", counts(&v["errors"]));
    for (k, label) in [
        ("out_diff_bps", "out, chain vs paper (bps)"),
        ("abs_out_diff_bps", "|out| difference (bps)"),
        ("fees_diff_bps", "pool fees, chain vs paper (bps)"),
        ("compute_units", "compute units"),
        ("slot_lag", "slots, decision to simulation"),
    ] {
        let d = &v[k];
        println!(
            "  {label:<32} n {:>4}  p50 {:>9}  p90 {:>9}  mean {:>9}",
            d["n"],
            f(&d["p50"], 1),
            f(&d["p90"], 1),
            f(&d["mean"], 1)
        );
    }
    let recent = v["recent"].as_array().cloned().unwrap_or_default();
    if !recent.is_empty() {
        println!("  recent:");
    }
    for r in recent.iter().take(10) {
        println!(
            "    intent {:>6} {:<4} {:<8} {:<7} {:<24} paper out {:>14} chain {:>14} {}",
            r["intent"],
            r["side"].as_str().unwrap_or("?"),
            r["policy"].as_str().unwrap_or("?"),
            r["outcome"].as_str().unwrap_or("?"),
            r["why"].as_str().unwrap_or(""),
            r["paper_out"],
            r["sim_out"],
            r["out_diff_bps"]
                .as_f64()
                .map(|d| format!("{d:+.1} bps"))
                .unwrap_or_default()
        );
    }
    if let Some(n) = v["note"].as_str() {
        println!("  {n}");
    }
}

pub fn print_measure(v: &Value) {
    println!(
        "ROUND TRIPS from the brain (measured {})",
        v["measured_at"].as_str().unwrap_or("never")
    );
    println!(
        "  {:<36} {:<10} {:>7} {:>9} {:>9} {:>9}",
        "target", "method", "ok", "p50 ms", "p90 ms", "max ms"
    );
    for r in v["latest"].as_array().into_iter().flatten() {
        println!(
            "  {:<36} {:<10} {:>3}/{:<3} {:>9} {:>9} {:>9}{}",
            r["target"].as_str().unwrap_or("?"),
            r["method"].as_str().unwrap_or("?"),
            r["ok"],
            r["samples"],
            f(&r["p50_ms"], 1),
            f(&r["p90_ms"], 1),
            f(&r["max_ms"], 1),
            r["error"]
                .as_str()
                .map(|e| format!("  ({e})"))
                .unwrap_or_default()
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn the_reports_print_whatever_they_get() {
        print_shadow(&json!({
            "window_hours": 24, "shadowed": 3, "simulated": 2, "ok": 1, "failed": 1,
            "success_rate": 0.5, "disagreements": 1,
            "failures": {"ExceededSlippage": 1}, "skipped": {"budget": 1}, "errors": {},
            "out_diff_bps": {"n": 1, "p50": -12.5, "p90": -12.5, "mean": -12.5},
            "state": {"enabled": true, "payer": "P", "last_hour": 2, "per_hour": 20,
                      "rpc_calls": 9, "dropped": 0},
            "recent": [{"intent": 5, "side": "buy", "policy": "momentum", "outcome": "ok",
                        "why": "", "paper_out": 100, "sim_out": 99, "out_diff_bps": -100.0}],
            "note": "paper"
        }));
        print_shadow(
            &json!({"state": {"enabled": false, "off_reason": "MB_SHADOW_PAYER not set"}}),
        );
        print_shadow(&json!({}));
        print_measure(&json!({"measured_at": "2026-12-07T00:00:00Z", "latest": [
            {"target": "rpc", "method": "getSlot", "ok": 5, "samples": 5,
             "p50_ms": 12.3, "p90_ms": 20.1, "max_ms": 30.0, "error": null},
            {"target": "sender-0", "method": "ping", "ok": 0, "samples": 5,
             "p50_ms": null, "p90_ms": null, "max_ms": null, "error": "ping: HTTP 503"}
        ]}));
        print_measure(&json!({}));
        assert_eq!(counts(&json!({"a": 1, "b": 2})), "a 1, b 2");
        assert_eq!(counts(&json!({})), "none");
    }
}

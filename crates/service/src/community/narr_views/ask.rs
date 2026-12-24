//! The measures for Ask's `narratives_now` (`by`: "which narratives have the
//! most volume this week?") and for agents (MCP `find narratives`).
//!
//! Only numbers made in code reach the model: the measures, their words
//! and the caveat that volume counts every trade, bots included, which the
//! tool's description asks it to say whenever it gives volume.

use serde_json::{Value, json};

use super::By;
use crate::community::ask::tools::Out;
use crate::{Service, ServiceError};

/// The `by` property of `narratives_now`'s schema.
pub fn by_schema() -> Value {
    json!({"type": "string", "enum": ["people", "volume", "pool_sol", "graduations"],
           "description": "What to rank by: people taking part (default), volume (SOL traded in the narrative's coins), pool_sol (SOL still in the pools of its coins that started in the window) or graduations."})
}

/// `by` from a lookup's input (people when absent).
pub fn by_of(input: &Value) -> Result<By, String> {
    match &input["by"] {
        Value::Null => Ok(By::People),
        b => b
            .as_str()
            .and_then(By::parse)
            .ok_or_else(|| super::BY_ERROR.to_string()),
    }
}

/// A ranked narrative's measures as the model reads them.
pub fn item(o: &mut Value, n: &Value) {
    o["volume_sol"] = n["volume"].clone();
    o["sol_in_pools"] = n["pool_sol"].clone();
    o["sol_traded_per_person"] = n["per_person"].clone();
    if let Some(w) = n["per_person_words"].as_str() {
        o["much_sol_per_person"] = json!(w);
    }
}

/// The ranking's measures as the model reads them.
pub fn body(body: &mut Value, v: &Value, by: By) {
    body["ranked_by"] = json!(by.as_str());
    body["ranked_by_means"] = json!(by.means());
    body["pump_overall"]["volume_sol"] = v["pump"]["volume"].clone();
    body["pump_overall"]["sol_in_pools"] = v["pump"]["pool_sol"].clone();
    body["pump_overall"]["sol_traded_per_person"] = v["pump"]["per_person"].clone();
    body["volume_note"] = json!(format!(
        "{} Say so whenever you give a volume.",
        super::VOLUME_NOTE
    ));
    body["volume_method"] = v["volume_method"].clone();
    if let Some(w) = v["volume_words"].as_str() {
        body["volume_read"] = json!(w);
    }
    body["sol_in_pools_means"] = json!(super::POOL_SOL_WORDS);
}

/// The lookup's label: "Narratives by volume (SOL traded), last 7 days".
pub fn label(by: By, days: i64) -> String {
    let what = match by {
        By::People => "people",
        b => b.phrase(),
    };
    format!(
        "Narratives by {what}, last {days} {}",
        if days == 1 { "day" } else { "days" }
    )
}

/// Who a narratives lookup's data comes from: its own sources, and
/// CoinGecko (GeckoTerminal's pool volume) when its answer gives volume.
pub fn sources(name: &str, out: &Out) -> Vec<String> {
    let mut s = crate::community::narratives_ui::ask::sources(name);
    let volume = out.body["narratives"]
        .as_array()
        .into_iter()
        .flatten()
        .any(|n| n["volume_sol"].as_f64().is_some_and(|x| x > 0.0))
        || out.body["pump_overall"]["volume_sol"]
            .as_f64()
            .is_some_and(|x| x > 0.0);
    if volume && !s.iter().any(|x| x == "coingecko") {
        s.push("coingecko".into());
    }
    s
}

/// Agents' `find narratives` (MCP, read scope): the ranking over `days`
/// (1–28, default 7) by `by` (default people), at most `limit` (50), from
/// the route's kept answer (`http::cached_ranking`).
pub async fn find(svc: &Service, a: &Value) -> Result<Value, ServiceError> {
    let Some(c) = svc.dev.community() else {
        return Err(ServiceError::NotFound(
            "narratives are off on this brain".into(),
        ));
    };
    let days = a.get("days").and_then(Value::as_i64).unwrap_or(7);
    if !(1..=28).contains(&days) {
        return Err(ServiceError::BadRequest("days: 1 to 28".into()));
    }
    let by = by_of(&json!({"by": a.get("by").cloned().unwrap_or(Value::Null)}))
        .map_err(ServiceError::BadRequest)?;
    let n = a
        .get("limit")
        .and_then(Value::as_i64)
        .unwrap_or(50)
        .clamp(1, 200) as usize;
    // The same kept answer as the route, on the public reads' pool (review F4).
    let v = super::http::cached_ranking(svc, &c, days, by)
        .await
        .map_err(ServiceError::Internal)?;
    let items: Vec<Value> = v["narratives"]
        .as_array()
        .into_iter()
        .flatten()
        .take(n)
        .map(|x| {
            json!({
                "slug": x["tag"]["slug"], "label": x["tag"]["label"], "kind": x["kind"],
                "parent": x["tag"]["parent"],
                "people": x["participation"], "graduations": x["graduations"], "coins": x["coins"],
                "volume_sol": x["volume"], "pool_sol": x["pool_sol"], "per_person_sol": x["per_person"],
                "much_sol_per_person": x["per_person_words"],
                "stage": x["stage"]["stage"],
            })
        })
        .collect();
    Ok(json!({
        "days": days,
        "by": by.as_str(),
        "by_means": by.means(),
        "pump": v["pump"],
        "narratives": items,
        "volume_note": super::VOLUME_NOTE,
        "volume_method": v["volume_method"],
        "volume_read": v["volume_words"],
        "sources": v["sources"],
    }))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn by_reads_from_the_input_and_the_label_says_it() {
        assert_eq!(by_of(&json!({})), Ok(By::People));
        assert_eq!(by_of(&json!({"by": "volume"})), Ok(By::Volume));
        assert!(by_of(&json!({"by": 3})).is_err());
        assert!(by_of(&json!({"by": "usd"})).is_err());
        assert_eq!(label(By::People, 7), "Narratives by people, last 7 days");
        assert_eq!(label(By::Volume, 1), "Narratives by volume, last 1 day");
        assert_eq!(
            label(By::PoolSol, 28),
            "Narratives by SOL still in pools, last 28 days"
        );
        assert_eq!(by_schema()["enum"].as_array().unwrap().len(), 4);
    }

    #[test]
    fn volume_brings_coingecko_into_the_sources() {
        let out = |body: Value| Out {
            outcome: "found",
            body,
            kind: "narratives",
            reference: None,
            label: String::new(),
            series: None,
            coins: vec![],
        };
        assert_eq!(
            sources(
                "narratives_now",
                &out(json!({"narratives": [{"volume_sol": 0.0}]}))
            ),
            vec!["solana"]
        );
        assert_eq!(
            sources(
                "narratives_now",
                &out(json!({"narratives": [{"volume_sol": 12.5}]}))
            ),
            vec!["solana", "coingecko"]
        );
        let mut b = json!({"pump_overall": {}});
        body(&mut b, &json!({"pump": {"volume": 9.0}}), By::Volume);
        assert!(
            b["volume_note"]
                .as_str()
                .unwrap()
                .contains("bots and wash trading included")
        );
        assert_eq!(
            sources("narratives_now", &out(b)),
            vec!["solana", "coingecko"]
        );
    }
}

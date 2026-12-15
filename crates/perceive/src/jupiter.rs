//! Jupiter's quote API: the price of a route the engine doesn't model (an
//! "external leg"), first the SOL↔USDC hop. Every response is stored as
//! evidence before it is used.
//!
//! The default is `GET https://api.jup.ag/swap/v1/quote`, which needs no key
//! (keyless callers get 0.5 requests a second, Dec 2026) and prices the
//! router path, where we build the transaction ourselves. A key, if one is
//! configured, goes in `x-api-key`.

use std::sync::Arc;
use std::time::{Duration, Instant};

use chrono::Utc;
use mb_contracts::ExternalQuote;
use mb_store::{NewEvidence, Store};
use mb_types::{Pubkey, Ts, now_us};
use serde_json::Value;

pub const BASE: &str = "https://api.jup.ag";
/// The quote path under the base.
pub const QUOTE_PATH: &str = "/swap/v1/quote";

#[derive(Clone)]
pub struct Jupiter {
    http: reqwest::Client,
    base: Arc<str>,
    key: Option<Arc<str>>,
    store: Store,
}

/// A stored quote: the parsed quote, the evidence it came from and when the
/// answer arrived.
#[derive(Clone, Debug)]
pub struct Quoted {
    pub quote: ExternalQuote,
    pub evidence: [u8; 32],
    pub received_at: Ts,
    pub latency_ms: u32,
}

impl Jupiter {
    /// `base`: None for Jupiter itself (tests point it at a fake).
    pub fn new(base: Option<&str>, key: Option<&str>, store: Store) -> Self {
        let http = reqwest::Client::builder()
            .timeout(Duration::from_secs(10))
            .user_agent("matrioshka-brain/0.1")
            .build()
            .expect("http client");
        Jupiter {
            http,
            base: base.unwrap_or(BASE).trim_end_matches('/').into(),
            key: key.filter(|k| !k.is_empty()).map(Into::into),
            store,
        }
    }

    pub fn store(&self) -> &Store {
        &self.store
    }

    /// Quotes `amount_in` (raw units) of `mint_in` into `mint_out`, stores
    /// the response as evidence and parses it. `valid_for_us` goes into the
    /// quote: how long it may be used.
    pub async fn quote(
        &self,
        mint_in: Pubkey,
        mint_out: Pubkey,
        amount_in: u64,
        slippage_bps: u16,
        valid_for_us: u64,
    ) -> anyhow::Result<Quoted> {
        let query = [
            ("inputMint", mint_in.to_string()),
            ("outputMint", mint_out.to_string()),
            ("amount", amount_in.to_string()),
            ("slippageBps", slippage_bps.to_string()),
            ("restrictIntermediateTokens", "true".to_string()),
        ];
        let mut req = self
            .http
            .get(format!("{}{QUOTE_PATH}", self.base))
            .header("accept", "application/json")
            .query(&query);
        if let Some(k) = &self.key {
            req = req.header("x-api-key", &**k);
        }
        let started = Instant::now();
        let res = req.send().await?;
        let status = res.status().as_u16();
        let body = res.bytes().await?;
        let latency_ms = started.elapsed().as_millis() as u32;
        let received_at = now_us();
        let params = serde_json::json!({
            "path": QUOTE_PATH,
            "query": query.iter().map(|(k, v)| (k.to_string(), Value::String(v.clone()))).collect::<serde_json::Map<_, _>>(),
        });
        let evidence = self
            .store
            .evidence
            .put(NewEvidence {
                source: "jupiter_rest",
                endpoint: QUOTE_PATH,
                params,
                status: status as i32,
                fetched_at: Utc::now(),
                latency_ms: Some(latency_ms as i32),
                items: 1,
                bytes: &body,
            })
            .await?;
        anyhow::ensure!(
            (200..300).contains(&status),
            "Jupiter HTTP {status}: {}",
            String::from_utf8_lossy(&body)
                .chars()
                .take(200)
                .collect::<String>()
        );
        let v: Value = serde_json::from_slice(&body)?;
        let quote = parse_quote(&v, valid_for_us)
            .ok_or_else(|| anyhow::anyhow!("Jupiter answered without a usable quote"))?;
        anyhow::ensure!(
            quote.mint_in == mint_in && quote.mint_out == mint_out && quote.amount_in == amount_in,
            "Jupiter quoted another swap than the one asked for"
        );
        Ok(Quoted {
            quote,
            evidence,
            received_at,
            latency_ms,
        })
    }
}

fn u64_of(v: &Value) -> Option<u64> {
    match v {
        Value::String(s) => s.parse().ok(),
        Value::Number(n) => n.as_u64(),
        _ => None,
    }
}

/// A quote from Jupiter's quote response (v1 `/quote`; v2 `/order` answers
/// parse too, without a slot). Amounts are raw units.
pub fn parse_quote(v: &Value, valid_for_us: u64) -> Option<ExternalQuote> {
    let labels: Vec<&str> = v["routePlan"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|r| r["swapInfo"]["label"].as_str())
        .collect();
    let mut seen = vec![];
    for l in labels {
        if !seen.contains(&l) {
            seen.push(l);
        }
    }
    let amount_out = u64_of(&v["outAmount"])?;
    Some(ExternalQuote {
        venue: mb_contracts::exec::Venue::Jupiter,
        mint_in: v["inputMint"].as_str()?.parse().ok()?,
        mint_out: v["outputMint"].as_str()?.parse().ok()?,
        amount_in: u64_of(&v["inAmount"])?,
        amount_out,
        min_out: u64_of(&v["otherAmountThreshold"]).unwrap_or(amount_out),
        slippage_bps: v["slippageBps"]
            .as_u64()
            .map(|x| x.min(u16::MAX as u64) as u16)
            .unwrap_or(0),
        context_slot: v["contextSlot"].as_u64(),
        price_impact_pct: crate::coingecko::parse::num(&v["priceImpactPct"]),
        route_label: seen.join("+"),
        valid_for_us,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_a_v1_quote() {
        let v: Value = serde_json::from_str(
            r#"{"inputMint":"EPjFWdd5AufqSSqeM2qN1xzybapC8G4wEGGkZwyTDt1v","inAmount":"6000000",
            "outputMint":"So11111111111111111111111111111111111111112","outAmount":"97399480",
            "otherAmountThreshold":"96912483","swapMode":"ExactIn","slippageBps":50,
            "priceImpactPct":"0.0000324280947616245341212216","contextSlot":478590575,
            "routePlan":[{"swapInfo":{"label":"BisonFi"},"percent":100},
                         {"swapInfo":{"label":"BisonFi"},"percent":100}]}"#,
        )
        .unwrap();
        let q = parse_quote(&v, 60_000_000).unwrap();
        assert_eq!(q.amount_in, 6_000_000);
        assert_eq!(q.amount_out, 97_399_480);
        assert_eq!(q.min_out, 96_912_483);
        assert_eq!(q.slippage_bps, 50);
        assert_eq!(q.context_slot, Some(478_590_575));
        assert_eq!(q.route_label, "BisonFi");
        assert_eq!(q.mint_out, *mb_types::known::WSOL);
        assert!((q.price_impact_pct.unwrap() - 3.2428e-5).abs() < 1e-9);
    }

    #[test]
    fn a_quote_without_amounts_is_refused() {
        let v = serde_json::json!({"inputMint": "So11111111111111111111111111111111111111112", "error": "no route"});
        assert!(parse_quote(&v, 1).is_none());
    }
}

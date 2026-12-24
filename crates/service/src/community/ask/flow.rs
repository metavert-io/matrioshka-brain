//! `trade_flow {pool, hours}`: buying against
//! selling in one coin's pool, from the trades the brain holds (CoinGecko's,
//! recorded for the pools it watches): counts each way, SOL (the pool's
//! quote, when it is SOL) and USD volume, the largest buys (when and how
//! big; never who), how many distinct wallets traded and how many of them
//! the brain saw trade in this pool for the first time. Wallets are only
//! ever counted. Too few trades: the coin is collected on demand.

use chrono::{DateTime, Duration, Utc};
use mb_store::community_ask as store;
use serde_json::{Value, json};

use super::prices::sig;
use super::tools::{self, Ctx, Miss, Out};

/// The longest window, in hours.
pub const MAX_HOURS: i64 = 24;
/// Fewer trades than this in the window is too little to read a flow from.
pub const MIN_TRADES: i64 = 3;
/// Largest buys listed.
const LARGEST: i64 = 5;
const WSOL: &str = "So11111111111111111111111111111111111111112";

pub async fn lookup(cx: &mut Ctx<'_>, input: &Value) -> Result<Out, Miss> {
    let hours = match &input["hours"] {
        Value::Null => 6,
        h => h
            .as_i64()
            .filter(|h| (1..=MAX_HOURS).contains(h))
            .ok_or(format!("hours: 1 to {MAX_HOURS}"))?,
    };
    let asked = input["pool"].as_str().unwrap_or("").trim().to_string();
    let pool = tools::resolve_pool(cx, &asked).await?;
    let pg = &cx.svc.store.pg;
    let now = cx.now;
    let since = now - Duration::hours(hours);
    let f = store::trade_flow(pg, &pool, since, now)
        .await
        .map_err(tools::internal)?;
    let symbols = store::symbols_of(pg, std::slice::from_ref(&pool))
        .await
        .map_err(tools::internal)?;
    let symbol = symbols.get(&pool).cloned();
    let in_sol = store::quote_mint_of(pg, &pool)
        .await
        .map_err(tools::internal)?
        .as_deref()
        == Some(WSOL);
    let label = match symbol.as_deref() {
        Some(s) => format!("${}'s buys and sells, last {hours} h", super::clean(s, 16)),
        None => format!("The pool's buys and sells, last {hours} h"),
    };
    let mut body = json!({"pool": pool, "symbol": symbol, "covers_hours": hours,
                          "source": "the trades the brain holds for this pool (from CoinGecko)"});
    let n = f.buys + f.sells;
    let mut outcome = tools::FOUND;
    if n < MIN_TRADES {
        outcome = tools::TOO_LITTLE;
        let words = super::acquire::ask_for(cx, &asked, Some(&pool), symbol.as_deref()).await;
        body["trades"] = json!(n);
        body["note"] = json!(format!(
            "The brain holds too few trades for this pool in that window to show its flow. {words}"
        ));
    } else {
        let quote = |v: f64| if in_sol { sig(v) } else { Value::Null };
        let largest: Vec<Value> = store::largest_buys(pg, &pool, since, now, LARGEST)
            .await
            .map_err(tools::internal)?
            .into_iter()
            .map(|(t, q, usd)| json!({"at": t.timestamp_millis(), "sol": quote(q), "usd": usd.map(|u| u.round())}))
            .collect();
        body["buys"] = json!(f.buys);
        body["sells"] = json!(f.sells);
        body["buy_sol"] = quote(f.buy_quote);
        body["sell_sol"] = quote(f.sell_quote);
        body["buy_usd"] = json!(f.buy_usd.round());
        body["sell_usd"] = json!(f.sell_usd.round());
        body["net_usd"] = json!((f.buy_usd - f.sell_usd).round());
        body["buy_share_pct"] = json!(((f.buys as f64 / n as f64) * 1000.0).round() / 10.0);
        body["wallets"] = json!(f.wallets);
        body["new_wallets"] = json!(f.new_wallets);
        body["largest_buys"] = json!(largest);
        body["first_trade_at"] = json!(f.first.map(|t| t.timestamp_millis()));
        body["last_trade_at"] = json!(f.last.map(|t| t.timestamp_millis()));
        // Say when its record starts inside the window (the counts are a floor).
        if f.earliest.is_some_and(|e: DateTime<Utc>| e > since) {
            body["note"] = json!(
                "The brain's record of this pool's trades starts inside the window, so these counts may miss earlier trades; \"new\" wallets are new to what the brain holds."
            );
        } else {
            body["note"] = json!(
                "\"New\" wallets are ones the brain hadn't seen trade in this pool before the window."
            );
        }
    }
    tools::humanize(&mut body, now);
    Ok(Out {
        body,
        // A coin chip: the panel opens its card by the pool.
        kind: "coin",
        reference: Some(pool.clone()),
        label,
        series: None,
        outcome,
        coins: vec![pool],
    })
}

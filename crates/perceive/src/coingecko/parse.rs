//! Parsers from GeckoTerminal JSON:API responses to brain types. Numbers
//! arrive as strings; anything missing or malformed becomes `None` rather
//! than a guess.

use chrono::{DateTime, Utc};
use mb_contracts::{Holder, Holders, PoolStats, Side, TokenInfo, Trade, Window};
use mb_types::{Pubkey, Ts};
use serde_json::Value;

/// A number that may be a JSON number or a numeric string.
pub fn num(v: &Value) -> Option<f64> {
    match v {
        Value::Number(n) => n.as_f64(),
        Value::String(s) => s.parse::<f64>().ok().filter(|x| x.is_finite()),
        _ => None,
    }
}

fn int(v: &Value) -> u32 {
    v.as_u64()
        .map(|x| x.min(u32::MAX as u64) as u32)
        .unwrap_or(0)
}

fn yes_no(v: &Value) -> Option<bool> {
    match v.as_str()? {
        "yes" => Some(true),
        "no" => Some(false),
        _ => None,
    }
}

pub fn time(v: &Value) -> Option<DateTime<Utc>> {
    DateTime::parse_from_rfc3339(v.as_str()?)
        .ok()
        .map(|d| d.with_timezone(&Utc))
}

/// Strips the "solana_" prefix from a JSON:API id.
pub fn id_address(id: &str) -> &str {
    id.split_once('_').map(|(_, a)| a).unwrap_or(id)
}

#[derive(Debug, Clone, Default)]
pub struct TokenMeta {
    pub address: String,
    pub symbol: Option<String>,
    pub name: Option<String>,
    pub decimals: Option<i16>,
    pub coingecko_id: Option<String>,
    pub image_url: Option<String>,
}

#[derive(Debug, Clone)]
pub struct PoolRow {
    /// Position in the response's `data` array: the evidence index.
    pub index: u32,
    pub address: String,
    pub name: Option<String>,
    pub dex: Option<String>,
    pub base_mint: String,
    pub quote_mint: String,
    pub created_at: Option<DateTime<Utc>>,
    pub stats: PoolStats,
    pub base: Option<TokenMeta>,
    pub quote: Option<TokenMeta>,
    /// Share of the pool's liquidity CoinGecko reports as locked or burned
    /// (percent). Only the single-pool and pools/multi endpoints report it.
    pub locked_liquidity_pct: Option<f64>,
}

fn window(tx: &Value, vol: &Value, key: &str) -> Window {
    let t = &tx[key];
    Window {
        buys: int(&t["buys"]),
        sells: int(&t["sells"]),
        buyers: int(&t["buyers"]),
        sellers: int(&t["sellers"]),
        volume_usd: num(&vol[key]).unwrap_or(0.0),
    }
}

pub fn pool_stats(a: &Value) -> PoolStats {
    let pc = &a["price_change_percentage"];
    PoolStats {
        price_usd: num(&a["base_token_price_usd"]),
        price_quote: num(&a["base_token_price_quote_token"]),
        quote_price_usd: num(&a["quote_token_price_usd"]),
        reserve_usd: num(&a["reserve_in_usd"]),
        fdv_usd: num(&a["fdv_usd"]),
        market_cap_usd: num(&a["market_cap_usd"]),
        change_m5: num(&pc["m5"]),
        change_h1: num(&pc["h1"]),
        change_h24: num(&pc["h24"]),
        m5: window(&a["transactions"], &a["volume_usd"], "m5"),
        h1: window(&a["transactions"], &a["volume_usd"], "h1"),
        h24: window(&a["transactions"], &a["volume_usd"], "h24"),
    }
}

fn token_meta(v: &Value) -> TokenMeta {
    let a = &v["attributes"];
    TokenMeta {
        address: a["address"]
            .as_str()
            .map(str::to_string)
            .unwrap_or_else(|| id_address(v["id"].as_str().unwrap_or("")).to_string()),
        symbol: a["symbol"].as_str().map(str::to_string),
        name: a["name"].as_str().map(str::to_string),
        decimals: a["decimals"].as_i64().map(|d| d as i16),
        coingecko_id: a["coingecko_coin_id"].as_str().map(str::to_string),
        image_url: a["image_url"].as_str().and_then(https_image),
    }
}

/// An image address the web app may show: https, no spaces or control
/// characters, at most 2 KB (anything else, "missing.png" included, is
/// dropped).
pub fn https_image(s: &str) -> Option<String> {
    let s = s.trim();
    let scheme = s.get(..8).filter(|p| p.eq_ignore_ascii_case("https://"))?;
    let ok = s.len() <= 2048
        && s.len() > scheme.len()
        && !s
            .chars()
            .any(|c| c.is_whitespace() || c.is_control() || c == '"' || c == '\\');
    ok.then(|| s.to_string())
}

/// Pools from megafilter, trending, top-pools, token pools, DEX pools or
/// pools/multi responses.
pub fn pools(doc: &Value) -> Vec<PoolRow> {
    pool_rows(doc["data"].as_array().into_iter().flatten(), doc)
}

/// Pool objects (JSON:API) to rows; tokens are looked up in `doc`'s
/// `included`. A row's index is its position among `items`.
fn pool_rows<'a>(items: impl Iterator<Item = &'a Value>, doc: &Value) -> Vec<PoolRow> {
    let included: Vec<&Value> = doc["included"]
        .as_array()
        .map(|v| v.iter().collect())
        .unwrap_or_default();
    let find = |id: &str| {
        included
            .iter()
            .find(|i| i["id"].as_str() == Some(id))
            .map(|v| token_meta(v))
    };
    let mut out = vec![];
    for (index, p) in items.enumerate() {
        let a = &p["attributes"];
        let rel = &p["relationships"];
        let base_id = rel["base_token"]["data"]["id"].as_str().unwrap_or("");
        let quote_id = rel["quote_token"]["data"]["id"].as_str().unwrap_or("");
        let Some(address) = a["address"].as_str() else {
            continue;
        };
        if base_id.is_empty() || quote_id.is_empty() {
            continue;
        }
        out.push(PoolRow {
            index: index as u32,
            address: address.to_string(),
            name: a["name"].as_str().map(str::to_string),
            dex: rel["dex"]["data"]["id"].as_str().map(str::to_string),
            base_mint: id_address(base_id).to_string(),
            quote_mint: id_address(quote_id).to_string(),
            created_at: time(&a["pool_created_at"]),
            stats: pool_stats(a),
            base: find(base_id),
            quote: find(quote_id),
            locked_liquidity_pct: num(&a["locked_liquidity_percentage"]),
        });
    }
    out
}

/// One DEX on the network, as CoinGecko names it.
#[derive(Debug, Clone, PartialEq)]
pub struct Dex {
    /// Position in the response's `data` array: the evidence index.
    pub index: u32,
    /// CoinGecko's DEX id, e.g. "pumpswap".
    pub id: String,
    pub name: String,
}

/// The DEX list (`/onchain/networks/{n}/dexes`).
pub fn dexes(doc: &Value) -> Vec<Dex> {
    doc["data"]
        .as_array()
        .into_iter()
        .flatten()
        .enumerate()
        .filter_map(|(i, d)| {
            let id = d["id"].as_str()?.to_string();
            let name = d["attributes"]["name"]
                .as_str()
                .map(str::to_string)
                .unwrap_or_else(|| id.clone());
            Some(Dex {
                index: i as u32,
                id,
                name,
            })
        })
        .collect()
}

/// One token from a tokens/multi response, with its top pools.
#[derive(Debug, Clone)]
pub struct TokenTop {
    /// Position in the response's `data` array.
    pub index: u32,
    pub meta: TokenMeta,
    /// Across all its pools, as CoinGecko sums them.
    pub total_reserve_usd: Option<f64>,
    pub volume_h24_usd: Option<f64>,
    /// Its top pools (CoinGecko's order). A pool row's index is its
    /// position in the response's `included` array.
    pub top_pools: Vec<PoolRow>,
}

/// Tokens and their top pools from `/tokens/multi/{a}?include=top_pools`.
pub fn tokens_top_pools(doc: &Value) -> Vec<TokenTop> {
    let included: Vec<&Value> = doc["included"].as_array().into_iter().flatten().collect();
    // Pool rows indexed by their position in `included`.
    let all: Vec<PoolRow> = {
        let mut rows = pool_rows(included.iter().copied(), doc);
        rows.retain(|r| {
            included
                .get(r.index as usize)
                .is_some_and(|v| v["type"].as_str() == Some("pool"))
        });
        rows
    };
    let mut out = vec![];
    for (i, t) in doc["data"].as_array().into_iter().flatten().enumerate() {
        let a = &t["attributes"];
        let ids: Vec<&str> = t["relationships"]["top_pools"]["data"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(|p| p["id"].as_str())
            .collect();
        let top_pools = ids
            .iter()
            .filter_map(|id| all.iter().find(|r| r.address == id_address(id)).cloned())
            .collect();
        out.push(TokenTop {
            index: i as u32,
            meta: token_meta(t),
            total_reserve_usd: num(&a["total_reserve_in_usd"]),
            volume_h24_usd: num(&a["volume_usd"]["h24"]),
            top_pools,
        });
    }
    out
}

/// Token info: security flags, GT score and holder summary.
pub fn token_info(doc: &Value) -> Option<(TokenInfo, TokenMeta)> {
    let d = &doc["data"];
    let a = &d["attributes"];
    let mint: Pubkey = a["address"].as_str()?.parse().ok()?;
    let info = TokenInfo {
        mint: Some(mint),
        gt_score: num(&a["gt_score"]),
        holders: a["holders"]["count"].as_u64(),
        top10_pct: num(&a["holders"]["distribution_percentage"]["top_10"]),
        mint_authority: yes_no(&a["mint_authority"]),
        freeze_authority: yes_no(&a["freeze_authority"]),
        honeypot: yes_no(&a["is_honeypot"]),
        verified: a["gt_verified"].as_bool(),
    };
    Some((info, token_meta(d)))
}

pub fn top_holders(doc: &Value, mint: Pubkey) -> Holders {
    let mut top = vec![];
    for h in doc["data"]["attributes"]["holders"]
        .as_array()
        .into_iter()
        .flatten()
    {
        let Some(addr) = h["address"].as_str().and_then(|s| s.parse::<Pubkey>().ok()) else {
            continue;
        };
        top.push(Holder {
            address: addr,
            pct: num(&h["percentage"]),
            amount: num(&h["amount"]),
            label: h["label"].as_str().map(str::to_string),
        });
    }
    Holders {
        mint: Some(mint),
        top,
        ..Default::default()
    }
}

/// Trades from a pool's trades endpoint, oldest first, from the base token's
/// perspective. Returns (position in the response, block time in µs, trade);
/// the position is the evidence index.
pub fn trades(doc: &Value, base_mint: &str) -> Vec<(u32, Ts, Trade)> {
    let mut out = vec![];
    for (index, t) in doc["data"].as_array().into_iter().flatten().enumerate() {
        let a = &t["attributes"];
        let Some(at) = time(&a["block_timestamp"]) else {
            continue;
        };
        let from = a["from_token_address"].as_str().unwrap_or("");
        let sell = from == base_mint;
        let (base_amount, quote_amount, price_usd) = if sell {
            (
                num(&a["from_token_amount"]),
                num(&a["to_token_amount"]),
                num(&a["price_from_in_usd"]),
            )
        } else {
            (
                num(&a["to_token_amount"]),
                num(&a["from_token_amount"]),
                num(&a["price_to_in_usd"]),
            )
        };
        let (Some(base_amount), Some(quote_amount)) = (base_amount, quote_amount) else {
            continue;
        };
        let side = match a["kind"].as_str() {
            Some("buy") => Side::Buy,
            Some("sell") => Side::Sell,
            _ if sell => Side::Sell,
            _ => Side::Buy,
        };
        let Some(tx) = a["tx_hash"].as_str() else {
            continue;
        };
        out.push((
            index as u32,
            at.timestamp_micros(),
            Trade {
                id: trade_id(tx, base_amount),
                side,
                base_amount,
                quote_amount,
                price_usd,
                volume_usd: num(&a["volume_in_usd"]),
                trader: a["tx_from_address"].as_str().and_then(|s| s.parse().ok()),
                block: a["block_number"].as_u64(),
            },
        ));
    }
    out.sort_by_key(|(i, t, _)| (*t, std::cmp::Reverse(*i)));
    out
}

/// Canonical trade id shared by the REST and stream paths, so the same swap
/// seen twice is stored once: transaction signature plus base amount.
pub fn trade_id(tx: &str, base_amount: f64) -> String {
    format!("{tx}:{base_amount:.6}")
}

/// One OHLCV row: its position in the response (the evidence index), open
/// time in seconds, open, high, low, close, volume in USD.
pub type OhlcvRow = (u32, i64, f64, f64, f64, f64, f64);

/// OHLCV rows, oldest first.
pub fn ohlcv(doc: &Value) -> Vec<OhlcvRow> {
    let mut out: Vec<_> = doc["data"]["attributes"]["ohlcv_list"]
        .as_array()
        .into_iter()
        .flatten()
        .enumerate()
        .filter_map(|(i, r)| {
            let r = r.as_array()?;
            Some((
                i as u32,
                r.first()?.as_i64()?,
                num(r.get(1)?)?,
                num(r.get(2)?)?,
                num(r.get(3)?)?,
                num(r.get(4)?)?,
                num(r.get(5)?)?,
            ))
        })
        .collect();
    out.sort_by_key(|r| r.1);
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fx(name: &str) -> Value {
        let p = format!("{}/tests/fixtures/{name}", env!("CARGO_MANIFEST_DIR"));
        serde_json::from_str(&std::fs::read_to_string(p).unwrap()).unwrap()
    }

    #[test]
    fn parses_megafilter_pools_with_included_tokens() {
        let ps = pools(&fx("megafilter.json"));
        assert_eq!(ps.len(), 3);
        let p = &ps[0];
        assert_eq!(p.address, "uGJxymSRLaYrFMk2PKM4x9Q2oCFmYt3cKaQDvtcjwBU");
        assert_eq!(p.dex.as_deref(), Some("pumpswap"));
        assert_eq!(p.quote_mint, "So11111111111111111111111111111111111111112");
        assert_eq!(p.base.as_ref().unwrap().decimals, Some(6));
        assert!(p.stats.reserve_usd.unwrap() > 1000.0);
        assert_eq!(p.stats.h1.buys, 997);
    }

    #[test]
    fn only_https_images_are_kept() {
        let meta = |url: &str| {
            token_meta(&serde_json::json!({"id": "solana_X", "attributes": {"image_url": url}}))
                .image_url
        };
        let ok = "https://coin-images.coingecko.com/coins/images/1/small/x.png";
        assert_eq!(meta(ok).as_deref(), Some(ok));
        for bad in [
            "missing.png",
            "",
            "http://example.com/x.png",
            "javascript:alert(1)",
            "data:image/svg+xml;base64,PHN2Zz4=",
            "//evil.example/x.png",
            "https://",
            "https://x.example/a b.png",
            "https://x.example/\"onerror=\"x",
        ] {
            assert_eq!(meta(bad), None, "{bad}");
        }
        assert_eq!(
            meta(&format!("https://x.example/{}", "a".repeat(3000))),
            None
        );
    }

    #[test]
    fn parses_pools_multi() {
        let ps = pools(&fx("pools_multi.json"));
        assert_eq!(ps.len(), 1);
        assert!(ps[0].stats.quote_price_usd.unwrap() > 1.0);
    }

    #[test]
    fn parses_locked_liquidity_where_reported() {
        let ps = pools(&fx("pools_multi_locked.json"));
        assert_eq!(ps.len(), 2);
        assert_eq!(ps[0].locked_liquidity_pct, Some(100.0));
        assert!((ps[1].locked_liquidity_pct.unwrap() - 99.73).abs() < 1e-6);
        // List endpoints leave it out: unknown, not zero.
        assert!(
            pools(&fx("megafilter.json"))
                .iter()
                .all(|p| p.locked_liquidity_pct.is_none())
        );
    }

    #[test]
    fn parses_the_dex_list() {
        let d = dexes(&fx("dexes.json"));
        assert_eq!(d.len(), 5);
        let ps = d.iter().find(|d| d.id == "pumpswap").unwrap();
        assert_eq!(ps.name, "PumpSwap");
        let doc = fx("dexes.json");
        assert_eq!(doc["data"][ps.index as usize]["id"], "pumpswap");
    }

    #[test]
    fn parses_a_tokens_pools_with_their_dex() {
        let ps = pools(&fx("token_pools.json"));
        assert_eq!(ps.len(), 2);
        let mint = "ATSgEAfycVBsUFTZ4ncryqnpphh6WckJnywc8fEKpump";
        assert!(ps.iter().all(|p| p.base_mint == mint));
        assert_eq!(ps[0].dex.as_deref(), Some("pumpswap"));
        assert_eq!(ps[1].dex.as_deref(), Some("pump-fun"));
        assert!(ps[0].stats.reserve_usd.unwrap() > 50_000.0);
        assert!(ps[0].stats.h24.buyers > 0 && ps[0].stats.h24.sellers > 0);
        assert!(ps[0].created_at.is_some());
        assert_eq!(ps[0].base.as_ref().unwrap().address, mint);
    }

    #[test]
    fn parses_pools_by_dex() {
        let ps = pools(&fx("dex_pools.json"));
        assert_eq!(ps.len(), 3);
        assert!(ps.iter().all(|p| p.dex.as_deref() == Some("pumpswap")));
    }

    #[test]
    fn parses_tokens_multi_with_top_pools() {
        let ts = tokens_top_pools(&fx("tokens_multi_top_pools.json"));
        assert_eq!(ts.len(), 3);
        let bonk = ts
            .iter()
            .find(|t| t.meta.address == "DezXAZ8z7PnrnRJjz3wXBoRgixCa6xjnB7YaB1pPB263")
            .unwrap();
        assert_eq!(bonk.top_pools.len(), 1);
        let p = &bonk.top_pools[0];
        assert_eq!(p.address, "5zpyutJu9ee6jFymDGoK7F6S5Kczqtc9FomP3ueKuyA9");
        assert_eq!(p.dex.as_deref(), Some("orca"));
        assert_eq!(p.base_mint, bonk.meta.address);
        assert!(bonk.total_reserve_usd.unwrap() > p.stats.reserve_usd.unwrap());
        // The pool's index points into `included`.
        let doc = fx("tokens_multi_top_pools.json");
        assert_eq!(
            doc["included"][p.index as usize]["attributes"]["address"],
            p.address.as_str()
        );
    }

    #[test]
    fn parses_token_info_flags() {
        let (info, meta) = token_info(&fx("token_info.json")).unwrap();
        assert_eq!(info.mint_authority, Some(false));
        assert_eq!(info.freeze_authority, Some(false));
        assert_eq!(info.honeypot, None, "'unknown' must not become a verdict");
        assert_eq!(info.holders, Some(5247));
        assert!((info.top10_pct.unwrap() - 18.8484).abs() < 1e-9);
        assert_eq!(meta.decimals, Some(6));
    }

    #[test]
    fn parses_holders() {
        let mint: Pubkey = "As3rxG4S3zAfWiKfxdJmZNP2YERkif94yio9MZ7Jpump"
            .parse()
            .unwrap();
        let h = top_holders(&fx("top_holders.json"), mint);
        assert!(h.top.len() >= 5);
        assert_eq!(h.top[0].label.as_deref(), Some("LP"));
    }

    #[test]
    fn trades_are_base_perspective_and_sorted() {
        let ts = trades(
            &fx("trades.json"),
            "As3rxG4S3zAfWiKfxdJmZNP2YERkif94yio9MZ7Jpump",
        );
        assert_eq!(ts.len(), 4);
        assert!(ts.windows(2).all(|w| w[0].1 <= w[1].1));
        // Each trade keeps its position in the response: the evidence index.
        let doc = fx("trades.json");
        for (i, _, t) in &ts {
            let src = &doc["data"][*i as usize]["attributes"]["tx_hash"];
            assert!(t.id.starts_with(src.as_str().unwrap()));
        }
        let (_, _, sell) = ts
            .iter()
            .find(|(_, _, t)| t.id.starts_with("57Du1jp6"))
            .unwrap();
        let sell = ((), sell);
        assert_eq!(
            sell.1.id,
            "57Du1jp6MKgsMiPhzaRCVJz35cq5b2D9XnpL95KHS4wU77sVMJ2rKXjoWoV8kr7ewUzzsPt4hJa3YtgoA7HdX7FE:6189.600448"
        );
        assert_eq!(sell.1.side, Side::Sell);
        assert!((sell.1.base_amount - 6189.600448).abs() < 1e-6);
        assert!((sell.1.quote_amount - 0.054018653).abs() < 1e-12);
    }

    #[test]
    fn ohlcv_sorted_oldest_first() {
        let rows = ohlcv(&fx("ohlcv.json"));
        assert_eq!(rows.len(), 5);
        assert!(rows.windows(2).all(|w| w[0].1 < w[1].1));
        // Sorting must not lose each bar's position in the response.
        let doc = fx("ohlcv.json");
        for r in &rows {
            let src = &doc["data"]["attributes"]["ohlcv_list"][r.0 as usize];
            assert_eq!(src[0].as_i64(), Some(r.1));
        }
    }
}

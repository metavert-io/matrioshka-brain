//! One coin's whole-life report by hand, straight from Helius (no database):
//! `secret exec matrioshka/HELIUS_API_KEY -- cargo run -p mb-service --example life_once -- <mint> [project wallet=label…]`.
//! Prints the report's JSON, and the calls made on stderr. About 1,300 credits.

use std::collections::BTreeMap;

use mb_service::community::forensics::life::read::{Ask, Coin, build};
use serde_json::{Value, json};

struct Direct {
    url: String,
    http: reqwest::Client,
    credits: u64,
}

impl Ask for Direct {
    async fn ask(&mut self, method: &'static str, params: Value) -> Option<Value> {
        self.credits += mb_perceive::solana::meter::rpc_credits(method);
        for wait in [0, 1, 3] {
            tokio::time::sleep(std::time::Duration::from_secs(wait)).await;
            let body = json!({"jsonrpc": "2.0", "id": 1, "method": method, "params": params});
            let Ok(r) = self.http.post(&self.url).json(&body).send().await else {
                continue;
            };
            let Ok(v) = r.json::<Value>().await else {
                continue;
            };
            if v["error"].is_null() {
                return Some(v["result"].clone());
            }
            eprintln!("{method}: {}", v["error"]["code"]);
        }
        None
    }
    fn stopped(&self) -> bool {
        false
    }
}

#[tokio::main]
async fn main() {
    let key = std::env::var("HELIUS_API_KEY").expect("HELIUS_API_KEY");
    let args: Vec<String> = std::env::args().skip(1).collect();
    let mint = args.first().expect("a mint").clone();
    let project: BTreeMap<String, String> = args[1..]
        .iter()
        .filter_map(|a| a.split_once('='))
        .map(|(a, b)| (a.to_string(), b.to_string()))
        .collect();
    let pool = mb_service::community::check::canonical_pool(&mint).expect("its pool");
    let mut d = Direct {
        url: format!("https://mainnet.helius-rpc.com/?api-key={}", key.trim()),
        http: reqwest::Client::new(),
        credits: 0,
    };
    let c = Coin {
        mint,
        symbol: None,
        pool,
        project,
        before: None,
    };
    match build(&mut d, &c).await {
        Ok(l) => println!("{}", serde_json::to_string_pretty(&l.doc).unwrap()),
        Err(e) => eprintln!("no report: {e}"),
    }
    eprintln!("credits: {}", d.credits);
}

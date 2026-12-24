//! Configuration from the environment. Secrets arrive as environment variables.

use std::net::SocketAddr;
use std::path::PathBuf;

use anyhow::Context;
use chrono::NaiveDate;

#[derive(Clone, Debug)]
pub struct Config {
    pub database_url: String,
    /// Empty: no key, so the brain starts and asks CoinGecko nothing.
    pub coingecko_key: String,
    pub helius_key: Option<String>,
    pub owner_token: String,
    pub data_dir: PathBuf,
    pub api_addr: SocketAddr,
    pub engine_socket: PathBuf,
    /// The engine's trading journal, tailed into the database.
    pub journal_dir: PathBuf,
    pub web_dir: Option<PathBuf>,
    pub cg_rpm: u32,
    /// Daily CoinGecko credits, and the date after which `cg_daily_later` applies.
    pub cg_daily: f64,
    pub cg_daily_later: Option<(NaiveDate, f64)>,
    pub cg_monthly_floor: f64,
    pub tracked: usize,
    pub hot: usize,
    pub ws_pools: usize,
    pub ws_daily_credits: f64,
    /// Backfill calls a minute (0 turns backfill off).
    pub backfill_rpm: u32,
    /// Most pools the trade stream follows for watching clients.
    pub ws_watched_max: usize,
    /// Daily credits for keeping the whole universe fresh for client apps.
    pub tracked_daily_credits: f64,
    pub hot_min_reserve_usd: f64,
    /// Helius plan, for the usage panel.
    pub helius_plan: String,
    pub helius_monthly_credits: f64,
    /// Other addresses for Solana and CoinGecko (tests and the smoke run
    /// point these at fakes). Unset in production.
    pub solana_rpc_url: Option<String>,
    pub solana_ws_url: Option<String>,
    pub coingecko_url: Option<String>,
    pub coingecko_ws_url: Option<String>,
    /// Every pool of each tracked token (5.5): daily credit cap, and how
    /// often hot and warm tokens' pool lists are refreshed (stretched to
    /// fit the cap).
    pub pools_daily_credits: f64,
    /// ...and at most this share of the day's CoinGecko budget.
    pub pools_budget_share: f64,
    pub pools_hot_every_s: u64,
    pub pools_warm_every_s: u64,
    /// The engine's chain feed (C7): PumpSwap pools per hot token, the
    /// feed's daily Helius budget (the engine's MB_HELIUS_DAILY_CREDITS)
    /// and what one watched account costs a day.
    pub feed_pools_per_token: usize,
    pub feed_helius_daily_credits: f64,
    pub feed_credits_per_account_day: f64,
    /// Jupiter quotes for the SOL/USDC hop (5.4): every `quote_every_s`
    /// (0: off), at these sizes (SOL), with this slippage.
    pub jupiter_url: Option<String>,
    pub jupiter_key: Option<String>,
    pub quote_every_s: u64,
    pub quote_sizes_sol: Vec<f64>,
    pub quote_slippage_bps: u16,
    /// CoinGecko DEX ids discovery also looks at on purpose (a megafilter
    /// page each per refresh), e.g. a venue the report says to try next.
    pub discovery_dexes: Vec<String>,
    /// Shadow mode's simulation payer (a funded public address; no key).
    pub shadow_payer: Option<String>,
    pub shadow_per_hour: u32,
    pub shadow_max_age_s: u64,
    /// Senders to measure round trips to (Helius's sender URLs).
    pub sender_urls: Vec<String>,
    /// Minutes between measurements; 0 = only on request.
    pub measure_every_min: u64,
    pub measure_samples: u32,
    /// The mandate panel (6.3, 6.11): the cluster the owner's Swig wallet
    /// is on (`devnet` until the owner moves to `mainnet`), its RPC if not
    /// Helius's for that cluster (tests, the twin), and where `mb-signer`
    /// listens and reads its mandate (the same settings the signer uses).
    pub mandate_network: mb_service::mandate::Network,
    pub mandate_rpc_url: Option<String>,
    pub signer_socket: PathBuf,
    pub signer_mandate: PathBuf,
    /// Proof of foresight (8.3): on with `MB_ANCHOR=1` (and an anchor key
    /// in the signer); the cluster anchors go to (`MB_ANCHOR_NETWORK`,
    /// default mainnet), its RPC if not Helius's for that cluster
    /// (`MB_ANCHOR_RPC_URL`: tests, the twin), the compute-unit price
    /// (`MB_ANCHOR_CU_PRICE`, micro-lamports).
    pub anchor: bool,
    pub anchor_network: mb_service::mandate::Network,
    pub anchor_rpc_url: Option<String>,
    pub anchor_cu_price: u64,
    /// The only anchor key anchoring may use (`MB_ANCHOR_PUBKEY_PINNED`,
    /// base58), published outside the brain; unset: any.
    pub anchor_pin: Option<String>,
    /// No batch is written or sent while the anchor wallet holds less
    /// (`MB_ANCHOR_MIN_LAMPORTS`, default 0.01 SOL; 0 turns it off).
    pub anchor_min_lamports: u64,
}

/// Where settings are read from: the environment, or a map in tests.
struct Lookup<'a>(&'a dyn Fn(&str) -> Option<String>);

impl Lookup<'_> {
    fn var(&self, k: &str) -> Option<String> {
        (self.0)(k).filter(|v| !v.trim().is_empty())
    }

    fn num<T: std::str::FromStr>(&self, k: &str, default: T) -> anyhow::Result<T> {
        match self.var(k) {
            None => Ok(default),
            Some(v) => v
                .parse()
                .map_err(|_| anyhow::anyhow!("{k}: not a valid number")),
        }
    }
}

impl Config {
    pub fn from_env() -> anyhow::Result<Self> {
        Self::from_lookup(&|k| std::env::var(k).ok())
    }

    /// The configuration from `get` (a setting's name → its value).
    pub fn from_lookup(get: &dyn Fn(&str) -> Option<String>) -> anyhow::Result<Self> {
        let l = Lookup(get);
        let var = |k: &str| l.var(k);
        let data_dir = PathBuf::from(var("MB_DATA_DIR").unwrap_or_else(|| "data".into()));
        let later = match var("MB_CG_DAILY_LATER") {
            // "2026-12-22:1500" → from that date on, 1500 credits/day.
            Some(v) => {
                let (d, n) = v
                    .split_once(':')
                    .context("MB_CG_DAILY_LATER: expected DATE:CREDITS")?;
                Some((
                    d.parse().context("MB_CG_DAILY_LATER date")?,
                    n.parse().context("MB_CG_DAILY_LATER credits")?,
                ))
            }
            None => Some((NaiveDate::from_ymd_opt(2026, 12, 23).unwrap(), 1500.0)),
        };
        Ok(Config {
            database_url: var("DATABASE_URL").context("DATABASE_URL is required")?,
            coingecko_key: var("COINGECKO_API_KEY").unwrap_or_default(),
            helius_key: var("HELIUS_API_KEY"),
            owner_token: {
                let t = var("MB_OWNER_TOKEN").unwrap_or_default();
                mb_service::owner_token_ok(&t).map_err(|e| anyhow::anyhow!(e))?;
                t
            },
            engine_socket: var("MB_ENGINE_SOCKET")
                .map(PathBuf::from)
                .unwrap_or_else(|| data_dir.join("engine.sock")),
            journal_dir: var("MB_JOURNAL_DIR")
                .map(PathBuf::from)
                .unwrap_or_else(|| data_dir.join("journal")),
            web_dir: var("MB_WEB_DIR").map(PathBuf::from),
            api_addr: var("MB_API_ADDR")
                .unwrap_or_else(|| "127.0.0.1:4361".into())
                .parse()
                .context("MB_API_ADDR")?,
            cg_rpm: l.num("MB_CG_RPM", 300)?,
            cg_daily: l.num("MB_CG_DAILY_CREDITS", 8000.0)?,
            cg_daily_later: later,
            cg_monthly_floor: l.num("MB_CG_MONTHLY_FLOOR", 15_000.0)?,
            tracked: l.num("MB_TRACKED", 200)?,
            hot: l.num("MB_HOT", 20)?,
            ws_pools: l.num("MB_WS_POOLS", 1)?,
            // Streams cost 0.1 credit per message; a busy pool sends several a
            // second, so the default share is small (REST is far cheaper per trade).
            ws_daily_credits: l.num("MB_WS_DAILY_CREDITS", 300.0)?,
            backfill_rpm: l.num("MB_BACKFILL_RPM", 30.0)? as u32,
            ws_watched_max: l.num("MB_WS_WATCHED_MAX", 40)?,
            tracked_daily_credits: l.num("MB_TRACKED_DAILY_CREDITS", 1500.0)?,
            hot_min_reserve_usd: l.num("MB_HOT_MIN_RESERVE_USD", 20_000.0)?,
            helius_plan: var("MB_HELIUS_PLAN").unwrap_or_else(|| "Helius Developer".into()),
            helius_monthly_credits: l.num("MB_HELIUS_MONTHLY_CREDITS", 10_000_000.0)?,
            solana_rpc_url: var("MB_SOLANA_RPC_URL"),
            solana_ws_url: var("MB_SOLANA_WS_URL"),
            coingecko_url: var("MB_COINGECKO_URL"),
            coingecko_ws_url: var("MB_COINGECKO_WS_URL"),
            pools_daily_credits: l.num("MB_POOLS_DAILY_CREDITS", 1200.0)?,
            pools_budget_share: l.num("MB_POOLS_BUDGET_SHARE", 0.15)?,
            pools_hot_every_s: l.num("MB_POOLS_HOT_EVERY_S", 3600)?,
            pools_warm_every_s: l.num("MB_POOLS_WARM_EVERY_S", 4 * 3600)?,
            feed_pools_per_token: l.num("MB_FEED_POOLS_PER_TOKEN", 2)?,
            feed_helius_daily_credits: l.num("MB_HELIUS_DAILY_CREDITS", 80_000.0)?,
            feed_credits_per_account_day: l.num("MB_FEED_CREDITS_PER_ACCOUNT_DAY", 2000.0)?,
            jupiter_url: var("MB_JUPITER_URL"),
            jupiter_key: var("JUPITER_API_KEY"),
            quote_every_s: l.num("MB_QUOTE_EVERY_S", 30)?,
            quote_sizes_sol: match var("MB_QUOTE_SIZES_SOL") {
                None => vec![0.1, 0.5, 1.0, 5.0],
                Some(v) => v
                    .split(',')
                    .map(|x| x.trim().parse::<f64>())
                    .collect::<Result<Vec<_>, _>>()
                    .ok()
                    .filter(|v| v.iter().all(|x| x.is_finite() && *x > 0.0))
                    .context("MB_QUOTE_SIZES_SOL: comma-separated positive SOL amounts")?,
            },
            quote_slippage_bps: l.num("MB_QUOTE_SLIPPAGE_BPS", 50)?,
            discovery_dexes: var("MB_DISCOVERY_DEXES")
                .map(|v| {
                    v.split(',')
                        .map(|d| d.trim().to_string())
                        .filter(|d| !d.is_empty())
                        .collect()
                })
                .unwrap_or_default(),
            shadow_payer: var("MB_SHADOW_PAYER"),
            shadow_per_hour: l.num("MB_SHADOW_PER_HOUR", 20)?,
            shadow_max_age_s: l.num("MB_SHADOW_MAX_AGE_S", 120)?,
            sender_urls: var("MB_SENDER_URLS")
                .map(|v| {
                    v.split(',')
                        .map(|d| d.trim().to_string())
                        .filter(|d| !d.is_empty())
                        .collect()
                })
                .unwrap_or_default(),
            measure_every_min: l.num("MB_MEASURE_EVERY_MIN", 360)?,
            measure_samples: l.num::<u32>("MB_MEASURE_SAMPLES", 5)?.clamp(1, 50),
            mandate_network: match var("MB_MANDATE_NETWORK") {
                None => mb_service::mandate::Network::Devnet,
                Some(v) => mb_service::mandate::Network::parse(&v)
                    .context("MB_MANDATE_NETWORK: devnet, mainnet or localnet")?,
            },
            mandate_rpc_url: var("MB_MANDATE_RPC_URL"),
            signer_socket: PathBuf::from(
                var("MB_SIGNER_SOCKET").unwrap_or_else(|| "data/signer.sock".into()),
            ),
            signer_mandate: PathBuf::from(
                var("MB_SIGNER_MANDATE").unwrap_or_else(|| "data/mandate.json".into()),
            ),
            anchor: var("MB_ANCHOR").as_deref() == Some("1"),
            anchor_network: match var("MB_ANCHOR_NETWORK") {
                None => mb_service::mandate::Network::Mainnet,
                Some(v) => mb_service::mandate::Network::parse(&v)
                    .context("MB_ANCHOR_NETWORK: mainnet, devnet or localnet")?,
            },
            anchor_rpc_url: var("MB_ANCHOR_RPC_URL"),
            anchor_cu_price: l.num("MB_ANCHOR_CU_PRICE", 1_000)?,
            anchor_pin: var("MB_ANCHOR_PUBKEY_PINNED")
                .map(|s| s.trim().to_string())
                .filter(|s| !s.is_empty()),
            anchor_min_lamports: l.num(
                "MB_ANCHOR_MIN_LAMPORTS",
                crate::anchor::DEFAULT_MIN_LAMPORTS,
            )?,
            data_dir,
        })
    }

    pub fn daily_for(&self, d: NaiveDate) -> f64 {
        match self.cg_daily_later {
            Some((from, n)) if d >= from => n,
            _ => self.cg_daily,
        }
    }

    /// The pool refresh's credit cap for day `d`: its own cap, and no more
    /// than its share of the day's budget.
    pub fn pools_cap(&self, d: NaiveDate) -> f64 {
        self.pools_daily_credits
            .min(self.pools_budget_share.clamp(0.0, 1.0) * self.daily_for(d))
    }

    pub fn helius_http(&self) -> Option<String> {
        self.solana_rpc_url.clone().or_else(|| {
            self.helius_key
                .as_ref()
                .map(|k| format!("https://mainnet.helius-rpc.com/?api-key={k}"))
        })
    }

    /// The mandate's RPC: `MB_MANDATE_RPC_URL`, else Helius for its
    /// cluster (mainnet: the brain's own RPC). Never logged.
    pub fn mandate_rpc(&self) -> Option<String> {
        use mb_service::mandate::Network;
        if let Some(u) = &self.mandate_rpc_url {
            return Some(u.clone());
        }
        match self.mandate_network {
            Network::Mainnet => self.helius_http(),
            Network::Devnet => self
                .helius_key
                .as_ref()
                .map(|k| format!("https://devnet.helius-rpc.com/?api-key={k}")),
            Network::Localnet => None,
        }
    }

    /// The anchors' RPC: `MB_ANCHOR_RPC_URL`, else Helius for the anchor
    /// network. Never logged.
    pub fn anchor_rpc(&self) -> Option<String> {
        use mb_service::mandate::Network;
        if let Some(u) = &self.anchor_rpc_url {
            return Some(u.clone());
        }
        match self.anchor_network {
            Network::Mainnet => self.helius_http(),
            Network::Devnet => self
                .helius_key
                .as_ref()
                .map(|k| format!("https://devnet.helius-rpc.com/?api-key={k}")),
            Network::Localnet => None,
        }
    }

    /// Status when anchoring is on but [`Config::anchor_rpc`] has no RPC:
    /// what the owner sets for this network.
    pub fn anchor_rpc_missing(&self) -> &'static str {
        match self.anchor_network {
            mb_service::mandate::Network::Localnet => {
                "off: needs the local validator's RPC for localnet (set MB_ANCHOR_RPC_URL, e.g. http://127.0.0.1:8899)"
            }
            _ => "off: needs a Solana RPC for the anchor network (set HELIUS_API_KEY)",
        }
    }

    pub fn helius_ws(&self) -> Option<String> {
        self.solana_ws_url.clone().or_else(|| {
            self.helius_key
                .as_ref()
                .map(|k| format!("wss://mainnet.helius-rpc.com/?api-key={k}"))
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn cfg(extra: &[(&str, &str)]) -> anyhow::Result<Config> {
        let extra: Vec<(String, String)> = extra
            .iter()
            .map(|(k, v)| (k.to_string(), v.to_string()))
            .collect();
        Config::from_lookup(&|k| match k {
            "DATABASE_URL" => Some("postgres://x".into()),
            "COINGECKO_API_KEY" => Some("k".into()),
            _ => extra.iter().find(|e| e.0 == k).map(|e| e.1.clone()),
        })
    }

    /// A short owner token is refused at start (threat model TM-3); none
    /// leaves owner actions off.
    #[test]
    fn a_short_owner_token_is_refused() {
        assert!(cfg(&[("MB_OWNER_TOKEN", "hunter2")]).is_err());
        assert!(cfg(&[("MB_OWNER_TOKEN", &"a".repeat(40))]).is_err());
        let long = "4f2a9c0e7b1d3856a2c4e6f8091b3d5f7a9c1e3b5d7f9a2c4e6b8d0f1a3c5e7";
        assert_eq!(cfg(&[("MB_OWNER_TOKEN", long)]).unwrap().owner_token, long);
        assert_eq!(cfg(&[]).unwrap().owner_token, "");
    }

    #[test]
    fn phase_5_settings_have_defaults_and_parse() {
        let c = cfg(&[]).unwrap();
        assert_eq!(c.quote_sizes_sol, vec![0.1, 0.5, 1.0, 5.0]);
        assert_eq!(c.quote_every_s, 30);
        assert_eq!(c.feed_pools_per_token, 2);
        assert!(c.discovery_dexes.is_empty());
        // 15% of the day's budget, at most 1200 credits.
        let d = NaiveDate::from_ymd_opt(2026, 12, 7).unwrap();
        assert_eq!(c.pools_cap(d), 1200.0);
        let later = NaiveDate::from_ymd_opt(2026, 12, 24).unwrap();
        assert_eq!(c.pools_cap(later), 225.0);
        assert!(c.jupiter_url.is_none() && c.jupiter_key.is_none());
        let c = cfg(&[
            ("MB_QUOTE_SIZES_SOL", "0.25, 2"),
            ("MB_DISCOVERY_DEXES", "meteora-damm-v2, raydium,"),
            ("MB_QUOTE_EVERY_S", "0"),
        ])
        .unwrap();
        assert_eq!(c.quote_sizes_sol, vec![0.25, 2.0]);
        assert_eq!(c.discovery_dexes, vec!["meteora-damm-v2", "raydium"]);
        assert_eq!(c.quote_every_s, 0);
        assert!(cfg(&[("MB_QUOTE_SIZES_SOL", "1,-2")]).is_err());
        assert!(cfg(&[("MB_QUOTE_SIZES_SOL", "x")]).is_err());
    }

    #[test]
    fn mandate_settings() {
        use mb_service::mandate::Network;
        let c = cfg(&[]).unwrap();
        assert_eq!(c.mandate_network, Network::Devnet);
        assert_eq!(c.mandate_rpc(), None, "no Helius key, no RPC");
        assert_eq!(c.signer_socket, PathBuf::from("data/signer.sock"));
        assert_eq!(c.signer_mandate, PathBuf::from("data/mandate.json"));
        let c = cfg(&[("HELIUS_API_KEY", "k")]).unwrap();
        assert!(
            c.mandate_rpc()
                .unwrap()
                .starts_with("https://devnet.helius-rpc.com/")
        );
        let c = cfg(&[("HELIUS_API_KEY", "k"), ("MB_MANDATE_NETWORK", "mainnet")]).unwrap();
        assert!(
            c.mandate_rpc()
                .unwrap()
                .starts_with("https://mainnet.helius-rpc.com/")
        );
        let c = cfg(&[
            ("MB_MANDATE_NETWORK", "localnet"),
            ("MB_MANDATE_RPC_URL", "http://127.0.0.1:8899"),
        ])
        .unwrap();
        assert_eq!(c.mandate_rpc().as_deref(), Some("http://127.0.0.1:8899"));
        assert!(cfg(&[("MB_MANDATE_NETWORK", "testnet")]).is_err());
    }

    #[test]
    fn anchor_settings() {
        use mb_service::mandate::Network;
        let c = cfg(&[]).unwrap();
        assert!(!c.anchor, "off unless MB_ANCHOR=1");
        assert_eq!(c.anchor_network, Network::Mainnet);
        assert_eq!(c.anchor_rpc(), None, "no Helius key, no RPC");
        assert_eq!(c.anchor_cu_price, 1_000);
        assert_eq!(c.anchor_pin, None, "no pin unless set");
        assert_eq!(c.anchor_min_lamports, 10_000_000, "a floor of 0.01 SOL");
        let c = cfg(&[
            ("MB_ANCHOR_PUBKEY_PINNED", " Pin111 "),
            ("MB_ANCHOR_MIN_LAMPORTS", "0"),
        ])
        .unwrap();
        assert_eq!(c.anchor_pin.as_deref(), Some("Pin111"));
        assert_eq!(c.anchor_min_lamports, 0);
        assert!(cfg(&[("MB_ANCHOR_MIN_LAMPORTS", "lots")]).is_err());
        let c = cfg(&[("MB_ANCHOR", "1"), ("HELIUS_API_KEY", "k")]).unwrap();
        assert!(c.anchor);
        assert!(
            c.anchor_rpc()
                .unwrap()
                .starts_with("https://mainnet.helius-rpc.com/")
        );
        let c = cfg(&[("MB_ANCHOR_NETWORK", "devnet"), ("HELIUS_API_KEY", "k")]).unwrap();
        assert!(
            c.anchor_rpc()
                .unwrap()
                .starts_with("https://devnet.helius-rpc.com/")
        );
        assert!(c.anchor_rpc_missing().contains("HELIUS_API_KEY"));
        let c = cfg(&[("MB_ANCHOR_NETWORK", "localnet"), ("HELIUS_API_KEY", "k")]).unwrap();
        assert_eq!(c.anchor_rpc(), None, "Helius has no localnet");
        assert!(c.anchor_rpc_missing().contains("MB_ANCHOR_RPC_URL"));
        assert!(!c.anchor_rpc_missing().contains("HELIUS"));
        let c = cfg(&[
            ("MB_ANCHOR_NETWORK", "localnet"),
            ("MB_ANCHOR_RPC_URL", "http://127.0.0.1:8899"),
        ])
        .unwrap();
        assert_eq!(c.anchor_rpc().as_deref(), Some("http://127.0.0.1:8899"));
        assert!(cfg(&[("MB_ANCHOR_NETWORK", "moon")]).is_err());
    }

    #[test]
    fn shadow_and_measurement_settings() {
        let c = cfg(&[]).unwrap();
        assert!(c.shadow_payer.is_none());
        assert_eq!((c.shadow_per_hour, c.shadow_max_age_s), (20, 120));
        assert!(c.sender_urls.is_empty());
        assert_eq!((c.measure_every_min, c.measure_samples), (360, 5));
        let c = cfg(&[
            ("MB_SHADOW_PAYER", "11111111111111111111111111111111"),
            ("MB_SHADOW_PER_HOUR", "6"),
            (
                "MB_SENDER_URLS",
                "http://ewr-sender.helius-rpc.com/fast, http://fra-sender.helius-rpc.com/fast",
            ),
            ("MB_MEASURE_EVERY_MIN", "0"),
            ("MB_MEASURE_SAMPLES", "500"),
        ])
        .unwrap();
        assert_eq!(c.shadow_per_hour, 6);
        assert_eq!(c.sender_urls.len(), 2);
        assert_eq!((c.measure_every_min, c.measure_samples), (0, 50));
        assert!(cfg(&[("MB_SHADOW_PER_HOUR", "-1")]).is_err());
    }
}

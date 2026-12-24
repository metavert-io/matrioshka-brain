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

fn bool_value(v: &Value) -> Result<(), String> {
    if v.is_boolean() {
        Ok(())
    } else {
        Err("expected true or false".into())
    }
}

fn num_in(v: &Value, lo: f64, hi: f64) -> Result<(), String> {
    match v.as_f64() {
        Some(n) if n.is_finite() && n >= lo && n <= hi => Ok(()),
        _ => Err(format!("expected a number from {lo} to {hi}")),
    }
}

/// Settings whose values only the owner sees: lists of wallets.
pub const PRIVATE: &[&str] = &["community.ask.testers"];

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
        key: "community.round_hours",
        about: "Community voting: hours per round (rounds open at UTC multiples of it: 1, 2, 3, 4, 6, 8, 12 or 24). From the next round.",
        default: || json!(6),
        check: |v| match v.as_i64() {
            Some(1 | 2 | 3 | 4 | 6 | 8 | 12 | 24) => Ok(()),
            _ => Err("expected 1, 2, 3, 4, 6, 8, 12 or 24".into()),
        },
    },
    Key {
        key: "community.min_stake",
        about: "Community voting: the weight (staked tokens × tier weight, whole tokens) a wallet needs in the round's snapshot to vote or ask a question. From the next round.",
        default: || json!(100_000),
        check: |v| num_in(v, 0.0, 1e12),
    },
    Key {
        key: "community.tier_weights",
        about: "Community voting: the weight of each stake pool by its unstake period in days, e.g. {\"7\": 1.0, \"30\": 1.5, \"90\": 2.0}. From the next round.",
        default: || json!({"7": 1.0, "30": 1.5, "90": 2.0}),
        check: |v| match v.as_object() {
            Some(o)
                if !o.is_empty()
                    && o.iter().all(|(k, w)| {
                        k.parse::<u32>().is_ok_and(|d| d > 0)
                            && w.as_f64()
                                .is_some_and(|w| w.is_finite() && w > 0.0 && w <= 10.0)
                    }) =>
            {
                Ok(())
            }
            _ => Err("expected {\"<days>\": <weight from 0 to 10>, …}".into()),
        },
    },
    Key {
        key: "community.quorum_share",
        about: "Community voting: the share of the snapshot's total weight the votes must reach; below it the brain researches its own top agenda item. From the next round.",
        default: || json!(0.05),
        check: |v| num_in(v, 0.0, 1.0),
    },
    Key {
        key: "community.question_max_chars",
        about: "Community voting: the longest question a holder may submit (characters). From the next round.",
        default: || json!(280),
        check: |v| int_in(v, 20, 2000),
    },
    Key {
        key: "community.questions_per_round",
        about: "Community voting: questions one wallet may submit per round (0 turns questions off). From the next round.",
        default: || json!(1),
        check: |v| int_in(v, 0, 10),
    },
    Key {
        key: "community.min_hold_to_watch",
        about: "Community voting: tokens a wallet must hold or have staked (whole tokens) to watch the holder preview film.",
        default: || json!(100_000),
        check: |v| num_in(v, 0.0, 1e12),
    },
    Key {
        key: "community.dev.min_stake",
        about: "Developer keys: the community's token a wallet must have staked in the staking pools (whole tokens) to make a developer key, and for its keys to work; below it they count as no key. null: the same as community.min_hold_to_watch.",
        default: || Value::Null,
        check: |v| match v {
            Value::Null => Ok(()),
            v => num_in(v, 0.0, 1e12),
        },
    },
    // The substance check (community/substance, migration 9020).
    Key {
        key: "community.substance.per_day",
        about: "Substance check: coins that claim to be software the brain may check against GitHub and Solana in a UTC day (pure narratives cost nothing and aren't counted). 0 turns the check off.",
        default: || json!(60),
        check: |v| int_in(v, 0, 2000),
    },
    Key {
        key: "community.substance.daily_usd",
        about: "Substance check: model spend in a UTC day (USD) reading READMEs against what coins claim, within chat.daily_usd. At it, repos are judged on their facts alone until 00:00 UTC.",
        default: || json!(0.5),
        check: |v| num_in(v, 0.0, 50.0),
    },
    Key {
        key: "community.substance.github_per_hour",
        about: "Substance check: GitHub API calls an hour without a token (GitHub allows 60).",
        default: || json!(50),
        check: |v| int_in(v, 0, 60),
    },
    Key {
        key: "community.substance.github_per_hour_token",
        about: "Substance check: GitHub API calls an hour with GITHUB_TOKEN set (GitHub allows 5,000).",
        default: || json!(600),
        check: |v| int_in(v, 0, 4000),
    },
    Key {
        key: "community.substance.chain_reads_per_day",
        about: "Substance check: Solana reads a UTC day for pump.fun's fee sharing (who a coin's creator fees go to), inside the chain watch's daily credits.",
        default: || json!(300),
        check: |v| int_in(v, 0, 20_000),
    },
    Key {
        key: "community.substance.website_reads",
        about: "Substance check: read the page of the website a coin links (https, its own host only, 256 KB) for links to GitHub. Its text never reaches a model.",
        default: || json!(true),
        check: |v| bool_value(v),
    },
    Key {
        key: "community.substance.website_per_day",
        about: "Substance check: coins' website pages read in a UTC day at most.",
        default: || json!(100),
        check: |v| int_in(v, 0, 5000),
    },
    Key {
        key: "community.substance.window_days",
        about: "Substance check: how many days after it started trading a coin is still checked.",
        default: || json!(7),
        check: |v| int_in(v, 1, 90),
    },
    Key {
        key: "community.substance.recheck_hours",
        about: "Substance check: a coin that claims to be software is checked once more this many hours after its first check (fees get claimed and repos change after a launch). 0: checked once.",
        default: || json!(24),
        check: |v| int_in(v, 0, 720),
    },
    // The verdict seconds after graduation, the developers' feed and the
    // Jupiter links (community/fast; migration 9014 seeds these).
    Key {
        key: "community.fast.socket",
        about: "Graduations: follow pump.fun's migrations over Solana's WebSocket (true, the verdict in seconds) or only poll every MB_COMMUNITY_GRAD_EVERY_S (false). Polling takes over by itself whenever the socket is down.",
        default: || json!(true),
        check: |v| bool_value(v),
    },
    Key {
        key: "community.fast.safety_poll_s",
        about: "Graduations: while the WebSocket is up, poll anyway this often (seconds) to catch anything it missed.",
        default: || json!(300),
        check: |v| int_in(v, 30, 3600),
    },
    Key {
        key: "community.fast.verdict",
        about: "The brain's first checks seconds after a coin graduates (authorities, holders, split supply, filled by few, the creator's record, the first minute's buyers): true reads them, false turns them off (the 15-minute look still checks every graduate).",
        default: || json!(true),
        check: |v| bool_value(v),
    },
    Key {
        key: "community.fast.verdicts_per_day",
        about: "Graduation verdicts the brain makes in a UTC day at most (each costs a few Solana reads, inside MB_COMMUNITY_CHAIN_DAILY_CREDITS).",
        default: || json!(400),
        check: |v| int_in(v, 0, 5000),
    },
    Key {
        key: "community.fast.wait_ms",
        about: "How long a graduation verdict waits for the first minute's buyers (milliseconds) before it is published without them; they are added when read.",
        default: || json!(1500),
        check: |v| int_in(v, 200, 10_000),
    },
    Key {
        key: "community.fast.origin_pages",
        about: "Pages of a graduate's bonding-curve transactions (1,000 each) read back to find its first minute; a coin with more says so. 0 leaves the first minute out of the verdict.",
        default: || json!(2),
        check: |v| int_in(v, 0, 8),
    },
    Key {
        key: "community.fast.first_tx",
        about: "First-minute transactions a graduation verdict reads at most (one Solana read each).",
        default: || json!(10),
        check: |v| int_in(v, 0, 45),
    },
    Key {
        key: "community.fast.stream_max",
        about: "Live streams (/api/events, /api/v1/stream and /api/v1/feed together) open at once in all. Kept well under the host's 500 connections, so pages and API calls always have room.",
        default: || json!(150),
        check: |v| int_in(v, 1, 450),
    },
    Key {
        key: "community.fast.stream_per_ip",
        about: "Live streams one address may hold open at once (without a key or with a developer key).",
        default: || json!(3),
        check: |v| int_in(v, 1, 50),
    },
    Key {
        key: "community.fast.stream_per_key",
        about: "Live streams one developer key may hold open at once.",
        default: || json!(2),
        check: |v| int_in(v, 1, 10),
    },
    Key {
        key: "community.fast.stream_per_partner",
        about: "Live streams one partner key (mbc_, an app's server) may hold open at once; not counted per address.",
        default: || json!(10),
        check: |v| int_in(v, 1, 100),
    },
    Key {
        key: "community.fast.backlog",
        about: "The developers' feed: events sent again at most when a client resumes from the last id it saw (the feed keeps 7 days).",
        default: || json!(500),
        check: |v| int_in(v, 0, 5000),
    },
    Key {
        key: "community.swap.links",
        about: "\"Open on Jupiter\" links on coin cards, Check a coin and Ask answers about a coin: true shows them, false hides them.",
        default: || json!(true),
        check: |v| bool_value(v),
    },
    // The Jupiter referral is deploy config, not a setting (TM-54):
    // community::fast::swap::REFERRAL_ACCOUNT_ENV and REFERRAL_FEE_ENV.
    // Narratives (checks in community::narratives::settings).
    Key {
        key: "community.narratives.per_day",
        about: "Narratives: coins with real trading the model may read in a UTC day (what each is about and its tags). 0 turns the reading off.",
        default: || json!(400),
        check: |v| int_in(v, 0, 5000),
    },
    Key {
        key: "community.narratives.daily_usd",
        about: "Narratives: model spend in a UTC day (USD), within chat.daily_usd. At it, no more coins are read until 00:00 UTC.",
        default: || json!(1.5),
        check: |v| num_in(v, 0.0, 100.0),
    },
    Key {
        key: "community.narratives.buyer_reads_per_day",
        about: "Narratives: Solana reads a UTC day for who took part in each coin (its creator, who funded the creator, organic buyers in its first hour), inside the chain watch's daily credits. 0 turns it off.",
        default: || json!(4000),
        check: |v| int_in(v, 0, 100_000),
    },
    Key {
        key: "community.narratives.fetches_per_day",
        about: "Narratives: outside fetches a UTC day (a coin's metadata and image, through the allow-listed fetcher).",
        default: || json!(1000),
        check: |v| int_in(v, 0, 20_000),
    },
    Key {
        key: "community.narratives.fetch_hosts",
        about: "Narratives: the hosts a coin's metadata and image may be fetched from (https only; \"*.example.com\" for names under it). Anything else isn't fetched.",
        default: crate::community::narratives::default_hosts,
        check: crate::community::narratives::check_hosts,
    },
    Key {
        key: "community.narratives.ipfs_gateways",
        about: "Narratives: the IPFS gateways a coin's ipfs:// or /ipfs/ link is read through, tried in order (each one of community.narratives.fetch_hosts), so no other gateway is ever asked. ipfs.io itself no longer serves content to scripts (Dec 2026).",
        default: crate::community::narratives::default_gateways,
        check: crate::community::narratives::check_gateways,
    },
    Key {
        key: "community.narratives.market_every_min",
        about: "Narratives: minutes between reads of CoinGecko's categories (one credit each, at backfill priority), for Pump's narratives against the market's sectors. 0 turns it off.",
        default: || json!(60),
        check: |v| int_in(v, 0, 1440),
    },
    Key {
        key: "community.narratives.new_tags_per_day",
        about: "Narratives: new cultural tags the model may add in a UTC day; past it a coin gets only its big narrative until the next day.",
        default: || json!(60),
        check: |v| int_in(v, 0, 500),
    },
    Key {
        key: "community.chat_reserve_usd",
        about: "Model spend (USD) kept each UTC day out of chat.daily_usd for the Brain Cam's takes, the coin checks' takes, the screening of holders' questions and the research runs: the background streams (narratives, substance check, culture radar, strategy lab) stop short of it.",
        default: || json!(1.75),
        check: |v| num_in(v, 0.0, 1000.0),
    },
    Key {
        key: "community.narratives.public_creators",
        about: "Narratives: a cultural tag the model made stays hidden (on the owner's tag page only) until the owner accepts it, or until coins from this many distinct creators with organic buyers carry it. 0: only the owner shows them.",
        default: || json!(2),
        check: |v| int_in(v, 0, 100),
    },
    // The culture radar (checks in community::culture).
    Key {
        key: "community.culture.caps",
        about: "Culture radar: reads a UTC day per outside source (google_trends, wikipedia, bluesky, gdelt, polymarket, kalshi, coingecko, youtube, reddit, twitch); 0 or a source left out turns it off. YouTube, Reddit and Twitch also need their keys.",
        default: crate::community::culture::default_caps,
        check: crate::community::culture::check_caps,
    },
    Key {
        key: "community.culture.every_min",
        about: "Culture radar: minutes between reads of each trending list (Wikipedia's daily list is read until the day's is in).",
        default: || json!(60),
        check: |v| int_in(v, 5, 1440),
    },
    Key {
        key: "community.culture.geo",
        about: "Culture radar: the region Google Trends and YouTube are read for (two capital letters).",
        default: || json!("US"),
        check: crate::community::culture::check_geo,
    },
    Key {
        key: "community.culture.daily_usd",
        about: "Culture radar: model spend in a UTC day (USD) linking trends to tags and naming new clusters' phenomena, within chat.daily_usd.",
        default: || json!(0.75),
        check: |v| num_in(v, 0.0, 100.0),
    },
    Key {
        key: "community.culture.links_per_day",
        about: "Culture radar: new trends the model may link to the tags in a UTC day. 0 turns linking off.",
        default: || json!(500),
        check: |v| int_in(v, 0, 20_000),
    },
    Key {
        key: "community.culture.new_tags_per_day",
        about: "Culture radar: new cultural tags trends may add in a UTC day (past it a trend links only to an existing tag); coins' own new tags are community.narratives.new_tags_per_day.",
        default: || json!(15),
        check: |v| int_in(v, 0, 500),
    },
    Key {
        key: "community.culture.phenomena_per_day",
        about: "Culture radar: new clusters of coins whose phenomenon the model may name in a UTC day. 0 turns it off.",
        default: || json!(20),
        check: |v| int_in(v, 0, 500),
    },
    Key {
        key: "community.culture.tracked_tags",
        about: "Culture radar: cultural tags whose news volume (GDELT) and Wikipedia views are followed, the most taken part in first. 0 turns the series off.",
        default: || json!(20),
        check: |v| int_in(v, 0, 200),
    },
    Key {
        key: "community.culture.series_every_h",
        about: "Culture radar: hours between reads of a followed tag's news volume and Wikipedia views.",
        default: || json!(6),
        check: |v| int_in(v, 1, 168),
    },
    Key {
        key: "community.culture.lead_days",
        about: "Culture radar: days of signals the daily study of which sources come before Pump's narratives looks back over.",
        default: || json!(30),
        check: |v| int_in(v, 7, 90),
    },
    Key {
        key: "community.culture.lead_window_h",
        about: "Culture radar: hours after an outside signal within which a rise in a narrative's participation on Pump counts as following it.",
        default: || json!(72),
        check: |v| int_in(v, 6, 336),
    },
    Key {
        key: "community.culture.rise_participation",
        about: "Culture radar: the participation (distinct creators plus organic buyers) a narrative must reach within the lead window for a rise on Pump.",
        default: || json!(20),
        check: |v| int_in(v, 1, 10_000),
    },
    // Narratives' surfaces (community::narratives_ui).
    Key {
        key: "community.narratives.ui.alerts",
        about: "Narratives: emerging-trend alerts (a new cultural tag real people took part in) on the Brain Cam, the developers' feed and watchlists' inboxes.",
        default: || json!(true),
        check: bool_value,
    },
    Key {
        key: "community.narratives.ui.alert_min_people",
        about: "Narratives: people (distinct creators plus organic first-hour buyers) an emerging tag needs over its last 3 days for an alert. Never launches alone.",
        default: || json!(100),
        check: |v| int_in(v, 1, 100_000),
    },
    Key {
        key: "community.narratives.ui.alert_min_creators",
        about: "Narratives: distinct creators (those funded by the same wallet count once) an emerging tag needs for an alert.",
        default: || json!(3),
        check: |v| int_in(v, 1, 1000),
    },
    Key {
        key: "community.narratives.ui.alerts_per_day",
        about: "Narratives: emerging-trend alerts at most in a UTC day, site-wide.",
        default: || json!(4),
        check: |v| int_in(v, 0, 50),
    },
    Key {
        key: "community.narratives.ui.post",
        about: "Narratives: post emerging-trend alerts to the configured channels (also needs community.social.post and the channel's keys).",
        default: || json!(false),
        check: bool_value,
    },
    // The narratives' look-back (community::narratives::backfill).
    Key {
        key: "community.narratives.backfill_usd",
        about: "Narratives look-back: the model budget (USD) of one owner-started look-back, read newest first, inside chat.daily_usd. The chain is paged back only as far as it can read.",
        default: || json!(8.0),
        check: |v| num_in(v, 0.0, 200.0),
    },
    Key {
        key: "community.narratives.backfill_per_day",
        about: "Narratives look-back: coins it may read in a UTC day (after the reader, and only while the chat has spent less than half its day). 0 pauses its reading.",
        default: || json!(1500),
        check: |v| int_in(v, 0, 5000),
    },
    Key {
        key: "community.narratives.backfill_per_step",
        about: "Narratives look-back: coins it may read in one step (a step every 30 seconds), inside backfill_per_day, its model budget and every other allowance. Raise it to read faster.",
        default: || json!(30),
        check: |v| int_in(v, 1, 100),
    },
    Key {
        key: "community.narratives.backfill_fetches_per_day",
        about: "Narratives look-back: outside fetches (a coin's metadata and picture) in a UTC day, counted apart from the reader's community.narratives.fetches_per_day.",
        default: || json!(4000),
        check: |v| int_in(v, 0, 20_000),
    },
    Key {
        key: "community.narratives.backfill_chain_per_day",
        about: "Narratives look-back: Solana credits it may use in a UTC day (paging back, names, later reads, and its readings' own chain reads), inside the chain watch's daily credits; it reads only what the day can spare at the other reads' pace (under 80% of those projected) and stops once the day's credits reach half of them. 0 pauses its chain reads.",
        default: || json!(5000),
        check: |v| int_in(v, 0, 100_000),
    },
    Key {
        key: "community.narratives.backfill_substance",
        about: "Narratives look-back: the substance check also covers the coins the look-back read (its own window would leave them out).",
        default: || json!(true),
        check: bool_value,
    },
    // The narratives by volume (community::narr_views).
    Key {
        key: "community.narratives.volume_every_h",
        about: "Narratives by volume: hours between reads of graduates' 24-hour pool volume from GeckoTerminal (on the UTC clock: 00:00, 03:00, …; 30 pools a credit, through the governor at backfill priority). 0 turns the reads off.",
        default: || json!(3),
        check: crate::community::narr_views::check_every_h,
    },
    Key {
        key: "community.narratives.volume_floor_sol",
        about: "Narratives by volume: SOL a graduate's pool needs at its latest look to have its volume read (graduates of the last 28 days only; one under an hour old with no look yet is read too).",
        default: || json!(20),
        check: |v| num_in(v, 0.0, 10_000.0),
    },
    Key {
        key: "community.narratives.volume_calls_per_day",
        about: "Narratives by volume: CoinGecko calls (credits) the volume reads may make in a UTC day; each read gets an equal part of them, newest graduates first.",
        default: || json!(300),
        check: |v| int_in(v, 0, 5000),
    },
    Key {
        key: "community.ask.mode",
        about: "Ask the Brain (beta): off (hidden, every ask refused), testers (only the wallets in community.ask.testers) or on (every holder).",
        default: || json!("off"),
        check: |v| match v.as_str() {
            Some("off" | "testers" | "on") => Ok(()),
            _ => Err("expected off, testers or on".into()),
        },
    },
    Key {
        key: "community.ask.testers",
        about: "Ask the Brain: wallets that may ask while the mode is testers, each with at least community.ask.tester_asks a day in any mode.",
        default: || json!([]),
        check: |v| match v.as_array() {
            Some(a)
                if a.len() <= 100
                    && a.iter()
                        .all(|w| w.as_str().is_some_and(crate::community::is_address)) =>
            {
                Ok(())
            }
            _ => Err("expected a list of at most 100 wallet addresses".into()),
        },
    },
    Key {
        key: "community.ask.tester_asks",
        about: "Ask the Brain: asks a day each tester wallet gets at least.",
        default: || json!(20),
        check: |v| int_in(v, 0, 200),
    },
    Key {
        key: "community.ask.daily_asks",
        about: "Ask the Brain: asks the whole site may make in a UTC day, and the number each wallet's share of the community's token is a share of (at least one for a holder with community.min_hold_to_watch).",
        default: || json!(400),
        check: |v| int_in(v, 0, 100_000),
    },
    Key {
        key: "community.ask.daily_usd",
        about: "Ask the Brain: model spend the whole site may make in a UTC day (USD), apart from chat.daily_usd. At it, asks stop until 00:00 UTC.",
        default: || json!(10.0),
        check: |v| num_in(v, 0.0, 1000.0),
    },
    Key {
        key: "community.ask.model",
        about: "Ask the Brain: the model that answers.",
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
        key: "community.ask.acquire_per_day",
        about: "Ask the Brain: coins the whole site may start collecting in a UTC day because a holder asked about one the brain had no or too little data on (each costs a few CoinGecko credits at backfill priority). 0 turns it off.",
        default: || json!(50),
        check: |v| int_in(v, 0, 1000),
    },
    Key {
        key: "community.ask.acquire_per_wallet",
        about: "Ask the Brain: coins one wallet's questions may start collecting in a UTC day (a coin asked for again within 24 hours is never collected twice).",
        default: || json!(5),
        check: |v| int_in(v, 0, 100),
    },
    Key {
        key: "community.ask.share_screen",
        about: "Ask the Brain's share cards: true (default) has the screening model check a holder's question and the answer's first line before a share is published (abuse, promotion, calls to act, contacts; refused shares aren't made); false publishes without that check.",
        default: || json!(true),
        check: bool_value,
    },
    Key {
        key: "community.social.post",
        about: "Posting live alerts and the daily Brain Brief to Telegram and X: false (default) posts nothing, even with a channel's keys set; true posts to each channel whose keys are set, within its caps (6 an hour, 40 a day).",
        default: || json!(false),
        check: |v| {
            if v.is_boolean() {
                Ok(())
            } else {
                Err("expected true or false".into())
            }
        },
    },
    // Watchlists, the Telegram bot and its demo in the official channel
    // (migration 9016 seeds them).
    Key {
        key: "community.watch.max_coins",
        about: "Watchlists: coins one staked wallet may watch.",
        default: || json!(20),
        check: |v| int_in(v, 1, 100),
    },
    Key {
        key: "community.watch.alerts_per_day",
        about: "Watchlists: alerts one wallet gets a UTC day (on the site and by Telegram); past it, the day's other alerts are left out and counted.",
        default: || json!(50),
        check: |v| int_in(v, 0, 1000),
    },
    Key {
        key: "community.watch.every_s",
        about: "Watchlists: seconds between reads of the watched pools' SOL (one Solana call for up to 100 pools; pools the Brain Cam already reads are left out).",
        default: || json!(60),
        check: |v| int_in(v, 15, 3600),
    },
    Key {
        key: "community.watch.sample_every_s",
        about: "Watchlists: seconds between reads of each watched coin's creator, largest holders and split-supply copies (one call for up to 100 accounts; the list of largest holders is read again every 6 hours).",
        default: || json!(600),
        check: |v| int_in(v, 60, 86_400),
    },
    Key {
        key: "community.watch.reads_per_day",
        about: "Watchlists: Solana calls they may make a UTC day, inside the chain watch's daily credits and never more than a fifth of them. 0 stops their own reads (alerts from the Brain Cam's pools still come).",
        default: || json!(3000),
        check: |v| int_in(v, 0, 100_000),
    },
    Key {
        key: "community.telegram.bot",
        about: "The Telegram bot: false (default) leaves it off; true answers commands (/check, /ask, /watch…) and sends watchlist alerts by DM, while community.social.post is true and TELEGRAM_BOT_TOKEN is set.",
        default: || json!(false),
        check: |v| {
            if v.is_boolean() {
                Ok(())
            } else {
                Err("expected true or false".into())
            }
        },
    },
    Key {
        key: "community.telegram.chat_per_min",
        about: "The Telegram bot: commands one person may send a minute, wherever they write; past it the bot waits.",
        default: || json!(6),
        check: |v| int_in(v, 1, 60),
    },
    Key {
        key: "community.telegram.group_per_min",
        about: "The Telegram bot: answers a minute in the official group in all, whoever asks (it answers in no other group).",
        default: || json!(1),
        check: |v| int_in(v, 1, 60),
    },
    Key {
        key: "community.telegram.demo",
        about: "The demo bot in the official Telegram channel (TELEGRAM_CHAT_ID): false (default) posts nothing; true posts a real Ask answer with its share card every community.telegram.demo_every_m minutes, while community.social.post is true and the keys are set.",
        default: || json!(false),
        check: |v| {
            if v.is_boolean() {
                Ok(())
            } else {
                Err("expected true or false".into())
            }
        },
    },
    Key {
        key: "community.telegram.demo_every_m",
        about: "The demo bot: minutes between its answers in the official channel.",
        default: || json!(90),
        check: |v| int_in(v, 15, 1440),
    },
    Key {
        key: "community.telegram.demo_usd",
        about: "The demo bot: model spend its answers may make a UTC day (USD), inside community.ask.daily_usd.",
        default: || json!(1.0),
        check: |v| num_in(v, 0.0, 50.0),
    },
    Key {
        key: "community.telegram.demo_per_day",
        about: "The demo bot: answers it may post a UTC day (each also counts against the channel's caps: 6 posts an hour, 40 a day).",
        default: || json!(16),
        check: |v| int_in(v, 0, 96),
    },
    Key {
        key: "community.telegram.demo_questions",
        about: "The demo bot: the questions it asks in turn (1 to 50, each at most 300 characters, about the market as a whole: no $TICKER or coin address; an answer that names a coin isn't posted).",
        default: || {
            json!([
                "How many of today's PumpSwap graduates are already dead?",
                "How many of today's graduates lost most of their pool within an hour?",
                "How did today's graduates that failed the brain's checks do, next to the ones that passed?",
                "How many coins graduated in the last 24 hours, and how many are still alive?",
                "How many of today's graduates had most of their supply in a few wallets?",
                "What share of last week's graduates were still alive a day later?",
                "How has SOL moved in the last 5 hours?",
                "What narratives are real right now?"
            ])
        },
        check: |v| {
            match v.as_array() {
            Some(a)
                if (1..=50).contains(&a.len())
                    && a.iter().all(|q| {
                        q.as_str().is_some_and(|s| {
                            !s.trim().is_empty()
                                && s.chars().count() <= 300
                                && !crate::community::telegram::demo::names_a_coin(s)
                        })
                    }) =>
            {
                Ok(())
            }
            _ => Err("expected a list of 1 to 50 questions, each at most 300 characters, none naming a coin ($TICKER or an address)".into()),
        }
        },
    },
    Key {
        key: "community.ask.origins_per_day",
        about: "Ask the Brain: new coins whose first buyers (coin_origins) the whole site may trace in a UTC day (each reads up to about 80 Solana calls, inside the chain watch's daily credits; a coin traced once is kept for good). 0 turns new traces off.",
        default: || json!(30),
        check: |v| int_in(v, 0, 1000),
    },
    Key {
        key: "community.ask.origins_per_wallet",
        about: "Ask the Brain: new coins one wallet's questions may have traced (coin_origins) in a UTC day.",
        default: || json!(3),
        check: |v| int_in(v, 0, 100),
    },
    Key {
        key: "community.ask.bags_reads_per_wallet",
        about: "Ask the Brain: times a UTC day one wallet's own coins may be read from Solana for my_bags (two calls a read, kept 10 minutes).",
        default: || json!(3),
        check: |v| int_in(v, 0, 100),
    },
    Key {
        key: "community.ask.bags_reads_per_day",
        about: "Ask the Brain: reads of wallets' own coins (my_bags) the whole site may make in a UTC day.",
        default: || json!(600),
        check: |v| int_in(v, 0, 100000),
    },
    Key {
        key: "community.ask.signal_weight",
        about: "Ask the Brain: how much each eligible wallet that asked about a coin in the last 24 hours adds to its attention score (fading to nothing over 24 hours; only coins two or more wallets asked about). It never touches checks, votes or policies.",
        default: || json!(0.25),
        check: |v| num_in(v, 0.0, 1.0),
    },
    Key {
        key: "community.ask.signal_cap",
        about: "Ask the Brain: the most holders' questions can add to a coin's attention score (passing its checks adds 1).",
        default: || json!(1.0),
        check: |v| num_in(v, 0.0, 2.0),
    },
    Key {
        key: "community.facts.lookalikes",
        about: "Trader facts: past graduates a base rate (\"what usually happens to coins like this\") uses at most, the nearest to the coin at the same look.",
        default: || json!(100),
        check: |v| int_in(v, 1, 1000),
    },
    Key {
        key: "community.facts.min_sample",
        about: "Trader facts: below this many look-alikes at a look, a base rate gives counts only, no percentages, and says so.",
        default: || json!(20),
        check: |v| int_in(v, 1, 1000),
    },
    Key {
        key: "community.facts.lookback_days",
        about: "Trader facts: how far back (days) base rates look for past graduates, and how far back a wallet's own trades are read.",
        default: || json!(30),
        check: |v| int_in(v, 1, 90),
    },
    Key {
        key: "community.facts.creator_reads_per_day",
        about: "Trader facts: coins' bonding curves read from Solana in a UTC day to learn who created a coin the brain hadn't recorded (one call each, inside the chain watch's daily credits). 0 turns these reads off.",
        default: || json!(500),
        check: |v| int_in(v, 0, 100000),
    },
    Key {
        key: "community.facts.exit_reads_per_day",
        about: "Trader facts: live reads of a pool's reserves for exit math in a UTC day (one call each, reused 10 seconds, inside the chain watch's daily credits). 0 turns them off.",
        default: || json!(1000),
        check: |v| int_in(v, 0, 100000),
    },
    Key {
        key: "community.facts.holding_reads_per_day",
        about: "Trader facts: reads of signed-in holders' own holding of a coin (exit math for a share of a holding) the whole site may make in a UTC day (one call each, inside the chain watch's daily credits). 0 turns them off.",
        default: || json!(500),
        check: |v| int_in(v, 0, 100000),
    },
    Key {
        key: "community.facts.holding_reads_per_wallet",
        about: "Trader facts: reads of one signed-in wallet's own holding a UTC day (each reused 60 seconds for that wallet only).",
        default: || json!(20),
        check: |v| int_in(v, 0, 1000),
    },
    Key {
        key: "community.facts.trades_reads_per_day",
        about: "Trader facts: times a UTC day one staked wallet's own trades may be read from Solana (each read lists its latest signatures and reads up to trades_tx_per_read transactions; reused 10 minutes).",
        default: || json!(3),
        check: |v| int_in(v, 0, 100),
    },
    Key {
        key: "community.facts.trades_reads_site_per_day",
        about: "Trader facts: reads of wallets' own trades the whole site may make in a UTC day.",
        default: || json!(100),
        check: |v| int_in(v, 0, 100000),
    },
    Key {
        key: "community.facts.trades_tx_per_read",
        about: "Trader facts: a wallet's latest transactions read per trades read (one Solana call each).",
        default: || json!(40),
        check: |v| int_in(v, 1, 500),
    },
    // The strategy lab on paper and the "called it" record (community/lab;
    // migration 9018 seeds these).
    Key {
        key: "community.lab.on",
        about: "Strategy lab: true lets staked holders read, replay and follow rules on paper; false closes it (the called-it record stays public).",
        default: || json!(true),
        check: |v| bool_value(v),
    },
    Key {
        key: "community.lab.runs_per_day",
        about: "Strategy lab: replays one wallet may run in a UTC day.",
        default: || json!(5),
        check: |v| int_in(v, 0, 100),
    },
    Key {
        key: "community.lab.parses_per_day",
        about: "Strategy lab: rules one wallet may have the model read in a UTC day (each a small model call).",
        default: || json!(10),
        check: |v| int_in(v, 0, 100),
    },
    Key {
        key: "community.lab.daily_usd",
        about: "Strategy lab: the most its model calls may cost in a UTC day, site-wide (USD; also counted in chat.daily_usd).",
        default: || json!(0.5),
        check: |v| num_in(v, 0.0, 100.0),
    },
    Key {
        key: "community.lab.max_days",
        about: "Strategy lab: the longest window a replay covers (days of recorded graduations).",
        default: || json!(14),
        check: |v| int_in(v, 1, 60),
    },
    Key {
        key: "community.lab.follows_per_wallet",
        about: "Strategy lab: strategies one wallet may follow on paper at once.",
        default: || json!(3),
        check: |v| int_in(v, 0, 20),
    },
    Key {
        key: "community.lab.follow_days",
        about: "Strategy lab: how long a strategy is followed on paper before it stops by itself (days; its open paper trades are still closed after).",
        default: || json!(14),
        check: |v| int_in(v, 1, 90),
    },
    Key {
        key: "community.lab.record_days",
        about: "The called-it record: the most days back it lists the brain's flags for.",
        default: || json!(14),
        check: |v| int_in(v, 1, 60),
    },
    // Proof of Foresight Phase 0 (migration 9036 seeds it).
    Key {
        key: "community.record.counted_since",
        about: "The track record counts flags recorded from this UTC day on (\"YYYY-MM-DD\"); earlier ones are listed, never counted. null (default): the day the first anchor batch landed on Solana, when sealing began; before any has landed nothing is counted.",
        default: || Value::Null,
        check: |v| match v {
            Value::Null => Ok(()),
            Value::String(s) if chrono::NaiveDate::parse_from_str(s, "%Y-%m-%d").is_ok() => Ok(()),
            _ => Err("expected a UTC day as \"YYYY-MM-DD\", or null".into()),
        },
    },
    // "Ask, share, reach" with pump.fun's bounties (community/go; migration
    // 9026 seeds these).
    Key {
        key: "community.go.on",
        about: "Ask, share, reach: true (default) counts the people who open a holder's shared answer while a pump.fun bounty added with mb go add is live, and confirms the sharer's wallet to pump.fun once enough have (only with PUMP_GO_API_KEY set); false counts and sends nothing.",
        default: || json!(true),
        check: bool_value,
    },
    Key {
        key: "community.go.origin",
        about: "Ask, share, reach: the Origin sent with every call to pump.fun's bounties API; it must be the integration's allowed origin (https and a host, no path). null: this site's own address.",
        default: || Value::Null,
        check: |v| {
            match v.as_str() {
            None if v.is_null() => Ok(()),
            Some(s) if crate::community::go::origin_ok(s) => Ok(()),
            _ => Err(
                "expected an https origin such as \"https://example.com\", or null for this site's own".into(),
            ),
        }
        },
    },
    Key {
        key: "community.go.address_shares_per_day",
        about: "Ask, share, reach: shared answers one address (an IPv4 address, or an IPv6 /64) may count toward in a UTC day; past it, its visits count for nothing.",
        default: || json!(5),
        check: |v| int_in(v, 1, 100),
    },
    Key {
        key: "community.go.per_minute",
        about: "Ask, share, reach: calls to pump.fun's bounties API a minute at most (pump.fun allows 120 a minute per key).",
        default: || json!(100),
        check: |v| int_in(v, 1, 120),
    },
    Key {
        key: "community.go.calls_per_day",
        about: "Ask, share, reach: calls to pump.fun's bounties API a UTC day at most (every try counts, looking a bounty up too). 0 sends nothing.",
        default: || json!(1000),
        check: |v| int_in(v, 0, 50_000),
    },
    Key {
        key: "community.go.keep_days",
        about: "Ask, share, reach: days the hashed visits to a shared answer, and its sharer's own hash, are kept (after that, the same person could count again); a share that still counts toward a bounty not removed or ended keeps them.",
        default: || json!(60),
        check: |v| int_in(v, 7, 365),
    },
    // The ownership model `ownership/1` (community/ownership; migration 9033
    // seeds these).
    Key {
        key: "community.ownership.on",
        about: "Ownership map: build every graduate's map (at graduation, 15 minutes, an hour and six hours after). false stops the graduates' maps; maps on demand still answer within their caps.",
        default: || json!(true),
        check: |v| bool_value(v),
    },
    Key {
        key: "community.ownership.graduate_depth",
        about: "Ownership map: the largest holders traced (funding, how they got the coin) in a graduate's 15-minute map.",
        default: || json!(20),
        check: |v| int_in(v, 0, 50),
    },
    Key {
        key: "community.ownership.graduate_reads",
        about: "Ownership map: the most Solana reads one graduate's 15-minute map may make (tracing stops there and the map says so).",
        default: || json!(100),
        check: |v| int_in(v, 5, 400),
    },
    Key {
        key: "community.ownership.refresh_trace",
        about: "Ownership map: new large holders traced in a graduate's 1-hour and 6-hour maps (the rest of the links come from its 15-minute map).",
        default: || json!(3),
        check: |v| int_in(v, 0, 20),
    },
    Key {
        key: "community.ownership.daily_credits",
        about: "Ownership map: the Solana credits all maps may use in a UTC day, inside the chain watch's daily credits (MB_COMMUNITY_CHAIN_DAILY_CREDITS).",
        default: || json!(60_000),
        check: |v| int_in(v, 0, 1_000_000),
    },
    Key {
        key: "community.ownership.demand_per_day",
        about: "Ownership map: new maps built on demand (Check a coin, Ask, the API, MCP) in a UTC day for the whole site; maps already built still answer.",
        default: || json!(300),
        check: |v| int_in(v, 0, 10_000),
    },
    Key {
        key: "community.ownership.per_visitor",
        about: "Ownership map: new maps one visitor without a key may start in 10 minutes.",
        default: || json!(3),
        check: |v| int_in(v, 0, 100),
    },
    Key {
        key: "community.ownership.per_key_per_day",
        about: "Ownership map: new maps one developer key (or partner or agent key) may start in a UTC day.",
        default: || json!(200),
        check: |v| int_in(v, 0, 10_000),
    },
    Key {
        key: "community.ownership.public_depth",
        about: "Ownership map: the deepest map anyone may ask for without a developer key (holders traced).",
        default: || json!(20),
        check: |v| int_in(v, 0, 50),
    },
    Key {
        key: "community.ownership.max_depth",
        about: "Ownership map: the deepest map a developer key may ask for (holders traced).",
        default: || json!(50),
        check: |v| int_in(v, 0, 100),
    },
    Key {
        key: "community.ownership.entity_check_pct",
        about: "Ownership map: the coin check \"one entity holds X%\" fails when the largest entity (likely view) holds this percent of the supply or more.",
        default: || json!(30),
        check: |v| num_in(v, 1.0, 100.0),
    },
    Key {
        key: "community.ownership.check_max_age_h",
        about: "Ownership map: the coin check counts its entity rule only from a map built within this many hours (or since the check's own read); an older map is shown with its age and leaves the verdict alone.",
        default: || json!(6),
        check: |v| int_in(v, 1, 168),
    },
    Key {
        key: "community.ownership.enumerate",
        about: "Ownership map: list every holder account (Helius's paginated getProgramAccountsV2, 1 credit per 5,000 accounts) instead of only the 20 largest.",
        default: || json!(true),
        check: |v| bool_value(v),
    },
    Key {
        key: "community.ownership.keep_days",
        about: "Ownership map: days graduates' maps are kept (maps built on demand: a quarter of it).",
        default: || json!(60),
        check: |v| int_in(v, 7, 365),
    },
    // Narrative-level concentration (community/breadth; migration 9034
    // seeds these).
    Key {
        key: "community.breadth.on",
        about: "Narrative breadth: work out how broad each narrative's early buying is (entities, cohorts, coordinated buying, rotation, creator-linked coins) from the stored ownership maps and first-hour buyers. false stops the job and its pages answer 404.",
        default: || json!(true),
        check: |v| bool_value(v),
    },
    Key {
        key: "community.breadth.every_min",
        about: "Narrative breadth: minutes between passes (coins' early facts, the entities across coins, the days' rows, coordinated-buying alerts).",
        default: || json!(10),
        check: |v| int_in(v, 1, 1440),
    },
    Key {
        key: "community.breadth.min_buys",
        about: "Narrative breadth: first-hour buys a narrative needs in a window before its breadth is said (fewer: \"too few to say\").",
        default: || json!(10),
        check: |v| int_in(v, 1, 10_000),
    },
    Key {
        key: "community.breadth.gate_min_nakamoto",
        about: "Narrative breadth: an emerging-narrative alert is held back when fewer than this many entities made half of its early buying (only when its breadth is known; 0 turns the gate off).",
        default: || json!(3),
        check: |v| int_in(v, 0, 100),
    },
    Key {
        key: "community.breadth.service_funded",
        about: "Narrative breadth: a wallet that first funded this many of the wallets the brain read acts for many people (an exchange, a relayer) and never joins wallets into one entity.",
        default: || json!(20),
        check: |v| int_in(v, 2, 100_000),
    },
    Key {
        key: "community.breadth.campaign_min_coins",
        about: "Narrative breadth: coordinated buying is one entity buying early into this many coins of one narrative or more within campaign_window_min minutes.",
        default: || json!(5),
        check: |v| int_in(v, 2, 100),
    },
    Key {
        key: "community.breadth.campaign_window_min",
        about: "Narrative breadth: the window (minutes) coordinated buying's coins fall in.",
        default: || json!(30),
        check: |v| int_in(v, 1, 1440),
    },
    Key {
        key: "community.breadth.campaign_alerts_per_day",
        about: "Narrative breadth: coordinated-buying alerts a UTC day at most (0 makes none). They post to the channels only when community.narratives.ui.post and community.social.post are on.",
        default: || json!(6),
        check: |v| int_in(v, 0, 100),
    },
    Key {
        key: "community.breadth.flow_min",
        about: "Narrative breadth: the fewest entities a flow between narratives needs to be shown (smaller ones are only counted), so no flow singles out a few.",
        default: || json!(5),
        check: |v| int_in(v, 1, 1000),
    },
    Key {
        key: "community.breadth.cohort_move_pts",
        about: "Narrative breadth: points a cohort's share of the early holdings must move against the window before to be said (\"flippers are leaving\").",
        default: || json!(5),
        check: |v| num_in(v, 0.0, 100.0),
    },
    Key {
        key: "community.breadth.keep_days",
        about: "Narrative breadth: days each narrative's daily rows (the research data) are kept.",
        default: || json!(120),
        check: |v| int_in(v, 14, 3650),
    },
    // Wallet Forensics' early-window tape (community/wallets; migration 9037
    // seeds these).
    Key {
        key: "community.wallets.on",
        about: "Wallet Forensics: read every graduate's early swaps (its pool's first minutes and its curve's last minutes) from Helius's scan into the tape. Off until the owner turns it on.",
        default: || json!(false),
        check: |v| bool_value(v),
    },
    Key {
        key: "community.wallets.daily_credits",
        about: "Wallet Forensics: the Helius credits the tape may use in a UTC day, inside the chain watch's daily credits (MB_COMMUNITY_CHAIN_DAILY_CREDITS, its share for background extras). Windows not read today wait for tomorrow, until community.wallets.max_age_h.",
        default: || json!(60_000),
        check: |v| int_in(v, 0, 1_000_000),
    },
    Key {
        key: "community.wallets.request_credits",
        about: "Wallet Forensics: the part of community.wallets.daily_credits kept for coins someone asked for. Everything read automatically (graduates' windows, the run's chain checks, money paths, targeted reads) may use at most daily_credits minus this; requested coins may use whatever is left of daily_credits.",
        default: || json!(10_000),
        check: |v| int_in(v, 0, 1_000_000),
    },
    Key {
        key: "community.wallets.pace_head_h",
        about: "Wallet Forensics: graduates' windows are read as the UTC day goes on, each hour a 24th of the day's automatic credits, this many hours ahead. 24: as early as they come, until the day's credits are used.",
        default: || json!(2),
        check: |v| int_in(v, 0, 24),
    },
    Key {
        key: "community.wallets.requests_per_wallet",
        about: "Wallet Forensics: new coins one holder may ask to have read in a UTC day (a coin already read, or already asked for that day, costs nothing). The owner has no such limit. 0: only the owner may ask.",
        default: || json!(3),
        check: |v| int_in(v, 0, 1000),
    },
    Key {
        key: "community.wallets.pool_minutes",
        about: "Wallet Forensics: minutes of each graduate's PumpSwap pool read from its graduation (new graduates only).",
        default: || json!(15),
        check: |v| int_in(v, 1, 120),
    },
    Key {
        key: "community.wallets.curve_minutes",
        about: "Wallet Forensics: minutes of each graduate's bonding curve read before its graduation (new graduates only; 0 reads none).",
        default: || json!(5),
        check: |v| int_in(v, 0, 60),
    },
    Key {
        key: "community.wallets.max_age_h",
        about: "Wallet Forensics: hours after its graduation a graduate's windows may still be read; older unread ones are given up (their coverage stays missing, on the agenda). Never less than a pool window needs (its minutes plus two, rounded up to hours, plus one): a smaller value is taken as that.",
        default: || json!(48),
        check: |v| int_in(v, 1, 168),
    },
    // Wallet Forensics' non-atomic co-movement (items 4–9,
    // community/forensics/patterns; migration 9045 seeds these).
    Key {
        key: "community.wallets.patterns",
        about: "Wallet Forensics: run the non-atomic methods (mutual excitation, rarity-weighted coin overlap, playbooks, price levels and split buys, lifecycles, rhythm) in each linking run, and the targeted reads they need. Their links are behavioural (coordination) and stay internal until the validation report measures them.",
        default: || json!(true),
        check: |v| bool_value(v),
    },
    Key {
        key: "community.wallets.max_lag_s",
        about: "Wallet Forensics: the longest lag, in seconds, mutual excitation looks at between two wallets' trades in a coin (5, 30, 120 and 300 s are tried, up to this).",
        default: || json!(300),
        check: |v| int_in(v, 5, 900),
    },
    Key {
        key: "community.wallets.ext_minutes",
        about: "Wallet Forensics: minutes of a coin's pool read from its graduation when it already has a candidate group or pair (a longer window, read once, inside community.wallets.targeted_credits).",
        default: || json!(120),
        check: |v| int_in(v, 15, 360),
    },
    Key {
        key: "community.wallets.history_days",
        about: "Wallet Forensics: days of a candidate wallet's pump.fun and PumpSwap trade history read (targeted, inside community.wallets.targeted_credits).",
        default: || json!(30),
        check: |v| int_in(v, 1, 60),
    },
    Key {
        key: "community.wallets.targeted_credits",
        about: "Wallet Forensics: the Helius credits a UTC day the targeted reads (longer windows for flagged coins, trade histories for candidate wallets) may use, inside the tape's community.wallets.daily_credits (0 reads none).",
        default: || json!(10_000),
        check: |v| int_in(v, 0, 1_000_000),
    },
    Key {
        key: "community.wallets.history_requests",
        about: "Wallet Forensics: requests one wallet's history read may take (about 11 credits each, 100 trades): a busy wallet's oldest part is read forwards and its newest page backwards, and what was covered is kept.",
        default: || json!(10),
        check: |v| int_in(v, 2, 100),
    },
    // Wallet Forensics' methods (`ownership/2`, community/forensics;
    // migration 9038 seeds these).
    Key {
        key: "community.wallets.public_links",
        about: "Wallet Forensics: show behavioural (coordination) links and groups publicly. Off until the validation report shows at least two independent signal types and 90% precision on the masked-funding test (decision C); a link type is shown only once its measured precision is at least 90%. Off, pages show coverage, roles, tape facts and paper-trail links only.",
        default: || json!(false),
        check: |v| bool_value(v),
    },
    // Migration 9046 seeds it.
    Key {
        key: "community.wallets.holders_see_unvalidated",
        about: "Wallet Forensics: let holders (everyone who may open the section, on the site and through the API) also see coordination links and groups not yet validated, each marked \"not yet validated\". Paper-trail links aren't affected; the owner sees everything either way. Off: only validated coordination shows (community.wallets.public_links). Off by default.",
        default: || json!(false),
        check: |v| bool_value(v),
    },
    Key {
        key: "community.wallets.min_hold",
        about: "Wallet Forensics is currently for holders: the community's token a wallet must hold plus have staked (whole tokens, counted as for the holder films) to open it on the site, and a developer key's wallet for /api/v1/wallets and the MCP tool wallets. The owner's token, partner keys and agent tokens always pass.",
        default: || json!(200_000),
        check: |v| num_in(v, 0.0, 1e12),
    },
    Key {
        key: "community.wallets.link_every_min",
        about: "Wallet Forensics: minutes between runs of the linking job (confound filters, co-trading statistics, fingerprint links, groups).",
        default: || json!(60),
        check: |v| int_in(v, 5, 1440),
    },
    Key {
        key: "community.wallets.link_days",
        about: "Wallet Forensics: days of graduates (their done windows) each run reads.",
        default: || json!(14),
        check: |v| int_in(v, 1, 60),
    },
    Key {
        key: "community.wallets.delta_slots",
        about: "Wallet Forensics: slots two wallets' entries or exits may be apart and count as together (Δ).",
        default: || json!(2),
        check: |v| int_in(v, 0, 10),
    },
    Key {
        key: "community.wallets.min_coins",
        about: "Wallet Forensics: the fewest coins a co-trading link needs together (support).",
        default: || json!(5),
        check: |v| int_in(v, 3, 100),
    },
    Key {
        key: "community.wallets.fdr_q",
        about: "Wallet Forensics: the false-discovery rate the co-trading tests are controlled at (Benjamini-Hochberg within activity strata).",
        default: || json!(0.05),
        check: |v| num_in(v, 0.0001, 0.2),
    },
    Key {
        key: "community.wallets.hub_fan_in",
        about: "Wallet Forensics: a funder, fee payer, lookup table or destination used by this many wallets or more acts for many people and joins none of them.",
        default: || json!(20),
        check: |v| int_in(v, 3, 100_000),
    },
    Key {
        key: "community.wallets.checks_per_run",
        about: "Wallet Forensics: chain reads each run may make to check shared third wallets by the relayer rule and read lookup tables' authorities (inside the tape's daily credits; 0 makes none).",
        default: || json!(40),
        check: |v| int_in(v, 0, 1000),
    },
    // Wallet Forensics' hidden-ownership reads (community/forensics/trace;
    // migration 9040 seeds these).
    Key {
        key: "community.wallets.path_credits",
        about: "Wallet Forensics: the Helius credits the money paths (candidates' funding a few hops back, their SOL sent on, the wallets they sent it to, exchange checks) may use in a UTC day, inside the tape's community.wallets.daily_credits and the chain watch's day (0 reads none).",
        default: || json!(5_000),
        check: |v| int_in(v, 0, 1_000_000),
    },
    Key {
        key: "community.wallets.path_hops",
        about: "Wallet Forensics: hops a candidate's funding is followed back (stopping earlier at an exchange, a service or a wallet that funded many).",
        default: || json!(3),
        check: |v| int_in(v, 1, 6),
    },
    Key {
        key: "community.wallets.path_wallets",
        about: "Wallet Forensics: candidates (wallets in behavioural or fingerprint links and groups, the strongest first) each run reads money paths for, beyond those already read.",
        default: || json!(25),
        check: |v| int_in(v, 0, 1000),
    },
    Key {
        key: "community.wallets.life_credits",
        about: "Wallet Forensics: Helius credits a UTC day whole-life reports may use (about 1,000 to 1,600 a coin), inside community.wallets.daily_credits. The community's own coin and coins holders asked for may also use the requests' reserve. 0: none are made.",
        default: || json!(10_000),
        check: |v| int_in(v, 0, 1_000_000),
    },
    Key {
        key: "community.wallets.life_hours",
        about: "Wallet Forensics: hours after which the community's own coin's whole-life report is made again (other coins are read once).",
        default: || json!(12),
        check: |v| int_in(v, 1, 720),
    },
    Key {
        key: "community.wallets.project_wallets",
        about: "Wallet Forensics: the project's own wallets, named as such in the community's own coin's whole-life report beside its treasury and staking pools. Default none.",
        default: || json!([]),
        check: |v| match v.as_array() {
            Some(a)
                if a.iter()
                    .all(|x| x.as_str().is_some_and(crate::community::is_address)) =>
            {
                Ok(())
            }
            _ => Err("must be a list of Solana addresses".into()),
        },
    },
    Key {
        key: "community.wallets.deposit_exchanges",
        about: "Wallet Forensics: exchanges whose deposit addresses link the wallets that pay into one (same_deposit), e.g. [\"coinbase\"]. An exchange links only once its latest recorded check says its Solana deposit addresses are per customer; shared or memo-based deposits never link. Default none.",
        default: || json!([]),
        check: |v| match v.as_array() {
            Some(a)
                if a.iter().all(|x| {
                    x.as_str()
                        .is_some_and(crate::community::forensics::exchanges::known)
                }) =>
            {
                Ok(())
            }
            _ => Err(format!(
                "a list of exchanges from: {}",
                crate::community::forensics::exchanges::names().join(", ")
            )),
        },
    },
    // Wallet Forensics' validation suite and pairwise model
    // (community/forensics/vjob.rs; migration 9039 seeds these).
    Key {
        key: "community.wallets.validate",
        about: "Wallet Forensics: run the validation suite (masked funding, time split, activity strata, PU-aware) every community.wallets.validate_every_days days and when a behavioural link type's precision drifts; the owner can also run it at once. It writes measured error rates only when its sample is large enough.",
        default: || json!(true),
        check: |v| bool_value(v),
    },
    Key {
        key: "community.wallets.validate_every_days",
        about: "Wallet Forensics: days between scheduled validation passes.",
        default: || json!(7),
        check: |v| int_in(v, 1, 90),
    },
    Key {
        key: "community.wallets.validate_days",
        about: "Wallet Forensics: days of the tape a validation pass reads (the earlier half fits the pairwise model, the later half is measured).",
        default: || json!(28),
        check: |v| int_in(v, 8, 60),
    },
    Key {
        key: "community.wallets.drift_points",
        about: "Wallet Forensics: a drop in a behavioural link type's precision of this much (0.05 = 5 points), against its last measurement, raises an agenda item and asks for an early validation pass.",
        default: || json!(0.05),
        check: |v| num_in(v, 0.01, 0.5),
    },
    Key {
        key: "community.wallets.validation_max_age_days",
        about: "Wallet Forensics: a measured error rate older than this many days no longer counts toward showing behavioural links (they go back to being validated until a new pass measures them).",
        default: || json!(35),
        check: |v| int_in(v, 7, 365),
    },
    Key {
        key: "community.wallets.model",
        about: "Wallet Forensics: let the installed pairwise model order behavioural links (which are worth showing first). Off until the validation report says the model passed; it is never evidence on its own and never makes a link.",
        default: || json!(false),
        check: |v| bool_value(v),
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
        let mut s = Settings {
            values: KEYS
                .iter()
                .map(|k| (k.key.to_string(), (k.default)()))
                .collect(),
        };
        for (k, v) in OWN_DEFAULTS.get().into_iter().flatten() {
            s.values.insert(k.to_string(), v.clone());
        }
        s
    }

    pub fn get(&self, k: &str) -> &Value {
        self.values.get(k).unwrap_or(&Value::Null)
    }

    /// Tests: these settings with `k` set to `v`.
    #[cfg(test)]
    pub(crate) fn with(mut self, k: &str, v: Value) -> Self {
        self.values.insert(k.to_string(), v);
        self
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

/// This process's own defaults for some keys (an own copy's, set once at
/// start: `community::from_env`). A value the owner stored still wins; one a
/// migration seeded doesn't ([`seeded`]).
static OWN_DEFAULTS: std::sync::OnceLock<Vec<(&'static str, Value)>> = std::sync::OnceLock::new();

pub(crate) fn own_defaults(v: &[(&'static str, Value)]) {
    debug_assert!(v.iter().all(|(k, v)| validate(k, v).is_ok()));
    let _ = OWN_DEFAULTS.set(v.to_vec());
}

/// Whether a stored value is only a migration's copy of the default (its
/// `updated_by`), which this process's own default for the key replaces.
fn seeded(own: &[(&'static str, Value)], key: &str, updated_by: &str) -> bool {
    updated_by.starts_with("migration ") && own.iter().any(|(k, _)| *k == key)
}

/// Reads the settings. A stored value that no longer validates (say, after
/// a key's range changed) is ignored, with a warning, in favour of the default.
pub async fn load(pg: &PgPool) -> anyhow::Result<Settings> {
    let mut s = Settings::defaults();
    let own = OWN_DEFAULTS.get().map_or(&[][..], Vec::as_slice);
    for (k, v, _, by) in mb_store::mind::settings(pg).await? {
        if seeded(own, &k, &by) {
            continue;
        }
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
    fn an_own_default_replaces_a_seeded_value_only() {
        let own = [("community.wallets.on", json!(true))];
        assert!(seeded(&own, "community.wallets.on", "migration 9037"));
        assert!(!seeded(&own, "community.wallets.on", "owner"));
        assert!(!seeded(&own, "community.ask.mode", "migration 9037"));
        assert!(!seeded(&[], "community.wallets.on", "migration 9037"));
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

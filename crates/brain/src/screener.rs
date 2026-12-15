//! Phase 4 discovery and screening in the brain: the new-pool scout, the
//! screen pass (cheap rules first, then token info, holders and the Solana
//! LP check for pools still in the running), and what a screen leaves
//! behind: a screen row, a computed claim, and an agenda item when it passes.

use chrono::Utc;
use mb_perceive::Priority;
use mb_perceive::coingecko::{Fetched, NETWORK, parse};
use mb_service::screen;
use mb_store::mind::{self, NewCandidate, NewClaim};
use mb_store::universe as uni;
use mb_types::known;
use serde_json::{Value, json};

use crate::universe::Ctx;

/// Pools screened per pass, at most. Each one that survives the cheap rules
/// costs up to two CoinGecko calls (info, holders) and two Solana calls.
const PER_PASS: i64 = 4;
/// Screens of tracked pools are refreshed after this long.
const RESCREEN_S: i64 = 6 * 3600;
/// How long a passing candidate stays on the agenda.
const AGENDA_TTL_S: i64 = 2 * 3600;

fn plain(m: &str) -> bool {
    m == known::WSOL.to_string()
        || m == known::USDC.to_string()
        || m == "Es9vMFrzaCERmJfrF4H2FYD4KCoNkY11McCe8BenwNYB"
}

/// The token a pool trades (not SOL or a stablecoin).
pub fn traded(base: &str, quote: &str) -> Option<String> {
    if !plain(base) {
        Some(base.to_string())
    } else if !plain(quote) {
        Some(quote.to_string())
    } else {
        None
    }
}

/// Whether a discovered pool is one System 1 can trade: PumpSwap against SOL.
fn tradeable(r: &parse::PoolRow) -> bool {
    let wsol = known::WSOL.to_string();
    r.dex.as_deref() == Some("pumpswap") && (r.quote_mint == wsol || r.base_mint == wsol)
}

/// Candidates from discovery responses: tradeable pools, each citing the
/// row that found it.
pub fn candidates_from(fetched: &[(&Fetched, &[parse::PoolRow], &str)]) -> Vec<NewCandidate> {
    let mut out = vec![];
    for (f, rows, tag) in fetched {
        for r in rows.iter().filter(|r| tradeable(r)) {
            let Some(mint) = traded(&r.base_mint, &r.quote_mint) else {
                continue;
            };
            out.push(NewCandidate {
                pool: r.address.clone(),
                mint,
                found_by: tag.to_string(),
                evidence: json!([{
                    "hash": mb_contracts::hex32::encode(&f.evidence),
                    "index": r.index,
                }]),
            });
        }
    }
    out
}

impl Ctx {
    /// Records discovery's tradeable pools as candidates (refresh calls it).
    pub(crate) async fn note_candidates(&self, fetched: &[(&Fetched, &[parse::PoolRow], &str)]) {
        let c = candidates_from(fetched);
        match mind::add_candidates(&self.store.pg, &c).await {
            Ok(n) if n > 0 => tracing::info!(new = n, "candidates found"),
            Ok(_) => {}
            Err(e) => tracing::warn!(error = %e, "recording candidates failed"),
        }
    }

    /// The new-pool scout: Solana's newest pools every couple of minutes.
    /// New tradeable pools are stored (cold) and become candidates.
    pub async fn scout(&self) -> anyhow::Result<()> {
        let path = format!("/onchain/networks/{NETWORK}/new_pools");
        let q = [("include", "base_token,quote_token,dex".to_string())];
        let Some(f) = self
            .get(
                "/onchain/networks/{n}/new_pools",
                path,
                &q,
                Priority::Discovery,
            )
            .await
        else {
            return Ok(());
        };
        let rows: Vec<parse::PoolRow> = parse::pools(&f.json)
            .into_iter()
            .filter(tradeable)
            .collect();
        if rows.is_empty() {
            return Ok(());
        }
        let mut tokens = vec![];
        let mut pools = vec![];
        for r in &rows {
            for t in [&r.base, &r.quote].into_iter().flatten() {
                tokens.push(uni::TokenUpsert {
                    mint: t.address.clone(),
                    symbol: t.symbol.clone(),
                    name: t.name.clone(),
                    decimals: t.decimals,
                    coingecko_id: t.coingecko_id.clone(),
                    image_url: t.image_url.clone(),
                });
            }
            pools.push(uni::PoolUpsert {
                address: r.address.clone(),
                dex: r.dex.clone(),
                name: r.name.clone(),
                base_mint: r.base_mint.clone(),
                quote_mint: r.quote_mint.clone(),
                created_at: r.created_at,
                reserve_usd: r.stats.reserve_usd,
                volume_h24_usd: Some(r.stats.h24.volume_usd),
                tx_h1: Some((r.stats.h1.buys + r.stats.h1.sells) as i32),
            });
        }
        uni::upsert_tokens(&self.store.pg, &tokens).await?;
        uni::upsert_pools(&self.store.pg, &pools).await?;
        uni::add_sources(
            &self.store.pg,
            &rows
                .iter()
                .map(|r| (r.address.clone(), vec!["new".to_string()]))
                .collect::<Vec<_>>(),
        )
        .await?;
        self.note_candidates(&[(&f, &rows, "new_pool_scout")]).await;
        Ok(())
    }

    /// One screen pass over candidates waiting for a screen.
    pub async fn screen_pass(&self) -> anyhow::Result<()> {
        let settings = mb_service::settings::load(&self.store.pg).await?;
        let cfg = settings.screen();
        cfg.compile()?;
        let todo = mind::to_screen(&self.store.pg, &["hot", "warm"], RESCREEN_S, PER_PASS).await?;
        for (pool, mint) in todo {
            if let Err(e) = self.screen_one(&cfg, &pool, &mint).await {
                tracing::warn!(pool, error = %e, "screen failed");
            }
        }
        Ok(())
    }

    async fn screen_one(&self, cfg: &screen::Config, pool: &str, mint: &str) -> anyhow::Result<()> {
        let pg = &self.store.pg;
        let inputs = mind::screen_inputs(pg, pool, mint).await?;
        let cheap = screen::facts(pool, &inputs, None, None, Utc::now());
        let cheap_fail = screen::cheap_failures(cfg, &cheap)?;
        if cheap_fail == ["age"] {
            // Too young to judge yet: screened again on a later pass.
            return Ok(());
        }
        let mut lp = None;
        let mut sell = None;
        if cheap_fail.is_empty() {
            // Worth spending on: token facts (fresh enough, or fetched now)
            // and the LP check.
            let (info_at, holders_at) = mind::token_fetched(pg, mint).await?;
            let stale = |t: Option<chrono::DateTime<Utc>>, s: i64| {
                t.is_none_or(|t| (Utc::now() - t).num_seconds() > s)
            };
            let mut fetched = false;
            if stale(info_at, 6 * 3600) {
                if !self.fetch_info(mint, Priority::Discovery).await? {
                    return Ok(()); // over budget: try again later
                }
                fetched = true;
            }
            if stale(holders_at, 3600) {
                if !self.fetch_holders(mint, Priority::Discovery).await? {
                    return Ok(());
                }
                fetched = true;
            }
            if inputs.dex.as_deref() == Some("pumpswap") {
                lp = self.lp_check(pool).await;
            }
            sell = self.sell_check(mint).await;
            if fetched {
                // The recorder writes the new rows; give it a moment.
                tokio::time::sleep(std::time::Duration::from_secs(3)).await;
            }
        }
        let inputs = mind::screen_inputs(pg, pool, mint).await?;
        let mut facts = screen::facts(pool, &inputs, lp.as_ref(), sell.as_ref(), Utc::now());
        if self.rpc.is_none() {
            // No Solana RPC: the LP and mint checks couldn't run. Say so in
            // the screen rather than fail the pool for it silently.
            screen::without_solana(&mut facts);
        }
        let (pass, verdicts) = screen::evaluate(cfg, &facts)?;
        let hash = cfg.hash();
        let id = mind::insert_screen(
            pg,
            pool,
            mint,
            &hash,
            pass,
            &serde_json::to_value(&verdicts)?,
            &serde_json::to_value(&facts)?,
        )
        .await?;
        mind::mark_screened(pg, pool).await?;
        let failed: Vec<&str> = verdicts
            .iter()
            .filter(|v| !v.pass)
            .map(|v| v.rule.as_str())
            .collect();
        let mut evidence: Vec<Value> = facts.values().flat_map(|f| f.evidence.clone()).collect();
        evidence.sort_by_key(|v| v.to_string());
        evidence.dedup();
        if !evidence.is_empty() {
            mind::insert_claim(
                pg,
                &NewClaim {
                    subject: format!("pool:{pool}"),
                    key: "screen".into(),
                    kind: "computed".into(),
                    value: json!({
                        "pass": pass,
                        "config": hash,
                        "failed": failed,
                        "screen_id": id,
                    }),
                    valid_from: Utc::now(),
                    valid_to: None,
                    confidence: 1.0,
                    evidence: Value::Array(evidence.clone()),
                    author: "brain".into(),
                    session: None,
                    model: None,
                    source: "screen".into(),
                },
            )
            .await?;
        }
        tracing::info!(pool, pass, failed = ?failed, "screened");
        if pass {
            let reserve = facts.get("reserve_usd").map(|f| f.value).unwrap_or(0.0);
            let tx = inputs.tx_h1.unwrap_or(0) as f64;
            let age = facts.get("pool_age_h").map(|f| f.value).unwrap_or(f64::NAN);
            mind::agenda_put(
                pg,
                &format!("pool:{pool}"),
                "candidate",
                &format!(
                    "passed screening ({hash}): ${:.0} reserve, {:.0} trades in the last hour, {:.1} h old",
                    reserve, tx, age
                ),
                candidate_score(reserve, tx),
                &json!([{ "screen": id }]),
                AGENDA_TTL_S,
            )
            .await?;
        }
        Ok(())
    }

    /// PumpSwap LP check: reads the pool account for its LP mint, then the
    /// mint's supply. Both responses are stored as evidence.
    async fn lp_check(&self, pool: &str) -> Option<screen::LpCheck> {
        let rpc = self.rpc.as_ref()?;
        let key: mb_types::Pubkey = pool.parse().ok()?;
        let acct = rpc.multiple_accounts_raw(&[key]).await.ok()?;
        let (_, accts) = mb_perceive::solana::rpc::parse_multiple_accounts(&acct.result);
        let data = accts.into_iter().next().flatten()?.data;
        let p = mb_perceive::solana::pumpswap::decode_pool(&data)?;
        let h1 = self
            .rpc_evidence("getMultipleAccounts", json!([[pool]]), &acct)
            .await?;
        let lp_mint = p.lp_mint.to_string();
        let sup = rpc
            .call_raw("getTokenSupply", json!([lp_mint]))
            .await
            .ok()?;
        let amount: f64 = sup.result["value"]["amount"].as_str()?.parse().ok()?;
        let h2 = self
            .rpc_evidence("getTokenSupply", json!([lp_mint]), &sup)
            .await?;
        Some(screen::LpCheck {
            outstanding: amount,
            evidence: vec![
                json!({ "hash": h1, "path": "/result/value/0" }),
                json!({ "hash": h2, "path": "/result/value/amount" }),
            ],
        })
    }

    /// Reads the token's mint (jsonParsed) for what can stop a sale. The
    /// response is stored as evidence.
    async fn sell_check(&self, mint: &str) -> Option<screen::SellCheck> {
        let rpc = self.rpc.as_ref()?;
        let params = json!([mint, {"encoding": "jsonParsed"}]);
        let r = rpc.call_raw("getAccountInfo", params.clone()).await.ok()?;
        let blockers = screen::sell_blockers(&r.result["value"])?;
        let h = self.rpc_evidence("getAccountInfo", params, &r).await?;
        Some(screen::SellCheck {
            blockers,
            evidence: vec![json!({ "hash": h, "path": "/result/value" })],
        })
    }

    async fn rpc_evidence(
        &self,
        endpoint: &str,
        params: Value,
        r: &mb_perceive::solana::rpc::RawResponse,
    ) -> Option<String> {
        let hash = self
            .store
            .evidence
            .put(mb_store::NewEvidence {
                source: "solana_rpc",
                endpoint,
                params: json!({ "params": params }),
                status: 200,
                fetched_at: Utc::now(),
                latency_ms: Some(r.latency_ms as i32),
                items: 1,
                bytes: &r.bytes,
            })
            .await
            .ok()?;
        Some(mb_contracts::hex32::encode(&hash))
    }
}

/// How much a passing candidate deserves a look: activity and depth, on log
/// scales so neither swamps the other.
pub fn candidate_score(reserve_usd: f64, tx_h1: f64) -> f64 {
    (1.0 + tx_h1.max(0.0)).ln() + (1.0 + reserve_usd.max(0.0) / 1000.0).ln()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn traded_token_is_the_side_that_isnt_sol() {
        let sol = known::WSOL.to_string();
        assert_eq!(traded("Tok", &sol).as_deref(), Some("Tok"));
        assert_eq!(traded(&sol, "Tok").as_deref(), Some("Tok"));
        assert_eq!(traded(&sol, &known::USDC.to_string()), None);
    }

    #[test]
    fn only_tradeable_pools_become_candidates_with_their_row() {
        let sol = known::WSOL.to_string();
        let row = |addr: &str, dex: &str, base: &str, quote: &str, index: u32| parse::PoolRow {
            index,
            address: addr.into(),
            name: None,
            dex: Some(dex.into()),
            base_mint: base.into(),
            quote_mint: quote.into(),
            created_at: None,
            stats: Default::default(),
            base: None,
            quote: None,
            locked_liquidity_pct: None,
        };
        let rows = vec![
            row("a", "pumpswap", "TokA", &sol, 0),
            row("b", "raydium", "TokB", &sol, 1),
            row("c", "pumpswap", &sol, "TokC", 2),
            row("d", "pumpswap", "TokD", "USDCish", 3),
        ];
        let f = Fetched {
            json: Value::Null,
            evidence: [9; 32],
            received_at: 0,
            latency_ms: 0,
            status: 200,
            bytes: 0,
        };
        let c = candidates_from(&[(&f, &rows, "new_pool_scout")]);
        let got: Vec<(&str, &str)> = c
            .iter()
            .map(|c| (c.pool.as_str(), c.mint.as_str()))
            .collect();
        assert_eq!(got, vec![("a", "TokA"), ("c", "TokC")]);
        assert_eq!(c[1].evidence[0]["index"], 2);
        assert_eq!(c[0].found_by, "new_pool_scout");
    }

    #[test]
    fn busier_and_deeper_pools_score_higher() {
        assert!(candidate_score(50_000.0, 900.0) > candidate_score(50_000.0, 90.0));
        assert!(candidate_score(500_000.0, 90.0) > candidate_score(50_000.0, 90.0));
        assert!(candidate_score(0.0, 0.0) == 0.0);
    }
}

/// The screen pass against a test database (`MB_TEST_DATABASE_URL`; skipped
/// without one), and the LP check against the fake Solana node. Each run
/// uses fresh pool and mint names, so runs never see each other's rows.
#[cfg(test)]
mod db_tests {
    use chrono::Utc;
    use mb_fakes::{FakeSolana, fixtures as fx};
    use mb_service::screen;
    use mb_store::mind;
    use serde_json::{Value, json};

    use super::candidate_score;

    use crate::test_env::env;

    fn fresh(tag: &str) -> String {
        format!("{tag}{}", Utc::now().timestamp_nanos_opt().unwrap())
    }

    /// A Raydium pool (no LP check) with fresh token facts: $80k reserve,
    /// 40 trades in the last hour, 3 h old, authorities revoked, GT score
    /// 45, and `others` as the top holders besides the pool.
    async fn seed(pg: &sqlx::PgPool, pool: &str, mint: &str, others: &[f64]) {
        let ev = vec![7u8; 32];
        let q = |sql: &'static str| sqlx::query(sql);
        q("INSERT INTO tokens (mint, info_at, holders_at) VALUES ($1, now(), now())")
            .bind(mint)
            .execute(pg)
            .await
            .unwrap();
        q("INSERT INTO pools (address, dex, base_mint, quote_mint, created_at, reserve_usd, tx_h1, tier)
           VALUES ($1, 'raydium', $2, $3, now() - interval '3 hours', 80000, 40, 'warm')")
        .bind(pool)
        .bind(mint)
        .bind(mb_types::known::WSOL.to_string())
        .execute(pg)
        .await
        .unwrap();
        q(
            "INSERT INTO pool_stats (pool, event_time, available_at, reserve_usd, evidence)
           VALUES ($1, now(), now(), 80000, $2)",
        )
        .bind(pool)
        .bind(&ev)
        .execute(pg)
        .await
        .unwrap();
        q(
            "INSERT INTO token_info (mint, event_time, available_at, gt_score, top10_pct,
             mint_authority, freeze_authority, evidence)
           VALUES ($1, now(), now(), 45, 90, false, false, $2)",
        )
        .bind(mint)
        .bind(&ev)
        .execute(pg)
        .await
        .unwrap();
        let mut top = vec![json!({ "address": pool, "label": "LP", "pct": 60.0 })];
        for (i, p) in others.iter().enumerate() {
            top.push(json!({ "address": format!("holder{i}"), "pct": p }));
        }
        q("INSERT INTO holders (mint, event_time, available_at, top, evidence) VALUES ($1, now(), now(), $2, $3)")
            .bind(mint)
            .bind(Value::Array(top))
            .bind(&ev)
            .execute(pg)
            .await
            .unwrap();
        q("INSERT INTO candidates (pool, mint, found_by) VALUES ($1, $2, '{test}')")
            .bind(pool)
            .bind(mint)
            .execute(pg)
            .await
            .unwrap();
    }

    async fn latest_screen(pg: &sqlx::PgPool, pool: &str) -> (i64, bool) {
        sqlx::query_as("SELECT id, pass FROM screens WHERE pool = $1 ORDER BY id DESC LIMIT 1")
            .bind(pool)
            .fetch_one(pg)
            .await
            .unwrap()
    }

    async fn agenda(pg: &sqlx::PgPool, pool: &str) -> Vec<(String, f64, String, Value)> {
        sqlx::query_as("SELECT kind, score, reason, evidence FROM agenda WHERE subject = $1")
            .bind(format!("pool:{pool}"))
            .fetch_all(pg)
            .await
            .unwrap()
    }

    async fn screen_claim(pg: &sqlx::PgPool, pool: &str) -> Value {
        let c = mind::claims_as_of(pg, &format!("pool:{pool}"), Some("screen"), Utc::now())
            .await
            .unwrap();
        assert_eq!(c.len(), 1, "one screen claim");
        assert_eq!(c[0].kind, "computed");
        assert_eq!(c[0].author, "brain");
        c[0].value.clone()
    }

    #[tokio::test]
    async fn a_passing_screen_leaves_a_screen_a_claim_and_an_agenda_item() {
        let Some(e) = env(None).await else { return };
        let pg = &e.ctx.store.pg;
        let (pool, mint) = (fresh("PassPool"), fresh("PassMint"));
        seed(pg, &pool, &mint, &[4.0, 3.0]).await;
        let cfg = screen::Config::default();
        e.ctx.screen_one(&cfg, &pool, &mint).await.unwrap();

        let (id, pass) = latest_screen(pg, &pool).await;
        assert!(pass);
        let claim = screen_claim(pg, &pool).await;
        assert_eq!(claim["pass"], true);
        assert_eq!(claim["screen_id"], id);
        assert_eq!(claim["config"], cfg.hash());
        assert_eq!(claim["failed"], json!([]));

        let a = agenda(pg, &pool).await;
        assert_eq!(a.len(), 1);
        let (kind, score, reason, evidence) = &a[0];
        assert_eq!(kind, "candidate");
        assert_eq!(*score, candidate_score(80_000.0, 40.0));
        assert!(
            reason.starts_with("passed screening") && reason.contains("$80000 reserve"),
            "{reason}"
        );
        assert_eq!(evidence, &json!([{ "screen": id }]));

        let screened: (Option<chrono::DateTime<Utc>>,) =
            sqlx::query_as("SELECT screened_at FROM candidates WHERE pool = $1")
                .bind(&pool)
                .fetch_one(pg)
                .await
                .unwrap();
        assert!(screened.0.is_some(), "the candidate is marked screened");
    }

    #[tokio::test]
    async fn a_failing_screen_names_its_rule_and_puts_nothing_on_the_agenda() {
        let Some(e) = env(None).await else { return };
        let pg = &e.ctx.store.pg;
        let (pool, mint) = (fresh("FailPool"), fresh("FailMint"));
        // 30% + 25%: the top holders besides the pool hold over 50%.
        seed(pg, &pool, &mint, &[30.0, 25.0]).await;
        e.ctx
            .screen_one(&screen::Config::default(), &pool, &mint)
            .await
            .unwrap();
        let (_, pass) = latest_screen(pg, &pool).await;
        assert!(!pass);
        let claim = screen_claim(pg, &pool).await;
        assert_eq!(claim["failed"], json!(["holders"]));
        assert!(agenda(pg, &pool).await.is_empty());
    }

    /// A brain without a Solana RPC key (the test env has none) screens a
    /// PumpSwap pool: it doesn't pass, and the screen says the LP rule
    /// needs a Solana RPC key rather than that the pool's LP is withdrawable.
    #[tokio::test]
    async fn without_solana_a_pumpswap_screen_says_it_needs_a_solana_key() {
        let Some(e) = env(None).await else { return };
        assert!(e.ctx.rpc.is_none());
        let pg = &e.ctx.store.pg;
        let (pool, mint) = (fresh("NoSolPool"), fresh("NoSolMint"));
        seed(pg, &pool, &mint, &[4.0, 3.0]).await;
        sqlx::query("UPDATE pools SET dex = 'pumpswap' WHERE address = $1")
            .bind(&pool)
            .execute(pg)
            .await
            .unwrap();
        e.ctx
            .screen_one(&screen::Config::default(), &pool, &mint)
            .await
            .unwrap();
        let (id, pass) = latest_screen(pg, &pool).await;
        assert!(!pass);
        let (rules, facts): (Value, Value) =
            sqlx::query_as("SELECT rules, facts FROM screens WHERE id = $1")
                .bind(id)
                .fetch_one(pg)
                .await
                .unwrap();
        let lp = rules
            .as_array()
            .unwrap()
            .iter()
            .find(|r| r["rule"] == "lp_burned")
            .unwrap();
        assert_eq!(lp["pass"], false);
        assert_eq!(
            lp["reason"],
            "not checked: needs a Solana RPC key: set HELIUS_API_KEY"
        );
        assert_eq!(
            facts["lp_outstanding"]["missing"],
            "needs a Solana RPC key: set HELIUS_API_KEY"
        );
        assert_eq!(
            screen_claim(pg, &pool).await["failed"],
            json!(["lp_burned"])
        );
    }

    #[tokio::test]
    async fn the_lp_check_reads_the_pool_and_its_lp_supply_with_evidence() {
        let node = FakeSolana::start();
        node.set_account(fx::POOL, fx::PUMPSWAP_PROGRAM, fx::pool_account());
        let Some(e) = env(Some(node.url.clone())).await else {
            return;
        };
        let lp = mb_perceive::solana::pumpswap::decode_pool(&fx::pool_account())
            .unwrap()
            .lp_mint
            .to_string();

        node.set_token_supply(&lp, 0);
        let burned = e.ctx.lp_check(fx::POOL).await.expect("an LP check");
        assert_eq!(burned.outstanding, 0.0);
        assert_eq!(burned.evidence.len(), 2);
        assert_eq!(burned.evidence[0]["path"], "/result/value/0");
        assert_eq!(burned.evidence[1]["path"], "/result/value/amount");
        for ev in &burned.evidence {
            let h = ev["hash"].as_str().unwrap();
            assert_eq!(h.len(), 64, "an evidence hash: {h}");
        }

        node.set_token_supply(&lp, 5_000_000);
        let open = e.ctx.lp_check(fx::POOL).await.expect("an LP check");
        assert_eq!(open.outstanding, 5_000_000.0);

        // No pool account: no check (the rule then fails as unknown).
        assert!(
            e.ctx
                .lp_check("11111111111111111111111111111111")
                .await
                .is_none()
        );
    }
}

//! The community edition's tables against a real database, each test in a
//! database of its own (created from `MB_TEST_DATABASE_URL`'s server and
//! dropped after): the fork's migration 9000 doesn't stop an upstream
//! migration numbered below it (0076) from applying later; one open round at
//! a time; a nonce is used once and not after it expires; a vote can't land
//! after the close, nor slip in while the close tallies. Runs only when
//! `MB_TEST_DATABASE_URL` is set.

use chrono::{Duration, TimeZone, Utc};
use mb_store::community as c;
use serde_json::json;
use sqlx::Connection;

/// A database of its own on the test server, dropped when this goes away.
struct Db {
    admin: String,
    name: String,
    url: String,
}

impl Db {
    async fn new() -> Option<Db> {
        let base = std::env::var("MB_TEST_DATABASE_URL").ok()?;
        let n: u64 = rand::random();
        let name = format!("mb_pcs_{n:x}");
        let (head, _) = base.rsplit_once('/').expect("a database URL");
        let admin = format!("{head}/postgres");
        let mut conn = sqlx::PgConnection::connect(&admin).await.unwrap();
        sqlx::query(sqlx::AssertSqlSafe(format!("CREATE DATABASE {name}")))
            .execute(&mut conn)
            .await
            .unwrap();
        Some(Db {
            url: format!("{head}/{name}"),
            admin,
            name,
        })
    }
}

impl Drop for Db {
    fn drop(&mut self) {
        let (admin, name) = (self.admin.clone(), self.name.clone());
        let _ = std::thread::spawn(move || {
            let rt = tokio::runtime::Builder::new_current_thread()
                .enable_all()
                .build()
                .unwrap();
            rt.block_on(async {
                if let Ok(mut conn) = sqlx::PgConnection::connect(&admin).await {
                    let _ = sqlx::query(sqlx::AssertSqlSafe(format!(
                        "DROP DATABASE IF EXISTS {name} WITH (FORCE)"
                    )))
                    .execute(&mut conn)
                    .await;
                }
            })
        })
        .join();
    }
}

fn migrations_dir() -> std::path::PathBuf {
    std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../migrations")
}

/// The fork numbers its migrations 9000+. When upstream adds 0076 later
/// (the foresight branch does), a database that already has 9000 must still
/// get 0076: sqlx applies every migration it hasn't recorded, in order,
/// whatever the highest applied version is.
#[tokio::test]
async fn upstream_migration_after_9000_still_applies() {
    let Some(db) = Db::new().await else { return };
    let dir = tempfile::tempdir().unwrap();
    let mut names = vec![];
    for e in std::fs::read_dir(migrations_dir()).unwrap() {
        let p = e.unwrap().path();
        if p.extension().is_some_and(|x| x == "sql") {
            let name = p.file_name().unwrap().to_string_lossy().to_string();
            assert!(
                !name.starts_with("0076_upstream_probe"),
                "the probe name is taken"
            );
            std::fs::copy(&p, dir.path().join(&name)).unwrap();
            names.push(name);
        }
    }
    assert!(names.iter().any(|n| n.starts_with("9000_")), "{names:?}");
    let pool = sqlx::PgPool::connect(&db.url).await.unwrap();
    sqlx::migrate::Migrator::new(dir.path())
        .await
        .unwrap()
        .run(&pool)
        .await
        .unwrap();
    let max: i64 = sqlx::query_scalar("SELECT max(version) FROM _sqlx_migrations")
        .fetch_one(&pool)
        .await
        .unwrap();
    assert!(max >= 9000);
    let has_76: bool =
        sqlx::query_scalar("SELECT EXISTS (SELECT 1 FROM _sqlx_migrations WHERE version = 76)")
            .fetch_one(&pool)
            .await
            .unwrap();
    assert!(
        !has_76,
        "a 0076 already exists here: pick another probe number"
    );

    // Upstream adds 0076 after the fork's 9000 was applied.
    std::fs::write(
        dir.path().join("0076_upstream_probe.sql"),
        "CREATE TABLE upstream_probe_0076 (x integer);\n",
    )
    .unwrap();
    sqlx::migrate::Migrator::new(dir.path())
        .await
        .unwrap()
        .run(&pool)
        .await
        .unwrap();
    let probe: bool = sqlx::query_scalar(
        "SELECT EXISTS (SELECT 1 FROM information_schema.tables WHERE table_name = 'upstream_probe_0076')",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert!(probe, "0076 applied after 9000");
    let versions: Vec<i64> =
        sqlx::query_scalar("SELECT version FROM _sqlx_migrations WHERE success ORDER BY version")
            .fetch_all(&pool)
            .await
            .unwrap();
    assert!(versions.contains(&76) && versions.contains(&9000));
    pool.close().await;
}

/// Migrations below `version` in one folder, every migration in another.
fn split_migrations(version: i64) -> (tempfile::TempDir, tempfile::TempDir) {
    let (before, all) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    for e in std::fs::read_dir(migrations_dir()).unwrap() {
        let p = e.unwrap().path();
        if p.extension().is_none_or(|x| x != "sql") {
            continue;
        }
        let name = p.file_name().unwrap().to_string_lossy().to_string();
        let v: i64 = name.split('_').next().unwrap().parse().unwrap();
        std::fs::copy(&p, all.path().join(&name)).unwrap();
        if v < version {
            std::fs::copy(&p, before.path().join(&name)).unwrap();
        }
    }
    (before, all)
}

/// A database migrated up to (not including) 9036 holding one batch with
/// a community leaf for each of `refs`.
async fn before_9036_with_leaves(db: &Db, refs: &[&str]) -> (sqlx::PgPool, tempfile::TempDir) {
    let (before, all) = split_migrations(9036);
    let pool = sqlx::PgPool::connect(&db.url).await.unwrap();
    sqlx::migrate::Migrator::new(before.path())
        .await
        .unwrap()
        .run(&pool)
        .await
        .unwrap();
    let batch: i64 = sqlx::query_scalar(
        "INSERT INTO anchor_batches (root, count, ranges, memo, network)
         VALUES ($1, $2, '{}', 'mb-anchor/1 x', 'mainnet') RETURNING id",
    )
    .bind(vec![1u8; 32])
    .bind(refs.len() as i32)
    .fetch_one(&pool)
    .await
    .unwrap();
    for (pos, r) in refs.iter().enumerate() {
        sqlx::query(
            "INSERT INTO anchor_leaves (batch_id, network, pos, kind, ref, content, leaf)
             VALUES ($1, 'mainnet', $2, 'community', $3, $4, $5)",
        )
        .bind(batch)
        .bind(pos as i32)
        .bind(r)
        .bind(br#"{"creator":"FrTuFE2zkaNKokoZw7w9N9fbUaY4JthsN7UaUCV1zVz8"}"#.to_vec())
        .bind(vec![pos as u8; 32])
        .execute(&pool)
        .await
        .unwrap();
    }
    (pool, all)
}

/// Review F3/F4: decision A's shape is the only one a verdict leaf can
/// have, as a check: migration 9036 refuses to run over a database holding
/// a verdict leaf anchored before it (in the older shape, with the
/// creator's address), and applies nothing. A check's or a take's leaf
/// doesn't stop it.
#[tokio::test]
async fn migration_9036_refuses_a_verdict_leaf_anchored_before_it() {
    let Some(db) = Db::new().await else { return };
    let (pool, all) = before_9036_with_leaves(&db, &["screen.1", "verdict.7"]).await;
    let err = sqlx::migrate::Migrator::new(all.path())
        .await
        .unwrap()
        .run(&pool)
        .await
        .expect_err("a verdict leaf from before 9036 stops it");
    let msg = format!("{err:#}");
    assert!(
        msg.contains("1 verdict leaves") && msg.contains("creator's address"),
        "{msg}"
    );
    let applied: bool =
        sqlx::query_scalar("SELECT EXISTS (SELECT 1 FROM _sqlx_migrations WHERE version >= 9036)")
            .fetch_one(&pool)
            .await
            .unwrap();
    let levels: bool = sqlx::query_scalar(
        "SELECT EXISTS (SELECT 1 FROM information_schema.tables WHERE table_name = 'community_anchor_levels')",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert!(!applied && !levels, "nothing of 9036 is applied");
    pool.close().await;

    let Some(db) = Db::new().await else { return };
    let (pool, all) = before_9036_with_leaves(&db, &["screen.1", "take.2"]).await;
    sqlx::migrate::Migrator::new(all.path())
        .await
        .unwrap()
        .run(&pool)
        .await
        .unwrap();
    let applied: bool =
        sqlx::query_scalar("SELECT EXISTS (SELECT 1 FROM _sqlx_migrations WHERE version = 9036)")
            .fetch_one(&pool)
            .await
            .unwrap();
    assert!(applied);
    pool.close().await;
}

async fn migrated(db: &Db) -> (mb_store::Store, tempfile::TempDir) {
    let dir = tempfile::tempdir().unwrap();
    let s = mb_store::Store::connect(&db.url, dir.path()).await.unwrap();
    s.migrate().await.unwrap();
    (s, dir)
}

fn new_round(at: chrono::DateTime<Utc>) -> c::NewRound {
    c::NewRound {
        opens_at: at,
        closes_at: at + Duration::hours(6),
        opened_at: at,
        settings: json!({"round_hours": 6}),
        snapshot: c::NewSnapshot {
            network: "devnet".into(),
            mint: "Mint".into(),
            decimals: 6,
            slot: 1,
            at,
            total_weight: 10.0,
            stakers: 1,
            pools: json!([]),
        },
        weights: vec![c::WalletWeight {
            wallet: "W1".into(),
            weight: 10.0,
            stakes: json!([]),
        }],
        candidates: vec![],
    }
}

#[tokio::test]
async fn one_open_round_nonces_once_votes_until_close() {
    let Some(db) = Db::new().await else { return };
    let (s, _d) = migrated(&db).await;
    let t0 = Utc.with_ymd_and_hms(2026, 12, 16, 6, 0, 0).unwrap();
    let id = c::open_round(&s.pg, &new_round(t0)).await.unwrap().unwrap();
    assert_eq!(id, 1);
    assert!(
        c::open_round(&s.pg, &new_round(t0))
            .await
            .unwrap()
            .is_none(),
        "a second open round is refused"
    );
    assert_eq!(c::weight(&s.pg, id, "W1").await.unwrap(), 10.0);
    assert_eq!(c::weight(&s.pg, id, "nobody").await.unwrap(), 0.0);

    // Nonces: once, and not after expiry.
    c::insert_nonce(&s.pg, "n1", "W1", "msg", t0, t0 + Duration::minutes(10))
        .await
        .unwrap();
    assert!(
        !c::use_nonce(&s.pg, "n1", "W2", t0).await.unwrap(),
        "another wallet"
    );
    assert!(c::use_nonce(&s.pg, "n1", "W1", t0).await.unwrap());
    assert!(
        !c::use_nonce(&s.pg, "n1", "W1", t0).await.unwrap(),
        "reused"
    );
    c::insert_nonce(&s.pg, "n2", "W1", "msg", t0, t0 + Duration::minutes(10))
        .await
        .unwrap();
    assert!(
        !c::use_nonce(&s.pg, "n2", "W1", t0 + Duration::minutes(11))
            .await
            .unwrap(),
        "expired"
    );

    // A question candidate, a vote, then the close: no more votes.
    let q = c::NewQuestion {
        round_id: id,
        wallet: "W1".into(),
        text: "Which pools lost liquidity today?".into(),
        screened_by: "model:test".into(),
        call_id: None,
        created_at: t0,
    };
    let cid = c::insert_candidate_question(&s.pg, &q, "W1…W1", 1)
        .await
        .unwrap()
        .unwrap();
    assert!(
        c::insert_candidate_question(&s.pg, &q, "W1…W1", 1)
            .await
            .unwrap()
            .is_none(),
        "one question per round"
    );
    assert!(
        c::upsert_vote(&s.pg, id, "W1", cid, 10.0, t0)
            .await
            .unwrap()
    );
    let mut conn = s.pg.acquire().await.unwrap();
    let r = c::lock_open(&mut conn, id).await.unwrap().unwrap();
    assert_eq!(r.state, "open");
    let t = c::tally(&mut conn, id, &[]).await.unwrap();
    assert_eq!(t.len(), 1);
    assert_eq!((t[0].weight, t[0].voters), (10.0, 1));
    let t = c::tally(&mut conn, id, &["W1".to_string()]).await.unwrap();
    assert_eq!(
        (t[0].weight, t[0].voters),
        (0.0, 0),
        "an excluded wallet's vote"
    );
    let shown = c::candidates(&s.pg, id, false, &["W1".to_string()])
        .await
        .unwrap();
    assert_eq!(shown[0].vote_weight, 0.0);
    let closed = c::Closed {
        state: "researching".into(),
        closed_at: t0 + Duration::hours(6),
        tally: json!([]),
        quorum: json!({}),
        winner_candidate_id: Some(cid),
        research_kind: Some("winner".into()),
        research_agenda_id: None,
        research_state: "pending".into(),
        research_detail: None,
    };
    assert!(c::finish_close(&mut conn, id, &closed).await.unwrap());
    assert!(
        !c::finish_close(&mut conn, id, &closed).await.unwrap(),
        "closes once"
    );
    drop(conn);
    assert!(
        !c::upsert_vote(&s.pg, id, "W1", cid, 10.0, t0)
            .await
            .unwrap(),
        "no vote after the close"
    );
    // Research is claimed once.
    let now = t0 + Duration::hours(6);
    assert!(c::claim_research(&s.pg, id, now).await.unwrap().is_some());
    assert!(c::claim_research(&s.pg, id, now).await.unwrap().is_none());
    s.pg.close().await;
}

/// F8: a vote racing the close. While the close holds the round (FOR UPDATE)
/// and tallies, a vote waits; once the close commits, the vote is refused as
/// closed, so no vote is acknowledged that the tally didn't count. A vote
/// that commits first is in the tally.
#[tokio::test]
async fn a_vote_racing_the_close_is_counted_or_refused() {
    let Some(db) = Db::new().await else { return };
    let (s, _d) = migrated(&db).await;
    let t0 = Utc.with_ymd_and_hms(2026, 12, 16, 6, 0, 0).unwrap();
    let mut r = new_round(t0);
    r.weights.push(c::WalletWeight {
        wallet: "W2".into(),
        weight: 5.0,
        stakes: json!([]),
    });
    let id = c::open_round(&s.pg, &r).await.unwrap().unwrap();
    let q = c::NewQuestion {
        round_id: id,
        wallet: "W1".into(),
        text: "Which pools lost liquidity today?".into(),
        screened_by: "model:test".into(),
        call_id: None,
        created_at: t0,
    };
    let cid = c::insert_candidate_question(&s.pg, &q, "W1…W1", 1)
        .await
        .unwrap()
        .unwrap();
    // W1 votes before the close: counted.
    assert!(
        c::upsert_vote(&s.pg, id, "W1", cid, 10.0, t0)
            .await
            .unwrap()
    );

    // The close locks the round and tallies, as close_round does.
    let mut tx = s.pg.begin().await.unwrap();
    assert!(c::lock_open(&mut tx, id).await.unwrap().is_some());
    // W2 votes meanwhile: it must wait for the close.
    let pg = s.pg.clone();
    let late = tokio::spawn(async move { c::upsert_vote(&pg, id, "W2", cid, 5.0, t0).await });
    tokio::time::sleep(std::time::Duration::from_millis(300)).await;
    assert!(!late.is_finished(), "the vote waits for the close's lock");
    let t = c::tally(&mut tx, id, &[]).await.unwrap();
    assert_eq!(
        (t[0].weight, t[0].voters),
        (10.0, 1),
        "the tally the close records"
    );
    let closed = c::Closed {
        state: "researching".into(),
        closed_at: t0 + Duration::hours(6),
        tally: json!(t),
        quorum: json!({}),
        winner_candidate_id: Some(cid),
        research_kind: Some("winner".into()),
        research_agenda_id: None,
        research_state: "pending".into(),
        research_detail: None,
    };
    assert!(c::finish_close(&mut tx, id, &closed).await.unwrap());
    tx.commit().await.unwrap();
    // Then it is refused as closed, and nothing was stored for it.
    assert!(!late.await.unwrap().unwrap(), "refused: the round closed");
    assert_eq!(c::vote_of(&s.pg, id, "W2").await.unwrap(), None);
    assert_eq!(c::vote_of(&s.pg, id, "W1").await.unwrap(), Some(cid));
    s.pg.close().await;
}

/// Issuing sign-in requests: a wallet's expired ones and then the same
/// requester's oldest go first, never another requester's; the cap in all
/// counts only waiting ones and holds under concurrent issuers.
#[tokio::test]
async fn sign_in_requests_are_capped_per_wallet_and_in_all() {
    let Some(db) = Db::new().await else {
        return;
    };
    let dir = tempfile::tempdir().unwrap();
    let s = mb_store::Store::connect(&db.url, dir.path()).await.unwrap();
    s.migrate().await.unwrap();
    let t0 = Utc.with_ymd_and_hms(2026, 12, 19, 12, 0, 0).unwrap();
    let ten = Duration::minutes(10);
    let issue_by =
        |n: String, w: &'static str, by: &'static [u8], at: chrono::DateTime<Utc>, cap: i64| {
            let pg = s.pg.clone();
            async move {
                let r = c::NonceRequest {
                    nonce: &n,
                    wallet: w,
                    requester: by,
                    message: "m",
                    issued_at: at,
                    expires_at: at + ten,
                };
                c::issue_nonce(&pg, &r, 3, cap).await.unwrap()
            }
        };
    let issue = |n: String, w: &'static str, at: chrono::DateTime<Utc>, cap: i64| {
        issue_by(n, w, b"browser-1", at, cap)
    };
    let live = |w: &'static str| {
        let pg = s.pg.clone();
        async move {
            sqlx::query_scalar::<_, String>(
                "SELECT nonce FROM community_nonces WHERE wallet = $1 AND used_at IS NULL ORDER BY nonce",
            )
            .bind(w)
            .fetch_all(&pg)
            .await
            .unwrap()
        }
    };
    // An expired one, then four: the expired goes, then the oldest.
    assert!(issue("x0".into(), "W1", t0 - Duration::minutes(30), 100).await);
    for i in 1..=4 {
        assert!(issue(format!("x{i}"), "W1", t0 + Duration::seconds(i), 100).await);
    }
    assert_eq!(live("W1").await, ["x2", "x3", "x4"]);
    // Another requester's for the same wallet replace nothing of these, and
    // only its own oldest when it reaches its own limit.
    for i in 0..5 {
        assert!(
            issue_by(
                format!("y{i}"),
                "W1",
                b"browser-2",
                t0 + Duration::seconds(i),
                100
            )
            .await
        );
    }
    assert_eq!(
        live("W1").await,
        ["x2", "x3", "x4", "y2", "y3", "y4"],
        "the first requester's stay"
    );
    sqlx::query("DELETE FROM community_nonces WHERE nonce LIKE 'y%'")
        .execute(&s.pg)
        .await
        .unwrap();
    // A used one isn't replaced, and doesn't count in all.
    assert!(
        c::use_nonce(&s.pg, "x4", "W1", t0 + Duration::seconds(5))
            .await
            .unwrap()
    );
    assert!(issue("x5".into(), "W1", t0 + Duration::seconds(6), 100).await);
    assert_eq!(live("W1").await, ["x2", "x3", "x5"]);
    assert_eq!(
        c::live_nonces(&s.pg, t0 + Duration::seconds(6))
            .await
            .unwrap(),
        3
    );
    // Twenty issuers at once against a cap of 8 in all: exactly 5 more.
    let at = t0 + Duration::seconds(7);
    let mut tasks = vec![];
    for i in 0..20 {
        let w: &'static str = Box::leak(format!("C{i}").into_boxed_str());
        tasks.push(tokio::spawn(issue(format!("c{i}"), w, at, 8)));
    }
    let mut ok = 0;
    for t in tasks {
        ok += t.await.unwrap() as i32;
    }
    assert_eq!(ok, 5);
    assert_eq!(c::live_nonces(&s.pg, at).await.unwrap(), 8);
    // At the cap, a requester's newest still replaces its own oldest; one
    // with none waiting for the wallet waits.
    assert!(issue("x6".into(), "W1", at, 8).await);
    assert_eq!(live("W1").await, ["x3", "x5", "x6"]);
    assert!(!issue_by("z0".into(), "W1", b"browser-3", at, 8).await);
}

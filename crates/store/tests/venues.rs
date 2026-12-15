//! Venues and markets against a real database. Runs only when
//! `MB_TEST_DATABASE_URL` points at a disposable database.

use mb_store::Store;
use mb_store::venues as v;

async fn store() -> Option<(Store, tempfile::TempDir)> {
    let url = std::env::var("MB_TEST_DATABASE_URL").ok()?;
    let dir = tempfile::tempdir().unwrap();
    let s = Store::connect(&url, dir.path()).await.unwrap();
    s.migrate().await.unwrap();
    Some((s, dir))
}

#[tokio::test]
async fn a_tokens_pools_group_into_markets_with_their_venues() {
    let Some((s, _d)) = store().await else {
        return;
    };
    let n: u64 = rand::random();
    let mint = format!("mint{n:x}");
    let wsol = "So11111111111111111111111111111111111111112";
    let usdc = "EPjFWdd5AufqSSqeM2qN1xzybapC8G4wEGGkZwyTDt1v";
    for (addr, dex, quote, usd) in [
        (format!("p1{n:x}"), "pumpswap", wsol, 50_000.0),
        (format!("p2{n:x}"), "meteora-damm-v2", wsol, 20_000.0),
        (format!("p3{n:x}"), "raydium", usdc, 5_000.0),
    ] {
        sqlx::query(
            "INSERT INTO pools (address, dex, base_mint, quote_mint, reserve_usd) VALUES ($1, $2, $3, $4, $5)",
        )
        .bind(addr)
        .bind(dex)
        .bind(&mint)
        .bind(quote)
        .bind(usd)
        .execute(&s.pg)
        .await
        .unwrap();
    }
    let venues = v::venues(&s.pg).await.unwrap();
    let pump = venues.iter().find(|x| x.id == "pumpswap").unwrap();
    assert_eq!(pump.support, "exact");
    assert_eq!(pump.dexes, ["pumpswap"]);
    assert_eq!(
        venues.iter().find(|x| x.id == "jupiter").unwrap().support,
        "external"
    );

    let m = v::markets_of(&s.pg, &mint).await.unwrap();
    assert_eq!(m.len(), 2);
    assert_eq!(
        (m[0].quote_mint.as_str(), m[0].pools, m[0].modelled_pools),
        (wsol, 2, 1)
    );
    assert_eq!(m[0].reserve_usd, Some(70_000.0));
    assert_eq!(
        (m[1].quote_mint.as_str(), m[1].pools, m[1].modelled_pools),
        (usdc, 1, 0)
    );

    let p = v::pools_of(&s.pg, &mint).await.unwrap();
    assert_eq!(p.len(), 3);
    assert_eq!(p[0].venue.as_deref(), Some("pumpswap"));
    assert_eq!(p[1].venue, None, "Meteora isn't a venue yet");
    sqlx::query("DELETE FROM pools WHERE base_mint = $1")
        .bind(&mint)
        .execute(&s.pg)
        .await
        .unwrap();
}

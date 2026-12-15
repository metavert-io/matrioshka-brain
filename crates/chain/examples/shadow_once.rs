//! One shadow simulation against mainnet, by hand (nothing is signed or
//! sent): builds a one-leg PumpSwap buy or sell in `pool` and simulates it
//! as shadow mode does.
//!
//! ```text
//! HELIUS_API_KEY=<key> \
//!   cargo run -p mb-chain --example shadow_once -- <pool> <buy|sell> <amount> <payer> [lp,protocol,creator] [expected_out]
//! ```
//!
//! `amount`: lamports to spend (buy) or raw tokens to sell. `payer`: a
//! funded public address (the simulation's fee payer and a buy's owner).
//! About 5 RPC calls for a buy (one `simulateTransaction`), 8 for a sell.

use mb_chain::shadow::{PoolRef, Shadow};
use mb_chain::{Address, ChainRpc, pumpswap::PoolState};
use mb_contracts::exec::{FeeBps, Intent, Leg, Purpose, Route, Side, Stages, Venue};
use mb_types::InstrumentId;

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    let a: Vec<String> = std::env::args().skip(1).collect();
    anyhow::ensure!(
        a.len() >= 4,
        "usage: <pool> <buy|sell> <amount> <payer> [lp,protocol,creator] [expected_out]"
    );
    let key = std::env::var("HELIUS_API_KEY")?;
    let rpc = ChainRpc::new(
        &format!("https://mainnet.helius-rpc.com/?api-key={key}"),
        None,
    );
    let pool: Address = a[0].parse().map_err(|_| anyhow::anyhow!("pool"))?;
    let side = if a[1] == "buy" { Side::Buy } else { Side::Sell };
    let amount: u64 = a[2].parse()?;
    let payer: Address = a[3].parse().map_err(|_| anyhow::anyhow!("payer"))?;
    let f: Vec<u16> = a
        .get(4)
        .map_or("20,5,0", |s| s.as_str())
        .split(',')
        .map(|x| x.parse())
        .collect::<Result<_, _>>()?;
    let fees = FeeBps {
        lp: f[0],
        protocol: f[1],
        creator: f[2],
    };
    let acct = rpc.accounts(&[pool]).await?;
    let state = acct[0]
        .as_ref()
        .and_then(|(_, d)| PoolState::decode(d))
        .ok_or_else(|| anyhow::anyhow!("not a PumpSwap pool"))?;
    let (base, quote) = (
        mb_chain::pubkey(&state.base_mint),
        mb_chain::pubkey(&state.quote_mint),
    );
    let (mint_in, mint_out) = match side {
        Side::Buy => (quote, base),
        Side::Sell => (base, quote),
    };
    // Optional: what paper expected out (sets the slippage floor of a buy).
    let expected_out: u64 = a.get(5).map_or(Ok(1), |s| s.parse())?;
    let id = InstrumentId(1);
    let intent = Intent {
        id: 1,
        policy: "shadow_once".into(),
        policy_hash: [0; 32],
        instrument: id,
        asset: base,
        route: Route {
            purpose: if side == Side::Buy {
                Purpose::Enter
            } else {
                Purpose::Exit
            },
            legs: vec![Leg {
                venue: Venue::PumpSwap,
                pool: Some(id),
                quote: None,
                mint_in,
                mint_out,
                amount_in: amount,
                expected_out,
                expected_fees: 0,
            }],
        },
        side,
        position: 1,
        amount_in: amount,
        expected_out,
        expected_price: 0.0,
        reason: "shadow_once".into(),
        slot: 0,
        stages: Stages::default(),
        inputs: vec![],
    };
    let mut s = Shadow::new(rpc, payer);
    let r = s
        .run(
            &intent,
            PoolRef {
                address: pool,
                fees,
            },
            300,
        )
        .await;
    println!("{r:#?}");
    Ok(())
}

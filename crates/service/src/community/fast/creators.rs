//! Who created each graduate, and how their earlier graduates did.
//!
//! PumpSwap's `CreatePoolEvent` in the migration names the coin's creator
//! (`coin_creator`, the wallet pump.fun pays creator fees to). The trader
//! facts record it in `community_coin_creators` as each graduation arrives
//! and fill it in for older ones (`facts::creators`); the verdict reads it
//! from there.
//!
//! A creator's record is a fact about the coins the brain saw: how many
//! earlier graduates the creator had, and how many of those that had their
//! hour look were dead, dying or alive then (the viral definitions: kept
//! under 10% of their pool's SOL, 10–50%, half or more). Never a word about
//! who the creator is. The wallet is shortened wherever it is shown.

use chrono::{DateTime, Utc};
use mb_store::community_fast as store;
use serde_json::{Value, json};
use sqlx::PgPool;

use super::verdict::CREATOR_LIMIT;

/// From this many earlier graduates, a creator's wallet may be a launch
/// service (TM-57).
pub const SERVICE_GRADUATES: usize = 20;
use crate::community::ask::viral::short;

/// A creator's record before `before` (the graduate `pool` itself left
/// out), as the verdict carries it.
pub async fn record(
    pg: &PgPool,
    creator: Option<&str>,
    before: DateTime<Utc>,
    pool: &str,
) -> anyhow::Result<Value> {
    let Some(creator) = creator else {
        return Ok(json!({"known": false, "words": Value::Null}));
    };
    let rows = store::creator_graduates(pg, creator, before, pool, CREATOR_LIMIT).await?;
    let (mut dead, mut dying, mut alive) = (0, 0, 0);
    for r in &rows {
        let Some(sol) = r.sol_1h else { continue };
        if r.sol_start <= 0.0 {
            continue;
        }
        let kept = sol / r.sol_start;
        if kept < 0.1 {
            dead += 1;
        } else if kept < 0.5 {
            dying += 1;
        } else {
            alive += 1;
        }
    }
    let looked = dead + dying + alive;
    Ok(json!({
        "known": true,
        "wallet": short(creator),
        "earlier": rows.len(),
        "limit": CREATOR_LIMIT,
        "looked_1h": looked,
        "dead_1h": dead,
        "dying_1h": dying,
        "alive_1h": alive,
        "words": record_words(rows.len(), dead, dying, alive),
    }))
}

/// The record in one sentence (from [`SERVICE_GRADUATES`] earlier
/// graduates it says the wallet may be a launch service: TM-57).
pub fn record_words(earlier: usize, dead: usize, dying: usize, alive: usize) -> String {
    let looked = dead + dying + alive;
    let graduates = |n: usize| if n == 1 { "graduate" } else { "graduates" };
    if earlier == 0 {
        return "It is the first graduate the brain has seen from its creator.".into();
    }
    let head = if earlier >= SERVICE_GRADUATES {
        format!(
            "Its creator's wallet is named creator of {earlier} earlier graduates the brain saw (it may be a launch service, not one person)"
        )
    } else {
        format!(
            "The brain has seen {earlier} earlier {} from its creator",
            graduates(earlier)
        )
    };
    if looked == 0 {
        format!("{head}; none has had its hour look yet.")
    } else {
        format!(
            "{head}; of the {looked} it looked at an hour in, {dead} {} dead (under 10% of their pool's SOL left), {dying} dying and {alive} alive.",
            if dead == 1 { "was" } else { "were" }
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_wallet_behind_many_graduates_may_be_a_launch_service() {
        // TM-57: one key launching for many people isn't one person's history.
        assert_eq!(
            record_words(34, 30, 2, 1),
            "Its creator's wallet is named creator of 34 earlier graduates the brain saw (it may be a launch service, not one person); of the 33 it looked at an hour in, 30 were dead (under 10% of their pool's SOL left), 2 dying and 1 alive."
        );
        assert!(!record_words(19, 0, 0, 0).contains("launch service"));
    }

    #[test]
    fn a_record_reads_as_facts() {
        assert_eq!(
            record_words(0, 0, 0, 0),
            "It is the first graduate the brain has seen from its creator."
        );
        assert_eq!(
            record_words(2, 0, 0, 0),
            "The brain has seen 2 earlier graduates from its creator; none has had its hour look yet."
        );
        assert_eq!(
            record_words(6, 5, 1, 0),
            "The brain has seen 6 earlier graduates from its creator; of the 6 it looked at an hour in, 5 were dead (under 10% of their pool's SOL left), 1 dying and 0 alive."
        );
        let w = record_words(1, 1, 0, 0);
        assert!(
            w.contains("1 earlier graduate from") && w.contains("1 was dead"),
            "{w}"
        );
        for bad in ["scam", "rug", "avoid", "safe"] {
            assert!(!record_words(6, 5, 1, 0).to_lowercase().contains(bad));
        }
    }
}

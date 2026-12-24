//! A whole-life report as given (docs/ownership-2.md §7c): the stored one,
//! its links in the section's usual form, and coordination findings (with
//! the wallets only they name) left out for whoever may not see
//! coordination not yet validated.

use mb_store::community_forensics::{self as store, StoredLink};
use mb_store::community_forensics_life as life;
use serde_json::{Value, json};

use crate::community::forensics::model;
use crate::community::forensics::serve::{Gate, Miss, link_json, own_coin};
use crate::community::{Community, is_address};

/// What the section says when asked for anything else about the community's
/// own coin.
pub const OWN_COIN: &str = "The brain leaves MATRIOSHKA, the community's own coin, out of its picks, rankings and early-buyer maps. Wallet Forensics has its whole-life report instead.";

const NOT_READ: &str = "The brain hasn't read this coin's whole life. It does so for a few coins a day, six hours or more after they graduate: the ones holders ask for first, then the ones most wallets bought early.";
const OWN_NOT_READ: &str =
    "MATRIOSHKA's whole-life report is being made. Look again in a few minutes.";

pub async fn life(pg: &sqlx::PgPool, c: &Community, asked: &str, g: &Gate) -> Result<Value, Miss> {
    let asked = asked.trim();
    if !is_address(asked) {
        return Err(Miss::BadAddress);
    }
    let own = own_coin(c, pg, asked).await;
    let mint = if own {
        c.cfg.mint.clone()
    } else {
        store::coin(pg, asked)
            .await?
            .map_or_else(|| asked.to_string(), |i| i.mint)
    };
    let row = life::get(pg, &mint).await?;
    let Some((mut v, at)) = row.and_then(|r| Some((r.report?, r.built_at?))) else {
        return Err(Miss::NotFound(crate::community::site::tok(if own {
            OWN_NOT_READ
        } else {
            NOT_READ
        })));
    };
    v["built_at"] = json!(at);
    v["own"] = json!(own);
    gate(&mut v, g);
    Ok(v)
}

/// What the caller may see of a stored report.
pub fn gate(v: &mut Value, g: &Gate) {
    let coordination = g.internal || g.unvalidated;
    if let Some(fs) = v["findings"].as_array_mut() {
        fs.retain(|f| coordination || f["channel"] != "coordination");
        for f in fs.iter_mut().filter(|f| f["channel"] == "coordination") {
            g.mark(f, false);
        }
    }
    if let Some(ws) = v["wallets"].as_array_mut() {
        ws.retain(|w| coordination || w["coordination_only"] != json!(true));
        for w in ws {
            if let Some(o) = w.as_object_mut() {
                o.remove("coordination_only");
            }
        }
    }
    let mint = v["mint"].as_str().unwrap_or("").to_string();
    if let Some(ls) = v["links"].as_array_mut() {
        for l in ls {
            let s = |k: &str| l[k].as_str().unwrap_or("").to_string();
            let kind = s("type");
            let txs = l["txs"].as_array().into_iter().flatten();
            let stored = StoredLink {
                a: s("a"),
                b: s("b"),
                channel: "ownership".into(),
                family: model::of(&kind).map_or("", |t| t.family).into(),
                strength: s("strength"),
                via: s("via"),
                coins: vec![mint.clone()],
                txs: txs.filter_map(|t| t.as_str().map(String::from)).collect(),
                evidence: vec![],
                facts: json!({"words": l["words"]}),
                kind,
            };
            *l = link_json(&stored, g, true);
        }
    }
}

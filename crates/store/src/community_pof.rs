//! Proof of Foresight, Phase 0: the reads behind publishing every leaf of
//! a batch (`GET /api/anchors/{batch}/leaves`, `community::pof`). Leaves are
//! append-only (migration 0075), so what this reads for a batch never
//! changes. Each batch's Merkle tree is stored once
//! (`community_anchor_levels`, migration 9036: when the anchoring job
//! writes the batch, [`keep_tree`], or the first time an older batch's
//! leaves are asked for, [`store_levels`]), and a page of leaves reads only
//! the slices of each level its paths need ([`slices_for`],
//! [`read_slices`], [`path_from`]): a request never rebuilds a tree, and
//! its work is bounded by its page's size.

use mb_anchor::{Hash, Side, Step};
use sqlx::PgPool;

/// One leaf as committed: its position, kind, ref, the exact bytes hashed
/// and its hash.
#[derive(Clone, Debug, PartialEq, Eq, sqlx::FromRow)]
pub struct LeafRow {
    pub pos: i32,
    pub kind: String,
    #[sqlx(rename = "ref")]
    pub reference: String,
    pub content: Vec<u8>,
    pub leaf: Vec<u8>,
}

/// The leaves of batch `id` at positions `offset .. offset + limit`, in
/// order.
pub async fn leaf_page(
    pg: &PgPool,
    id: i64,
    offset: i64,
    limit: i64,
) -> anyhow::Result<Vec<LeafRow>> {
    Ok(sqlx::query_as(
        "SELECT pos, kind, ref, content, leaf FROM anchor_leaves
         WHERE batch_id = $1 AND pos >= $2 ORDER BY pos LIMIT $3",
    )
    .bind(id)
    .bind(offset)
    .bind(limit)
    .fetch_all(pg)
    .await?)
}

/// Every level of the tree over `leaves`, from the leaves up to the root,
/// as `mb_anchor::root` builds it (an odd node moves up unchanged).
pub fn levels(leaves: &[Hash]) -> Vec<Vec<Hash>> {
    let mut out = vec![leaves.to_vec()];
    while out.last().is_some_and(|l| l.len() > 1) {
        let next = out
            .last()
            .expect("a level")
            .chunks(2)
            .map(|c| {
                if c.len() == 2 {
                    mb_anchor::node(&c[0], &c[1])
                } else {
                    c[0]
                }
            })
            .collect();
        out.push(next);
    }
    out
}

/// How many nodes each level of the tree over `n` leaves has, the leaves
/// first and the root last (none for no leaves).
pub fn level_lens(n: usize) -> Vec<usize> {
    if n == 0 {
        return vec![];
    }
    let mut out = vec![n];
    while let Some(&l) = out.last().filter(|l| **l > 1) {
        out.push(l.div_ceil(2));
    }
    out
}

/// The nodes the paths of leaves `from .. to` (of `n`) read: per level
/// below the root, `(level, first, last)` inclusive. At most
/// `2 · (to − from) + 3` a level in all, so a page's work is bounded by its
/// size, whatever the batch's.
pub fn slices_for(n: usize, from: usize, to: usize) -> Vec<(usize, usize, usize)> {
    let lens = level_lens(n);
    let to = to.min(n);
    if from >= to {
        return vec![];
    }
    let mut out = vec![];
    for (k, len) in lens.iter().enumerate().take(lens.len().saturating_sub(1)) {
        let first = (from >> k) & !1;
        let last = (((to - 1) >> k) | 1).min(len - 1);
        if first <= last {
            out.push((k, first, last));
        }
    }
    out
}

/// Leaf `index`'s path to the root (the same steps as `mb_anchor::path`)
/// from the slices read for its page (`(level, first, hashes)`, as
/// [`slices_for`] names them); `None` if a node it needs isn't in them.
pub fn path_from(
    lens: &[usize],
    slices: &[(usize, usize, Vec<Hash>)],
    index: usize,
) -> Option<Vec<Step>> {
    let mut steps = vec![];
    for (k, len) in lens.iter().enumerate().take(lens.len().saturating_sub(1)) {
        let j = index >> k;
        let sib = j ^ 1;
        if sib >= *len {
            // The odd node at the end moves up unchanged.
            continue;
        }
        let (_, first, hashes) = slices.iter().find(|(l, _, _)| *l == k)?;
        let h = hashes.get(sib.checked_sub(*first)?)?;
        steps.push(Step {
            side: if sib < j { Side::Left } else { Side::Right },
            hash: mb_anchor::hex(h),
        });
    }
    Some(steps)
}

/// Whether batch `id`'s tree is stored.
pub async fn levels_stored(pg: &PgPool, id: i64) -> anyhow::Result<bool> {
    Ok(sqlx::query_scalar(
        "SELECT EXISTS (SELECT 1 FROM community_anchor_levels WHERE batch_id = $1)",
    )
    .bind(id)
    .fetch_one(pg)
    .await?)
}

/// Stores batch `id`'s tree, once: built from its leaves and refused unless
/// it rebuilds the batch's root over its count. False when it was stored
/// already (or the batch has no leaves, or doesn't exist).
pub async fn store_levels(pg: &PgPool, id: i64) -> anyhow::Result<bool> {
    let Some((root, count)): Option<(Vec<u8>, i32)> =
        sqlx::query_as("SELECT root, count FROM anchor_batches WHERE id = $1")
            .bind(id)
            .fetch_optional(pg)
            .await?
    else {
        return Ok(false);
    };
    if levels_stored(pg, id).await? {
        return Ok(false);
    }
    let leaves = crate::anchors::batch_leaves(pg, id).await?;
    if leaves.is_empty() {
        return Ok(false);
    }
    let lv = levels(&leaves);
    let top = lv.last().and_then(|l| l.first()).copied();
    if leaves.len() != count as usize
        || top.is_none()
        || top.as_ref().map(|h| &h[..]) != Some(&root[..])
    {
        anyhow::bail!("batch {id}'s leaves don't rebuild its root");
    }
    let nums: Vec<i32> = (0..lv.len() as i32).collect();
    let bytes: Vec<Vec<u8>> = lv.iter().map(|l| l.concat()).collect();
    let r = sqlx::query(
        "INSERT INTO community_anchor_levels (batch_id, level, hashes)
         SELECT $1, u.level, u.hashes FROM UNNEST($2::int4[], $3::bytea[]) AS u(level, hashes)
         ON CONFLICT DO NOTHING",
    )
    .bind(id)
    .bind(&nums)
    .bind(&bytes)
    .execute(pg)
    .await?;
    Ok(r.rows_affected() > 0)
}

/// [`store_levels`] for the anchoring job, right after it writes batch
/// `id`: a failure is only logged (the leaves route stores the tree the
/// first time it is asked for).
pub async fn keep_tree(pg: &PgPool, id: i64) {
    if let Err(e) = store_levels(pg, id).await {
        tracing::warn!(batch = id, error = %e, "anchors: the batch's tree wasn't stored");
    }
}

/// The nodes `want` names (as [`slices_for`] gives them) from batch `id`'s
/// stored tree: `(level, first, hashes)`. Errors when the tree isn't
/// stored or is shorter than asked.
pub async fn read_slices(
    pg: &PgPool,
    id: i64,
    want: &[(usize, usize, usize)],
) -> anyhow::Result<Vec<(usize, usize, Vec<Hash>)>> {
    if want.is_empty() {
        return Ok(vec![]);
    }
    let levels: Vec<i32> = want.iter().map(|w| w.0 as i32).collect();
    let firsts: Vec<i32> = want.iter().map(|w| w.1 as i32).collect();
    let lasts: Vec<i32> = want.iter().map(|w| w.2 as i32).collect();
    let rows: Vec<(i32, i32, Vec<u8>)> = sqlx::query_as(
        "SELECT r.level, r.first, substring(l.hashes FROM r.first * 32 + 1 FOR (r.last - r.first + 1) * 32)
         FROM UNNEST($2::int4[], $3::int4[], $4::int4[]) AS r(level, first, last)
         JOIN community_anchor_levels l ON l.batch_id = $1 AND l.level = r.level",
    )
    .bind(id)
    .bind(&levels)
    .bind(&firsts)
    .bind(&lasts)
    .fetch_all(pg)
    .await?;
    let mut out = Vec::with_capacity(want.len());
    for &(k, first, last) in want {
        let Some((_, _, b)) = rows
            .iter()
            .find(|(l, f, _)| *l as usize == k && *f as usize == first)
        else {
            anyhow::bail!("batch {id}'s stored tree has no level {k}");
        };
        if b.len() != (last - first + 1) * 32 {
            anyhow::bail!("batch {id}'s stored tree is short at level {k}");
        }
        let hashes = b.as_chunks::<32>().0.to_vec();
        out.push((k, first, hashes));
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The paths from the slices a page reads are exactly
    /// `mb_anchor::path`'s, for every leaf of every page of trees of every
    /// size up to 40, and a page never reads more than its bound.
    #[test]
    fn a_pages_paths_from_its_slices_are_the_anchor_crates() {
        for n in 1..=40usize {
            let leaves: Vec<Hash> = (0..n)
                .map(|i| mb_anchor::leaf(mb_anchor::Kind::Memo, &i.to_string(), b"x"))
                .collect();
            let lv = levels(&leaves);
            assert_eq!(lv.last().unwrap(), &vec![mb_anchor::root(&leaves).unwrap()]);
            let lens = level_lens(n);
            assert_eq!(lens, lv.iter().map(Vec::len).collect::<Vec<_>>());
            let want: Vec<Vec<Step>> = (0..n).map(|i| mb_anchor::path(&leaves, i)).collect();
            for from in 0..n {
                for to in from + 1..=n {
                    let s = slices_for(n, from, to);
                    let read: Vec<(usize, usize, Vec<Hash>)> = s
                        .iter()
                        .map(|&(k, a, b)| (k, a, lv[k][a..=b].to_vec()))
                        .collect();
                    let nodes: usize = s.iter().map(|(_, a, b)| b - a + 1).sum();
                    assert!(
                        nodes <= 2 * (to - from) + 3 * lens.len(),
                        "{n} leaves, {from}..{to}: {nodes} nodes"
                    );
                    for (i, w) in want.iter().enumerate().take(to).skip(from) {
                        assert_eq!(
                            path_from(&lens, &read, i).as_ref(),
                            Some(w),
                            "{n} leaves, page {from}..{to}, leaf {i}"
                        );
                    }
                }
            }
        }
        assert!(slices_for(5, 5, 9).is_empty());
        assert!(level_lens(0).is_empty());
        // 20,000 leaves (a full batch), a page of 1,000: about 2,000 nodes
        // read, never the tree's 40,000.
        let s = slices_for(20_000, 7_000, 8_000);
        let nodes: usize = s.iter().map(|(_, a, b)| b - a + 1).sum();
        assert!(nodes < 2_100, "{nodes}");
    }
}

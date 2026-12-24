-- Community edition: "Prove the brain called it".
-- The brain's flags on graduates become records in the Proof of Foresight
-- batches (migration 0075), as leaves of the fork's own kind `community`:
--   community:screen.<id>  a graduate's check (a `screens` row of a pool in
--                          community_graduations, from its graduation on),
--                          with its verdict, every rule and the facts read;
--   community:take.<id>    a take shown on the Brain Cam (`community_takes`,
--                          shown only: a hidden take is never committed).
-- What each commits to is in crates/store/src/community_receipts.rs. The
-- anchoring job commits them after the upstream kinds, when anchoring is on;
-- until then they are recorded with their times and not yet sealed.

-- The leaves may be of the fork's kind.
ALTER TABLE anchor_leaves DROP CONSTRAINT anchor_leaves_kind_check;
ALTER TABLE anchor_leaves ADD CONSTRAINT anchor_leaves_kind_check
    CHECK (kind IN ('journal', 'policy', 'model', 'memo', 'proposal', 'community'));

-- A take is named by a number of its own (its key is pool + stage), so its
-- record reads community:take.<id>. Existing takes are numbered in the order
-- they are stored.
ALTER TABLE community_takes ADD COLUMN id bigserial;
CREATE UNIQUE INDEX community_takes_id ON community_takes (id);

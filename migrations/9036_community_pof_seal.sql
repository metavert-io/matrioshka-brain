-- Proof of Foresight, Phase 0: the track
-- record counts a flag only if it was sealed on Solana before its outcome,
-- and only from the day sealing began.
--
-- Decision A's shape is the only one a verdict leaf may have: from here on
-- every leaf's bytes are served (`GET /api/anchors/{batch}/leaves`, `GET
-- /api/proofs/{record}`) and a verdict's current bytes are rebuilt in that
-- shape alone (`community_receipts::current`). A verdict at graduation
-- anchored before this migration was committed in the older `{…, creator}`
-- shape, which holds the coin creator's address: it would be published and
-- read as changed. None exists anywhere this migration is meant to run
-- (production has no anchor leaves); this makes that a check, not an
-- assumption.
DO $$
DECLARE
    n bigint;
BEGIN
    SELECT count(*) INTO n FROM anchor_leaves
     WHERE kind = 'community' AND ref LIKE 'verdict.%';
    IF n > 0 THEN
        RAISE EXCEPTION 'migration 9036: % verdict leaves (anchor_leaves kind ''community'', ref ''verdict.<id>'') were anchored before Proof of Foresight decision A, in the older shape that holds the coin creator''s address; from 9036 on every leaf''s bytes are served and verdicts are rebuilt in the new shape only, so these would publish creator addresses and read as changed. Deal with them by hand before applying 9036.', n;
    END IF;
END $$;

-- community.record.counted_since: the UTC day ("YYYY-MM-DD") the record's
-- counted totals start from; flags recorded earlier are listed, never
-- counted. null: the day the first anchor batch landed on the brain's
-- anchor network (before any has, nothing is counted).
INSERT INTO settings (key, value, updated_by) VALUES
    ('community.record.counted_since', 'null', 'migration 9036')
ON CONFLICT (key) DO NOTHING;

-- Every anchor batch's Merkle tree, stored once (the leaves route,
-- `GET /api/anchors/{batch}/leaves`): level k's hashes, 32 bytes each, in
-- order (level 0 the leaves, the last level the root), as mb_anchor builds
-- it. Written when the batch is written (or, for an older batch, the first
-- time its leaves are asked for), never changed: a page of leaves reads
-- only the slices of each level its paths need, so no request rebuilds a
-- tree. Stored uncompressed (EXTERNAL) so a slice reads only its own chunks.
CREATE TABLE community_anchor_levels (
    batch_id  bigint NOT NULL REFERENCES anchor_batches (id),
    level     int NOT NULL CHECK (level >= 0),
    hashes    bytea NOT NULL CHECK (length(hashes) > 0 AND length(hashes) % 32 = 0),
    PRIMARY KEY (batch_id, level)
);
ALTER TABLE community_anchor_levels ALTER COLUMN hashes SET STORAGE EXTERNAL;
CREATE FUNCTION community_anchor_levels_fixed() RETURNS trigger
LANGUAGE plpgsql AS $$
BEGIN
    RAISE EXCEPTION 'a batch''s stored tree is never changed or deleted (%)', TG_OP;
END $$;
CREATE TRIGGER community_anchor_levels_fixed BEFORE UPDATE OR DELETE ON community_anchor_levels
    FOR EACH ROW EXECUTE FUNCTION community_anchor_levels_fixed();

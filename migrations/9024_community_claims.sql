-- Community edition, gate fix round (FIX-2, honest public claims).
--
-- The brain's flags on graduates are fixed once recorded (threat model
-- TM-71 (c)). The public "called it" record and the receipts read them, and
-- while anchoring is off nothing on Solana holds them yet, so a changed or
-- deleted miss would change the record unseen. What each flag commits to
-- (crates/store/src/community_receipts.rs) can't be updated or deleted:
--   screens                  a check of a graduate (from its graduation on):
--                            no screen is ever updated; a graduate's can't be
--                            deleted;
--   community_fast_verdicts  a verdict at graduation: everything it commits
--                            to (the first minute's buyers, added later, may
--                            still be filled in once); never deleted;
--   community_takes          a shown take: its words, time, look and model;
--                            never deleted.
CREATE FUNCTION community_flag_fixed() RETURNS trigger
LANGUAGE plpgsql AS $$
BEGIN
    IF TG_TABLE_NAME = 'screens' THEN
        IF TG_OP = 'DELETE' AND NOT EXISTS (
            SELECT 1 FROM community_graduations g
            WHERE g.pool = OLD.pool AND OLD.at >= g.graduated_at
        ) THEN
            RETURN OLD;
        END IF;
    ELSIF TG_TABLE_NAME = 'community_fast_verdicts' THEN
        IF TG_OP = 'UPDATE' AND (NEW.id, NEW.pool, NEW.mint, NEW.via, NEW.slot, NEW.chain_at,
                NEW.published_at, NEW.pass, NEW.failed, NEW.checks, NEW.facts, NEW.words, NEW.creator)
            IS NOT DISTINCT FROM (OLD.id, OLD.pool, OLD.mint, OLD.via, OLD.slot, OLD.chain_at,
                OLD.published_at, OLD.pass, OLD.failed, OLD.checks, OLD.facts, OLD.words, OLD.creator) THEN
            RETURN NEW;
        END IF;
    ELSIF TG_TABLE_NAME = 'community_takes' THEN
        IF NOT OLD.shown THEN
            RETURN CASE WHEN TG_OP = 'DELETE' THEN OLD ELSE NEW END;
        END IF;
        IF TG_OP = 'UPDATE' AND (NEW.id, NEW.pool, NEW.stage, NEW.at, NEW.text, NEW.model)
            IS NOT DISTINCT FROM (OLD.id, OLD.pool, OLD.stage, OLD.at, OLD.text, OLD.model) THEN
            RETURN NEW;
        END IF;
    END IF;
    RAISE EXCEPTION 'the brain''s recorded flags are never changed or deleted (% %)', TG_TABLE_NAME, TG_OP;
END $$;

CREATE TRIGGER screens_fixed BEFORE UPDATE OR DELETE ON screens
    FOR EACH ROW EXECUTE FUNCTION community_flag_fixed();
CREATE TRIGGER community_fast_verdicts_fixed BEFORE UPDATE OR DELETE ON community_fast_verdicts
    FOR EACH ROW EXECUTE FUNCTION community_flag_fixed();
CREATE TRIGGER community_takes_fixed BEFORE UPDATE OR DELETE ON community_takes
    FOR EACH ROW EXECUTE FUNCTION community_flag_fixed();

-- When the brain recorded each coin's creator (review REV-F10). `at` holds
-- the chain's time (a graduation's), which is earlier than when the brain
-- knew it, above all for creators filled in later from stored
-- transactions; a replay dates its knowledge of a creator by this instead,
-- so it never counts a creator's graduate before the brain had recorded it.
-- Rows from before this column are dated now: never earlier than known.
ALTER TABLE community_coin_creators ADD COLUMN recorded_at timestamptz NOT NULL DEFAULT now();

-- When the follow job last looked for an open paper trade's exit (review
-- REV-F12): each pass takes the open trades looked at longest ago, so a
-- trade that can't be judged (its coin kept out, its rule no longer read)
-- never holds a place ahead of newer trades.
ALTER TABLE community_lab_trades ADD COLUMN exit_checked_at timestamptz;
CREATE INDEX community_lab_trades_open ON community_lab_trades (exit_checked_at NULLS FIRST, decided_at)
    WHERE exit_at IS NULL;

-- The owner can hide an outside trend or a phenomenon line from every page
-- and from the radar's numbers (threat model TM-81: search terms and
-- headlines can name private people in the news). `hidden_by` says who; a
-- renamed phenomenon stays hidden.
ALTER TABLE community_culture_trends ADD COLUMN hidden_by text;
ALTER TABLE community_culture_phenomena ADD COLUMN hidden_by text;

-- The Jupiter referral is deploy config now, never a runtime setting
-- (TM-54: anyone with the owner token could otherwise point every link's
-- fee at an account of their choosing): its two settings go.
DELETE FROM settings WHERE key IN ('community.swap.referral_account', 'community.swap.referral_fee_bps');

-- The owner can lock a popular tag (threat model TM-70): the model no
-- longer adds coins or trends to it, so a creator can't ride a trending
-- tag's page by getting their coin read into it. `locked_by` says who.
ALTER TABLE community_tags ADD COLUMN locked_by text;

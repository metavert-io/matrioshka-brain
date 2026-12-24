-- Community edition, gate fix round: model-made tags wait for review
-- (TM-68), and the chat budget keeps a floor for takes and research (TM-49).
--
-- A cultural tag the model makes (from a coin's reading or a culture trend)
-- starts `pending`: hidden from every public surface (they all read `active`
-- tags) until the owner accepts it, or until coins from at least
-- `community.narratives.public_creators` distinct creators (by funder when
-- known) with organic first-hour buyers carry it; 0 leaves it to the owner.
-- A pending tag's label is as taken as an active one's.
ALTER TABLE community_tags DROP CONSTRAINT community_tags_status_check;
ALTER TABLE community_tags ADD CONSTRAINT community_tags_status_check
    CHECK (status IN ('active', 'pending', 'merged', 'retired'));
DROP INDEX community_tags_label;
CREATE UNIQUE INDEX community_tags_label ON community_tags (lower(label))
    WHERE status IN ('active', 'pending');

-- Model-made tags from before wait too; the narratives' pass shows the ones
-- enough creators already carry.
UPDATE community_tags SET status = 'pending', updated_at = now()
WHERE proposed_by = 'model' AND status = 'active';

-- The chat budget's floor (TM-49): the background streams (narratives 1.50,
-- culture 0.75, substance 0.50, the lab 0.50 a day by default) stop short
-- of the last `community.chat_reserve_usd` of `chat.daily_usd`, kept for the
-- Brain Cam's takes, the coin checks' takes, question screening and the
-- research runs. 1.75 is what $5 leaves after those four caps.
INSERT INTO settings (key, value, updated_by) VALUES
    ('community.narratives.public_creators', '2', 'migration 9023'),
    ('community.chat_reserve_usd', '1.75', 'migration 9023')
ON CONFLICT (key) DO NOTHING;

-- Fixes from the review of the narratives drawn (PR #37).
--
-- A narrative card the owner took down stays down: its id (one a narrative
-- a UTC day) is kept here when its row in community_shares is deleted, so
-- sharing that narrative again that day answers that the owner took it
-- down, and the card still counts toward the day's cards.
CREATE TABLE community_card_takedowns (
    id     text        PRIMARY KEY,
    day    date        NOT NULL,
    at     timestamptz NOT NULL DEFAULT now()
);
CREATE INDEX community_card_takedowns_day ON community_card_takedowns (day);


-- The look-back counts the failed reads of a classic mint's Metaplex names:
-- a mint waiting on them goes behind the others, and after a few failed
-- reads it is kept without names, so one batch can't hold the run up.
ALTER TABLE community_backfill_graduates ADD COLUMN names_tries integer NOT NULL DEFAULT 0;

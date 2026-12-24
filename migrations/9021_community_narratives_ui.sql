-- Community edition: the narratives' surfaces: emerging-trend alerts, and what
-- the tags on every surface read.
-- Settings under community.narratives.ui.*, seeded at the end.

-- Emerging-trend alerts: a cultural tag whose first coins came within the
-- last 7 days (its life cycle's `emerging`) and that real people took part
-- in: at least community.narratives.ui.alert_min_people (distinct creators,
-- creators funded by the same wallet counting once, plus organic buyers in
-- each coin's first hour) over its last 3 days, from at least
-- community.narratives.ui.alert_min_creators distinct creators. Never on
-- launches alone (a burst of launches is easy to fake). One alert a tag,
-- ever, for each kind; at most community.narratives.ui.alerts_per_day a UTC
-- day. `words` are made in code from `facts`; `removed_at` when the owner
-- took it down.
CREATE TABLE community_narrative_alerts (
    id          bigserial   PRIMARY KEY,
    slug        text        NOT NULL REFERENCES community_tags (slug),
    kind        text        NOT NULL CHECK (kind IN ('emerging')),
    day         date        NOT NULL,
    at          timestamptz NOT NULL,
    words       text        NOT NULL CHECK (char_length(words) BETWEEN 1 AND 400),
    facts       jsonb       NOT NULL DEFAULT '{}',
    removed_at  timestamptz,
    UNIQUE (slug, kind)
);
CREATE INDEX community_narrative_alerts_at ON community_narrative_alerts (at DESC);

-- Every surface reads a coin's tags by its pool as often as by its mint.
CREATE INDEX IF NOT EXISTS community_coin_narratives_pool ON community_coin_narratives (pool);

-- The demo bot's rotation asks about narratives too (only where it is still
-- the rotation migration 9016 seeded: an owner's own list is left alone).
UPDATE settings
   SET value = value || '["What narratives are real right now?"]'::jsonb,
       updated_at = now(),
       updated_by = 'migration 9021'
 WHERE key = 'community.telegram.demo_questions'
   AND updated_by = 'migration 9016'
   AND jsonb_typeof(value) = 'array'
   AND NOT value @> '["What narratives are real right now?"]'::jsonb;

-- ---- settings (defaults; `mb settings set` changes them) ----
INSERT INTO settings (key, value, updated_by) VALUES
    ('community.narratives.ui.alerts', 'true', 'migration 9021'),
    ('community.narratives.ui.alert_min_people', '100', 'migration 9021'),
    ('community.narratives.ui.alert_min_creators', '3', 'migration 9021'),
    ('community.narratives.ui.alerts_per_day', '4', 'migration 9021'),
    ('community.narratives.ui.post', 'false', 'migration 9021')
ON CONFLICT (key) DO NOTHING;

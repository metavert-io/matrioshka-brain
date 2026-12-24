-- Community edition: narrative-level concentration, built on the ownership model
-- `ownership/1` (migration 9033) and the narratives' participation
-- (migration 9017). Aggregates only: how many entities made a narrative's
-- early buying, which behaviours (cohorts) its early holders show, the same
-- entity buying early into many of its coins, where its buyers went next,
-- and how often its coins' largest early buyer was linked to the coin's
-- creator. No chain reads of its own: everything comes from the stored
-- ownership maps, the participation and the graduations. The algorithm is
-- in crates/service/src/community/breadth/ (its module doc).

-- Each graduate's early facts from its ownership maps, made once its maps
-- are stored and again when a newer one comes: the early map's entities
-- (the 15-minute map's, else the 1-hour or 6-hour map's; likely view) with
-- their wallets, share of the supply, whether the creator is in it, the
-- link types inside, their first buy, and their behaviour (sniper, bundler,
-- flipper, holder; null when not known yet); the wallets the maps join
-- (entities of two or more); the wallets that act for many people; and the
-- largest early entity (whether it is linked to the coin's creator, by
-- which typed links). Wallets are machine data, never served.
CREATE TABLE community_breadth_coins (
    mint            text        PRIMARY KEY,
    pool            text,
    graduated_at    timestamptz,
    grad_slot       bigint,
    creator         text,
    launch_service  boolean     NOT NULL DEFAULT false,
    early_stage     text,
    doc_early       bigint,
    doc_1h          bigint,
    doc_6h          bigint,
    doc_latest      bigint      NOT NULL,
    early           jsonb       NOT NULL DEFAULT '[]',
    groups          jsonb       NOT NULL DEFAULT '[]',
    services        text[]      NOT NULL DEFAULT '{}',
    largest         jsonb,
    at              timestamptz NOT NULL DEFAULT now()
);
CREATE INDEX community_breadth_coins_at ON community_breadth_coins (at);

-- The world's read (every 10 minutes, 56 days of coins) and each coin's
-- facts look a coin's graduation up by its mint; the table is keyed by pool.
CREATE INDEX IF NOT EXISTS community_graduations_mint ON community_graduations (mint, graduated_at);

-- Each narrative's measures per UTC day (the coins that started trading
-- that day), kept for research ("does breadth predict which narratives
-- last?"): early buys, entities and wallets behind them, the Nakamoto
-- coefficient (fewest entities making at least half the early buying), the
-- largest entities' shares, the effective number of buyers, coverage, the
-- people counted by wallet and by entity, the creator-linked coins, the
-- cohorts' shares (each of the holdings its flag is known for, with how much
-- that is). Rewritten while a day's buyers can still be read.
CREATE TABLE community_breadth_days (
    slug            text             NOT NULL,
    day             date             NOT NULL,
    coins           integer          NOT NULL,
    coins_read      integer          NOT NULL,
    coins_mapped    integer          NOT NULL,
    buys            integer          NOT NULL,
    entities        integer          NOT NULL,
    wallets         integer          NOT NULL,
    nakamoto        integer,
    top1_pct        double precision,
    top5_pct        double precision,
    effective       double precision,
    people          integer          NOT NULL,
    people_entities integer          NOT NULL,
    self_linked     integer          NOT NULL DEFAULT 0,
    self_mapped     integer          NOT NULL DEFAULT 0,
    cohorts         jsonb            NOT NULL DEFAULT '{}',
    at              timestamptz      NOT NULL DEFAULT now(),
    PRIMARY KEY (slug, day)
);
CREATE INDEX community_breadth_days_day ON community_breadth_days (day);

-- Coordinated buying: one entity buying early into many coins of one
-- narrative within a short window. One row per narrative, entity and week
-- (the entity only as that week's salted hash and its pseudonymous label,
-- its wallets in `members` as that week's salted hashes: nothing links it to
-- another week), at most community.breadth.campaign_alerts_per_day a UTC
-- day. `week` is the week of the run's first buy, so a run seen on both
-- sides of Monday 00:00 UTC is one row. A later run that week whose entity
-- shares a wallet with a row's `members` is that row's (new maps can join
-- more wallets to an entity and change its hash; the row then takes the
-- entity's current label). `members` keeps the newest, deduplicated (the cap
-- is the store's `community_breadth::MEMBERS_KEPT`). `words` are made in
-- code from `facts`; `removed_at` when the owner took it down.
CREATE TABLE community_narrative_campaigns (
    id          bigserial   PRIMARY KEY,
    slug        text        NOT NULL REFERENCES community_tags (slug),
    week        date        NOT NULL,
    entity      text        NOT NULL CHECK (entity ~ '^[0-9a-f]{64}$'),
    label       text        NOT NULL CHECK (char_length(label) BETWEEN 1 AND 40),
    coins       integer     NOT NULL CHECK (coins > 0),
    span_s      integer     NOT NULL CHECK (span_s >= 0),
    first_at    timestamptz NOT NULL,
    last_at     timestamptz NOT NULL,
    mints       text[]      NOT NULL,
    day         date        NOT NULL,
    at          timestamptz NOT NULL,
    words       text        NOT NULL CHECK (char_length(words) BETWEEN 1 AND 400),
    facts       jsonb       NOT NULL DEFAULT '{}',
    members     text[]      NOT NULL DEFAULT '{}',
    removed_at  timestamptz,
    UNIQUE (slug, week, entity)
);
CREATE INDEX community_narrative_campaigns_members ON community_narrative_campaigns USING gin (members);
CREATE INDEX community_narrative_campaigns_at ON community_narrative_campaigns (at DESC);
CREATE INDEX community_narrative_campaigns_slug ON community_narrative_campaigns (slug, at DESC);

-- The weekly secret salts the pseudonymous entity labels are made with (a
-- new random one each ISO week, deleted after two weeks): a label never
-- carries over to another week, so no entity can be followed by it.
CREATE TABLE community_breadth_salts (
    week  date        PRIMARY KEY,
    salt  bytea       NOT NULL CHECK (length(salt) = 32),
    at    timestamptz NOT NULL DEFAULT now()
);

-- The settings, with their defaults (validated by the brain's settings list;
-- `mb settings set` changes them).
INSERT INTO settings (key, value, updated_by) VALUES
    ('community.breadth.on', 'true', 'migration 9034'),
    ('community.breadth.every_min', '10', 'migration 9034'),
    ('community.breadth.min_buys', '10', 'migration 9034'),
    ('community.breadth.gate_min_nakamoto', '3', 'migration 9034'),
    ('community.breadth.service_funded', '20', 'migration 9034'),
    ('community.breadth.campaign_min_coins', '5', 'migration 9034'),
    ('community.breadth.campaign_window_min', '30', 'migration 9034'),
    ('community.breadth.campaign_alerts_per_day', '6', 'migration 9034'),
    ('community.breadth.flow_min', '5', 'migration 9034'),
    ('community.breadth.cohort_move_pts', '5', 'migration 9034'),
    ('community.breadth.keep_days', '120', 'migration 9034')
ON CONFLICT (key) DO NOTHING;

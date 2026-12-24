-- Community edition: Wallet Forensics' methods, `ownership/2`. On top of the early-window tape (9037) and
-- the ownership map (9033): what the chain checks read (lookup tables'
-- authorities, the relayer rule), each run's links, groups and wallet
-- classes, and the validation measurements (empty until the validation
-- report exists). Spec: docs/ownership-2.md; engine:
-- crates/service/src/community/forensics/.

-- A run reads the tape's fingerprints and destinations by coin and block
-- time (aggregated per payer, table and receiver): their own (mint, at)
-- indexes, as the swaps have.
CREATE INDEX community_wallet_fingerprints_mint ON community_wallet_fingerprints (mint, at DESC);
CREATE INDEX community_wallet_destinations_mint ON community_wallet_destinations (mint, at DESC);

-- Address lookup tables' authorities, read once (a table's authority can
-- change: read again after a week). `none`: frozen, no authority;
-- `missing`: no such table (closed).
CREATE TABLE community_wallet_alts (
    alt        text        PRIMARY KEY,
    state      text        NOT NULL CHECK (state IN ('known', 'none', 'missing')),
    authority  text,
    evidence   bytea,
    read_at    timestamptz NOT NULL
);
CREATE INDEX community_wallet_alts_authority ON community_wallet_alts (authority)
    WHERE authority IS NOT NULL;

-- The relayer rule, read on chain: a wallet whose latest 1,000 signatures
-- span under an hour acts for many people (`service`); no link goes
-- through it. Read again after a week.
CREATE TABLE community_wallet_services (
    wallet        text        PRIMARY KEY,
    service       boolean     NOT NULL,
    transactions  integer     NOT NULL,
    span_s        bigint,
    evidence      bytea,
    read_at       timestamptz NOT NULL
);

-- One analysis over the tape (the job, every community.wallets.link_every_min):
-- the span read, the parameters, and what it found (`report`: counts, the
-- statistics' summaries, the collapse alarm, the placebo).
CREATE TABLE community_forensics_runs (
    id          bigserial   PRIMARY KEY,
    method      text        NOT NULL,
    built_at    timestamptz NOT NULL,
    from_at     timestamptz NOT NULL,
    to_at       timestamptz NOT NULL,
    coins       integer     NOT NULL,
    wallets     integer     NOT NULL,
    links       integer     NOT NULL,
    groups      integer     NOT NULL,
    alarm       boolean     NOT NULL DEFAULT false,
    report      jsonb       NOT NULL
);
CREATE INDEX community_forensics_runs_built ON community_forensics_runs (built_at DESC);

-- Every link a run found: `a`, `b` as the type reads (`a` funded `b`, `a`
-- paid for `b`…; undirected types smaller address first), its channel
-- (ownership: a paper trail; coordination: behaviour, internal until
-- community.wallets.public_links), strength (never "certain"), the shared
-- third wallet (`via`, '' when none), the coins and transactions that show
-- it, and its facts (`facts`: the statistic, the base rate, words).
CREATE TABLE community_forensics_links (
    run_id    bigint      NOT NULL REFERENCES community_forensics_runs (id) ON DELETE CASCADE,
    a         text        NOT NULL,
    b         text        NOT NULL,
    type      text        NOT NULL,
    channel   text        NOT NULL CHECK (channel IN ('ownership', 'coordination')),
    family    text        NOT NULL,
    strength  text        NOT NULL CHECK (strength IN ('strong', 'moderate', 'weak')),
    via       text        NOT NULL DEFAULT '',
    coins     text[]      NOT NULL DEFAULT '{}',
    txs       text[]      NOT NULL DEFAULT '{}',
    evidence  text[]      NOT NULL DEFAULT '{}',
    facts     jsonb       NOT NULL,
    PRIMARY KEY (run_id, a, b, type, via)
);
CREATE INDEX community_forensics_links_a ON community_forensics_links (a, run_id);
CREATE INDEX community_forensics_links_b ON community_forensics_links (b, run_id);

-- Every group a run built: `gid` content-addressed (the same members, kind
-- and method give the same id in every run), its kind (ownership groups
-- are joined by paper trails only; coordination groups by behaviour only),
-- core and support members, the coins its links come from, its leave-one-out
-- robustness, and its facts.
CREATE TABLE community_forensics_groups (
    run_id      bigint           NOT NULL REFERENCES community_forensics_runs (id) ON DELETE CASCADE,
    gid         text             NOT NULL,
    kind        text             NOT NULL CHECK (kind IN ('ownership', 'coordination')),
    strength    text             NOT NULL CHECK (strength IN ('strong', 'moderate', 'weak')),
    size        integer          NOT NULL,
    core        text[]           NOT NULL,
    members     text[]           NOT NULL,
    coins       text[]           NOT NULL DEFAULT '{}',
    types       text[]           NOT NULL DEFAULT '{}',
    families    text[]           NOT NULL DEFAULT '{}',
    robustness  double precision NOT NULL,
    capped      boolean          NOT NULL DEFAULT false,
    facts       jsonb            NOT NULL,
    PRIMARY KEY (run_id, gid)
);
CREATE INDEX community_forensics_groups_members ON community_forensics_groups USING GIN (members);
CREATE INDEX community_forensics_groups_coins ON community_forensics_groups USING GIN (coins);

-- Wallets the confound filters tagged (sniper, every_launch, sandwich,
-- arbitrage, copy_trader, template, service) with the numbers that showed
-- each.
CREATE TABLE community_forensics_roles (
    run_id   bigint  NOT NULL REFERENCES community_forensics_runs (id) ON DELETE CASCADE,
    wallet   text    NOT NULL,
    classes  text[]  NOT NULL,
    facts    jsonb   NOT NULL,
    PRIMARY KEY (run_id, wallet)
);

-- Measured error rates per link type and strength (the validation report,
-- masked funding, time split, activity strata, precision at the
-- deployed base rate). Empty until it exists: every link says "not yet
-- measured", and behavioural links stay internal.
CREATE TABLE community_forensics_validation (
    id            bigserial        PRIMARY KEY,
    type          text             NOT NULL,
    strength      text             NOT NULL CHECK (strength IN ('strong', 'moderate', 'weak')),
    method        text             NOT NULL,
    precision_rate double precision NOT NULL CHECK (precision_rate >= 0 AND precision_rate <= 1),
    error_rate    double precision NOT NULL CHECK (error_rate >= 0 AND error_rate <= 1),
    n             integer          NOT NULL,
    base_rate     double precision,
    measured_at   timestamptz      NOT NULL,
    report        jsonb            NOT NULL DEFAULT '{}'
);
CREATE INDEX community_forensics_validation_type ON community_forensics_validation (type, strength, measured_at DESC);

-- The settings, with their defaults (validated by the brain's settings
-- list; `mb settings set` changes them). Behavioural links stay internal
-- until the owner turns public_links on (decision C).
INSERT INTO settings (key, value, updated_by) VALUES
    ('community.wallets.public_links', 'false', 'migration 9038'),
    ('community.wallets.link_every_min', '60', 'migration 9038'),
    ('community.wallets.link_days', '14', 'migration 9038'),
    ('community.wallets.delta_slots', '2', 'migration 9038'),
    ('community.wallets.min_coins', '5', 'migration 9038'),
    ('community.wallets.fdr_q', '0.05', 'migration 9038'),
    ('community.wallets.hub_fan_in', '20', 'migration 9038'),
    ('community.wallets.checks_per_run', '40', 'migration 9038')
ON CONFLICT (key) DO NOTHING;

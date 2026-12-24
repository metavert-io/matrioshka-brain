-- Community edition: the ownership model `ownership/1`. Who really owns a
-- token, and how concentrated it is: the
-- holders at a slot, typed links between them with the transactions that
-- prove each, entities in two views (strict: certain links only; likely:
-- certain and likely), and the measures over wallets and entities. The
-- algorithm is documented in docs/ownership-1.md; the engine is
-- crates/service/src/community/ownership/.

-- Every document built: graduates' snapshots (one per stage) and on-demand
-- builds (one per token, slot band of 750 slots (about five minutes) and
-- depth).
-- `doc` is the whole document; the columns beside it are what queries use
-- (the likely view unless named).
CREATE TABLE community_ownership_docs (
    id                 bigserial        PRIMARY KEY,
    mint               text             NOT NULL,
    pool               text,
    stage              text             NOT NULL CHECK (stage IN ('graduation', '15m', '1h', '6h', 'demand')),
    slot               bigint           NOT NULL,
    band               bigint           NOT NULL,
    depth              integer          NOT NULL,
    traced             integer          NOT NULL,
    complete           boolean          NOT NULL,
    built_at           timestamptz      NOT NULL,
    doc                jsonb            NOT NULL,
    top_entity_pct     double precision,
    top_entity_wallets integer,
    top_strict_pct     double precision,
    top_wallet_pct     double precision,
    nakamoto           integer,
    effective_holders  double precision,
    coverage_pct       double precision,
    reads              integer          NOT NULL DEFAULT 0,
    credits            integer          NOT NULL DEFAULT 0,
    UNIQUE (mint, stage, band, depth)
);
-- One snapshot per graduate and stage.
CREATE UNIQUE INDEX community_ownership_docs_stage ON community_ownership_docs (mint, stage)
    WHERE stage <> 'demand';
CREATE INDEX community_ownership_docs_mint ON community_ownership_docs (mint, built_at DESC);
CREATE INDEX community_ownership_docs_pool ON community_ownership_docs (pool, stage);
CREATE INDEX community_ownership_docs_built ON community_ownership_docs (built_at);

-- Each document's holders by entity, per view: the person holders listed
-- in the document (the largest 100 and every traced one). One row per
-- document, view and wallet, so another system can ask which entity a
-- wallet was in, in any coin (`wallet`), or every entity of a coin.
CREATE TABLE community_ownership_members (
    doc_id       bigint           NOT NULL REFERENCES community_ownership_docs (id) ON DELETE CASCADE,
    mint         text             NOT NULL,
    view         text             NOT NULL CHECK (view IN ('strict', 'likely')),
    entity       integer          NOT NULL,
    wallet       text             NOT NULL,
    amount       numeric          NOT NULL,
    pct          double precision NOT NULL,
    entity_pct   double precision NOT NULL,
    entity_size  integer          NOT NULL,
    links        text[]           NOT NULL DEFAULT '{}',
    PRIMARY KEY (doc_id, view, wallet)
);
CREATE INDEX community_ownership_members_wallet ON community_ownership_members (wallet, view);
CREATE INDEX community_ownership_members_mint ON community_ownership_members (mint, view, entity);

-- A wallet's first incoming SOL (its funder), read once and kept: it never
-- changes, and the same wallets turn up in many coins. `busy`: a wallet
-- with too many transactions to reach its first (read again after a week);
-- `none`: its first transaction brought it no SOL.
CREATE TABLE community_ownership_funders (
    wallet     text        PRIMARY KEY,
    state      text        NOT NULL CHECK (state IN ('known', 'busy', 'none')),
    funder     text,
    signature  text,
    slot       bigint,
    funded_at  timestamptz,
    -- The funding transaction as read (the evidence store's hash).
    evidence   bytea,
    read_at    timestamptz NOT NULL
);
CREATE INDEX community_ownership_funders_funder ON community_ownership_funders (funder)
    WHERE funder IS NOT NULL;

-- The developers' feed carries `ownership` events (a graduate's snapshots).
ALTER TABLE community_fast_events DROP CONSTRAINT IF EXISTS community_fast_events_kind_check;
ALTER TABLE community_fast_events ADD CONSTRAINT community_fast_events_kind_check
    CHECK (kind IN ('graduation', 'verdict', 'drain', 'alert', 'tags', 'ownership'));

-- The settings, with their defaults (validated by the brain's settings list;
-- `mb settings set` changes them).
INSERT INTO settings (key, value, updated_by) VALUES
    ('community.ownership.on', 'true', 'migration 9033'),
    ('community.ownership.graduate_depth', '20', 'migration 9033'),
    ('community.ownership.graduate_reads', '100', 'migration 9033'),
    ('community.ownership.refresh_trace', '3', 'migration 9033'),
    ('community.ownership.daily_credits', '60000', 'migration 9033'),
    ('community.ownership.demand_per_day', '300', 'migration 9033'),
    ('community.ownership.per_visitor', '3', 'migration 9033'),
    ('community.ownership.per_key_per_day', '200', 'migration 9033'),
    ('community.ownership.public_depth', '20', 'migration 9033'),
    ('community.ownership.max_depth', '50', 'migration 9033'),
    ('community.ownership.entity_check_pct', '30', 'migration 9033'),
    ('community.ownership.enumerate', 'true', 'migration 9033'),
    ('community.ownership.keep_days', '60', 'migration 9033')
ON CONFLICT (key) DO NOTHING;

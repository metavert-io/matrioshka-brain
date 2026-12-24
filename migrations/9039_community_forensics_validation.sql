-- Community edition: Wallet Forensics' validation suite and pairwise model. The suite measures every behavioural
-- link type against paper-trail pairs with every funding-derived input
-- masked, on the later half of the tape (time split), by activity stratum,
-- treating pairs without a paper trail as unlabelled (PU), and writes the
-- measured precision into community_forensics_validation (9038) only when
-- the sample is large enough. Spec: docs/forensics-validation.md; engine:
-- crates/service/src/community/forensics/{validate,pairs,vjob}.rs.

-- Every validation pass: what it read, what it measured (or why it couldn't
-- yet), the public report and its Markdown, the owner's failure examples
-- (with wallets; the public report describes them without), the cells and
-- family pairs that passed, and the pairwise model it evaluated.
CREATE TABLE community_forensics_reports (
    id            bigserial   PRIMARY KEY,
    method        text        NOT NULL,
    suite         text        NOT NULL,
    measured_at   timestamptz NOT NULL,
    trigger       text        NOT NULL CHECK (trigger IN ('schedule', 'owner', 'drift')),
    state         text        NOT NULL CHECK (state IN ('measured', 'not_enough', 'failed')),
    from_at       timestamptz,
    split_at      timestamptz,
    to_at         timestamptz,
    -- "type/strength" cells measured at or above the bar.
    passed        text[]      NOT NULL DEFAULT '{}',
    -- Coordination family pairs shown close to independent ("settings+timing").
    independent   text[]      NOT NULL DEFAULT '{}',
    model         text,
    model_passed  boolean     NOT NULL DEFAULT false,
    -- The public report kept as evidence (source brain, wallets.validation).
    evidence      bytea,
    report        jsonb       NOT NULL,
    internal      jsonb       NOT NULL DEFAULT '{}',
    markdown      text        NOT NULL
);
CREATE INDEX community_forensics_reports_at ON community_forensics_reports (measured_at DESC);

-- Each measurement names the report it came from.
ALTER TABLE community_forensics_validation
    ADD COLUMN report_id bigint REFERENCES community_forensics_reports (id) ON DELETE SET NULL;

-- The training export (mb-pairs/1) a pass wrote: features of labelled and
-- unlabelled pairs (no addresses), for the trainer (`mb wallets pairs`).
-- The latest few are kept.
CREATE TABLE community_forensics_pairs (
    report_id  bigint      PRIMARY KEY REFERENCES community_forensics_reports (id) ON DELETE CASCADE,
    rows       integer     NOT NULL,
    meta       jsonb       NOT NULL,
    csv        bytea       NOT NULL,
    created_at timestamptz NOT NULL
);

-- Installed pairwise models (mb-models GBDT artifacts from the trainer's
-- `pairs` command), by content hash; the latest installed is the one the
-- suite evaluates and, with community.wallets.model on and its evaluation
-- passed, the one that orders behavioural links (never evidence).
CREATE TABLE community_forensics_models (
    hash          text        PRIMARY KEY,
    name          text        NOT NULL,
    manifest      bytea       NOT NULL,
    model         bytea       NOT NULL,
    test_vectors  bytea       NOT NULL,
    report        jsonb       NOT NULL DEFAULT '{}',
    installed_at  timestamptz NOT NULL,
    installed_by  text        NOT NULL
);

INSERT INTO settings (key, value, updated_by) VALUES
    ('community.wallets.validate', 'true', 'migration 9039'),
    ('community.wallets.validate_every_days', '7', 'migration 9039'),
    ('community.wallets.validate_days', '28', 'migration 9039'),
    ('community.wallets.drift_points', '0.05', 'migration 9039'),
    ('community.wallets.validation_max_age_days', '35', 'migration 9039'),
    ('community.wallets.model', 'false', 'migration 9039')
ON CONFLICT (key) DO NOTHING;

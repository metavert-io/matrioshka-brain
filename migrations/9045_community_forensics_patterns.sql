-- Community edition: Wallet Forensics' non-atomic co-movement. What the targeted reads read (longer windows for coins that
-- already have a candidate group or pair; trade histories for candidate
-- wallets), the swaps they found, and each run's pair rows (features and a
-- rules-only score). Spec: docs/ownership-2.md §11; engine:
-- crates/service/src/community/forensics/patterns/.

-- Every targeted read: one row per window or history part asked for.
-- Coverage is explicit: only a `complete` read (`done`, nothing unread)
-- is observed, between `covered_from` and `covered_to` (block times); a
-- `partial` history (a busy wallet: its request cap reached) covers only
-- what those say. Anything else is missing, never quiet.
CREATE TABLE community_forensics_reads (
    id            bigserial   PRIMARY KEY,
    -- `window`: a coin's pool after its tape window; `history`: a wallet's
    -- trades, oldest first; `history_newest`: its newest page, when the
    -- oldest-first read stopped at its cap.
    kind          text        NOT NULL CHECK (kind IN ('window', 'history', 'history_newest')),
    -- The coin (window) or the wallet (history).
    subject       text        NOT NULL,
    -- What the scan reads (the pool, or the wallet) and for which programs.
    address       text        NOT NULL,
    programs      text[]      NOT NULL,
    mint          text,
    from_at       timestamptz NOT NULL,
    to_at         timestamptz NOT NULL,
    state         text        NOT NULL DEFAULT 'pending'
                  CHECK (state IN ('pending', 'reading', 'done', 'partial', 'failed', 'skipped')),
    -- Read first: the higher; why it was asked (the run, its pairs or
    -- groups and their score).
    rank          double precision NOT NULL DEFAULT 0,
    reason        jsonb       NOT NULL DEFAULT '{}',
    run_id        bigint,
    cursor        text,
    requests      integer     NOT NULL DEFAULT 0,
    transactions  integer     NOT NULL DEFAULT 0,
    swaps         integer     NOT NULL DEFAULT 0,
    unread        integer     NOT NULL DEFAULT 0,
    dropped       integer     NOT NULL DEFAULT 0,
    credits       integer     NOT NULL DEFAULT 0,
    -- Scanned transactions (the history the scan walked, matched or not).
    scanned       integer     NOT NULL DEFAULT 0,
    errors        integer     NOT NULL DEFAULT 0,
    outages       integer     NOT NULL DEFAULT 0,
    fails         integer     NOT NULL DEFAULT 0,
    retry_at      timestamptz,
    last_error    text,
    -- What was read (block times), once done or partial.
    covered_from  timestamptz,
    covered_to    timestamptz,
    evidence      bytea[]     NOT NULL DEFAULT '{}',
    planned_at    timestamptz NOT NULL,
    started_at    timestamptz,
    done_at       timestamptz,
    -- Its answers' evidence removed (62 days after `to_at`: no swap it
    -- found is still kept by then).
    pruned_at     timestamptz,
    complete      boolean     GENERATED ALWAYS AS (state = 'done' AND unread = 0) STORED,
    UNIQUE (kind, subject, from_at)
);
CREATE INDEX community_forensics_reads_next ON community_forensics_reads (rank DESC, planned_at)
    WHERE state IN ('pending', 'reading', 'failed');
CREATE INDEX community_forensics_reads_subject ON community_forensics_reads (subject, kind);

-- The swaps the targeted reads found (decoded by the tape's decoder from
-- the programs' own events): a window's swaps on its pool, a history's
-- swaps by its wallet. Amounts in raw units as the events report them.
CREATE TABLE community_forensics_trades (
    at              timestamptz NOT NULL,
    slot            bigint      NOT NULL,
    signature       text        NOT NULL,
    ix              smallint    NOT NULL,
    venue           text        NOT NULL CHECK (venue IN ('pumpswap', 'curve')),
    -- The coin (NULL for a PumpSwap pool the brain doesn't know: `pool`
    -- names it).
    mint            text,
    pool            text,
    wallet          text        NOT NULL,
    buy             boolean     NOT NULL,
    token_raw       bigint      NOT NULL,
    sol_raw         bigint      NOT NULL,
    wallet_sol_raw  bigint      NOT NULL,
    pool_sol_raw    bigint      NOT NULL,
    pool_token_raw  bigint      NOT NULL,
    ix_name         text,
    fee_payer       text        NOT NULL,
    source          text        NOT NULL CHECK (source IN ('window', 'history')),
    read_id         bigint      NOT NULL,
    evidence        bytea       NOT NULL,
    UNIQUE (signature, ix, at, source)
);
SELECT create_hypertable('community_forensics_trades', by_range('at', INTERVAL '1 day'));
CREATE INDEX community_forensics_trades_wallet ON community_forensics_trades (wallet, at DESC);
CREATE INDEX community_forensics_trades_mint ON community_forensics_trades (mint, at DESC);
CREATE INDEX community_forensics_trades_read ON community_forensics_trades (read_id);
ALTER TABLE community_forensics_trades SET (timescaledb.compress,
    timescaledb.compress_segmentby = 'source', timescaledb.compress_orderby = 'at DESC, slot DESC, signature, ix');
SELECT add_compression_policy('community_forensics_trades', INTERVAL '3 days');
SELECT add_retention_policy('community_forensics_trades', INTERVAL '60 days');

-- Each run's pair rows: the features (`forensics-patterns/1`,
-- never funding-derived; NaN stored as null) for the validation stream's
-- pairwise model, and the rules-only score (never evidence, never a link;
-- the owner sees it).
CREATE TABLE community_forensics_pattern_pairs (
    run_id    bigint  NOT NULL REFERENCES community_forensics_runs (id) ON DELETE CASCADE,
    a         text    NOT NULL,
    b         text    NOT NULL,
    score     integer NOT NULL,
    label     text    NOT NULL CHECK (label IN ('high', 'medium', 'low')),
    families  text[]  NOT NULL,
    features  jsonb   NOT NULL,
    PRIMARY KEY (run_id, a, b)
);
CREATE INDEX community_forensics_pattern_pairs_a ON community_forensics_pattern_pairs (a, run_id);
CREATE INDEX community_forensics_pattern_pairs_b ON community_forensics_pattern_pairs (b, run_id);

INSERT INTO settings (key, value, updated_by) VALUES
    ('community.wallets.patterns', 'true', 'migration 9045'),
    ('community.wallets.max_lag_s', '300', 'migration 9045'),
    ('community.wallets.ext_minutes', '120', 'migration 9045'),
    ('community.wallets.history_days', '30', 'migration 9045'),
    ('community.wallets.targeted_credits', '10000', 'migration 9045'),
    ('community.wallets.history_requests', '10', 'migration 9045')
ON CONFLICT (key) DO NOTHING;

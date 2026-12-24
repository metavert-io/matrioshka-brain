-- Community edition: the brain's verdict seconds after a coin graduates. The
-- migration
-- account is followed over Solana's WebSocket (polling stays as the
-- fallback); on each graduation the brain reads the coin's chain facts in
-- parallel and publishes its first checks to the Brain Cam and the
-- developers' feed, with the time each stage took.

-- Creators come from community_coin_creators (9015, the trader facts):
-- one table for who created each coin.

-- The brain's first checks of a graduate, seconds after it graduated, and
-- when each stage happened: the block's time on Solana (whole seconds),
-- when the brain heard of it (the socket's notification, or the poll that
-- found it), when the graduation was read and stored, when the checks'
-- reads were done, and when the verdict was stored and sent.
CREATE TABLE community_fast_verdicts (
    pool          text        PRIMARY KEY REFERENCES community_graduations (pool) ON DELETE CASCADE,
    mint          text        NOT NULL,
    via           text        NOT NULL CHECK (via IN ('socket', 'poll')),
    slot          bigint,
    chain_at      timestamptz NOT NULL,
    received_at   timestamptz NOT NULL,
    stored_at     timestamptz NOT NULL,
    checked_at    timestamptz NOT NULL,
    published_at  timestamptz NOT NULL,
    pass          boolean     NOT NULL,
    -- The checks that failed (their keys), each check in full, the numbers
    -- read, and the sentence the Brain Cam shows.
    failed        jsonb       NOT NULL DEFAULT '[]',
    checks        jsonb       NOT NULL,
    facts         jsonb       NOT NULL,
    words         text        NOT NULL,
    creator       text,
    -- The first minute's buyers on the bonding curve (null while still being
    -- read, or not read), and when they were added.
    first_minute  jsonb,
    first_minute_at timestamptz,
    evidence      jsonb       NOT NULL DEFAULT '[]',
    reads         integer     NOT NULL DEFAULT 0
);
CREATE INDEX community_fast_verdicts_at ON community_fast_verdicts (published_at DESC);

-- The developers' feed (`GET /api/v1/feed`): every event in order, so a bot
-- that reconnects resumes from the last id it saw. One row per kind and
-- reference (a graduation's pool, a move's id, an alert's id); kept 7 days.
CREATE TABLE community_fast_events (
    id    bigserial   PRIMARY KEY,
    at    timestamptz NOT NULL DEFAULT now(),
    kind  text        NOT NULL CHECK (kind IN ('graduation', 'verdict', 'drain', 'alert', 'tags')),
    ref   text        NOT NULL,
    pool  text,
    mint  text,
    body  jsonb       NOT NULL,
    UNIQUE (kind, ref)
);
CREATE INDEX community_fast_events_at ON community_fast_events (at);

-- The settings, with their defaults (validated by the brain's settings list;
-- `mb settings set` changes them).
INSERT INTO settings (key, value, updated_by) VALUES
    ('community.fast.socket', 'true', 'migration 9014'),
    ('community.fast.safety_poll_s', '300', 'migration 9014'),
    ('community.fast.verdict', 'true', 'migration 9014'),
    ('community.fast.verdicts_per_day', '400', 'migration 9014'),
    ('community.fast.wait_ms', '1500', 'migration 9014'),
    ('community.fast.origin_pages', '2', 'migration 9014'),
    ('community.fast.first_tx', '10', 'migration 9014'),
    ('community.fast.stream_max', '150', 'migration 9014'),
    ('community.fast.stream_per_ip', '3', 'migration 9014'),
    ('community.fast.stream_per_key', '2', 'migration 9014'),
    ('community.fast.stream_per_partner', '10', 'migration 9014'),
    ('community.fast.backlog', '500', 'migration 9014'),
    ('community.swap.links', 'true', 'migration 9014'),
    ('community.swap.referral_account', 'null', 'migration 9014'),
    ('community.swap.referral_fee_bps', '0', 'migration 9014')
ON CONFLICT (key) DO NOTHING;

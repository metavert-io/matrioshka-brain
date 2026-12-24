-- Community edition: Wallet Forensics' data, the early-window swap tape.
-- For each
-- graduate, every swap on its PumpSwap pool in its first minutes and on its
-- pump.fun bonding curve in its last minutes, read from Helius's Parsed
-- Events scan with each transaction's raw form; what each transaction says
-- about how it was sent (fingerprints) and where SOL went from it (first-hop
-- destinations). The design and every column: docs/wallets-tape.md. The
-- engine: crates/service/src/community/wallets/.

-- What was read: one row per graduate and window. A coin's swaps are known
-- only for windows that are `complete` (`done` with nothing unread); any
-- other state (or no row) means that coverage is MISSING, never "no
-- trades".
CREATE TABLE community_wallet_windows (
    mint          text        NOT NULL,
    kind          text        NOT NULL CHECK (kind IN ('pool_first', 'curve_last')),
    -- What the scan reads: the pool (pool_first) or the bonding curve
    -- (curve_last).
    address       text        NOT NULL,
    pool          text        NOT NULL,
    graduated_at  timestamptz NOT NULL,
    -- Block times read: from_at <= t < to_at.
    from_at       timestamptz NOT NULL,
    to_at         timestamptz NOT NULL,
    state         text        NOT NULL DEFAULT 'pending'
                  CHECK (state IN ('pending', 'reading', 'done', 'skipped', 'failed')),
    -- Read first: 0 the screen passed it, 1 it is in a narrative or a
    -- visitor checked it, 2 the rest; within a tier, the fewest trades its
    -- 15-minute look counted first (`estimate`; unknown last).
    tier          smallint    NOT NULL DEFAULT 2,
    estimate      integer,
    -- Where the next read resumes (the scan's pagination token).
    cursor        text,
    requests      integer     NOT NULL DEFAULT 0,
    transactions  integer     NOT NULL DEFAULT 0,
    swaps         integer     NOT NULL DEFAULT 0,
    -- Transactions not read in full: listed without their raw form, or
    -- whose logs were cut short with no other copy of their events.
    unread        integer     NOT NULL DEFAULT 0,
    -- Swaps seen but not stored (an amount past what the tape holds).
    dropped       integer     NOT NULL DEFAULT 0,
    credits       integer     NOT NULL DEFAULT 0,
    -- Failed reads that were about this window (refused, unreadable,
    -- not stored): five give it up (`failed`, tried again after a
    -- cool-down while young enough).
    errors        integer     NOT NULL DEFAULT 0,
    -- Failed reads that weren't (an outage): never give it up.
    outages       integer     NOT NULL DEFAULT 0,
    -- Failures in a row, and when it may be tried again (backing off).
    fails         integer     NOT NULL DEFAULT 0,
    retry_at      timestamptz,
    last_error    text,
    -- Every answer read for this window (the evidence store's hashes).
    evidence      bytea[]     NOT NULL DEFAULT '{}',
    planned_at    timestamptz NOT NULL,
    started_at    timestamptz,
    done_at       timestamptz,
    pruned_at     timestamptz,
    -- Complete coverage: read to its end with every transaction read.
    complete      boolean     GENERATED ALWAYS AS (state = 'done' AND unread = 0) STORED,
    PRIMARY KEY (mint, kind)
);
CREATE INDEX community_wallet_windows_next ON community_wallet_windows (tier, estimate, graduated_at)
    WHERE state IN ('pending', 'reading', 'failed');
CREATE INDEX community_wallet_windows_done ON community_wallet_windows (done_at);
CREATE INDEX community_wallet_windows_grad ON community_wallet_windows (graduated_at);

-- The tape: one row per swap event. `ix` is the event's ordinal among all
-- the swap events in its transaction (before keeping only a window's), so a
-- transaction two windows read keeps both windows' swaps. Amounts are raw
-- units (lamports, the coin's smallest unit) as the program's event
-- reports them.
CREATE TABLE community_wallet_swaps (
    at              timestamptz NOT NULL,
    slot            bigint      NOT NULL,
    signature       text        NOT NULL,
    ix              smallint    NOT NULL,
    venue           text        NOT NULL CHECK (venue IN ('pumpswap', 'curve')),
    mint            text        NOT NULL,
    pool            text,
    wallet          text        NOT NULL,
    buy             boolean     NOT NULL,
    token_raw       bigint      NOT NULL,
    sol_raw         bigint      NOT NULL,
    wallet_sol_raw  bigint      NOT NULL,
    fee_raw         bigint      NOT NULL,
    bound_raw       numeric(20, 0),
    min_token_raw   numeric(20, 0),
    slippage_bps    smallint,
    pool_sol_raw    bigint      NOT NULL,
    pool_token_raw  bigint      NOT NULL,
    ix_name         text,
    fee_payer       text        NOT NULL,
    depth           smallint,
    caller          text,
    window_kind     text        NOT NULL,
    evidence        bytea       NOT NULL,
    UNIQUE (signature, ix, at)
);
SELECT create_hypertable('community_wallet_swaps', by_range('at', INTERVAL '1 day'));
CREATE INDEX community_wallet_swaps_wallet ON community_wallet_swaps (wallet, at DESC);
CREATE INDEX community_wallet_swaps_mint ON community_wallet_swaps (mint, at DESC);
ALTER TABLE community_wallet_swaps SET (timescaledb.compress,
    timescaledb.compress_segmentby = 'mint', timescaledb.compress_orderby = 'at DESC, slot DESC, signature, ix');
SELECT add_compression_policy('community_wallet_swaps', INTERVAL '3 days');
SELECT add_retention_policy('community_wallet_swaps', INTERVAL '60 days');

-- How each transaction with a swap on the tape was sent.
CREATE TABLE community_wallet_fingerprints (
    at               timestamptz NOT NULL,
    slot             bigint      NOT NULL,
    signature        text        NOT NULL,
    mint             text        NOT NULL,
    fee_payer        text        NOT NULL,
    signers          smallint    NOT NULL,
    version          text        NOT NULL,
    cu_limit         bigint,
    cu_price_micro   bigint,
    v1_priority_fee  bigint,
    tip_account      text,
    tip_lamports     bigint,
    programs         text[]      NOT NULL,
    alts             text[]      NOT NULL,
    opens            text[]      NOT NULL,
    closes           integer     NOT NULL,
    transfers        integer     NOT NULL,
    instructions     smallint    NOT NULL,
    sol_round        smallint,
    evidence         bytea       NOT NULL,
    UNIQUE (signature, mint, at)
);
SELECT create_hypertable('community_wallet_fingerprints', by_range('at', INTERVAL '1 day'));
CREATE INDEX community_wallet_fingerprints_payer ON community_wallet_fingerprints (fee_payer, at DESC);
ALTER TABLE community_wallet_fingerprints SET (timescaledb.compress,
    timescaledb.compress_segmentby = 'mint', timescaledb.compress_orderby = 'at DESC, signature');
SELECT add_compression_policy('community_wallet_fingerprints', INTERVAL '3 days');
SELECT add_retention_policy('community_wallet_fingerprints', INTERVAL '60 days');

-- Where SOL went from those transactions (the first hop only): a sender's
-- SOL to someone else (`sol_out`, `tip` for Jito's tip accounts) and token
-- accounts closed with their rent sent to someone other than their owner
-- (`rent_return`; lamports unknown).
CREATE TABLE community_wallet_destinations (
    at         timestamptz NOT NULL,
    slot       bigint      NOT NULL,
    signature  text        NOT NULL,
    mint       text        NOT NULL,
    wallet     text        NOT NULL,
    dest       text        NOT NULL,
    kind       text        NOT NULL CHECK (kind IN ('sol_out', 'tip', 'rent_return')),
    lamports   bigint,
    evidence   bytea       NOT NULL,
    UNIQUE (signature, mint, wallet, dest, kind, at)
);
SELECT create_hypertable('community_wallet_destinations', by_range('at', INTERVAL '1 day'));
CREATE INDEX community_wallet_destinations_dest ON community_wallet_destinations (dest, at DESC);
CREATE INDEX community_wallet_destinations_wallet ON community_wallet_destinations (wallet, at DESC);
ALTER TABLE community_wallet_destinations SET (timescaledb.compress,
    timescaledb.compress_segmentby = 'kind', timescaledb.compress_orderby = 'at DESC, signature');
SELECT add_compression_policy('community_wallet_destinations', INTERVAL '3 days');
SELECT add_retention_policy('community_wallet_destinations', INTERVAL '60 days');

-- Each wallet's trading in each coin per UTC day, kept 400 days (the tape
-- itself 60): what later statistics need once the swaps are gone. Each day
-- is sealed (`community_wallet_day_seals`) while its swaps still exist, so
-- the figures keep their evidence after the swaps and their answers go.
CREATE MATERIALIZED VIEW community_wallet_coin_days WITH (timescaledb.continuous) AS
SELECT time_bucket(INTERVAL '1 day', at) AS day, wallet, mint,
       count(*) FILTER (WHERE buy) AS buys,
       count(*) FILTER (WHERE NOT buy) AS sells,
       coalesce(sum(wallet_sol_raw) FILTER (WHERE buy), 0) AS sol_in_raw,
       coalesce(sum(wallet_sol_raw) FILTER (WHERE NOT buy), 0) AS sol_out_raw,
       coalesce(sum(token_raw) FILTER (WHERE buy), 0) AS token_in_raw,
       coalesce(sum(token_raw) FILTER (WHERE NOT buy), 0) AS token_out_raw,
       min(slot) FILTER (WHERE buy) AS first_buy_slot,
       max(slot) FILTER (WHERE NOT buy) AS last_sell_slot,
       min(at) AS first_at,
       max(at) AS last_at
FROM community_wallet_swaps
GROUP BY 1, 2, 3
WITH NO DATA;
-- Refreshed over the last 10 days: a window may be read up to 7 days after
-- its graduation (community.wallets.max_age_h at most 168), plus a day's
-- bucket and the read's own delay.
SELECT add_continuous_aggregate_policy('community_wallet_coin_days',
    start_offset => INTERVAL '10 days', end_offset => INTERVAL '1 hour', schedule_interval => INTERVAL '1 hour');
SELECT add_retention_policy('community_wallet_coin_days', INTERVAL '400 days');

-- A day of the aggregate, sealed: the same per-wallet, per-coin figures
-- computed from the day's swaps once no more can arrive (10 days on), kept
-- as evidence (`evidence`) that outlives the swaps and their answers.
CREATE TABLE community_wallet_day_seals (
    day        date        PRIMARY KEY,
    rows       integer     NOT NULL,
    swaps      bigint      NOT NULL,
    evidence   bytea       NOT NULL,
    sealed_at  timestamptz NOT NULL
);

-- The settings, with their defaults (validated by the brain's settings list;
-- `mb settings set` changes them). Off until the owner turns it on.
INSERT INTO settings (key, value, updated_by) VALUES
    ('community.wallets.on', 'false', 'migration 9037'),
    ('community.wallets.daily_credits', '60000', 'migration 9037'),
    ('community.wallets.pool_minutes', '15', 'migration 9037'),
    ('community.wallets.curve_minutes', '5', 'migration 9037'),
    ('community.wallets.max_age_h', '48', 'migration 9037')
ON CONFLICT (key) DO NOTHING;

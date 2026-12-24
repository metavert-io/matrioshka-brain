-- Community edition: the Brain Cam's live chain watch. Coins that graduate
-- from pump.fun to PumpSwap (read from Solana as they happen), the brain's
-- looks at each one 15 minutes, 1 hour and 6 hours later, its short written
-- takes, money moving in and out of the pools System 1 watches, the day's
-- Helius credits this work spent, and where each poll left off.

-- One row per graduation: the transaction that created the canonical pool
-- (stored as evidence) and what that pool started with.
CREATE TABLE community_graduations (
    pool          text          PRIMARY KEY,
    mint          text          NOT NULL,
    signature     text          NOT NULL UNIQUE,
    slot          bigint        NOT NULL,
    graduated_at  timestamptz   NOT NULL,
    seen_at       timestamptz   NOT NULL DEFAULT now(),
    symbol        text,
    name          text,
    decimals      smallint,
    base_raw      numeric(20,0) NOT NULL,
    quote_raw     numeric(20,0) NOT NULL,
    base_vault    text          NOT NULL,
    quote_vault   text          NOT NULL,
    lp_mint       text          NOT NULL,
    evidence      bytea,
    -- The coin's mint as read at graduation (authorities, what can block a
    -- sale, supply) and that read's evidence.
    mint_facts    jsonb         NOT NULL DEFAULT '{}',
    mint_evidence bytea
);
CREATE INDEX community_graduations_at ON community_graduations (graduated_at DESC);

-- A look at a graduate: the facts read then (`facts`, plain numbers) and
-- the stored responses they came from (`evidence`, a list of hashes).
CREATE TABLE community_looks (
    pool      text        NOT NULL REFERENCES community_graduations (pool) ON DELETE CASCADE,
    stage     text        NOT NULL CHECK (stage IN ('15m', '1h', '6h')),
    at        timestamptz NOT NULL DEFAULT now(),
    facts     jsonb       NOT NULL,
    evidence  jsonb       NOT NULL DEFAULT '[]',
    PRIMARY KEY (pool, stage)
);
CREATE INDEX community_looks_at ON community_looks (at DESC);

-- The brain's take on a look: a few sentences by a small model from that
-- look's facts. `shown` only when every number in it is one of the facts
-- and it gives no advice; otherwise `why_hidden` says what was wrong.
CREATE TABLE community_takes (
    pool        text        NOT NULL,
    stage       text        NOT NULL,
    at          timestamptz NOT NULL DEFAULT now(),
    text        text        NOT NULL,
    model       text        NOT NULL,
    call_id     bigint,
    shown       boolean     NOT NULL,
    why_hidden  text,
    PRIMARY KEY (pool, stage)
);
CREATE INDEX community_takes_at ON community_takes (at DESC);

-- SOL flowing into or out of a watched pool between two reads, or a pool
-- losing a large share of its SOL within minutes.
CREATE TABLE community_moves (
    id          bigserial        PRIMARY KEY,
    pool        text             NOT NULL,
    kind        text             NOT NULL CHECK (kind IN ('inflow', 'outflow', 'drop')),
    at          timestamptz      NOT NULL DEFAULT now(),
    sol         double precision NOT NULL,
    share       double precision NOT NULL,
    before_sol  double precision NOT NULL,
    after_sol   double precision NOT NULL,
    window_s    integer          NOT NULL,
    slot        bigint,
    evidence    bytea
);
CREATE INDEX community_moves_at ON community_moves (at DESC);
CREATE INDEX community_moves_pool ON community_moves (pool, at DESC);

-- Helius credits this work spent per UTC day (its own daily cap).
CREATE TABLE community_chain_days (
    day      date   PRIMARY KEY,
    credits  bigint NOT NULL DEFAULT 0
);

-- Where a poll left off (the newest signature seen).
CREATE TABLE community_cursors (
    name   text        PRIMARY KEY,
    value  text        NOT NULL,
    at     timestamptz NOT NULL DEFAULT now()
);

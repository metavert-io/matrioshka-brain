-- Community edition: "Ask the Brain" (beta). Signed-in holders ask the brain
-- questions about the Solana data it keeps; each wallet has a daily number of
-- asks in proportion to its share of MATRIOSHKA (at least one for a holder),
-- under a site-wide daily cap on asks and on model spend.

-- A wallet's share-based allowance, fixed the first time it is worked out in
-- a UTC day (its holding read from Solana then). `allowance` is the
-- share-based number; a tester's extra asks are applied when it is read, so a
-- wallet added to the test list during the day gets them at once.
CREATE TABLE community_ask_allowances (
    day          date             NOT NULL,
    wallet       text             NOT NULL,
    held         double precision NOT NULL,
    staked       double precision NOT NULL,
    circulating  double precision NOT NULL,
    share        double precision NOT NULL,
    allowance    integer          NOT NULL,
    tester       boolean          NOT NULL DEFAULT false,
    why          text,
    at           timestamptz      NOT NULL DEFAULT now(),
    PRIMARY KEY (day, wallet)
);

-- A holder's conversations and their turns. Only the wallet that asked can
-- read or delete them; they are deleted 90 days after their last turn.
CREATE TABLE community_ask_conversations (
    id          bigserial   PRIMARY KEY,
    wallet      text        NOT NULL,
    title       text        NOT NULL,
    created_at  timestamptz NOT NULL DEFAULT now(),
    updated_at  timestamptz NOT NULL DEFAULT now()
);
CREATE INDEX community_ask_conversations_wallet ON community_ask_conversations (wallet, updated_at DESC);
CREATE INDEX community_ask_conversations_updated ON community_ask_conversations (updated_at);

-- One question and its answer. `answer` is the checked text shown to the
-- holder; `raw` the model's own words before the checks (kept for review,
-- never served); `evidence` what the brain read for it; `flagged` what the
-- checks marked or removed; `held_back` why the whole answer was withheld.
CREATE TABLE community_ask_turns (
    id                  bigserial        PRIMARY KEY,
    conversation        bigint           NOT NULL REFERENCES community_ask_conversations (id) ON DELETE CASCADE,
    wallet              text             NOT NULL,
    at                  timestamptz      NOT NULL DEFAULT now(),
    question            text             NOT NULL,
    about               text,
    answer              text,
    raw                 text,
    state               text             NOT NULL DEFAULT 'running'
                                         CHECK (state IN ('running', 'done', 'failed', 'held')),
    evidence            jsonb            NOT NULL DEFAULT '[]',
    flagged             jsonb            NOT NULL DEFAULT '[]',
    chart               jsonb,
    held_back           text,
    error               text,
    rounds              integer          NOT NULL DEFAULT 0,
    tool_calls          integer          NOT NULL DEFAULT 0,
    input_tokens        bigint           NOT NULL DEFAULT 0,
    output_tokens       bigint           NOT NULL DEFAULT 0,
    cache_write_tokens  bigint           NOT NULL DEFAULT 0,
    cache_read_tokens   bigint           NOT NULL DEFAULT 0,
    cost_usd            double precision NOT NULL DEFAULT 0,
    model               text             NOT NULL,
    counted             boolean          NOT NULL DEFAULT false
);
CREATE INDEX community_ask_turns_conversation ON community_ask_turns (conversation, id);
CREATE INDEX community_ask_turns_at ON community_ask_turns (at);
CREATE INDEX community_ask_turns_wallet_at ON community_ask_turns (wallet, at);

-- What each ask counted and cost, kept when its conversation is deleted (so
-- deleting history never gives asks or budget back). `turn` names the turn
-- it was counted for and stays when the turn is gone (no foreign key): an ask
-- still running when its conversation is deleted keeps adding its cost here.
CREATE TABLE community_ask_spend (
    id         bigserial        PRIMARY KEY,
    turn       bigint,
    day        date             NOT NULL,
    wallet     text             NOT NULL,
    at         timestamptz      NOT NULL DEFAULT now(),
    counted    boolean          NOT NULL DEFAULT true,
    cost_usd   double precision NOT NULL DEFAULT 0
);
CREATE INDEX community_ask_spend_day ON community_ask_spend (day, wallet);
CREATE UNIQUE INDEX community_ask_spend_turn ON community_ask_spend (turn) WHERE turn IS NOT NULL;

-- The views the `query` tool reads: the public Brain Cam's data, no wallet
-- and nothing a holder wrote. The tool builds its SQL from a fixed list of
-- these views and their columns; the model never writes SQL.
CREATE VIEW ask_graduations AS
SELECT g.pool, g.mint, g.symbol, g.graduated_at,
       g.quote_raw::float8 / 1e9 AS sol_start
FROM community_graduations g;

CREATE VIEW ask_looks AS
SELECT l.pool, g.symbol, l.stage, l.at,
       (l.facts->>'minutes')::float8 AS minutes,
       (l.facts->>'sol_start')::float8 AS sol_start,
       (l.facts->>'sol')::float8 AS sol,
       CASE WHEN (l.facts->>'sol_start')::float8 > 0 AND l.facts->>'sol' IS NOT NULL
            THEN round(((((l.facts->>'sol')::float8 - (l.facts->>'sol_start')::float8)
                         / (l.facts->>'sol_start')::float8) * 100)::numeric, 1)::float8
       END AS sol_change_pct,
       (l.facts->>'trades')::float8 AS trades,
       (l.facts->>'trades_h1')::float8 AS trades_h1,
       (l.facts->>'top10_pct')::float8 AS top10_pct,
       (l.facts->>'top1_pct')::float8 AS top1_pct,
       (l.facts->>'reserve_usd')::float8 AS reserve_usd
FROM community_looks l JOIN community_graduations g ON g.pool = l.pool;

CREATE VIEW ask_checks AS
SELECT s.pool, coalesce(nullif(split_part(p.name, ' / ', 1), ''), g.symbol) AS symbol, s.at, s.pass AS passed,
       (SELECT r->>'rule' FROM jsonb_array_elements(CASE WHEN jsonb_typeof(s.rules) = 'array' THEN s.rules ELSE '[]'::jsonb END) r
         WHERE r->>'pass' = 'false' LIMIT 1) AS first_failed
FROM screens s
LEFT JOIN pools p ON p.address = s.pool
LEFT JOIN community_graduations g ON g.pool = s.pool;

CREATE VIEW ask_moves AS
SELECT m.pool, coalesce(nullif(split_part(p.name, ' / ', 1), ''), g.symbol) AS symbol, m.kind, m.at,
       m.sol, round((m.share * 100)::numeric, 1)::float8 AS share_pct, m.before_sol, m.after_sol
FROM community_moves m
LEFT JOIN pools p ON p.address = m.pool
LEFT JOIN community_graduations g ON g.pool = m.pool;

CREATE VIEW ask_coin_checks AS
SELECT c.mint, c.result->'coin'->>'symbol' AS symbol, c.at,
       c.result->'verdict'->>'state' AS verdict,
       (c.result->'pool'->>'sol')::float8 AS pool_sol,
       (c.result->'holders'->>'top10_pct')::float8 AS top10_pct
FROM community_checks c;

-- A role that may read those views and nothing else: each query runs as it
-- (SET LOCAL ROLE) in a read-only transaction with a time limit. Made only
-- where the database user may make roles (a superuser in development and in
-- the production container); elsewhere the queries run read-only as the
-- user, and the migration still succeeds.
DO $$
BEGIN
    IF EXISTS (SELECT 1 FROM pg_roles WHERE rolname = current_user AND (rolsuper OR rolcreaterole)) THEN
        IF NOT EXISTS (SELECT 1 FROM pg_roles WHERE rolname = 'mb_ask_reader') THEN
            CREATE ROLE mb_ask_reader NOLOGIN;
        END IF;
    END IF;
    IF EXISTS (SELECT 1 FROM pg_roles WHERE rolname = 'mb_ask_reader') THEN
        BEGIN
            EXECUTE 'GRANT USAGE ON SCHEMA public TO mb_ask_reader';
            EXECUTE 'GRANT SELECT ON ask_graduations, ask_looks, ask_checks, ask_moves, ask_coin_checks TO mb_ask_reader';
            IF NOT pg_has_role(current_user, 'mb_ask_reader', 'MEMBER') THEN
                EXECUTE format('GRANT mb_ask_reader TO %I', current_user);
            END IF;
        EXCEPTION WHEN insufficient_privilege THEN
            RAISE NOTICE 'mb_ask_reader: grants skipped (%)', SQLERRM;
        END;
    END IF;
END
$$;

-- pump-matrioshka (the community edition): staked MATRIOSHKA holders vote on
-- what the brain researches next. Fork-only, numbered 9000+ so upstream
-- migrations added later (0076, …) still apply after it (sqlx applies any
-- migration it hasn't recorded, in version order; the store's
-- `upstream_migration_after_9000_still_applies` test proves it).
--
-- A round opens at a UTC multiple of `community.round_hours` with a stake
-- snapshot (one getProgramAccounts per Streamflow pool, raw responses kept
-- as evidence); every vote's weight comes from that snapshot. The settings
-- in force are frozen into the round when it opens, so a change applies from
-- the next round. Closing is idempotent (guarded by state); the research is
-- claimed once (guarded by research_state).

CREATE TABLE community_rounds (
    id                        bigint PRIMARY KEY,
    opens_at                  timestamptz NOT NULL,
    closes_at                 timestamptz NOT NULL,
    opened_at                 timestamptz NOT NULL,
    settings                  jsonb NOT NULL,
    state                     text NOT NULL DEFAULT 'open'
        CHECK (state IN ('open', 'researching', 'done', 'deferred', 'no_quorum', 'failed')),
    closed_at                 timestamptz,
    tally                     jsonb,
    quorum                    jsonb,
    winner_candidate_id       bigint,
    -- What was researched: the winner's agenda item, or (no quorum) the
    -- brain's own top item.
    research_kind             text CHECK (research_kind IN ('winner', 'brain_top')),
    research_agenda_id        bigint,
    research_state            text
        CHECK (research_state IN ('pending', 'running', 'done', 'deferred', 'failed', 'none')),
    research_attempts         integer NOT NULL DEFAULT 0,
    research_next_at          timestamptz,
    deferred_since            timestamptz,
    research_started_at       timestamptz,
    research_done_at          timestamptz,
    research_conversation_id  bigint,
    research_detail           text,
    -- The chat conversation the question screens are billed under.
    screen_conversation_id    bigint,
    CHECK (closes_at > opens_at)
);
CREATE UNIQUE INDEX community_rounds_one_open ON community_rounds ((true)) WHERE state = 'open';
CREATE INDEX community_rounds_research ON community_rounds (research_state) WHERE research_state IN ('pending', 'running', 'deferred');

CREATE TABLE community_snapshots (
    round_id      bigint PRIMARY KEY REFERENCES community_rounds (id),
    network       text NOT NULL,
    mint          text NOT NULL,
    decimals      integer NOT NULL,
    slot          bigint NOT NULL,
    at            timestamptz NOT NULL,
    total_weight  double precision NOT NULL,
    stakers       integer NOT NULL,
    -- Per configured pool: days, address, tier weight, whether it was used
    -- (or why not), the pool's own unstake period and total stake, entries
    -- seen and counted, the evidence hash of its raw response.
    pools         jsonb NOT NULL,
    taken_at      timestamptz NOT NULL DEFAULT now()
);

CREATE TABLE community_weights (
    round_id  bigint NOT NULL REFERENCES community_rounds (id),
    wallet    text NOT NULL,
    weight    double precision NOT NULL,
    stakes    jsonb NOT NULL,
    PRIMARY KEY (round_id, wallet)
);

CREATE TABLE community_candidates (
    id            bigserial PRIMARY KEY,
    round_id      bigint NOT NULL REFERENCES community_rounds (id),
    kind          text NOT NULL CHECK (kind IN ('agenda', 'question')),
    agenda_id     bigint,
    question_id   bigint,
    title         text NOT NULL,
    detail        text,
    subject       text,
    submitted_by  text,
    hidden        boolean NOT NULL DEFAULT false,
    hidden_at     timestamptz,
    hidden_by     text,
    created_at    timestamptz NOT NULL DEFAULT now(),
    UNIQUE (round_id, agenda_id)
);
CREATE INDEX community_candidates_round ON community_candidates (round_id, id);

CREATE TABLE community_questions (
    id            bigserial PRIMARY KEY,
    round_id      bigint NOT NULL REFERENCES community_rounds (id),
    wallet        text NOT NULL,
    text          text NOT NULL,
    state         text NOT NULL CHECK (state IN ('candidate', 'refused', 'hidden')),
    reason        text,
    -- 'rules' (refused before any model call; doesn't use the wallet's
    -- question for the round) or 'model:<id>'.
    screened_by   text NOT NULL,
    call_id       bigint,
    candidate_id  bigint REFERENCES community_candidates (id),
    created_at    timestamptz NOT NULL DEFAULT now()
);
CREATE INDEX community_questions_round_wallet ON community_questions (round_id, wallet);

CREATE TABLE community_votes (
    round_id      bigint NOT NULL REFERENCES community_rounds (id),
    wallet        text NOT NULL,
    candidate_id  bigint NOT NULL REFERENCES community_candidates (id),
    weight        double precision NOT NULL,
    created_at    timestamptz NOT NULL DEFAULT now(),
    updated_at    timestamptz NOT NULL DEFAULT now(),
    PRIMARY KEY (round_id, wallet)
);
CREATE INDEX community_votes_candidate ON community_votes (candidate_id);

-- Sign in with Solana: a nonce is used once, within ten minutes.
CREATE TABLE community_nonces (
    nonce       text PRIMARY KEY,
    wallet      text NOT NULL,
    message     text NOT NULL,
    issued_at   timestamptz NOT NULL,
    expires_at  timestamptz NOT NULL,
    used_at     timestamptz
);
CREATE INDEX community_nonces_expires ON community_nonces (expires_at);

-- Sessions: only an HMAC of the cookie's random token is kept.
CREATE TABLE community_sessions (
    token_hash  bytea PRIMARY KEY,
    wallet      text NOT NULL,
    created_at  timestamptz NOT NULL,
    expires_at  timestamptz NOT NULL,
    revoked_at  timestamptz
);
CREATE INDEX community_sessions_expires ON community_sessions (expires_at);

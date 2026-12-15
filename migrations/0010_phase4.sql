-- Phase 4: the brain as an agent's substrate. Discovery candidates and their
-- screens, attention changes, the knowledge store (claims), the agenda,
-- memos, agent keys, owner settings and policy proposals.
--
-- Evidence references are JSON objects {"hash": "<64 hex>", "index": n,
-- "path": "/json/pointer"} (index and path optional), kept in JSONB arrays.

-- Pools discovery found, deduplicated by pool, with why.
CREATE TABLE candidates (
    pool         text PRIMARY KEY,
    mint         text NOT NULL,
    found_at     timestamptz NOT NULL DEFAULT now(),
    found_by     text[] NOT NULL DEFAULT '{}',
    evidence     jsonb NOT NULL DEFAULT '[]',
    screened_at  timestamptz
);
CREATE INDEX candidates_unscreened ON candidates (found_at) WHERE screened_at IS NULL;
CREATE INDEX candidates_mint ON candidates (mint);

-- Every screen run: the config it ran under, each rule's verdict and the
-- facts the rules read (each with its evidence).
CREATE TABLE screens (
    id           bigserial PRIMARY KEY,
    pool         text NOT NULL,
    mint         text NOT NULL,
    at           timestamptz NOT NULL DEFAULT now(),
    config_hash  text NOT NULL,
    pass         boolean NOT NULL,
    rules        jsonb NOT NULL,
    facts        jsonb NOT NULL
);
CREATE INDEX screens_pool_at ON screens (pool, at DESC);
CREATE INDEX screens_at ON screens (at DESC);

-- Tier changes made by the attention allocator, with the score and reason.
CREATE TABLE attention_log (
    at         timestamptz NOT NULL DEFAULT now(),
    pool       text NOT NULL,
    tier_from  text NOT NULL,
    tier_to    text NOT NULL,
    score      double precision NOT NULL,
    reason     text NOT NULL
);
CREATE INDEX attention_log_at ON attention_log (at DESC);
CREATE INDEX attention_log_pool ON attention_log (pool, at DESC);

-- The knowledge store. A claim says something about a subject ("pool:<addr>",
-- "token:<mint>", "market") under a key, valid over an interval, with the
-- evidence it rests on and who wrote it. A newer claim supersedes an older one.
CREATE TABLE claims (
    id             bigserial PRIMARY KEY,
    subject        text NOT NULL,
    key            text NOT NULL,
    kind           text NOT NULL CHECK (kind IN ('observed', 'computed', 'reported', 'inferred')),
    value          jsonb NOT NULL,
    valid_from     timestamptz NOT NULL,
    valid_to       timestamptz,
    confidence     real NOT NULL DEFAULT 1 CHECK (confidence >= 0 AND confidence <= 1),
    evidence       jsonb NOT NULL CHECK (jsonb_typeof(evidence) = 'array' AND jsonb_array_length(evidence) > 0),
    superseded_by  bigint REFERENCES claims (id),
    author         text NOT NULL,
    session        text,
    model          text,
    source         text NOT NULL,
    created_at     timestamptz NOT NULL DEFAULT now()
);
CREATE INDEX claims_subject_key ON claims (subject, key, valid_from DESC);
CREATE INDEX claims_author ON claims (author, created_at DESC);

-- Agents' bearer keys (stored as blake3 hashes) and what each may do.
CREATE TABLE agent_keys (
    name          text PRIMARY KEY,
    token_hash    bytea UNIQUE NOT NULL,
    scopes        text[] NOT NULL,
    created_at    timestamptz NOT NULL DEFAULT now(),
    revoked_at    timestamptz,
    last_used_at  timestamptz
);

-- What deserves an agent's look. One open item per subject and kind.
CREATE TABLE agenda (
    id             bigserial PRIMARY KEY,
    subject        text NOT NULL,
    kind           text NOT NULL,
    reason         text NOT NULL,
    score          double precision NOT NULL,
    evidence       jsonb NOT NULL DEFAULT '[]',
    created_at     timestamptz NOT NULL DEFAULT now(),
    expires_at     timestamptz NOT NULL,
    state          text NOT NULL DEFAULT 'open' CHECK (state IN ('open', 'done', 'dismissed', 'expired')),
    claimed_by     text,
    claimed_until  timestamptz,
    done_at        timestamptz,
    done_by        text,
    outcome        jsonb
);
CREATE UNIQUE INDEX agenda_one_open ON agenda (subject, kind) WHERE state = 'open';
CREATE INDEX agenda_state_score ON agenda (state, score DESC);

-- Memos agents submitted. Only grounded memos are shown as grounded; a
-- rejected submission keeps its failures.
CREATE TABLE memos (
    id           bigserial PRIMARY KEY,
    subject      text NOT NULL,
    title        text NOT NULL,
    body         jsonb NOT NULL,
    grounded     boolean NOT NULL,
    failures     jsonb NOT NULL DEFAULT '[]',
    numbers      integer NOT NULL DEFAULT 0,
    author       text NOT NULL,
    session      text,
    model        text,
    agenda_id    bigint REFERENCES agenda (id),
    supersedes   bigint REFERENCES memos (id),
    reads        integer NOT NULL DEFAULT 0,
    fed_policy   text,
    created_at   timestamptz NOT NULL DEFAULT now()
);
CREATE INDEX memos_subject ON memos (subject, created_at DESC);
CREATE INDEX memos_created ON memos (created_at DESC);

-- Owner settings and the mandate, as JSON values by key.
CREATE TABLE settings (
    key         text PRIMARY KEY,
    value       jsonb NOT NULL,
    updated_at  timestamptz NOT NULL DEFAULT now(),
    updated_by  text NOT NULL
);

-- Policies agents proposed: the checks, the replay result, the decision.
-- The policy itself lives in `policies` once accepted (by name and hash).
CREATE TABLE proposals (
    id           bigserial PRIMARY KEY,
    policy_name  text NOT NULL,
    policy_hash  text,
    body         jsonb NOT NULL,
    author       text NOT NULL,
    session      text,
    model        text,
    memo_id      bigint REFERENCES memos (id),
    screen_id    bigint REFERENCES screens (id),
    agenda_id    bigint REFERENCES agenda (id),
    evidence     jsonb NOT NULL DEFAULT '[]',
    checks       jsonb NOT NULL,
    sim          jsonb,
    warnings     jsonb NOT NULL DEFAULT '[]',
    accepted     boolean NOT NULL,
    created_at   timestamptz NOT NULL DEFAULT now()
);
CREATE INDEX proposals_created ON proposals (created_at DESC);
CREATE INDEX proposals_name ON proposals (policy_name);

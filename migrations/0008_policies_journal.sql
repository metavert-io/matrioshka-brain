-- Phase 3: policies (as the owner loaded them) and the engine's journal as
-- shipped by the brain's tailer.

-- Every version of every policy, content-addressed.
CREATE TABLE policies (
    name TEXT NOT NULL,
    version INTEGER NOT NULL,
    hash BYTEA NOT NULL UNIQUE,
    body JSONB NOT NULL,
    loaded_at TIMESTAMPTZ NOT NULL DEFAULT now(),
    PRIMARY KEY (name, version)
);

-- What the owner wants for each policy name: the version to run and
-- whether it is running ("active", "suspended", "removed").
CREATE TABLE policy_intent (
    name TEXT PRIMARY KEY,
    hash BYTEA NOT NULL,
    state TEXT NOT NULL,
    reason TEXT NOT NULL DEFAULT '',
    updated_at TIMESTAMPTZ NOT NULL DEFAULT now()
);

-- Journal records (all but input batches), one row per record, keyed by the
-- journal's own seq. `record` is the record as JSON.
CREATE TABLE journal (
    seq BIGINT PRIMARY KEY,
    kind TEXT NOT NULL,
    at TIMESTAMPTZ NOT NULL,
    policy TEXT,
    instrument INTEGER,
    record JSONB NOT NULL
);
CREATE INDEX journal_kind_at ON journal (kind, at DESC);
CREATE INDEX journal_policy_at ON journal (policy, at DESC);

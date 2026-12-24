-- Community edition: the strategy lab on paper and the public "called it"
-- record.
--
-- The strategy lab: a holder who stakes MATRIOSHKA writes a plain rule; a
-- small model turns it into a typed rule (validated in code, then shown back
-- in words built in code), the holder confirms it, and the brain replays it
-- over the graduates it recorded, each decision from facts recorded at or
-- before its time. A strategy can then be followed on paper: the same rule
-- on new graduations as they arrive, each paper trade written down when the
-- brain decided it. Everything here is private to its wallet; a run is
-- public only when its owner shares it (a share card, `community_shares`).
--
-- The record: every flag the brain recorded (its verdict at graduation, its
-- check 15 minutes later, its shown takes) with its seal and what happened
-- next. The verdicts at graduation become Proof of Foresight records too
-- (`community:verdict.<id>`, crates/store/src/community_receipts.rs).

-- A verdict is named by a number of its own (its key is its pool), so its
-- record reads community:verdict.<id>. Existing verdicts are numbered in the
-- order they are stored.
ALTER TABLE community_fast_verdicts ADD COLUMN id bigserial;
CREATE UNIQUE INDEX community_fast_verdicts_id ON community_fast_verdicts (id);

-- A holder's strategy: their words (private: never shown to anyone else, never
-- in a share), the typed rule the model read from them (`mb-lab-rule/1`,
-- validated in code; null when it couldn't be read, then `refusal` says
-- why), the rule in words (built in code from `rule`), the model's notes on
-- how it read the words, and when the holder confirmed it.
CREATE TABLE community_lab_strategies (
    id            bigserial   PRIMARY KEY,
    wallet        text        NOT NULL,
    created_at    timestamptz NOT NULL,
    used_at       timestamptz NOT NULL,
    text          text        NOT NULL,
    rule          jsonb,
    words         text,
    refusal       text,
    notes         jsonb       NOT NULL DEFAULT '[]',
    confirmed_at  timestamptz,
    model         text,
    call_id       bigint
);
CREATE INDEX community_lab_strategies_wallet ON community_lab_strategies (wallet, created_at DESC);
CREATE INDEX community_lab_strategies_used ON community_lab_strategies (used_at);

-- A replay of a strategy over a window of recorded graduations: its results
-- (summary, trades, what wasn't entered and why). `share` once the owner
-- shared it (taken down with the share: set null).
CREATE TABLE community_lab_runs (
    id        bigserial   PRIMARY KEY,
    strategy  bigint      NOT NULL REFERENCES community_lab_strategies (id) ON DELETE CASCADE,
    wallet    text        NOT NULL,
    at        timestamptz NOT NULL,
    from_at   timestamptz NOT NULL,
    to_at     timestamptz NOT NULL,
    result    jsonb       NOT NULL,
    share     text        REFERENCES community_shares (id) ON DELETE SET NULL
);
CREATE INDEX community_lab_runs_strategy ON community_lab_runs (strategy, at DESC);
CREATE INDEX community_lab_runs_wallet ON community_lab_runs (wallet, at DESC);

-- What each wallet used in a UTC day: rules read by the model and replays
-- run, counted when they start (deleting a strategy gives nothing back).
CREATE TABLE community_lab_days (
    day     date    NOT NULL,
    wallet  text    NOT NULL,
    parses  integer NOT NULL DEFAULT 0,
    runs    integer NOT NULL DEFAULT 0,
    PRIMARY KEY (day, wallet)
);

-- Following a strategy on paper: from `started_at` until `ends_at` (or the
-- holder stops it), the rule runs on each new graduate as the brain records
-- it. `checked_at`: the follow job's last pass over it.
CREATE TABLE community_lab_follows (
    strategy    bigint      PRIMARY KEY REFERENCES community_lab_strategies (id) ON DELETE CASCADE,
    wallet      text        NOT NULL,
    started_at  timestamptz NOT NULL,
    ends_at     timestamptz NOT NULL,
    stopped_at  timestamptz,
    checked_at  timestamptz
);
CREATE INDEX community_lab_follows_wallet ON community_lab_follows (wallet);

-- A followed strategy's paper trades, one per coin: when the rule's facts
-- were all recorded (`decided_at`) and when the follow job wrote the trade
-- down (`recorded_at`, never before it was decided); the exit likewise.
-- Prices are the pool's SOL per raw token; `sol_back` is what one SOL put in
-- at entry came back as at the exit, after PumpSwap's fees and the trade's
-- own price impact. Written once each; never changed after.
CREATE TABLE community_lab_trades (
    strategy          bigint      NOT NULL REFERENCES community_lab_strategies (id) ON DELETE CASCADE,
    pool              text        NOT NULL,
    mint              text        NOT NULL,
    symbol            text,
    stage             text        NOT NULL,
    decided_at        timestamptz NOT NULL,
    entry_sol         double precision NOT NULL,
    entry_price       double precision NOT NULL,
    facts             jsonb       NOT NULL DEFAULT '{}',
    recorded_at       timestamptz NOT NULL,
    exit_at           timestamptz,
    exit_reason       text,
    exit_price        double precision,
    sol_back          double precision,
    exit_recorded_at  timestamptz,
    PRIMARY KEY (strategy, pool),
    CHECK (recorded_at >= decided_at),
    CHECK (exit_recorded_at IS NULL OR exit_recorded_at >= exit_at)
);
CREATE INDEX community_lab_trades_recorded ON community_lab_trades (strategy, recorded_at DESC);

-- The settings, with their defaults (validated by the brain's settings list;
-- `mb settings set` changes them).
INSERT INTO settings (key, value, updated_by) VALUES
    ('community.lab.on', 'true', 'migration 9018'),
    ('community.lab.runs_per_day', '5', 'migration 9018'),
    ('community.lab.parses_per_day', '10', 'migration 9018'),
    ('community.lab.daily_usd', '0.5', 'migration 9018'),
    ('community.lab.max_days', '14', 'migration 9018'),
    ('community.lab.follows_per_wallet', '3', 'migration 9018'),
    ('community.lab.follow_days', '14', 'migration 9018'),
    ('community.lab.record_days', '14', 'migration 9018')
ON CONFLICT (key) DO NOTHING;

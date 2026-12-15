-- Phase 5 (5.15): the paper tournament. Models enter through the registry
-- (stage `trial`); rule-search candidates enter as proposals and are
-- recorded here. The brain computes each entrant's stressed replay on a
-- cadence and keeps the latest in `tournament_standings`.

-- Rule-search candidates entered in the tournament, by their policy.
CREATE TABLE tournament_entrants (
    policy_name  text PRIMARY KEY,
    -- The candidate's id (8 hex: its parameters' hash, as `mb search`
    -- names it).
    search_id    text NOT NULL,
    proposal_id  bigint,
    author       text NOT NULL,
    entered_at   timestamptz NOT NULL DEFAULT now(),
    -- Set when it leaves (its policy removed or expired).
    left_at      timestamptz,
    left_reason  text
);

-- The latest standing of each entrant (and promoted model) the
-- tournament judges. Replaced on each pass.
CREATE TABLE tournament_standings (
    -- The entrant judged: `model:<hash>` (all its policies together) or
    -- `policy:<name>` (a rule-search entrant).
    subject      text PRIMARY KEY,
    -- Its policies.
    policies     text[] NOT NULL DEFAULT '{}',
    -- entrant | promoted
    role         text NOT NULL CHECK (role IN ('entrant', 'promoted')),
    -- model | search
    kind         text NOT NULL,
    model_hash   text,
    -- The period judged (µs): from entry (or promotion) to the pass.
    from_us      bigint NOT NULL,
    to_us        bigint NOT NULL,
    currency     text NOT NULL,
    p90_delay_s  double precision NOT NULL,
    -- The stressed replay at the p90 delay (figures, sell-offs, trades).
    stressed     jsonb,
    -- The promotion rule's answer (entrants) or the demotion check.
    verdict      jsonb,
    -- Why there is no replay (no event log, a policy that no longer
    -- compiles).
    error        text,
    computed_at  timestamptz NOT NULL DEFAULT now()
);

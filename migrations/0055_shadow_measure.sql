-- Phase 6 (6.9): shadow mode. For sampled paper intents the brain builds
-- the real transaction and asks mainnet to simulate it (never signed, never
-- sent); one row per intent that reached the shadow, beside its paper fill.
CREATE TABLE shadow_sims (
    id              bigserial PRIMARY KEY,
    -- The intent (journal id; unique within a journal) and when it was
    -- decided (µs), which together identify it across journals.
    intent          bigint NOT NULL,
    decided_us      bigint NOT NULL,
    policy          text NOT NULL,
    instrument      integer NOT NULL,
    side            text NOT NULL CHECK (side IN ('buy', 'sell')),
    reason          text NOT NULL,
    simulated_at    timestamptz NOT NULL DEFAULT now(),
    -- ok | failed (simulated) | skipped (by design: budget, route, no
    -- holder…) | error (rpc, build…)
    outcome         text NOT NULL CHECK (outcome IN ('ok', 'failed', 'skipped', 'error')),
    -- Why it failed, was skipped or errored ('' when ok), and more.
    why             text NOT NULL DEFAULT '',
    detail          text NOT NULL DEFAULT '',
    -- payer | holder: whose transaction it ran as.
    simulated_as    text NOT NULL DEFAULT '',
    -- The paper fill.
    paper_ok        boolean NOT NULL,
    paper_failure   text NOT NULL DEFAULT '',
    paper_in        bigint NOT NULL,
    paper_out       bigint NOT NULL,
    paper_fees      bigint NOT NULL,
    -- The program's own amounts (the swap event), when simulated and ok.
    sim_in          bigint,
    sim_out         bigint,
    sim_fees        bigint,
    -- The owner's asset balance change in the simulation.
    balance_change  bigint,
    -- (sim - paper) / paper in bps; positive = the chain gives more out /
    -- charges more fees.
    out_diff_bps    double precision,
    fees_diff_bps   double precision,
    compute_units   bigint,
    compute_limit   bigint,
    intent_slot     bigint NOT NULL,
    sim_slot        bigint,
    rpc_calls       integer NOT NULL DEFAULT 0,
    UNIQUE (intent, decided_us)
);
CREATE INDEX shadow_sims_at ON shadow_sims (simulated_at DESC);

-- Phase 6 (6.7): round trips from where the brain runs to the RPC and the
-- senders (labels only, never URLs), N samples per method.
CREATE TABLE rpc_latency (
    id           bigserial PRIMARY KEY,
    measured_at  timestamptz NOT NULL DEFAULT now(),
    target       text NOT NULL,
    method       text NOT NULL,
    samples      integer NOT NULL,
    ok           integer NOT NULL,
    p50_ms       double precision,
    p90_ms       double precision,
    min_ms       double precision,
    max_ms       double precision,
    error        text
);
CREATE INDEX rpc_latency_at ON rpc_latency (measured_at DESC);

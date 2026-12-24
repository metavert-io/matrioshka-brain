-- Wallet Forensics' bubble maps (docs/ownership-2.md §7b): the recent
-- reports each run can show, counted once by the run job, and the coins
-- holders (and the owner) asked to have read.

-- Every coin on a run's tape (so a page can say whether a coin is in the
-- latest run yet); for the newest graduates whose early windows are read,
-- also what their bubble map shows in small. `full_map` counts every link
-- of the run; `paper_map` only paper trails, chosen and counted as if no
-- behavioural link existed, for callers who don't see coordination not yet
-- validated. Both: {"money":{"wallets","clusters"},"together":{…}|null,
-- "bubbles":[[SOL in, money cluster, together cluster],…]}. Null for a coin
-- that is only on the tape. A run from before this table has no rows.
CREATE TABLE community_forensics_run_coins (
    run_id        bigint      NOT NULL REFERENCES community_forensics_runs (id) ON DELETE CASCADE,
    mint          text        NOT NULL,
    symbol        text,
    graduated_at  timestamptz NOT NULL,
    buyers        integer,
    full_map      jsonb,
    paper_map     jsonb,
    PRIMARY KEY (run_id, mint)
);

-- Coins asked for: at most one row per coin and UTC day (the first asker's:
-- asking again for the same coin that day costs nobody anything), `wallet`
-- the asking wallet or 'owner'. Never shown to anyone: it orders the reading
-- (requested windows first) and counts a wallet's day.
CREATE TABLE community_wallet_requests (
    mint          text        NOT NULL,
    day           date        NOT NULL,
    wallet        text        NOT NULL,
    requested_at  timestamptz NOT NULL,
    PRIMARY KEY (mint, day)
);
CREATE INDEX community_wallet_requests_day ON community_wallet_requests (day, wallet);

INSERT INTO settings (key, value, updated_by) VALUES
    ('community.wallets.requests_per_wallet', '3', 'migration 9048'),
    ('community.wallets.request_credits', '10000', 'migration 9048')
ON CONFLICT (key) DO NOTHING;

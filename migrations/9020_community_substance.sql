-- Community edition: the substance check.
-- It cross-references "pure" narratives (just an idea or a framing) with
-- things that have observable GitHub activity. For each coin with real
-- trading whose narrative the brain has read: is there code behind it?
--
-- Four classes, each with its evidence:
--   pure            the coin doesn't claim to be software and links no repo;
--   claims_no_code  it claims a product (or links GitHub), but no code of
--                   its own was found (no repo, no source files, a fork, a
--                   copy that arrived all at once, or code that is something
--                   else);
--   code            a linked repo with real code that predates the coin or
--                   has history, but nothing from the project names this
--                   coin (it may only use the project's name);
--   developer       as code, and the project itself names this coin's mint
--                   (its repo, or the site the repo calls its home).
-- Fees sent to a GitHub account through pump.fun's fee sharing, and whether
-- that account ever claimed, are shown as facts; they never make a coin
-- `developer` on their own (claims aren't per coin, and copycats send fees
-- to the same developer).
-- Settings under community.substance.*, seeded at the end.

-- One row per coin checked. `facts` holds every fact found (each read's
-- outcome too), `verdict` the model's validated reading of the README and
-- file layout against the coin's claim (enums and one checked line), `words`
-- the summary built in code from the facts, `evidence` what each fact rests
-- on (stored evidence hashes, links to GitHub and Solana). A `failed` row
-- is tried again later; `done` ones again once at `next_at` (fees get
-- claimed and repos change after a launch).
CREATE TABLE community_coin_substance (
    mint          text        PRIMARY KEY,
    pool          text,
    started_at    timestamptz NOT NULL,
    state         text        NOT NULL CHECK (state IN ('done', 'failed')),
    class         text        CHECK (class IS NULL OR class IN ('pure', 'claims_no_code', 'code', 'developer')),
    claims        boolean,
    repo_url      text        CHECK (repo_url IS NULL OR repo_url ~ '^https://github\.com/[A-Za-z0-9-]+/[A-Za-z0-9._-]+$'),
    repo_created  timestamptz,
    facts         jsonb       NOT NULL DEFAULT '{}',
    verdict       jsonb,
    words         text        NOT NULL DEFAULT '' CHECK (char_length(words) <= 600),
    evidence      jsonb       NOT NULL DEFAULT '[]',
    github_calls  integer     NOT NULL DEFAULT 0,
    chain_reads   integer     NOT NULL DEFAULT 0,
    fetches       integer     NOT NULL DEFAULT 0,
    checks        integer     NOT NULL DEFAULT 1,
    error         text,
    checked_at    timestamptz NOT NULL,
    next_at       timestamptz,
    CHECK ((state = 'done') = (class IS NOT NULL))
);
CREATE INDEX community_coin_substance_next ON community_coin_substance (next_at) WHERE next_at IS NOT NULL;
CREATE INDEX community_coin_substance_checked ON community_coin_substance (checked_at);

-- The GitHub accounts coins send creator fees to through pump.fun's fee
-- sharing (program pfeeUxB6…, one fee account per GitHub user), as last read
-- from Solana: the user id, the login when known, what the account has
-- claimed in all (lamports, from every coin that pays it) and when it last
-- claimed. `community_substance_fee_links` says which coins pay which
-- account and what share, so "the brain has seen N coins paying this
-- account" is a count, not a guess.
CREATE TABLE community_substance_fee_accounts (
    account        text        PRIMARY KEY,
    user_id        text        NOT NULL,
    platform       smallint    NOT NULL,
    login          text,
    total_claimed  bigint      NOT NULL DEFAULT 0,
    last_claimed   timestamptz,
    read_at        timestamptz NOT NULL
);
CREATE TABLE community_substance_fee_links (
    mint       text     NOT NULL,
    account    text     NOT NULL REFERENCES community_substance_fee_accounts (account),
    share_bps  integer  NOT NULL CHECK (share_bps BETWEEN 0 AND 10000),
    at         timestamptz NOT NULL,
    PRIMARY KEY (mint, account)
);
CREATE INDEX community_substance_fee_links_account ON community_substance_fee_links (account);

-- Every model call the substance check makes (a README read against a
-- coin's claim), with its cost, for the stream's own daily budget
-- (community.substance.daily_usd). The calls are also chat_calls rows, so
-- chat.daily_usd covers them.
CREATE TABLE community_substance_calls (
    id        bigserial        PRIMARY KEY,
    at        timestamptz      NOT NULL DEFAULT now(),
    mint      text,
    call_id   bigint,
    cost_usd  double precision NOT NULL DEFAULT 0
);
CREATE INDEX community_substance_calls_at ON community_substance_calls (at);

-- A narrative coin with its substance class (null until checked), for the
-- per-class numbers: participation, graduation and survival, crossed with
-- the narratives' tags.
CREATE VIEW substance_coins AS
SELECT n.*, s.class, s.repo_url
FROM narrative_coins n
LEFT JOIN community_coin_substance s ON s.mint = n.mint AND s.state = 'done';

-- ---- settings (defaults; `mb settings set` changes them) ----
INSERT INTO settings (key, value, updated_by) VALUES
    ('community.substance.per_day', '60', 'migration 9020'),
    ('community.substance.daily_usd', '0.5', 'migration 9020'),
    ('community.substance.github_per_hour', '50', 'migration 9020'),
    ('community.substance.github_per_hour_token', '600', 'migration 9020'),
    ('community.substance.chain_reads_per_day', '300', 'migration 9020'),
    ('community.substance.website_reads', 'true', 'migration 9020'),
    ('community.substance.website_per_day', '100', 'migration 9020'),
    ('community.substance.window_days', '7', 'migration 9020'),
    ('community.substance.recheck_hours', '24', 'migration 9020')
ON CONFLICT (key) DO NOTHING;

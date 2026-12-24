-- Community edition: Ask the Brain's viral lookups. The graduate reports,
-- emptied and filled pools, the screen's
-- scorecard and the movers read the chain watch's own tables (graduations,
-- looks, screens, moves); what they add is kept here: a wallet's coins read
-- from Solana for `my_bags`, and a coin's origins for `coin_origins`.
-- The split-supply facts go in each look's `facts` (no new column).

-- A wallet's coins as last read from Solana (getTokenAccountsByOwner, Token
-- and Token-2022): the mints it held, never amounts, kept 10 minutes for its
-- own asks and forgotten after two days; `reads` counts today's reads (a
-- few a day, inside the chain watch's daily credit cap). Only the signed-in
-- wallet's own coins are ever read; nothing here is shown to anyone else.
CREATE TABLE community_bags (
    wallet    text        PRIMARY KEY,
    day       date        NOT NULL,
    reads     integer     NOT NULL DEFAULT 0,
    at        timestamptz,
    mints     jsonb       NOT NULL DEFAULT '[]',
    evidence  jsonb       NOT NULL DEFAULT '[]'
);
CREATE INDEX community_bags_at ON community_bags (at);

-- A coin's origins, read once from its pump.fun bonding curve's first
-- transactions and the early buyers' first funding, and kept for good
-- (origins don't change). `wallet` is who asked first (for the per-wallet
-- cap; never shown); `evidence` lists every stored answer it came from.
CREATE TABLE community_origins (
    mint          text        PRIMARY KEY,
    state         text        NOT NULL CHECK (state IN ('running', 'done', 'failed')),
    wallet        text        NOT NULL,
    requested_at  timestamptz NOT NULL,
    done_at       timestamptz,
    result        jsonb,
    evidence      jsonb       NOT NULL DEFAULT '[]',
    reads         integer     NOT NULL DEFAULT 0
);
CREATE INDEX community_origins_requested ON community_origins (requested_at);
CREATE INDEX community_origins_wallet ON community_origins (wallet, requested_at);

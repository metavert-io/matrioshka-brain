-- Community edition: "Check a coin". Anyone pastes a Solana token's mint and
-- the brain checks it on chain with the rules it uses for graduates. One row
-- per fresh check (a repeat within minutes reuses the latest): what it found
-- (`result`, the page's answer), the stored responses it read (`evidence`, a
-- list of hashes), the Helius credits it used and whether it asked the small
-- model for a take (`took`, counted with the Brain Cam's takes). No visitor
-- address is ever stored.
CREATE TABLE community_checks (
    id        bigserial   PRIMARY KEY,
    mint      text        NOT NULL,
    at        timestamptz NOT NULL DEFAULT now(),
    result    jsonb       NOT NULL,
    evidence  jsonb       NOT NULL DEFAULT '[]',
    credits   integer     NOT NULL DEFAULT 0,
    took      boolean     NOT NULL DEFAULT false
);
CREATE INDEX community_checks_mint_at ON community_checks (mint, at DESC);
CREATE INDEX community_checks_at ON community_checks (at);

-- Community edition: the Developers program. Developer keys (`mbd_` tokens a
-- staked holder makes for their own apps; only a hash of each is kept) and
-- the API's usage, counted per UTC day, per caller and per route, so the
-- owner can see who uses what. A keyless caller is a salted hash whose salt
-- changes every UTC day and is never stored: no address is ever kept.

-- A holder's developer key. At most three live per wallet (the code checks it
-- under a lock); a key identifies its wallet only while that wallet keeps
-- enough MATRIOSHKA staked.
CREATE TABLE community_dev_keys (
    id            bigserial   PRIMARY KEY,
    wallet        text        NOT NULL,
    name          text        NOT NULL CHECK (char_length(name) BETWEEN 1 AND 40),
    -- blake3 of the whole token; the token itself is shown once and never kept.
    token_hash    bytea       NOT NULL UNIQUE CHECK (octet_length(token_hash) = 32),
    -- The token's first 8 characters, so a holder can tell keys apart.
    prefix        text        NOT NULL CHECK (char_length(prefix) = 8),
    created_at    timestamptz NOT NULL DEFAULT now(),
    revoked_at    timestamptz,
    last_used_at  timestamptz
);
CREATE INDEX community_dev_keys_wallet ON community_dev_keys (wallet, created_at);

-- Requests per UTC day, caller and route. `caller` is the key's id for a
-- developer, the client's name for a partner, `owner` (or `agent:<name>`)
-- for the owner, and a daily salted hash for a keyless caller. `endpoint` is
-- the route's template (`/api/v1/pools/{a}/bars`) or `mcp:<tool>`. Kept 90
-- days.
CREATE TABLE community_api_usage (
    day          date   NOT NULL,
    caller_kind  text   NOT NULL CHECK (caller_kind IN ('developer', 'partner', 'keyless', 'owner')),
    caller       text   NOT NULL,
    endpoint     text   NOT NULL,
    requests     bigint NOT NULL DEFAULT 0 CHECK (requests >= 0),
    PRIMARY KEY (day, caller_kind, caller, endpoint)
);
CREATE INDEX community_api_usage_caller ON community_api_usage (caller_kind, caller, day);

-- When a partner (a client app) last called, for the owner's list. Developer
-- keys keep theirs on the key.
CREATE TABLE community_api_last_used (
    caller_kind   text        NOT NULL,
    caller        text        NOT NULL,
    last_used_at  timestamptz NOT NULL,
    PRIMARY KEY (caller_kind, caller)
);

-- Sign-in requests by the browser that asked (an HMAC of its sign-in cookie,
-- community::siws): issuing one replaces only the same browser's oldest for
-- that wallet past a small cap, never another browser's, so the lookup needs
-- the wallet and the requester.
ALTER TABLE community_nonces ADD COLUMN requester bytea;
CREATE INDEX community_nonces_wallet ON community_nonces (wallet, requester, issued_at);

-- Community edition: "Ask, share, reach" with pump.fun's bounties ("Go").
-- A holder shares an answer (community_shares); when at least N different
-- people open its page, the brain confirms the completion to pump.fun's
-- bounties API for the sharer's wallet (an attestation only: the holder
-- still submits it on pump.fun with the same wallet).
--
-- Nothing here is public, and no address is ever stored as it is. A visitor
-- is a keyed hash (HMAC-SHA256, cut to 16 bytes) of their address (an IPv4
-- address, or an IPv6 address's /64) under a key derived from the edition's
-- secret, which is never in the database: one hash per share (who opened
-- it, so each person counts once) and one per UTC day (how many shares an
-- address has counted toward, so one machine can't push many).

-- The owner's bounties (`mb go add`). `since`: only shares made at or after
-- it count. `min_stake`: when set, the sharer must have that much MATRIOSHKA
-- staked (otherwise held + staked of at least community.min_hold_to_watch).
-- `check_*`, `title`, `ends_at`, `details`: what pump.fun's
-- GET /bounties/{taskId} answered (its public details; `evidence` is the
-- stored answer's hash). `removed` keeps the row for the attestations.
CREATE TABLE community_go_bounties (
    task_id      text        PRIMARY KEY
                             CHECK (task_id ~ '^[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}$'),
    visitors     integer     NOT NULL CHECK (visitors BETWEEN 1 AND 100000),
    min_stake    double precision CHECK (min_stake IS NULL OR (min_stake >= 0 AND min_stake < 1e15)),
    since        timestamptz NOT NULL,
    link         text        CHECK (link IS NULL OR length(link) <= 300),
    state        text        NOT NULL DEFAULT 'live' CHECK (state IN ('live', 'paused', 'removed')),
    added_at     timestamptz NOT NULL,
    updated_at   timestamptz NOT NULL,
    check_state  text        NOT NULL DEFAULT 'unchecked'
                             CHECK (check_state IN ('unchecked', 'found', 'not_found', 'failed')),
    checked_at   timestamptz,
    check_status integer,
    title        text        CHECK (title IS NULL OR length(title) <= 400),
    ends_at      timestamptz,
    details      jsonb,
    evidence     bytea
);

-- The sharer's own visitor hash for each share, taken when it was shared:
-- their own visits never count.
CREATE TABLE community_go_sharers (
    share    text        PRIMARY KEY REFERENCES community_shares (id) ON DELETE CASCADE,
    visitor  bytea       NOT NULL CHECK (length(visitor) = 16),
    at       timestamptz NOT NULL
);

-- Who opened a share (counted from the page's own report after it showed,
-- never from fetching the page), once each. Gone with the share.
CREATE TABLE community_go_visits (
    share    text        NOT NULL REFERENCES community_shares (id) ON DELETE CASCADE,
    visitor  bytea       NOT NULL CHECK (length(visitor) = 16),
    at       timestamptz NOT NULL,
    PRIMARY KEY (share, visitor)
);
CREATE INDEX community_go_visits_at ON community_go_visits (at);

-- Shares one address counted toward in a UTC day (community.go.address_shares_per_day).
CREATE TABLE community_go_visitor_days (
    day      date    NOT NULL,
    visitor  bytea   NOT NULL CHECK (length(visitor) = 16),
    shares   integer NOT NULL DEFAULT 0,
    PRIMARY KEY (day, visitor)
);

-- A share that reached its bounty's count, and the brain's confirmation of
-- it to pump.fun for the sharer's wallet: `waiting` (the wallet doesn't
-- hold or stake enough yet; looked at again at `next_at`), `pending` (to
-- send at `next_at`), `sending`, `verified` (pump.fun's `verifiedAt`, and
-- `already` when it had it before), `failed` (given up; the owner can try
-- again), `cancelled` (the share was taken down, or the bounty removed,
-- before it was sent). `idem` is the idempotency key sent (`share:<share>:<task>`).
-- One per wallet and bounty (a cancelled or failed one doesn't count).
-- Kept when the share is deleted.
CREATE TABLE community_go_attestations (
    id           bigserial   PRIMARY KEY,
    task_id      text        NOT NULL REFERENCES community_go_bounties (task_id),
    wallet       text        NOT NULL,
    share        text        NOT NULL,
    idem         text        NOT NULL UNIQUE,
    visitors     integer     NOT NULL,
    state        text        NOT NULL
                             CHECK (state IN ('waiting', 'pending', 'sending', 'verified', 'failed', 'cancelled')),
    why          text,
    tries        integer     NOT NULL DEFAULT 0,
    next_at      timestamptz,
    created_at   timestamptz NOT NULL,
    updated_at   timestamptz NOT NULL,
    sent_at      timestamptz,
    verified_at  timestamptz,
    already      boolean,
    last_status  integer,
    last_error   text
);
CREATE UNIQUE INDEX community_go_one_per_wallet ON community_go_attestations (task_id, wallet)
    WHERE state IN ('waiting', 'pending', 'sending', 'verified');
CREATE INDEX community_go_attestations_due ON community_go_attestations (state, next_at);
CREATE INDEX community_go_attestations_share ON community_go_attestations (share);
CREATE INDEX community_go_attestations_wallet ON community_go_attestations (wallet);

-- Every call made for an attestation and what came back (the HTTP status,
-- or none when pump.fun couldn't be reached; never the key).
CREATE TABLE community_go_attempts (
    id           bigserial   PRIMARY KEY,
    attestation  bigint      NOT NULL REFERENCES community_go_attestations (id),
    at           timestamptz NOT NULL,
    status       integer,
    outcome      text        NOT NULL,
    detail       text,
    ms           integer
);
CREATE INDEX community_go_attempts_of ON community_go_attempts (attestation, at DESC);

-- A share taken down (by its sharer or the owner) before its confirmation
-- was sent: the confirmation is cancelled. One already on its way is
-- recorded as it ends.
CREATE FUNCTION community_go_share_gone() RETURNS trigger LANGUAGE plpgsql AS $$
BEGIN
    UPDATE community_go_attestations
       SET state = 'cancelled', why = 'taken_down', next_at = NULL, updated_at = now()
     WHERE share = OLD.id AND state IN ('waiting', 'pending');
    RETURN OLD;
END
$$;
CREATE TRIGGER community_go_share_gone AFTER DELETE ON community_shares
    FOR EACH ROW EXECUTE FUNCTION community_go_share_gone();

INSERT INTO settings (key, value, updated_by) VALUES
    ('community.go.on', 'true', 'migration 9026'),
    ('community.go.origin', '"https://pump-matrioshka.metavert.io"', 'migration 9026'),
    ('community.go.address_shares_per_day', '5', 'migration 9026'),
    ('community.go.per_minute', '100', 'migration 9026'),
    ('community.go.calls_per_day', '1000', 'migration 9026'),
    ('community.go.keep_days', '60', 'migration 9026')
ON CONFLICT (key) DO NOTHING;

-- Community edition: sharing. Share
-- cards (a frozen public copy of one of a holder's answers, under an id
-- nobody can guess), live alerts from the moves watch, every post made to
-- Telegram or X (recorded, so the owner can take it down), and the facts of
-- each day's Brain Brief.

-- A shared answer: question, answer, charts, sources and the evidence's
-- labels as they were when shared (`snapshot`, built and checked in code;
-- never the wallet). `wallet` is the sharer, for their own list and delete;
-- it is never served on the public page. One share per answer: sharing it
-- again gives the same id. Kept when the answer's conversation is deleted
-- (the share is its own copy); the sharer or the owner deletes it.
CREATE TABLE community_shares (
    id          text        PRIMARY KEY CHECK (id ~ '^[A-Za-z0-9_-]{22}$'),
    wallet      text        NOT NULL,
    turn        bigint,
    created_at  timestamptz NOT NULL DEFAULT now(),
    snapshot    jsonb       NOT NULL,
    bytes       integer     NOT NULL CHECK (bytes > 0 AND bytes <= 65536)
);
CREATE INDEX community_shares_wallet ON community_shares (wallet, created_at DESC);
CREATE INDEX community_shares_at ON community_shares (created_at DESC);
CREATE UNIQUE INDEX community_shares_turn ON community_shares (turn) WHERE turn IS NOT NULL;

-- Shares made per wallet per UTC day, counted when made: deleting one never
-- gives it back.
CREATE TABLE community_share_days (
    day     date    NOT NULL,
    wallet  text    NOT NULL,
    n       integer NOT NULL DEFAULT 0,
    PRIMARY KEY (day, wallet)
);

-- A pool that lost most of its SOL within minutes (`social::alerts`): one a
-- pool per UTC day; `removed_at` when the owner took it down (no longer
-- shown). `evidence` is the stored read that showed it.
CREATE TABLE community_alerts (
    id          bigserial        PRIMARY KEY,
    pool        text             NOT NULL,
    mint        text,
    symbol      text,
    day         date             NOT NULL,
    at          timestamptz      NOT NULL,
    from_sol    double precision NOT NULL,
    to_sol      double precision NOT NULL,
    lost_pct    double precision NOT NULL,
    window_s    integer          NOT NULL,
    graduated   boolean          NOT NULL DEFAULT false,
    words       text             NOT NULL,
    slot        bigint,
    evidence    bytea,
    removed_at  timestamptz,
    UNIQUE (pool, day)
);
CREATE INDEX community_alerts_at ON community_alerts (at DESC);

-- Every post to a channel: an alert's or a brief's, at most one each per
-- channel. Counted against the channel's caps when tried (`sending`), so a
-- failing channel can't be hammered; `remote_id` is the channel's own id
-- (Telegram's message id, X's post id), used to take it down.
CREATE TABLE community_posts (
    id          bigserial   PRIMARY KEY,
    channel     text        NOT NULL CHECK (channel IN ('telegram', 'x')),
    kind        text        NOT NULL CHECK (kind IN ('alert', 'brief')),
    ref         text        NOT NULL,
    at          timestamptz NOT NULL DEFAULT now(),
    text        text        NOT NULL,
    state       text        NOT NULL CHECK (state IN ('sending', 'sent', 'failed', 'removed', 'remove_failed')),
    remote_id   text,
    error       text,
    removed_at  timestamptz,
    UNIQUE (channel, kind, ref)
);
CREATE INDEX community_posts_at ON community_posts (channel, at DESC);

-- The Brain Brief of a UTC day: its facts, computed in code from the stored
-- data at 00:05 UTC the next day. The images are drawn from these.
CREATE TABLE community_briefs (
    day      date        PRIMARY KEY,
    made_at  timestamptz NOT NULL DEFAULT now(),
    facts    jsonb       NOT NULL
);

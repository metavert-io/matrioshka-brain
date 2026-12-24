-- Community edition: watchlists with alerts, the Telegram bot and what staked
-- holders ask about most.
--
-- A staked holder's watchlist (up to community.watch.max_coins coins), the
-- alerts the brain made for it (the on-site inbox, and Telegram DMs once the
-- wallet is linked), each wallet's alerts a UTC day (its cap), the watch's
-- own Solana calls a day (its cap, inside the chain watch's daily credits),
-- the sampled balances of each watched coin's creator, largest holders and
-- split-supply copies, the wallet ↔ Telegram links and their one-use codes,
-- and the demo bot's runs in the official channel. Everything here is
-- private to its wallet; nothing is served to anyone else.

-- A wallet's watched coins: the mint and the PumpSwap pool it trades in.
CREATE TABLE community_watchlist (
    wallet    text        NOT NULL,
    mint      text        NOT NULL,
    pool      text        NOT NULL,
    symbol    text,
    added_at  timestamptz NOT NULL DEFAULT now(),
    PRIMARY KEY (wallet, mint)
);
CREATE INDEX community_watchlist_pool ON community_watchlist (pool);

-- An alert in a wallet's inbox: what happened in words (made in code), the
-- facts it came from, the stored read that showed it, and whether it was
-- read on the site and sent by Telegram DM. `source` names what made it
-- (one alert per wallet per source). `kind`: drain, pulled, creator,
-- holders, split, or another stream's (a lowercase word).
CREATE TABLE community_watch_alerts (
    id        bigserial   PRIMARY KEY,
    wallet    text        NOT NULL,
    mint      text        NOT NULL,
    pool      text        NOT NULL,
    symbol    text,
    kind      text        NOT NULL CHECK (kind ~ '^[a-z_]{1,24}$'),
    source    text        NOT NULL,
    at        timestamptz NOT NULL,
    words     text        NOT NULL,
    facts     jsonb       NOT NULL DEFAULT '{}',
    evidence  bytea,
    read_at   timestamptz,
    dm        text        NOT NULL DEFAULT 'none'
                          CHECK (dm IN ('none', 'sent', 'failed', 'off', 'unlinked')),
    dm_at     timestamptz,
    UNIQUE (wallet, source)
);
CREATE INDEX community_watch_alerts_wallet ON community_watch_alerts (wallet, id DESC);
CREATE INDEX community_watch_alerts_dm ON community_watch_alerts (at) WHERE dm = 'none';
CREATE INDEX community_watch_alerts_pool ON community_watch_alerts (pool, kind, at DESC);

-- A wallet's alerts a UTC day: made (within community.watch.alerts_per_day)
-- and left out past it.
CREATE TABLE community_watch_days (
    day      date    NOT NULL,
    wallet   text    NOT NULL,
    alerts   integer NOT NULL DEFAULT 0,
    dropped  integer NOT NULL DEFAULT 0,
    PRIMARY KEY (day, wallet)
);

-- The watch's own Solana calls a UTC day (community.watch.reads_per_day);
-- each also counts against MB_COMMUNITY_CHAIN_DAILY_CREDITS.
CREATE TABLE community_watch_reads (
    day    date    PRIMARY KEY,
    calls  integer NOT NULL DEFAULT 0
);

-- A watched coin's sampled holder accounts: the creator's token account,
-- the largest holders' (the pool's own vault left out) and the split-supply
-- copies, with each one's amount at the last read. `listed_at`: when the
-- largest accounts were last read; `sampled_at`: the balances.
CREATE TABLE community_watch_samples (
    pool        text        PRIMARY KEY,
    mint        text        NOT NULL,
    supply      numeric(20,0),
    decimals    smallint,
    listed_at   timestamptz,
    sampled_at  timestamptz,
    accounts    jsonb       NOT NULL DEFAULT '[]',
    split_accounts bigint,
    evidence    bytea
);

-- A wallet linked to a Telegram chat (one each way). DMs pause when
-- Telegram refuses one (the holder blocked the bot) until the holder writes
-- to the bot again.
CREATE TABLE community_telegram_links (
    wallet        text        PRIMARY KEY,
    chat_id       bigint      NOT NULL UNIQUE,
    username      text,
    linked_at     timestamptz NOT NULL DEFAULT now(),
    dm_paused_at  timestamptz,
    dm_error      text
);

-- A linking code made on the site: kept only as a keyed hash, valid for ten
-- minutes, used once.
CREATE TABLE community_telegram_codes (
    hash        bytea       PRIMARY KEY,
    wallet      text        NOT NULL,
    created_at  timestamptz NOT NULL,
    expires_at  timestamptz NOT NULL,
    used_at     timestamptz,
    chat_id     bigint
);
CREATE INDEX community_telegram_codes_wallet ON community_telegram_codes (wallet, created_at);

-- The demo bot's runs: a real Ask answer asked as the brain, its share card
-- and its post in the official channel (the post itself is a
-- community_posts row of kind 'demo', so the owner can take it down).
CREATE TABLE community_telegram_demos (
    id        bigserial   PRIMARY KEY,
    at        timestamptz NOT NULL,
    question  text        NOT NULL,
    turn      bigint,
    share     text,
    state     text        NOT NULL CHECK (state IN ('asking', 'posted', 'held', 'failed', 'skipped')),
    detail    text,
    cost_usd  double precision NOT NULL DEFAULT 0
);
CREATE INDEX community_telegram_demos_at ON community_telegram_demos (at DESC);

-- Posts of new kinds (the demo bot's 'demo'; other streams add theirs):
-- any lowercase word, as the code names it.
ALTER TABLE community_posts DROP CONSTRAINT IF EXISTS community_posts_kind_check;
ALTER TABLE community_posts ADD CONSTRAINT community_posts_kind_check
    CHECK (kind ~ '^[a-z_]{1,24}$');

-- The settings, at their defaults (the code's KEYS hold the same defaults
-- and validate every change; `mb settings set` changes them).
INSERT INTO settings (key, value, updated_by) VALUES
    ('community.watch.max_coins', '20', 'migration 9016'),
    ('community.watch.alerts_per_day', '50', 'migration 9016'),
    ('community.watch.every_s', '60', 'migration 9016'),
    ('community.watch.sample_every_s', '600', 'migration 9016'),
    ('community.watch.reads_per_day', '3000', 'migration 9016'),
    ('community.telegram.bot', 'false', 'migration 9016'),
    ('community.telegram.chat_per_min', '6', 'migration 9016'),
    ('community.telegram.demo', 'false', 'migration 9016'),
    ('community.telegram.demo_every_m', '90', 'migration 9016'),
    ('community.telegram.demo_usd', '1.0', 'migration 9016'),
    ('community.telegram.demo_per_day', '16', 'migration 9016'),
    ('community.telegram.demo_questions', '[
        "How many of today''s PumpSwap graduates are already dead?",
        "Show me today''s rugs.",
        "Which graduates faked their pool?",
        "Does the brain''s safety check actually work?",
        "Biggest moves since graduation today.",
        "Which of today''s graduates kept the most of their pool?",
        "How has SOL moved in the last 5 hours?"
    ]', 'migration 9016')
ON CONFLICT (key) DO NOTHING;

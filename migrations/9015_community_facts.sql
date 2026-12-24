-- Community edition: trader facts.
-- Base rates ("what usually happens to coins like this") and exit math are
-- computed from the chain watch's own records (graduations, looks, first
-- checks) and a live read of a pool; what they add is kept here: who created
-- each coin the brain saw, the day's reads under their own caps, and the
-- signed-in wallet's own PumpSwap trades read from Solana.

-- Who created a coin the brain saw: the creator pump.fun names in the
-- graduation (PumpSwap's CreatePoolEvent `coin_creator`, which is the
-- bonding curve's creator), else the creator in its bonding curve's account
-- (read by "Check a coin" or for a creator record), else the payer of the
-- curve's first transaction (a coin whose first buyers Ask traced). One per
-- coin; a better source replaces a weaker one (graduation > curve > origins).
-- `evidence` is the stored answer it was read from, when there is one.
CREATE TABLE community_coin_creators (
    mint      text        PRIMARY KEY,
    creator   text        NOT NULL,
    pool      text,
    source    text        NOT NULL CHECK (source IN ('graduation', 'curve', 'origins')),
    at        timestamptz NOT NULL DEFAULT now(),
    evidence  bytea
);
CREATE INDEX community_coin_creators_creator ON community_coin_creators (creator, at DESC);

-- Reads the trader facts made in a UTC day, per kind, each counted before
-- Solana is read (one statement, so reads at the same time can't pass a
-- cap): `exit` a pool's live reserves for exit math, `creator` a bonding
-- curve for a coin's creator, `trades` a wallet's own trades.
CREATE TABLE community_facts_days (
    day   date    NOT NULL,
    kind  text    NOT NULL CHECK (kind IN ('exit', 'creator', 'trades', 'holding')),
    n     integer NOT NULL DEFAULT 0,
    PRIMARY KEY (day, kind)
);

-- The signed-in wallet's own PumpSwap trades in coins the brain recorded,
-- as last read from Solana (its latest transactions, a few reads a day):
-- each trade's coin, side, time and SOL; kept for that wallet's own views,
-- never shown to anyone else, forgotten after two days. `reads` counts
-- today's reads.
CREATE TABLE community_wallet_trades (
    wallet    text        PRIMARY KEY,
    day       date        NOT NULL,
    reads     integer     NOT NULL DEFAULT 0,
    at        timestamptz,
    result    jsonb       NOT NULL DEFAULT '{}',
    evidence  jsonb       NOT NULL DEFAULT '[]'
);
CREATE INDEX community_wallet_trades_at ON community_wallet_trades (at);

-- The settings (community.facts.*), at their defaults; the owner changes
-- them with `mb settings set`.
INSERT INTO settings (key, value, updated_by) VALUES
    ('community.facts.lookalikes', '100', 'migration 9015'),
    ('community.facts.min_sample', '20', 'migration 9015'),
    ('community.facts.lookback_days', '30', 'migration 9015'),
    ('community.facts.creator_reads_per_day', '500', 'migration 9015'),
    ('community.facts.exit_reads_per_day', '3000', 'migration 9015'),
    ('community.facts.trades_reads_per_day', '3', 'migration 9015'),
    ('community.facts.trades_reads_site_per_day', '300', 'migration 9015'),
    ('community.facts.trades_tx_per_read', '40', 'migration 9015')
ON CONFLICT (key) DO NOTHING;

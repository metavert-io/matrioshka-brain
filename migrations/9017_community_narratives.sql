-- Community edition: narratives.
-- What each coin with real trading is about (a small model's reading of its
-- name, ticker, description, image and links), the one tag system (big
-- narratives and cultural tags, owner-editable), who really took part in
-- each narrative (distinct creators, organic buyers, graduations,
-- survival: never launch counts alone), Pump's narratives next to the
-- market's sectors (CoinGecko categories), and each narrative's life cycle.
-- Settings under community.narratives.*, seeded at the end.

-- ---- tags ----

-- A tag: a big narrative (`big`, a fixed seed list the owner can edit and
-- add to) or a cultural tag (`culture`: "Pope Leo", "Hat Cat"; proposed by
-- the model, each under one big narrative). `slug` is its stable address
-- (never changes, also after a rename); `label` at most 24 characters,
-- `description` one line of at most 140; `aliases` other names it goes by
-- (a merged tag's label among them); `color` only on big narratives (a
-- cultural tag takes its parent's). A merged tag points at the tag it was
-- merged into; a retired one is no longer given to coins or shown.
CREATE TABLE community_tags (
    slug         text        PRIMARY KEY
                             CHECK (slug ~ '^[a-z0-9]+(-[a-z0-9]+)*$' AND length(slug) <= 40),
    kind         text        NOT NULL CHECK (kind IN ('big', 'culture')),
    label        text        NOT NULL CHECK (char_length(label) BETWEEN 1 AND 24),
    description  text        NOT NULL DEFAULT '' CHECK (char_length(description) <= 140),
    aliases      text[]      NOT NULL DEFAULT '{}',
    parent       text        REFERENCES community_tags (slug),
    status       text        NOT NULL DEFAULT 'active' CHECK (status IN ('active', 'merged', 'retired')),
    merged_into  text        REFERENCES community_tags (slug),
    color        text        CHECK (color IS NULL OR color ~ '^#[0-9a-f]{6}$'),
    sort         integer     NOT NULL DEFAULT 100,
    proposed_by  text        NOT NULL DEFAULT 'model' CHECK (proposed_by IN ('seed', 'model', 'owner')),
    created_at   timestamptz NOT NULL DEFAULT now(),
    updated_at   timestamptz NOT NULL DEFAULT now(),
    CHECK ((kind = 'big') = (parent IS NULL)),
    CHECK ((kind = 'big') = (color IS NOT NULL)),
    CHECK ((status = 'merged') = (merged_into IS NOT NULL)),
    CHECK (merged_into IS DISTINCT FROM slug)
);
-- One active tag per label (case and spacing aside).
CREATE UNIQUE INDEX community_tags_label ON community_tags (lower(label)) WHERE status = 'active';
CREATE INDEX community_tags_parent ON community_tags (parent);

-- What a tag is linked to: a coin (`kind` coin, `ref` its mint) now; a
-- culture trend or anything else later, the same way. One big narrative
-- and at most one cultural tag per item. Merging a tag moves its links.
CREATE TABLE community_tag_links (
    kind   text        NOT NULL CHECK (kind ~ '^[a-z_]{1,20}$'),
    ref    text        NOT NULL,
    layer  text        NOT NULL CHECK (layer IN ('big', 'culture')),
    slug   text        NOT NULL REFERENCES community_tags (slug),
    at     timestamptz NOT NULL DEFAULT now(),
    PRIMARY KEY (kind, ref, layer)
);
CREATE INDEX community_tag_links_slug ON community_tag_links (slug, kind);

-- Merges the model proposed for the owner (who accepts or dismisses each);
-- one per pair, ever. `stale` when either tag stopped being active.
CREATE TABLE community_tag_proposals (
    id           bigserial   PRIMARY KEY,
    from_slug    text        NOT NULL REFERENCES community_tags (slug),
    into_slug    text        NOT NULL REFERENCES community_tags (slug),
    why          text        NOT NULL DEFAULT '' CHECK (char_length(why) <= 140),
    state        text        NOT NULL DEFAULT 'open' CHECK (state IN ('open', 'accepted', 'dismissed', 'stale')),
    proposed_at  timestamptz NOT NULL DEFAULT now(),
    decided_at   timestamptz,
    call_id      bigint,
    UNIQUE (from_slug, into_slug),
    CHECK (from_slug <> into_slug)
);

-- What happened to tags, by whom (the owner's renames, merges, retirements;
-- the model's new tags), for the owner page's history.
CREATE TABLE community_tag_events (
    id      bigserial   PRIMARY KEY,
    at      timestamptz NOT NULL DEFAULT now(),
    slug    text        NOT NULL,
    action  text        NOT NULL,
    detail  jsonb       NOT NULL DEFAULT '{}',
    actor   text        NOT NULL
);
CREATE INDEX community_tag_events_slug ON community_tag_events (slug, at DESC);
CREATE INDEX community_tag_events_at ON community_tag_events (at DESC);

INSERT INTO community_tags (slug, kind, label, description, color, sort, proposed_by) VALUES
    ('ai', 'big', 'AI & agents', 'Coins about artificial intelligence, AI agents and bots, and the companies and models behind them.', '#8b5cf6', 1, 'seed'),
    ('politics', 'big', 'Politics', 'Coins about politicians, elections, governments and political moments.', '#ef4444', 2, 'seed'),
    ('animals', 'big', 'Animals', 'Coins about animals: dogs, cats, frogs, viral pets and creatures of every kind.', '#f59e0b', 3, 'seed'),
    ('people', 'big', 'Celebrities & people', 'Coins about famous or viral people: celebrities, influencers, founders and characters of the moment.', '#ec4899', 4, 'seed'),
    ('gaming', 'big', 'Gaming', 'Coins about video games, game characters, streamers and gaming culture.', '#10b981', 5, 'seed'),
    ('crypto', 'big', 'Crypto culture', 'Coins about crypto itself: other coins, exchanges, wallets, traders'' jokes and life on chain.', '#f97316', 6, 'seed'),
    ('events', 'big', 'Real-world events', 'Coins about news and events: launches, disasters, holidays, court cases and moments everyone talks about.', '#0ea5e9', 7, 'seed'),
    ('internet', 'big', 'Memes & internet culture', 'Coins about memes, viral clips, slang and online formats.', '#14b8a6', 8, 'seed'),
    ('sports', 'big', 'Sports', 'Coins about sports, teams, matches, athletes and leagues.', '#84cc16', 9, 'seed'),
    ('markets', 'big', 'Finance & markets', 'Coins about money and markets: stocks, central banks, rates, companies and economic news.', '#3b82f6', 10, 'seed'),
    ('tech', 'big', 'Science & tech', 'Coins about science, space, technology and products other than AI.', '#6366f1', 11, 'seed'),
    ('other', 'big', 'Other', 'Coins whose theme fits none of the other narratives.', '#94a3b8', 12, 'seed');

-- ---- what each coin is about ----

-- One row per coin with real trading (a graduate, or a coin Ask fetched that
-- has a pool): what the model said it is about (`about`, at most 120
-- characters, shown only when it passed its checks), its tags as the model
-- said them (the links in community_tag_links are what counts), whether it
-- claims to be software, how sure the model was, and the evidence: the
-- model's input (`input_hash`), the metadata and image fetched. `failed`
-- rows are tried again a few times; `skipped` ones (no name at all) never.
CREATE TABLE community_coin_narratives (
    mint             text        PRIMARY KEY,
    pool             text,
    source           text        NOT NULL CHECK (source IN ('graduation', 'ask')),
    started_at       timestamptz NOT NULL,
    state            text        NOT NULL CHECK (state IN ('done', 'failed', 'skipped')),
    about            text        CHECK (about IS NULL OR char_length(about) <= 120),
    shown            boolean     NOT NULL DEFAULT false,
    why_held         text,
    big_said         text,
    culture_said     text,
    culture_new      boolean,
    claims_software  boolean,
    confidence       text        CHECK (confidence IS NULL OR confidence IN ('low', 'medium', 'high')),
    model            text,
    call_id          bigint,
    input_hash       bytea,
    metadata_hash    bytea,
    image_hash       bytea,
    image_note       text,
    attempts         integer     NOT NULL DEFAULT 1,
    error            text,
    at               timestamptz NOT NULL DEFAULT now()
);
CREATE INDEX community_coin_narratives_at ON community_coin_narratives (at);
CREATE INDEX community_coin_narratives_started ON community_coin_narratives (started_at);

-- Every model call the narratives make (a coin's reading, the merge
-- review), with its cost, so the stream's own daily budget
-- (community.narratives.daily_usd) counts failed calls too. The calls are
-- also chat_calls rows, so chat.daily_usd covers them.
CREATE TABLE community_narrative_calls (
    id        bigserial   PRIMARY KEY,
    at        timestamptz NOT NULL DEFAULT now(),
    kind      text        NOT NULL CHECK (kind IN ('distill', 'merges')),
    ref       text,
    call_id   bigint,
    cost_usd  double precision NOT NULL DEFAULT 0
);
CREATE INDEX community_narrative_calls_at ON community_narrative_calls (at);

-- Outside reads counted per UTC day and kind, each kind with its own cap:
-- the allow-listed fetcher's fetches (`narratives.fetch`) and the chain
-- reads the participation work makes (`narratives.buyers`); later streams
-- add their own kinds.
CREATE TABLE community_outside_reads (
    day   date    NOT NULL,
    kind  text    NOT NULL,
    n     integer NOT NULL DEFAULT 0,
    PRIMARY KEY (day, kind)
);

-- ---- participation ----

-- Who took part in a coin: its creator (the pump.fun bonding curve's
-- creator) and who funded the creator (its first incoming SOL; creators
-- funded by the same wallet count once), and its organic buyers in the
-- first hour after graduating: distinct buyer wallets minus snipers (the
-- first 3 slots), wallets in a same-funder group of 3 or more (funding read
-- for the biggest buyers; a coin's traced origins add theirs; 3 or more
-- buyers paid for by one fee payer count too) and split-supply wallets.
-- When not every first-hour trade was read, `organic_est` scales the
-- sample to them all and `exact` is false. `organic_wallets` (full
-- addresses, never shown) lets a narrative count distinct buyers across
-- its coins. Pending until read; `skipped` past the reading window.
CREATE TABLE community_coin_participation (
    mint             text        PRIMARY KEY,
    pool             text        NOT NULL,
    creator          text,
    creator_funder   text,
    funder_read      boolean     NOT NULL DEFAULT false,
    buyers_state     text        NOT NULL DEFAULT 'pending'
                                 CHECK (buyers_state IN ('pending', 'done', 'partial', 'failed', 'skipped')),
    trades_1h        integer,
    tx_read          integer,
    buyers           integer,
    snipers          integer,
    clustered        integer,
    split            integer,
    organic          integer,
    organic_est      integer,
    exact            boolean,
    organic_wallets  text[]      NOT NULL DEFAULT '{}',
    note             text,
    reads            integer     NOT NULL DEFAULT 0,
    evidence         jsonb       NOT NULL DEFAULT '[]',
    at               timestamptz NOT NULL DEFAULT now()
);
CREATE INDEX community_coin_participation_state ON community_coin_participation (buyers_state);

-- A coin with its narrative facts: when it started trading, whether it
-- graduated, who created it (the creator's funder when known, so one actor's
-- copies count once), its organic buyers, and whether its pool was alive
-- (at least half its starting SOL), dying (a tenth to a half) or dead (less
-- than a tenth) at 1 hour, 24 hours and 7 days: that look's reading, else
-- dead if an earlier look saw it dead, else not known yet.
CREATE VIEW narrative_coins AS
WITH k AS (
    SELECT pool, stage, (facts->>'sol')::float8 AS sol FROM community_looks
    UNION ALL
    SELECT pool, stage, (facts->>'sol')::float8 FROM community_long_looks
)
SELECT n.mint,
       coalesce(n.pool, g.pool) AS pool,
       n.source,
       n.started_at,
       (n.started_at AT TIME ZONE 'UTC')::date AS day,
       g.pool IS NOT NULL AS graduated,
       p.creator,
       coalesce(p.creator_funder, p.creator) AS creator_key,
       coalesce(p.buyers_state, 'pending') AS buyers_state,
       p.organic,
       p.organic_est,
       p.exact,
       coalesce(p.organic_wallets, '{}') AS organic_wallets,
       CASE WHEN x.s1h IS NOT NULL THEN
                CASE WHEN x.s1h < 0.1 * x.start THEN 'dead' WHEN x.s1h < 0.5 * x.start THEN 'dying' ELSE 'alive' END
            WHEN x.dead_15m THEN 'dead' END AS at_1h,
       CASE WHEN x.s24h IS NOT NULL THEN
                CASE WHEN x.s24h < 0.1 * x.start THEN 'dead' WHEN x.s24h < 0.5 * x.start THEN 'dying' ELSE 'alive' END
            WHEN x.dead_6h THEN 'dead' END AS at_24h,
       CASE WHEN x.s7d IS NOT NULL THEN
                CASE WHEN x.s7d < 0.1 * x.start THEN 'dead' WHEN x.s7d < 0.5 * x.start THEN 'dying' ELSE 'alive' END
            WHEN x.dead_3d THEN 'dead' END AS at_7d,
       n.claims_software
FROM community_coin_narratives n
LEFT JOIN community_graduations g ON g.mint = n.mint AND g.quote_raw > 0
LEFT JOIN community_coin_participation p ON p.mint = n.mint
LEFT JOIN LATERAL (
    SELECT g.quote_raw::float8 / 1e9 AS start,
           max(k.sol) FILTER (WHERE k.stage = '1h') AS s1h,
           max(k.sol) FILTER (WHERE k.stage = '24h') AS s24h,
           max(k.sol) FILTER (WHERE k.stage = '7d') AS s7d,
           coalesce(bool_or(k.sol < 0.1 * g.quote_raw::float8 / 1e9) FILTER (WHERE k.stage = '15m'), false) AS dead_15m,
           coalesce(bool_or(k.sol < 0.1 * g.quote_raw::float8 / 1e9)
                    FILTER (WHERE k.stage IN ('15m', '1h', '6h')), false) AS dead_6h,
           coalesce(bool_or(k.sol < 0.1 * g.quote_raw::float8 / 1e9)
                    FILTER (WHERE k.stage IN ('15m', '1h', '6h', '24h', '3d')), false) AS dead_3d
    FROM k WHERE k.pool = g.pool
) x ON g.pool IS NOT NULL
WHERE n.state = 'done';

-- Participation per tag per UTC day (the day each coin started trading):
-- coins, graduations, distinct creators (by funder when known), coins whose
-- buyers were read and their organic buyers (estimated where sampled),
-- and survival at 1 hour, 24 hours and 7 days (alive, dying, dead; the rest
-- not known yet). Never launch counts alone: `participation` is distinct
-- creators plus organic buyers.
CREATE VIEW narrative_stats AS
SELECT l.slug,
       c.day,
       count(*)::int AS coins,
       count(*) FILTER (WHERE c.graduated)::int AS graduations,
       count(DISTINCT c.creator_key)::int AS creators,
       count(*) FILTER (WHERE c.creator_key IS NULL)::int AS creators_unknown,
       count(*) FILTER (WHERE c.buyers_state IN ('done', 'partial'))::int AS coins_read,
       coalesce(sum(c.organic_est) FILTER (WHERE c.buyers_state IN ('done', 'partial')), 0)::int AS buyers,
       (count(DISTINCT c.creator_key)
        + coalesce(sum(c.organic_est) FILTER (WHERE c.buyers_state IN ('done', 'partial')), 0))::int AS participation,
       count(*) FILTER (WHERE c.at_1h = 'alive')::int AS alive_1h,
       count(*) FILTER (WHERE c.at_1h = 'dying')::int AS dying_1h,
       count(*) FILTER (WHERE c.at_1h = 'dead')::int AS dead_1h,
       count(*) FILTER (WHERE c.at_24h = 'alive')::int AS alive_24h,
       count(*) FILTER (WHERE c.at_24h = 'dying')::int AS dying_24h,
       count(*) FILTER (WHERE c.at_24h = 'dead')::int AS dead_24h,
       count(*) FILTER (WHERE c.at_7d = 'alive')::int AS alive_7d,
       count(*) FILTER (WHERE c.at_7d = 'dying')::int AS dying_7d,
       count(*) FILTER (WHERE c.at_7d = 'dead')::int AS dead_7d
FROM community_tag_links l
JOIN narrative_coins c ON l.kind = 'coin' AND l.ref = c.mint
GROUP BY l.slug, c.day;

-- ---- Pump vs the market ----

-- CoinGecko's categories, read hourly (only those a big narrative maps to
-- are kept; the whole answer is evidence): market cap, its 24-hour change
-- and the day's volume, in USD.
CREATE TABLE community_market_sectors (
    category    text             NOT NULL,
    at          timestamptz      NOT NULL,
    name        text             NOT NULL,
    market_cap  double precision,
    change_24h  double precision,
    volume_24h  double precision,
    evidence    bytea,
    PRIMARY KEY (category, at)
);
CREATE INDEX community_market_sectors_at ON community_market_sectors (at);

-- ---- life cycles ----

-- Each tag's stage per UTC day from its participation over the days
-- before: emerging (first coins within the last 7 days), growing (the last
-- 3 days at least 30% above the 3 before), peaking (within a quarter of its
-- best 3 days), fading (below that and not growing); null when it had fewer
-- than 3 coins in 28 days. Kept for weeks (`words` say why, in numbers).
CREATE TABLE community_narrative_stages (
    slug       text             NOT NULL REFERENCES community_tags (slug),
    day        date             NOT NULL,
    stage      text             CHECK (stage IS NULL OR stage IN ('emerging', 'growing', 'peaking', 'fading')),
    last3      double precision NOT NULL,
    prev3      double precision NOT NULL,
    peak3      double precision NOT NULL,
    peak_day   date,
    first_day  date,
    coins_28d  integer          NOT NULL,
    words      text             NOT NULL,
    at         timestamptz      NOT NULL DEFAULT now(),
    PRIMARY KEY (slug, day)
);
CREATE INDEX community_narrative_stages_day ON community_narrative_stages (day);

-- ---- settings (defaults; `mb settings set` changes them) ----
INSERT INTO settings (key, value, updated_by) VALUES
    ('community.narratives.per_day', '400', 'migration 9017'),
    ('community.narratives.daily_usd', '1.5', 'migration 9017'),
    ('community.narratives.buyer_reads_per_day', '4000', 'migration 9017'),
    ('community.narratives.fetches_per_day', '1000', 'migration 9017'),
    ('community.narratives.fetch_hosts', '["ipfs.io", "gateway.pinata.cloud", "*.mypinata.cloud", "arweave.net", "*.arweave.net", "gateway.irys.xyz", "nftstorage.link", "*.ipfs.nftstorage.link", "dweb.link", "*.ipfs.dweb.link", "w3s.link", "*.ipfs.w3s.link", "ipfs.filebase.io", "coin-images.coingecko.com", "assets.coingecko.com"]', 'migration 9017'),
    ('community.narratives.ipfs_gateways', '["gateway.pinata.cloud", "ipfs.filebase.io"]', 'migration 9017'),
    ('community.narratives.market_every_min', '60', 'migration 9017'),
    ('community.narratives.new_tags_per_day', '60', 'migration 9017')
ON CONFLICT (key) DO NOTHING;

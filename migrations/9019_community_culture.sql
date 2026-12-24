-- Community edition: the culture radar.
-- Outside trend sources read on a schedule, each within its own daily cap
-- (counted per source in community_outside_reads as `culture.<source>`),
-- what each read held kept as evidence (titles, terms, links and counts
-- only: never people's names, handles or pictures); each trend linked by a
-- small model to a big narrative and, when it names one, a cultural tag
-- (community_tag_links with kind `trend`); per-tag outside series (news
-- volume from GDELT, a Wikipedia article's daily views); the order of
-- events for each cultural tag (culture first or coins first, and by how
-- much); the phenomenon behind a new cluster of coins; and which sources'
-- signals came before Pump's participation rises, with research memos and
-- a ballot suggestion. Settings under community.culture.*, seeded at the end.

-- Every read of an outside source: a list of trends (`list`), a tag's
-- series (`series`, `ref` the tag), an access token (`token`, never kept),
-- an article lookup (`lookup`). `url` never holds a key. What was kept
-- (`evidence`) is the read's titles, terms, links and counts; the whole
-- answer is only hashed (`raw_hash`, `raw_bytes`).
CREATE TABLE community_culture_reads (
    id         bigserial   PRIMARY KEY,
    source     text        NOT NULL,
    what       text        NOT NULL CHECK (what IN ('list', 'series', 'token', 'lookup')),
    ref        text,
    at         timestamptz NOT NULL,
    ok         boolean     NOT NULL,
    status     integer,
    items      integer     NOT NULL DEFAULT 0,
    url        text        NOT NULL,
    error      text,
    ms         integer,
    raw_bytes  integer,
    raw_hash   bytea,
    evidence   bytea,
    data_day   date
);
CREATE INDEX community_culture_reads_source ON community_culture_reads (source, what, at DESC);
CREATE INDEX community_culture_reads_at ON community_culture_reads (at);

-- One row per trend per source (`key` stable within the source: a search
-- term, an article, a topic id, a market's id). `signal_at` is when it
-- counts as an outside signal: when the source says it began (Google
-- Trends, Bluesky, a YouTube video, a Reddit post, a Wikipedia day) if that
-- is at most 48 hours before the brain first saw it, else when the brain
-- first saw it in the list. Linking: `pending` until the model has read it,
-- then `linked` (a big narrative, and a cultural tag when it names one:
-- the links themselves are in community_tag_links), `none` (not linked:
-- the model's answer was unusable for it), `failed` after 3 tries,
-- `skipped` (past the day's links or too old).
CREATE TABLE community_culture_trends (
    id          bigserial        PRIMARY KEY,
    source      text             NOT NULL,
    key         text             NOT NULL,
    title       text             NOT NULL CHECK (char_length(title) BETWEEN 1 AND 200),
    context     text[]           NOT NULL DEFAULT '{}',
    url         text,
    unit        text             NOT NULL,
    started_at  timestamptz,
    first_seen  timestamptz      NOT NULL,
    last_seen   timestamptz      NOT NULL,
    signal_at   timestamptz      NOT NULL,
    peak_value  double precision,
    last_value  double precision,
    best_rank   integer,
    seen        integer          NOT NULL DEFAULT 1,
    evidence    bytea,
    link_state  text             NOT NULL DEFAULT 'pending'
                                 CHECK (link_state IN ('pending', 'linked', 'none', 'failed', 'skipped')),
    link_note   text,
    link_call   bigint,
    linked_at   timestamptz,
    made_tag    text,
    attempts    integer          NOT NULL DEFAULT 0,
    UNIQUE (source, key)
);
CREATE INDEX community_culture_trends_seen ON community_culture_trends (last_seen);
CREATE INDEX community_culture_trends_signal ON community_culture_trends (signal_at);
CREATE INDEX community_culture_trends_link ON community_culture_trends (link_state, first_seen);

-- A trend's value and place at each read that held it.
CREATE TABLE community_culture_points (
    trend_id  bigint           NOT NULL REFERENCES community_culture_trends (id) ON DELETE CASCADE,
    at        timestamptz      NOT NULL,
    value     double precision,
    rank      integer,
    PRIMARY KEY (trend_id, at)
);

-- A cultural tag's outside series, bucket by bucket: news articles
-- mentioning it (GDELT) and its Wikipedia article's views (daily; the
-- REST API has no hourly views per article). `title` says what was asked
-- (the query, the article); `span_s` is the bucket's length.
CREATE TABLE community_culture_series (
    slug      text             NOT NULL,
    source    text             NOT NULL CHECK (source IN ('gdelt', 'wikipedia')),
    at        timestamptz      NOT NULL,
    value     double precision NOT NULL,
    unit      text             NOT NULL,
    span_s    integer          NOT NULL,
    title     text             NOT NULL,
    url       text,
    evidence  bytea,
    read_at   timestamptz      NOT NULL,
    PRIMARY KEY (slug, source, at)
);
CREATE INDEX community_culture_series_read ON community_culture_series (slug, source, read_at DESC);

-- A cultural tag's Wikipedia article: from a linked Wikipedia trend, or a
-- search whose first answer reads the same as the tag's label or an alias
-- (`article` null: none found; looked for again after a week).
CREATE TABLE community_culture_articles (
    slug      text        PRIMARY KEY,
    article   text,
    found_by  text        NOT NULL CHECK (found_by IN ('trend', 'search')),
    at        timestamptz NOT NULL
);

-- Every model call the radar makes (linking trends, naming a phenomenon),
-- with its cost, for community.culture.daily_usd (the calls are also
-- chat_calls rows, so chat.daily_usd covers them).
CREATE TABLE community_culture_calls (
    id        bigserial        PRIMARY KEY,
    at        timestamptz      NOT NULL DEFAULT now(),
    kind      text             NOT NULL CHECK (kind IN ('link', 'phenomenon')),
    ref       text,
    call_id   bigint,
    cost_usd  double precision NOT NULL DEFAULT 0
);
CREATE INDEX community_culture_calls_at ON community_culture_calls (at);

-- The phenomenon behind a new cluster of coins: one line the
-- model wrote from the tag, its coins and its outside signals, shown only
-- when it passed its checks (`state` done; `held` with why).
CREATE TABLE community_culture_phenomena (
    slug        text        PRIMARY KEY,
    at          timestamptz NOT NULL,
    state       text        NOT NULL CHECK (state IN ('done', 'held', 'failed')),
    words       text        CHECK (words IS NULL OR char_length(words) <= 160),
    why_held    text,
    signals     integer     NOT NULL DEFAULT 0,
    coins       integer     NOT NULL DEFAULT 0,
    model       text,
    call_id     bigint,
    input_hash  bytea
);

-- The order of events for each cultural tag with coins: its first
-- outside signal (a trend that named it, or a series' first rise) and its
-- first coin with real trading on Pump, and how many hours apart
-- (`lead_hours` > 0: culture first).
CREATE TABLE community_culture_orders (
    slug            text             PRIMARY KEY,
    at              timestamptz      NOT NULL,
    culture_at      timestamptz,
    culture_source  text,
    culture_title   text,
    culture_url     text,
    pump_at         timestamptz,
    pump_mint       text,
    lead_hours      double precision,
    words           text             NOT NULL
);

-- Which signals lead Pump: one run a UTC day over the last
-- community.culture.lead_days days: per source its tries, hits, the usual
-- lead and how those coins did, every try with its outcome (`results`),
-- the research memo written from them in code, and a ballot suggestion.
CREATE TABLE community_culture_runs (
    id           bigserial   PRIMARY KEY,
    at           timestamptz NOT NULL,
    day          date        NOT NULL UNIQUE,
    window_days  integer     NOT NULL,
    results      jsonb       NOT NULL,
    memo_title   text        NOT NULL,
    memo         text        NOT NULL,
    ballot       text,
    evidence     bytea
);

-- ---- settings (defaults; `mb settings set` changes them) ----
INSERT INTO settings (key, value, updated_by) VALUES
    ('community.culture.caps', '{"google_trends": 48, "wikipedia": 200, "bluesky": 96, "gdelt": 120, "polymarket": 48, "kalshi": 48, "coingecko": 30, "youtube": 48, "reddit": 96, "twitch": 96}', 'migration 9019'),
    ('community.culture.every_min', '60', 'migration 9019'),
    ('community.culture.geo', '"US"', 'migration 9019'),
    ('community.culture.daily_usd', '0.75', 'migration 9019'),
    ('community.culture.links_per_day', '500', 'migration 9019'),
    ('community.culture.new_tags_per_day', '15', 'migration 9019'),
    ('community.culture.phenomena_per_day', '20', 'migration 9019'),
    ('community.culture.tracked_tags', '20', 'migration 9019'),
    ('community.culture.series_every_h', '6', 'migration 9019'),
    ('community.culture.lead_days', '30', 'migration 9019'),
    ('community.culture.lead_window_h', '72', 'migration 9019'),
    ('community.culture.rise_participation', '20', 'migration 9019')
ON CONFLICT (key) DO NOTHING;

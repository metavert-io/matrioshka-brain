-- Community edition: the narratives' look-back (owner-run backfill). The
-- narratives feature reads coins from the last few days only; the owner can
-- start a paced, resumable look-back that reads what came before:
--   1. stored graduates older than the reader's window, read by the same
--      reader under the look-back's own budget;
--   2. earlier graduates found on chain (pump.fun's migration account paged
--      back, PumpSwap's CreatePoolEvent decoded), kept in a table of their
--      own, never in community_graduations, so the viral numbers, base
--      rates, the "called it" record, screens and the lab never see them;
--      their survival is one later read of their pool ("as read on <date>"),
--      never 1 hour, 24 hours or 7 days;
--   3. culture history for the same days (Wikipedia's daily lists, the
--      followed tags' series) and the substance check over those coins.
-- Nothing runs until the owner starts it. Settings under
-- community.narratives.backfill_*, seeded at the end.

-- A look-back the owner started: the days asked for, the anchor (the oldest
-- stored graduation when it began: the chain is paged back from just before
-- it), the window's start (anchor minus the days), its model budget, and how
-- far the page-back got (`chain_cursor`, the oldest migration signature
-- looked at, and its time). One runs at a time; a stopped one resumes, a
-- finished one can be extended to more days.
CREATE TABLE community_backfill_runs (
    id               bigserial        PRIMARY KEY,
    days             integer          NOT NULL CHECK (days BETWEEN 1 AND 60),
    anchor_sig       text,
    anchor_at        timestamptz      NOT NULL,
    window_from      timestamptz      NOT NULL,
    state            text             NOT NULL CHECK (state IN ('running', 'stopped', 'done')),
    budget_usd       double precision NOT NULL CHECK (budget_usd >= 0),
    chain_cursor     text,
    chain_cursor_at  timestamptz,
    chain_done       boolean          NOT NULL DEFAULT false,
    signatures       integer          NOT NULL DEFAULT 0,
    transactions     integer          NOT NULL DEFAULT 0,
    unreadable       integer          NOT NULL DEFAULT 0,
    note             text,
    started_at       timestamptz      NOT NULL,
    started_by       text             NOT NULL,
    stopped_at       timestamptz,
    finished_at      timestamptz,
    updated_at       timestamptz      NOT NULL DEFAULT now()
);
CREATE UNIQUE INDEX community_backfill_runs_running ON community_backfill_runs ((true))
    WHERE state = 'running';

-- A graduate the look-back found on chain: its pool, coin, the migration
-- transaction (stored as evidence), when it graduated, the coin's creator as
-- PumpSwap's CreatePoolEvent names it, the SOL in its pool at graduation;
-- the coin's name and ticker from one read of its mint (a slice of a batch
-- read, kept as evidence); and one later read of its pool's SOL: alive (at
-- least half its starting SOL), dying (a tenth to a half) or dead (less), with
-- when it was read. Never a community_graduations row.
CREATE TABLE community_backfill_graduates (
    pool           text             PRIMARY KEY,
    mint           text             NOT NULL UNIQUE,
    signature      text             NOT NULL UNIQUE,
    slot           bigint           NOT NULL,
    graduated_at   timestamptz      NOT NULL,
    creator        text,
    base_raw       numeric(20,0)    NOT NULL,
    quote_raw      numeric(20,0)    NOT NULL,
    quote_vault    text             NOT NULL,
    base_decimals  smallint,
    evidence       bytea,
    symbol         text,
    name           text,
    token_program  text,
    mint_evidence  bytea,
    mint_read_at   timestamptz,
    now_sol        double precision,
    now_state      text             CHECK (now_state IS NULL OR now_state IN ('alive', 'dying', 'dead')),
    now_read_at    timestamptz,
    now_evidence   bytea,
    run_id         bigint           REFERENCES community_backfill_runs (id),
    found_at       timestamptz      NOT NULL DEFAULT now()
);
CREATE INDEX community_backfill_graduates_at ON community_backfill_graduates (graduated_at DESC);

-- Every coin the look-back read (`stored`: a stored graduate older than the
-- reader's window; `chain`: one it found on chain), and when: the pages say
-- "looked back on <date>" from this.
CREATE TABLE community_backfill_reads (
    mint     text        PRIMARY KEY,
    kind     text        NOT NULL CHECK (kind IN ('stored', 'chain')),
    run_id   bigint      REFERENCES community_backfill_runs (id),
    read_at  timestamptz NOT NULL
);

-- A look-back reading is a coin narrative of its own source, and its model
-- calls are counted apart (its budget, never the reader's daily one).
ALTER TABLE community_coin_narratives DROP CONSTRAINT community_coin_narratives_source_check;
ALTER TABLE community_coin_narratives ADD CONSTRAINT community_coin_narratives_source_check
    CHECK (source IN ('graduation', 'ask', 'backfill'));
ALTER TABLE community_narrative_calls DROP CONSTRAINT community_narrative_calls_kind_check;
ALTER TABLE community_narrative_calls ADD CONSTRAINT community_narrative_calls_kind_check
    CHECK (kind IN ('distill', 'merges', 'backfill'));

-- narrative_coins with the look-back's coins in it. The view as migration
-- 9017 (and any later edit of it) defines it is kept, renamed
-- narrative_coins_watched; narrative_coins becomes it plus the coins found
-- on chain, with four columns at the end: when the look-back read the coin
-- (null for coins read live), and for a coin found on chain its pool's
-- later read (state, SOL, when). A coin found on chain graduated, has no
-- survival at 1 hour, 24 hours or 7 days, and its buyers weren't counted.
-- The views built on narrative_coins (narrative_stats, substance_coins,
-- whatever else exists) are made again from their own definitions, so they
-- count the look-back's coins too.
DO $$
DECLARE
    dep record;
    names text[] := '{}';
    defs text[] := '{}';
    i integer;
BEGIN
    FOR dep IN
        SELECT DISTINCT v.oid, v.relname, pg_get_viewdef(v.oid, true) AS def
        FROM pg_depend d
        JOIN pg_rewrite r ON r.oid = d.objid
        JOIN pg_class v ON v.oid = r.ev_class
        WHERE d.refobjid = 'narrative_coins'::regclass AND v.oid <> 'narrative_coins'::regclass
        ORDER BY v.oid
    LOOP
        names := names || dep.relname::text;
        defs := defs || dep.def;
    END LOOP;
    FOR i IN REVERSE coalesce(array_length(names, 1), 0)..1 LOOP
        EXECUTE format('DROP VIEW %I', names[i]);
    END LOOP;
    ALTER VIEW narrative_coins RENAME TO narrative_coins_watched;
    CREATE VIEW narrative_coins AS
    SELECT w.*,
           b.read_at AS looked_back_at,
           NULL::text AS later_state,
           NULL::float8 AS later_sol,
           NULL::timestamptz AS later_read_at
    FROM narrative_coins_watched w
    LEFT JOIN community_backfill_reads b ON b.mint = w.mint
    WHERE w.source <> 'backfill'
    UNION ALL
    SELECT n.mint,
           g.pool,
           n.source,
           n.started_at,
           (n.started_at AT TIME ZONE 'UTC')::date,
           true,
           p.creator,
           coalesce(p.creator_funder, p.creator),
           coalesce(p.buyers_state, 'skipped'),
           p.organic,
           p.organic_est,
           p.exact,
           coalesce(p.organic_wallets, '{}'),
           NULL::text,
           NULL::text,
           NULL::text,
           n.claims_software,
           coalesce(b.read_at, n.at),
           g.now_state,
           g.now_sol,
           g.now_read_at
    FROM community_coin_narratives n
    JOIN community_backfill_graduates g ON g.mint = n.mint
    LEFT JOIN community_coin_participation p ON p.mint = n.mint
    LEFT JOIN community_backfill_reads b ON b.mint = n.mint
    WHERE n.state = 'done' AND n.source = 'backfill'
      AND NOT EXISTS (SELECT 1 FROM community_graduations x WHERE x.mint = n.mint);
    FOR i IN 1..coalesce(array_length(names, 1), 0) LOOP
        EXECUTE format('CREATE VIEW %I AS %s', names[i], defs[i]);
    END LOOP;
END $$;

-- ---- settings (defaults; `mb settings set` changes them) ----
INSERT INTO settings (key, value, updated_by) VALUES
    ('community.narratives.backfill_usd', '8', 'migration 9022'),
    ('community.narratives.backfill_per_day', '1500', 'migration 9022'),
    ('community.narratives.backfill_fetches_per_day', '4000', 'migration 9022'),
    ('community.narratives.backfill_chain_per_day', '5000', 'migration 9022'),
    ('community.narratives.backfill_substance', 'true', 'migration 9022')
ON CONFLICT (key) DO NOTHING;

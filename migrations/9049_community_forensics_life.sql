-- Wallet Forensics' whole-life reports (docs/ownership-2.md §7c): a coin
-- from its graduation until it was read. One row a coin, the latest report;
-- a read that fails leaves the report there was and says why.
CREATE TABLE community_forensics_life (
    mint      text        PRIMARY KEY,
    symbol    text,
    report    jsonb,
    credits   integer     NOT NULL DEFAULT 0,
    built_at  timestamptz,
    tried_at  timestamptz NOT NULL,
    error     text
);

-- A wallet's first SOL as a whole-life report read it: kept for good.
ALTER TABLE community_wallet_reads DROP CONSTRAINT community_wallet_reads_kind_check;
ALTER TABLE community_wallet_reads ADD CONSTRAINT community_wallet_reads_kind_check
    CHECK (kind IN ('funding', 'outflow', 'receiver', 'coin_in', 'tx', 'life_first'));

INSERT INTO settings (key, value, updated_by) VALUES
    ('community.wallets.life_credits', '10000', 'migration 9049'),
    ('community.wallets.life_hours', '12', 'migration 9049'),
    ('community.wallets.project_wallets', '[]', 'migration 9049')
ON CONFLICT (key) DO NOTHING;

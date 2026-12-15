-- Per-token extras refreshed for client apps: holder-count history
-- (kind 'holders_chart': [[unix_s, holders], ...]) and top traders by PnL
-- (kind 'top_traders'). Latest only; each row cites its response.
CREATE TABLE token_extras (
    mint        text        NOT NULL,
    kind        text        NOT NULL,
    fetched_at  timestamptz NOT NULL,
    data        jsonb       NOT NULL,
    evidence    bytea,
    PRIMARY KEY (mint, kind)
);

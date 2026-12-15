-- Token supply behind holder shares the provider leaves out, and its evidence
-- (a Solana getTokenSupply response).
ALTER TABLE holders ADD COLUMN supply float8;
ALTER TABLE holders ADD COLUMN supply_evidence bytea;

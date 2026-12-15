-- PumpSwap "boost" pools price against their quote vault plus virtual quote
-- reserves held in the pool account. Rows written before this column existed
-- have it NULL: their price_quote counted the vault alone, which is low for
-- boost pools (about one busy pool in six, Dec 2026).
ALTER TABLE pool_reserves ADD COLUMN virtual_quote BIGINT;

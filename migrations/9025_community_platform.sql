-- Community edition: the platform fixes from the threat model's gate round
-- (budgets, load, privacy).

-- Chain credits (TM-48): lower daily caps for the trader facts that anyone
-- or any signed-in wallet can start, and a cap of their own for reads of
-- holders' own holdings (they used exit math's before). A value the owner
-- changed is left as it is: only rows still at migration 9015's seed move.
UPDATE settings SET value = '1000', updated_by = 'migration 9025', updated_at = now()
 WHERE key = 'community.facts.exit_reads_per_day' AND value = '3000'
   AND updated_by = 'migration 9015';
UPDATE settings SET value = '100', updated_by = 'migration 9025', updated_at = now()
 WHERE key = 'community.facts.trades_reads_site_per_day' AND value = '300'
   AND updated_by = 'migration 9015';
INSERT INTO settings (key, value, updated_by) VALUES
    ('community.facts.holding_reads_per_day', '500', 'migration 9025'),
    ('community.facts.holding_reads_per_wallet', '20', 'migration 9025')
ON CONFLICT (key) DO NOTHING;

-- Telegram links keep only the chat id: the @username isn't kept (TM-59).
UPDATE community_telegram_links SET username = NULL WHERE username IS NOT NULL;

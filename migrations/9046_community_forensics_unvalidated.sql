-- Wallet Forensics: holders may see coordination before it is validated
-- (docs/ownership-2.md §6). Off by default: when the owner
-- turns it on, everyone who passes the holder gate (the site and /api/v1)
-- also sees coordination links and groups whose types aren't validated yet,
-- each marked `"unvalidated": true`. Paper-trail links are unaffected; the
-- owner's view doesn't change.
INSERT INTO settings (key, value, updated_by) VALUES
    ('community.wallets.holders_see_unvalidated', 'false', 'migration 9046')
ON CONFLICT (key) DO NOTHING;

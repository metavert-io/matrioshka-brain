-- Threat-model fixes for the Telegram bot (FIX-1): TM-62 and TM-63.
--
-- The demo bot asks questions about the market as a whole (an answer that
-- names a coin is never posted): the seeded questions are replaced while
-- they are still the seed (the owner hasn't set their own).
UPDATE settings
   SET value = '[
        "How many of today''s PumpSwap graduates are already dead?",
        "How many of today''s graduates lost most of their pool within an hour?",
        "How did today''s graduates that failed the brain''s checks do, next to the ones that passed?",
        "How many coins graduated in the last 24 hours, and how many are still alive?",
        "How many of today''s graduates had most of their supply in a few wallets?",
        "What share of last week''s graduates were still alive a day later?",
        "How has SOL moved in the last 5 hours?",
        "What narratives are real right now?"
       ]'::jsonb,
       updated_at = now(),
       updated_by = 'migration 9031'
 WHERE key = 'community.telegram.demo_questions'
   AND updated_by IN ('migration 9016', 'migration 9021');

-- Answers a minute in the official group, whoever asks.
INSERT INTO settings (key, value, updated_by) VALUES
    ('community.telegram.group_per_min', '1', 'migration 9031')
ON CONFLICT (key) DO NOTHING;

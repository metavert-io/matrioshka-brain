-- Fills and outcomes find their intent (and position) by id.
CREATE INDEX journal_intent_id ON journal (((record->>'id')::bigint)) WHERE kind = 'intent';

-- Phase 5 (5.6): a priority-fee reading on one pool's accounts is tagged
-- with the pool's instrument id; network-wide readings have none.
ALTER TABLE network_stats ADD COLUMN instrument integer;

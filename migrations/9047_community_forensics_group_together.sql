-- Wallet Forensics' scanner (docs/ownership-2.md): each group's coins bought
-- together, counted once by the run job when it stores the run (how many
-- graduates at least two members bought early in the tape's last 60 days,
-- and the newest of them), so the scanner's `coins` and `recent` orders never
-- read every member's trading on a request. A run from before this table has
-- no rows; the scanner then counts them itself.
CREATE TABLE community_forensics_group_together (
    run_id  bigint      NOT NULL,
    gid     text        NOT NULL,
    coins   integer     NOT NULL,
    newest  timestamptz,
    PRIMARY KEY (run_id, gid),
    FOREIGN KEY (run_id, gid) REFERENCES community_forensics_groups (run_id, gid) ON DELETE CASCADE
);

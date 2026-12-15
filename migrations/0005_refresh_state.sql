-- When the tracked refresh last tried each item (a warm pool's minute bars
-- and trades), so a pass cut short by the daily cap resumes with the stalest
-- items instead of starting the list again.
CREATE TABLE refresh_state (
    kind  text        NOT NULL,
    key   text        NOT NULL,
    at    timestamptz NOT NULL,
    PRIMARY KEY (kind, key)
);

-- Community edition: the Founder Badge. One row per landed claim: the
-- wallet that paid the price to the treasury and received the badge, the
-- claim's transaction (signature, slot, block time when known) and when the
-- brain recorded it. A wallet holds at most one row per badge mint and
-- network; founders are numbered by (slot, signature). Rows are never
-- changed or deleted.
CREATE TABLE community_badges (
    network      text NOT NULL,
    mint         text NOT NULL,
    wallet       text NOT NULL,
    signature    text NOT NULL UNIQUE,
    slot         bigint NOT NULL,
    block_time   timestamptz,
    recorded_at  timestamptz NOT NULL,
    PRIMARY KEY (network, mint, wallet)
);
CREATE INDEX community_badges_order ON community_badges (network, mint, slot, signature);

CREATE FUNCTION community_badges_keep() RETURNS trigger LANGUAGE plpgsql AS $$
BEGIN
    RAISE EXCEPTION 'a recorded badge claim is never changed or deleted';
END
$$;
CREATE TRIGGER community_badges_keep
    BEFORE UPDATE OR DELETE ON community_badges
    FOR EACH ROW EXECUTE FUNCTION community_badges_keep();

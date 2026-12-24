-- Community edition: each sign-in records the holder's agreement to the
-- Terms of Service. The message the wallet signed carries the line "By
-- signing in, I agree to the Terms of Service at <url>."; the row keeps that
-- exact message, its SHA-256 (hex), the signature (base58) and the nonce it
-- answered. Rows are never changed or deleted.
CREATE TABLE community_terms_acceptances (
    id              bigserial PRIMARY KEY,
    wallet          text NOT NULL,
    terms_url       text NOT NULL,
    accepted_at     timestamptz NOT NULL,
    message         text NOT NULL,
    message_sha256  text NOT NULL,
    signature       text NOT NULL,
    nonce           text NOT NULL UNIQUE
);
CREATE INDEX community_terms_acceptances_wallet ON community_terms_acceptances (wallet, accepted_at DESC);

CREATE FUNCTION community_terms_acceptances_keep() RETURNS trigger LANGUAGE plpgsql AS $$
BEGIN
    RAISE EXCEPTION 'a recorded agreement is never changed or deleted';
END
$$;
CREATE TRIGGER community_terms_acceptances_keep
    BEFORE UPDATE OR DELETE ON community_terms_acceptances
    FOR EACH ROW EXECUTE FUNCTION community_terms_acceptances_keep();

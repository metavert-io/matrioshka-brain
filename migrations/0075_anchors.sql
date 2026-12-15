-- Phase 8 (8.1, 8.3): proof of foresight. Every record the brain keeps
-- (the engine journal's records as the tailer copies them, policy versions,
-- models, memos, proposals) becomes a leaf in a batch; each batch's Merkle
-- root goes on Solana in one Memo transaction. The format is mb-anchor/1
-- (crates/anchor): a proof is rebuilt at any time from the leaves kept here.

-- The journal frame's payload, byte for byte, as the tailer read it: the
-- bytes a journal leaf commits to (the JSON copy in `record` is not
-- byte-stable). Null for rows copied before Phase 8: those are never
-- anchored.
ALTER TABLE journal ADD COLUMN raw bytea;

CREATE TABLE anchor_batches (
    id           bigserial PRIMARY KEY,
    -- The Merkle root, 32 bytes.
    root         bytea NOT NULL CHECK (length(root) = 32),
    count        integer NOT NULL CHECK (count > 0),
    -- {kind: [first ref, last ref]} for each kind in the batch, refs as
    -- strings (a journal seq in decimal, a hash in hex, an id in decimal).
    ranges       jsonb NOT NULL,
    -- The memo the transaction carries: mb-anchor/1 <root> <id> <count>.
    memo         text NOT NULL,
    -- mainnet, devnet or localnet.
    network      text NOT NULL,
    -- The anchor key that signs it (base58), the transaction's only signer.
    anchor_key   text,
    -- pending until its transaction lands. `failed` is never set by the
    -- job (a batch's leaves never move to another batch, so it keeps
    -- trying); it is there for the owner to mark one given up.
    state        text NOT NULL DEFAULT 'pending'
                 CHECK (state IN ('pending', 'landed', 'failed')),
    -- The latest attempt's signature (base58), written before it is sent,
    -- and the last block height its blockhash is valid at: past it, a
    -- signature the chain doesn't know never lands.
    signature    text,
    valid_until  bigint,
    slot         bigint,
    block_time   timestamptz,
    attempts     integer NOT NULL DEFAULT 0,
    last_error   text,
    created_at   timestamptz NOT NULL DEFAULT now(),
    sent_at      timestamptz,
    landed_at    timestamptz
);
CREATE INDEX anchor_batches_pending ON anchor_batches (id) WHERE state = 'pending';

-- One row per leaf. Anchoring is per network: a record is in exactly one
-- batch on each network (UNIQUE (network, kind, ref)), so switching
-- MB_ANCHOR_NETWORK commits every record again on the new one and never
-- sends another network's batch there.
CREATE TABLE anchor_leaves (
    batch_id  bigint NOT NULL REFERENCES anchor_batches (id),
    -- The batch's network, copied from it.
    network   text NOT NULL,
    -- The leaf's index in its batch, from 0.
    pos       integer NOT NULL,
    -- journal | policy | model | memo | proposal
    kind      text NOT NULL
              CHECK (kind IN ('journal', 'policy', 'model', 'memo', 'proposal')),
    ref       text NOT NULL,
    -- The committed bytes (the journal payload, or the row's canonical JSON).
    content   bytea NOT NULL,
    leaf      bytea NOT NULL CHECK (length(leaf) = 32),
    PRIMARY KEY (batch_id, pos),
    UNIQUE (network, kind, ref)
);
CREATE INDEX anchor_leaves_record ON anchor_leaves (kind, ref);

-- Leaves are append-only.
CREATE FUNCTION anchor_leaves_append_only() RETURNS trigger AS $$
BEGIN
    RAISE EXCEPTION 'anchor leaves are append-only';
END;
$$ LANGUAGE plpgsql;

CREATE TRIGGER anchor_leaves_append_only
    BEFORE UPDATE OR DELETE ON anchor_leaves
    FOR EACH ROW EXECUTE FUNCTION anchor_leaves_append_only();

-- A batch's root, count, ranges, memo and network never change, and a
-- batch is never deleted; a landed batch stays landed. A landed batch's
-- block time may only be filled in once, when the node didn't know it at
-- landing (NULL → a value).
CREATE FUNCTION anchor_batches_fixed() RETURNS trigger AS $$
BEGIN
    IF TG_OP = 'DELETE' THEN
        RAISE EXCEPTION 'anchor batches are never deleted';
    END IF;
    IF NEW.root IS DISTINCT FROM OLD.root
       OR NEW.count IS DISTINCT FROM OLD.count
       OR NEW.ranges IS DISTINCT FROM OLD.ranges
       OR NEW.memo IS DISTINCT FROM OLD.memo
       OR NEW.network IS DISTINCT FROM OLD.network
       OR NEW.created_at IS DISTINCT FROM OLD.created_at THEN
        RAISE EXCEPTION 'a batch''s root, count, ranges, memo and network never change';
    END IF;
    IF OLD.state = 'landed' AND (NEW.state IS DISTINCT FROM OLD.state
       OR NEW.signature IS DISTINCT FROM OLD.signature
       OR NEW.slot IS DISTINCT FROM OLD.slot) THEN
        RAISE EXCEPTION 'batch % has landed', OLD.id;
    END IF;
    IF OLD.state = 'landed' AND OLD.block_time IS NOT NULL
       AND NEW.block_time IS DISTINCT FROM OLD.block_time THEN
        RAISE EXCEPTION 'batch % has its block time', OLD.id;
    END IF;
    RETURN NEW;
END;
$$ LANGUAGE plpgsql;

CREATE TRIGGER anchor_batches_fixed
    BEFORE UPDATE OR DELETE ON anchor_batches
    FOR EACH ROW EXECUTE FUNCTION anchor_batches_fixed();

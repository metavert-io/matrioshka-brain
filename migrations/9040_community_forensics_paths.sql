-- Community edition: Wallet Forensics' hidden-ownership evidence: multi-hop money paths read for
-- candidates only (funding back a few hops, profits forward), exchange
-- deposit-address reuse enabled per exchange after a recorded check, and
-- co-signed evidence. Spec: docs/ownership-2.md §4a-§4c; engine:
-- crates/service/src/community/forensics/{paths,exchanges,cosign,trace}.rs.

-- Every per-wallet read the money paths made, kept as the cache the next
-- run reads from (a stopped run resumes from here) and as the trail of
-- every number: `rows` are the transfers the answer gave, compacted (the
-- signature, slot, block time, sender, receiver, mint, raw amount and
-- whether a top-level instruction made it), `facts` what else the read
-- showed (the relayer rule's span, memos, whether the answer had more),
-- `evidence` the stored answers' hashes (hex). Kinds:
--   funding   the address's first incoming SOL (oldest first)
--   outflow   SOL it sent itself (top-level transfers, at least 0.05 SOL)
--   receiver  a wallet several candidates sent SOL to: its SOL transfers
--             both ways and its latest signatures (relayer rule, memos)
--   coin_in   the coin (`key`: its mint) sent to a wallet that sold it
--   tx        a transfer's transaction read again and decoded by the brain
--             (`address` is the signature): the second decoder
-- Funding never changes (kept); the others are read again after a week and
-- pruned after 62 days.
CREATE TABLE community_wallet_reads (
    address   text        NOT NULL,
    kind      text        NOT NULL CHECK (kind IN ('funding', 'outflow', 'receiver', 'coin_in', 'tx')),
    key       text        NOT NULL DEFAULT '',
    state     text        NOT NULL CHECK (state IN ('ok', 'none', 'failed')),
    rows      jsonb       NOT NULL DEFAULT '[]',
    facts     jsonb       NOT NULL DEFAULT '{}',
    evidence  text[]      NOT NULL DEFAULT '{}',
    credits   integer     NOT NULL DEFAULT 0,
    read_at   timestamptz NOT NULL,
    PRIMARY KEY (address, kind, key)
);
CREATE INDEX community_wallet_reads_kind ON community_wallet_reads (kind, read_at DESC);

-- The per-exchange check (docs/ownership-2.md §4b): does this exchange give
-- each customer its own Solana deposit address? Sampled from the
-- exchange's labelled hot wallets' incoming sweeps; every answer kept.
-- `same_deposit` links exist only for an exchange listed in
-- community.wallets.deposit_exchanges whose latest check here says
-- `per_customer`.
CREATE TABLE community_wallet_exchange_checks (
    id          bigserial   PRIMARY KEY,
    exchange    text        NOT NULL,
    result      text        NOT NULL CHECK (result IN ('per_customer', 'shared', 'inconclusive')),
    method      text        NOT NULL,
    facts       jsonb       NOT NULL,
    evidence    text[]      NOT NULL DEFAULT '{}',
    credits     integer     NOT NULL DEFAULT 0,
    checked_at  timestamptz NOT NULL
);
CREATE INDEX community_wallet_exchange_checks_latest ON community_wallet_exchange_checks (exchange, checked_at DESC);

INSERT INTO settings (key, value, updated_by) VALUES
    ('community.wallets.path_credits', '5000', 'migration 9040'),
    ('community.wallets.path_hops', '3', 'migration 9040'),
    ('community.wallets.path_wallets', '25', 'migration 9040'),
    ('community.wallets.deposit_exchanges', '[]', 'migration 9040')
ON CONFLICT (key) DO NOTHING;

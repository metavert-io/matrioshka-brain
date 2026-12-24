-- Community edition: the Founder Badge's supply cap. A hold is a claim the
-- brain has signed for a wallet and that may still land: it counts until
-- `expires_at` (well past the claim's blockhash, after which it can't land)
-- or until that wallet's claim is recorded. The brain signs a claim only
-- while the badges claimed (recorded or minted, whichever is more) plus
-- other wallets' live holds are under the supply, so the supply can't be
-- passed. One hold per wallet: a newer claim for the same wallet replaces
-- it (only one of a wallet's claims can ever land).
CREATE TABLE community_badge_holds (
    network     text NOT NULL,
    mint        text NOT NULL,
    wallet      text NOT NULL,
    expires_at  timestamptz NOT NULL,
    PRIMARY KEY (network, mint, wallet)
);

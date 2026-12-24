# Privacy and data

A forecast log about a public market could become a profile of its participants. The European Data Protection Board advises that personal data should generally not be stored on a blockchain, treats hashes of personal data as personal data, notes that on-chain identifiers including wallet addresses "may constitute personal data when they enable direct or indirect identification", and asks controllers to evaluate their processing, with an impact assessment where one applies, before using a blockchain ([EDPB 2026](https://www.edpb.europa.eu/system/files/2026-07/edpb_guidelines_202502_blockchain_v2_en.pdf)).

## No wallet addresses in any leaf

Draft 1 carried coin creators as salted commitments and claimed that deleting a salt erased the link. Both reviewers showed that this was wrong: each commitment sat beside a pool whose creator anyone can read on chain, and one salt per creator linked every record about that creator.

Draft 2 removes creators from public leaves. No entry, opaque leaf, attachment or free text may contain a person's wallet address in any form: plain, hashed, salted or abbreviated. A method that needs a creator derives it from the chain ([SPEC 11](spec:11)).

## Data minimization, not anonymity

This is data minimization, not anonymity:

- every subject names a pool;
- the chain links each pool to the wallet that created its coin;
- whether that address relates to an identifiable person depends on context;
- everything anchored is public for good.

Free text and attachments are screened before logging. Attachments may later be deleted, leaving their hash, though copies taken by readers may remain.

## Chain data only

Every sealed record and released dataset uses only Solana data read over RPC, never a commercial market-data feed, so that anyone may store and redistribute it, subject to the RPC providers' terms, which the analysis plan checks before release.

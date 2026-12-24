# Appendix C. The first implementation in detail, and status

## System 1 and System 2

**System 1** is a Rust engine with a deterministic decision core. It keeps market state in memory, computes features incrementally, evaluates models (rules, linear models and gradient-boosted trees) and risk checks, and journals every input and decision so that a simulator reproduces live decisions. A latency gate in its test suite requires an event-to-decision 99th percentile under 50 µs on a synthetic workload.

**System 2** is a separate process that discovers and screens pools, writes research memos with an LLM under a grounding check that every number in a memo appears in the evidence it cites, and prepares policies for System 1.

## The community edition's verdict

On each graduation the edition reads, in parallel and within a daily cap on chain reads:

- the coin's largest holders (including a split-supply pattern of ten or more near-identical largest accounts);
- the pool's vaults and outstanding LP tokens;
- the pool's latest 100 transaction signatures (to judge whether it was filled by few);
- the first minute's buyers on the bonding curve, waited for only a bounded time.

With the mint's authorities and sale blockers, it runs the screen rules that need only these chain facts and publishes the verdict with latency stamps (block time, heard, checked, published); the design targets are a median under 2 s and a 95th percentile under 5 s from block time to publication.

Later looks at 15 minutes, 1 hour and 6 hours use, in the 15-minute screen, a commercial market-data provider, so that screen cannot be the basis of a sealed claim; every claim of the [first implementation](wp:first-implementation) uses chain data only. The edition publishes facts, never advice.

## mb-anchor/1 in detail

Every ten minutes by default, the first scheme built a Merkle tree over new domain-separated leaves (its roots equal RFC 6962's for every size from 1 to 2,000, which we checked) and anchored the root in one Solana memo, signed by a dedicated key in an isolated signer that allowed only the Memo and compute-budget programs, one memo format, a price cap and daily caps. Three verifiers (Rust, Python and browser) checked inclusion proofs against shared vectors.

The audit of 20 December 2026 found, besides the points listed under [What the first version taught us](wp:first-implementation/what-the-first-version-taught-us):

- a devnet anchor would have verified as a mainnet seal;
- verifiers read `confirmed` rather than `finalized`;
- inclusion proofs were not tied to a leaf's index and the tree's size;
- the rules defining a hit were corrected after outcomes were visible, honestly but indistinguishably from tuning;
- the Python and TypeScript verifiers were ports of the Rust code that copied its quirks, so three verifiers amounted to one check.

An interim upgrade (seal-aware counting, published leaves, a pinned key, an anchor-only signer, and no creator addresses, following draft 2) was deployed on 21 December 2026.

## Status

Status of each component on 21 December 2026:

| Component | Status |
|---|---|
| `{{tag}}` specification and `pof-pumpfun/1` profile | Draft 2, with a changelog of every change and its source; this whitepaper matches it |
| Test vectors and their generator | Regenerated for draft 2 |
| Python, Rust and TypeScript reference verifiers; conformance and attack suite | Done for draft 2 (version 0.2.0): all three pass every test vector and agree on all 87 conformance cases; a live smoke test runs their HTTP paths against a local server |
| Go verifier written from the draft-1 text alone by a different model, offline | Built; its 44 notes on ambiguities were reconciled in draft 2. A different language and model is not proof of independence, but it exposed real ambiguities |
| Producer: verdict, latency stamps, later looks, research, public record | Built in the community edition |
| Producer: `mb-anchor/1` anchoring, signer, three version-1 verifiers | On Solana mainnet since 21 December 2026, 13:50 UTC (first batch: 3,523 records), signed by an anchor-only key pinned in DNS |
| Interim upgrade (compute limit, anchor-only key, balance floor, pinned key, only sealed claims counted, downloadable leaves, no creator addresses) | Deployed 21 December 2026 |
| `{{tag}}` log, rules, claims, chain resolver, coverage, tiles, OpenTimestamps, evidence packages in the producer | Planned |
| Mainnet anchoring | On for `mb-anchor/1` (one batch a minute); the `{{tag}}` log is planned |

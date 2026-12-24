# The first implementation

The producer evaluated is the community edition of Matrioshka-brain, a research system for Solana token markets built in December 2026 (this site); nothing in `{{tag}}` depends on it. It follows a standard dual-process split ([Booch et al. 2021](https://doi.org/10.1609/aaai.v35i17.17765)):

- **System 1**, a deterministic engine that never waits on an LLM, reads chain facts within seconds of each graduation (the mint's authorities, the largest holders, the pool's first transactions, the bonding curve's history) and publishes a verdict whose checks each pass, fail or are "not checked".
- **System 2**, an LLM research agent, studies the record and proposes checks and models that System 1 can adopt only as a new frozen model or rule version.

The edition trades on paper only and holds no key that can trade.

::figure brain-status

## The rules

At roughly 800 graduations a day, the claims for the whole population come from System 1. Four rules forecast `reserve_below` at one shared endpoint 216,450 slots after graduation:

| Rule | Window opens after graduation | Forecaster |
|---|---|---|
| **G0** | 450 slots (about three minutes) | The verdict's label (`fail` predicts the event) and a probability from a frozen model M0: two separate forecasters |
| **G15** | 2,700 slots | A frozen model M15 that may also use the pool's first fifteen minutes |
| **S2** (if built) | 9,000 slots (an hour) | The LLM agent, on a chain-chosen one in sixteen graduates |
| **S2-twin** (if built) | 9,000 slots | System 1's model M60, on every graduate, at the same information cutoff as S2 |

::figure rules

## What the first version taught us

The first anchoring scheme, `mb-anchor/1`, was built with care (a dedicated key behind a signer with its own policy, three verifiers with shared vectors) and still left the sceptic's questions open. An audit on 20 December 2026 found that:

- the public record counted flags never sealed;
- re-screens of surviving coins counted as further correct checks, without a base rate, so failing nearly everything scored well;
- batches were not chained and their leaves not downloadable, so two roots would have gone unnoticed;
- outcomes were the operator's own readings;
- every anchor would have failed on mainnet, because a local simulator's Memo program was cheaper than the deployed one.

Each was a property the design never stated, and the lesson is to put such checks into a protocol that someone else's verifier enforces ([Appendix C](wp:appendix-c)).

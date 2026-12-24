# Introduction

## The problem

Forecasters, signal sellers and, increasingly, AI agents publish lists of calls with a hit rate. A reader cannot tell whether misses were deleted, calls written after the fact, "hit" defined after the outcomes were known, outcomes misreported, or easy cases chosen.

A survey of LLM trading agents finds that almost none of that literature addresses audit, and that "a record that the agent itself can rewrite after the fact is self-report" ([Ren et al. 2026](https://arxiv.org/abs/2611.40358)). Their backtests suffer look-ahead through training data ([Li et al. 2025](https://arxiv.org/abs/2510.07920); [Benhenda 2026](https://arxiv.org/abs/2601.13770)), and reported advantages shrink over longer and broader tests ([Li et al. 2026](https://doi.org/10.1145/3770854.3785702)). Prospective evaluation is the accepted remedy ([Karger et al. 2025](https://arxiv.org/abs/2409.19839); [Nosek et al. 2018](https://doi.org/10.1073/pnas.1708274114)); what is missing is a way to make a prospective record checkable by strangers without a trusted host.

Anchoring a hash of one's records on a blockchain has been done several times ([Craib 2018](https://medium.com/numerai/numerai-reveals-erasure-unstoppable-peer-to-peer-data-feeds-4fbb8d92820a); [Metaculus 2021](https://www.metaculus.com/notebooks/8942/metaculus-x-tezos-collab/); [Pico 2026](https://github.com/piiiico/prediction-anchors); [Gürpinar and Gulum 2026](https://doi.org/10.3389/fbloc.2026.1975022)). But a row that verifies against a root anchored at time *T* "existed, in exactly those bytes, at T", which for back-filled rows "does not show they were written before their outcomes" ([Pico 2026](https://github.com/piiiico/prediction-anchors)), and anchoring "does not establish that the committed records were correct, complete, or honestly generated" ([Gürpinar and Gulum 2026](https://doi.org/10.3389/fbloc.2026.1975022)).

## What a log can and cannot show

"Complete" covers four different properties, which an earlier draft of this paper conflated:

1. **Committed-prefix integrity.** The leaves published for every anchored checkpoint are the leaves the producer anchored, and its pinned key anchored one history.
2. **Enumerated-population coverage.** For a population defined by a chain method and an audit interval chosen by the reader, which members received a counted forecast.
3. **Scored-outcome coverage.** Of those members, how many have a forecast whose outcome was resolved and scored.
4. **Producer-output capture.** Every forecast the producer made was logged.

`{{tag}}` establishes the first under the assumptions set out in the [threat model](wp:threat-model/assumptions), measures the second and third beside every score, and cannot establish the fourth: a verifier sees the log, not the producer. Certificate Transparency closes that gap from outside, through clients that refuse unlogged certificates ([RFC 9162](https://www.rfc-editor.org/rfc/rfc9162)); forecasts have no such enforcement.

We therefore call the records **population-auditable**, not population-complete. Likewise, the counting rule is **non-anticipating** (whether a forecast counts is fixed before its window opens), which is narrower than statistical independence between inclusion and outcome: the choice of subjects can still depend on what the producer knew.

## Contributions

1. **A threat model and an exact statement of the guarantees** of a forecast log ([Threat model](wp:threat-model)), with each attack marked prevented, detected, disclosed or not addressed.
2. **The `{{tag}}` protocol, draft 2** ([Protocol](wp:protocol), [Counting, outcomes and coverage](wp:counting), [Verification](wp:verification)): an application profile of transparency logs with hashed rules whose versions never overlap, a non-anticipating counting rule, chain-defined populations enumerated over a verifier-chosen audit interval, outcomes recomputed from the chain with agreement across RPC endpoints, the coverage ladder beside every score, and assurance states, bound to Solana without an on-chain program (forks are detected, not prevented).
3. **An open specification and implementations**: the specification (CC BY 4.0), a separate `pof-pumpfun/1` profile, test vectors, three reference verifiers that agree on an 87-case conformance and attack suite, and a fourth verifier written from the draft-1 text alone by a different model, whose notes shaped draft 2.
4. **An analysis plan and a lesson** ([The first implementation](wp:first-implementation), [Evaluation plan](wp:evaluation-plan)): a 28-day prospective study of every pump.fun graduation, to be registered before its window opens, and how a carefully built first anchoring scheme still allowed an inflated record.

We do not claim that the producer's forecasts are skilful; a null result still tests the protocol. As of 21 December 2026 the specification is at draft 2, the producer's first scheme, `mb-anchor/1`, now seals its checks on Solana mainnet, its `{{tag}}` log is planned, and no result exists ([Appendix C](wp:appendix-c)).

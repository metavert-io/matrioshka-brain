# Abstract

*Proof of Foresight: A Transparency-Log Protocol for Population-Auditable Forecast Track Records.* Jon Radoff (Metavert). Version 1.0, 21 December 2026. DOI 10.5281/zenodo.25524316.

It describes protocol `{{tag}}` draft 2 (the [specification](spec:introduction), `{{draft}}`, and the profile [`pof-pumpfun/1`](spec:profile)) and was checked against their final text; where they differ, the specification governs. No number in this version is a result: every result waits for a window that has not yet opened, under an analysis plan that will be registered before it does.

## In brief

A forecast track record is a claim about the past made by the party that benefits from it. Proof of Foresight (`{{tag}}`) lets a stranger check, from public data alone, properties narrower than "every forecast was recorded".

A producer writes its forecasts, the rules that decide them and per-rule coverage statements into an append-only Merkle log in the style of Certificate Transparency, publishes every leaf, and anchors each checkpoint in a Solana memo that names the previous one.

Given an audit interval, a verifier checks:

- that the published log is the one history the producer's pinned key anchored;
- that each counted forecast was sealed before the outcome window it states, so that whether it counts cannot depend on its outcome;
- that its rule came first;
- that its outcome follows from finalized chain data.

It enumerates the population from the chain, shows every score beside a **coverage ladder** (population, eligible, listed, claimed, counted, resolved, scored) and beside every other rule on that population, and gives each record an **assurance state**: complete, qualified or failed.

Forecasts never logged, other logs and Sybil producers remain out of its sight: selection is made visible, not impossible. Logs hold no wallet addresses.

The parts are standard; the contribution is an application profile whose populations and outcomes are recomputed from the chain. Its first implementation forecasts, for every pump.fun graduation, whether the pool's SOL reserve, averaged over the hour before a fixed endpoint, is below 10% of its graduation deposit.

The whitepaper gives the threat model, the protocol, a proof sketch under explicit assumptions and a 28-day analysis plan. Since every claim is public before its window, the study will measure forecasting under publication, which may itself move thin markets. Results are pending.

::figure overview

## How to read it

The chapters follow the paper's sections:

| Chapter | What it covers |
|---|---|
| [Introduction](wp:introduction) | The problem, and the four properties "complete" can mean |
| [Related work](wp:related-work) | Transparency logs, anchored forecasts, track-record standards, pump.fun measurement |
| [Threat model](wp:threat-model) | The producer as adversary, the assumptions, and what each attack meets |
| [Protocol](wp:protocol) | Entries, the log, anchoring on Solana, pins, data availability, assurance states |
| [Counting, outcomes and coverage](wp:counting) | The counting rule, the reserve predicate, populations, the ladder, scores |
| [Verification and security argument](wp:verification) | What a verifier reads, a proof sketch, and the cost |
| [Privacy and data](wp:privacy) | No wallet addresses in any leaf: data minimization |
| [The first implementation](wp:first-implementation) | Matrioshka-brain's community edition, and what its first anchoring scheme taught |
| [Evaluation plan](wp:evaluation-plan) and [Results](wp:results) | The 28-day study, and its pending results |
| [Limitations and ethics](wp:limitations-and-ethics) | What remains open, and the harms considered |
| Appendices [A](wp:appendix-a) to [D](wp:appendix-d) | Protocol details, the profile, the first implementation in detail, planned results |

The [Developer's Guide](guide:quickstart) shows how to run a verifier and produce a log.

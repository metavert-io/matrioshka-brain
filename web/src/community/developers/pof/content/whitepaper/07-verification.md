# Verification and security argument

## Inputs and levels

A verifier takes the log's origin and pins, RPC endpoints, the audit interval and, at the highest level, Bitcoin block headers ([SPEC 9.1](spec:9.1)). It never uses the producer's API for anything on the chain.

It reads each endpoint's history horizon, the lowest block it still holds ([Solana getFirstAvailableBlock](https://solana.com/docs/rpc/http/getfirstavailableblock)), and reports an endpoint whose history does not reach (`history_horizon`) rather than trusting its silence. It requests version-1 transactions, which mainnet now carries ([Solana getTransaction](https://solana.com/docs/rpc/http/gettransaction); [SIMD-0385](https://github.com/solana-foundation/solana-improvement-documents/blob/main/proposals/0385-transaction-v1.md)).

Its level is one of four ([SPEC 14](spec:14)):

| Level | Checks |
|---|---|
| `inclusion` | One receipt. |
| `audit` | Anchors, leaves, seal slots. |
| `record` | Adds outcomes, populations, coverage and the assurance state, with agreement across endpoints. |
| `independent` | Adds OpenTimestamps, pin dates, two independent endpoints and local signature checks. |

[Appendix A](wp:appendix-a/verification-steps) lists the eleven steps, V1 to V11.

## Proof sketch

Under A1 to A6 ([Assumptions](wp:threat-model/assumptions)), for a record that is not `failed`:

1. **Committed-prefix integrity.** The verifier recomputes every anchored root from the published leaves; by A1 no other leaves give those roots, and any checkpoint the key signed that is inconsistent with them is a fork. By A3 every anchor statement is listed by some endpoint, so a second history cannot be hidden from the union of their listings.
2. **Non-anticipation.** A counted claim's leaf lies under the anchor that seals it (claim 1), whose slot is final (A2) and below the claim's stated start; so its bytes, window included, existed before the window opened, whatever the producer's clock says.
3. **Fixed rules.** The rule deciding a counted claim is the one whose leaf hash it cites, at a lower index and therefore sealed no later than the claim (claim 1 and A1), and versions apply to disjoint subjects.
4. **Derived outcomes.** Each scored result is the outcome method's function of finalized chain data, computed on every endpoint whose history reaches it, with agreement required (A3); the method is deterministic and decodes the programs correctly (A6).
5. **Enumerated-population coverage.** The ladder's `population` rung is the method's member set over the audit interval, by the same argument as claim 4.

Not claimed: producer-output capture; independence between inclusion and outcome; the absence of other logs, keys or rules; or that the predicate means more than its definition.

A `qualified` record weakens these claims where its codes say: a gap in the chain of anchors weakens claim 1, a declared compromise replaces part of the history with the producer's word, and an endpoint whose history does not reach weakens claims 1, 4 and 5.

We give a sketch with explicit assumptions rather than game-based proofs because the guarantees compose standard log properties with chain reads, and their weak points are the assumptions, which a proof would take as given.

## Cost of verification

The work grows with:

- the anchors;
- the leaves (one bundle per 256);
- the population (one transaction per member);
- the outcomes: every vault transaction in two hour-long spans per claim, a handful of calls for a quiet pool and thousands for a busy one. That is the price of an outcome that a one-slot trade cannot move.

Beyond a budget of 1,000, transactions that merely mention the key are fetched only when their listing shows a `{{tag}}` memo, so spam cannot multiply the work. The [evaluation plan](wp:evaluation-plan) measures full and incremental audits.

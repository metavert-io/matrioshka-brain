# Proof of Foresight profile `pof-pumpfun/1`: pump.fun graduations and PumpSwap reserves

Status: **draft 2**, 2026-12-20, for `pof/1-draft2` (`SPEC.md`). Licence: CC BY 4.0.

This profile defines two methods (SPEC 8) for forecasts about coins that pump.fun moves to PumpSwap:

| Method | Kind | Section |
|---|---|---|
| `pumpfun.graduations/1` | population | 2 |
| `pumpswap.reserve-twab-below/1` | outcome | 3 |

They were section 8.3 and 8.4 of draft 1. They live apart from the core because they depend on two upgradable
programs' data layouts, which can change without notice; the core protocol does not (Gemini review, 7a-10). Draft 1's
outcome method `pumpswap.pool-sol-below/1` is withdrawn: it read the reserve at one slot, which a buy one slot before
the endpoint and a sale one slot after could flip for a fraction of a SOL (Gemini 3.2). Nothing was anchored under it.

Conventions, encodings and the rules for reading Solana are the core's (SPEC 1, 2, 8.1, 8.2). Addresses are in SPEC
Appendix A.

## 1. What the methods measure

The population is every graduation: the transaction in which pump.fun creates a PumpSwap pool for a coin against SOL.
The outcome is a **reserve predicate**: whether the pool's SOL reserve, averaged over a span of slots that ends at a
boundary, is below a set share of the SOL deposited when the pool was created. It is not a measure of fraud, of
whether the coin can still be sold, of anyone's loss or of the path between the boundaries; trading and liquidity
moves change reserves too. Rules SHOULD name the event neutrally, `reserve_below`, and say in `text` what is measured.

## 2. Population `pumpfun.graduations/1`

Parameters (all addresses; exactly these keys):

```json
{"index_account": "39azUYFWPz3VHgKCf3VChUwbpURdCHRxjWVowf5jUJjg",
 "launchpad_program": "6EF8rrecthR5Dkzon8Nwu78hRvfCKubJ14M5uBEwF6P",
 "amm_program": "pAMMBay6oceH9fJKBRHGP5D4bD4sWpmSwMn52FMfXEA",
 "quote_mint": "So11111111111111111111111111111111111111112",
 "quote_token_program": "TokenkegQfeZyiNwAJbNbGKPFXCWuBvf9Ss623VQ5DA"}
```

**Members of a transaction *T*** (legacy, version 0 or version 1):

1. *T* succeeded, and `index_account` is among its account keys.
2. Take every inner instruction of *T* (`meta.innerInstructions[*].instructions`, in order) whose program is
   `amm_program` and whose data is at least 341 bytes and begins with the 8 bytes `e4 45 a5 2e 51 cb 9a 1d` (Anchor's
   event tag) followed by the 8 bytes `b1 31 0c d2 a0 76 a7 74` (the first 8 bytes of `H("event:CreatePoolEvent")`).
   Let *e* be the data from byte 16 on, and read (u64 little-endian; addresses as 32 raw bytes):

   | Field | Bytes of *e* |
   |---|---|
   | `creator` | 10–41 |
   | `base_mint` | 42–73 |
   | `quote_mint` | 74–105 |
   | `pool_quote_amount` (u64, lamports) | 132–139 |
   | `pool` | 165–196 |

3. Keep those with `quote_mint` = the parameter's, and `creator` =
   `find_program_address(["pool-authority", base_mint], launchpad_program)` (the pool was made by pump.fun itself;
   this `creator` is a program address, not the coin's creator).
4. Each kept event is one member: **subject** `solana:pumpswap:pool:<pool>`, **origin** *T*'s signature, **population
   slot** *T*'s slot, and **deposit** `pool_quote_amount`. A second kept event for the same pool in *T* is ignored
   (SPEC 8.3). A pool address is created once, so a subject joins the population once.

**Members in `[a, b)`:** page `getSignaturesForAddress(index_account)` back from the newest until the slot is below
*a*, keep successful signatures with slot in `[a, b)`, take the members of each, and sort them by population slot,
origin, subject (SPEC 8.3).

The event layout is PumpSwap's as of December 2026, checked against a real graduation while writing draft 1. If
PumpSwap or pump.fun change it or the index account, this method stops finding members and a new method version is
needed. The coverage *ratio* need not fall when that happens, since the same method defines the members and the
denominator; the population count over time is the signal (SPEC 8.3).

## 3. Outcome `pumpswap.reserve-twab-below/1`

Parameters, exactly these keys:

| Key | Type | Meaning |
|---|---|---|
| `threshold_ppm` | integer 1 … 999,999 | The share of the deposit, in millionths. |
| `span_slots` | integer 1 … 216,000 | How many slots the reserve is averaged over, ending at a boundary. 9,000 (about an hour) is RECOMMENDED. |
| `void_if_met_at_start` | boolean | Whether a claim whose predicate already holds when the window opens is `void`. |

The rule's population MUST be `pumpfun.graduations/1` (its parameters are used below); otherwise the rule is
`malformed`.

For a claim about member *m* (deposit *B₀*, population slot *s₀*, pool *P*) with window `[s, e)` (*e* =
`start_slot` + `horizon_slots`):

1. **Threshold and vault.** Θ = ⌊*B₀* × `threshold_ppm` / 10^6⌋, computed exactly. If Θ is 0 (a zero deposit, or
   one so small that its share rounds down to 0), no reserve can be below it and the predicate can never hold: the
   claim is `void`, decided from the population event alone, without reading the vault. The vault *V* is the
   associated token account of *P* for `quote_mint` under `quote_token_program` (SPEC 8.2).
2. **Reserve at a slot.** For a slot *x* > *s₀*, *b*(*x*) is *V*'s token balance after the last successful
   transaction touching *V* whose slot is below *x* (in the order of SPEC 8.1): the reserve when slot *x* begins.
   Transactions inside one slot cannot move it, so a buy and a sale in the same slot change nothing. A transaction
   that closes *V* leaves it with balance 0, evidenced by the transaction itself (no token balance for *V* after it,
   and 0 lamports, SPEC 8.1); if anyone creates the account again later (anyone can create an associated token
   account), its balance before that transaction is 0 by the same rule, so continuity (step 4) holds through a
   closure. Missing metadata for an account that still exists stays unknown.
3. **Span and predicate.** The span of a boundary slot *t* (*t* > *s₀*) is the slots `[lo, t + 1)` with
   *lo* = max(*t* − `span_slots` + 1, *s₀* + 1); it has *n* = *t* + 1 − *lo* ≥ 1 slots. Its **lamport-slots** are
   *S*(*t*) = Σ *b*(*x*) over the span, computed exactly. The predicate **E(*t*)** holds when *S*(*t*) < Θ × *n*: the
   reserve averaged over the *n* slots ending at *t* is below Θ. (With `span_slots` 1 it is draft 1's single-slot
   reading.)
4. **Witness.** The span's transactions are: `last`, the latest successful transaction touching *V* with slot below
   *lo*; the **inner** transactions, every successful transaction touching *V* with slot in `[lo, t)`; and `next`,
   the earliest successful transaction touching *V* with slot at or after *t*, if there is one. A verifier finds them
   from `getSignaturesForAddress(V)`, ignoring failed entries, and orders transactions that share a slot by
   `getBlock` (SPEC 8.1). It then checks **continuity**: along `last`, the inner transactions and `next`, *V*'s
   balance before each transaction equals its balance after the one before. When there is no `next`, *V*'s current
   balance (SPEC 8.1), read *before* the listing, must equal its balance after the final transaction: a dead pool
   often has no later transaction, and this check covers that case. A vault closed by the final transaction has
   current balance 0 (`getTokenAccountBalance` fails, `getBalance` gives 0 lamports), which matches. A failed check, a missing transaction, a block
   that does not list a transaction, or an unknown balance is `witness_gap`, and the claim is `unresolvable`.
5. **Sum.** With *c* the balance after `last` and *q* = *lo*: for each slot *y* holding inner transactions, in order,
   add *c* × (*y* + 1 − *q*) to *S*, then set *q* = *y* + 1 and *c* to the balance after the last of them in slot
   *y*; finally add *c* × (*t* + 1 − *q*).
6. **When.** The claim can be resolved once the verifier's finalized slot is at least *e*.
7. **Void.** If Θ is 0 (step 1), the result is `void`. If `void_if_met_at_start` and E(*s*), the result is `void`.
8. **Result.** Otherwise `yes` if E(*e*), else `no`.

**What a probability means.** Under a rule with `void_if_met_at_start`, `p_ppm` is the probability of E(*e*) given
that E(*s*) does not hold: claims whose predicate already held at the start are never scored. Baselines compared
with such a producer must use the same conditioning.

**Manipulation.** To flip E(*t*), a trader must move the average, not one reading: holding the reserve Δ lamports
lower for *k* slots of an *n*-slot span moves the average by Δ·*k*/*n*. With a 9,000-slot span, a one-slot swing has
1/9,000 of its effect, and a sustained one ties up the trader's SOL in the pool for the hour, against arbitrage. It
is not impossible: a trader who holds a borderline pool's reserve down for the whole span can still flip it, and
SPEC 12 lists this.

**The producer's evidence**, with amounts as decimal strings (SPEC 2):

```json
{"reference_lamports": "85000000000", "threshold_lamports": "8500000000",
 "start": {"from_slot": 0, "to_slot": 0, "lamport_slots": "0",
           "last": {"sig": "...", "slot": 0}, "next": {"sig": "...", "slot": 0}},
 "end":   {"from_slot": 0, "to_slot": 0, "lamport_slots": "0", "last": {"sig": "...", "slot": 0}}}
```

`from_slot` and `to_slot` are the span `[lo, t + 1)`; `lamport_slots` is *S*(*t*). `start` is present when
`void_if_met_at_start` is true and Θ > 0; `end` is absent when the result is `void`; with Θ = 0 the evidence is only
`reference_lamports` and `threshold_lamports`. `next` is OPTIONAL in each span. A verifier
compares `result`, `reference_lamports`, `threshold_lamports`, and each span's `from_slot`, `to_slot`,
`lamport_slots` and `last` (signature and slot) with its own, and reports any difference, a missing span, or an `end`
span for a `void` result, as `outcome_mismatch`. `next` may differ legitimately (a later transaction may have landed
after the producer wrote the outcome) and is only a hint: a verifier MAY start its listing just before the producer's
`next` when that is a successful transaction touching *V* at or after *t*, and otherwise pages from the newest.

**Cost.** A verifier reads every vault transaction in the two spans, about one page of signatures per boundary when
the producer's `next` hints are good, and one block for each slot holding two or more of them. For a quiet pool that
is a handful of calls; a busy pool can have thousands of transactions in an hour. That is the price of an outcome a
one-slot trade cannot move.

## 4. Recommended rules

For the 24-hour verdict of Matrioshka's first deployment: population `pumpfun.graduations/1` with the parameters of
section 2; method `pumpswap.reserve-twab-below/1` with `threshold_ppm` 100,000 (10% of the deposit), `span_slots`
9,000 and `void_if_met_at_start` true; event `reserve_below`; `select` `first`; one rule per forecasting stage, each
with its own `start_offset_slots`. Horizons are per rule. A rule for the verdict at graduation uses `horizon_slots`
216,000 (about a day). For later stages there are two consistent choices: the same 216,000-slot horizon, so each
stage forecasts its own day-long window; or a horizon shortened by the stage's later start, so that every stage ends
at one endpoint and two stages scored on one subject forecast the same event. The analysis plan for the first study
(`paper/analysis-plan.md`, Appendix A) takes the second: its rules open 450, 2,700 and 9,000 slots after graduation,
with horizons 216,000, 213,750 and 207,450, all ending 216,450 slots after graduation. The rules logged are what
decide; this section only recommends.

## 5. Vectors

`test-vectors/solana.json` (program-derived addresses, pool-creation events) and `test-vectors/twab.json` (spans,
sums and predicates for a recorded vault history). The conformance suite (`conformance/`) exercises both methods on
recorded chains, including a one-slot drain just before an endpoint (`twab-one-slot-drain`), pools with no later
transaction (two in the honest base log, and `witness-no-next-mismatch`, where the current balance disagrees),
missing balance metadata (`missing-token-metadata`), a vault closed before the end span (`vault-closed`) and closed
then created again (`vault-closed-reopened`), a zero deposit (`zero-deposit`) and version-1 transactions
(`v1-transactions`).

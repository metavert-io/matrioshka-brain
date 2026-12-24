# Appendix B. The pof-pumpfun/1 profile

The pump.fun and PumpSwap methods live in a separate [profile](spec:profile) because they depend on two upgradable programs' data layouts, which can change without notice; the core protocol does not.

## Population pumpfun.graduations/1

Page through the signatures of pump.fun's migration index account. In each successful transaction (legacy, version 0 or version 1), decode PumpSwap's pool-creation events from the inner instructions, and keep those whose quote mint is wrapped SOL and whose creator is pump.fun's own pool authority, a program-derived address of the launchpad for the coin's mint (not the coin's creator).

Each kept event is one member: the subject is the pool, the origin is the transaction, the population slot is its slot, and the deposit is the event's `pool_quote_amount`. A second event for the same pool in one transaction is ignored. The event layout is PumpSwap's as of December 2026.

On one graduation we checked, the event stated 85.1 SOL deposited while the vault held 67.5 SOL at the end of the same transaction, because a sale took place inside it; the event, not the vault, is the reference.

## Outcome pumpswap.reserve-twab-below/1

Parameters: `threshold_ppm`, `span_slots` (9,000 recommended) and `void_if_met_at_start`.

- **Threshold.** Θ = ⌊*B₀* × `threshold_ppm` / 10⁶⌋; a claim is `void` when Θ = 0.
- **Reserve.** *b*(*x*) is the vault's balance after the last successful vault transaction before slot *x*.
- **Span.** For a boundary *t*, the span is [*lo*, *t* + 1) with *lo* = max(*t* − span + 1, *o* + 1), and *n* = *t* + 1 − *lo* slots.
- **Predicate.** It holds when Σ *b*(*x*) over the span < Θ × *n*, summed exactly.

Transactions inside one slot cannot move *b*, so a buy and a sale in the same slot change nothing. Holding the reserve *d* lamports lower for *k* slots of an *n*-slot span moves the average by *d* × *k* / *n*.

The witness is the last vault transaction before the span, every vault transaction in it, and the first at or after *t*, with balances chained. With no later transaction, the account's current balance, read before the listing, must equal the last balance after. A failed check, a missing transaction, a block that does not list a transaction, or an unknown balance is `witness_gap`, and the claim is `unresolvable`.

A transaction that closes the vault leaves it with balance 0 (no token balance and 0 lamports after it), and an account re-created later starts from 0 by the same rule, so continuity holds through a closure. A closed vault's current balance is 0 (`getTokenAccountBalance` fails and `getBalance` gives 0 lamports).

The producer's outcome evidence states amounts as decimal strings and each span's sum, which the verifier compares with its own.

## Why the end of the window

The predicate is evaluated at two boundaries, not throughout the window. "Below the threshold at any time in the window" would need every vault transaction for a day, and recomputing weeks of records for busy pools would take millions of RPC calls. Averaging over the hour before each boundary costs one hour's transactions per boundary.

# Counting, outcomes and coverage

## Rules and claims

A rule states:

- the event, the outcome method and its parameters, and the window's length;
- the population, and the slot it covers from;
- which claims count (`select`: the first claim per subject, or all);
- optional labels;
- an optional **start offset**, which opens every claim's window the same number of slots after its subject's origin, so every subject is forecast at the same point in its life.

A new version of a rule applies only to subjects after its own seal, and two versions never apply to the same subject.

A claim cites its rule by leaf hash and states its subject, the transaction that brought the subject into the population, its window [*s*, *s* + *h*), and a probability in millionths, a label, or both.

## The counting rule

The verifier gives every claim citing a rule one status, checked in this order ([SPEC 10.1](spec:10.1)):

1. `malformed`;
2. `outside`: the subject lies outside the rule's effective range or the audit interval;
3. `before_count`;
4. `superseded`: under `select: "first"`, an earlier claim about the subject exists, even if that one turns out late;
5. `unsealed`;
6. **`late`, if its seal slot is not strictly below its window's start**;
7. `pending`;
8. then `void`, `unresolvable` or `scored`.

Claims that reach `pending` are **counted**; counted claims resolved `yes` or `no` are **scored**.

The rule at the centre is that *a claim counts only if it was sealed before its window opened*: seal(*c*) < *s*(*c*). Whether a claim counts then depends only on its index, seal slot and stated start, all fixed before the window opens.

Two alternatives fail. Opening the window at the subject's origin and counting claims sealed before the event would select claims by outcome, since early events drop out. Opening it at the seal would leave a claim not saying what it predicts until sealed.

The chosen rule has a real cost: with anchoring about once a minute, the first minutes after a graduation lie outside every window. Nothing proves a forecast older than its seal.

::figure timeline

## Outcomes from the chain

The profile's outcome method decides a **reserve predicate**, named neutrally `reserve_below`: whether a PumpSwap pool's SOL reserve, averaged over a span ending at a boundary, is below a set share of the SOL deposited when the pool was created ([profile, section 3](spec:profile/3-outcome-pumpswap-reserve-twab-below-1)).

With *B₀* the deposit stated in the pool-creation event and Θ = ⌊0.1 *B₀*⌋, the predicate at slot *t* holds when the vault's balance, summed over the up to 9,000 slots (an hour) ending at *t*, is below Θ times the number of those slots, computed exactly in integers.

Under the rules evaluated here (`void_if_met_at_start`), a claim is `void` if the predicate holds when its window opens, and otherwise `yes` if it holds at the end, `no` if not. Its probability is therefore conditional: the chance that the reserve is below the threshold at the end, given that it was not at the start. A zero deposit gives Θ = 0, a predicate that can never hold, and the claim is `void`.

Draft 1 read the balance at one slot, so a buy one slot before the endpoint and a sale one slot after could flip a borderline pool for a fraction of a SOL. Averaging divides a one-slot swing by the span's length. A trader who holds a borderline pool's reserve down for the whole hour, tying up SOL against arbitrage, can still flip it, and the [threat model](wp:threat-model/attacks-and-responses) records that as not addressed.

::figure reserve

The verifier lists every vault transaction in each span and checks that balances chain from one to the next ([Appendix B](wp:appendix-b)). A broken chain, a missing transaction or absent token-balance metadata, which the RPC returns as null ([Solana JSON structures](https://solana.com/docs/rpc/json-structures)), makes the claim `unresolvable`, never a zero.

A closed vault is different: the closing transaction shows the account with no token balance and 0 lamports, which means it no longer exists, so its balance is 0, evidenced by that transaction.

With several endpoints, every outcome is computed on each and they must agree. Continuity is a consistency check, not proof that no transaction is missing. The producer's own outcome entries commit it to its resolutions; no verifier scores from them.

The predicate measures what it defines: not fraud, not whether a coin can still be sold, not anyone's loss, and not the path between the boundaries.

## Populations, the audit interval and the ladder

A population is a versioned, deterministic method over finalized chain data that enumerates members, each with a subject, an origin transaction and a population slot. The profile's population is every pool that pump.fun itself creates on PumpSwap against SOL, decoded from pool-creation events in transactions that touch pump.fun's migration account ([Appendix B](wp:appendix-b)).

Draft 2 makes the denominator the reader's choice. The verifier takes an **audit interval**, such as a study's registered window, and enumerates every member the chain shows in it, whether or not the producer published coverage for it. When the reader gives none, the verifier uses the slots from the earliest rule's `from_slot` to its finalized slot minus the largest coverage delay the producer pledged, and the record states the interval it used.

Coverage entries are per rule, since rules on one population forecast at different times. A rule's entries must tile the pledged slots, and a claim logged after the entry that covers its subject is a violation, so no late claim escapes the check. Omitted members are `coverage_missed`; listed subjects that are not members are `coverage_phantom`.

For every rule the record shows the **coverage ladder** over the audit interval ([SPEC 10.4](spec:10.4)):

| Rung | Members that… |
|---|---|
| `population` | the population method finds in the audit interval |
| `eligible` | fall in the rule's effective range |
| `listed` | appear in a coverage entry for the rule |
| `claimed` | have a well-formed claim |
| `counted` | have a claim sealed before its window |
| `resolved` | have a counted claim resolved `yes`, `no` or `void` |
| `scored` | have a counted claim resolved `yes` or `no` |

Its rate is scored/eligible. Scores are computed over exactly the `scored` rung, every score is shown with its ladder, and all rules on one population are shown together, so the best of several sibling rules cannot be shown alone. A record with every member counted can still score few of them, and the ladder says so.

::figure ladder

A population method is a decoder: verifiers running it agree with one another, which is not evidence that it finds every graduation. After a layout change it stops finding members while the coverage ratio, defined by the same method on both sides, need not fall. Member counts over time are the signal, and the analysis plan reconciles them with a separate enumeration.

## Scores and the record

Over a rule's scored claims the verifier computes ([SPEC 10.2](spec:10.2), [10.3](spec:10.3)):

- the Brier score ([Brier 1950](https://doi.org/10.1175/1520-0493%281950%29078%3C0001:VOFEIT%3E2.0.CO%3B2)), with an exact integer numerator, and the log score;
- the base rate, and Brier and log skill against it;
- ten calibration bins with Murphy's terms ([Murphy 1973](https://doi.org/10.1175/1520-0450%281973%29012%3C0595:ANVPOT%3E2.0.CO%3B2));
- for labels, a confusion matrix and the Peirce skill score, which is zero for any constant label.

The Brier and log scores are strictly proper ([Gneiting and Raftery 2007](https://doi.org/10.1198/016214506000001437)). Skill against an in-sample base rate is a descriptive summary that does not inherit that property, and the base rate is the best constant in hindsight, not a forecast anyone could have made.

The output, a `pof-record/1` document ([SPEC 10.5](spec:10.5)), gives the checkpoint and interval covered, the assurance state, the pin date, each rule's status counts, scores and ladder, and every violation. It is a deterministic function of the log and the chain, so anyone can recompute it.

::figure scoring

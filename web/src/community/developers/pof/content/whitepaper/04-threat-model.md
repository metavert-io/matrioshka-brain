# Threat model

## Parties and adversary

A **producer** makes forecasts and operates a **log**, an append-only list of leaves under one name (its *origin*), whose **anchor key** signs its checkpoints and the transactions that anchor them. A **verifier** checks a log from public data and computes its **record**, on which a **reader** relies.

The producer is the adversary: it wants a record that looks better than its forecasts. It controls its servers and key, decides what to log, anchor and publish, may run many logs, rules and keys, may know things others do not, may trade in the markets it forecasts, and may control some RPC endpoints.

## Assumptions

- **A1.** SHA-256 is collision resistant and Ed25519 signatures are unforgeable ([RFC 8032](https://www.rfc-editor.org/rfc/rfc8032)).
- **A2.** Solana's finalized blocks are not reverted, and a finalized transaction's slot is the slot it executed in.
- **A3.** For every read a record relies on, at least one RPC endpoint the verifier uses returns complete, correct finalized data, and the verifier compares the endpoints: an endpoint wrong alone is caught; endpoints wrong in the same way are not.
- **A4.** The pins the verifier reads name the producer's real key and were obtained before the period judged.
- **A5.** The published files are reachable when the verifier runs.
- **A6.** The population and outcome methods decode the programs' current data layouts correctly.

## Attacks and responses

The table lists each attack with its status: **prevented** (the gain is impossible under A1 to A6), **detected** (the verifier reports a violation), **disclosed** (the producer can still do it, but the record shows it) or **not addressed**.

| Attack | Response | Status | What remains |
|---|---|---|---|
| Omission | Only sealed claims count; the population is enumerated over the audit interval; the ladder sits beside every score | Disclosed | A score over 95% of a population is a score over a selected 95% |
| Many rules on one population | Every rule on a population is shown with the others, on one denominator | Disclosed | Readers must look at the siblings |
| Second root (hedging) | Every anchor statement of the key is listed across endpoints; two successors of one checkpoint are a fatal fork | Detected | A second key, which pins exclude; a statement every endpoint hides |
| Backdating | Only the chain's seal slot counts; a claim counts only if sealed before its window opens | Prevented | None for scoring |
| Editing before sealing | The sealed version is the claim; seal delay is bounded; start offsets are fixed | Disclosed | Not detected, only made harmless to counting |
| Rule swap | Claims cite rules by hash; rules precede them; versions have non-overlapping effective ranges | Prevented | None for the rule's bytes |
| Outcome tampering | Every verifier resolves every claim from finalized chain data, on every endpoint, with agreement | Detected | Endpoints wrong in the same way (A3) |
| Outcome manipulation | The reserve is averaged over an hour, so a trade in one slot barely moves it | Not addressed in general | Holding a borderline pool's reserve down for the whole hour, by anyone |
| Easy population or stage | Populations are chain methods, pledged in advance; subjects already past the threshold are void | Disclosed | The choice is the producer's |
| Many logs, keys or models (Sybil) | At least one pin is dated by OpenTimestamps | Not addressed | Nothing shows that a log was the producer's only one |
| Forecasts never logged | None | Not addressed | Producer-output capture is outside any verifier's view |
| Key compromise | Rotation and compromise procedures; a record with a declaration is never complete | Disclosed | False checkpoints until noticed; a producer can disown history, visibly |
| RPC lying or pruning | Agreement across endpoints on anchors, populations and outcomes; history horizons checked; evidence packages | Detected | Endpoints wrong in the same way; a signature does not authenticate balances |
| Withholding data | Unavailable leaves are fatal for the verifier's run | Detected | Withholding and outage look the same |
| Reflexivity | None in `{{tag}}` | Not addressed | Published forecasts may move outcomes ([Limitations and ethics](wp:limitations-and-ethics)) |

## Out of scope

`{{tag}}` does not prove which model produced a claim or that any model ran, does not judge whether the producer's information was legitimately obtained, and does not address attacks on the producer itself, such as prompt injection through token metadata ([Greshake et al. 2023](https://doi.org/10.1145/3605764.3623985)).

Proper scores give a producer a reason to report its true beliefs ([Gneiting and Raftery 2007](https://doi.org/10.1198/016214506000001437)) but cannot force it to; the protocol makes a record checkable, not good.

# Protocol

This chapter summarizes the specification (`SPEC.md`, `{{tag}}` draft 2) and its profile [`pof-pumpfun/1`](spec:profile), which are normative; [Appendix A](wp:appendix-a) gives the wire details.

## Overview

A producer appends entries to its log as it makes them. About once a minute while entries are waiting, it publishes the new leaves and a signed checkpoint, then sends a Solana transaction whose memo states the checkpoint and the previous anchored one.

Slot order is the only clock `{{tag}}` trusts: block times are estimates ([Solana getBlockTime](https://solana.com/docs/rpc/http/getblocktime)), and a producer's clock is its own word. A slot is nominally 400 ms, so 150 slots are about a minute and 216,000 about a day.

::figure overview

## Entries and the log

Entries are canonical JSON with integers only, so every implementation produces the same bytes and every rule has one hash; probabilities are integers in millionths ([Appendix A](wp:appendix-a/canonical-entries)). There are five kinds:

| Kind | What it is |
|---|---|
| `log` | The declaration: origin, key, maximum seal delay, and the populations the producer pledges to cover. |
| `rule` | How claims will be decided. |
| `claim` | A forecast. |
| `outcome` | The producer's own resolution of a claim. |
| `coverage` | For one rule and a range of slots, every population member the producer saw and the claims it got. |

Leaf data without the `{{tag}}` prefix is an opaque leaf, sealed but never a forecast. There is no retraction, since a right to withdraw a forecast would be an option on its outcome.

All leaves go into one RFC 6962 tree: one tree for the whole history, rather than one per batch, means that anything hidden from the published leaves breaks a recomputed root.

## Anchoring on Solana

A checkpoint is a C2SP checkpoint with one extension line naming the previous anchored checkpoint, signed as a C2SP note by the anchor key. The anchor is a Solana transaction signed only by that key, whose memo is:

```text
pof/1 <size> <root> <prev_size> <prev_root>
```

This is Haber and Stornetta's linking applied to checkpoints: two anchors with one predecessor and different successors are a fork that anyone can see on the chain.

The producer sends one anchor at a time and chains the next only on a **finalized** anchor, since chaining on a confirmed one that is later rolled back would leave a permanent gap. It publishes leaves before anchoring them, and seals every entry within its declared maximum delay. An entry's **seal slot** is the slot of the first anchor in the verified chain whose size exceeds the entry's index.

::figure memo-chain

One key signs anchors and checkpoint notes. A note begins with an ASCII letter or digit and a one-signer Solana message does not, so neither passes for the other while the signer refuses other shapes, and one key means one pin. An anchor costs 5,060 lamports, at most about 0.0073 SOL a day; the [evaluation plan](wp:evaluation-plan) measures the full cost.

### Why a memo and not a contract

A memo signed by the key is listed under that key, so a verifier can enumerate every statement the producer made. A program that stored each log's latest checkpoint and accepted only consistent extensions would prevent forks rather than detect them, Catena's property on Solana. The specification reserves this as a future `enforced` level ([SPEC 6.7](spec:6.7)); version 1 avoids on-chain code, and the protocol has no token and no fee of its own.

## Pins, rotation and compromise

A verifier that takes the anchor key from the producer's API checks nothing. The producer publishes its key in at least two of three pins: a DNS record, `/.well-known/pof.json`, and a commit to a log list in the protocol's repository.

None of these carries a date a stranger can check, so at least one pin must be stamped with OpenTimestamps before the first anchor, and the record reports that **pin date**. A rotation lists the new key in every pin before using it, so pins agree during the change.

After a compromise the producer declares in its pins the last checkpoint the old key vouches for. Since such a declaration could disown an embarrassing stretch of history, a record with one is never `complete`.

## Data availability and evidence

Every anchored leaf must be downloadable by anyone, without an account, in the C2SP tiled layout ([C2SP tiles](https://c2sp.org/tlog-tiles)), for as long as any record from the log is presented; unavailable leaves are fatal for the verifier's run.

Since outcomes and populations come from chain history that RPC providers prune, an **evidence package** (`pof-evidence/1`) also keeps the raw transactions and balances a verifier read, so a record can be recomputed later; it shows what an endpoint said, not that nothing was missing. Producers at the `full` level publish one for each anchored checkpoint they present.

Whether leaves were published before their anchor can be seen only by someone watching at the time.

## Assurance states

Draft 1 treated "no fatal violation" as success. Draft 2 gives every record one of three states ([SPEC 9.4](spec:9.4)):

| State | When | Scores |
|---|---|---|
| **Failed** | A fatal violation: a fork, a root the leaves do not give, unavailable leaves, a wrong key. | None. |
| **Qualified** | No fatal violation, but something that weakens the guarantees: any error (a gap in the chain of anchors included), a declared key compromise, an endpoint whose history does not reach (`history_horizon`), an undated pin, a missing or invalid OpenTimestamps proof, or a claim that could not be resolved. | They stand, with the codes listed beside them. |
| **Complete** | Neither, at the verification level stated. | They stand. |

# Verifying

A verifier checks a log from public data and computes its record. This page lists what it needs, its levels, every check and what each catches, how it decides a record's assurance state, and how to do some of the checks by hand: reading the anchors from the chain, checking one entry's receipt, and resolving an outcome ([SPEC 9](spec:9)). The reference verifiers run them all ([Quickstart](guide:quickstart)); the whitepaper explains [what the checks prove](wp:verification/proof-sketch).

## What you must not take from the producer

- **The key.** Read it from the pins (DNS, `.well-known`, the protocol's list of logs), never from the producer's API or the log's own files, and check that the pins agree and that entry 0 names the first pinned key.
- **Anything on the chain.** Anchors, slots, outcomes and the population all come from Solana RPC endpoints you choose, at the `finalized` commitment.

The producer's files are the one thing you do take from it, and every byte of them is checked against the chain.

## What a verifier needs

- **Pins:** at least one, better two or three (`--pins`, `--pin-web`, `--pin-dns`, `--dns-txt`, `--key`). With each pins document comes its OpenTimestamps stamp, which dates it.
- **The log's files:** from the pins' `urls`, a mirror, or a local copy (`--files`).
- **Solana endpoints:** at least two operated independently is recommended, and required at the `independent` level (`--rpc`, repeatable). The verifier takes the **union** of what they list, so one endpoint can't hide an anchor; it computes the population and every outcome on **each** endpoint that holds the history, and they must agree (`rpc_disagree` otherwise, and that outcome is `unresolvable`). It reads each endpoint's **history horizon** (`getFirstAvailableBlock`, the lowest slot it still holds) and reports an endpoint whose history doesn't reach back far enough (`history_horizon`) rather than trusting its silence. A record older than a few days needs endpoints that keep full history.
- **The audit interval:** the population slots `[FROM, TO)` the record is about (`--interval FROM:TO`). The denominator is every member of the population the chain shows in it, whether or not the producer published coverage for it. Without one, the verifier uses the earliest rule's `from_slot` up to its finalized slot less the largest pledged coverage delay, and says so. Give a study's own interval when checking a pre-registered study ([SPEC 9.1](spec:9.1)).
- **Bitcoin headers**, at the `independent` level only (`--btc-headers` or `--btc-api`).

Every read asks for transactions up to version 1 (`maxSupportedTransactionVersion` 1): mainnet carries version-1 transactions, and a node refuses one to a request that asks for less.

## Levels

| Level | Checks |
|---|---|
| `inclusion` | One receipt (`pof-proof/1`): the entry is in the checkpoint, the checkpoint is signed and anchored by the pinned key. |
| `audit` | V1 to V7: pins and chain, every anchor statement the key signed, the chain of anchors, the data, the entries, seal slots, keys. No record. |
| `record` | `audit`, plus V8, V9 and V11: outcomes and populations from the chain on every endpoint, with agreement; coverage; the ladder; the privacy checks; the record and its assurance state. The default. |
| `independent` | `record`, plus V10 (OpenTimestamps of checkpoints and pins, and the pin date), at least two independent endpoints, local Ed25519 checks of every anchor transaction and signed checkpoint, and every anchor's slot confirmed by every endpoint. Without two endpoints and a header source, the verifier checks at `record` and says so. |

## Every check

| Step | Reads | Catches |
|---|---|---|
| V1. Pins and chain | The pins; `getGenesisHash` and `getFirstAvailableBlock` on every endpoint | `pin_mismatch`, `wrong_chain` |
| V2. Every anchor statement the key signed | `getSignaturesForAddress(key)` to the end, on every endpoint; `getTransaction` for each listing with a `pof/1` memo | `stray_tx`, `bad_memo`, `rpc_disagree` |
| V3. The chain of anchors | The anchors, ordered by slot and position in the block | `fork`, `chain_gap`, `duplicate` |
| V4. The data | Every entry bundle up to the largest anchored size; `checkpoints/<size>` | `root_mismatch`, `unavailable`, `bad_note`, `fork` |
| V5. The entries | The leaves | `first_not_log`, `malformed`, `not_canonical`, `unknown_kind` |
| V6. Seal slots and keys | The anchors' slots; the keys in force | `future_slot`, `seal_delay`, `wrong_key` |
| V7. Rules and references | The entries | `malformed`; each rule's effective range |
| V8. Claims and outcomes | Each claim's graduation; vault transactions and balances, on every endpoint | `not_member`, `outcome_mismatch`, `outcome_missing`, `witness_gap`, `unknown_method`, `rpc_disagree` |
| V9. Populations and coverage | The population's transactions over the audit interval and every covered range, on every endpoint | `coverage_gap`, `coverage_stale`, `coverage_missed`, `coverage_phantom`, `coverage_claims`, `rpc_disagree`; the ladder |
| V10. Second anchors and pin dates | Bitcoin block headers | `ots_missing`, `ots_invalid`, `pin_undated`; the pin date |
| V11. The record | Everything above | `privacy_address`, `history_horizon`; the record and its assurance state |

**Anchor-key spam.** Anyone can send transactions that mention the key, to load verifiers. So V2 fetches every listed transaction whose listing shows a `pof/1 ` memo (only those can be anchor statements), and the others only when there are at most 1,000 of them; past that it fetches none of them and says so.

**After a fatal violation.** A fatal violation in V1 stops the run. V2 and V3 always run, and V4 runs unless leaves are `unavailable`. After V4, and again after V7, any fatal violation stops the run: if the published data is not the anchored data, entry checks would be noise. The `audit` level stops after V7.

## Assurance states

Every record states one of three ([SPEC 9.4](spec:9.4)):

- **`failed`**: a fatal violation (`pin_mismatch`, `wrong_chain`, `bad_memo`, `fork`, `wrong_key`, `root_mismatch`, `unavailable`, `first_not_log`). The verifier can't vouch for the log, and the record has no scores.
- **`qualified`**: no fatal violation, but something that weakens the guarantees: any error (a `chain_gap`, `rpc_disagree`, `stray_tx`, `seal_delay`, a coverage error, `outcome_mismatch` and the rest), a declared key compromise, an endpoint whose history doesn't reach, an undated pin, a missing or invalid OpenTimestamps proof, or a claim that couldn't be resolved. `qualified_by` lists the codes; the scores stand, with those caveats.
- **`complete`**: no fatal violation and nothing that qualifies, at the level stated.

A record's assurance is relative to its level and its interval: an `independent` check can qualify a log that a `record` check finds `complete`, for example over an undated pin, which only the `independent` level checks. A producer whose coverage skips slots, from the conformance suite:

```text
Assurance:  QUALIFIED by coverage_gap
Interval:   population slots 400030500-400032500
…
    ladder: population 7, eligible 7, listed 7, claimed 6, counted 5, resolved 4, scored 3 (rate 0.429)
…
Violations (1):
  error   coverage_gap   [entry 15] coverage starts at 400031600; it should start at 400031500
```

Exit codes follow severities: 0 when there is no error and nothing fatal, 1 for errors only, 2 for a fatal violation (or a receipt that doesn't verify), 64 for a problem with the command or its inputs. A warning such as `history_horizon` exits 0 and still makes the record `qualified`, so read `assurance` for the verdict.

## By hand: the anchors on the chain

List what the key signed, newest first, 1,000 at a time (page with `"before": <the last signature>` until there are no more):

```sh
curl -s https://api.mainnet-beta.solana.com -H 'content-type: application/json' -d '{
  "jsonrpc": "2.0", "id": 1, "method": "getSignaturesForAddress",
  "params": ["<anchor key>", {"limit": 1000, "commitment": "finalized"}]
}'
```

Each item's `memo` field shows the transaction's memos as `[<length>] <text>`, so the listing already tells you which transactions carry a `pof/1 ` memo. Read those:

```sh
curl -s https://api.mainnet-beta.solana.com -H 'content-type: application/json' -d '{
  "jsonrpc": "2.0", "id": 1, "method": "getTransaction",
  "params": ["<signature>", {"encoding": "json", "maxSupportedTransactionVersion": 1, "commitment": "finalized"}]
}'
```

Then classify each as V2 does ([SPEC 9.2](spec:9.2)). This reads the anchor in the protocol's checkpoint vectors as an anchor, and every anchor of a recorded conformance chain, a version-1 one included:

```typescript
const MEMO_V3 = 'MemoSq4gqABAXKb96qnH8TysNcWxMyWCqXgDLGmfcHr' // anchors use this one
const MEMO_V1 = 'Memo1UhkJRfHyvLMcVucJwxXeuD728EqVDDwQDxFMNo' // legacy: recognized too

type Tx = {
  slot: number
  meta: { err: unknown; loadedAddresses?: { writable: string[]; readonly: string[] } }
  transaction: { message: { accountKeys: string[]; header: { numRequiredSignatures: number }; instructions: { programIdIndex: number; data: string }[] } }
}

/** A getTransaction result (encoding json) as V2 classifies it for `key` (SPEC 9.2): an anchor, a failed anchor,
 * a bad memo, a stray transaction, or null when the key did not sign it. */
export function classify(tx: Tx, key: string): { kind: 'anchor' | 'failed' | 'bad_memo' | 'stray'; slot: number; memo?: string } | null {
  const m = tx.transaction.message
  const keys = [...m.accountKeys, ...(tx.meta.loadedAddresses?.writable ?? []), ...(tx.meta.loadedAddresses?.readonly ?? [])]
  if (!m.accountKeys.slice(0, m.header.numRequiredSignatures).includes(key)) return null
  const texts = m.instructions
    .filter((ix) => keys[ix.programIdIndex] === MEMO_V3 || keys[ix.programIdIndex] === MEMO_V1)
    .map((ix) => Buffer.from(base58(ix.data)).toString('latin1'))
    .filter((t) => t.startsWith('pof/1 '))
  if (texts.length === 0) return { kind: 'stray', slot: tx.slot }
  if (texts.length > 1) return { kind: 'bad_memo', slot: tx.slot }
  return { kind: tx.meta.err === null ? 'anchor' : 'failed', slot: tx.slot, memo: texts[0] }
}

const ALPHABET = '123456789ABCDEFGHJKLMNPQRSTUVWXYZabcdefghijkmnopqrstuvwxyz'
/** Base58 (Bitcoin alphabet) to bytes. */
export function base58(s: string): Uint8Array {
  let n = 0n
  for (const c of s) {
    const d = ALPHABET.indexOf(c)
    if (d < 0) throw new Error('not base58')
    n = n * 58n + BigInt(d)
  }
  const bytes: number[] = []
  for (; n > 0n; n >>= 8n) bytes.unshift(Number(n & 255n))
  for (const c of s) {
    if (c !== '1') break
    bytes.unshift(0)
  }
  return Uint8Array.from(bytes)
}
```

A failed anchor seals nothing, but it is still a statement signed by the key, and its memo still counts for forks. An anchor that breaks the required shape ([Anchoring](guide:anchoring/the-transaction)) is also `stray_tx`, and every `pof/1` memo must parse ([Anchoring](guide:anchoring/the-memo)), or the log fails with `bad_memo`.

Order the anchors by slot, then by their position in the block (`getBlock`). Then follow the prev links: the first names size 0; each later one names the anchor before it and lands in a later slot (`chain_gap` otherwise); no two name the same prev with different roots (`fork`). An identical memo landing twice is a `duplicate`, a warning.

## One entry: a proof bundle

A `pof-proof/1` receipt ([Publishing](guide:publishing/receipts-for-one-entry)) is checked at the `inclusion` level in five steps ([SPEC 7.4](spec:7.4)):

1. Hash the entry: `leaf_hash = SHA-256(0x00 ‖ leaf_data)`.
2. Check that the bundle's size is its checkpoint's, and the inclusion path against the size and root in the checkpoint's body.
3. Check the checkpoint's signature against the pinned key.
4. Read the anchor transaction at `finalized`: it succeeded, it was signed by the pinned key, and its memo is the checkpoint's body without the origin line.
5. Conclude: the entry was sealed no later than the anchor's slot. An earlier anchor may have sealed it first; only a full audit gives the exact seal slot.

Any failed check is `proof_invalid`. Step 2 is RFC 9162's inclusion check ([SPEC 5.3](spec:5.3)); these pass every good and every bad case in the tree vectors:

```typescript
// `sha256` is the helper on the Producing page.
/** RFC 9162 section 2.1.3.2: is `leaf` at `index` in the tree of `size` whose root is `root`? (SPEC 5.3) */
export function verifyInclusion(index: number, size: number, leaf: Uint8Array, path: Uint8Array[], root: Uint8Array): boolean {
  if (index >= size) return false
  let fn = index
  let sn = size - 1
  let r = Buffer.from(leaf)
  for (const p of path) {
    if (sn === 0) return false
    if (fn % 2 === 1 || fn === sn) {
      r = sha256(Buffer.from([1]), p, r)
      while (fn % 2 === 0 && fn !== 0) {
        fn = Math.floor(fn / 2)
        sn = Math.floor(sn / 2)
      }
    } else {
      r = sha256(Buffer.from([1]), r, p)
    }
    fn = Math.floor(fn / 2)
    sn = Math.floor(sn / 2)
  }
  return sn === 0 && r.equals(Buffer.from(root))
}
```

```python
def verify_inclusion(index: int, size: int, leaf: bytes, path: list[bytes], root: bytes) -> bool:
    """RFC 9162 section 2.1.3.2 (SPEC 5.3)."""
    if index >= size:
        return False
    fn, sn, r = index, size - 1, leaf
    for p in path:
        if sn == 0:
            return False
        if fn % 2 == 1 or fn == sn:
            r = hashlib.sha256(b"\x01" + p + r).digest()
            while fn % 2 == 0 and fn != 0:
                fn >>= 1
                sn >>= 1
        else:
            r = hashlib.sha256(b"\x01" + r + p).digest()
        fn >>= 1
        sn >>= 1
    return sn == 0 and r == root
```

```rust
/// RFC 9162 section 2.1.3.2 (SPEC 5.3). `node` is H(0x01 ‖ left ‖ right), as on the Producing page.
fn verify_inclusion(index: u64, size: u64, leaf: [u8; 32], path: &[[u8; 32]], root: [u8; 32]) -> bool {
    if index >= size {
        return false;
    }
    let (mut fnode, mut sn, mut r) = (index, size - 1, leaf);
    for p in path {
        if sn == 0 {
            return false;
        }
        if fnode % 2 == 1 || fnode == sn {
            r = node(p, &r);
            while fnode % 2 == 0 && fnode != 0 {
                fnode >>= 1;
                sn >>= 1;
            }
        } else {
            r = node(&r, p);
        }
        fnode >>= 1;
        sn >>= 1;
    }
    sn == 0 && r == root
}
```

## Outcomes from the chain

A verifier resolves every counted claim itself, on every endpoint whose history reaches it, and never scores from the producer's outcome entries. For the profile's outcome method, `pumpswap.reserve-twab-below/1` ([the profile](spec:profile)):

1. **Threshold.** From the pool-creation event of the claim's origin, the deposit *B₀*; the threshold Θ = ⌊*B₀* × `threshold_ppm` / 10⁶⌋, exactly. A zero threshold (a zero deposit) can never be met: the claim is `void`, without reading anything else.
2. **The vault.** The pool's SOL vault, its associated token account for wrapped SOL.
3. **The reserve at a slot.** *b*(*x*) is the vault's balance after the last successful vault transaction in a slot below *x*. Trades inside one slot can't move it.
4. **The span.** For a boundary slot *t*, the span is the up to `span_slots` slots ending at *t* (never reaching back to the graduation's own slot). The predicate holds when the sum of *b*(*x*) over the span is below Θ times its length: the reserve **averaged** over the span is below the threshold, compared exactly in integers.
5. **The result.** With `void_if_met_at_start`, the claim is `void` if the predicate holds at the window's start; otherwise `yes` if it holds at the window's end, else `no`.

With a 9,000-slot span, a trade that drains a pool for one slot just before the end moves the average by 1/9,000 of its depth; someone who holds a borderline pool's reserve down for the whole hour can still flip it, and that remains an open limit. This computes a span's sum from a vault's history, and agrees with every case in the protocol's TWAB vectors, a one-slot drain included:

```python
def lamport_slots(history, s0, t, span_slots):
    """S(t) for pumpswap.reserve-twab-below/1 (profile 3): the vault's balance summed over the span ending at slot t.
    history: the vault's successful transactions in chain order, as (slot, balance after); the first is the graduation."""
    lo = max(t - span_slots + 1, s0 + 1)
    c = None                          # the balance after `last`, the latest transaction below lo
    for slot, post in history:
        if slot < lo:
            c = post
    total, q = 0, lo
    inner = [(slot, post) for slot, post in history if lo <= slot < t]
    for i, (slot, post) in enumerate(inner):
        if i + 1 < len(inner) and inner[i + 1][0] == slot:
            continue                  # only the last transaction in a slot sets the balance
        total += c * (slot + 1 - q)
        q, c = slot + 1, post
    total += c * (t + 1 - q)
    return lo, t + 1, total           # the span [lo, t + 1) and its lamport-slots


def holds(total, lo, end, threshold):
    """The predicate: the reserve averaged over the span is below the threshold, compared exactly."""
    return total < threshold * (end - lo)
```

**The witness.** A verifier doesn't take the history on trust. It lists the vault's transactions (`getSignaturesForAddress(vault)`), and checks **continuity**: from the last transaction before the span, through every one inside it, to the first one after, the vault's balance before each transaction must equal its balance after the transaction before. A dead pool often has no later transaction; then the vault's current balance, read before the listing, must equal the last balance. A vault closed by a transaction has balance 0 from then on (the transaction shows no token balance and 0 lamports for it), so continuity holds through a closure. Missing balance metadata for an account that exists is unknown, never zero. A broken chain of balances, a missing transaction or an unknown balance is `witness_gap`, and the claim is `unresolvable`.

Continuity is a consistency check, not proof that no transaction is missing; that rests on the endpoints, which must agree. The producer's evidence (spans, sums, edge transactions) is compared field by field with the verifier's own, and any difference is `outcome_mismatch`.

## Populations from the chain

For the profile's population, `pumpfun.graduations/1`, a verifier pages `getSignaturesForAddress` of pump.fun's migration account over the slots it needs, reads each successful transaction (legacy, version 0 or version 1), and decodes PumpSwap's pool-creation events from its inner instructions. It keeps those against wrapped SOL whose creator is pump.fun's own pool authority for the coin, a program address (not the coin's creator). Each is one member: the pool is the subject, the transaction its origin, its slot the member's population slot, and the event's deposit the reference for the threshold.

It enumerates the members over the audit interval and every range the producer's coverage names, on every endpoint whose history reaches; the members are the union, and a member an endpoint didn't list is `rpc_disagree`. Then it checks each rule's coverage against them and computes the [coverage ladder](guide:scoring/the-coverage-ladder). A population method is a decoder: verifiers running it agree with one another, which is not evidence that it finds every graduation. If pump.fun or PumpSwap change their layouts, it stops finding members, so the member count over time is worth watching.

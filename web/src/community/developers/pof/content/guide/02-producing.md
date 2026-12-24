# Producing a log

A producer writes entries into one append-only log: a declaration first, then rules, then claims, outcomes and coverage as they happen. This page shows each entry, how an entry becomes a leaf, and the order of work. The examples are the protocol's test vectors for draft 2 (`{{draft}}`), whose names and addresses are made up ([SPEC 4](spec:4)).

## Before the first entry

- **Choose an origin.** The log's name: 1 to 255 characters from `a`–`z`, `0`–`9` and `.-_/`, best the address of its home without `https://`, for example `log.example.org/pof-test`. It never changes ([SPEC 5.5](spec:5.5)).
- **Make a new anchor key.** An Ed25519 key that has never signed anything, used for this log only, kept in a signer that signs nothing but anchors and checkpoints ([Anchoring](guide:anchoring/the-key)).
- **Choose where the files go.** One or more base URLs ending in `/`, the first one primary ([Publishing](guide:publishing)).
- **Choose your methods.** Rules decide outcomes with methods defined in a profile; the first profile, `pof-pumpfun/1`, defines the population of pump.fun graduations and the PumpSwap reserve outcome ([the profile](spec:profile)).
- **Decide what you pledge.** The populations you promise to publish coverage for, from which slot.

## Entry 0: the declaration

```json
{
  "kind": "log",
  "spec": "pof/1-draft2",
  "origin": "log.example.org/pof-test",
  "chain": "solana:5eykt4UsFv8P8NJdTREpY1vzqKqZKvdp",
  "anchor_key": "FVen3X669xLzsi6N2V91DoiyzHzg1uAgqiT8jZ9nS96Z",
  "max_seal_delay_slots": 750,
  "count_from_index": 0,
  "urls": ["https://log.example.org/pof-test/"],
  "pledges": [{
    "population": {
      "method": "pumpfun.graduations/1",
      "params": {
        "amm_program": "pAMMBay6oceH9fJKBRHGP5D4bD4sWpmSwMn52FMfXEA",
        "index_account": "39azUYFWPz3VHgKCf3VChUwbpURdCHRxjWVowf5jUJjg",
        "launchpad_program": "6EF8rrecthR5Dkzon8Nwu78hRvfCKubJ14M5uBEwF6P",
        "quote_mint": "So11111111111111111111111111111111111111112",
        "quote_token_program": "TokenkegQfeZyiNwAJbNbGKPFXCWuBvf9Ss623VQ5DA"
      }
    },
    "from_slot": 400000000,
    "coverage_delay_slots": 18000
  }],
  "ots": true,
  "name": "Example forecaster (test vectors)"
}
```

Spaced out for reading; in the log every entry is one line of canonical JSON, its names sorted ([below](guide:producing/from-entry-to-leaf)).

- `spec` names the draft the log follows. Draft 1 logs are not draft 2 logs, and nothing was anchored on mainnet under draft 1.
- `chain` is Solana mainnet's CAIP-2 name: anchors and every method read that cluster, and a devnet anchor can't pass for a mainnet seal.
- `max_seal_delay_slots` is your promise of how long an entry waits to be sealed: 750 slots is about five minutes.
- `count_from_index` is the first index whose claims count. Entry 0 fixes it, so it can't be moved later to flatter the record. A log that imports older records sets it past them.
- A **pledge** binds every rule on its population: for each, you will publish coverage entries, no more than `coverage_delay_slots` behind the latest anchor. A pledge does not set the denominator of a score; the verifier's audit interval does ([Scoring](guide:scoring/the-coverage-ladder)).
- A later `log` entry restates every field. `spec`, `origin`, `chain` and `count_from_index` never change; the key, the delay, the URLs, `ots` and the name may. Every earlier pledge must be repeated, except that a pledge may gain an `until_slot` later than the new entry's seal slot: a pledge can end, never retroactively ([SPEC 4.4](spec:4.4)).

## Rules

Log each rule before any claim that cites it. The rule from the vectors:

```json
{
  "kind": "rule",
  "name": "pumpfun-reserve-24h",
  "version": 1,
  "text": "The pool's SOL reserve, averaged over the 9,000 slots (about an hour) that end 216,000 slots after the window opens, is below 10% of the SOL deposited at graduation.",
  "event": "reserve_below",
  "method": "pumpswap.reserve-twab-below/1",
  "params": {"threshold_ppm": 100000, "span_slots": 9000, "void_if_met_at_start": true},
  "horizon_slots": 216000,
  "start_offset_slots": 500,
  "population": {"method": "pumpfun.graduations/1", "params": {"…": "as in the pledge"}},
  "from_slot": 400000000,
  "select": "first",
  "labels": {"fail": true, "pass": false}
}
```

- **The event** has a neutral name for what is measured, `reserve_below`, rather than a judgement such as "dead". The predicate is a reserve average; it is not a measure of fraud, of whether a coin can still be sold, or of anyone's loss.
- **The method and its parameters** must match the profile's definition exactly, or the rule is `malformed`. Here: 10% of the deposit (`threshold_ppm` 100,000), averaged over 9,000 slots (about an hour), and a claim is `void` if the reserve is already below the threshold when its window opens.
- **`start_offset_slots`** makes every claim's window open the same number of slots after its subject joined the population, so every subject is forecast at the same point in its life. The profile recommends one rule per forecasting stage, each with its own offset.
- **`select: "first"`** counts only the first claim per subject. **`labels`** says which labels predict the event.
- A rule has no `slot` or `at`, so the same rule has the same hash in every log. A claim cites the rule by its leaf hash; this one's is `d1a378e2…f42e174a`.

**Versions.** To change a rule, log version 2 with `supersedes` set to version 1's leaf hash. A version applies to the subjects whose population slot is in its **effective range**: version 1 from its `from_slot`; a later version from its own seal slot plus one (or its `from_slot`, if later), and the version before it stops there. Two versions never apply to the same subject, so a new version never changes what an earlier one covered. A claim about a subject outside its rule's range is `outside`, and is never scored ([SPEC 4.5](spec:4.5)).

## Claims

```json
{
  "kind": "claim",
  "rule": "d1a378e283189928b0fb4def11b17bec9f0d56fac9cc4a85730d8b20f42e174a",
  "subject": "solana:pumpswap:pool:DBJSzGrxYzvqFdDxzubBHzEXBexH9w4pwcVfMgJg5NMT",
  "origin": "2emiBYi4BGqhZ5kXV7K55SCrC9AUWWp3ZWqVDGvn3hk5LyMsPgZ7ke34MLwxyEc2LvzfpSiFbty33dVhTHv74o94",
  "event": "reserve_below",
  "start_slot": 400001000,
  "horizon_slots": 216000,
  "p_ppm": 830000,
  "label": "fail",
  "slot": 400000600,
  "at": "2026-12-21T00:04:00Z",
  "producer": {"agent": "example-agent/1", "config": "d2c0e3030edec8d183e12cdc1322c744227fd7327074f05d68a10b2d454325d8"}
}
```

It says: under that rule, the probability that this pool's reserve is below the threshold at the end of the window that opens at slot 400,001,000 is 83%, and the producer's label is `fail`.

- `origin` is the transaction that brought the subject into the population (here, the graduation that created the pool). A verifier checks it with the population method; a claim whose origin doesn't is `malformed` (`not_member`).
- `start_slot` must be the origin's slot plus the rule's `start_offset_slots` (here 400,000,500 + 500).
- **The claim counts only if the anchor that seals it lands before `start_slot`.** With an anchor about once a minute, leave a few minutes between making a claim and its window.
- `slot` is the latest slot you had seen when you made the claim, and `at` your clock: both for people only. Only the seal slot from the chain is trusted.
- `p_ppm` is between 1 and 999,999. Under a rule with `void_if_met_at_start`, it is the probability that the reserve is below the threshold at the end, **given that it was not at the start**: claims whose predicate already held when the window opened are void, and never scored.
- `producer` is optional and informational: an agent name, a model, a hash of your configuration. It proves nothing about how the claim was made.

## Outcomes

When a window has ended on the finalized chain, log an `outcome` with what you read. Its evidence follows the outcome method: for `pumpswap.reserve-twab-below/1`, the deposit and the threshold, and for each span (the one ending where the window opens, and the one ending where it closes) the slots averaged over, the sum of the reserve over them, and the transactions at their edges ([the profile](spec:profile)):

```json
{
  "kind": "outcome",
  "claim": 3,
  "result": "yes",
  "evidence": {
    "reference_lamports": "85108295252",
    "threshold_lamports": "8510829525",
    "start": {"from_slot": 400000501, "to_slot": 400001001, "lamport_slots": "42403064673480",
              "last": {"sig": "2emi…4o94", "slot": 400000500}, "next": {"sig": "3m9Y…kyPJ", "slot": 400001003}},
    "end": {"from_slot": 400208001, "to_slot": 400217001, "lamport_slots": "1080000000000",
            "last": {"sig": "4ApJ…AA64", "slot": 400050000}}
  },
  "slot": 400217100,
  "at": "2026-12-22T00:05:00Z"
}
```

Amounts are decimal strings, since sums of lamports over thousands of slots pass what a JSON number can hold exactly. The outcome commits you to your own reading; a verifier never scores from it. It resolves every counted claim from the chain itself and reports any difference as `outcome_mismatch`; a counted claim it resolves with no outcome entry is noted as `outcome_missing` ([Verifying](guide:verifying/outcomes-from-the-chain)).

## Coverage

Coverage is stated per rule, because rules on one population forecast at different times. Once a rule's claims for a range of population slots are logged, log a `coverage` entry for it: every member of the population in the range as you saw it, with the claims each got, or a reason it got none ([SPEC 4.8](spec:4.8)):

```json
{
  "kind": "coverage",
  "rule": "d1a378e283189928b0fb4def11b17bec9f0d56fac9cc4a85730d8b20f42e174a",
  "from_slot": 400000000,
  "to_slot": 400009000,
  "subjects": [
    {"subject": "solana:pumpswap:pool:DBJS…5NMT", "origin": "2emi…4o94", "slot": 400000500, "claims": [3]},
    {"subject": "solana:pumpswap:pool:7Q2h…oWgX", "origin": "29pZ…Uw7P", "slot": 400008000, "claims": [], "skip": "missed"}
  ],
  "slot": 400009100,
  "at": "2026-12-21T01:00:40Z"
}
```

- **Tile without gaps.** A rule's coverage entries, in log order, cover its pledged slots from the start, each range starting where the last ended (`coverage_gap` otherwise), and keep up to within `coverage_delay_slots` of the latest anchor (`coverage_stale`).
- **Every member, in order.** Elements are sorted by population slot, then origin, then subject. A member you left out is `coverage_missed`; a subject that isn't a member is `coverage_phantom`.
- **Every claim.** `claims` lists the indices of every claim under the rule about that subject, valid or not. `skip` gives a reason when there is none: `missed`, `excluded` (declared in advance) or `error`.
- **No late claims.** A coverage entry closes the rule's claims for its range: a claim about a covered subject logged after it is `coverage_claims`.
- **Long ranges.** An entry is at most 65,535 bytes. A busy range, or one slot with many members, is split over several entries with the same range, each but the last marked `"more": true`.

Coverage is the producer's own account. The verifier doesn't rely on it for the denominator: it enumerates the population from the chain over its audit interval, and checks your coverage against that.

## From entry to leaf

Each entry is written in canonical JSON, a profile of RFC 8785 (JCS): member names sorted by their UTF-16 code units, no whitespace, strings escaped exactly as JCS says, numbers integers only (no fraction, no exponent, at most 2^53 − 1 either way), and no member name that is an **array index**: digits only, without a leading zero (or `0` itself), with a value below 2^32 − 1 ([SPEC 4.1](spec:4.1)). JavaScript orders such names numerically before all others whatever order an object was built in, which is why draft 2 refuses them (`index_name`) rather than let them break the bytes.

An entry's leaf data is `"pof/1" ‖ 0x00 ‖ canonical JSON`, and its leaf hash is `SHA-256(0x00 ‖ leaf data)`. These three write the canonical bytes of every valid case in the protocol's canonical-JSON vectors, refuse their array-index names, and give the leaf hash of every entry in the entry vectors (the rule above hashes to `d1a378e2…f42e174a`):

```typescript
import { createHash } from 'node:crypto'

const sha256 = (...parts: Uint8Array[]) => {
  const h = createHash('sha256')
  for (const p of parts) h.update(p)
  return h.digest()
}

const INDEX = /^(0|[1-9][0-9]*)$/

/** Canonical JSON for pof/1 (SPEC 4.1): names sorted by UTF-16 code units, no spaces, integers only. */
export function canonical(v: unknown): string {
  if (Array.isArray(v)) return `[${v.map(canonical).join(',')}]`
  if (v !== null && typeof v === 'object') {
    const o = v as Record<string, unknown>
    const names = Object.keys(o)
    // An array-index name would be ordered first by JavaScript itself: pof/1 refuses it.
    for (const k of names) if (INDEX.test(k) && Number(k) < 2 ** 32 - 1) throw new Error(`index_name: ${k}`)
    // The default sort compares UTF-16 code units, as JCS requires.
    return `{${names.sort().map((k) => `${JSON.stringify(k)}:${canonical(o[k])}`).join(',')}}`
  }
  if (typeof v === 'number' && !Number.isSafeInteger(v)) throw new Error('not_integer')
  return JSON.stringify(v) // strings escaped as JCS does; -0 is written 0
}

/** leaf_data = "pof/1" ‖ 0x00 ‖ canonical JSON; leaf_hash = SHA-256(0x00 ‖ leaf_data) (SPEC 4.2). */
export function leafHash(entry: object): Buffer {
  const data = Buffer.concat([Buffer.from('pof/1\0'), Buffer.from(canonical(entry), 'utf8')])
  return sha256(Buffer.from([0]), data)
}
```

```python
import hashlib, json, re

INDEX = re.compile(r"0|[1-9][0-9]*")


def canonical(v) -> str:
    """Canonical JSON for pof/1 (SPEC 4.1): names sorted by UTF-16 code units, no spaces, integers only."""
    if isinstance(v, dict):
        for k in v:
            if INDEX.fullmatch(k) and int(k) < 2**32 - 1:
                raise ValueError(f"index_name: {k}")  # an array index: refused
        keys = sorted(v, key=lambda k: k.encode("utf-16-be"))
        return "{" + ",".join(json.dumps(k, ensure_ascii=False) + ":" + canonical(v[k]) for k in keys) + "}"
    if isinstance(v, list):
        return "[" + ",".join(canonical(x) for x in v) + "]"
    if isinstance(v, (bool, str)) or v is None:
        return json.dumps(v, ensure_ascii=False)
    if isinstance(v, int):
        if abs(v) > 2**53 - 1:
            raise ValueError("integer_range")
        return str(v)
    raise ValueError("not_integer")


def leaf_hash(entry: dict) -> bytes:
    """leaf_data = "pof/1" ‖ 0x00 ‖ canonical JSON; leaf_hash = SHA-256(0x00 ‖ leaf_data) (SPEC 4.2)."""
    data = b"pof/1\x00" + canonical(entry).encode("utf-8")
    return hashlib.sha256(b"\x00" + data).digest()
```

```rust
// Cargo.toml: serde_json = "1", sha2 = "0.10"
use serde_json::Value;
use sha2::{Digest, Sha256};

/// Whether a member name is an array index (SPEC 4.1): such names are refused.
fn is_index(k: &str) -> bool {
    let digits = !k.is_empty() && k.bytes().all(|b| b.is_ascii_digit()) && (k == "0" || !k.starts_with('0'));
    digits && k.parse::<u64>().map_or(false, |n| n < u32::MAX as u64)
}

/// Canonical JSON for pof/1 (SPEC 4.1): names sorted by UTF-16 code units, no spaces, integers only.
fn canonical(v: &Value) -> String {
    const MAX: i128 = (1 << 53) - 1;
    match v {
        Value::Object(m) => {
            let mut keys: Vec<&String> = m.keys().collect();
            if let Some(k) = keys.iter().find(|k| is_index(k)) {
                panic!("index_name: {k}");
            }
            keys.sort_by(|a, b| a.encode_utf16().cmp(b.encode_utf16()));
            let fields: Vec<String> = keys
                .iter()
                .map(|k| format!("{}:{}", Value::from(k.as_str()), canonical(&m[k.as_str()])))
                .collect();
            format!("{{{}}}", fields.join(","))
        }
        Value::Array(a) => format!("[{}]", a.iter().map(canonical).collect::<Vec<_>>().join(",")),
        Value::Number(n) => match (n.as_i64(), n.as_u64(), n.as_f64()) {
            (Some(i), _, _) if (i as i128).abs() <= MAX => i.to_string(),
            (_, Some(u), _) if (u as i128) <= MAX => u.to_string(),
            (_, _, Some(z)) if z == 0.0 => "0".into(), // -0 is written 0
            _ => panic!("not_integer or integer_range"),
        },
        other => other.to_string(),
    }
}

/// leaf_data = "pof/1" ‖ 0x00 ‖ canonical JSON; leaf_hash = SHA-256(0x00 ‖ leaf_data) (SPEC 4.2).
fn leaf_hash(entry: &Value) -> [u8; 32] {
    let mut h = Sha256::new();
    h.update([0u8]);
    h.update(b"pof/1\0");
    h.update(canonical(entry).as_bytes());
    h.finalize().into()
}
```

These write entries you built. Checking someone else's bytes takes a strict parser too: one that refuses a byte order mark, duplicate member names, lone surrogates, fractions and exponents in the text, numbers out of range and nesting deeper than 64 levels, before re-serializing and comparing byte for byte (`not_canonical` when they differ). The reference verifiers do exactly that.

## The tree

The log's root at any size is the RFC 6962 Merkle Tree Hash of the leaf hashes; these give every root in the protocol's tree vectors ([SPEC 5.1](spec:5.1)):

```typescript
/** The RFC 6962 Merkle Tree Hash of a list of leaf hashes (SPEC 5.1). */
export function mth(leaves: Uint8Array[]): Buffer {
  if (leaves.length === 0) return sha256()
  if (leaves.length === 1) return Buffer.from(leaves[0])
  let k = 1
  while (k * 2 < leaves.length) k *= 2
  return sha256(Buffer.from([1]), mth(leaves.slice(0, k)), mth(leaves.slice(k)))
}
```

```python
def mth(leaves: list[bytes]) -> bytes:
    """The RFC 6962 Merkle Tree Hash of a list of leaf hashes (SPEC 5.1)."""
    if not leaves:
        return hashlib.sha256(b"").digest()
    if len(leaves) == 1:
        return leaves[0]
    k = 1
    while k * 2 < len(leaves):
        k *= 2
    return hashlib.sha256(b"\x01" + mth(leaves[:k]) + mth(leaves[k:])).digest()
```

```rust
fn node(left: &[u8; 32], right: &[u8; 32]) -> [u8; 32] {
    let mut h = Sha256::new();
    h.update([1u8]);
    h.update(left);
    h.update(right);
    h.finalize().into()
}

/// The RFC 6962 Merkle Tree Hash of a list of leaf hashes (SPEC 5.1).
fn mth(leaves: &[[u8; 32]]) -> [u8; 32] {
    match leaves.len() {
        0 => Sha256::digest(b"").into(),
        1 => leaves[0],
        n => {
            let mut k = 1;
            while k * 2 < n {
                k *= 2;
            }
            node(&mth(&leaves[..k]), &mth(&leaves[k..]))
        }
    }
}
```

These recompute the whole tree; a production log keeps the tree's right edge (or its tiles) and adds each leaf in a step. One tree holds the whole history, not one tree per batch, so anything hidden from the published leaves breaks a recomputed root.

## The order of work

1. **Make the entry**, with `slot` the latest slot you have observed (at `confirmed` or `finalized`).
2. **Append it in the same step that records it**, in one database transaction if you keep one, so there is no moment in which an entry exists but isn't logged and could be dropped ([SPEC 5.2](spec:5.2)). No verifier can check this: a forecast you never log is outside every verifier's view. What a verifier can see is the population side, where a member without a counted claim shows on the ladder.
3. **Write concurrently if you like.** Several processes may append entries; `slot` need not increase along the log, since only seal slots matter.
4. **Close each range with coverage**, per rule, once that rule's claims for the range are in.
5. **Publish, then seal**: the anchoring loop publishes the leaves and the signed checkpoint, then sends the anchor ([Anchoring](guide:anchoring/the-loop)).

## What not to put in a log

- **No wallet addresses.** No trader's, holder's, user's or coin creator's address, in any field, note, opaque leaf or attachment, in any form: plain, hashed, salted, encrypted or abbreviated ([Privacy](guide:privacy)).
- **No retractions.** There is no way to withdraw or edit an entry; any right to do so would be an option to drop the forecasts that are going badly. A changed view is a new claim, and under `select: "first"` it doesn't replace the first.
- **Other records** may go in as opaque leaves (leaf data that doesn't begin with `"pof/1" ‖ 0x00`), anywhere after entry 0. They are sealed like everything else, never count, and follow the same privacy rules.

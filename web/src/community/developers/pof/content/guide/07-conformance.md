# Conformance

An implementation conforms when it passes every case in the protocol's test vectors that applies to its level, and the conformance suite. The vectors are plain JSON, made by a script that needs only Python's standard library, so any language can use them; the suite is 87 whole logs with their chain data recorded, each built to be honest or to cheat in one way ([SPEC 14](spec:14)).

::figure repo-status

## Levels

| Producers | Requires |
|---|---|
| `anchored` | Entries, the log, checkpoints, anchoring with pins (one of them dated), published files and the privacy rules. A log anyone can audit. |
| `forecast` | `anchored`, plus rules, claims, outcomes and coverage, with at least one pledge and methods from a profile. |
| `full` | `forecast`, plus OpenTimestamps, at least one mirror, an independent archive, and evidence packages. |
| `enforced` | Reserved for a possible future on-chain level that would make forks impossible rather than detectable. Nothing in `{{tag}}` uses it. |

| Verifiers | Requires |
|---|---|
| `inclusion` | Checks a proof bundle. |
| `audit` | Steps V1 to V7. |
| `record` | `audit`, plus outcomes and populations from the chain on every endpoint given, with agreement; coverage; the ladder; the record and its assurance state (V8, V9, V11). |
| `independent` | `record`, plus OpenTimestamps and pin dates (V10), two or more independent RPC endpoints, local signature checks, and every anchor's slot confirmed by every endpoint. |

A verifier states its level and the profiles it implements in every result ([Verifying](guide:verifying/levels)).

## The vectors

In `test-vectors/`:

| File | Covers | What's in it |
|---|---|---|
| `canonical.json` | [SPEC 4.1](spec:4.1), 4.2.1 | Inputs and their canonical bytes, leaf data and leaf hashes; inputs to refuse, each with its code (`index_name` for array-index names among them); byte strings that aren't canonical. |
| `legacy.json` | [SPEC 4.2.2](spec:4.2.2), 15 | Matrioshka's older `mb-anchor/1` records as opaque leaves, with their unchanged hashes. |
| `tree.json` | [SPEC 5](spec:5) | 17 leaves, the roots of sizes 0 to 17, inclusion paths, consistency proofs, and cases that must fail. |
| `checkpoint.json` | [SPEC 5.5](spec:5.5), 6.1, 6.2 | Checkpoint bodies, signed notes, memos, malformed memos, and a signed anchor transaction with the `getTransaction` answer an RPC would give for it. |
| `memo-chains.json` | [SPEC 6.4](spec:6.4), 9 | Sequences of anchors and the findings a verifier must report: clean, duplicate, fork, gap, shrink, wrong root, a failed fork, an anchor in the same slot as its prev, another key. |
| `solana.json` | [SPEC 8.2](spec:8.2), profile 2 | Curve checks, program-derived and associated token addresses, pool-creation events. |
| `entries.json` | [SPEC 4](spec:4), 7.4 | A six-entry draft-2 log with one entry of each kind and an opaque leaf with no creator address, its roots, and a proof bundle. |
| `scoring.json` | [SPEC 10](spec:10) | Brier, log, skill, calibration and Murphy's terms; label scores; the status every claim in a small log must get, `outside` included. |
| `twab.json` | [the profile](spec:profile), 3 | A vault's history and the spans, sums and predicates of the reserve outcome, including a one-slot refill that doesn't flip the average. |

Conventions: hashes are lowercase hex unless a field's name says `b64`; byte strings end in `_hex`; addresses and signatures are base58; floating-point results compare within 10⁻⁹.

The anchor key in the vectors is RFC 8032's published test key, and every address, signature and blockhash is the SHA-256 of a fixed string. **Never fund or use the test key.** Nothing in the vectors names a real producer, wallet or transaction.

## Checking the vectors themselves

The script that makes the vectors also checks them: it tests its own Ed25519 against RFC 8032 and its hashing against Matrioshka's `mb-anchor/1` vectors, then regenerates every file in memory and compares.

```sh
cd test-vectors
python3 gen_vectors.py --check    # exit 1 if any file differs
```

## A harness

Load each file and compare your implementation's answers with the expected ones. For the tree and the scores, with `mth`, `verifyInclusion` and `scores` from the [Producing](guide:producing/the-tree), [Verifying](guide:verifying/one-entry-a-proof-bundle) and [Scoring](guide:scoring/probability-scores) pages:

```typescript
import { readFileSync } from 'node:fs'
import assert from 'node:assert/strict'

const vectors = (f: string) => JSON.parse(readFileSync(`test-vectors/${f}`, 'utf8'))
const hex = (s: string) => Buffer.from(s, 'hex')

const tree = vectors('tree.json')
const leaves = tree.leaves.map((l: { leaf_hash: string }) => hex(l.leaf_hash))
tree.roots.forEach((root: string, n: number) => assert.equal(mth(leaves.slice(0, n)).toString('hex'), root, `root of ${n}`))
for (const c of tree.inclusion) assert.ok(verifyInclusion(c.index, c.size, hex(c.leaf_hash), c.path.map(hex), hex(c.root)))
for (const c of tree.bad_inclusion) assert.ok(!verifyInclusion(c.index, c.size, hex(c.leaf_hash), c.path.map(hex), hex(c.root)))

const { probability } = vectors('scoring.json')
const got = scores(probability.pairs)
for (const k of ['brier', 'log', 'base_rate', 'brier_skill', 'log_skill', 'reliability', 'resolution', 'uncertainty'] as const)
  assert.ok(Math.abs((got[k] as number) - probability.expect[k]) < 1e-9, k)
```

```python
import json

def vectors(f):
    with open(f"test-vectors/{f}") as fh:
        return json.load(fh)

tree = vectors("tree.json")
leaves = [bytes.fromhex(l["leaf_hash"]) for l in tree["leaves"]]
for n, root in enumerate(tree["roots"]):
    assert mth(leaves[:n]).hex() == root, f"root of {n}"
for c in tree["inclusion"]:
    path = [bytes.fromhex(p) for p in c["path"]]
    assert verify_inclusion(c["index"], c["size"], bytes.fromhex(c["leaf_hash"]), path, bytes.fromhex(c["root"]))
for c in tree["bad_inclusion"]:
    path = [bytes.fromhex(p) for p in c["path"]]
    assert not verify_inclusion(c["index"], c["size"], bytes.fromhex(c["leaf_hash"]), path, bytes.fromhex(c["root"]))

p = vectors("scoring.json")["probability"]
got = scores([tuple(x) for x in p["pairs"]])
for k in ["brier", "log", "base_rate", "brier_skill", "log_skill", "reliability", "resolution", "uncertainty"]:
    assert abs(got[k] - p["expect"][k]) < 1e-9, k
```

## The conformance and attack suite

Beside the vectors, `conformance/` holds 87 cases built from one small honest log: 16 entries of every kind, 7 pump.fun graduations with their vault transactions, 5 anchors over two OpenTimestamps epochs, stamps of checkpoints and of the pin, and Bitcoin headers. Every other case changes one thing. Each case has its files, its pins, its chain data recorded (with several endpoints where the case needs them, some hiding or inventing transactions), and the assurance state, violation codes and record a verifier must give. No case touches the network.

A runner checks every verifier on every case, and checks that the verifiers agree with each other on every violation, checkpoint, assurance state, interval, population, pin date and record number:

```sh
make conformance                                  # every case, every built verifier
python3 conformance/run.py --verifiers python,ts  # only some: python, rust, ts
python3 conformance/run.py --case witness-gap -v  # one case (repeatable)
python3 conformance/run.py --markdown matrix.md   # also write the results as a table
make test                                         # the vectors, each verifier's tests, the suite, a live smoke test
```

The three reference verifiers, version 0.2.0, against the whole suite:

```text
case                                     level        python  rust    ts      agree  expected codes
clean-independent                        independent  pass    pass    pass    yes    (none)
clean-record                             record       pass    pass    pass    yes    (none)
…
hidden-second-root                       record       pass    pass    pass    yes    fork, root_mismatch
…
twab-one-slot-drain                      record       pass    pass    pass    yes    (none)
…
87 cases, 3 verifiers (python, rust, ts): 87 passed, 0 failed
```

`make live-smoke` serves a few cases' recorded chains as JSON-RPC and their files over HTTP on a local port, runs each verifier against them as it would run against a real log, and checks the result equals the offline run's.

The cases cheat in the ways the whitepaper's [threat model](wp:threat-model/attacks-and-responses) lists, and each must be caught with the code the specification names, or, where the protocol only discloses, show up where it says:

| Attack | Cases (some of them) |
|---|---|
| Omission | `omission-claim-dropped` (a lower rate, no violation), `omission-subject-unlisted`, `omission-claim-edited-after-anchor` |
| A second root | `hidden-second-root`, `hidden-second-root-failed-tx`, `hidden-second-root-one-rpc`, `latest-checkpoint-fork` |
| Backdating | `backdating-late`, `backdating-forged-slot`, `future-slot`, `seal-delay` |
| Rule swap | `rule-swap-edited-leaf`, `rule-swap-outcomes`, `rule-forward-reference` |
| Outcome tampering | `outcome-tampered-result`, `outcome-tampered-evidence`, `rpc-disagree-outcome` |
| One-slot manipulation | `twab-one-slot-drain`: a pool drained for one slot before the end; the hour's average doesn't flip |
| Coverage | `coverage-gap`, `coverage-phantom`, `coverage-stale`, `coverage-late-claim`, `coverage-chunk-broken`, `coverage-multi-rule` |
| The audit interval | `interval-explicit`, `interval-unreported-tail` (a member the producer never listed still counts in the denominator) |
| Witnesses | `witness-gap`, `witness-no-next-mismatch`, `missing-token-metadata`, `vault-closed`, `vault-closed-reopened`, `zero-deposit` |
| Endpoints | `chain-gap-hidden-by-rpc`, `chain-gap-revealed-by-second-rpc`, `rpc-disagree-population`, `history-horizon` |
| The chain of anchors | `chain-gap-mislinked`, `chain-same-slot`, `duplicate-memo`, `bad-memo`, `anchor-shape`, `anchor-v1`, `anchor-key-spam` |
| Keys and pins | `wrong-key`, `stray-tx`, `key-rotation`, `key-compromise`, `pin-mismatch-pins-disagree`, `pin-dns-disagrees`, `pin-rotation-overlap`, `pin-undated` |
| Privacy | `privacy-plain-address`, `privacy-hashed-address` |
| Hostile files | `hostile-entries`, `not-canonical`, `unavailable`, `big-log-tiles`, `mirror` |

## A verifier of your own

Give it the reference verifiers' command line (`--pins`, `--rpc-fixture`, `--files`, `--level`, `--interval`, `--json`; see the [Quickstart](guide:quickstart/5-verify-it-against-the-chain)) and the same JSON output, add its command to `verifier_commands()` in `conformance/run.py`, and run `make conformance`. A different language or author is not by itself proof of independence, but it is the best way to find what the specification leaves unclear: draft 2 settles the notes of a verifier written from the draft 1 text alone.

## Reporting a difference

If your implementation and the vectors or the suite disagree and you believe they are wrong, the specification decides. Once the protocol's repository is public, report it there as an issue, with the case, your output and the section you rely on.

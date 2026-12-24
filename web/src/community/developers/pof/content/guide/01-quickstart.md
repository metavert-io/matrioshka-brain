# Quickstart

Check a Proof of Foresight log with a reference verifier: first on a test log whose chain data is recorded, then, once a real log is live, against Solana itself. The verifier finds the log's key outside the log, rebuilds the log from its published files, resolves every counted forecast from the chain, and says how far the record can be trusted.

::figure brain-status

## 1. Get a verifier

There are three reference verifiers, in Python, Rust and TypeScript, all at version 0.2.0. They take the same arguments, print the same report, and must agree with each other on every one of the 87 cases of the [conformance suite](guide:conformance). The Python one needs Python 3.9 or later and nothing else; the Rust one Rust 1.81 or later; the TypeScript one Node 22.18 or later, with no dependencies.

::figure repo-status

From a checkout of the repository, once it is public:

```sh
# Python: run it in place, or install the pof-verify command
PYTHONPATH=verifiers/python python3 -m pof_verify --help
python3 -m pip install ./verifiers/python

# Rust: builds target/release/pof-verify
cd verifiers/rust && cargo build --release

# TypeScript: Node runs the sources directly
node verifiers/ts/src/cli.ts --help
```

Below, `pof-verify` stands for any of the three.

## 2. Try it offline on a test log

The repository's conformance suite holds whole logs with their files, their pins and their chain data recorded, so a verifier runs on them without a network. An honest one:

```sh
cd conformance/cases/clean-record
pof-verify --pins pins.json --rpc-fixture rpc.json --files files
```

```text
Proof of Foresight record (pof/1-draft2), pof-verify-python/0.2.0
Log:        log.example.org/pof-conformance
Level:      record   ** TEST RESULT: not Solana mainnet **
Assurance:  COMPLETE: every check passed
Endpoints:  1, read at finalized slot 400032600; profiles pof-pumpfun/1
Interval:   population slots 400030500-400032500
Checkpoint: size 16, root iVznUen7…tmBvk=, sealed at slot 400032510
Counting since checkpoint of size 8 at slot 400030770

Population pumpfun.graduations/1: 7 members in the interval; 1 rule(s) forecast it, shown together
  Rule conformance-reserve v1 (7506c7c88d62aa3d), event reserve_below,
       method pumpswap.reserve-twab-below/1
    claims: 7 total; scored 3, void 1, pending 1, unresolvable 0;
            not counted: malformed 0, outside 0, before_count 0, superseded 1, unsealed 0, late 1
    ladder: population 7, eligible 7, listed 7, claimed 6, counted 5, resolved 4, scored 3 (rate 0.429)
    probability: n 3, yes 1, Brier 0.0700, log -0.2798, base rate 0.3333,
                 Brier skill 0.6850, log skill 0.5605
    labels: n 2, TP 1, FP 0, TN 1, FN 0, accuracy 1.0000, Peirce skill 1.0000

Violations: none
```

(The real output, with long lines wrapped, hashes shortened and the calibration lines left out.) The record is `complete`; it covers the population slots of its audit interval; of the 7 pump.fun graduations the chain shows in that interval, 3 have a forecast that counted and was scored, and the scores describe those 3, which the ladder says beside them.

Now a log whose producer anchored a second history and kept it out of its files:

```sh
cd ../hidden-second-root
pof-verify --pins pins.json --rpc-fixture rpc.json --files files
```

```text
Assurance:  FAILED: a fatal violation was found; no scores

Violations (2):
  fatal   fork            anchor 4fZp…owsT at slot 400031205 names the same prev (8)
                          as an earlier anchor with a different size or root
  fatal   root_mismatch   anchor 4fZp…owsT at slot 400031205: the leaves do not give
                          its root at size 9
```

The exit status says the same as the report: 0 when no error or fatal violation was found, 1 when there are errors but nothing fatal, 2 when a fatal violation means the verifier can't vouch for the log, and 64 for a problem with the command or its inputs. Warnings exit 0, and some of them still keep a record from being `complete`, so read the assurance state, not only the exit status.

## 3. Find a log's key, outside the log

A verifier that takes the anchor key from the producer's own files checks nothing, so the key is pinned in places the log can't quietly change ([Anchoring](guide:anchoring/pins)). Once the Brain's log is live, these are the commands that read two of its pins:

```sh
dig +short TXT _pof.matrioshka.metavert.io
curl -s https://matrioshka.metavert.io/.well-known/pof.json
```

The DNS record reads `v=pof1; origin={{origin}}; key=<address>`, and the JSON file lists the same origin with the same key first in `keys`. Two pins agree when their lists of keys are prefixes of one another (during a key rotation one may already name the next key); if they disagree, a verifier fails the log with `pin_mismatch`. At least one pin must also be **dated**: its exact bytes stamped with OpenTimestamps, the proof published beside it with `.ots` added to its name. The date of that stamp bounds when the producer committed to its key.

## 4. Read its latest checkpoint

Once the log is live:

```sh
curl -s {{log-url}}checkpoint
```

```text
{{origin}}
<size>
<root, base64>
pof/1 prev <previous anchored size> <previous anchored root, base64>

— {{origin}} <key ID and signature, base64>
```

The checkpoint states how many entries the log holds, the Merkle root of all of them, and the checkpoint anchored before it. The last line is the anchor key's signature. The same size and root appear on Solana in a memo signed by that key, `pof/1 <size> <root> <prev size> <prev root>`, which is what the verifier checks next.

## 5. Verify it against the chain

```sh
pof-verify --origin {{origin}} --pin-web --pin-dns \
  --rpc https://<first-provider>/ \
  --rpc https://<second-provider>/
```

- `--pin-web` reads `https://<host>/.well-known/pof.json` and `--pin-dns` the `_pof.<host>` TXT record (over DNS-over-HTTPS); `--pins FILE|URL`, `--dns-txt` and `--key` give pins you already hold. For each pins document the verifier also reads its `.ots` stamp.
- `--rpc` names the Solana endpoints to read. Give at least two, run by different operators, with full history for anything older than a few days: the verifier takes the union of what they list, requires them to agree on the population and on every outcome (`rpc_disagree` otherwise), and reports an endpoint whose history doesn't reach back far enough (`history_horizon`). It reads only at the `finalized` commitment and never asks the producer for anything on the chain.
- `--interval FROM:TO` is the **audit interval**: the population slots the record is about. Every score and the coverage ladder are over the members the chain shows in it. Without it, the interval runs from the earliest rule's `from_slot` to the finalized slot less the largest coverage delay the producer pledged. To check a pre-registered study, give the study's interval.
- The log's files are found from the pins; `--files DIR|URL` names a mirror or a local copy instead (repeatable).
- `--level` is `record` unless you say otherwise; `audit` stops before outcomes and the record, and `independent` also checks the OpenTimestamps stamps against Bitcoin headers (`--btc-api` or `--btc-headers`) and every anchor's signature locally, with two endpoints or more ([Verifying](guide:verifying/levels)).
- `--json` prints the record as JSON.

At the `record` level the verifier lists every transaction the anchor key signed, checks the chain of anchors, downloads every leaf and rebuilds every anchored root, checks every entry, gives each its seal slot, resolves every counted claim from the chain on every endpoint, enumerates the population over the interval, checks the producer's coverage, and computes the record ([Verifying](guide:verifying)). Public endpoints limit their rate, so a long log takes a while.

## 6. Read the result

With `--json` the result is a `pof-record/1` document. The honest test log's, trimmed:

```json
{
  "format": "pof-record/1",
  "spec": "{{draft}}",
  "origin": "log.example.org/pof-conformance",
  "level": "record",
  "profiles": ["pof-pumpfun/1"],
  "verifier": "pof-verify-python/0.2.0",
  "finalized_slot": 400032600,
  "endpoints": 1,
  "test_result": true,
  "assurance": "complete",
  "qualified_by": [],
  "interval": {"from_slot": 400030500, "to_slot": 400032500},
  "checkpoint": {"size": 16, "root": "iVznUen7…tmBvk=", "slot": 400032510, "signature": "3cjy…uCmCc"},
  "counted_since": {"size": 8, "root": "OU+kXiwt…UZ48I=", "slot": 400030770, "signature": "3Pys…vw7W"},
  "pin_date": null,
  "populations": [{"population": {"method": "pumpfun.graduations/1", "params": {"…": "…"}},
                   "members": 7, "rules": ["7506c7c8…53ecba"]}],
  "rules": [{
    "name": "conformance-reserve", "version": 1, "event": "reserve_below",
    "method": "pumpswap.reserve-twab-below/1",
    "effective": {"from_slot": 400030500, "until_slot": null},
    "claims": {"total": 7, "malformed": 0, "outside": 0, "before_count": 0, "superseded": 1,
               "unsealed": 0, "late": 1, "pending": 1, "void": 1, "unresolvable": 0, "scored": 3},
    "p": {"n": 3, "yes": 1, "brier": 0.07, "log": -0.2798, "base_rate": 0.3333,
          "brier_skill": 0.685, "log_skill": 0.5605, "bins": ["…"]},
    "labels": {"n": 2, "tp": 1, "fp": 0, "tn": 1, "fn": 0, "accuracy": 1.0, "peirce": 1.0},
    "coverage": {"population": 7, "eligible": 7, "listed": 7, "claimed": 6, "counted": 5,
                 "resolved": 4, "scored": 3, "rate": 0.4286}
  }],
  "violations": []
}
```

Read it in this order:

1. **`assurance` and `qualified_by`.** `complete` means no fatal violation and nothing that weakens the guarantees, at the level stated. `qualified` means no fatal violation, but something does weaken them (an error, a declared key compromise, an endpoint whose history doesn't reach, an undated pin, a claim that couldn't be resolved); `qualified_by` lists the codes, and the scores stand with them. `failed` means a fatal violation: no scores ([Assurance states](wp:protocol/assurance-states)).
2. **`level`, `endpoints` and `interval`.** What was checked, against how many endpoints, and over which population slots.
3. **`counted_since`.** The checkpoint from which claims count. Nothing before it does.
4. **Each rule's `coverage` beside its `p`.** The ladder says how many members of the population a score describes: here 3 scored of 7 eligible, a rate of 0.43. Every rule on the same population is listed under `populations`, so the best of several sibling rules can't be read alone ([Scoring](guide:scoring/the-coverage-ladder)).
5. **`claims`.** How many claims were outside the interval, late, superseded, void or unresolvable.
6. **`violations`.** Each with its code, severity and entry index; `test_result` is true for any chain other than Solana mainnet.

## One entry

To check one entry's receipt (a `pof-proof/1` bundle) instead of a whole log:

```sh
cd ../inclusion-proof
pof-verify --pins pins.json --rpc-fixture rpc.json --proof proof.json
```

```text
Proof of Foresight inclusion check (pof/1-draft2), pof-verify-python/0.2.0
Log:    log.example.org/pof-conformance
Entry:  3 (claim) in the tree of size 8
Result: included, and sealed no later than slot 400030770
```

It shows the entry was sealed no later than the receipt's anchor; only a full audit gives its exact seal slot ([Verifying](guide:verifying/one-entry-a-proof-bundle)).

## Next

- [Producing a log](guide:producing): write your own.
- [Verifying](guide:verifying): every check, and how to do the first ones by hand.
- [The whitepaper](wp:abstract): what the checks prove, and what they can't.

# Proof of Foresight: protocol `pof/1`

Status: **draft 2**, 2026-12-20. Wire tag: `pof/1`. Document id for `log` entries: `pof/1-draft2`.
Licence: CC BY 4.0 (see `LICENSE-CC-BY-4.0`).

Proof of Foresight (PoF) is a protocol for forecast track records that a stranger can check. A producer writes
every forecast into an append-only Merkle log, together with the rule that will decide it. The log's checkpoints are
sealed on Solana with the Memo program, and every leaf is published. From public data alone, a verifier checks that
the published log is the one history the producer anchored, that each forecast was sealed before its outcome window
opened, and that the outcomes come from the chain; it then enumerates the forecast population from the chain over an
interval it chooses and shows, beside every score, how much of that population the score describes.

Rationale and prior art: `docs/RATIONALE.md`. Methods for pump.fun and PumpSwap: `profiles/pumpfun.md`
(`pof-pumpfun/1`). Test vectors: `test-vectors/`. Issues found while implementing draft 1 and how draft 2 settles
them: `docs/SPEC-ISSUES.md`, `docs/GO-NOTES-RESOLVED.md`.

## Changes in draft 2

Draft 2 answers two reviews of draft 1 and its companion paper (Codex and Gemini, both 2026-12-20; cited as
"Codex 3.2" or "Gemini 3.5.1" for their section numbers, "7a-*n*" for their ranked protocol recommendations), the 23
items of `docs/SPEC-ISSUES.md` (cited "SI *n*") and the 44 notes of an independent Go verifier written from draft 1
alone (cited "Go *n*"). Every change below is normative unless marked otherwise. Draft 1 logs are not draft 2 logs
(4.4): nothing was anchored on mainnet under draft 1.

| # | Change | Where | Source |
|---|---|---|---|
| 1 | No creator address in any public leaf, in any form. Salted commitments (`creator_commit`), `pof-reveal/1` and the erasure claim are removed. Privacy is stated as data minimization: the log holds no wallet address, and the chain itself still links every coin to its creator. | 11, 15 | Codex §5, 7a-9; Gemini 3.1, 7a-1 |
| 2 | The pump.fun and PumpSwap methods move to a separate profile, `pof-pumpfun/1`. The core keeps the method interface. | 8, profile | Gemini 7a-10 |
| 3 | The outcome method is replaced by `pumpswap.reserve-twab-below/1`: the pool's SOL reserve averaged over a span of slots (an hour recommended) ending at the boundary, compared exactly in integers. A buy one slot before the endpoint and a sale one slot after no longer flips a result. The same predicate decides `void` at the window's start. | profile 3 | Gemini 3.2, 7a-2; Codex 3.6 |
| 4 | When no transaction follows a balance witness, the verifier compares the last balance with the account's current balance. Missing token-balance metadata is unknown (`witness_gap`), never zero. | 8.1, profile 3 | Gemini 3.3; Codex 3.6 |
| 5 | Event names are neutral (`reserve_below` in the examples); the profile states the conditional probability a claim gives when `void_if_met_at_start` is set. | 4.5, profile 3 | Codex 3.3, 3.6 |
| 6 | The **audit interval** is a verifier input. The denominator is every member of the population the chain shows in it, whether or not the producer published coverage for it. | 9.1, 10.4 | Codex 3.2, 7a-1 |
| 7 | Rule versions have effective ranges that never overlap. A claim about a subject outside its rule's range, or outside the audit interval, gets the new status `outside` and is not scored. | 4.5, 10.1 | Codex 3.2, 3.8, 7a-2, 7a-4; SI 13; Go 29 |
| 8 | Coverage is per rule, not per pledge: each `coverage` entry names a rule. A claim appended after the coverage entry that covers its subject is `coverage_claims`, so no late claim escapes the check. | 4.8, V9 | Gemini 3.5.1, 7a-3 |
| 9 | A coverage range may be split over several entries (`more`), so one slot with many members fits. | 4.8 | Codex 3.8 |
| 10 | The **coverage ladder** (population, eligible, listed, claimed, counted, resolved, scored) over the audit interval is shown beside every score, for every rule with a known population method, pledged or not. Rules on the same population are shown together. | 10.4, 10.5 | Codex 3.3, 7a-2; Gemini 3.4 |
| 11 | **Assurance states**: `complete`, `qualified` or `failed`, replacing "no fatal violation". Every error, a `chain_gap` included, rules out `complete`; a key-compromise declaration leaves the record `qualified` for good, with the disowned range shown. | 9.4 | Codex 3.7, 3.8, 7a-6; Gemini 3.4, 7a-4, 7a-7 |
| 12 | Each endpoint's history horizon (`getFirstAvailableBlock`) is checked; an endpoint whose history does not reach what the record needs is reported (`history_horizon`), never silently trusted. | 9.2 V1 | Gemini 3.3, 7a-4; Codex 3.4 |
| 13 | With several endpoints, population enumeration and every outcome are computed on each endpoint and must agree (`rpc_disagree`, and the item is indeterminate), not only the anchor listing. | 9.2 V8, V9 | Gemini 3.3, 7a-5; Codex 3.4, 7a-3 |
| 14 | **Evidence packages** (`pof-evidence/1`): the raw chain data a record used, so it can be recomputed after RPC providers prune their history. Required at the `full` producer level. | 9.5, 14 | Codex 3.8, 7a-8 |
| 15 | At least one pin MUST be **dated** by an OpenTimestamps proof of its bytes; the record reports the pin date (`pin_undated` otherwise). | 6.3 | Gemini 3.4, 7a-6; Codex 3.7 |
| 16 | Key rotation has an overlap window: pins agree when their key lists are prefixes of one another, and DNS may list old and new keys. | 6.3, 6.5 | Gemini 3.4 |
| 17 | The producer chains the next anchor only on a **finalized** anchor. An anchor in the same slot as the anchor it names as prev is a `chain_gap`. | 6.4, V3 | Gemini 3.5.7 |
| 18 | Canonical JSON: the claim that `JSON.stringify` produces canonical bytes was false for array-index member names. Such names are now refused (`index_name`); vectors added. | 4.1 | Gemini 3.5.2, 7a-8 |
| 19 | 6.2 and V2 agree: V2 recognizes any `pof/1 ` memo (Memo v1 or v3, 6.2) signed by the key; one that breaks the required shape is still an anchor and is also `stray_tx`. Anchors are legacy or version-0 transactions; readers request and accept version-1 transactions (`maxSupportedTransactionVersion` 1). | 6.2, 8.1, V2 | Gemini 3.5.3; Codex 3.8; SI 1; Go 16, 17, 43 |
| 20 | `slot_order` is dropped: concurrent writers may log entries whose `slot` is out of order; only the seal slot matters. | 4.10 | Gemini 3.5.4, 7a-11 |
| 21 | OpenTimestamps cadence is counted in epochs of 216,000 slots, not UTC days. | 6.6, V10 | Gemini 3.5.5, 7a-11; SI 14; Go 2, 3 |
| 22 | Exact integer arithmetic where exactness is promised; lamport amounts in evidence are decimal strings. | 2, 10.2, profile | Codex 3.8; Go 33 |
| 23 | Anchor-key spam: V2 fetches only transactions whose listing shows a `pof/1 ` memo, and the others only up to a budget. | V2 | Gemini 3.3, 7a-12 |
| 24 | Stated limits and a security argument with explicit assumptions: no proof against forecasts never logged or against other logs, no Sybil resistance; Catena and the future on-chain level. | 12 | Codex 3.1, 3.7, 7a-11; Gemini §2, 3.5.6 |
| 25 | Membership is decided by the rule's population method, not its outcome method. A transaction that yields two members with one subject yields one. | 8.3, 8.4 | SI 17; Codex 3.5; Go 32 |
| 26 | The fixes proposed in `docs/SPEC-ISSUES.md` are written into the text (each item there says where). | throughout | SI 1–23 |
| 27 | Smaller corrections: the longest valid memo is 140 bytes, not 129; `select: "first"` is documented as choosing the first well-formed claim even when it turns out late. | 6.1, 10.1 | Go 8; Codex 3.8 |
| 28 | The Memo programs are named by address with the version numbers of the current `spl-memo-interface` crate: anchors use `MemoSq4…` (Memo v3, which draft 1 called v2); `Memo1Uhk…` is the legacy v1; Memo v4 (`Memo4c2p…`, upgradeable) is not an anchor program. | 6.2, 8.1, A | Paper stream's check of the Memo crate |
| 29 | A closed account is distinguished from missing metadata: a transaction that lists no token balance for an account and gives it 0 lamports shows that the account does not exist at that point (closed, or not yet created), and its balance there is 0; a current balance that `getTokenAccountBalance` cannot give is 0 when `getBalance` gives 0 lamports. A zero threshold (a zero deposit) makes a claim `void`. | 8.1, profile 3 | Codex 3.6 |
| 30 | The note on witnesses is corrected: `tlog-witness` says nothing about extension lines; ML-DSA-44 checkpoint cosignatures, which C2SP recommends for witnesses, do not sign them. | 12.2 | Paper stream's check of C2SP |

Kept, with the reason in the text: one key for the fee payer and for checkpoint signatures (12.2); a security argument
with explicit assumptions rather than game-based proofs (12.3); detection rather than prevention of forks, since v1
has no on-chain program (6.7, 12.2).

## Contents

1. Conventions
2. Encodings
3. Roles and trust
4. Entries
5. The log
6. Anchoring
7. Data availability
8. Methods
9. Verification
10. Scoring and the record
11. Privacy
12. Security considerations and limits
13. Versioning and extension points
14. Conformance
15. Mapping from `mb-anchor/1`

Appendix A: constants. Appendix B: references. Profile: `profiles/pumpfun.md`.

---

## 1. Conventions

The key words MUST, MUST NOT, REQUIRED, SHALL, SHALL NOT, SHOULD, SHOULD NOT, RECOMMENDED, NOT RECOMMENDED, MAY and
OPTIONAL are to be interpreted as described in BCP 14 (RFC 2119, RFC 8174) when, and only when, they appear in all
capitals.

- `‖` is byte concatenation. A quoted ASCII string such as `"pof/1"` stands for its bytes. `0x00` is one byte.
- `H(x)` is SHA-256 (FIPS 180-4) of the byte string `x`.
- Section numbers in the form "SPEC 6.1" refer to this document.
- Violation codes are written `like_this` and listed in 9.3.
- Proof of Foresight has no token, no coin, no fee and no on-chain program of its own. Using it costs only the
  Solana transaction fees of the anchors (6.2).
- A **profile** defines methods (8) for one family of chain events; `pof-pumpfun/1` is the first.

## 2. Encodings

| Name | Rule |
|---|---|
| hex | Lowercase hexadecimal, two characters a byte, no prefix. Inside entries, uppercase is not canonical. |
| base64 | RFC 4648 section 4 (standard alphabet, `=` padding). Canonical only: a decoder MUST reject any string that does not re-encode to itself. |
| base58 | The Bitcoin alphabet `123456789ABCDEFGHJKLMNPQRSTUVWXYZabcdefghijkmnopqrstuvwxyz`, each leading zero byte written as `1`. An **address** is base58 of exactly 32 bytes; a **signature** is base58 of exactly 64 bytes. Canonical only, as for base64. |
| decimal | ASCII digits, no sign, no leading zeros (`0` is `0`). In JSON, a decimal string carries an amount that may exceed 2^53 − 1 (lamports, sums of lamports). |
| integer (JSON) | A JSON number with no fraction and no exponent, between −(2^53 − 1) and 2^53 − 1. Fields that hold slots, counts or indices MUST be ≥ 0. |
| exact | Where this document computes with integers (thresholds, sums of balances over slots, the Brier numerator), the computation MUST be exact: arbitrary precision or at least 128-bit integers, never floating point. |
| slot | A Solana slot number, an integer. **Slot order is the only clock pof/1 trusts.** |
| time (`at`) | RFC 3339 in UTC with the `Z` suffix: `YYYY-MM-DDTHH:MM:SS`, an optional `.` and digits, then `Z`. Informational only: never used for ordering, sealing or scoring, so a verifier checks this pattern and nothing more (no calendar or leap-second validation). |
| finalized | Solana's `finalized` commitment. Every chain read in pof/1 uses it. |

## 3. Roles and trust

| Role | Does |
|---|---|
| **Producer** | Makes forecasts (claims) and writes them, with rules, outcomes and coverage, into a log. Example: an AI research agent. |
| **Log** | The ordered, append-only list of leaves under one **origin** (5.5), its checkpoints and its published files. Operated by the producer, who holds its anchor key. |
| **Anchor** | A Solana transaction, signed by the log's anchor key, whose memo states a checkpoint (6). Also, loosely, the anchor key itself. A daily OpenTimestamps stamp is a second, optional anchor (6.6). |
| **Verifier** | A program that checks a log from public data and computes its record (9, 10). |
| **Auditor** | A person or service that runs verifiers continuously, and archives a log's files and evidence packages (9.5). |

**The producer is the adversary.** pof/1 assumes the producer may try to hide forecasts, anchor two versions of
history, backdate, change rules after the fact, misreport or trade against outcomes, or choose an easy population.
Its guarantees rest on the assumptions of 12.3: SHA-256 and Ed25519; Solana's finality; for every read, at least one
endpoint that returns complete and correct finalized data, checked against the others; pins obtained before the
period being judged (6.3); reachable files; and methods that decode the programs correctly. Section 12 lists what each
threat costs, what remains, and what pof/1 does not claim.

## 4. Entries

### 4.1 Canonical JSON

An entry is a JSON object in this profile of RFC 8785 (JCS):

1. UTF-8 without a byte order mark (a leading byte order mark is `not_json`).
2. The top level is an object. Object member names are unique.
3. Numbers are integers (section 2), written with the ASCII digits `0`–`9` only. No fraction, no exponent, no `NaN`
   or infinities. `-0` is written `0`.
4. Strings are valid Unicode: no unpaired surrogate code points.
5. No member name, at any depth, is an **array index**: a name of ASCII digits without a leading zero (or `0`) whose
   value is below 2^32 − 1. (JavaScript objects order such names numerically before all others, which no sort can
   undo; banning them keeps ordinary JSON libraries close to canonical output.)
6. Nesting is at most 64 levels deep (the top-level object is level 1).
7. Serialization is JCS's: no whitespace between tokens; names sorted by their UTF-16 code units, recursively (not
   by code points: the two orders differ for characters above U+FFFF); strings escaped exactly as follows and
   otherwise written literally (including `/`, U+007F and U+2028): `"` as `\"`, `\` as `\\`, U+0008 as `\b`, U+0009
   as `\t`, U+000A as `\n`, U+000C as `\f`, U+000D as `\r`, and every other code point below U+0020 as `\u00hh` with
   lowercase hex.

An entry's bytes MUST already be canonical. A verifier parses them under rules 1–6, serializes the result under
rule 7, and compares byte for byte; any difference is `not_canonical` and the entry is treated as malformed (4.10).
With rule 5 in force, a JavaScript implementation that sorts names by UTF-16 code units (the default
`Array.prototype.sort`), builds objects in that order and calls `JSON.stringify` produces exactly these bytes; without
rule 5 it would not, which draft 1 overlooked.

Refusal codes, and the one reported when an input has several faults: `not_utf8`; then, scanning the text, the first
of a syntax error (`not_json`) or the opening of a 65th level (`too_deep`); then `not_object`; then the first, by the
position of the offending token in the text, of `duplicate_key` (at its second occurrence), `index_name`,
`not_integer`, `integer_range` and `lone_surrogate`; then `not_canonical`. Each makes the entry malformed.

Vectors: `test-vectors/canonical.json`.

### 4.2 Leaves

Every leaf is a byte string of 1 to 65,535 bytes, its **leaf data** (a zero-length leaf is `malformed`). Its **leaf
hash** is

```
leaf_hash = H(0x00 ‖ leaf_data)
```

which is RFC 6962's leaf hash. An entry is identified by its index in the log, and its content by its leaf hash.

#### 4.2.1 pof/1 entries

```
leaf_data = "pof/1" ‖ 0x00 ‖ canonical_json(entry)
```

Leaf data that begins with `"pof/1" ‖ 0x00` MUST be a valid pof/1 entry. Otherwise it is `malformed`.

#### 4.2.2 Opaque leaves

Leaf data that does not begin with `"pof/1" ‖ 0x00` is an **opaque leaf**. It is hashed into the tree and counts
towards its size like any leaf, and it has no pof/1 meaning: it is never a rule, claim, outcome or coverage entry
and is never scored. A log MAY carry opaque leaves anywhere after index 0. Opaque leaves are subject to the privacy
rules of section 11.

One opaque format is registered for display, `mb-anchor/1` (section 15):

```
leaf_data = "mb-anchor/1" ‖ 0x00 ‖ kind ‖ 0x00 ‖ ref ‖ 0x00 ‖ content
```

where `kind` is one of `journal`, `policy`, `model`, `memo`, `proposal`, `community`, `ref` is non-empty and
contains no `0x00`, and `content` is every remaining byte (it may contain `0x00`). Split at the first two `0x00`
bytes after the prefix.

### 4.3 Fields common to entries

| Field | Type | In | Meaning |
|---|---|---|---|
| `kind` | string | all | `log`, `rule`, `claim`, `outcome` or `coverage`. |
| `slot` | integer | `claim`, `outcome`, `coverage` (REQUIRED) | The most recent slot the producer had observed (at `confirmed` or `finalized`) when it made the entry. Informational for ordering: only the seal slot (6.4) is trusted. |
| `at` | time | `claim`, `outcome`, `coverage` (REQUIRED) | The producer's clock when it made the entry. Informational. |
| `note` | string | all (OPTIONAL) | Free text for people. Never read by a verifier. Section 11 applies. |
| `attachments` | array | `claim`, `outcome`, `coverage` (OPTIONAL) | Detached files (7.2 `blobs/`): each `{"sha256": hex, "media_type": string, "bytes": integer}`. Not needed to verify anything; may be deleted later (11.3). |
| `ext` | object | all (OPTIONAL) | Producer-specific data. Verifiers MUST ignore it, and it MUST NOT change the meaning of any other field. |

`rule` and `log` entries carry no `slot` or `at`, so that the same rule has the same bytes, and the same hash, in
every log that uses it.

An entry with a field not defined for its kind (other than `ext`) is `malformed`. An entry whose `kind` is not one
of the five is reported as `unknown_kind` and otherwise ignored (13).

Identifier syntax used below:

| Name | Syntax |
|---|---|
| hash | 64 hex characters |
| rule name | `[a-z0-9][a-z0-9.-]{0,63}` |
| event | `[a-z][a-z0-9_]{0,31}`, for example `reserve_below`. A neutral description of the measured predicate is RECOMMENDED over a judgement such as `dead`. |
| label, skip reason | `[a-z0-9_-]{1,32}` |
| method | `[a-z0-9.-]+/[1-9][0-9]*`, for example `pumpfun.graduations/1` |
| population | `{"method": method, "params": object}`. Two populations are the same when their canonical JSON is identical. |
| subject | A method-defined string, for example `solana:pumpswap:pool:<address>`. Non-empty. |
| URL | An `https://` URL ending in `/` |

### 4.4 `log`: the declaration

Index 0 of every log MUST be a valid `log` entry. Later `log` entries update it (below).

| Field | Type | Req. | Meaning |
|---|---|---|---|
| `kind` | `"log"` | yes | |
| `spec` | string | yes | The document the log follows: `pof/1-draft2` for this one. A verifier implements the drafts it names and treats any other value as malformed (at index 0, `first_not_log`). |
| `origin` | string | yes | The log's identity (5.5). |
| `chain` | string | yes | `solana:` followed by the first 32 characters of the cluster's genesis hash (CAIP-2). Mainnet: `solana:5eykt4UsFv8P8NJdTREpY1vzqKqZKvdp`. Anchors and every method read this cluster. |
| `anchor_key` | address | yes | The key that signs anchors and checkpoints (6.3). |
| `max_seal_delay_slots` | integer ≥ 1 | yes | The longest the log promises an entry waits, from its `slot`, to be sealed (4.10). |
| `count_from_index` | integer ≥ 0 | yes | Claims at a lower index never count (10.1). Fixed by entry 0. |
| `urls` | array of URL | yes | Where the log's files are served (7). The first is primary. At least one. |
| `pledges` | array | yes | Populations the log promises to publish coverage for (4.8), possibly none. Each `{"population": population, "from_slot": integer, "coverage_delay_slots": integer ≥ 1}`, optionally with `"until_slot": integer`. A pledge binds every rule on its population. It does not set the denominator of a score: the verifier's audit interval does (10.4). |
| `ots` | boolean | yes | Whether the log stamps checkpoints with OpenTimestamps (6.6). |
| `name` | string | yes | A name for people. |

A later `log` entry restates every field. Within one log:

- `spec`, `origin`, `chain` and `count_from_index` MUST NOT change.
- `anchor_key` MAY change: that is a key rotation (6.5).
- `max_seal_delay_slots`, `urls`, `ots` and `name` MAY change, taking effect for entries after it.
- Every earlier pledge MUST be repeated unchanged, except that a pledge without `until_slot` MAY gain one that is
  later than this entry's seal slot (a pledge can end, never retroactively). New pledges MAY be added.

A `log` entry that breaks these rules is `malformed` and has no effect; if it is at index 0 the log fails
(`first_not_log`). A later `log` entry takes effect once it is sealed (6.4); an unsealed one has no effect yet and is
not malformed. When two pledges name the same population, the first in the latest declaration is the one that
applies.

### 4.5 `rule`: how a claim will be decided

| Field | Type | Req. | Meaning |
|---|---|---|---|
| `kind` | `"rule"` | yes | |
| `name` | rule name | yes | |
| `version` | integer ≥ 1 | yes | |
| `supersedes` | hash | when `version` > 1 | The leaf hash of version `version − 1` of this rule, at a lower index in this log. Absent when `version` is 1. |
| `text` | string | yes | The rule in plain words. Informational: the method and parameters are what decide. |
| `event` | event | yes | The event's name, for example `reserve_below`. |
| `method` | method | yes | The outcome method (8). |
| `params` | object | yes | The method's parameters. For a method the verifier knows, they MUST match the method's definition exactly (keys and ranges); otherwise the rule is `malformed`. |
| `horizon_slots` | integer ≥ 1 | yes | The window's length. |
| `start_offset_slots` | integer ≥ 1 | OPTIONAL | When present, every claim under the rule MUST have `start_slot` = (population slot of the claim's subject, 8.4) + `start_offset_slots`, so every subject is forecast at the same point in its life. RECOMMENDED for population rules. |
| `population` | population | yes | The subjects the rule forecasts. A known outcome method MAY require a particular population method. For a population method the verifier knows, `params` MUST match its definition. |
| `from_slot` | integer | yes | The first population slot the rule covers (below). |
| `select` | `"first"` or `"all"` | yes | Which claims count (10.1): the first claim per subject, or every claim. |
| `labels` | object | OPTIONAL | Label claims allowed: each label maps to `true` (it predicts the event) or `false` (it predicts no event). |

A rule is identified by its leaf hash. A log MUST NOT contain two rules with the same `name` and `version`; the
later one is `malformed`.

**Effective range.** A rule applies to the subjects whose population slot (8.4) is in its effective range
`[eff_from, eff_until)`:

- `eff_from` is `from_slot` for version 1, and `max(from_slot, seal_slot + 1)` for a later version, where
  `seal_slot` is the version's own seal slot (6.4). An unsealed rule has no effective range yet.
- `eff_until` is the `eff_from` of the sealed rule that supersedes it, or unbounded when there is none.

So a new version never changes what an earlier one covered, and two versions never apply to the same subject. A rule
whose `eff_from` is not below its `eff_until` applies to no subject. Claims about subjects outside the range are not
scored (10.1, `outside`).

### 4.6 `claim`: a forecast

| Field | Type | Req. | Meaning |
|---|---|---|---|
| `kind` | `"claim"` | yes | |
| `rule` | hash | yes | The leaf hash of a `rule` entry at a lower index in this log. |
| `subject` | subject | yes | What the claim is about. |
| `origin` | signature | yes | The transaction that brought the subject into the rule's population (8.4). |
| `event` | event | yes | MUST equal the rule's `event`. |
| `start_slot` | integer | yes | The window opens at this slot. MUST be greater than the subject's population slot. |
| `horizon_slots` | integer | yes | MUST equal the rule's `horizon_slots`. The window is `[start_slot, start_slot + horizon_slots)`. |
| `p_ppm` | integer 1 … 999,999 | at least one of these two | The probability that the event happens, in millionths. |
| `label` | label | | A key of the rule's `labels`. |
| `slot`, `at` | | yes | 4.3. |
| `producer` | object | OPTIONAL | Informational, with only these members, each optional: `agent` (string), `model` (string), `config` (hash of the producer's configuration). |
| `note`, `attachments`, `ext` | | OPTIONAL | 4.3. |

A claim says: "under rule *R*, the probability that *event* happens to *subject* in the window is `p_ppm`/10^6"
and/or "my label is `label`". A claim with neither `p_ppm` nor `label`, or that breaks a constraint above, is
`malformed`. Whether `origin` really brought `subject` into the population is checked by the population method (8.4);
if not, the claim is `malformed` (`not_member`).

### 4.7 `outcome`: the producer's resolution

| Field | Type | Req. | Meaning |
|---|---|---|---|
| `kind` | `"outcome"` | yes | |
| `claim` | integer | yes | The index of a structurally valid `claim` at a lower index. |
| `result` | `"yes"`, `"no"` or `"void"` | yes | |
| `evidence` | object | yes | Defined by the outcome method: the deciding transactions with their slots and the values read. |
| `slot`, `at` | | yes | 4.3. |
| `note`, `attachments`, `ext` | | OPTIONAL | 4.3. |

Outcome entries commit the producer to its own resolutions and let light verifiers spot-check them. **A verifier
never scores from them:** it resolves every counted claim from the chain itself (9.2 V8) and reports any difference
in the fields the method lists as `outcome_mismatch`. A second outcome for the same claim is `malformed`. An outcome
for a claim that is not counted, or still pending, is never compared. A counted claim the verifier resolves `yes`,
`no` or `void` with no outcome entry (or whose outcome entry is itself malformed by timing, 4.10) is reported as
`outcome_missing` (information only).

### 4.8 `coverage`: who in the population got claims under a rule

Coverage is stated per rule, because rules on one population forecast at different times (one at graduation, one an
hour later): a coverage entry is written once the rule's claims for its range have been logged.

| Field | Type | Req. | Meaning |
|---|---|---|---|
| `kind` | `"coverage"` | yes | |
| `rule` | hash | yes | The leaf hash of a `rule` at a lower index whose population is pledged (4.4). |
| `from_slot`, `to_slot` | integer | yes | The population-slot range `[from_slot, to_slot)`, `from_slot < to_slot`. |
| `subjects` | array | yes | Every member of the rule's population in the range, as the producer saw it (below). |
| `more` | `true` | OPTIONAL | More members of the same range follow in the next coverage entry for this rule. |
| `slot`, `at` | | yes | 4.3. `slot` MUST be at least `to_slot`. |
| `note`, `attachments`, `ext` | | OPTIONAL | 4.3. |

Each element of `subjects` is `{"subject", "origin", "slot", "claims"}` with an OPTIONAL `"skip"`:

- `subject`, `origin` (signature) and `slot` (its population slot) as the population method (8.3) gives them;
- `claims`: the indices, ascending, of every claim entry at a lower index whose `rule` is this entry's rule and
  whose `subject` is this subject, whether or not the claim turns out valid (any `pof/1` entry that parses as
  canonical JSON with `kind` `"claim"` and those two values); possibly none;
- `skip`: only when `claims` is empty, a reason such as `missed` (the producer did not see it in time), `excluded`
  (declared in advance, for example in the rule's `text`) or `error`.

Elements are sorted by `slot`, then `origin` as an ASCII string, then `subject` as an ASCII string, strictly
increasing (so without duplicates). A **run** is a coverage entry together with the entries that continue it: when an
entry has `more`, the next coverage entry for the same rule MUST have the same range, and its elements continue the
order. Entries are limited to 65,535 bytes, so a busy range, or a single slot with many members, is split this way.

**Obligations.** For each rule *R* whose population is pledged, let *O* be `[max(eff_from(R), pledge.from_slot),
min(eff_until(R), pledge.until_slot))` (4.4, 4.5). The runs for *R*, in log order, MUST tile *O* from its start
without gaps or overlaps: the first starts at *O*'s start, and each next run starts where the last one ended; a run
that breaks this, or an entry with `more` followed by a coverage entry for *R* with another range, is `coverage_gap`.
The **covered range** of *R* ends at the `to_slot` of its last complete run (a run whose last entry has no `more`). It
MUST reach `latest anchor slot − coverage_delay_slots`, capped at the end of *O* (`coverage_stale` otherwise). A rule
whose *O* is empty has no obligation.

**No late claims.** A claim under *R* about a subject logged after the coverage entry that covers it is
`coverage_claims`: the point of a coverage entry is that it closes the rule's claims for its range. (Which entry
covers a subject: the entry of the run that lists it, or the run's last entry when none does.)

### 4.9 No retraction

pof/1 has no way to withdraw or edit an entry. A wrong claim stays in the log and is scored. A producer that wants to
forecast again writes a new claim; under `select: "first"` it does not replace the first one. A changed rule is a
new version (4.5) that applies forward only. Any withdrawal right would be an option to drop losing forecasts after
seeing how they were going (RATIONALE, "No retraction").

### 4.10 Order and timing

A verifier checks these across the log (codes in 9.3):

1. Index 0 is a valid `log` entry (`first_not_log`, fatal).
2. References point backwards: a claim's rule, an outcome's claim, a coverage entry's rule and the claims it lists
   are at lower indices (`malformed` otherwise).
3. An entry's `slot` is at most its seal slot (6.4): the producer cannot have observed a slot after the entry was
   sealed (`future_slot`; the entry is `malformed`).
4. An entry's seal slot is at most its `slot` plus the `max_seal_delay_slots` in force (from the latest sealed `log`
   entry at a lower index). A breach is `seal_delay`: it is reported against the log, and it does not change how
   claims count (10.1 decides that from slots alone).

Rules 3 and 4 apply to `claim`, `outcome` and `coverage` entries that are structurally valid (4.3–4.8, references
included); an entry can be both `future_slot` and `seal_delay`. `slot` values need not increase along the log:
several processes may write entries concurrently, and nothing in pof/1 relies on their order. (Draft 1's
`slot_order` rule is withdrawn.)

A malformed entry stays in the tree (its hash is part of every later root); it simply means nothing.

## 5. The log

### 5.1 Tree

The root of a log of *n* leaves is the RFC 6962 Merkle Tree Hash of their leaf hashes:

```
MTH([])            = H("")                                  (the empty string)
MTH([h])           = h                                      (h is a leaf hash, 4.2)
MTH([h0 … h(n−1)]) = H(0x01 ‖ MTH([h0 … h(k−1)]) ‖ MTH([hk … h(n−1)]))
                     where k is the largest power of two smaller than n
```

`H(0x01 ‖ left ‖ right)` is a **node hash**. Vectors: `test-vectors/tree.json`.

### 5.2 Append-only

A log assigns each leaf the next index, starting at 0, and never removes, replaces or reorders a leaf. The tree of
size *n* is the tree of the first *n* leaves. A producer SHOULD append each entry when it makes it, in the same step
that records it, so that there is no unlogged period in which an entry can be dropped.

### 5.3 Inclusion proofs

An inclusion proof for leaf *m* in the tree of size *n* is RFC 6962's `PATH(m, D[n])`: the list of sibling hashes
from the leaf up. Verification is RFC 9162 section 2.1.3.2:

```
verify_inclusion(index, size, leaf_hash, path, root):
    if index >= size: fail
    fn = index; sn = size − 1; r = leaf_hash
    for p in path:
        if sn == 0: fail
        if fn is odd or fn == sn:
            r = H(0x01 ‖ p ‖ r)
            if fn is even:
                while fn is even and fn != 0: fn >>= 1; sn >>= 1
        else:
            r = H(0x01 ‖ r ‖ p)
        fn >>= 1; sn >>= 1
    succeed iff sn == 0 and r == root
```

`size` and `root` MUST come from the same signed checkpoint: a path can verify against a root under more than one
claimed size.

### 5.4 Consistency proofs

A consistency proof from size *m* to size *n* (0 < *m* < *n*) is RFC 6962's `PROOF(m, D[n])`. Verification is RFC
9162 section 2.1.4.2:

```
verify_consistency(m, n, root_m, root_n, proof):
    if m == 0: succeed iff proof is empty
    if m == n: succeed iff proof is empty and root_m == root_n
    if m > n or proof is empty: fail
    if m is a power of two: proof = [root_m] + proof
    fn = m − 1; sn = n − 1
    while fn is odd: fn >>= 1; sn >>= 1
    fr = sr = proof[0]
    for c in proof[1:]:
        if sn == 0: fail
        if fn is odd or fn == sn:
            fr = H(0x01 ‖ c ‖ fr); sr = H(0x01 ‖ c ‖ sr)
            if fn is even:
                while fn is even and fn != 0: fn >>= 1; sn >>= 1
        else:
            sr = H(0x01 ‖ sr ‖ c)
        fn >>= 1; sn >>= 1
    succeed iff fr == root_m and sr == root_n and sn == 0
```

A verifier that downloads every leaf (9 step V4) can instead recompute each root; the result is the same.

### 5.5 Checkpoints

The **origin** names the log. It is 1 to 255 ASCII characters from `a`–`z`, `0`–`9` and `.-_/`, beginning with a
letter or digit, and SHOULD be the schema-less URL of the log's home, for example `pump-matrioshka.metavert.io/pof`.

A **checkpoint** states the tree at one size. Its body is a C2SP `tlog-checkpoint` note text with one extension
line:

```
<origin>\n
<size, decimal>\n
<root, base64>\n
pof/1 prev <previous anchored size, decimal> <previous anchored root, base64>\n
```

The previous anchored checkpoint is defined in 6.4; for the first, it is size 0 and `H("")`.

A **signed checkpoint** is a C2SP `signed-note`: the body, an empty line, then one signature line

```
— <origin> <base64(key_id ‖ signature)>\n
```

where the dash is U+2014 followed by a space, the key name is the origin, `signature` is the 64-byte Ed25519
signature by the anchor key of the body bytes (final newline included, empty line excluded), and

```
key_id = first 4 bytes of H(origin ‖ 0x0A ‖ 0x01 ‖ anchor_public_key)
```

The matching C2SP verifier key is `<origin>+<hex(key_id)>+<base64(0x01 ‖ anchor_public_key)>`.

A producer MUST publish a signed checkpoint for every anchored size (7.2) and MAY publish signed checkpoints that it
does not anchor. Every checkpoint the anchor key signs, anchored or not, MUST be consistent with every other: two
signed checkpoints that cannot both describe one log are proof of a `fork`.

Vectors: `test-vectors/checkpoint.json`.

## 6. Anchoring

### 6.1 The memo

An anchor's memo is ASCII text:

```
pof/1 <size> <root> <prev_size> <prev_root>
```

- single spaces, nothing before or after (no newline);
- `size` and `prev_size` in decimal; `root` and `prev_root` in canonical base64 of 32 bytes;
- `size` ≥ 1 and `prev_size` < `size`; when `prev_size` is 0, `prev_root` is the base64 of `H("")`
  (`47DEQpj8HBSa+/TImW+5JCeuQeRkm5NMpJWZG3hSuFU=`);
- at most 140 bytes. (Draft 1 said 129 was the longest; that holds only for sizes below 10^14. A verifier enforces
  the 140-byte limit and MAY refuse sizes it cannot represent, which no log reaches.)

The memo is the checkpoint body (5.5) without its origin line, on one line. A verifier rebuilds the body from the
origin and the memo.

### 6.2 The anchor transaction

**Required shape.** The anchor transaction is a Solana transaction, legacy or version 0, that:

- has the anchor key as fee payer and only signer;
- has exactly one top-level instruction to the Memo program at `MemoSq4gqABAXKb96qnH8TysNcWxMyWCqXgDLGmfcHr`,
  naming no accounts, whose data is the memo's bytes;
- has otherwise only Compute Budget instructions, each `SetComputeUnitLimit` (data `0x02 ‖ u32`) or
  `SetComputeUnitPrice` (data `0x03 ‖ u64`) naming no accounts, and no address lookup tables.

**Memo programs.** Solana has three Memo programs, named here by address with the version numbers of the current SPL
Memo interface crate (`spl-memo-interface` 2.1.0): `Memo1UhkJRfHyvLMcVucJwxXeuD728EqVDDwQDxFMNo` is the legacy
**Memo v1**; `MemoSq4gqABAXKb96qnH8TysNcWxMyWCqXgDLGmfcHr` is **Memo v3**, the program anchors use (draft 1 called it
"Memo v2"); `Memo4c2pN8afCj432Lb7RMVKi9PbQnnW7ewFFaV3oAH` is **Memo v4**, a reimplementation. Memo v1 and v3 are
deployed on mainnet with loaders that cannot upgrade them; Memo v4 is deployed as an upgradeable program (all three
checked 2026-12-20). The address, not the version number, is normative.

**Recognition is broader than the shape.** A verifier treats as an anchor statement every transaction signed by the
key that has a top-level instruction to Memo v3 *or* Memo v1 whose data begins `pof/1 ` (9.2 V2), whatever its shape
and transaction version: a second history must not be able to hide in a transaction of the wrong shape. A recognized
statement that breaks the required shape is still an anchor (or a failed anchor) for the chain and the data checks,
and is *also* reported as `stray_tx`, naming the breach. Memo v4 is not an anchor program in this draft: a `pof/1 `
memo the key sends to it is not an anchor statement, so no verifier accepts a history anchored there, and a verifier
that fetches such a transaction reports it as `stray_tx` like any other transaction the key should not have signed.

Cost. The Memo v3 program's cost grows with the memo's length (simulated on mainnet and devnet on 2026-12-16: 33,388
compute units for a 90-byte memo, about 371 a byte; a limit of 30,000 fails). A producer SHOULD set a compute-unit
limit of 60,000, which covers the longest valid memo. The fee is 5,000 lamports for the signature plus limit × price
(in micro-lamports per unit) / 10^6, rounded up: 5,060 lamports at a price of 1,000. A memo creates no account and
pays no rent.

The anchor key MUST NOT sign any transaction other than anchor transactions. A verifier reports any other
transaction signed by it that it fetches (9.2 V2) as `stray_tx`.

### 6.3 The anchor key and pins

The anchor key is an Ed25519 key, used as a Solana account and as the signed-note key (5.5). It MUST be new when the
log starts (it has signed nothing before) and MUST serve only this log.

A verifier needs the key from somewhere the log's own files cannot quietly change, before the period it judges. A
producer MUST publish the key in at least two of these **pins**, and SHOULD use all three:

1. **DNS**: a TXT record at `_pof.<host>`, where `<host>` is the origin up to its first `/`, with the value
   `v=pof1; origin=<origin>; key=<address>`. One record per key in use (two during a rotation).
2. **Web**: `https://<host>/.well-known/pof.json`.
3. **Repository**: the file `logs/logs.json` in the Proof of Foresight repository, added by a commit.

Files 2 and 3, and `pof.json` in the log's own files (7.2), use one format, `pof-pins/1`:

```json
{"format": "pof-pins/1",
 "logs": [{"origin": "...", "chain": "solana:5eykt4UsFv8P8NJdTREpY1vzqKqZKvdp",
           "urls": ["https://.../"], "keys": ["<address>", "..."],
           "compromised": [{"key": "<address>", "trusted_until": {"size": 0, "root": "<base64>"}}]}]}
```

`keys` lists every anchor key the log has used or is about to use, oldest first. `compromised` is OPTIONAL (6.5).

**Dated pins.** DNS records, web files and repository commits are all controlled by people who can change them, and
none of them carries a date a stranger can check (a commit's date is whatever its author wrote). A pin is **dated**
when the exact bytes of a `pof-pins/1` document are stamped with OpenTimestamps: the proof is published beside the
document with `.ots` appended to its name (`https://<host>/.well-known/pof.json.ots`, `logs/logs.json.ots`). A
producer MUST publish at least one dated pin naming the log's first key before its first anchor, and SHOULD stamp
every later version of its pin documents. A verifier that checks OpenTimestamps (the `independent` level) checks each
pin's proof against Bitcoin block headers, reports the earliest Bitcoin block that attests a pin that lists the log's
first key as the record's **pin date**, and reports `pin_undated` when no pin is dated. The pin date bounds when the
producer committed to this log; it says nothing about logs the producer did not pin (12.1).

**Agreement.** A verifier MUST read at least one pin and SHOULD read at least two. Pins agree when:

- every `pof-pins/1` document lists the origin with the same `chain`;
- their `keys` lists are prefixes of one another (a pin not yet updated for a rotation lists fewer keys), and so are
  their `compromised` lists; the verifier uses the longest of each;
- every DNS key is in that `keys` list (DNS records carry no order or history);
- keys given to the verifier directly (by its operator) equal that `keys` list, or form a prefix of it.

When pins disagree, or the `anchor_key` of the log's entry 0 is not the first pinned key, the verifier fails with
`pin_mismatch`. The log's own `pof.json` is not a pin (the log's files can change quietly) and is not compared. When
no `pof-pins/1` document gives a chain, the verifier uses the one its operator gives, Solana mainnet by default.

### 6.4 Sequence and cadence

Anchors form a chain:

1. **One at a time, on finalized anchors.** A producer MUST NOT send an anchor while an earlier anchor transaction
   it signed could still land or still be rolled back: it waits until that transaction is **finalized**, or until
   its blockhash has expired (the finalized block height has passed the transaction's last valid block height)
   without it landing. Chaining on a `confirmed` anchor that is later rolled back would leave a permanent
   `chain_gap`.
2. **Prev.** Each memo's `prev_size` and `prev_root` MUST be the `size` and `root` of the last anchor that is
   finalized; the first anchor of a log uses 0 and `H("")`. An anchor therefore lands in a later slot than the
   anchor it names.
3. **Growth only.** A producer anchors only when the tree has grown since the last landed anchor. If an anchor fails
   to land, the next one names the current tree (still with the last *landed* anchor as prev).
4. **Delay.** Every entry MUST be sealed within `max_seal_delay_slots` of its `slot` (4.10). A producer SHOULD
   anchor about once a minute while entries are waiting, and send nothing while none are.
5. **Data first.** Before sending the anchor for size *n*, the producer MUST publish the leaves of the first *n*
   entries and the signed checkpoint for *n* (7).

The **seal slot** of an anchor is the slot of its transaction. The seal slot of the entry at index *i* is the seal
slot of the first anchor in the verified chain (9.2 V3) whose size is greater than *i*.

### 6.5 Key rotation and compromise

**Rotation.** To change keys, the producer first adds the new key to the end of `keys` in every pin and adds a DNS
record for it, and waits until the change has propagated (at least the DNS record's TTL, and an hour): this is the
**overlap window**, during which pins list both keys and still agree (6.3). It then appends a `log` entry naming the
new key, at index *r*. The anchor that first covers *r* is signed by the old key; every anchor after it by the new
key, whose first memo's prev is the old key's last anchor. Formally, the key in force for an anchor whose memo has
`prev_size` = *p* is the `anchor_key` of the latest valid, sealed `log` entry at an index below *p* (entry 0's key
when *p* is 0), except after a declared compromise (below), when every anchor whose `prev_size` is at least
`trusted_until`'s size is under the next key in the pins' `keys`. An anchor signed by a key other than the one in
force is `wrong_key` (fatal). After the first anchor by the new key, the old key's DNS record MAY be removed; it stays
in `keys`.

Because the key in force depends on sealed `log` entries and seal slots depend on the chain, a verifier builds the
chain without the key check, derives seal slots, applies `log` entries, and then checks every anchor against the key
in force.

**Compromise.** If the anchor key may be in someone else's hands, the producer:

1. stops using it, and publishes in every pin a `compromised` element naming the key and the last checkpoint it
   vouches for (`trusted_until`, a size and root that were anchored);
2. adds a new key to `keys`, and continues the log: a `log` entry naming the new key, and an anchor signed by the
   new key whose prev is `trusted_until`.

A verifier then accepts anchors and failed anchors by the old key whose `prev_size` is below `trusted_until`'s size;
sets aside the others, and the old key's other transactions after the slot of its anchor of `trusted_until`,
reporting each as `compromised_key`; and continues the chain with the new key. The declaration itself is reported
once per key as `key_compromise_declared`. A producer could use a declaration to disown an embarrassing stretch of
its own history, so **a record with a declared compromise is never `complete`** (9.4): it is `qualified` for good,
and lists the disowned key, its `trusted_until` and the number of its transactions set aside. The old key's later
transactions stay visible on the chain to anyone who looks.

### 6.6 OpenTimestamps (second anchor)

Slots are divided into **epochs** of 216,000 slots (about a day): epoch *k* is the slots `[216,000·k,
216,000·(k+1))`. A log with `ots: true` (in the declaration in force for that checkpoint) MUST, for every epoch in
which it anchored a checkpoint, submit `H(body)` of the epoch's last anchored checkpoint body (5.5) to OpenTimestamps
calendar servers, and publish the proof at `ots/<size>.ots` (7.2), replacing it with the upgraded proof once a
Bitcoin attestation is available (usually within hours). Epochs replace draft 1's UTC days, which needed a clock pof/1
does not trust.

A verifier at the `independent` level (14) checks each proof against Bitcoin block headers. A proof is `ots_invalid`
when it does not parse, commits to another body, uses an operation other than append, prepend, reverse, hexlify and
sha256, or has a Bitcoin attestation that is not the Merkle root of the header at its height (or no header is known
for that height). A missing proof, or one with no Bitcoin attestation yet, is `ots_missing`, except that the latest
epoch with an anchor may still be pending. The stamp shows that the checkpoint existed by that Bitcoin block's time,
independent of Solana and of any RPC provider. It proves nothing about completeness; the Solana chain does that.

### 6.7 Future extension: the `enforced` level (informative)

pof/1 uses only the existing Memo program, so a fork is **detectable**, not impossible. A later version may define an
optional `enforced` level: a small on-chain program holding, for each log, its latest checkpoint (size and root) in
an account derived from the anchor key and the origin. Its one instruction, signed by the anchor key, would take a
new size, root and an RFC 9162 consistency proof, check the proof on chain (a few dozen SHA-256 hashes), and accept
the new checkpoint only if it extends the stored one. At that level verifiers would treat only checkpoints recorded
by the program as anchors and any `pof/1` memo the key signs elsewhere as a fork. Forks would then be impossible
rather than detectable, as Catena (Tomescu and Devadas, 2017) achieves on Bitcoin by spending each statement's
output in the next. Nothing in pof/1 depends on such a program, and like the rest of the protocol it would have no
token and no fee of its own.

## 7. Data availability

Every leaf covered by an anchored checkpoint MUST be downloadable by anyone, without an account, for as long as any
record from the log is presented, and SHOULD also be deposited in at least one independent archive. A checkpoint
whose leaves cannot be fetched is `unavailable` (fatal for the verifier's run). A verifier fetches leaves only up to
the largest anchored size; an unanchored tail is ignored. Leaves are not the whole of a record's evidence: outcomes
and populations come from chain history that RPC providers prune, so a producer at the `full` level also publishes
evidence packages (9.5).

### 7.1 Where

The log's `urls` (4.4) name base URLs, each ending in `/`. The first is primary; the others are mirrors on separate
infrastructure (at least one is RECOMMENDED), which SHOULD be no more than an hour behind the primary. Every URL
serves the same files.

### 7.2 Layout

Relative to each base URL `U`:

| Path | Content | Mutable |
|---|---|---|
| `checkpoint` | The latest signed checkpoint (5.5). | yes |
| `checkpoints/<size>` | The signed checkpoint for every anchored `size` (decimal). | no |
| `tile/<L>/<N>[.p/<W>]` | C2SP `tlog-tiles` hash tiles. | no |
| `tile/entries/<N>[.p/<W>]` | C2SP `tlog-tiles` entry bundles: each leaf's data with a big-endian 2-byte length before it, 256 leaves a full bundle. | no |
| `ots/<size>.ots` | OpenTimestamps proofs (6.6). | until upgraded |
| `blobs/<sha256 hex>` | Attachments (4.3). | may be deleted |
| `pof.json` | The log's pins (`pof-pins/1`, 6.3) with one element. Not a pin. | yes |
| `anchors.json` | OPTIONAL: `[{"size", "signature", "slot"}]` for each anchor. A convenience; a verifier reads the chain. | yes |
| `evidence/<size>.json` | Evidence packages (9.5) for the record as of the anchored checkpoint `size`. | no |

Tiles follow C2SP `tlog-tiles` exactly: tiles are 256 hashes wide; `<N>` is written in three-digit groups, every
group but the last prefixed with `x` (index 1234067 is `x001/x234/067`); a partial tile of width *W* (1–255) has the
suffix `.p/<W>`. The producer MUST serve the partial tiles and bundles that every anchored size needs, and MAY delete
a partial one once the full one exists; a verifier that finds a partial tile gone fetches the full one and uses its
first *W* elements. An entry bundle MUST hold exactly its width of leaves (256, or *W* for a partial one) with no
trailing bytes; otherwise its leaves are `unavailable`. A verifier that downloads every leaf does not need hash
tiles.

### 7.3 HTTP

Files are served over HTTPS to `GET` without authentication, with `Access-Control-Allow-Origin: *` so that a verifier
in a browser can read them. Content types: `text/plain; charset=utf-8` for checkpoints, `application/json` for JSON,
`application/octet-stream` otherwise. Immutable files SHOULD be cacheable for a long time; `checkpoint` for no more
than a few seconds. Entry bundles SHOULD be compressed with HTTP `gzip`.

### 7.4 Proof bundles (`pof-proof/1`)

A producer MAY hand out a self-contained receipt for one entry:

```json
{"format": "pof-proof/1", "origin": "...", "index": 3, "size": 5,
 "leaf_data": "<base64>", "inclusion": ["<base64>", "..."],
 "checkpoint": "<signed checkpoint text>", "anchor": {"signature": "<signature>", "slot": 0}}
```

Checking one (the `inclusion` level, 14): hash `leaf_data`; check the inclusion path against the size and root in
`checkpoint`'s body; check the note signature against the pinned key; read the anchor transaction (finalized) and
check that it succeeded, was signed by the pinned key, and carries the memo matching the checkpoint body. The bundle's
`size` MUST equal its checkpoint's size, and the path is verified with the checkpoint's size (5.3); any failed check
is `proof_invalid`. The result is "sealed no later than slot *s*". An earlier anchor may have sealed the entry first; only a full audit (9) gives the
exact seal slot. Vector: `test-vectors/entries.json` (`proof_bundle`).

## 8. Methods

A **method** turns chain data into a population (who should be forecast) or an outcome (what happened). Methods read
only the log's chain (4.4) over RPC, in lamports and token base units, never prices or other off-chain data. Each
method has a versioned name. This section defines how methods read the chain and what every method must provide.
Methods themselves are defined in **profiles**: `pof-pumpfun/1` (`profiles/pumpfun.md`) defines the population
`pumpfun.graduations/1` and the outcome `pumpswap.reserve-twab-below/1`.

### 8.1 Reading Solana

- RPC methods used: `getGenesisHash`, `getSlot`, `getFirstAvailableBlock`, `getSignaturesForAddress`,
  `getTransaction`, `getBlock`, `getTokenAccountBalance`, `getBalance`. Always with `"commitment": "finalized"` where the method
  takes one.
- `getTransaction(sig, {"encoding": "json", "maxSupportedTransactionVersion": 1})` (and `"encoding": "base64"` when
  checking signatures locally, 14). Version 1 transactions (SIMD-0385: a `transactionConfig` in the message and no
  address lookup tables) carry a large share of current traffic; asking for version 0 only is refused for them
  (error −32015). Every reader MUST accept legacy, version-0 and version-1 transactions.
- **Account keys** are `transaction.message.accountKeys` followed by `meta.loadedAddresses.writable` and
  `meta.loadedAddresses.readonly`, in that order (absent lists are empty). An instruction's program is the account key
  at its `programIdIndex`; its data is base58.
- **Signers** are the first `transaction.message.header.numRequiredSignatures` keys of
  `transaction.message.accountKeys`.
- **Success** means `meta.err` is null. A transaction **touches** an account when the account is among its account
  keys.
- **Token balance** of account *X* before or after a transaction: the element of `meta.preTokenBalances` or
  `meta.postTokenBalances` whose `accountIndex` is *X*'s index in the account keys; its `uiTokenAmount.amount`
  (a decimal string) is the balance in base units. When the list is present but has no element for *X*, and
  `meta.preBalances` (before) or `meta.postBalances` (after) gives *X* exactly 0 lamports at that index, *X* does not
  exist at that point (it is not yet created, or the transaction closed it, which deletes an account by taking all its
  lamports): its balance is **0**. In every other case where the transaction touches *X* but has no such element, or
  `meta` or the list is missing, the balance is **unknown**, never zero: the RPC documentation allows this metadata to
  be absent, and an absent record of an account that exists is not a verified empty account. A method that needs an
  unknown balance cannot decide (`witness_gap`).
- **Current balance**: `getTokenAccountBalance(X)` at `finalized`; its `value.amount`. When that call fails (a
  closed account no longer exists, so it has no token balance to report), `getBalance(X)` at `finalized`: a `value` of
  0 lamports means *X* does not exist, and its balance is 0. Anything else is unknown.
- **Order.** Transactions are ordered by slot, and within a slot by their position in the block: the order of
  `getBlock(slot, {"transactionDetails": "signatures", "rewards": false, "maxSupportedTransactionVersion": 1})`.
- `getSignaturesForAddress(address, {"limit": 1000, "before": sig})` lists an address's transactions newest first,
  failed ones included (their `err` is not null); page with `before` until the slot you need is passed. Each item's
  `memo` field shows the transaction's top-level instructions to a Memo program as `[<length>] <text>`, several joined
  by `; `, or null. Current Agave releases (4.4.2 and 4.5.0 checked) include Memo v1, v3 and v4 (6.2) in this field.
- **History horizon.** `getFirstAvailableBlock` gives the lowest slot an endpoint still holds. An endpoint cannot be
  relied on for history below it: listings silently stop there.

### 8.2 Program-derived addresses

```
create_program_address(seeds, program) = H(seed_1 ‖ … ‖ seed_k ‖ program ‖ "ProgramDerivedAddress"),
    valid only if the 32 bytes are not on the Ed25519 curve
find_program_address(seeds, program): for bump = 255 down to 0, the first valid
    create_program_address(seeds ‖ [bump], program)
```

32 bytes *b* are **on the curve** when, with *p* = 2^255 − 19 and *d* = −121665/121666 mod *p*, *y* = (*b* read as a
little-endian integer with bit 255 cleared) mod *p*, *u* = *y*² − 1 and *v* = *d*·*y*² + 1, the value *u*·*v*^(*p*−2)
mod *p* is 0 or a square mod *p* (its (*p*−1)/2 power is 1). This matches Solana's own test.

The **associated token account** of owner *O* for mint *M* under token program *T* is
`find_program_address([O, T, M], ATokenGPvbdGVxr1b2hvZbsiqW5xWH25efTNsLJA8knL)`.

Vectors: `test-vectors/solana.json`.

### 8.3 Population methods

A population method, with its `params`, defines:

1. **The members of a transaction *T***: zero or more `{subject, origin, slot}` with `origin` *T*'s signature and
   `slot` *T*'s slot (the member's **population slot**), plus whatever the outcome methods need (for example a
   deposit). Only successful transactions have members. A transaction yields at most one member per subject: a
   second qualifying event for the same subject in one transaction is ignored (the first, in instruction order,
   counts).
2. **The members in `[a, b)`**: the members of every successful transaction whose slot is in `[a, b)`, found by a
   listing the method names, sorted by population slot, then `origin` (ASCII), then `subject` (ASCII).

A method MUST define subjects so that a subject joins the population at most once. It names the program versions and
data layouts it depends on; when those change, the method finds no members and a new method version is needed. A
verifier SHOULD report a population whose member count over a long interval falls to zero, since the cause may be a
layout change rather than a quiet market (12.1).

### 8.4 Membership

A claim under rule *R* is about a member when the members of its `origin` transaction, under *R*'s population method
and params, include one whose subject is the claim's `subject`. That member's population slot is the claim's
**population slot**. Otherwise the claim is `malformed` (`not_member`). Its `start_slot` MUST be greater than the
population slot and, when *R* has `start_offset_slots`, equal to the population slot plus it (`malformed`
otherwise). Every structurally valid claim under a rule whose population method the verifier knows gets this check,
even one already malformed by timing. Under an unknown population method no membership check is possible: such
claims are not filtered by interval (10.1) and are `unresolvable` (`unknown_method`) if they reach resolution.

### 8.5 Outcome methods

An outcome method, with its `params`, resolves a claim about a member to `yes`, `no` or `void`, or finds that it
cannot decide (the claim is then `unresolvable`, with the reason as an entry-level code such as `witness_gap`). It
defines the producer's `evidence` (4.7) and which of its fields a verifier compares. It may require a particular
population method. A claim can be resolved once the verifier's finalized slot is at least the window's end.

### 8.6 Adding methods

New methods are added by profiles, each with a new name or a new version number, never by changing an existing one. A
verifier states the profiles it implements; one that does not know a rule's method reports its counted claims as
`unresolvable` (`unknown_method`). Methods MUST be deterministic functions of finalized chain data and the entry's
fields, MUST use exact integer arithmetic (2), and MUST NOT read any off-chain source.

## 9. Verification

### 9.1 Inputs

- The origin and pins (6.3).
- One or more Solana RPC endpoints for the log's chain. At least two operated independently is RECOMMENDED, and
  REQUIRED at the `independent` level. Endpoints that keep full history (an archive) are needed for any record older
  than a few days.
- The **audit interval** `[from_slot, to_slot)`: the population slots the record is about. Every score is computed
  only over subjects in it, and the denominator is every member of the population the chain shows in it, whether or
  not the producer published coverage for it. A reader comparing records, or checking a pre-registered study, gives
  the study's interval. When none is given, the verifier uses `from_slot` = the smallest `from_slot` of the log's
  valid rules and `to_slot` = the verifier's finalized slot minus the largest `coverage_delay_slots` of the pledges in
  the latest sealed declaration (0 when there are none), and not below `from_slot`. The record states the interval.
- At the `independent` level, a Bitcoin block header source (6.3, 6.6).

A verifier MUST NOT use the producer's own API for anything a step below reads from the chain.

### 9.2 Algorithm

**V1. Pins and chain.** Read the pins; check they agree (`pin_mismatch`, fatal). Call `getGenesisHash` on every RPC
endpoint and check it begins with the 32 characters after `solana:` in the pinned `chain` (`wrong_chain`, fatal). A
verifier MUST label any result for a chain other than mainnet as a test result. The verifier's **finalized slot** is
the lowest `getSlot` (finalized) among the endpoints; it reads nothing after it. It reads each endpoint's history
horizon, `getFirstAvailableBlock`. At the `independent` level without two endpoints or a Bitcoin header source, the
verifier checks at the `record` level and says so.

**V2. Every anchor statement the key signed.** For each pinned key, page `getSignaturesForAddress(key)` to the end on
every endpoint, and take the union of the listings. Anyone can send transactions that merely mention the key, so the
verifier fetches (`getTransaction`):

- every listed transaction whose listing `memo` field contains `] pof/1 ` (a memo whose text begins `pof/1 `, 8.1):
  only these can be anchor statements;
- the other listed transactions only when there are at most 1,000 of them over all pinned keys; otherwise it
  fetches none of them and says so (it then cannot report stray transactions among them).

It keeps the fetched transactions the key signed (8.1) and classifies each:

- **anchor**: succeeded, and has a top-level instruction to Memo v3 or Memo v1 whose data begins `pof/1 ` (6.2);
- **failed anchor**: as above, but failed (it seals nothing, but it is still a statement signed by the key);
- **stray**: anything else (`stray_tx`).

Every `pof/1 ` memo MUST parse (6.1); one that does not, or a transaction with two such memos, is `bad_memo`
(fatal). An anchor or failed anchor that breaks the required shape of 6.2 is also `stray_tx`. A transaction is
`rpc_disagree` once for each endpoint that did not list it although its history horizon is at or below the
transaction's slot; a listed transaction no endpoint returns is `rpc_disagree` too. Keys declared compromised are
handled as in 6.5.

At the `independent` level, each anchor and failed anchor is then fetched from every endpoint that listed it with
`"encoding": "base64"` and checked locally: the wire transaction parses (legacy or version 0); its first signature is
the transaction's; its account keys are the JSON form's; the key is among its signers and its Ed25519 signature over
the message verifies; it carries the same `pof/1 ` memo; `getTransaction` gives the same slot; and the signature is
in that slot's `getBlock`. Each failing (anchor, endpoint) pair is `rpc_disagree` (the first failing check), and the
anchor is set aside unless some endpoint passes every check. An anchor whose wire transaction is of a version the
verifier cannot parse (version 1: draft 2 does not define its wire format) is not checked locally; it is kept when
every endpoint listed it, and otherwise set aside with `rpc_disagree`.

**V3. The chain of anchors.** Order the anchors by slot, then by block order (8.1; signature order when no endpoint
returns the block). Then:

- an anchor whose memo is identical to an earlier anchor's is a `duplicate` (warning); it is dropped, and the
  earlier one's slot stands;
- an anchor with the same prev as an earlier anchor, but a different size or root, is a `fork` (fatal);
- the first anchor MUST have `prev_size` 0, and each later one MUST name the one before it as prev and land in a
  later slot than it (6.4); any other break is a `chain_gap` (error: an endpoint hid an anchor, which a second
  endpoint may reveal, or the producer mis-linked or did not wait for finalization), and the chain continues from
  the anchor after the gap.

Sizes then increase strictly along the chain (6.1). The key check (`wrong_key`, fatal) comes after V5 (6.5).

**V4. The data.** Fetch every leaf up to the largest anchored size from the log's URLs (entry bundles, 7.2), compute
the leaf hashes, and check that `MTH` of the first *n* equals the root of every anchor of size *n* (`root_mismatch`,
fatal). Leaves that cannot be fetched are `unavailable` (fatal; the verifier stops at once). For every anchored size,
fetch `checkpoints/<size>`, check that its body equals the body rebuilt from the origin and the memo, and (at the
`independent` level) check its signature (`bad_note`, error). The other checkpoints the key signed are checked
against the leaves where their size is covered, unless their size and root are those of a successful anchor (which
is checked as that anchor): each anchor's memo prev, each failed anchor's memo (its size and root, then its prev),
and the published `checkpoint` file when its signature verifies under a pinned key. A mismatch is `fork` (fatal).

**V5. The entries.** Classify each leaf (4.2), parse `pof/1` entries (4.1) and check each against its kind
(4.4–4.8), in index order, applying sealed `log` entries as they come (updates, rotations, pledges). Entry 0 MUST be
a valid `log` entry whose `origin` and `chain` match the pins (`first_not_log`, `pin_mismatch`; both fatal, and the
verifier stops).

**V6. Seal slots and keys.** Give each entry its seal slot (6.4), check timing (4.10), and check every anchor against
the key in force (6.5, `wrong_key`).

**V7. Rules and references.** Check that every claim's rule exists earlier and matches it (4.6), every outcome's
claim, and every coverage entry's rule and listed claims (4.7, 4.8). Compute each rule's effective range (4.5).

**V8. Claims and outcomes.** For every structurally valid claim, check membership (8.4) when its rule's population
method is known, and give each claim its status (10.1). Resolve every claim that reaches the resolution step with its
rule's outcome method, on **every endpoint whose history horizon is at or below the claim's population slot**, and
compare the results: any difference in result or evidence is `rpc_disagree` (with the claim's index) and the claim
is `unresolvable`; a `witness_gap` on every such endpoint is `witness_gap`. Then compare the agreed resolution with the
producer's outcome entry (4.7).

**V9. Populations and coverage.** For each population (by canonical JSON) of a rule with a known population method,
enumerate its members (8.3) over the range that spans the audit interval and every coverage entry for its rules, on
every endpoint whose history horizon is at or below the range's start. The members are the union; each member an
endpoint did not list is `rpc_disagree`. Then, for each rule whose population is pledged, check its coverage entries
(4.8): tiling (`coverage_gap`), freshness (`coverage_stale`); each run against the members in its range (a member not
listed is `coverage_missed`; a listed subject that is not a member there is `coverage_phantom`; members are matched
by subject, origin and population slot); each listed subject's `claims` (`coverage_claims`); and every claim under
the rule about a subject in a covered range that comes after the entry that covers it (`coverage_claims`, at the
claim's index). Finally compute the ladder of every rule (10.4).

**V10. Second anchors and pin dates.** At the `independent` level, check the OpenTimestamps proofs (6.6) and the pin
proofs (6.3).

**V11. The record.** Check privacy (11.4); report `history_horizon` for every endpoint whose history horizon is above
the lowest slot the run read history from (the earliest transaction listed for a pinned key, and the start of every
enumerated range); compute the record (10) with its assurance state (9.4), every violation, the verifier's level
(14), the profiles it implements, the endpoints used and the finalized slot.

**What runs after a fatal violation.** V1 fatal: stop. V2 and V3 always run. V4 runs (`unavailable` stops it at once).
After V4, any fatal violation stops the run: the published data is not the anchored data, and entry checks would be
noise. V5 with `first_not_log` or `pin_mismatch` stops. After V7, any fatal violation stops. The `audit` level stops
after V7. A `failed` record has no rule records.

### 9.3 Violation codes

"Qualifies" marks the codes that keep a record from being `complete` (9.4).

| Code | Severity | Qualifies | Meaning |
|---|---|---|---|
| `pin_mismatch` | fatal | | Pins disagree, or entry 0 does not match them. |
| `wrong_chain` | fatal | | An endpoint serves a different cluster. |
| `bad_memo` | fatal | | A `pof/1` memo signed by the key does not parse, or a transaction carries two. |
| `fork` | fatal | | Two checkpoints signed by the key cannot both describe one log. |
| `wrong_key` | fatal | | An anchor signed by a key not in force (6.5). |
| `root_mismatch` | fatal | | The published leaves do not give an anchored root. |
| `unavailable` | fatal | | Leaves of an anchored checkpoint cannot be fetched. |
| `first_not_log` | fatal | | Entry 0 is not a valid `log` entry of this draft. |
| `proof_invalid` | fatal | | A `pof-proof/1` bundle does not verify (the `inclusion` level). |
| `chain_gap` | error | yes | An anchor's prev is not the anchor before it, or lands in the same slot. |
| `bad_note` | error | yes | A signed checkpoint is missing, differs from the memo, or its signature fails. |
| `rpc_disagree` | error | yes | Endpoints returned different transactions, members or outcomes, or an anchor failed a local check. |
| `stray_tx` | error | yes | The key signed something other than a well-shaped anchor. |
| `seal_delay` | error | yes | An entry was sealed later than `max_seal_delay_slots` allows. |
| `coverage_gap` | error | yes | A rule's coverage entries skip or overlap slots. |
| `coverage_stale` | error | yes | A rule's coverage lags the latest anchor by more than the pledge allows. |
| `coverage_missed` | error | yes | A population member on the chain is not in the coverage. |
| `coverage_phantom` | error | yes | A listed subject is not a population member. |
| `coverage_claims` | error | yes | A coverage entry's claim list is wrong, or a claim came after the coverage entry that covers it. |
| `outcome_mismatch` | error | yes | The producer's outcome differs from the chain's. |
| `compromised_key` | error | yes | A transaction by a key declared compromised, after its `trusted_until`. |
| `key_compromise_declared` | warning | yes | The log declares a key compromised (6.5). |
| `history_horizon` | warning | yes | An endpoint's history does not reach back to what the record needs. |
| `pin_undated` | warning | yes | No pin is dated by a valid OpenTimestamps proof (checked at the `independent` level). |
| `ots_missing`, `ots_invalid` | warning | yes | 6.6. |
| `duplicate` | warning | | The same memo landed twice. |
| `privacy_address` | warning | | A wallet address, or an unsalted hash of one, in a leaf (11.4). |
| `outcome_missing` | info | | A resolved counted claim has no outcome entry. |
| `witness_gap`, `unknown_method` | entry | yes | The claim named cannot be resolved; it is `unresolvable`. |
| `malformed`, `not_canonical`, `future_slot`, `not_member`, `unknown_kind` | entry | | The entry or claim named means nothing; listed in the record. |

Violations are `{"code", "severity", "index", "detail"}`, where `index` is the entry index or null; `detail` is for
people. Canonical-JSON refusals (4.1) are reported as `malformed` with the refusal code in `detail`, except
`not_canonical`. Vectors: `test-vectors/memo-chains.json`.

### 9.4 Assurance states

Every record states one of:

- **`failed`**: a fatal violation. The verifier cannot vouch for the log, and the record has no scores.
- **`qualified`**: no fatal violation, but at least one violation that qualifies (9.3): an error of any kind (a
  `chain_gap` included), a declared key compromise (for good: 6.5), an endpoint whose history does not reach, an
  undated pin, a missing or invalid OpenTimestamps proof, or a claim that could not be resolved. The record lists
  the codes in `qualified_by`; its scores stand, with those caveats.
- **`complete`**: no fatal violation and nothing that qualifies, at the level the verifier states.

A record's assurance is relative to its level and its audit interval: an `independent` check can qualify a log that a
`record` check finds `complete` (for example by an undated pin, which only the `independent` level checks).

### 9.5 Evidence packages (`pof-evidence/1`)

A record depends on chain history that RPC providers prune. An **evidence package** keeps the raw chain data a
verifier read, so that anyone can recompute the record later from the package alone:

```json
{"format": "pof-evidence/1", "origin": "...", "genesis_hash": "<base58>", "finalized_slot": 0,
 "transactions": [{"json": {"...": "a getTransaction result, encoding json"}, "base64": "<the wire transaction>"}],
 "balances": {"<account>": "<decimal amount, or null>"}}
```

`transactions` lists every transaction the verifier fetched, in chain order (slot, then position in the block), with
its wire form where the endpoint gave one; `balances` holds the current balances it read (8.1) at `finalized_slot`
(`"0"` for an account that no longer exists, null for an unknown balance).
A verifier reading a package answers `getSignaturesForAddress`, `getTransaction`, `getBlock` and
`getTokenAccountBalance` from it, as from an endpoint that holds exactly these transactions. A package is evidence of
what an endpoint said, not proof of completeness: each transaction with its wire form can be checked against its
signature, but nothing in a package shows that no transaction is missing. That still rests on the endpoints the
verifier used when it wrote the package, and on the continuity checks of the methods. A producer at the `full` level
publishes the package for its record as of each anchored checkpoint it presents, at `evidence/<size>.json` (7.2), and
SHOULD deposit it with its archive. A verifier MAY write one.

## 10. Scoring and the record

### 10.1 Which claims count

For each rule *R*, take the claims that cite *R* (every claim entry whose `rule` is *R*'s hash, valid or not), in
index order, and give each exactly one status, checking in this order:

1. `malformed`: the claim breaks a rule of 4.6 or 4.10, or fails the membership check (8.4).
2. `outside`: its population slot is outside *R*'s effective range (4.5) or outside the audit interval. (Not applied
   when *R*'s population method is unknown.)
3. `before_count`: its index is below the log's `count_from_index`.
4. `superseded`: *R*'s `select` is `"first"` and an earlier claim citing *R* about the same subject got past steps
   1–3. The first such claim is the subject's claim even if it then turns out unsealed or late: a producer cannot
   retry a late forecast.
5. `unsealed`: no anchor in the verified chain covers it yet.
6. `late`: its seal slot is not strictly below its `start_slot`. **A claim counts only if it was sealed before its
   window opened.**
7. `pending`: the verifier's finalized slot is below the window's end.
8. Resolve it (8.5, 9.2 V8): `void`, `unresolvable`, or, for `yes` and `no`, `scored`.

The **counted** claims are those that reach step 7. **Scored** claims are counted claims resolved `yes` or `no`; each
has an outcome *o* = 1 for `yes`, 0 for `no`. `void`, `unresolvable` and `pending` claims are listed and never
scored. Whether a claim counts depends only on slots fixed before its window opened (steps 5–6), not on its outcome:
the rule is **non-anticipating**. That is narrower than statistical independence: a producer's choice of which
subjects to forecast can still depend on what it knew, which is why the ladder (10.4) is shown beside every score.

The **counted-since checkpoint** is the first anchored checkpoint whose size is greater than `count_from_index`. The
record names it, so a reader sees when counting began.

Vectors: `test-vectors/scoring.json` (`counting`).

### 10.2 Probability scores

Over the scored claims of *R* that carry `p_ppm`, with *p* = `p_ppm`/10^6 and *n* claims:

| Measure | Definition |
|---|---|
| Brier score | BS = (1/*n*) Σ (*p* − *o*)². Exactly: Σ (`p_ppm` − 10^6·*o*)² / (*n*·10^12), the numerator an exact integer. Lower is better. |
| Log score | LS = (1/*n*) Σ ln(*p* if *o* = 1, else 1 − *p*). Natural log; at most 0; higher is better. |
| Base rate | ō = (1/*n*) Σ *o*, over the same claims. |
| Brier skill | 1 − BS / (ō(1 − ō)); none when ō is 0 or 1. Positive means better than always forecasting ō. |
| Log skill | 1 − LS / (ō ln ō + (1 − ō) ln(1 − ō)), with 0·ln 0 = 0; none when ō is 0 or 1. |
| Calibration | Ten bins: bin *k* = min(9, ⌊`p_ppm` / 100,000⌋). Per bin: *n*ₖ, mean *p*, and the share with *o* = 1. |
| Murphy terms | Reliability = (1/*n*) Σₖ *n*ₖ (mean *p*ₖ − freqₖ)²; resolution = (1/*n*) Σₖ *n*ₖ (freqₖ − ō)²; uncertainty = ō(1 − ō). With binned probabilities, BS ≈ reliability − resolution + uncertainty. |

The reference forecast for skill is the base rate of the very claims scored, known only afterwards. It is the
hardest constant forecast to beat. Implementations compute the floating-point measures in IEEE 754 binary64, summing
in index order; results are compared with an absolute tolerance of 10^-9.

### 10.3 Label scores

Over the scored claims of *R* that carry `label`, a label predicts *ŷ* = `labels[label]`:

TP (*ŷ* true, *o* = 1), FP (*ŷ* true, *o* = 0), TN (*ŷ* false, *o* = 0), FN (*ŷ* false, *o* = 1); accuracy =
(TP + TN)/*n*; Peirce skill = TP/(TP + FN) − FP/(FP + TN), none when a denominator is 0.

### 10.4 The coverage ladder

For each rule *R* whose population method the verifier knows, over the audit interval *I*, with the members from the
verifier's own enumeration (V9):

| Rung | Members of *R*'s population … |
|---|---|
| `population` | whose population slot is in *I*: the denominator, the same for every rule on this population. |
| `eligible` | … and in *R*'s effective range (4.5). |
| `listed` | … eligible, and listed in a coverage entry for *R*. |
| `claimed` | … eligible, with a claim under *R* that is not `malformed`. |
| `counted` | … eligible, with a counted claim under *R* (10.1). |
| `resolved` | … eligible, whose counted claim resolved `yes`, `no` or `void`. |
| `scored` | … eligible, whose counted claim is `scored`. |

and `rate` = `scored` / `eligible`, null when `eligible` is 0 (an interval with no members is not an interval with
no data: that is `history_horizon`). The scores of 10.2 and 10.3 are over exactly the `scored` rung's claims, since
claims outside *I* or *R*'s range are `outside`. **A record MUST show the ladder wherever it shows a score**, and MUST
show together all the rules on one population, so that the best of several sibling rules cannot be shown alone (a
reader sees how many rules forecast the same population). Pledges do not change the ladder; they bind the producer
to publish coverage entries (4.8).

### 10.5 The record (`pof-record/1`)

```json
{"format": "pof-record/1", "spec": "pof/1-draft2", "origin": "...", "level": "record",
 "profiles": ["pof-pumpfun/1"], "finalized_slot": 0, "endpoints": 2,
 "assurance": "complete", "qualified_by": [],
 "interval": {"from_slot": 0, "to_slot": 0},
 "checkpoint": {"size": 0, "root": "<base64>", "slot": 0, "signature": "..."},
 "counted_since": {"size": 0, "root": "<base64>", "slot": 0, "signature": "..."},
 "pin_date": {"bitcoin_height": 0},
 "compromised": [{"key": "<address>", "trusted_until": {"size": 0, "root": "<base64>"}, "set_aside": 0}],
 "populations": [{"population": {"method": "...", "params": {}}, "members": 0, "rules": ["<hash>"]}],
 "rules": [{
   "rule": "<hash>", "name": "...", "version": 1, "event": "...", "method": "...",
   "effective": {"from_slot": 0, "until_slot": null},
   "claims": {"total": 0, "malformed": 0, "outside": 0, "before_count": 0, "superseded": 0, "unsealed": 0,
              "late": 0, "pending": 0, "void": 0, "unresolvable": 0, "scored": 0},
   "p": {"n": 0, "yes": 0, "brier": 0.0, "log": 0.0, "base_rate": 0.0, "brier_skill": null, "log_skill": null,
         "bins": [{"lo_ppm": 0, "hi_ppm": 100000, "n": 0, "mean_p": null, "freq": null}],
         "reliability": 0.0, "resolution": 0.0, "uncertainty": 0.0},
   "labels": {"n": 0, "tp": 0, "fp": 0, "tn": 0, "fn": 0, "accuracy": 0.0, "peirce": null},
   "coverage": {"population": 0, "eligible": 0, "listed": 0, "claimed": 0, "counted": 0, "resolved": 0,
                "scored": 0, "rate": 0.0}}],
 "violations": [{"code": "...", "severity": "...", "index": 0, "detail": "..."}]}
```

`checkpoint` is the latest anchored checkpoint the record covers. `interval` is null when the log has no rules.
`pin_date` is null unless a dated pin was checked. `effective` is null for a rule not yet sealed. `p` and `labels`
are null when no scored claim carries them; `coverage` is null when the rule's population method is unknown.
`populations` lists each population of a rule with a known method, with its `members` in the interval and its rules
in index order. Fields compare as in 10.2; integer fields exactly.

## 11. Privacy

### 11.1 No wallet addresses

Entries, opaque leaves, attachments and free text MUST NOT contain the address of a person's wallet (a trader's, a
holder's, a user's of the producer's service, or a coin creator's) in any form: plain, hashed, salted, encrypted or
abbreviated. Addresses of programs, mints, pools, pool vaults, other program-derived accounts and the anchor key MAY
appear. Transaction signatures MAY appear (they are needed as evidence), but a producer MUST NOT characterize the
signer of a cited transaction (for example "scammer").

### 11.2 What this protects, and what it does not

pof/1 practises data minimization: the log holds no wallet address and nothing derived from one, so the log adds no
link between a person and a forecast that the chain does not already hold. It does **not** make anyone unlinkable.
Every subject names a pool, and the chain links each pool to its coin and to the wallet that created the coin, for
anyone who looks; whether such an address relates to an identifiable person depends on context. Everything anchored
is public for good, and pof/1 has no erasure.

Draft 1 carried creators as salted commitments and claimed that deleting a salt erased the link. That was wrong: the
commitments sat next to pool addresses whose creators anyone can read on the chain, and one salt per creator made
every record about a creator linkable to every other. Draft 2 removes them. A method that needs a creator (for example
"creators with an earlier pool") MUST derive it from the chain itself, and verifiers recompute it there; statistics
about creators are not part of a record.

### 11.3 Free text and attachments

`note` fields, `ext`, opaque leaves and attachments are public for good once anchored (except blobs, 4.3). A producer
MUST screen them for addresses (any base58 string of 32 bytes that is not a program, mint, pool, vault or other
program-derived account) and for personal data before logging them. Blobs MAY be deleted later, for example on a
legal request; only their hash stays in the log, though copies already taken by readers and mirrors may remain.
Verifiers report a missing blob as information.

### 11.4 What a verifier checks

At the `record` level and above, a verifier reports `privacy_address` (warning, with the entry index) for:

- a token in a `note`, `ext`, `producer`, `attachments` or an opaque leaf that is the canonical base58 encoding of
  32 bytes (a run of 32–44 letters and digits, all in the base58 alphabet, bounded by characters that are not ASCII
  letters or digits), and is not a known program, a pinned key, an address named in the log's rules and pledges, a
  subject's address, or a pool, mint, pool authority or vault of a population member the verifier read; or
- a token of exactly 64 lowercase hexadecimal characters (bounded the same way) that equals SHA-256 of the 32 bytes of
  an address in a transaction the verifier read (an unsalted hash anyone can reverse by lookup).

These checks find only what the verifier can recognize; they cannot prove a log free of personal data.

## 12. Security considerations and limits

| Threat | What pof/1 does | What remains |
|---|---|---|
| **Omission** (logging only the forecasts that went well) | Every claim is a leaf before it can count, and only sealed claims count. The verifier enumerates the population over the audit interval from the chain, and the ladder beside every score shows how many members got a counted, resolved and scored claim. Coverage entries per rule close each rule's claims for a range. `select: "first"` stops repeated attempts. | The ladder discloses omission; it does not undo it. A score over 95% of a population is still a score over a selected 95%. |
| **Many rules** (running sibling rules on one population and showing the best) | Every rule on a population is shown together, with one denominator (10.4). | A reader must look at the siblings. |
| **Second root** (anchoring two histories and showing the winner) | Verifiers list every anchor statement the key signed (V2), across endpoints; the prev chain and consistency make two histories a `fork`; unpublished leaves are `unavailable`. | A second key: pins (6.3) fix which key is the log's. A statement every endpoint hides. |
| **Backdating** | Only the seal slot from the chain counts; a claim counts only if sealed strictly before its window opened. `slot` and `at` are never trusted for scoring. | None for scoring, under Solana's finality. |
| **Editing before sealing** (changing a claim between making it and sealing it) | pof/1 accepts the version present when sealed, and bounds the delay (`seal_delay`). A claim dropped before sealing shows on the ladder as a member without a counted claim. `start_offset_slots` gives every subject the same information budget. | Editing before the seal is not detected; it is made harmless to counting, since only a claim sealed before its window counts. |
| **Rule swap** (changing what counts as a hit after seeing outcomes) | Claims cite their rule by hash, the rule precedes them in the log, and versions have effective ranges that never overlap (4.5). | None for the rule's bytes. |
| **Outcome tampering** (misreporting what happened) | Verifiers resolve every claim from finalized chain data and never score from the producer's outcomes; with several endpoints, every one must agree. | Faulty or lying RPC (below). |
| **Outcome manipulation** (trading to move the measured predicate) | The profile's predicate averages the reserve over a span (an hour recommended), so one-slot trades barely move it. | Sustained manipulation over the whole span, by anyone, the producer included. |
| **Easy population** | Populations are chain-defined; `void_if_met_at_start` voids claims whose predicate already held. | The choice of population and stage is the producer's; readers see it. |
| **Many logs, show the best** (Sybil) | Pins are dated (6.3), so a reader can weigh only records after the pin date. | Not prevented: nothing shows that a producer ran no other logs, keys or models. pof/1 has no Sybil resistance. |
| **Key compromise** | Rotation and compromise procedures (6.5); anchors by the old key after `trusted_until` are set aside and reported; a record with a declaration is never `complete`. | An attacker holding the key can anchor false checkpoints until the producer notices; a producer can abuse a declaration to disown a stretch of history, which the record then shows. |
| **RPC lying** | Several independent endpoints, with agreement required for the anchor listing, the population and every outcome; history horizons checked; finalized reads; at the `independent` level, each anchor's Ed25519 signature checked locally and its slot confirmed by every endpoint. Balance continuity (the profile) exposes some hidden vault transactions. | All endpoints colluding, or all wrong the same way. A signature authenticates a transaction, not an endpoint's execution metadata (balances, logs, errors). Continuity is a consistency check, not proof that no transaction is missing. |
| **Withholding data** | `unavailable` is fatal; mirrors, archives and evidence packages. | A failed fetch cannot tell withholding from an outage. A producer that stops serving its files loses its record. |
| **Chain reorganization** | Finalized commitment only, for verifiers and for the producer's chaining (6.4). | Solana's finality is an assumption, not something pof/1 checks. |
| **Cross-protocol signatures** | The anchor key signs only anchor transactions and checkpoint notes, and its signer MUST refuse anything else (12.2). | None while the signer refuses anything else. |
| **Hostile files** (huge or deep entries crashing verifiers) | Leaves are at most 65,535 bytes; parsing is strict and refuses nesting deeper than 64. | |
| **Anchor-key spam** (transactions that mention the key, to load verifiers) | V2 fetches only listings with a `pof/1 ` memo, and the rest only up to 1,000. | Spam carrying `pof/1 ` memos still costs a fetch each; its sender pays a fee each. |
| **Reflexivity** (a published forecast moving a thin market) | Out of scope. Leaves are public before their anchor (6.4), so pof/1 has no hidden-claim mode. | Deferred publication is a candidate extension (13). |
| **Personal data** | No wallet address in any form (11). | The chain itself links pools to creators. |

### 12.1 Limits

- **Forecasts never logged.** pof/1 checks the anchored log. It cannot see forecasts a producer made and never
  wrote, in this log or elsewhere; appending each forecast when it is made (5.2) is an obligation no verifier can
  check. What it can show is the population side: every member without a counted claim is on the ladder.
- **Other logs, keys and models.** Dated pins identify a log and bound when it was committed to; they do not show
  that it was the only one. An evaluator who wants that must register the admissible producers and logs in advance.
- **No Sybil resistance.** Anyone can create keys and logs at the cost of Solana fees.
- **The population is a decoder.** A population method is a program over chain data. Verifiers running the same
  method are not independent evidence that it matches every real event of that kind (8.3).
- **The outcome is a predicate.** A method measures what it defines (the profile's is a reserve average), not fraud,
  survival or loss.
- **Prevention.** Forks are detected, not prevented: v1 has no program on chain. Catena (Tomescu and Devadas, 2017)
  prevents equivocation on Bitcoin by making each statement spend the previous one's output, so a fork is a double
  spend, and lets SPV light clients check a log from block headers. Solana has no equivalent of SPV light clients
  today, so a pof/1 verifier reads full transactions from RPC endpoints either way; prevention on Solana would take a
  program, the `enforced` level of 6.7. v1 stays free of contracts and tokens.

### 12.2 Choices kept

- **One key** signs anchor transactions (as the fee payer) and checkpoint notes. A signed note begins with the
  origin's first character, an ASCII letter or digit, and a Solana message with one signature begins with byte 1 (or
  0x80 for a versioned message), so no valid input to one is a valid input to the other while the signer refuses
  anything else. (A legacy message with 48 or more required signatures would begin with an ASCII digit; anchors
  have exactly one signer, and the signer refuses other shapes.) One key also means one pin.
- **The `pof/1 prev` extension line** in checkpoints. C2SP `tlog-checkpoint` marks extension lines NOT RECOMMENDED
  because log monitors cannot audit them and not every signature algorithm signs them. The first reason does not
  apply: every pof/1 verifier audits this line (it must name the previous anchored checkpoint, 6.4), and the anchor's
  memo carries the same values on chain. The second does: ML-DSA-44 checkpoint cosignatures, which C2SP
  `tlog-cosignature` recommends for new deployments and `tlog-witness` recommends for witnesses, do not sign extension
  lines (Ed25519 cosignatures do). A witness cosignature would then vouch for a checkpoint's origin, size and root but
  not for its prev line. Nothing in pof/1 relies on witnesses; cosigning is a candidate extension (13).

### 12.3 Security argument (sketch)

Assumptions:

- **A1** SHA-256 is collision resistant and Ed25519 signatures are unforgeable.
- **A2** Solana's finalized blocks are never reverted, and a finalized transaction's slot is the slot it was executed
  in.
- **A3** For every read the record relies on, at least one endpoint the verifier uses returns the complete, correct
  finalized data, and the verifier compares it with the others' (9.2): an endpoint that is wrong alone is caught as
  `rpc_disagree`; endpoints wrong in the same way are not.
- **A4** The pins the verifier reads name the producer's real keys and were obtained before the period judged.
- **A5** The published files are reachable when the verifier runs.
- **A6** The population and outcome methods decode the programs' current data layouts correctly.

Claims, for a record that is not `failed`:

1. **Committed-prefix integrity.** The leaves scored are the leaves under every anchored checkpoint in the verified
   chain, and no checkpoint the key signed in a statement the verifier saw contradicts them. *Argument:* V4 recomputes
   every anchored root from the leaves; under A1 no other leaves give those roots, and any signed checkpoint
   inconsistent with them is a `fork`. Under A3 every anchor statement is listed by some endpoint, so a second history
   cannot be hidden from the union.
2. **Non-anticipation.** Every counted claim was in the log, with its bytes, before its window opened. *Argument:*
   the claim's leaf is under the anchor that seals it (claim 1), whose slot is final (A2) and below `start_slot`
   (10.1 step 6).
3. **Fixed rules.** The rule deciding a counted claim is the rule whose leaf hash it cites, at a lower index, sealed
   no later than the claim. *Argument:* claim 1 and A1.
4. **Derived outcomes.** Each scored result is the outcome method's function of finalized chain data. *Argument:*
   V8 recomputes it on every endpoint holding the history and requires agreement (A3), and the method is
   deterministic (8.6) and correct for the layouts (A6).
5. **Enumerated-population coverage.** The ladder's `population` is the population method's member set over the
   audit interval. *Argument:* as for claim 4.

Not claimed: that every forecast the producer made was logged (producer-output capture), that inclusion in the
scored set is statistically independent of outcomes (only non-anticipation), that no other logs, keys or rules
exist, or that the measured predicate means more than its definition. A `qualified` record weakens these claims where
its `qualified_by` codes say.

## 13. Versioning and extension points

- **Wire tag.** `pof/1` appears in leaf data, memos and checkpoint extension lines. Any change to those bytes, to the
  tree, or to the meaning of an existing field is `pof/2`.
- **Drafts.** Until this document is final, drafts may change. Each log names the draft it follows in `spec`, and
  verifiers apply that draft's rules.
- **New entry kinds** may be added in later versions of pof/1; older verifiers report them as `unknown_kind` and skip
  them, so they MUST NOT change how existing kinds are scored.
- **Profiles and methods** (8.6), each method with its own name and version.
- **`ext`** carries producer data that never changes meaning.
- **Candidate extensions** (not in pof/1): the `enforced` level (6.7); hidden claims with reveal-or-forfeit (a claim
  committed by hash and revealed later, scored as the worst possible if never revealed); **deferred publication**, in
  which a share of claims is sealed by hash now and revealed after its window, to measure whether published
  forecasts move outcomes (a design option considered for draft 2 and not adopted); C2SP witness cosignatures on
  checkpoints; claims about events off the chain through an oracle; more than one chain; a wire format for local
  checks of version-1 anchor transactions; Memo v4 as an anchor program (6.2: it is cheaper, but upgradeable, and
  recognition would then have to cover it); a machine-readable sampling predicate in a rule (for example on the
  origin signature's hash), so that a verifier can compute a sampled rule's ladder over the sample rather than over
  the population, where an exclusion declared in `text` (4.8) leaves it.

## 14. Conformance

**Producers.**

| Level | Requires |
|---|---|
| `anchored` | 4.1–4.4, 4.10, 5, 6.1–6.5 (a dated pin included), 7, 11. A log anyone can audit. |
| `forecast` | `anchored`, plus rules, claims, outcomes and coverage (4.5–4.9) with at least one pledge, and methods from a profile. |
| `full` | `forecast`, plus OpenTimestamps (6.6), at least one mirror, an independent archive, and evidence packages (9.5). |
| `enforced` | Reserved (6.7). |

**Verifiers.** Every verifier states its level and the profiles it implements in every result.

| Level | Requires |
|---|---|
| `inclusion` | Checks a `pof-proof/1` (7.4). |
| `audit` | V1–V7: every anchor statement the key signed, the chain of anchors, the data, entries, seal slots and keys. |
| `record` | `audit` plus V8, V9 and V11: outcomes and populations from the chain (on every endpoint given, with agreement), coverage, the ladder, the record and its assurance state. |
| `independent` | `record` plus V10 (OpenTimestamps and pin dates), at least two independent RPC endpoints, local Ed25519 checks of every anchor transaction (fetched with `"encoding": "base64"`) and signed checkpoint, and every anchor's slot confirmed by every endpoint (its `getTransaction` slot, and its signature in that slot's `getBlock`). |

A conforming implementation passes every case in `test-vectors/` that applies to its level, and the conformance
suite in `conformance/`.

## 15. Mapping from `mb-anchor/1` (informative)

`mb-anchor/1` is the format Matrioshka used before pof/1 (`crates/anchor` in its repository).

- **Leaves.** v1 computed `H(0x00 ‖ "mb-anchor/1" ‖ 0x00 ‖ kind ‖ 0x00 ‖ ref ‖ 0x00 ‖ content)`. That is exactly
  RFC 6962's leaf hash of the opaque leaf data of 4.2.2, so a v1 record placed in a pof/1 log keeps its v1 leaf hash.
- **Trees.** v1's per-batch tree (pairs level by level, an odd node promoted) gives the same root as RFC 6962's MTH
  (checked for every size from 1 to 2,000). pof/1 keeps one cumulative tree instead of one tree per batch, so a v1
  batch root is not a pof/1 checkpoint.
- **Memos and proofs.** v1's memo `mb-anchor/1 <hex root> <batch> <count>` and proof `mb-proof/1` have no pof/1
  equivalent; pof/1 uses the memo of 6.1 and `pof-proof/1`. No v1 batch has landed on mainnet, so there is no sealed
  v1 history to carry over.
- **Migration.** A Matrioshka log starts with its `log` entry at index 0, then MAY import the v1 records that were
  never sealed on mainnet as opaque `mb-anchor/1` leaves, in v1's order (journal by seq, then policies, models, memos
  and proposals by creation, then community screens, takes and verdicts). They are sealed by the first pof/1 anchor,
  are never claims and never count: totals start with the first anchor (10.1, `count_from_index` and the seal rule).
- **Creators.** v1 `community:verdict.<id>` leaves carry the coin creator's address in plain text. Before import,
  the producer MUST remove each such `creator` field entirely (11.1: no address in any form), and screen every other
  leaf (screens' facts, takes' text) for addresses. This changes those leaves' bytes and hashes, which is allowed
  because none of them was ever sealed on mainnet. Leaves with no address keep their v1 bytes and hash.
- **Forecasts.** v1 flags did not say what they predicted. In pof/1 each becomes a `claim` under a rule that does, for
  example the profile's recommended rule (`profiles/pumpfun.md`, 4): `pumpswap.reserve-twab-below/1` with
  `threshold_ppm` 100,000, `span_slots` 9,000, a horizon of 216,000 slots (about a day), `labels`
  `{"fail": true, "pass": false}` for the verdict, `p_ppm` from a model, and `start_offset_slots` set per stage (one
  rule for the verdict at graduation, another for the 15-minute check; horizons are per rule, and a study may shorten
  the later stages' horizons so that every stage ends at one endpoint, profile 4). The verdict's facts MAY stay in an opaque
  leaf or an attachment, with no creator address.
- **Fixed v1 gaps.** pof/1 replaces NUL-separated fields with canonical JSON; ties inclusion proofs to index and size
  (RFC 9162); reads `finalized`; names its chain; anchors one public history with prev links; publishes every leaf;
  and pins the key outside the log.

## Appendix A. Constants

| Name | Value |
|---|---|
| Solana mainnet `chain` | `solana:5eykt4UsFv8P8NJdTREpY1vzqKqZKvdp` (genesis hash `5eykt4UsFv8P8NJdTREpY1vzqKqZKvdpKuc147dw2N9d`) |
| Memo v3 (anchors) | `MemoSq4gqABAXKb96qnH8TysNcWxMyWCqXgDLGmfcHr` (called Memo v2 in draft 1) |
| Memo v1 (legacy; recognized, 6.2) | `Memo1UhkJRfHyvLMcVucJwxXeuD728EqVDDwQDxFMNo` |
| Memo v4 (not an anchor program) | `Memo4c2pN8afCj432Lb7RMVKi9PbQnnW7ewFFaV3oAH` |
| Compute Budget program | `ComputeBudget111111111111111111111111111111` (`SetComputeUnitLimit` data `0x02 ‖ u32 LE`; `SetComputeUnitPrice` data `0x03 ‖ u64 LE`) |
| Token program | `TokenkegQfeZyiNwAJbNbGKPFXCWuBvf9Ss623VQ5DA` |
| Associated token account program | `ATokenGPvbdGVxr1b2hvZbsiqW5xWH25efTNsLJA8knL` |
| Wrapped SOL mint | `So11111111111111111111111111111111111111112` |
| pump.fun program (profile) | `6EF8rrecthR5Dkzon8Nwu78hRvfCKubJ14M5uBEwF6P` |
| PumpSwap program (profile) | `pAMMBay6oceH9fJKBRHGP5D4bD4sWpmSwMn52FMfXEA` |
| pump.fun migration index account (profile) | `39azUYFWPz3VHgKCf3VChUwbpURdCHRxjWVowf5jUJjg` |
| Empty tree root `H("")` | base64 `47DEQpj8HBSa+/TImW+5JCeuQeRkm5NMpJWZG3hSuFU=` |
| OpenTimestamps epoch | 216,000 slots (6.6) |
| Stray-check budget | 1,000 listed transactions without a `pof/1 ` memo (9.2 V2) |
| Nesting limit | 64 levels (4.1) |
| Slots | about 400 ms each; 216,000 slots is about 24 hours, 9,000 about an hour, 150 about a minute |

## Appendix B. References

- RFC 2119, RFC 8174: requirement keywords.
- RFC 4648: base64. RFC 3339: times. RFC 8785: JSON Canonicalization Scheme (JCS).
- RFC 6962: Certificate Transparency (Merkle Tree Hash, `PATH`, `PROOF`). RFC 9162: Certificate Transparency 2.0
  (inclusion and consistency verification, sections 2.1.3.2 and 2.1.4.2).
- RFC 8032: Ed25519.
- C2SP `tlog-checkpoint`, `signed-note`, `tlog-tiles`, `tlog-cosignature`, `tlog-witness`: https://c2sp.org/
- CAIP-2 chain identifiers; Solana namespace.
- Solana JSON-RPC: `getSignaturesForAddress`, `getTransaction`, `getBlock`, `getGenesisHash`, `getSlot`,
  `getFirstAvailableBlock`, `getTokenAccountBalance`, `getBalance`. Solana transaction format version 1: SIMD-0385.
- SPL Memo (https://github.com/solana-program/memo; `spl-memo-interface` 2.1.0 for the version numbers), Compute
  Budget, Associated Token Account programs.
- OpenTimestamps: https://opentimestamps.org/
- FIPS 180-4: SHA-256.
- Brier (1950); Murphy (1973); Gneiting and Raftery (2007), strictly proper scoring rules.
- A. Tomescu and S. Devadas, "Catena: Efficient Non-equivocation via Bitcoin", IEEE Symposium on Security and Privacy,
  2017.

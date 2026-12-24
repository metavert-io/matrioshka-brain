# Appendix A. Protocol details

This appendix condenses the [specification](spec:introduction), draft 2, and was checked against it; where they differ, the specification governs.

## Canonical entries

An entry is a JSON object in an integer-only profile of the JSON Canonicalization Scheme ([RFC 8785](https://www.rfc-editor.org/rfc/rfc8785)): object keys sorted by UTF-16 code units, no fractions or exponents, a fixed string escaping. A verifier re-serializes every entry and rejects any that is not already canonical, so one entry has one hash ([SPEC 4.1](spec:4.1)).

Draft 1 claimed that JavaScript's default key sort with `JSON.stringify` gives these bytes. That is false for member names that look like array indices, which JavaScript orders numerically, so draft 2 refuses such names and adds vectors.

A leaf's data is `"pof/1" ‖ 0x00 ‖ JCS(entry)` and its hash is RFC 6962's leaf hash, `H(0x00 ‖ leaf_data)` with *H* = SHA-256; leaves are at most 65,535 bytes.

| Kind | Purpose | Key fields |
|---|---|---|
| `log` | Index 0 declares the log; later entries update it | `origin`, `chain`, `anchor_key`, `max_seal_delay_slots`, `count_from_index`, `urls`, `pledges`, `ots` |
| `rule` | How claims will be decided | `name`, `version`, `supersedes`, `event`, `method`, `params`, `horizon_slots`, `start_offset_slots`, `population`, `from_slot`, `select`, `labels` |
| `claim` | A forecast | `rule` (hash), `subject`, `origin`, `event`, `start_slot`, `horizon_slots`, `p_ppm` and/or `label`, `slot`, `producer` |
| `outcome` | The producer's resolution | `claim` (index), `result`, `evidence` |
| `coverage` | One rule's members over a slot range and their claims | `rule`, `from_slot`, `to_slot`, `subjects`, `more` |

`slot` and `at` in claims, outcomes and coverage are the producer's word; only the seal slot is trusted. Draft 1's requirement that `slot` never decrease along the log is withdrawn, since concurrent writers may log out of order.

## Checkpoint and memo

The checkpoint body is the C2SP origin, size and base64 root, plus the line `pof/1 prev <size> <root>` naming the previous anchored checkpoint, signed as a C2SP note ([SPEC 5.5](spec:5.5)).

C2SP discourages extension lines because monitors cannot audit them and not every signature algorithm covers them ([C2SP checkpoint](https://c2sp.org/tlog-checkpoint)). Every `{{tag}}` verifier audits this one, since it must equal the previous anchor, and the memo carries it on chain regardless. Witness cosignatures by ML-DSA-44, the algorithm C2SP recommends for witnesses ([C2SP witness](https://c2sp.org/tlog-witness)), do not sign extension lines (Ed25519 cosignatures do), so cosigning `{{tag}}` checkpoints is a candidate extension.

The memo is `pof/1 <size> <root> <prev_size> <prev_root>`, at most 140 bytes ([SPEC 6.1](spec:6.1), [6.2](spec:6.2)). It is sent to the SPL Memo program at `MemoSq4gqABAXKb96qnH8TysNcWxMyWCqXgDLGmfcHr` ([SPL Memo](https://www.solana-program.com/docs/memo)), which the current Memo interface crate calls version 3, in a transaction whose only signer and fee payer is the anchor key, with otherwise only compute-budget instructions.

A `{{tag}}` memo sent to the legacy Memo v1 program is also recognized; the newer Memo v4, deployed as an upgradeable program, is not an anchor program. A verifier recognizes as an anchor statement every transaction the key signed that carries a `{{tag}}` memo, whatever its shape, so a second history cannot hide in a transaction of the wrong shape; one that breaks the required shape is also reported.

## Cost

We measured 33,388 compute units for a 90-byte memo in simulation on mainnet and devnet on 16 December 2026, about 371 a byte; a limit of 60,000 covers the longest memo. At 1,000 micro-lamports a unit, an anchor costs 5,000 lamports for the signature and 60 of priority fee. A memo creates no account and pays no rent. At one anchor a minute a log sends at most 1,440 a day, 0.0072864 SOL; it sends nothing while no entries wait.

## Sequencing

- One anchor at a time; the next only after the previous is finalized or its blockhash has expired.
- Each memo names the last finalized anchor.
- Anchor only when the tree has grown.
- Seal every entry within `max_seal_delay_slots`.
- Publish leaves and the signed checkpoint before anchoring them.

## Pins

DNS TXT at `_pof.<host>`, `/.well-known/pof.json`, and `logs/logs.json` in the protocol repository, the last two in a `pof-pins/1` format listing each log's keys oldest first and any compromise declarations ([SPEC 6.3](spec:6.3)). At least two pins, one stamped with OpenTimestamps before the first anchor. Pins agree when their key lists are prefixes of one another, which allows a rotation's overlap window.

## OpenTimestamps

For every epoch of 216,000 slots in which a log anchored, the hash of the epoch's last anchored checkpoint body is stamped ([SPEC 6.6](spec:6.6)); draft 1's UTC days needed a clock `{{tag}}` does not trust.

## Verification steps

The eleven steps of [SPEC 9.2](spec:9.2):

| Step | What the verifier does |
|---|---|
| V1 | Pins agree, every endpoint serves the pinned chain, each endpoint's history horizon. |
| V2 | Every anchor statement the key signed, from the union of the endpoints' listings, fetching only listings that show a `{{tag}}` memo (and other transactions up to a budget). |
| V3 | The chain of anchors, with forks fatal and other breaks a `chain_gap`. |
| V4 | Every leaf, every anchored root recomputed, every signed checkpoint consistent. |
| V5 to V7 | Entries, seal slots, keys in force, rules and references, effective ranges. |
| V8 | Claim statuses and outcomes, on every endpoint whose history reaches, with agreement. |
| V9 | Populations over the audit interval on every endpoint, coverage per rule, the ladder. |
| V10 | OpenTimestamps proofs and pin dates. |
| V11 | Privacy checks, history horizons, the record and its assurance state. |

## Conformance

Producers ([SPEC 14](spec:14)):

- `anchored`: a log anyone can audit, with a dated pin;
- `forecast`: rules, claims, outcomes and coverage with a pledge and a profile;
- `full`: OpenTimestamps, a mirror, an independent archive and evidence packages;
- `enforced`: reserved for the future on-chain level.

Verifiers: `inclusion`, `audit`, `record`, `independent` ([Inputs and levels](wp:verification/inputs-and-levels)).

# Anchoring

Anchoring seals the log on Solana: about once a minute, while entries are waiting, the producer sends one transaction whose memo states the log's newest checkpoint and names the one before it. This page covers the memo, the transaction, the loop that sends them, the key, where the key is pinned, and the second anchor in Bitcoin ([SPEC 6](spec:6)).

## The memo

```text
pof/1 <size> <root> <prev_size> <prev_root>
```

- single spaces, nothing before or after, no newline;
- sizes in decimal with no leading zeros; roots in canonical base64 of 32 bytes;
- `size` at least 1, and `prev_size` smaller than `size`;
- the first anchor of a log names `0` and the empty tree's root, `47DEQpj8HBSa+/TImW+5JCeuQeRkm5NMpJWZG3hSuFU=`;
- at most 140 bytes.

The memo is the checkpoint without its origin line, so a verifier rebuilds the signed checkpoint from the origin and the memo. Parsing, as every verifier must; these accept every memo in the protocol's checkpoint vectors and refuse every malformed one:

```typescript
const B64 = '[A-Za-z0-9+/]{43}='
const NUM = '0|[1-9][0-9]*'
const MEMO = new RegExp(`^pof/1 (${NUM}) (${B64}) (${NUM}) (${B64})$`)
const EMPTY_ROOT = '47DEQpj8HBSa+/TImW+5JCeuQeRkm5NMpJWZG3hSuFU='

/** An anchor's memo (SPEC 6.1). */
export const memo = (size: number, root: string, prevSize: number, prevRoot: string) => `pof/1 ${size} ${root} ${prevSize} ${prevRoot}`

/** Reads a memo, or null when it isn't a valid pof/1 memo. */
export function parseMemo(m: string): { size: number; root: string; prevSize: number; prevRoot: string } | null {
  const x = MEMO.exec(m)
  if (!x || m.length > 140) return null
  const [size, prevSize] = [Number(x[1]), Number(x[3])]
  if (!Number.isSafeInteger(size)) return null // a size no log reaches
  const canon = (b: string) => Buffer.from(b, 'base64').toString('base64') === b
  if (!canon(x[2]) || !canon(x[4]) || size < 1 || prevSize >= size || (prevSize === 0 && x[4] !== EMPTY_ROOT)) return null
  return { size, root: x[2], prevSize, prevRoot: x[4] }
}
```

```python
import base64, re

EMPTY_ROOT = "47DEQpj8HBSa+/TImW+5JCeuQeRkm5NMpJWZG3hSuFU="
MEMO = re.compile(r"pof/1 (0|[1-9][0-9]*) ([A-Za-z0-9+/]{43}=) (0|[1-9][0-9]*) ([A-Za-z0-9+/]{43}=)")


def parse_memo(m: str):
    """A pof/1 memo's (size, root, prev_size, prev_root), or None (SPEC 6.1)."""
    x = MEMO.fullmatch(m)
    if not x or len(m) > 140:
        return None
    size, root, prev_size, prev_root = int(x[1]), x[2], int(x[3]), x[4]
    canon = lambda b: base64.b64encode(base64.b64decode(b)).decode() == b
    if not (canon(root) and canon(prev_root)) or size < 1 or prev_size >= size:
        return None
    if prev_size == 0 and prev_root != EMPTY_ROOT:
        return None
    return size, root, prev_size, prev_root
```

## The transaction

The anchor is a Solana transaction, legacy or version 0, that ([SPEC 6.2](spec:6.2)):

- has the anchor key as its fee payer and only signer;
- has exactly one top-level instruction to the Memo program at `MemoSq4gqABAXKb96qnH8TysNcWxMyWCqXgDLGmfcHr`, naming no accounts, whose data is the memo;
- has otherwise only compute-budget instructions (`SetComputeUnitLimit`, `SetComputeUnitPrice`) and no address lookup tables.

**Which Memo program.** Solana has three, named here by address with the version numbers of the current Memo interface crate: `MemoSq4g…` is **Memo v3**, the one anchors use (draft 1 called it v2); `Memo1Uhk…` is the legacy **Memo v1**; `Memo4c2p…` is **Memo v4**, deployed as an upgradeable program. The address, not the number, is what counts.

**What a verifier treats as an anchor** is broader than this shape, so a second history can't hide in a transaction of the wrong shape: every transaction the key signed with a top-level instruction to Memo v3 or Memo v1 whose data begins `pof/1 `, whatever else it does and whatever its transaction version. One that breaks the shape above is still an anchor for the chain and data checks, and is also reported as `stray_tx`. A `pof/1` memo sent to Memo v4 is not an anchor statement in this draft.

With `@solana/web3.js` 1.x this builds the anchor transaction in the protocol's checkpoint vectors, byte for byte:

```typescript
import { ComputeBudgetProgram, Keypair, PublicKey, TransactionInstruction, TransactionMessage, VersionedTransaction } from '@solana/web3.js'

const MEMO_V3 = new PublicKey('MemoSq4gqABAXKb96qnH8TysNcWxMyWCqXgDLGmfcHr')

/** An anchor transaction (SPEC 6.2): compute limit, compute price, and one memo naming no accounts. */
export function anchorTx(key: Keypair, memo: string, recentBlockhash: string, microLamports = 1_000): VersionedTransaction {
  const instructions = [
    ComputeBudgetProgram.setComputeUnitLimit({ units: 60_000 }),
    ComputeBudgetProgram.setComputeUnitPrice({ microLamports }),
    new TransactionInstruction({ programId: MEMO_V3, keys: [], data: Buffer.from(memo, 'ascii') }),
  ]
  const message = new TransactionMessage({ payerKey: key.publicKey, recentBlockhash, instructions }).compileToV0Message()
  const tx = new VersionedTransaction(message)
  tx.sign([key])
  return tx
}
```

In production the key stays in its own signer process, and the signer checks every request against exactly this shape before it signs.

## What it costs

The Memo program's cost grows with the memo's length, about 371 compute units a byte (33,388 for a 90-byte memo, measured on mainnet and devnet on 16 December 2026; a limit of 30,000 fails). A limit of **60,000** covers the longest valid memo. The fee is 5,000 lamports for the signature plus the limit times the price, in millionths of a lamport per unit, rounded up:

| Compute-unit price | Fee per anchor | A day at one a minute |
|---|---|---|
| 1,000 micro-lamports | 5,060 lamports | about 0.0073 SOL |
| 10,000 micro-lamports | 5,600 lamports | about 0.0081 SOL |

A memo creates no account and pays no rent. A log sends nothing while no entries are waiting, so a quiet log costs less.

## The loop

The rules that keep a log's anchors in one line ([SPEC 6.4](spec:6.4)), as a loop that runs about once a minute:

```text
every ~60 seconds:
    if an anchor is in flight:
        wait until it is finalized, or until the finalized block height has passed
        its last valid block height without it landing           (one at a time)
    n = the log's size now
    if n == the size of the last finalized anchor: do nothing      (growth only)
    publish the leaves up to n, checkpoints/<n> and checkpoint      (data first)
    memo = pof/1 n root(n) <last finalized size> <last finalized root>   (prev)
    record the signature and last valid block height, then send
```

- **One at a time, on finalized anchors.** Never send while an earlier anchor could still land or still be rolled back. Chaining on an anchor that was only `confirmed`, and is then rolled back, would leave a permanent gap in the chain (`chain_gap`); so would an anchor that lands in the same slot as the anchor it names.
- **Prev.** Each memo names the last finalized anchor. If an anchor fails to land, the next names the current tree, still with the last *finalized* anchor as its prev. Two anchors with one prev and different roots are a fork, and fatal.
- **Growth only.** Anchor only when the log has grown.
- **Data first.** The leaves and the signed checkpoint go up before the anchor is sent, so a seal never points at data nobody can fetch.
- **Delay.** Every entry must be sealed within the declaration's `max_seal_delay_slots` of its `slot`; a breach is reported as `seal_delay`, an error against the log. It doesn't change how claims count: only the seal slot does.

An entry's **seal slot** is the slot of the first anchor in the verified chain whose size covers it. Slots, not clock times, are the only clock Proof of Foresight trusts.

## The key

- **New.** The anchor key must not have signed anything before the log starts.
- **One log.** It serves only this log.
- **Nothing else.** It signs anchor transactions and checkpoint notes, nothing more. A verifier lists everything the key signed and reports anything else as `stray_tx`. Keep it in a signer that refuses anything not shaped as an anchor or a checkpoint: then no valid input to one can pass for the other, and one key means one pin.
- **Funded modestly.** A few weeks of fees is enough; a key holding little is a small prize.

The same key signs each checkpoint as a C2SP signed note. Its key ID is the first 4 bytes of `SHA-256(origin ‖ 0x0A ‖ 0x01 ‖ public key)`, and the note's signature line is `— <origin> <base64(key ID ‖ signature)>` ([SPEC 5.5](spec:5.5)).

## Pins

Publish the key in at least two of these places, and preferably all three, before the first anchor ([SPEC 6.3](spec:6.3)). `<host>` is the origin up to its first `/`.

**1. DNS.** A TXT record at `_pof.<host>`, one per key in use (two during a rotation):

```dns
_pof.log.example.org.  300  IN  TXT  "v=pof1; origin=log.example.org/pof-test; key=FVen3X669xLzsi6N2V91DoiyzHzg1uAgqiT8jZ9nS96Z"
```

**2. The web.** `https://<host>/.well-known/pof.json`, in the `pof-pins/1` format:

```json
{
  "format": "pof-pins/1",
  "logs": [{
    "origin": "log.example.org/pof-test",
    "chain": "solana:5eykt4UsFv8P8NJdTREpY1vzqKqZKvdp",
    "urls": ["https://log.example.org/pof-test/"],
    "keys": ["FVen3X669xLzsi6N2V91DoiyzHzg1uAgqiT8jZ9nS96Z"]
  }]
}
```

**3. The list of logs.** An entry in `logs/logs.json` in the Proof of Foresight repository, in the same format, added by a commit.

`keys` lists every key the log has used or is about to use, oldest first; entry 0's `anchor_key` must be the first. The log's own `pof.json` repeats the web pin for convenience, but it is not a pin: the log's files can change quietly.

**A dated pin.** DNS records, web files and commits carry no date a stranger can check (a commit's date is whatever its author wrote). So at least one pin must be **dated** before the first anchor: stamp the pin document's exact bytes with OpenTimestamps and publish the proof beside it, with `.ots` added to the name (`/.well-known/pof.json.ots`, `logs/logs.json.ots`). Stamp each later version too.

```sh
ots stamp pof.json            # writes pof.json.ots, pending in the calendars
ots upgrade pof.json.ots      # hours later: adds the Bitcoin attestation
```

A verifier at the `independent` level checks the stamp against Bitcoin block headers and reports the earliest block that attests a pin listing the log's first key as the record's **pin date**, or `pin_undated` when no pin is dated. The pin date bounds when the producer committed to this log. It says nothing about logs a producer never pinned.

**Agreement.** Pins agree when every `pof-pins/1` document gives the same `chain`, their `keys` lists (and `compromised` lists) are prefixes of one another, and every DNS key is in the longest list. Otherwise, or when entry 0's key isn't the first pinned key, the verifier fails the log with `pin_mismatch`.

## Rotation and compromise

**Rotation.** First add the new key to the end of `keys` in every pin and add a DNS record for it, then wait for the change to spread (at least the DNS record's lifetime, and an hour). During this **overlap window** pins list both keys and still agree. Then append a `log` entry naming the new key. The anchor that first covers that entry is signed by the old key; every anchor after it by the new one, its first memo's prev being the old key's last anchor. After that the old key's DNS record may go; the key stays in `keys` ([SPEC 6.5](spec:6.5)).

**Compromise.** If the key may be in someone else's hands, stop using it, and in every pin add a `compromised` element naming it and the last anchored checkpoint you vouch for (`trusted_until`, a size and root). Add a new key, log a `log` entry naming it, and continue with an anchor signed by the new key whose prev is `trusted_until`. Verifiers accept the old key's anchors up to that checkpoint, set aside the old key's later transactions (`compromised_key`), and report the declaration (`key_compromise_declared`). Since a declaration could be used to disown an awkward stretch of history, a record with one is never `complete`: it stays `qualified` for good, with the disowned range shown.

## OpenTimestamps

Slots are divided into **epochs** of 216,000 slots (about a day): epoch *k* is the slots from 216,000 × *k* up to 216,000 × (*k* + 1). With `ots: true` in the declaration, for every epoch in which the log anchored a checkpoint, stamp the body of that epoch's last anchored checkpoint (as signed, final newline included), publish the proof at `ots/<size>.ots`, and replace it with the upgraded proof once a Bitcoin block attests it, usually within hours ([SPEC 6.6](spec:6.6)):

```sh
ots stamp 1234.body          # writes 1234.body.ots, pending in the calendars
ots upgrade 1234.body.ots    # later: adds the Bitcoin attestation
cp 1234.body.ots public/ots/1234.ots
```

Epochs replace draft 1's UTC days, which needed a clock the protocol doesn't trust. The stamp is SHA-256 of the body's bytes, which a verifier at the `independent` level checks against Bitcoin's block headers. It shows the checkpoint existed by that block's time, independently of Solana and of every RPC provider; it says nothing about completeness, which is why it is the second anchor and not the first.

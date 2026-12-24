# Privacy

Once anchored, a log is public for good. A forecast log about a public market could become a profile of the people trading in it, so Proof of Foresight keeps wallet addresses out of logs entirely, in any form, and a producer screens free text before it is logged ([SPEC 11](spec:11)). The whitepaper explains [the reasoning](wp:privacy).

## No wallet addresses

Entries, opaque leaves, attachments and free text must not contain the address of a person's wallet (a trader's, a holder's, a user's or a coin creator's) in any form: **plain, hashed, salted, encrypted or abbreviated**.

| May appear | Must not appear |
|---|---|
| Program, mint, pool and pool-vault addresses, and other program-derived accounts | A trader's, holder's, user's or coin creator's wallet, in any form |
| The log's own anchor key | A hash, salted commitment or shortened form of any of those |
| Transaction signatures, as evidence | Words characterizing a cited transaction's signer ("scammer") |
| Plain words about what a rule measures | Personal data in notes, `ext`, opaque leaves or attachments |

A method that needs a creator (for example "creators with an earlier pool") derives it from the chain itself, and verifiers recompute it there. Statistics about creators are not part of a record.

## What this protects, and what it does not

This is **data minimization, not anonymity.** The log holds no wallet address and nothing derived from one, so it adds no link between a person and a forecast that the chain doesn't already hold. But every subject names a pool, and the chain links each pool to its coin and to the wallet that created the coin, for anyone who looks; whether such an address relates to an identifiable person depends on context. And everything anchored stays public: there is no erasure.

Draft 1 of the protocol carried coin creators as salted commitments and said that deleting a salt would erase the link. That was wrong: each commitment sat next to a pool whose creator anyone can read on the chain, and one salt per creator linked every record about that creator. Draft 2 removed them. A log following `{{draft}}` has no creator fields.

## Screening free text

`note` fields, `ext`, opaque leaves and attachments are public once anchored. Before logging any of them, look for addresses: any base58 string that decodes to 32 bytes and isn't a program, mint, pool, vault or other account you expect ([SPEC 11.3](spec:11.3)). A minimal screen, which keeps the pool it was told about and catches the wallet:

```typescript
// `base58` is the decoder on the Verifying page.
const RUN = /(?<![A-Za-z0-9])[1-9A-HJ-NP-Za-km-z]{32,44}(?![A-Za-z0-9])/g

/** Base58 tokens in `text` that decode to 32 bytes (an address) and aren't in `allowed`. */
export function addressesIn(text: string, allowed: Set<string>): string[] {
  return (text.match(RUN) ?? []).filter((s) => base58(s).length === 32 && !allowed.has(s))
}
```

```python
import re

B58 = "123456789ABCDEFGHJKLMNPQRSTUVWXYZabcdefghijkmnopqrstuvwxyz"
RUN = re.compile(r"(?<![A-Za-z0-9])[1-9A-HJ-NP-Za-km-z]{32,44}(?![A-Za-z0-9])")


def b58decode(s: str) -> bytes:
    n = 0
    for c in s:
        n = n * 58 + B58.index(c)
    body = n.to_bytes((n.bit_length() + 7) // 8, "big")
    return b"\x00" * (len(s) - len(s.lstrip("1"))) + body


def addresses_in(text: str, allowed: set[str]) -> list[str]:
    """Base58 tokens in `text` that decode to 32 bytes (an address) and aren't in `allowed`."""
    return [s for s in RUN.findall(text) if len(b58decode(s)) == 32 and s not in allowed]
```

Refuse to log text with any match, or remove the match before logging. Transaction signatures (64 bytes, about 88 characters) pass, as they should. Look for hashes too: a 64-character hex string that is the SHA-256 of an address anyone can read on the chain is that address, to anyone who hashes the chain's addresses. And screen for other personal data: names, handles, contact details.

## Attachments

An entry may list attachments by hash, media type and size. The files are served at `blobs/<sha256 hex>`, aren't needed to verify anything, and may be deleted later, for example on a legal request: only their hash stays in the log, though copies already taken by readers and mirrors may remain. Verifiers note a missing file for information only ([SPEC 4.3](spec:4.3)).

## What a verifier checks

At the `record` level and above, a verifier reports `privacy_address` (a warning, with the entry's index) for ([SPEC 11.4](spec:11.4)):

- a base58 token of 32 bytes in a `note`, `ext`, `producer`, `attachments` or an opaque leaf that isn't a known program, a pinned key, an address named in the log's rules and pledges, a subject's address, or a pool, mint, pool authority or vault of a population member it read; or
- a 64-character lowercase hex token equal to the SHA-256 of an address in a transaction it read: an unsalted hash anyone can reverse by lookup.

The conformance suite has both (`privacy-plain-address`, `privacy-hashed-address`). These checks find only what a verifier can recognize. They can't prove a log free of personal data; that stays the producer's job.

## Older records

A producer that imports records made before it followed `{{tag}}` (Matrioshka's `mb-anchor/1` records, for example) removes every creator field from them entirely and screens every other leaf for addresses before import. That changes those leaves' bytes and hashes, which is allowed for records never sealed on mainnet; the records `mb-anchor/1` has sealed on mainnet since 21 December 2026 already carry no creator address, so they keep theirs. Imported records are opaque leaves and never count ([SPEC 15](spec:15)).

## Your own obligations

Whether running a log involves personal data under the law that applies to you, who the controller is, what the lawful basis is, and whether an impact assessment is needed are questions for the operator, before the log starts. The rules above keep a log minimal; they don't establish legal compliance.

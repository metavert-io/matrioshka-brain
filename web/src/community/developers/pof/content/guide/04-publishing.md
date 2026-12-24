# Publishing

Every leaf covered by an anchored checkpoint must be downloadable by anyone, without an account, for as long as any record from the log is shown. A verifier that can't fetch them fails its run (`unavailable`). Proof of Foresight uses the static file layout of today's transparency logs, so a log can live on any web server or object store and be mirrored by copying files ([SPEC 7](spec:7)).

## Where

The declaration's `urls` name one or more base URLs, each ending in `/`. The first is primary; the others are mirrors on separate infrastructure, no more than an hour behind. Every URL serves the same files. At least one mirror and a deposit in an independent archive are recommended, and at the `full` producer level they are required, together with evidence packages ([below](guide:publishing/evidence-packages)).

## The layout

Relative to each base URL:

| Path | Content | Changes |
|---|---|---|
| `checkpoint` | The latest signed checkpoint. | yes |
| `checkpoints/<size>` | The signed checkpoint of every anchored size, in decimal. | never |
| `tile/<L>/<N>[.p/<W>]` | Hash tiles, as C2SP `tlog-tiles` defines them. | never |
| `tile/entries/<N>[.p/<W>]` | Entry bundles: 256 leaves each, every leaf's data with its length (2 bytes, big-endian) before it. | never |
| `ots/<size>.ots` | OpenTimestamps proofs. | until upgraded |
| `blobs/<sha256 hex>` | Attachments. | may be deleted |
| `evidence/<size>.json` | Evidence packages, for the record as of the anchored checkpoint of that size. | never |
| `pof.json` | The log's pins (`pof-pins/1`), with one log in it. Not itself a pin. | yes |
| `anchors.json` | Optional: `[{"size", "signature", "slot"}]` for each anchor. A convenience; verifiers read the chain. | yes |

## Tiles and bundles

The tiles follow C2SP `tlog-tiles` exactly ([c2sp.org/tlog-tiles](https://c2sp.org/tlog-tiles)):

- Tiles are 256 hashes wide. A level-0 tile holds 256 consecutive leaf hashes; each level up holds the hashes of the full 256-wide subtrees below it.
- `<N>` is written in groups of three digits, every group but the last starting with `x`: tile 1234067 is `x001/x234/067`.
- A partial tile of width *W* (1 to 255), at the log's right edge, has the suffix `.p/<W>`. Publish the partial tiles and bundles that every **anchored** size needs. You may delete a partial one once the full one exists; a verifier that finds a partial tile gone fetches the full one and uses its first *W* entries.
- An entry bundle holds exactly its width of leaves, with no trailing bytes; otherwise its leaves are `unavailable`.

```typescript
/** A tile index in C2SP tlog-tiles form: 1234067 → "x001/x234/067". */
export function tileIndex(n: number): string {
  const groups: string[] = []
  do {
    groups.unshift(String(n % 1000).padStart(3, '0'))
    n = Math.floor(n / 1000)
  } while (n > 0)
  return groups.map((g, i) => (i < groups.length - 1 ? `x${g}` : g)).join('/')
}

/** The entry bundle holding leaf `i` of a tree of `size` leaves: full, or partial with its width. */
export function bundlePath(i: number, size: number): string {
  const n = Math.floor(i / 256)
  const width = Math.min(256, size - n * 256)
  return `tile/entries/${tileIndex(n)}${width < 256 ? `.p/${width}` : ''}`
}

/** The leaves in an entry bundle: each one's data, a big-endian 2-byte length before it. */
export function readBundle(bytes: Uint8Array): Uint8Array[] {
  const out: Uint8Array[] = []
  for (let at = 0; at < bytes.length; ) {
    const len = (bytes[at] << 8) | bytes[at + 1]
    out.push(bytes.subarray(at + 2, at + 2 + len))
    at += 2 + len
  }
  return out
}
```

```python
def tile_index(n: int) -> str:
    """A tile index in C2SP tlog-tiles form: 1234067 -> "x001/x234/067"."""
    groups = []
    while True:
        groups.insert(0, f"{n % 1000:03d}")
        n //= 1000
        if n == 0:
            break
    return "/".join(("x" + g) if i < len(groups) - 1 else g for i, g in enumerate(groups))


def bundle_path(i: int, size: int) -> str:
    """The entry bundle holding leaf i of a tree of `size` leaves."""
    n = i // 256
    width = min(256, size - n * 256)
    return f"tile/entries/{tile_index(n)}" + (f".p/{width}" if width < 256 else "")


def read_bundle(data: bytes) -> list[bytes]:
    """The leaves in an entry bundle: each one's data with a big-endian 2-byte length before it."""
    out, at = [], 0
    while at < len(data):
        n = int.from_bytes(data[at:at + 2], "big")
        out.append(data[at + 2:at + 2 + n])
        at += 2 + n
    return out
```

The 2-byte length caps a leaf at 65,535 bytes: ample for a claim, and the reason a busy coverage range is split into several entries. A verifier that downloads every leaf doesn't need the hash tiles; they are there for tools that check one entry at a time.

## Evidence packages

Outcomes and populations come from chain history, and RPC providers prune their history. An **evidence package** (`pof-evidence/1`) keeps the raw chain data a record used, so anyone can recompute the record later from the package alone ([SPEC 9.5](spec:9.5)):

```json
{
  "format": "pof-evidence/1",
  "origin": "log.example.org/pof-test",
  "genesis_hash": "5eykt4UsFv8P8NJdTREpY1vzqKqZKvdpKuc147dw2N9d",
  "finalized_slot": 400217200,
  "transactions": [{"json": {"…": "a getTransaction result, encoding json"}, "base64": "<the wire transaction>"}],
  "balances": {"<vault address>": "<decimal amount, or null>"}
}
```

- `transactions` lists every transaction the record read (anchors, graduations, vault transactions), in chain order, each with its wire form where the endpoint gave one, so its signature can be checked.
- `balances` holds the current balances read at `finalized_slot`: `"0"` for an account that no longer exists, null for one that couldn't be read.
- A producer at the `full` level publishes the package for its record as of each anchored checkpoint it presents, at `evidence/<size>.json`, and deposits it with its archive.

A package shows what an endpoint said, not that nothing was missing: each transaction can be checked against its signature, but nothing in a package proves no transaction was left out. The reference verifiers read packages (`--rpc-fixture` takes a package or a recorded fixture) but don't write them yet.

## HTTP

- Serve every file over HTTPS to `GET` without authentication.
- Send `Access-Control-Allow-Origin: *`, so a verifier in a browser can read the files.
- Content types: `text/plain; charset=utf-8` for checkpoints, `application/json` for JSON, `application/octet-stream` for everything else.
- Cache the files that never change for a long time; `checkpoint` for a few seconds at most.
- Compress entry bundles with HTTP `gzip`.

A quick check of a log's headers:

```sh
curl -sI https://log.example.org/pof-test/checkpoint | grep -i -E 'content-type|access-control|cache-control'
```

## In order

The anchoring loop publishes before it seals ([SPEC 6.4](spec:6.4)): for a new size *n*, write the bundles and tiles that *n* needs, then `checkpoints/<n>`, then `checkpoint`, and only then send the anchor for *n*. Never rewrite a file marked "never" in the table: anyone who kept the earlier copy can show the change, and a changed checkpoint signed by the key is a fork. Whether leaves went up before their anchor can only be seen by someone watching at the time, which is one reason auditors keep copies.

## Receipts for one entry

A producer may hand out a self-contained receipt for one entry, a **proof bundle** ([SPEC 7.4](spec:7.4)). This one, from the protocol's entry vectors, is for the claim at index 3 in a tree of 5:

```json
{
  "format": "pof-proof/1",
  "origin": "log.example.org/pof-test",
  "index": 3,
  "size": 5,
  "leaf_data": "<base64 of the claim's leaf data>",
  "inclusion": [
    "G3iH4c0QOXIwF/6A/ivhhWuTJfDuGPrxWD4T8oCoxSo=",
    "1zvBsJzTjmYrEJUtAFFGWOLKvdKGd8uHbRlJxg2rq2I=",
    "Ah0D9iTLeZlvDrQWLb3umyeiQ0rQbrrx1pCjOeGREGo="
  ],
  "checkpoint": "log.example.org/pof-test\n5\nIJudc8I/3/nXTQRj6khFNkdHM1tYwlmrQPd1o/r61jM=\npof/1 prev 0 47DEQpj8HBSa+/TImW+5JCeuQeRkm5NMpJWZG3hSuFU=\n\n— log.example.org/pof-test RAHU…\n",
  "anchor": {"signature": "uQ22…aKM2P", "slot": 400000700}
}
```

The three hashes in `inclusion` are the entry's proof: hashed up from the claim's leaf, they must give the root the checkpoint states.

::figure merkle

The bundle's `size` must equal its checkpoint's size, and the path is checked with that size: a path can verify against a root under more than one claimed size. A receipt lets anyone check that one entry was sealed no later than that anchor's slot, without downloading the log; a bundle that fails any check is `proof_invalid` ([Verifying](guide:verifying/one-entry-a-proof-bundle)).

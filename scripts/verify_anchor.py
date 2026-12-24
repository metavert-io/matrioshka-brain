#!/usr/bin/env python3
"""Check a Matrioshka record against its anchor on Solana, without our code.

    verify_anchor.py <proof.json | record> [--brain URL] [--rpc URL]
                     [--anchor-key KEY] [--json]
    verify_anchor.py --batch <id> [--brain URL] [--rpc URL]
                     [--anchor-key KEY] [--json]

<proof.json> is a file holding an `mb-proof/1` proof, or the brain's whole
answer to `GET /api/proofs/<record>` (`mb-proof-view/1`); `-` reads stdin.
<record> names a record instead (a journal seq such as 1234, policy:<hash>,
model:<hash>, memo:<id> or proposal:<id>): its proof is fetched from the
brain (--brain, default http://127.0.0.1:4361).

The checks are the ones `mb_anchor::Proof::check` and `check_chain` make
(crates/anchor/src/lib.rs), with the same error codes:

  1. offline: the record's bytes hash to the leaf, the path leads from the
     leaf to the root, and the memo names that root, batch and count;
  2. on chain: the batch's transaction, fetched from a Solana RPC (--rpc,
     default the public RPC of the proof's network; localnet
     http://127.0.0.1:8899), succeeded, was signed by the anchor key,
     carries the memo, and landed at the slot (and block time) the proof
     says. The slot and time printed are the chain's, not the brain's.

The anchor key is the one in the proof, which the brain gave, unless you
pin one you trust with --anchor-key: then a proof under another key fails
`signer`. A record whose database copy changed since it was committed is
not verified (`changed`), as with `mb verify`; one in a batch the owner
gave up on is `failed`.

--batch <id> checks a whole batch instead (Proof of Foresight, Phase 0):
it downloads every leaf the brain publishes for it (`GET
/api/anchors/<id>/leaves`, page by page), hashes each leaf's exact bytes
(`leaf`) and folds its path to the root (`path`), rebuilds the root from
all of them in order and requires the memo to name that root, the batch and
the number of leaves downloaded (`memo`; a missing or repeated leaf is
`format`), then checks the batch's transaction on Solana as above
(`not_landed`, `tx_failed`, `signer`, `chain_memo`, `landing`). So the root
on Solana is shown to commit to exactly these records, and nothing else.

It prints each step, then one line: `verified` or `NOT verified: <reason>
[<code>]`. The exit code is 0 only when verified (1 not verified, 2 the
proof or transaction couldn't be read). Standard library only; tested by
scripts/test_verify_anchor.py against crates/anchor/vectors.json.
"""
import argparse
import base64
import binascii
import datetime
import hashlib
import json
import os
import re
import sys
import urllib.error
import urllib.parse
import urllib.request

DOMAIN = "mb-anchor/1"
PROOF_FORMAT = "mb-proof/1"
VIEW_FORMAT = "mb-proof-view/1"
LEAVES_FORMAT = "mb-anchor-leaves/1"
# Leaves asked for a page (the brain's most).
LEAVES_PAGE = 1000
MEMO_PROGRAM = "MemoSq4gqABAXKb96qnH8TysNcWxMyWCqXgDLGmfcHr"
# The newest transaction version getTransaction asks for. Mainnet carries
# version-1 transactions (SIMD-0385); a node refuses one to a request asking
# for less, so an anchor sent as version 1 could never be verified. Their
# JSON reads like v0's (a transactionConfig in the message, no lookup
# tables). Same as mb_types::MAX_TX_VERSION and web/src/proofs.ts's.
MAX_TX_VERSION = 1
KINDS = ("journal", "policy", "model", "memo", "proposal", "community")
DEFAULT_BRAIN = "http://127.0.0.1:4361"
PUBLIC_RPC = {
    "mainnet": "https://api.mainnet-beta.solana.com",
    "devnet": "https://api.devnet.solana.com",
    "localnet": "http://127.0.0.1:8899",
}

# The codes and messages of mb_anchor::VerifyError, word for word.
MESSAGES = {
    "format": "not an mb-proof/1 proof",
    "content": "the content is not valid base64",
    "leaf": "the content does not hash to the leaf (the record differs from what was committed)",
    "path": "the path does not lead from the leaf to the root",
    "memo": "the memo does not name this root, batch and count",
    "not_landed": "the batch has not landed on Solana yet",
    "tx_failed": "the transaction failed on chain",
    "signer": "the transaction is not signed by the anchor key",
    "chain_memo": "the transaction carries no memo matching this proof",
    "landing": "the proof's landing slot or time differs from the chain's",
}

# What `mb verify` says when the database's copy changed since (not a
# VerifyError: the proof itself holds).
CHANGED = "the proof holds for what was committed, but the database's copy of the record has changed since"

U64_MAX = 2**64 - 1
I64_MIN, I64_MAX = -(2**63), 2**63 - 1

# Rust's char::is_whitespace (Unicode White_Space), which str::trim uses.
# Python's str.strip() differs (it also strips U+001C..U+001F).
RUST_WS = "\t\n\x0b\x0c\r \x85\xa0                　"


class Failed(Exception):
    """A proof that doesn't verify, with its stable code."""

    def __init__(self, code):
        super().__init__(MESSAGES[code])
        self.code = code


class Unreadable(Exception):
    """Something that couldn't be read at all (a file, the brain, the RPC)."""


def rust_trim(s):
    return s.strip(RUST_WS)


# ---- hashing -----------------------------------------------------------


def sha256(*parts):
    h = hashlib.sha256()
    for p in parts:
        h.update(p)
    return h.digest()


def leaf(kind, ref, content):
    """leaf = SHA-256(0x00 ‖ "mb-anchor/1" ‖ 0x00 ‖ kind ‖ 0x00 ‖ ref ‖ 0x00 ‖ content)"""
    return sha256(b"\x00", DOMAIN.encode(), b"\x00", kind.encode(), b"\x00", ref.encode(), b"\x00", content)


def node(left, right):
    return sha256(b"\x01", left, right)


def up(level):
    return [node(level[i], level[i + 1]) if i + 1 < len(level) else level[i] for i in range(0, len(level), 2)]


def root(leaves):
    """The root over `leaves` in order (an odd node moves up unchanged); None for none."""
    if not leaves:
        return None
    level = list(leaves)
    while len(level) > 1:
        level = up(level)
    return level[0]


def path(leaves, index):
    """The path from leaf `index` to the root, as [{"side", "hash"}]."""
    steps, level, i = [], list(leaves), index
    while len(level) > 1:
        sib = i ^ 1
        if sib < len(level):
            steps.append({"side": "left" if sib < i else "right", "hash": level[sib].hex()})
        level = up(level)
        i //= 2
    return steps


_HEX_PAIR = re.compile(r"\+[0-9A-Fa-f]|[0-9A-Fa-f]{2}")


def unhex(s):
    """64 hex → 32 bytes, else None; accepts exactly what the Rust `unhex`
    accepts (either case; like u8::from_str_radix, a pair may be "+" and one
    digit)."""
    if not isinstance(s, str) or len(s.encode("utf-8")) != 64:
        return None
    if len(s) != 64:  # a non-ASCII character: a pair would split it
        return None
    out = bytearray()
    for i in range(0, 64, 2):
        pair = s[i : i + 2]
        if not _HEX_PAIR.fullmatch(pair):
            return None
        out.append(int(pair.lstrip("+"), 16))
    return bytes(out)


def fold(leaf_hash, steps):
    """The root a path leads to from `leaf_hash`; None if a step's hash isn't 64 hex."""
    cur = leaf_hash
    for s in steps:
        sib = unhex(s["hash"])
        if sib is None:
            return None
        cur = node(sib, cur) if s["side"] == "left" else node(cur, sib)
    return cur


def _rust_int(s, signed, lo, hi):
    if not re.fullmatch(r"[+-]?[0-9]+" if signed else r"\+?[0-9]+", s):
        return None
    v = int(s)
    return v if lo <= v <= hi else None


def memo_text(root_hash, batch, count):
    return f"{DOMAIN} {root_hash.hex()} {batch} {count}"


def parse_memo(s):
    """An anchor memo parsed back to (root, batch, count); None if it isn't one."""
    it = rust_trim(s).split(" ")
    if len(it) != 4 or it[0] != DOMAIN:
        return None
    r = unhex(it[1])
    batch = _rust_int(it[2], True, I64_MIN, I64_MAX)
    count = _rust_int(it[3], False, 0, U64_MAX)
    if r is None or batch is None or count is None:
        return None
    return (r, batch, count)


def b64decode_strict(s):
    """Standard base64 with canonical padding and zero trailing bits, as
    Rust's base64::engine::general_purpose::STANDARD decodes it."""
    if len(s) % 4 or not re.fullmatch(r"[A-Za-z0-9+/]*={0,2}", s):
        return None
    try:
        b = base64.b64decode(s, validate=True)
    except (binascii.Error, ValueError):
        return None
    return b if base64.b64encode(b).decode() == s else None


# ---- the proof -----------------------------------------------------------


def _is_int(v, lo, hi):
    return isinstance(v, int) and not isinstance(v, bool) and lo <= v <= hi


def proof_shape_ok(p):
    """What serde needs to read the JSON as an mb_anchor::Proof (extra
    fields are ignored, as serde does)."""
    if not isinstance(p, dict):
        return False
    for k in ("format", "ref", "content", "leaf", "root", "memo", "network"):
        if not isinstance(p.get(k), str):
            return False
    if p.get("kind") not in KINDS:
        return False
    if not _is_int(p.get("index"), 0, U64_MAX) or not _is_int(p.get("count"), 0, U64_MAX):
        return False
    if not _is_int(p.get("batch"), I64_MIN, I64_MAX):
        return False
    steps = p.get("path")
    if not isinstance(steps, list):
        return False
    for s in steps:
        if not isinstance(s, dict) or s.get("side") not in ("left", "right") or not isinstance(s.get("hash"), str):
            return False
    # Required: a proof that doesn't name its anchor key is not one.
    if not isinstance(p.get("anchor_key"), str):
        return False
    landing = p.get("landing")
    if landing is not None:
        if not isinstance(landing, dict) or not isinstance(landing.get("signature"), str):
            return False
        if not _is_int(landing.get("slot"), 0, U64_MAX):
            return False
        bt = landing.get("block_time")
        if bt is not None and not _is_int(bt, I64_MIN, I64_MAX):
            return False
    return True


def check(p):
    """Proof::check: everything that doesn't need the chain. Raises Failed."""
    if not proof_shape_ok(p) or p["format"] != PROOF_FORMAT:
        raise Failed("format")
    content = b64decode_strict(p["content"])
    if content is None:
        raise Failed("content")
    lf = leaf(p["kind"], p["ref"], content)
    if unhex(p["leaf"]) != lf:
        raise Failed("leaf")
    r = unhex(p["root"])
    if r is None or fold(lf, p["path"]) != r:
        raise Failed("path")
    if parse_memo(p["memo"]) != (r, p["batch"], p["count"]):
        raise Failed("memo")


def check_chain(p, tx):
    """Proof::check_chain against a ChainTx dict {memos, succeeded, signers,
    slot, block_time}. Raises Failed."""
    check(p)
    landing = p.get("landing")
    if landing is None:
        raise Failed("not_landed")
    if not tx["succeeded"]:
        raise Failed("tx_failed")
    if p["anchor_key"] not in tx["signers"]:
        raise Failed("signer")
    want = rust_trim(p["memo"])
    if not any(rust_trim(m) == want for m in tx["memos"]):
        raise Failed("chain_memo")
    slot = tx.get("slot")
    if not _is_int(slot, 0, U64_MAX) or slot != landing["slot"]:
        raise Failed("landing")
    a, b = landing.get("block_time"), tx.get("block_time")
    if a is not None and b is not None and a != b:
        raise Failed("landing")


def check_key(p, pinned):
    """Proof::check_key: the proof's anchor key is the pinned one. Raises Failed("signer")."""
    if p.get("anchor_key") != rust_trim(pinned):
        raise Failed("signer")


# ---- the transaction ------------------------------------------------------

B58 = "123456789ABCDEFGHJKLMNPQRSTUVWXYZabcdefghijkmnopqrstuvwxyz"
_B58_INDEX = {c: i for i, c in enumerate(B58)}


def b58decode(s):
    n = 0
    for c in s:
        if c not in _B58_INDEX:
            raise ValueError("not base58")
        n = n * 58 + _B58_INDEX[c]
    body = n.to_bytes((n.bit_length() + 7) // 8, "big") if n else b""
    zeros = len(s) - len(s.lstrip("1"))
    return b"\x00" * zeros + body


def b58encode(b):
    n = int.from_bytes(b, "big")
    out = ""
    while n:
        n, r = divmod(n, 58)
        out = B58[r] + out
    zeros = len(b) - len(b.lstrip(b"\x00"))
    return "1" * zeros + out


def parse_transaction(result):
    """A getTransaction result (encoding "json") → {memos, succeeded,
    signers, slot, block_time}. Memos are the data (base58 → UTF-8) of the
    top-level instructions whose program is the Memo program; signers are
    the first header.numRequiredSignatures account keys; it succeeded when
    meta.err is null. None if the transaction wasn't found."""
    if result is None:
        return None
    try:
        msg = result["transaction"]["message"]
        static = list(msg["accountKeys"])
        meta = result.get("meta")
        loaded = (meta or {}).get("loadedAddresses") or {}
        keys = static + list(loaded.get("writable") or []) + list(loaded.get("readonly") or [])
        n = int(msg["header"]["numRequiredSignatures"])
        memos = []
        for ix in msg.get("instructions") or []:
            i = ix.get("programIdIndex")
            if not isinstance(i, int) or not 0 <= i < len(keys) or keys[i] != MEMO_PROGRAM:
                continue
            try:
                memos.append(b58decode(ix.get("data") or "").decode("utf-8"))
            except (ValueError, UnicodeDecodeError):
                continue  # not text, so it can't be an anchor memo
        return {
            "memos": memos,
            "succeeded": meta is not None and meta.get("err") is None,
            "signers": static[:n],
            "slot": result.get("slot"),
            "block_time": result.get("blockTime"),
        }
    except (KeyError, TypeError, ValueError, AttributeError) as e:
        raise Unreadable(f"the RPC's answer isn't a transaction this verifier can read ({type(e).__name__})")


def _host(url):
    """Where a URL points, without its path or query (an RPC URL can carry an API key)."""
    u = urllib.parse.urlsplit(url)
    return f"{u.scheme}://{u.hostname}" + (f":{u.port}" if u.port else "")


def _http(url, body=None, timeout=20):
    req = urllib.request.Request(
        url,
        data=None if body is None else json.dumps(body).encode(),
        headers={"content-type": "application/json", "accept": "application/json", "user-agent": "verify_anchor.py"},
        method="GET" if body is None else "POST",
    )
    try:
        with urllib.request.urlopen(req, timeout=timeout) as r:
            return r.status, r.read()
    except urllib.error.HTTPError as e:
        with e:
            return e.code, e.read()
    except (urllib.error.URLError, OSError) as e:
        reason = getattr(e, "reason", e)
        raise Unreadable(f"couldn't reach {_host(url)}: {reason}")


def fetch_tx(rpc, signature):
    """getTransaction over JSON-RPC → parse_transaction's dict, or None if not found."""
    status, raw = _http(
        rpc,
        {
            "jsonrpc": "2.0",
            "id": 1,
            "method": "getTransaction",
            "params": [signature, {"encoding": "json", "maxSupportedTransactionVersion": MAX_TX_VERSION, "commitment": "confirmed"}],
        },
    )
    if status != 200:
        raise Unreadable(f"the RPC at {_host(rpc)} answered HTTP {status}")
    try:
        reply = json.loads(raw)
    except ValueError:
        raise Unreadable(f"the RPC at {_host(rpc)} didn't answer with JSON")
    if not isinstance(reply, dict):
        raise Unreadable(f"the RPC at {_host(rpc)} didn't answer with JSON-RPC")
    if reply.get("error") is not None:
        err = reply["error"]
        msg = err.get("message") if isinstance(err, dict) else str(err)
        raise Unreadable(f"the RPC at {_host(rpc)} refused: {msg}")
    return parse_transaction(reply.get("result"))


# ---- records and the brain -------------------------------------------------


def parse_record(s):
    """A record name as RecordRef::parse reads it → "kind:ref"; ValueError otherwise."""
    s = rust_trim(s)
    if ":" in s:
        k, r = s.split(":", 1)
        if k not in KINDS:
            raise ValueError("name a record as a journal seq (1234), policy:<hash>, model:<hash>, memo:<id> or proposal:<id>")
    else:
        k, r = "journal", s
    if k in ("policy", "model"):
        r = r.lower()
        if len(r) != 64 or not re.fullmatch(r"[0-9a-f]{64}", r):
            raise ValueError(f"{k} takes a 64-character hex hash")
        return f"{k}:{r}"
    if k == "community":
        what, _, num = r.partition(".")
        n = _rust_int(num, False, 0, U64_MAX) if what in ("screen", "take", "verdict") else None
        if n is None:
            raise ValueError("community takes screen.<id>, take.<id> or verdict.<id>")
        return f"{k}:{what}.{n}"
    n = _rust_int(r, False, 0, U64_MAX)
    if n is None:
        if ":" in s:
            raise ValueError(f"{k} takes a whole number")
        raise ValueError("name a record as a journal seq (1234), policy:<hash>, model:<hash>, memo:<id> or proposal:<id>")
    return f"{k}:{n}"


def fetch_view(brain, record):
    url = brain.rstrip("/") + "/api/proofs/" + urllib.parse.quote(record, safe=":")
    status, raw = _http(url)
    try:
        v = json.loads(raw)
    except ValueError:
        raise Unreadable(f"the brain at {_host(brain)} answered HTTP {status} without JSON")
    if isinstance(v, dict) and v.get("format") == VIEW_FORMAT:
        return v
    if isinstance(v, dict) and isinstance(v.get("error"), str):
        raise Unreadable(f"the brain refused: {v['error']}")
    raise Unreadable(f"the brain at {_host(brain)} answered HTTP {status}, not a proof")


# ---- a whole batch -------------------------------------------------------


def fetch_leaves(brain, batch, page=LEAVES_PAGE, out=print):
    """Every page of `GET /api/anchors/<batch>/leaves` → (the batch dict, the
    leaves in order). Every page must be of the batch asked for, and agree
    on what a batch can never change (id, root, count, memo, network); its
    state, landing and anchor key may change while the pages download (it
    is sent or lands meanwhile), so they are taken from the last page.
    Raises Unreadable."""
    base = brain.rstrip("/") + f"/api/anchors/{batch}/leaves"
    meta, leaves, offset = None, [], 0
    while offset is not None:
        url = f"{base}?offset={offset}&limit={page}"
        status, raw = _http(url)
        try:
            v = json.loads(raw)
        except ValueError:
            raise Unreadable(f"the brain at {_host(brain)} answered HTTP {status} without JSON")
        if not isinstance(v, dict) or v.get("format") != LEAVES_FORMAT:
            if isinstance(v, dict) and isinstance(v.get("error"), str):
                raise Unreadable(f"the brain refused: {v['error']}")
            raise Unreadable(f"the brain at {_host(brain)} answered HTTP {status}, not a batch's leaves")
        b = v.get("batch")
        if not isinstance(b, dict) or not isinstance(v.get("leaves"), list):
            raise Unreadable("the brain's answer has no batch or no leaves")
        # The batch asked for, never another the brain names instead.
        if not _is_int(b.get("id"), I64_MIN, I64_MAX) or b["id"] != batch:
            raise Unreadable(f"the brain answered with batch {b.get('id')!r}, not batch {batch}")
        # Every page must describe the same batch: what a batch can never
        # change. The rest (state, landing, anchor key) is the last page's.
        same = {k: b.get(k) for k in ("id", "root", "count", "memo", "network")}
        if meta is None:
            first = same
        elif same != first:
            raise Unreadable("the batch changed between pages")
        meta = b
        leaves.extend(v["leaves"])
        nxt = v.get("next_offset")
        if nxt is not None and (not _is_int(nxt, 0, U64_MAX) or nxt <= offset):
            raise Unreadable("the brain's next page doesn't move forward")
        if nxt is not None and not v["leaves"]:
            raise Unreadable("the brain promised another page but sent no leaves")
        offset = nxt
    out(f"downloaded  {len(leaves)} leaves of batch {batch} from {_host(brain)}")
    return meta, leaves


def check_leaves(meta, leaves):
    """The offline half of a batch: each leaf's bytes hash to it and its path
    leads to the batch's root, the leaves come in order 0..n-1 with none
    missing or repeated, all of them rebuild the root, and the memo names
    that root, the batch and the number of leaves. Every leaf must carry its
    bytes. Raises Failed. Returns (root, {kind: count})."""
    if not isinstance(meta.get("memo"), str) or not _is_int(meta.get("id"), I64_MIN, I64_MAX):
        raise Failed("format")
    hashes, kinds = [], {}
    stated = unhex(meta.get("root") or "")
    for i, l in enumerate(leaves):
        if not isinstance(l, dict) or l.get("index") != i:
            raise Failed("format")
        if l.get("kind") not in KINDS or not isinstance(l.get("ref"), str) or not isinstance(l.get("leaf"), str):
            raise Failed("format")
        content = b64decode_strict(l.get("content")) if isinstance(l.get("content"), str) else None
        if content is None:
            raise Failed("content")
        h = leaf(l["kind"], l["ref"], content)
        if unhex(l["leaf"]) != h:
            raise Failed("leaf")
        steps = l.get("path")
        if not isinstance(steps, list) or any(
            not isinstance(s, dict) or s.get("side") not in ("left", "right") or not isinstance(s.get("hash"), str) for s in steps
        ):
            raise Failed("format")
        if stated is None or fold(h, steps) != stated:
            raise Failed("path")
        hashes.append(h)
        kinds[l["kind"]] = kinds.get(l["kind"], 0) + 1
    r = root(hashes)
    if r is None or r != stated or parse_memo(meta["memo"]) != (r, meta["id"], len(hashes)):
        raise Failed("memo")
    return r, kinds


def verify_batch(meta, leaves, rpc=None, out=print, fetch=fetch_tx, pin=None, batch=None):
    """Every check for a whole batch, printing each step. Returns (code or
    None, message). With `batch`, the leaves must be that batch's: the memo
    is checked against the number asked for, never only the one the brain
    names."""
    if batch is not None and (not _is_int(meta.get("id"), I64_MIN, I64_MAX) or meta["id"] != batch):
        return "memo", f"the brain's batch is {meta.get('id')!r}, not batch {batch}: " + MESSAGES["memo"]
    try:
        r, kinds = check_leaves(meta, leaves)
    except Failed as e:
        return e.code, str(e)
    out(f"leaves      {len(leaves)}: " + ", ".join(f"{n} {k}" for k, n in sorted(kinds.items())) + " (each hashes to its leaf, each path leads to the root)")
    out(f"root        {r.hex()}  (rebuilt from every leaf)")
    out(f"batch       {meta['id']}, memo \"{meta['memo']}\"")
    out("offline     passed: the memo names exactly these leaves")
    key = meta.get("anchor_key")
    if not isinstance(key, str):
        return "format", MESSAGES["format"]
    if pin:
        if key != rust_trim(pin):
            out(f"key         {key}, not the key you pinned ({rust_trim(pin)})")
            return "signer", MESSAGES["signer"]
        out(f"key         {key} (pinned)")
    else:
        out(f"key         {key} (as the brain gave it; pin a key you trust with --anchor-key KEY)")
    landing = meta.get("landing")
    if not isinstance(landing, dict) or not isinstance(landing.get("signature"), str):
        return "not_landed", MESSAGES["not_landed"]
    network = meta.get("network")
    rpc = rpc or PUBLIC_RPC.get(network)
    if not rpc:
        raise Unreadable(f"no public RPC known for network {network!r}: pass --rpc")
    out(f"tx          {landing['signature']} ({network})")
    out(f"fetching    from {_host(rpc)}")
    tx = fetch(rpc, landing["signature"])
    if tx is None:
        raise Unreadable(f"the transaction {landing['signature']} was not found on {network} through {_host(rpc)}")
    bt = tx.get("block_time")
    when = f", {utc(bt)}" if _is_int(bt, I64_MIN, I64_MAX) else ""
    out(f"on chain    slot {tx.get('slot')}{when}, {'succeeded' if tx['succeeded'] else 'FAILED'}, signed by {', '.join(tx['signers']) or 'nobody'}")
    for m in tx["memos"]:
        out(f"  memo      \"{m}\"")
    if not tx["succeeded"]:
        return "tx_failed", MESSAGES["tx_failed"]
    if key not in tx["signers"]:
        return "signer", MESSAGES["signer"]
    want = rust_trim(memo_text(r, meta["id"], len(leaves)))
    if not any(rust_trim(m) == want for m in tx["memos"]):
        return "chain_memo", MESSAGES["chain_memo"]
    slot = tx.get("slot")
    if not _is_int(slot, 0, U64_MAX) or slot != landing.get("slot"):
        return "landing", MESSAGES["landing"]
    a, b = landing.get("block_time"), tx.get("block_time")
    if a is not None and b is not None and a != b:
        return "landing", MESSAGES["landing"]
    return None, "verified"


# ---- the run ---------------------------------------------------------------


def utc(t):
    """Unix seconds as YYYY-MM-DD HH:MM:SS UTC."""
    return datetime.datetime.fromtimestamp(t, datetime.timezone.utc).strftime("%Y-%m-%d %H:%M:%S UTC")


def short(h, n=12):
    return h if len(h) <= 2 * n + 1 else f"{h[:n]}…{h[-n:]}"


def verify(proof, rpc=None, out=print, fetch=fetch_tx, pin=None):
    """Runs every check, printing each step with `out`. Returns (code or None, message)."""
    try:
        check(proof)
    except Failed as e:
        if e.code == "format":
            return e.code, str(e)
        out(f"record      {proof.get('kind')}:{proof.get('ref')}")
        return e.code, str(e)
    content = b64decode_strict(proof["content"])
    out(f"record      {proof['kind']}:{proof['ref']} ({len(content)} bytes)")
    out(f"leaf        {proof['leaf']}  (the record's bytes hash to it)")
    out(f"path        {len(proof['path'])} steps, leaf {proof['index'] + 1} of {proof['count']}")
    for s in proof["path"]:
        out(f"  {s['side']:5}     {s['hash']}")
    out(f"root        {proof['root']}  (the path leads to it)")
    out(f"batch       {proof['batch']}, memo \"{proof['memo']}\"")
    out("offline     passed: the record is in the batch the memo names")
    if pin:
        try:
            check_key(proof, pin)
        except Failed as e:
            out(f"key         {proof['anchor_key']}, not the key you pinned ({rust_trim(pin)})")
            return e.code, str(e)
        out(f"key         {proof['anchor_key']} (pinned)")
    else:
        out(f"key         {proof['anchor_key']} (as the brain gave it; pin a key you trust with --anchor-key KEY)")
    landing = proof.get("landing")
    if landing is None:
        return "not_landed", MESSAGES["not_landed"]
    network = proof.get("network")
    rpc = rpc or PUBLIC_RPC.get(network)
    if not rpc:
        raise Unreadable(f"no public RPC known for network {network!r}: pass --rpc")
    out(f"tx          {landing['signature']} ({network})")
    out(f"fetching    from {_host(rpc)}")
    tx = fetch(rpc, landing["signature"])
    if tx is None:
        raise Unreadable(f"the transaction {landing['signature']} was not found on {network} through {_host(rpc)}")
    bt = tx.get("block_time")
    when = f", {utc(bt)}" if _is_int(bt, I64_MIN, I64_MAX) else ""
    out(f"on chain    slot {tx.get('slot')}{when}, {'succeeded' if tx['succeeded'] else 'FAILED'}, signed by {', '.join(tx['signers']) or 'nobody'}")
    for m in tx["memos"]:
        out(f"  memo      \"{m}\"")
    try:
        check_chain(proof, tx)
    except Failed as e:
        return e.code, str(e)
    return None, "verified"


def load_proof(arg, brain, out):
    """→ (proof dict or None, the view dict or None)."""
    if arg == "-" or os.path.isfile(arg):
        try:
            if arg == "-":
                text = sys.stdin.read()
            else:
                with open(arg, encoding="utf-8") as f:
                    text = f.read()
            v = json.loads(text)
        except (OSError, ValueError, UnicodeDecodeError) as e:
            raise Unreadable(f"couldn't read {arg} as JSON: {e}")
        if isinstance(v, dict) and v.get("format") == VIEW_FORMAT:
            return v.get("proof"), v
        return v, None
    try:
        record = parse_record(arg)
    except ValueError as e:
        raise Unreadable(f"{arg!r} is neither a file nor a record name: {e}")
    out(f"brain       {_host(brain)}, record {record}")
    v = fetch_view(brain, record)
    return v.get("proof"), v


def main(argv=None):
    ap = argparse.ArgumentParser(description="Check a Matrioshka record (or a whole batch) against its anchor on Solana.")
    ap.add_argument("proof", nargs="?", help="a proof JSON file (or - for stdin), or a record: 1234, policy:<hash>, model:<hash>, memo:<id>, proposal:<id>, community:verdict.<id>")
    ap.add_argument("--batch", type=int, help="check a whole batch instead: download every leaf from the brain, rebuild the root, check it against the memo on Solana")
    ap.add_argument("--brain", default=DEFAULT_BRAIN, help=f"where to fetch a record's proof (default {DEFAULT_BRAIN})")
    ap.add_argument("--rpc", help="a Solana RPC URL (default: the public RPC of the proof's network; localnet http://127.0.0.1:8899)")
    ap.add_argument("--anchor-key", help="the anchor key you trust (base58): a proof under another key fails")
    ap.add_argument("--json", action="store_true", help="print one JSON object instead of the steps")
    a = ap.parse_args(argv)

    lines = []
    out = lines.append if a.json else print

    def finish(code, reason, verified=False, rc=1, view=None):
        if a.json:
            print(json.dumps({"verified": verified, "code": code, "reason": reason, "steps": lines, "current_matches": (view or {}).get("current_matches"), "anchor_key_pinned": bool(a.anchor_key)}))
        else:
            print("verified" if verified else f"NOT verified: {reason}" + (f" [{code}]" if code else ""))
        return rc

    if (a.batch is None) == (a.proof is None):
        ap.error("name a proof or record, or --batch <id> (one of them)")
    if a.batch is not None:
        try:
            meta, leaves = fetch_leaves(a.brain, a.batch, out=out)
            code, reason = verify_batch(meta, leaves, a.rpc, out, pin=a.anchor_key, batch=a.batch)
        except Unreadable as e:
            return finish("unreadable", str(e), rc=2)
        if code is None:
            return finish(None, reason, verified=True, rc=0)
        return finish(code, reason)
    try:
        proof, view = load_proof(a.proof, a.brain, out)
        state = (view or {}).get("state")
        if view is not None and (proof is None or state == "failed"):
            detail = view.get("detail") or {
                "not_found": "the brain has no such record",
                "not_batched": "the record is not in a batch yet",
                "failed": "the record's batch was given up before it landed on Solana",
            }.get(state, f"no proof ({state})")
            return finish(state, detail, view=view)
        code, reason = verify(proof, a.rpc, out, pin=a.anchor_key)
    except Unreadable as e:
        return finish("unreadable", str(e), rc=2)
    if code is None and view is not None and view.get("current_matches") is False:
        return finish("changed", CHANGED, view=view)
    if code is None:
        return finish(None, reason, verified=True, rc=0, view=view)
    return finish(code, reason, view=view)


if __name__ == "__main__":
    sys.exit(main())

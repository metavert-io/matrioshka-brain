#!/usr/bin/env python3
"""Tests for scripts/verify_anchor.py (standard library only; CI runs it).

    python3 scripts/test_verify_anchor.py

1. Against crates/anchor/vectors.json, the format's pinned vectors, which the
   Rust crate and the web app's proofs.ts test against too: leaves, trees and
   their paths, memos, the good proof with its transaction, and every
   tampered proof with the error code it must fail with.
2. Against a stub Solana RPC and a stub brain (http.server on localhost),
   serving getTransaction replies shaped like the real thing (encoding
   "json": a v0 transaction with ComputeBudget and Memo instructions, or the
   same anchor as a version-1 transaction, which the stub refuses as a node
   does to a request asking for a lower maxSupportedTransactionVersion) and
   its variants: a failed transaction, another signer, another memo, not
   found, an RPC error. The verifier runs end to end, as a person would run it.
3. --batch: a whole batch's leaves served page by page as the brain serves
   them (`GET /api/anchors/<id>/leaves`), rebuilt into the root and checked
   against the memo on the stub chain; a tampered, missing, extra or
   reordered leaf, another root, another key, a batch not landed.
4. The recorded mainnet version-1 transaction in crates/fakes/fixtures.
No real network is used.
"""
import base64
import contextlib
import io
import json
import os
import subprocess
import sys
import tempfile
import threading
import unittest
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
from pathlib import Path

HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE))
import verify_anchor as va  # noqa: E402

VECTORS = json.loads((HERE.parent / "crates" / "anchor" / "vectors.json").read_text())
V1_REPLY = json.loads((HERE.parent / "crates" / "fakes" / "fixtures" / "v1-tx-38h8nMuJ.json").read_text())
COMPUTE_BUDGET = "ComputeBudget111111111111111111111111111111"
SIGNATURE = va.b58encode(bytes(range(1, 65)))
BLOCKHASH = va.b58encode(bytes([7] * 32))


def landed_proof():
    """The vectors' good proof, with a real-looking signature."""
    p = json.loads(json.dumps(VECTORS["proof"]))
    p["landing"] = {"signature": SIGNATURE, "slot": 389_120_455, "block_time": 1_765_300_000}
    return p


def get_transaction(memo, signer=None, err=None, other_program=False, slot=389_120_455, block_time=1_765_300_000, version=0):
    """A getTransaction result as Solana returns it with encoding "json": a
    v0 message, compute limit and price, one Memo instruction with no
    accounts. With version=1, as a version-1 transaction (SIMD-0385) reads:
    the limit and price in the message's transactionConfig, no lookup
    tables, so two accounts (the signer and the Memo program) with their
    balances and no ComputeBudget program in the logs."""
    if version == 1:
        tx = get_transaction(memo, signer, err, other_program, slot, block_time)
        msg = tx["transaction"]["message"]
        del msg["addressTableLookups"]
        msg["accountKeys"] = [msg["accountKeys"][0], msg["accountKeys"][2]]
        msg["header"]["numReadonlyUnsignedAccounts"] = 1
        msg["instructions"] = [dict(msg["instructions"][2], programIdIndex=1)]
        meta = tx["meta"]
        meta["preBalances"] = [meta["preBalances"][0], meta["preBalances"][2]]
        meta["postBalances"] = [meta["postBalances"][0], meta["postBalances"][2]]
        meta["logMessages"] = [line for line in meta["logMessages"] if COMPUTE_BUDGET not in line]
        msg["transactionConfig"] = {"priorityFee": 300, "computeUnitLimit": 30_000, "loadedAccountsDataSizeLimit": 67_108_864, "heapSize": None}
        tx["version"] = 1
        return tx
    signer = signer or VECTORS["proof"]["anchor_key"]
    limit = bytes([2]) + (30_000).to_bytes(4, "little")
    price = bytes([3]) + (10_000).to_bytes(8, "little")
    memo_program = "Memo1UhkJRfHyvLMcVucJwxXeuD728EqVDDwQDxFMNo" if other_program else va.MEMO_PROGRAM
    return {
        "blockTime": block_time,
        "meta": {
            "computeUnitsConsumed": 17_405,
            "err": err,
            "fee": 5_300,
            "innerInstructions": [],
            "loadedAddresses": {"readonly": [], "writable": []},
            "logMessages": [
                f"Program {COMPUTE_BUDGET} invoke [1]",
                f"Program {COMPUTE_BUDGET} success",
                f"Program {memo_program} invoke [1]",
                f'Program log: Memo (len {len(memo)}): "{memo}"',
                f"Program {memo_program} consumed 17105 of 29700 compute units",
                f"Program {memo_program} success",
            ],
            "postBalances": [49_994_700, 1, 521_498_880],
            "postTokenBalances": [],
            "preBalances": [50_000_000, 1, 521_498_880],
            "preTokenBalances": [],
            "rewards": [],
            "status": {"Ok": None} if err is None else {"Err": err},
        },
        "slot": slot,
        "transaction": {
            "message": {
                "accountKeys": [signer, COMPUTE_BUDGET, memo_program],
                "addressTableLookups": [],
                "header": {"numReadonlySignedAccounts": 0, "numReadonlyUnsignedAccounts": 2, "numRequiredSignatures": 1},
                "instructions": [
                    {"accounts": [], "data": va.b58encode(limit), "programIdIndex": 1, "stackHeight": None},
                    {"accounts": [], "data": va.b58encode(price), "programIdIndex": 1, "stackHeight": None},
                    {"accounts": [], "data": va.b58encode(memo.encode()), "programIdIndex": 2, "stackHeight": None},
                ],
                "recentBlockhash": BLOCKHASH,
            },
            "signatures": [SIGNATURE],
        },
        "version": 0,
    }


class Stub:
    """A stub Solana RPC and brain on 127.0.0.1. `tx` is the getTransaction
    result to serve (None: not found; "error": a JSON-RPC error); `views`
    maps a record to the brain's answer."""

    def __init__(self):
        self.tx = None
        self.views = {}
        # batch id -> (batch dict, leaves, page size)
        self.batches = {}
        self.requests = []
        stub = self

        class H(BaseHTTPRequestHandler):
            def log_message(self, *a):
                pass

            def reply(self, status, body):
                raw = json.dumps(body).encode()
                self.send_response(status)
                self.send_header("content-type", "application/json")
                self.send_header("content-length", str(len(raw)))
                self.end_headers()
                self.wfile.write(raw)

            def do_POST(self):
                req = json.loads(self.rfile.read(int(self.headers["content-length"])))
                stub.requests.append(req)
                ok = req.get("method") == "getTransaction" and req["params"][1].get("encoding") == "json"
                if not ok:
                    return self.reply(200, {"jsonrpc": "2.0", "id": req.get("id"), "error": {"code": -32602, "message": "bad request"}})
                if stub.tx == "error":
                    return self.reply(200, {"jsonrpc": "2.0", "id": req["id"], "error": {"code": -32005, "message": "Node is behind"}})
                sig = req["params"][0]
                result = stub.tx if stub.tx is not None and sig == SIGNATURE else None
                # As a node: a version newer than the request asks for (or
                # any, when it names none) is refused.
                version = (result or {}).get("version")
                most = req["params"][1].get("maxSupportedTransactionVersion")
                if isinstance(version, int) and (most is None or version > most):
                    message = (
                        f"Transaction version ({version}) is not supported by the requesting client. Please try the request "
                        f'again with the following configuration parameter: "maxSupportedTransactionVersion": {version}'
                    )
                    return self.reply(200, {"jsonrpc": "2.0", "id": req["id"], "error": {"code": -32015, "message": message}})
                self.reply(200, {"jsonrpc": "2.0", "id": req["id"], "result": result})

            def do_GET(self):
                if self.path.startswith("/api/anchors/"):
                    from urllib.parse import parse_qs, urlsplit

                    u = urlsplit(self.path)
                    bid = int(u.path.split("/")[3])
                    q = parse_qs(u.query)
                    stub.requests.append({"leaves": bid, "offset": q["offset"][0], "limit": q["limit"][0]})
                    if bid not in stub.batches:
                        return self.reply(404, {"error": f"There is no batch {bid}.", "code": "not_found"})
                    meta, leaves, size = stub.batches[bid]
                    off = int(q["offset"][0])
                    # A batch that changes while it downloads: its dict per page.
                    meta = meta(off) if callable(meta) else meta
                    size = min(size, int(q["limit"][0]))
                    page = leaves[off : off + size]
                    nxt = off + size if off + size < len(leaves) else None
                    return self.reply(200, {"format": "mb-anchor-leaves/1", "batch": meta, "offset": off, "limit": size, "total": len(leaves), "next_offset": nxt, "leaves": page})
                prefix = "/api/proofs/"
                if not self.path.startswith(prefix):
                    return self.reply(404, {"error": "not here"})
                record = self.path[len(prefix) :]
                if record not in stub.views:
                    return self.reply(400, {"error": "name a record as a journal seq (1234), policy:<hash>, model:<hash>, memo:<id> or proposal:<id>"})
                status, body = stub.views[record]
                self.reply(status, body)

        self.server = ThreadingHTTPServer(("127.0.0.1", 0), H)
        self.url = f"http://127.0.0.1:{self.server.server_port}"
        self.thread = threading.Thread(target=self.server.serve_forever, daemon=True)
        self.thread.start()

    def close(self):
        self.server.shutdown()
        self.server.server_close()


def run_main(*argv):
    buf = io.StringIO()
    with contextlib.redirect_stdout(buf):
        rc = va.main(list(argv))
    return rc, buf.getvalue()


class Vectors(unittest.TestCase):
    def test_leaves(self):
        for v in VECTORS["leaves"]:
            content = va.b64decode_strict(v["content"])
            self.assertIsNotNone(content, v)
            self.assertEqual(va.leaf(v["kind"], v["ref"], content).hex(), v["leaf"], v["kind"])

    def test_trees_and_paths(self):
        for t in VECTORS["trees"]:
            leaves = [bytes.fromhex(h) for h in t["leaves"]]
            self.assertEqual(va.root(leaves).hex(), t["root"])
            for i, want in enumerate(t["paths"]):
                self.assertEqual(va.path(leaves, i), want, f"leaf {i} of {len(leaves)}")
                self.assertEqual(va.fold(leaves[i], want).hex(), t["root"])
        self.assertIsNone(va.root([]))

    def test_memos(self):
        for m in VECTORS["memos"]:
            r = bytes.fromhex(m["root"])
            self.assertEqual(va.memo_text(r, m["batch"], m["count"]), m["text"])
            self.assertEqual(va.parse_memo(m["text"]), (r, m["batch"], m["count"]))
            self.assertIsNone(va.parse_memo(m["text"] + " extra"))
            self.assertIsNone(va.parse_memo(m["text"].replace("mb-anchor/1", "mb-anchor/2")))
            self.assertIsNone(va.parse_memo(m["text"].replace(" ", "  ", 1)))
        self.assertIsNone(va.parse_memo("hello"))

    def test_the_good_proof_verifies(self):
        p, tx = VECTORS["proof"], VECTORS["tx"]
        va.check(p)
        va.check_chain(p, tx)

    def test_every_bad_proof_fails_with_its_code(self):
        self.assertEqual(len(VECTORS["bad"]), 16)
        self.assertEqual({b["error"] for b in VECTORS["bad"]}, set(va.MESSAGES))
        for b in VECTORS["bad"]:
            with self.assertRaises(va.Failed, msg=b["error"]) as cm:
                if b["tx"] is None:
                    va.check(b["proof"])
                else:
                    va.check_chain(b["proof"], b["tx"])
            self.assertEqual(cm.exception.code, b["error"])
            self.assertEqual(str(cm.exception), va.MESSAGES[b["error"]])


class LikeRust(unittest.TestCase):
    """Edges where Python's own parsing would differ from the Rust crate's."""

    def test_base64_is_strict(self):
        self.assertEqual(va.b64decode_strict("QQ=="), b"A")
        self.assertEqual(va.b64decode_strict(""), b"")
        for bad in ("QR==", "QQ", "QQ=", "Q Q==", "QQ==\n", "-_==", "====", "QQ==QQ=="):
            self.assertIsNone(va.b64decode_strict(bad), bad)
        p = dict(VECTORS["proof"], content="cmVjb3JkIDI")  # padding missing
        with self.assertRaises(va.Failed) as cm:
            va.check(p)
        self.assertEqual(cm.exception.code, "content")

    def test_unhex(self):
        h = "ab" * 32
        self.assertEqual(va.unhex(h), bytes([0xAB]) * 32)
        self.assertEqual(va.unhex(h.upper()), bytes([0xAB]) * 32)
        self.assertEqual(va.unhex("+a" + "00" * 31), bytes([10]) + bytes(31))  # u8::from_str_radix takes "+a"
        for bad in ("ab" * 31, "ab" * 33, "zz" + "00" * 31, "-a" + "00" * 31, "é" * 32, 5):
            self.assertIsNone(va.unhex(bad), bad)

    def test_numbers_in_memos(self):
        r = "ab" * 32
        self.assertEqual(va.parse_memo(f"mb-anchor/1 {r} +9 +5"), (bytes([0xAB]) * 32, 9, 5))
        self.assertEqual(va.parse_memo(f"mb-anchor/1 {r} -9 5"), (bytes([0xAB]) * 32, -9, 5))
        self.assertEqual(va.parse_memo(f"　mb-anchor/1 {r} 9 5\n"), (bytes([0xAB]) * 32, 9, 5))
        for bad in (f"mb-anchor/1 {r} 9 -5", f"mb-anchor/1 {r} 9_0 5", f"mb-anchor/1 {r} 9 {2**64}", f"mb-anchor/1 {r} {2**63} 5", f"mb-anchor/1 {r} 9 5 "[:-1] + "\x1c"):
            self.assertIsNone(va.parse_memo(bad), bad)

    def test_shape_errors_are_format(self):
        good = VECTORS["proof"]
        for change in (
            {"kind": "thing"},
            {"index": -1},
            {"count": 5.0},
            {"batch": True},
            {"path": [{"side": "up", "hash": "00" * 32}]},
            {"landing": {"slot": 1}},
            {"anchor_key": 7},
            {"anchor_key": None},
        ):
            with self.assertRaises(va.Failed, msg=change) as cm:
                va.check(dict(good, **change))
            self.assertEqual(cm.exception.code, "format")
        missing = dict(good)
        del missing["root"]
        with self.assertRaises(va.Failed):
            va.check(missing)
        # Extra fields are ignored, as serde ignores them.
        va.check(dict(good, extra=1))
        # The anchor key is required.
        no_key = dict(good)
        del no_key["anchor_key"]
        with self.assertRaises(va.Failed) as cm:
            va.check(no_key)
        self.assertEqual(cm.exception.code, "format")

    def test_landing_against_the_chain(self):
        p, tx = VECTORS["proof"], VECTORS["tx"]
        va.check_chain(p, dict(tx, block_time=None))  # the chain doesn't know the time: the slot decides
        for change in ({"slot": 2}, {"slot": None}, {"slot": True}, {"block_time": 3}):
            with self.assertRaises(va.Failed, msg=change) as cm:
                va.check_chain(p, dict(tx, **change))
            self.assertEqual(cm.exception.code, "landing")
        va.check_key(p, p["anchor_key"])
        va.check_key(p, " " + p["anchor_key"] + "\n")
        with self.assertRaises(va.Failed) as cm:
            va.check_key(p, "Someone1111111111111111111111111111111111111")
        self.assertEqual(cm.exception.code, "signer")

    def test_record_names(self):
        self.assertEqual(va.parse_record("1234"), "journal:1234")
        self.assertEqual(va.parse_record("journal:0042"), "journal:42")
        self.assertEqual(va.parse_record("policy:" + "AB" * 32), "policy:" + "ab" * 32)
        self.assertEqual(va.parse_record(" memo:7 "), "memo:7")
        self.assertEqual(va.parse_record("community:screen.0012"), "community:screen.12")
        self.assertEqual(va.parse_record("community:take.7"), "community:take.7")
        self.assertEqual(va.parse_record("community:verdict.003"), "community:verdict.3")
        for bad in ("community:12", "community:screen", "community:screen.x", "community:memo.1", "community:screen.-1", "community:verdict.x"):
            with self.assertRaises(ValueError):
                va.parse_record(bad)
        for bad, why in (("model:abc", "hex hash"), ("proposal:x", "whole number"), ("thing:1", "name a record"), ("x", "name a record")):
            with self.assertRaises(ValueError) as cm:
                va.parse_record(bad)
            self.assertIn(why, str(cm.exception))

    def test_base58(self):
        for b in (b"", b"\x00", b"\x00\x00\x01", bytes(range(64)), b"mb-anchor/1 hello"):
            self.assertEqual(va.b58decode(va.b58encode(b)), b)
        self.assertEqual(va.b58encode(b"hello world"), "StV1DL6CwTryKyV")
        self.assertEqual(len(va.b58decode(va.MEMO_PROGRAM)), 32)
        with self.assertRaises(ValueError):
            va.b58decode("0OIl")


class Transactions(unittest.TestCase):
    def test_parse_a_real_shaped_reply(self):
        memo = VECTORS["proof"]["memo"]
        tx = va.parse_transaction(get_transaction(memo))
        self.assertEqual(tx["memos"], [memo])
        self.assertTrue(tx["succeeded"])
        self.assertEqual(tx["signers"], [VECTORS["proof"]["anchor_key"]])
        self.assertEqual(tx["slot"], 389_120_455)
        self.assertIsNone(va.parse_transaction(None))

    def test_memos_come_only_from_the_memo_program(self):
        memo = VECTORS["proof"]["memo"]
        tx = va.parse_transaction(get_transaction(memo, other_program=True))
        self.assertEqual(tx["memos"], [])
        # The log line alone isn't a memo.
        self.assertIn(memo, json.dumps(get_transaction(memo, other_program=True)["meta"]["logMessages"]))

    def test_version_1_replies(self):
        memo = VECTORS["proof"]["memo"]
        v1 = get_transaction(memo, version=1)
        # Shaped as a real answer: one balance per account, before and
        # after, as on the recorded mainnet one, and no ComputeBudget
        # program, which a v1 transaction doesn't call.
        for t in (v1, V1_REPLY["result"]):
            keys = t["transaction"]["message"]["accountKeys"]
            self.assertEqual(len(t["meta"]["preBalances"]), len(keys))
            self.assertEqual(len(t["meta"]["postBalances"]), len(keys))
        self.assertEqual((v1["meta"]["preBalances"], v1["meta"]["postBalances"]), ([50_000_000, 521_498_880], [49_994_700, 521_498_880]))
        self.assertNotIn(COMPUTE_BUDGET, json.dumps(v1))
        self.assertIn(memo, json.dumps(v1["meta"]["logMessages"]))
        tx = va.parse_transaction(v1)
        self.assertEqual(tx["memos"], [memo])
        self.assertEqual(tx["signers"], [VECTORS["proof"]["anchor_key"]])
        self.assertTrue(tx["succeeded"])
        # The recorded mainnet one: no memo, two signers (the fee payer first).
        real = V1_REPLY["result"]
        self.assertEqual(real["version"], 1)
        self.assertIn("transactionConfig", real["transaction"]["message"])
        tx = va.parse_transaction(real)
        self.assertEqual(tx["memos"], [])
        self.assertTrue(tx["succeeded"])
        self.assertEqual(tx["signers"], ["AgmLJBMDCqWynYnQiPCuj9ewsNNsBJXyzoUhD9LJzN51", "5AqFhRZjNxvh36V1g16e34K9XrDg66uhYCzaAB2sQr5R"])
        self.assertEqual((tx["slot"], tx["block_time"]), (483_927_909, 1_797_797_060))

    def test_failed_and_unreadable(self):
        tx = va.parse_transaction(get_transaction("x", err={"InstructionError": [2, "InvalidInstructionData"]}))
        self.assertFalse(tx["succeeded"])
        with self.assertRaises(va.Unreadable):
            va.parse_transaction({"transaction": {"message": {}}})


class EndToEnd(unittest.TestCase):
    def setUp(self):
        self.stub = Stub()
        self.addCleanup(self.stub.close)
        self.dir = tempfile.TemporaryDirectory()
        self.addCleanup(self.dir.cleanup)

    def proof_file(self, proof):
        f = os.path.join(self.dir.name, "proof.json")
        Path(f).write_text(json.dumps(proof))
        return f

    def test_verified_from_a_file(self):
        p = landed_proof()
        self.stub.tx = get_transaction(p["memo"])
        rc, out = run_main(self.proof_file(p), "--rpc", self.stub.url)
        self.assertEqual(rc, 0, out)
        self.assertEqual(out.strip().splitlines()[-1], "verified")
        self.assertIn("offline     passed", out)
        # The chain's slot and time, not the brain's; where the key came from.
        self.assertIn("on chain    slot 389120455, 2025-12-09 17:06:40 UTC, succeeded", out)
        self.assertIn(f"key         {p['anchor_key']} (as the brain gave it; pin a key you trust with --anchor-key KEY)", out)
        self.assertIn(p["leaf"], out)
        self.assertIn(p["root"], out)
        self.assertEqual(self.stub.requests[0]["params"][0], SIGNATURE)

    def test_an_anchor_sent_as_version_1_verifies(self):
        p = landed_proof()
        self.stub.tx = get_transaction(p["memo"], version=1)
        rc, out = run_main(self.proof_file(p), "--rpc", self.stub.url)
        self.assertEqual(rc, 0, out)
        self.assertEqual(out.strip().splitlines()[-1], "verified")
        self.assertEqual(self.stub.requests[0]["params"][1]["maxSupportedTransactionVersion"], va.MAX_TX_VERSION)
        self.assertEqual(va.MAX_TX_VERSION, 1)

    def test_each_chain_failure_has_its_reason(self):
        p = landed_proof()
        other_memo = va.memo_text(bytes(32), p["batch"], p["count"])
        cases = [
            (get_transaction(p["memo"], err={"InstructionError": [2, {"Custom": 1}]}), "tx_failed"),
            (get_transaction(p["memo"], signer="Someone1111111111111111111111111111111111111"), "signer"),
            (get_transaction(other_memo), "chain_memo"),
            (get_transaction(p["memo"], slot=389_120_999), "landing"),
            (get_transaction(p["memo"], block_time=1_765_399_999), "landing"),
        ]
        f = self.proof_file(p)
        for tx, code in cases:
            self.stub.tx = tx
            rc, out = run_main(f, "--rpc", self.stub.url)
            self.assertEqual(rc, 1, out)
            self.assertEqual(out.strip().splitlines()[-1], f"NOT verified: {va.MESSAGES[code]} [{code}]")

    def test_a_pinned_key(self):
        p = landed_proof()
        self.stub.tx = get_transaction(p["memo"])
        f = self.proof_file(p)
        rc, out = run_main(f, "--rpc", self.stub.url, "--anchor-key", p["anchor_key"])
        self.assertEqual(rc, 0, out)
        self.assertIn(f"key         {p['anchor_key']} (pinned)", out)
        self.stub.requests.clear()
        rc, out = run_main(f, "--rpc", self.stub.url, "--anchor-key", "Someone1111111111111111111111111111111111111", "--json")
        self.assertEqual(rc, 1, out)
        j = json.loads(out)
        self.assertEqual((j["code"], j["anchor_key_pinned"]), ("signer", True))
        self.assertEqual(self.stub.requests, [], "a key mismatch needs no chain")

    def test_tampered_record_fails_before_any_fetch(self):
        p = landed_proof()
        p["content"] = base64.b64encode(b"record 3").decode()
        rc, out = run_main(self.proof_file(p), "--rpc", self.stub.url)
        self.assertEqual(rc, 1)
        self.assertTrue(out.strip().endswith("[leaf]"), out)
        self.assertEqual(self.stub.requests, [])

    def test_not_found_and_rpc_errors_are_unreadable(self):
        p = landed_proof()
        f = self.proof_file(p)
        self.stub.tx = None
        rc, out = run_main(f, "--rpc", self.stub.url)
        self.assertEqual(rc, 2)
        self.assertIn("was not found", out)
        self.stub.tx = "error"
        rc, out = run_main(f, "--rpc", self.stub.url)
        self.assertEqual(rc, 2)
        self.assertIn("Node is behind", out)

    def test_an_rpc_key_is_never_printed(self):
        p = landed_proof()
        self.stub.tx = get_transaction(p["memo"])
        rc, out = run_main(self.proof_file(p), "--rpc", self.stub.url + "/?api-key=sekrit-value")
        self.assertEqual(rc, 0, out)
        self.assertNotIn("sekrit", out)

    def test_from_the_brain(self):
        p = landed_proof()
        self.stub.tx = get_transaction(p["memo"])
        view = {"format": "mb-proof-view/1", "record": "journal:102", "state": "landed", "proof": p, "current_matches": True, "explorer": f"https://explorer.solana.com/tx/{SIGNATURE}", "detail": "on Solana"}
        self.stub.views["journal:102"] = (200, view)
        rc, out = run_main("102", "--brain", self.stub.url, "--rpc", self.stub.url)
        self.assertEqual(rc, 0, out)
        # The record changed in the database since: not verified, as with
        # `mb verify` (the proof holds only for what was committed).
        self.stub.views["journal:102"] = (200, dict(view, current_matches=False))
        rc, out = run_main("journal:102", "--brain", self.stub.url, "--rpc", self.stub.url)
        self.assertEqual(rc, 1, out)
        self.assertEqual(out.strip().splitlines()[-1], f"NOT verified: {va.CHANGED} [changed]")
        rc, out = run_main("journal:102", "--brain", self.stub.url, "--rpc", self.stub.url, "--json")
        self.assertEqual((rc, json.loads(out)["code"]), (1, "changed"))

    def test_pending_and_not_batched(self):
        pending = dict(landed_proof(), landing=None)
        self.stub.views["memo:12"] = (200, {"format": "mb-proof-view/1", "record": "memo:12", "state": "pending", "proof": pending, "current_matches": True, "explorer": None, "detail": "in batch 9, not on Solana yet"})
        rc, out = run_main("memo:12", "--brain", self.stub.url)
        self.assertEqual(rc, 1)
        self.assertIn("offline     passed", out)
        self.assertTrue(out.strip().endswith("[not_landed]"), out)
        self.stub.views["memo:13"] = (200, {"format": "mb-proof-view/1", "record": "memo:13", "state": "not_batched", "proof": None, "current_matches": None, "explorer": None, "detail": "not in a batch yet: the next one is within 10 minutes"})
        rc, out = run_main("memo:13", "--brain", self.stub.url, "--json")
        self.assertEqual(rc, 1)
        j = json.loads(out)
        self.assertEqual((j["verified"], j["code"]), (False, "not_batched"))
        self.stub.views["memo:14"] = (404, {"format": "mb-proof-view/1", "record": "memo:14", "state": "not_found", "proof": None, "current_matches": None, "explorer": None, "detail": "no memo 14"})
        rc, out = run_main("memo:14", "--brain", self.stub.url)
        self.assertEqual(rc, 1)
        self.assertIn("NOT verified: no memo 14", out)
        # In a batch the owner gave up on: failed, without asking the chain.
        self.stub.views["memo:15"] = (200, {"format": "mb-proof-view/1", "record": "memo:15", "state": "failed", "proof": pending, "current_matches": True, "explorer": None, "detail": "in batch 9, which was given up before it landed"})
        rc, out = run_main("memo:15", "--brain", self.stub.url, "--rpc", self.stub.url, "--json")
        self.assertEqual(rc, 1)
        j = json.loads(out)
        self.assertEqual((j["verified"], j["code"]), (False, "failed"))
        self.assertIn("given up", j["reason"])
        self.assertEqual(self.stub.requests, [])

    def test_bad_record_names(self):
        rc, out = run_main("model:abc", "--brain", self.stub.url)
        self.assertEqual(rc, 2)
        self.assertIn("64-character hex hash", out)

    def test_a_saved_view_file_and_the_command_line(self):
        p = landed_proof()
        self.stub.tx = get_transaction(p["memo"])
        f = self.proof_file({"format": "mb-proof-view/1", "record": "journal:102", "state": "landed", "proof": p, "current_matches": None, "explorer": None, "detail": ""})
        r = subprocess.run([sys.executable, str(HERE / "verify_anchor.py"), f, "--rpc", self.stub.url, "--json"], capture_output=True, text=True, timeout=60)
        self.assertEqual(r.returncode, 0, r.stdout + r.stderr)
        self.assertTrue(json.loads(r.stdout)["verified"])
        self.stub.tx = get_transaction(va.memo_text(bytes(32), 9, 5))
        r = subprocess.run([sys.executable, str(HERE / "verify_anchor.py"), f, "--rpc", self.stub.url], capture_output=True, text=True, timeout=60)
        self.assertEqual(r.returncode, 1)
        self.assertIn("NOT verified", r.stdout)


BATCH_KEY = "AnchorKeyBatch1111111111111111111111111111"


def make_batch(n=5, batch=31, landed=True):
    """A batch of `n` community flags as the brain publishes them: its dict
    and its leaves, each with its bytes, hash and path."""
    recs = [("community", f"screen.{100 + i}", json.dumps({"id": 100 + i, "pass": i % 2 == 0}).encode()) for i in range(n)]
    hashes = [va.leaf(k, r, c) for k, r, c in recs]
    root = va.root(hashes)
    leaves = [
        {"index": i, "kind": k, "ref": r, "content": base64.b64encode(c).decode(), "leaf": hashes[i].hex(), "path": va.path(hashes, i)}
        for i, (k, r, c) in enumerate(recs)
    ]
    meta = {
        "id": batch,
        "root": root.hex(),
        "count": n,
        "memo": va.memo_text(root, batch, n),
        "network": "mainnet",
        "state": "landed" if landed else "pending",
        "anchor_key": BATCH_KEY,
        "landing": {"signature": SIGNATURE, "slot": 389_120_455, "block_time": 1_765_300_000} if landed else None,
    }
    return meta, leaves


class WholeBatch(unittest.TestCase):
    def setUp(self):
        self.stub = Stub()
        self.addCleanup(self.stub.close)

    def run_batch(self, meta, leaves, *extra, page=2):
        self.stub.batches[meta["id"]] = (meta, leaves, page)
        return run_main("--batch", str(meta["id"]), "--brain", self.stub.url, "--rpc", self.stub.url, *extra)

    def test_a_whole_batch_verifies_page_by_page(self):
        meta, leaves = make_batch(5)
        self.stub.tx = get_transaction(meta["memo"], signer=BATCH_KEY)
        rc, out = self.run_batch(meta, leaves, "--anchor-key", BATCH_KEY)
        self.assertEqual(rc, 0, out)
        self.assertEqual(out.strip().splitlines()[-1], "verified")
        self.assertIn("downloaded  5 leaves of batch 31", out)
        self.assertIn("leaves      5: 5 community", out)
        self.assertIn(f"root        {meta['root']}  (rebuilt from every leaf)", out)
        self.assertIn(f"key         {BATCH_KEY} (pinned)", out)
        self.assertIn("on chain    slot 389120455, 2025-12-09 17:06:40 UTC, succeeded", out)
        pages = [r for r in self.stub.requests if "leaves" in r]
        self.assertEqual([p["offset"] for p in pages], ["0", "2", "4"])
        self.assertEqual(pages[0]["limit"], str(va.LEAVES_PAGE))
        # One leaf: still the whole batch.
        meta, leaves = make_batch(1, batch=32)
        self.stub.tx = get_transaction(meta["memo"], signer=BATCH_KEY)
        rc, out = self.run_batch(meta, leaves, "--json")
        self.assertEqual(rc, 0, out)
        self.assertTrue(json.loads(out)["verified"])

    def test_every_way_the_leaves_can_be_wrong_fails_offline(self):
        meta, leaves = make_batch(5)
        self.stub.tx = get_transaction(meta["memo"], signer=BATCH_KEY)
        bad = json.loads(json.dumps(leaves))
        bad[3]["content"] = base64.b64encode(b"changed").decode()
        # A leaf left out, the rest renumbered: each still proves into the
        # root on its own, but together they don't rebuild what the memo
        # names. The same for two leaves swapped.
        missing = [dict(l) for l in leaves[:2]] + [dict(l, index=i + 2) for i, l in enumerate(leaves[3:])]
        dropped_last = leaves[:4]
        extra = leaves + [dict(leaves[0], index=5)]
        swapped = [dict(leaves[1], index=0), dict(leaves[0], index=1)] + leaves[2:]
        gap = leaves[:2] + leaves[3:]
        for name, ls, code in [
            ("a changed record", bad, "leaf"),
            ("a leaf left out", missing, "memo"),
            ("the last leaf left out", dropped_last, "memo"),
            ("a leaf repeated", extra, "memo"),
            ("two leaves swapped", swapped, "memo"),
            ("a path that leads elsewhere", [dict(leaves[0], path=leaves[1]["path"])] + leaves[1:], "path"),
            ("an index skipped", gap, "format"),
        ]:
            self.stub.requests.clear()
            rc, out = self.run_batch(meta, ls)
            self.assertEqual(rc, 1, f"{name}: {out}")
            self.assertTrue(out.strip().endswith(f"[{code}]"), f"{name}: {out}")
            self.assertFalse(any("method" in r for r in self.stub.requests), f"{name}: no chain read")

    def test_another_root_another_key_and_the_chain(self):
        meta, leaves = make_batch(5)
        # A second root hidden behind this batch number: the memo names a
        # root these leaves don't rebuild.
        other = dict(meta, memo=va.memo_text(bytes(32), meta["id"], 5))
        rc, out = self.run_batch(other, leaves)
        self.assertTrue(out.strip().endswith("[memo]"), out)
        # A key other than the pinned one: no chain needed.
        self.stub.requests.clear()
        rc, out = self.run_batch(meta, leaves, "--anchor-key", "Someone1111111111111111111111111111111111111")
        self.assertEqual(rc, 1)
        self.assertTrue(out.strip().endswith("[signer]"), out)
        self.assertFalse(any("method" in r for r in self.stub.requests))
        for tx, code in [
            (get_transaction(meta["memo"], signer=BATCH_KEY, err={"InstructionError": [2, {"Custom": 1}]}), "tx_failed"),
            (get_transaction(meta["memo"]), "signer"),
            (get_transaction(va.memo_text(bytes(32), 31, 5), signer=BATCH_KEY), "chain_memo"),
            (get_transaction(meta["memo"], signer=BATCH_KEY, slot=1), "landing"),
            (get_transaction(meta["memo"], signer=BATCH_KEY, block_time=1), "landing"),
        ]:
            self.stub.tx = tx
            rc, out = self.run_batch(meta, leaves)
            self.assertEqual(rc, 1, out)
            self.assertEqual(out.strip().splitlines()[-1], f"NOT verified: {va.MESSAGES[code]} [{code}]")
        # Not landed yet: the offline half passes, the rest waits.
        pending, leaves = make_batch(3, batch=33, landed=False)
        rc, out = self.run_batch(pending, leaves)
        self.assertIn("offline     passed", out)
        self.assertTrue(out.strip().endswith("[not_landed]"), out)

    def test_every_leaf_must_carry_its_bytes(self):
        # No leaf is ever served without its bytes (every leaf is served as
        # committed): a leaf without them is never counted by its stated
        # hash, whatever note comes with it.
        meta, leaves = make_batch(5)
        self.stub.tx = get_transaction(meta["memo"], signer=BATCH_KEY)
        for held in ({"content": None, "withheld": "a coin creator's address"}, {"content": None}):
            short = [dict(l) for l in leaves]
            short[2] = {k: v for k, v in short[2].items() if k != "content"} | held
            rc, out = self.run_batch(meta, short)
            self.assertEqual(rc, 1, out)
            self.assertEqual(out.strip().splitlines()[-1], f"NOT verified: {va.MESSAGES['content']} [content]")
            with self.assertRaises(va.Failed):
                va.check_leaves(meta, short)
        # Bytes and a note together: the bytes are checked as usual.
        both = [dict(l) for l in leaves]
        both[2] = dict(both[2], withheld="x", content=base64.b64encode(b"changed").decode())
        rc, out = self.run_batch(meta, both)
        self.assertTrue(out.strip().endswith("[leaf]"), out)

    def test_a_proof_without_its_bytes_is_not_verified(self):
        p = landed_proof()
        del p["content"]
        p["withheld"] = "a coin creator's address"
        self.stub.views["community:verdict.4"] = (200, {"format": "mb-proof-view/1", "record": "community:verdict.4", "state": "landed", "proof": p, "current_matches": True, "explorer": None, "detail": ""})
        rc, out = run_main("community:verdict.4", "--brain", self.stub.url, "--rpc", self.stub.url)
        # Without `content` it isn't an mb-proof/1 proof at all (as serde
        # reads it): `format`, before any hashing or chain call.
        self.assertEqual(rc, 1, out)
        self.assertEqual(out.strip().splitlines()[-1], f"NOT verified: {va.MESSAGES['format']} [format]")
        self.assertFalse(any("method" in r for r in self.stub.requests if isinstance(r, dict)))

    def test_a_batch_sent_or_landing_mid_download_is_read_from_the_last_page(self):
        # Review F10: the state, landing and anchor key may change while the
        # pages download (the batch is sent, then lands); they come from the
        # last page. What a batch never changes must agree on every page.
        meta, leaves = make_batch(5)
        self.stub.tx = get_transaction(meta["memo"], signer=BATCH_KEY)
        before = dict(meta, state="pending", landing=None, anchor_key="KeyBeforeSending1111111111111111111111111111")
        self.stub.batches[meta["id"]] = (lambda off: before if off == 0 else meta, leaves, 2)
        rc, out = run_main("--batch", str(meta["id"]), "--brain", self.stub.url, "--rpc", self.stub.url)
        self.assertEqual(rc, 0, out)
        self.assertEqual(out.strip().splitlines()[-1], "verified")
        # It lands mid-download (same key): verified, not "not landed".
        landing_late = dict(meta, state="pending", landing=None)
        self.stub.batches[meta["id"]] = (lambda off: landing_late if off == 0 else meta, leaves, 2)
        rc, out = run_main("--batch", str(meta["id"]), "--brain", self.stub.url, "--rpc", self.stub.url)
        self.assertEqual(rc, 0, out)
        # A root that changes between pages is still refused.
        other_root = dict(meta, root=bytes(32).hex())
        self.stub.batches[meta["id"]] = (lambda off: meta if off == 0 else other_root, leaves, 2)
        rc, out = run_main("--batch", str(meta["id"]), "--brain", self.stub.url, "--rpc", self.stub.url)
        self.assertEqual(rc, 2, out)
        self.assertIn("the batch changed between pages", out)

    def test_the_batch_answered_must_be_the_one_asked_for(self):
        # Review F11: a brain answering /api/anchors/31/leaves with batch 32
        # (whose memo names 32 and lands on chain) is refused, never
        # verified as batch 31.
        meta, leaves = make_batch(5, batch=32)
        self.stub.tx = get_transaction(meta["memo"], signer=BATCH_KEY)
        self.stub.batches[31] = (meta, leaves, 2)
        rc, out = run_main("--batch", "31", "--brain", self.stub.url, "--rpc", self.stub.url)
        self.assertEqual(rc, 2, out)
        self.assertIn("answered with batch 32, not batch 31", out)
        self.assertNotIn("\nverified", out)
        self.assertFalse(any("method" in r for r in self.stub.requests if isinstance(r, dict)))
        # And checked again where the batch is verified.
        code, reason = va.verify_batch(meta, leaves, self.stub.url, out=lambda *_: None, batch=31)
        self.assertEqual(code, "memo", reason)
        code, _ = va.verify_batch(dict(meta, id=True), leaves, self.stub.url, out=lambda *_: None, batch=1)
        self.assertEqual(code, "memo")

    def test_no_such_batch_and_the_arguments(self):
        rc, out = run_main("--batch", "404", "--brain", self.stub.url)
        self.assertEqual(rc, 2)
        self.assertIn("There is no batch 404", out)
        for argv in (["--batch", "1", "memo:12"], []):
            with self.assertRaises(SystemExit), contextlib.redirect_stderr(io.StringIO()):
                va.main(argv)


if __name__ == "__main__":
    unittest.main(verbosity=1)

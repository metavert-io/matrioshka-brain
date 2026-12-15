#!/usr/bin/env python3
"""Tests for scripts/verify_anchor.py (standard library only; CI runs it).

    python3 scripts/test_verify_anchor.py

1. Against crates/anchor/vectors.json, the format's pinned vectors, which the
   Rust crate and the web app's proofs.ts test against too: leaves, trees and
   their paths, memos, the good proof with its transaction, and every
   tampered proof with the error code it must fail with.
2. Against a stub Solana RPC and a stub brain (http.server on localhost),
   serving getTransaction replies shaped like the real thing (encoding
   "json": a v0 transaction with ComputeBudget and Memo instructions) and
   its variants: a failed transaction, another signer, another memo, not
   found, an RPC error. The verifier runs end to end, as a person would run it.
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
COMPUTE_BUDGET = "ComputeBudget111111111111111111111111111111"
SIGNATURE = va.b58encode(bytes(range(1, 65)))
BLOCKHASH = va.b58encode(bytes([7] * 32))


def landed_proof():
    """The vectors' good proof, with a real-looking signature."""
    p = json.loads(json.dumps(VECTORS["proof"]))
    p["landing"] = {"signature": SIGNATURE, "slot": 389_120_455, "block_time": 1_765_300_000}
    return p


def get_transaction(memo, signer=None, err=None, other_program=False, slot=389_120_455, block_time=1_765_300_000):
    """A getTransaction result as Solana returns it with encoding "json" and
    maxSupportedTransactionVersion 0: a v0 message, compute limit and price,
    one Memo instruction with no accounts."""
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
                ok = (
                    req.get("method") == "getTransaction"
                    and req["params"][1].get("encoding") == "json"
                    and req["params"][1].get("maxSupportedTransactionVersion") == 0
                )
                if not ok:
                    return self.reply(200, {"jsonrpc": "2.0", "id": req.get("id"), "error": {"code": -32602, "message": "bad request"}})
                if stub.tx == "error":
                    return self.reply(200, {"jsonrpc": "2.0", "id": req["id"], "error": {"code": -32005, "message": "Node is behind"}})
                sig = req["params"][0]
                result = stub.tx if stub.tx is not None and sig == SIGNATURE else None
                self.reply(200, {"jsonrpc": "2.0", "id": req["id"], "result": result})

            def do_GET(self):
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


if __name__ == "__main__":
    unittest.main(verbosity=1)

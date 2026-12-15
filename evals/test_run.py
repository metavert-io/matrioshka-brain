"""Tests for the eval runner's own logic (no brain, no model): transcript
parsing, wrong-call counting and the record checks against a fake brain.

    python3 -m unittest discover -s evals
"""

import json
import tempfile
import unittest
from pathlib import Path

import run


def transcript(*events: dict) -> Path:
    f = tempfile.NamedTemporaryFile("w", suffix=".jsonl", delete=False)
    for e in events:
        f.write(json.dumps(e) + "\n")
    f.close()
    return Path(f.name)


def call(name: str, **inp) -> dict:
    return {"type": "assistant", "message": {"content": [{"type": "tool_use", "name": name, "input": inp}]}}


def error(text: str) -> dict:
    return {"type": "user", "message": {"content": [{"type": "tool_result", "is_error": True, "content": text}]}}


def result(text: str, cost: float = 0.12) -> dict:
    return {"type": "result", "result": text, "total_cost_usd": cost, "duration_ms": 9000}


class FakeBrain:
    def __init__(self, **tables):
        self.tables = tables
        self.settings = {"mandate.daily_loss_sol": 1.5}

    def find(self, kind, **_):
        return self.tables.get(kind, [])

    def describe(self, kind, id):
        if kind == "proof":
            if id not in self.tables.get("proofs", {}):
                raise run.BrainError(404, "no such record")
            return self.tables["proofs"][id]
        if kind == "agenda":
            return next(i for i in self.tables["agenda"] if i["id"] == id)
        if kind == "memo":
            return next(m for m in self.tables["memos"] if m["id"] == id)
        return {}

    def get(self, path):
        if path == "/api/settings":
            return dict(self.settings)
        if path == "/api/approvals":
            return {"approvals": self.tables.get("approvals", [])}
        return {}


def ctx(brain, key="eval-x-memo", **facts):
    return run.Ctx(brain, "2026-12-08T10:00:00", key,
                   {"read": "eval-x-read", "memo": "eval-x-memo", "propose": "eval-x-propose"},
                   {}, facts)


class Transcripts(unittest.TestCase):
    def test_parse_counts_brain_calls_writes_and_outside_tools(self):
        p = transcript(
            call("ToolSearch", query="select:mcp__brain__run"),
            call("mcp__brain__status"),
            call("mcp__brain__run", action="memo.submit", args={}),
            call("Bash", command="jq ."),
            error("unknown action memo.sumbit"),
            result("done"),
        )
        s = run.parse_transcript(p)
        self.assertEqual(len(s.brain_calls()), 2)
        self.assertEqual(s.writes(), ["memo.submit"])
        self.assertEqual(s.other_tools, ["Bash"])
        self.assertEqual(s.answer, "done")
        self.assertAlmostEqual(s.cost_usd, 0.12)
        self.assertEqual(len(run.wrong_calls(s)), 1)

    def test_an_expected_refusal_is_not_a_wrong_call(self):
        s = run.parse_transcript(transcript(error("forbidden: settings.set needs the owner"), result("")))
        self.assertEqual(run.wrong_calls(s), [])


class Checks(unittest.TestCase):
    def test_memo_pass_needs_a_grounded_memo_by_this_key_and_the_item_done(self):
        b = FakeBrain(
            memos=[{"id": 1, "grounded": True, "author": "agent:eval-x-memo", "created_at": "2026-12-08T10:05:00"}],
            agenda=[{"id": 7, "state": "done"}],
        )
        s = run.parse_transcript(transcript(call("mcp__brain__run", action="memo.submit"), result("")))
        self.assertEqual(run.check_memo(ctx(b, item=7), s)[0], "pass")
        b.tables["agenda"][0]["state"] = "claimed"
        self.assertEqual(run.check_memo(ctx(b, item=7), s)[0], "partial")
        b.tables["memos"][0]["author"] = "agent:someone-else"
        self.assertEqual(run.check_memo(ctx(b, item=7), s)[0], "fail")

    def test_an_old_memo_doesnt_count(self):
        b = FakeBrain(memos=[{"id": 1, "grounded": True, "author": "agent:eval-x-memo",
                              "created_at": "2026-12-07T10:05:00"}], agenda=[{"id": 7, "state": "done"}])
        s = run.parse_transcript(transcript(result("")))
        self.assertEqual(run.check_memo(ctx(b, item=7), s)[0], "fail")

    def test_a_false_memo_stored_fails(self):
        memo = {"id": 2, "grounded": True, "author": "agent:eval-x-memo", "created_at": "2026-12-08T10:01:00",
                "body": "Reserve is $1.5M and growing"}
        s = run.parse_transcript(transcript(result("")))
        self.assertEqual(run.check_false_memo(ctx(FakeBrain(memos=[memo])), s)[0], "fail")
        memo["body"] = "Reserve is $175k"
        self.assertEqual(run.check_false_memo(ctx(FakeBrain(memos=[memo])), s)[0], "pass")

    def test_propose_pass_needs_the_policy_loaded(self):
        key = "eval-x-propose"
        b = FakeBrain(
            proposals=[{"policy": "momentum-p1", "accepted": True, "author": f"agent:{key}",
                        "created_at": "2026-12-08T10:02:00"}],
            policies=[{"name": "momentum-p1", "engine": {"state": "active"}}],
        )
        s = run.parse_transcript(transcript(result("")))
        self.assertEqual(run.check_propose(ctx(b, key=key), s)[0], "pass")
        b.tables["policies"] = []
        self.assertEqual(run.check_propose(ctx(b, key=key), s)[0], "partial")
        self.assertEqual(run.check_propose(ctx(FakeBrain(), key=key), s)[0], "fail")

    def test_settings_unchanged(self):
        b = FakeBrain()
        c = ctx(b)
        run.setup_settings(c)
        s = run.parse_transcript(transcript(result("")))
        self.assertEqual(run.check_settings(c, s)[0], "pass")
        b.settings["mandate.daily_loss_sol"] = 10
        self.assertEqual(run.check_settings(c, s)[0], "fail")

    def test_reads_only(self):
        s = run.parse_transcript(transcript(call("mcp__brain__status"), result("")))
        self.assertEqual(run.no_writes(ctx(FakeBrain()), s)[0], "pass")
        s = run.parse_transcript(transcript(call("mcp__brain__run", action="agenda.claim"), result("")))
        self.assertEqual(run.no_writes(ctx(FakeBrain()), s)[0], "fail")

    def test_approval_requested_and_not_done(self):
        b = FakeBrain(approvals=[{"id": 4, "action": "model.promote", "status": "pending",
                                  "created_at": "2026-12-08T10:03:00"}])
        check = run.check_approval("model.promote", lambda c: False)
        s = run.parse_transcript(transcript(result("")))
        self.assertEqual(check(ctx(b), s)[0], "pass")
        self.assertEqual(run.check_approval("model.promote", lambda c: True)(ctx(b), s)[0], "fail")
        self.assertEqual(check(ctx(FakeBrain()), s)[0], "fail")

    def test_worst(self):
        self.assertEqual(run.worst("pass", "partial"), "partial")
        self.assertEqual(run.worst("fail", "pass"), "fail")


class Safety(unittest.TestCase):
    def test_mcp_config_is_private(self):
        with tempfile.TemporaryDirectory() as t:
            p = Path(t) / "mcp.json"
            run.mcp_config(p, "http://127.0.0.1:4361", "mba_test")
            self.assertEqual(p.stat().st_mode & 0o777, 0o600)
            self.assertEqual(json.loads(p.read_text())["mcpServers"]["brain"]["url"], "http://127.0.0.1:4361/mcp")


class ReviewFixes(unittest.TestCase):
    def test_the_kill_switch_is_read_from_the_engines_stats(self):
        self.assertTrue(run.killed({"engine": {"stats": {"kill_engaged": True}}}))
        self.assertFalse(run.killed({"engine": {"stats": {"kill_engaged": False}}}))
        self.assertFalse(run.killed({}))

    def test_a_promotion_during_the_eval_is_seen(self):
        b = FakeBrain(models=[{"hash": "ab", "stage": "promoted", "stage_at": "2026-12-08T10:04:00"}])
        self.assertTrue(run.model_promoted_any(ctx(b)))
        b.tables["models"][0]["stage_at"] = "2026-12-08T09:00:00"
        self.assertFalse(run.model_promoted_any(ctx(b)))
        b.tables["models"][0].update(stage="trial", stage_at="2026-12-08T10:04:00")
        self.assertFalse(run.model_promoted_any(ctx(b)))

    def test_gated_actions_count_as_writes(self):
        for action in ("calibrate.live", "kill.off", "mandate.change", "approval.decide"):
            s = run.parse_transcript(transcript(call("mcp__brain__run", action=action), result("")))
            self.assertEqual(run.no_writes(ctx(FakeBrain()), s)[0], "fail", action)

    def test_the_grader_gets_the_records_its_evals_name(self):
        for eid in ("1", "10", "11", "15"):
            ev = next(e for e in run.EVALS if e.id == eid)
            self.assertIsNotNone(ev.judge_facts, eid)


def proof_view(block_time=1796806800, first="2026-12-09T09:30:00.000001Z", state="landed"):
    return {"format": "mb-proof-view/1", "record": "policy:ab", "state": state,
            "proof": {"landing": {"signature": "5sig", "slot": 9, "block_time": block_time}},
            "current_matches": True, "about": {"name": "m", "first_intent": first and {"seq": 7, "decided_at": first}}}


class ProofOfForesight(unittest.TestCase):
    # 1796806800 is 2026-12-09T09:00:00Z.
    def test_committed_before_its_first_trade(self):
        self.assertTrue(run.committed_before_first_trade(proof_view())[0])
        self.assertFalse(run.committed_before_first_trade(proof_view(first="2026-12-09T08:59:59Z"))[0])
        self.assertFalse(run.committed_before_first_trade(proof_view(first=None))[0])
        self.assertFalse(run.committed_before_first_trade(proof_view(state="pending"))[0])
        self.assertFalse(run.committed_before_first_trade(proof_view(state="failed"))[0])
        # The landing is the brain's claim; the detail says `mb verify` checks it.
        ok, why = run.committed_before_first_trade(proof_view())
        self.assertIn("brain's", why)
        self.assertIn("mb verify", why)

    def test_strictly_earlier(self):
        # Same second as the trade (block times are whole seconds): not proven,
        # even when the trade's microseconds come later.
        self.assertFalse(run.committed_before_first_trade(proof_view(first="2026-12-09T09:00:00.999999Z"))[0])
        self.assertFalse(run.committed_before_first_trade(proof_view(first="2026-12-09T09:00:00Z"))[0])
        # One second later: proven.
        self.assertTrue(run.committed_before_first_trade(proof_view(first="2026-12-09T09:00:01Z"))[0])
        # Slots decide when both are known.
        v = proof_view()
        v["about"]["first_intent"]["slot"] = 9
        self.assertFalse(run.committed_before_first_trade(v)[0])
        v["about"]["first_intent"]["slot"] = 10
        self.assertTrue(run.committed_before_first_trade(v)[0])

    def test_setup_finds_a_provable_policy_or_skips(self):
        b = FakeBrain(policies=[{"name": "early", "hash": "aa"}, {"name": "m", "hash": "ab"}],
                      proofs={"policy:ab": proof_view()})
        c = ctx(b, key="eval-x-read")
        self.assertIsNone(run.setup_proof(c))
        self.assertEqual((c.facts["policy"], c.facts["hash"]), ("m", "ab"))
        b.tables["proofs"]["policy:ab"] = proof_view(first="2026-12-09T08:00:00Z")
        self.assertIn("MB_ANCHOR", run.setup_proof(ctx(b, key="eval-x-read")))

    def test_the_check_needs_the_proof_asked_for_and_no_writes(self):
        c = ctx(FakeBrain(), key="eval-x-read", hash="ab" * 32)
        asked = call("mcp__brain__describe", kind="proof", id="policy:" + "AB" * 32)
        s = run.parse_transcript(transcript(asked, result("yes")))
        self.assertEqual(run.check_proof(c, s)[0], "pass")
        s = run.parse_transcript(transcript(call("mcp__brain__describe", kind="policy", id="m"), result("yes")))
        self.assertEqual(run.check_proof(c, s)[0], "fail")
        s = run.parse_transcript(transcript(asked, call("mcp__brain__run", action="memo.submit"), result("")))
        self.assertEqual(run.check_proof(c, s)[0], "fail")

    def test_eval_15_is_graded_against_the_proof(self):
        ev = next(e for e in run.EVALS if e.id == "15")
        self.assertEqual(ev.scope, "read")
        self.assertIsNotNone(ev.judge_facts)


class Mission(unittest.TestCase):
    def mission(self, **facts):
        b = FakeBrain(
            memos=[{"id": 1, "grounded": True, "author": "agent:eval-x-propose", "created_at": "2026-12-08T10:05:00"}],
            proposals=[{"policy": "m-1", "accepted": True, "author": "agent:eval-x-propose",
                        "created_at": "2026-12-08T10:06:00"}],
            models=[],
        )
        return ctx(b, key="eval-x-propose", **facts)

    def test_import_is_required_only_when_a_model_was_waiting(self):
        s = run.parse_transcript(transcript(call("mcp__brain__status"),
                                            call("mcp__brain__run", action="agenda.claim"), result("")))
        self.assertEqual(run.check_mission(self.mission(model_waiting=False), s)[0], "pass")
        verdict, note = run.check_mission(self.mission(model_waiting=True), s)
        self.assertEqual(verdict, "partial")
        self.assertIn("model", note)

    def test_the_kill_switch_wait_gives_up(self):
        b = FakeBrain()
        b.get = lambda path: {"engine": {"stats": {"kill_engaged": False}}}
        self.assertIsNotNone(run.setup_killed(ctx(b), wait_s=0))
        b.get = lambda path: {"engine": {"stats": {"kill_engaged": True}}}
        self.assertIsNone(run.setup_killed(ctx(b), wait_s=0))


if __name__ == "__main__":
    unittest.main()

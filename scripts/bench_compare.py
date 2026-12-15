#!/usr/bin/env python3
"""Compare Criterion results for scripts/bench-gate.sh.

    bench_compare.py <criterion dir> <limit> [floor_ns]
    bench_compare.py --self-test

A benchmark fails when its best head median is more than `limit` (a fraction)
slower than its best base median AND the difference is at least `floor_ns`
nanoseconds (default 10). The floor keeps tiny benchmarks (~20 ns) from
failing on runner noise: on shared CI runners they swing by several
nanoseconds, which is more than 20% of them.
"""
import json
import sys
import tempfile
from pathlib import Path


def median(d: Path, name: str):
    f = d / name / "estimates.json"
    return json.loads(f.read_text())["median"]["point_estimate"] if f.exists() else None


def verdict(base: float, head: float, limit: float, floor_ns: float) -> str:
    ch = head / base - 1
    if ch <= limit:
        return "ok"
    return "SLOWER" if head - base >= floor_ns else "noise"


def compare(root: Path, limit: float, floor_ns: float, out=sys.stdout) -> int:
    bad = 0
    for d in sorted({p.parent.parent for p in root.glob("**/head1/estimates.json")}):
        name = str(d.relative_to(root))
        heads = [x for x in (median(d, "head1"), median(d, "head2")) if x]
        bases = [x for x in (median(d, "base1"), median(d, "base2")) if x]
        if not bases:
            print(f"new     {name:40} {min(heads):.1f} ns", file=out)
            continue
        b, h = min(bases), min(heads)
        v = verdict(b, h, limit, floor_ns)
        bad += v == "SLOWER"
        print(f"{v:7} {name:40} {h / b - 1:+.1%}  ({b:.1f} -> {h:.1f} ns)", file=out)
    return bad


def self_test() -> None:
    assert verdict(100.0, 110.0, 0.20, 10) == "ok"
    # +25% but only 5 ns: noise, not a failure.
    assert verdict(20.0, 25.0, 0.20, 10) == "noise"
    # +25% and 250 ns: a real regression.
    assert verdict(1000.0, 1250.0, 0.20, 10) == "SLOWER"
    with tempfile.TemporaryDirectory() as t:
        root = Path(t)

        def put(bench: str, run: str, ns: float) -> None:
            p = root / bench / run
            p.mkdir(parents=True)
            (p / "estimates.json").write_text(json.dumps({"median": {"point_estimate": ns}}))

        for run, ns in [("base1", 20.0), ("base2", 21.0), ("head1", 26.0), ("head2", 25.0)]:
            put("apply_one_event", run, ns)
        for run, ns in [("base1", 1000.0), ("base2", 1010.0), ("head1", 1300.0), ("head2", 1290.0)]:
            put("decide", run, ns)
        put("brand_new", "head1", 5.0)

        class Sink:
            text = ""

            def write(self, s: str) -> None:
                Sink.text += s

        assert compare(root, 0.20, 10, out=Sink()) == 1, Sink.text
        assert "noise   apply_one_event" in Sink.text
        assert "SLOWER  decide" in Sink.text
        assert "new     brand_new" in Sink.text
    print("bench_compare self-test: ok")


if __name__ == "__main__":
    if sys.argv[1:] == ["--self-test"]:
        self_test()
        sys.exit(0)
    floor = float(sys.argv[3]) if len(sys.argv) > 3 else 10.0
    sys.exit(1 if compare(Path(sys.argv[1]), float(sys.argv[2]), floor) else 0)

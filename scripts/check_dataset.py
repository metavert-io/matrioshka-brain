"""Read a dataset written by `mb dataset export` with Polars and check it
against its manifest. Usage: python scripts/check_dataset.py DIR
Needs: polars (and blake3, optionally, to check file hashes)."""

import json
import sys
from pathlib import Path

import polars as pl


def main(d: Path) -> int:
    m = json.loads((d / "manifest.json").read_text())
    df = pl.read_parquet(d / "features.parquet")
    problems = []

    def check(ok, what):
        print(("ok    " if ok else "FAIL  ") + what)
        if not ok:
            problems.append(what)

    check(m["format"] == "mb-dataset/1", f"format {m['format']}")
    check(df.height == m["rows"], f"rows: parquet {df.height}, manifest {m['rows']}")
    names = [f["name"] for f in m["features"]]
    check(df.columns == ["at", "instrument", "pool", "symbol", *names], f"columns: {len(names)} features in manifest order")
    lo, hi = df["at"].min(), df["at"].max()
    from_us, to_us = m["from_us"], m["to_us"]
    if df.height:
        lo_us = df["at"].dt.epoch("us").min()
        hi_us = df["at"].dt.epoch("us").max()
        check(from_us <= lo_us and hi_us <= to_us, f"time range {lo} .. {hi} inside [{m['from']}, {m['to']}]")
    per = dict(df.group_by("instrument").len().iter_rows())
    want = {i["id"]: i["rows"] for i in m["instruments"]}
    check(per == want, f"rows per instrument for {len(want)} instruments")
    pools = dict(df.select("instrument", "pool").unique().iter_rows())
    check(all(pools.get(i["id"]) == (i["pool"] or None) for i in m["instruments"]), "pool per instrument")
    dupes = df.height - df.select("at", "instrument").unique().height
    check(dupes == 0, f"one row per (at, instrument): {dupes} duplicates")
    ev = (d / "evidence.txt").read_text().split()
    check(len(ev) == m["evidence"]["count"] and ev == sorted(ev), f"evidence: {len(ev)} hashes, sorted")
    try:
        import blake3
    except ImportError:
        print("skip  file hashes (pip install blake3 to check them)")
    else:
        for f in m["files"]:
            h = blake3.blake3((d / f["path"]).read_bytes()).hexdigest()
            check(h == f["blake3"], f"blake3 of {f['path']}")
        h = blake3.blake3((d / "evidence.txt").read_bytes()).hexdigest()
        check(h == m["evidence"]["blake3"], "blake3 of evidence.txt")
    filled = {c: round(1 - df[c].null_count() / max(df.height, 1), 3) for c in names}
    print("share of rows with a value:", json.dumps(filled))
    print(f"registry {m['registry'][:16]}…  replay digest {m['replay']['digest'][:16]}…  commit {m['git_commit']}")
    return 1 if problems else 0


if __name__ == "__main__":
    sys.exit(main(Path(sys.argv[1])))

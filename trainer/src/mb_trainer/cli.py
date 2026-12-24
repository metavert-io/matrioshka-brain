"""`python -m mb_trainer` (or `mb-trainer`): train, pairs, fixture, hash."""

from __future__ import annotations

import argparse
import json
import sys
from pathlib import Path

from . import artifact, fixture, labels, pairs, train

HERE = Path(__file__).resolve().parent
TRAINER = HERE.parent.parent  # trainer/


def _commit(arg: str) -> str | None:
    if arg == "none":
        return None
    if arg == "auto":
        return train.git_commit(TRAINER)
    return arg


def cmd_train(a: argparse.Namespace) -> int:
    lab = labels.load(a.labels)
    res = train.run(
        lab,
        Path(a.out),
        name=a.name,
        seed=a.seed,
        n_folds=a.folds,
        holdout=a.holdout,
        rounds=a.rounds,
        commit=_commit(a.commit),
        force=a.force,
    )
    if a.json:
        print(json.dumps(res.report, indent=2))
    else:
        print(train.format_report(res.report))
        print(f"wrote {res.artifact_dir}")
    if a.expect_hash:
        want = Path(a.expect_hash).read_text().split()[0]
        if want != res.hash:
            print(f"artifact hash {res.hash} differs from the expected {want} ({a.expect_hash})", file=sys.stderr)
            return 1
        if not a.json:
            print(f"matches {a.expect_hash}")
    return 0


def cmd_pairs(a: argparse.Namespace) -> int:
    ex = pairs.load(a.pairs)
    res = pairs.run(
        ex,
        Path(a.out),
        name=a.name,
        seed=a.seed,
        rounds=a.rounds,
        calib=a.calib,
        commit=_commit(a.commit),
        force=a.force,
    )
    if a.json:
        print(json.dumps(res.report, indent=2))
    else:
        print(pairs.format_report(res.report))
        print(f"wrote {res.artifact_dir}")
    if a.expect_hash:
        want = Path(a.expect_hash).read_text().split()[0]
        if want != res.hash:
            print(f"artifact hash {res.hash} differs from the expected {want} ({a.expect_hash})", file=sys.stderr)
            return 1
        if not a.json:
            print(f"matches {a.expect_hash}")
    return 0


def cmd_fixture(a: argparse.Namespace) -> int:
    fixture.write(Path(a.out), steps=a.steps, seed=a.seed)
    print(f"wrote {a.out} and {labels.sidecar_path(Path(a.out))}")
    return 0


def cmd_hash(a: argparse.Namespace) -> int:
    print(artifact.hash_dir(Path(a.dir)))
    return 0


def main(argv: list[str] | None = None) -> int:
    p = argparse.ArgumentParser(prog="mb-trainer", description=__doc__)
    sub = p.add_subparsers(dest="cmd", required=True)

    t = sub.add_parser("train", help="train on a label export and write an artifact")
    t.add_argument("--labels", required=True, help="label export (.csv or .csv.gz with its .meta.json)")
    t.add_argument("--out", required=True, help="output directory: model/ (the artifact) and report.json")
    t.add_argument("--name", default="gbdt-net-positive")
    t.add_argument("--seed", type=int, default=train.DEFAULTS["seed"])
    t.add_argument("--folds", type=int, default=train.DEFAULTS["folds"])
    t.add_argument("--holdout", type=float, default=train.DEFAULTS["holdout"])
    t.add_argument("--rounds", type=int, default=train.DEFAULTS["rounds"])
    t.add_argument(
        "--commit",
        default="auto",
        help="git commit for the manifest: auto (HEAD, -dirty if trainer/ has changes), none, or a value",
    )
    t.add_argument("--force", action="store_true", help="replace --out if it exists")
    t.add_argument("--expect-hash", help="file whose first word is the expected artifact hash")
    t.add_argument("--json", action="store_true", help="print the report as JSON")
    t.set_defaults(fn=cmd_train)

    pp = sub.add_parser("pairs", help="train Wallet Forensics' pairwise model on a pairs export (mb-pairs/1)")
    pp.add_argument("--pairs", required=True, help="pairs export (.csv or .csv.gz with its .meta.json)")
    pp.add_argument("--out", required=True, help="output directory: model/ (the artifact) and report.json")
    pp.add_argument("--name", default="forensics-pair")
    pp.add_argument("--seed", type=int, default=pairs.DEFAULTS["seed"])
    pp.add_argument("--rounds", type=int, default=pairs.DEFAULTS["rounds"])
    pp.add_argument("--calib", type=float, default=pairs.DEFAULTS["calib"],
                    help="share of the fit rows, the latest by time, held out for Platt scaling")
    pp.add_argument("--commit", default="auto",
                    help="git commit for the manifest: auto (HEAD, -dirty if trainer/ has changes), none, or a value")
    pp.add_argument("--force", action="store_true", help="replace --out if it exists")
    pp.add_argument("--expect-hash", help="file whose first word is the expected artifact hash")
    pp.add_argument("--json", action="store_true", help="print the report as JSON")
    pp.set_defaults(fn=cmd_pairs)

    f = sub.add_parser("fixture", help="write the synthetic fixture export")
    f.add_argument("--out", required=True)
    f.add_argument("--steps", type=int, default=1200)
    f.add_argument("--seed", type=int, default=20261207)
    f.set_defaults(fn=cmd_fixture)

    h = sub.add_parser("hash", help="print an artifact directory's hash")
    h.add_argument("dir")
    h.set_defaults(fn=cmd_hash)

    a = p.parse_args(argv)
    try:
        return a.fn(a)
    except (labels.LabelError, pairs.PairsError, train.folds.FoldError, artifact.ExportError, FileExistsError) as e:
        print(f"error: {e}", file=sys.stderr)
        return 2


if __name__ == "__main__":
    sys.exit(main())

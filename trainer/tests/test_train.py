import json
import tomllib
from pathlib import Path

import numpy as np
import pytest

from mb_trainer import artifact, cli, labels, train

FIXTURES = Path(__file__).resolve().parent.parent / "fixtures"
CSV = FIXTURES / "labels.csv.gz"


@pytest.fixture(scope="module")
def lab():
    return labels.load(CSV)


@pytest.fixture(scope="module")
def first(lab, tmp_path_factory):
    out = tmp_path_factory.mktemp("a") / "run"
    return train.run(lab, out, name="fixture")


def test_same_data_and_seed_give_the_same_bytes(lab, first, tmp_path):
    second = train.run(lab, tmp_path / "run", name="fixture")
    assert second.hash == first.hash
    for f in (artifact.MANIFEST_FILE, artifact.MODEL_FILE, artifact.TEST_VECTORS_FILE):
        assert (first.artifact_dir / f).read_bytes() == (second.artifact_dir / f).read_bytes()
    assert artifact.hash_dir(second.artifact_dir) == second.hash


def test_fixture_hash_matches_the_committed_one(tmp_path):
    """What CI checks: the fixture trained with the commit left out gives the
    committed artifact, byte for byte."""
    out = tmp_path / "run"
    rc = cli.main([
        "train", "--labels", str(CSV), "--out", str(out), "--commit", "none",
        "--expect-hash", str(FIXTURES / "expected_hash.txt"),
    ])
    assert rc == 0
    for f in (artifact.MANIFEST_FILE, artifact.MODEL_FILE, artifact.TEST_VECTORS_FILE):
        assert (out / "model" / f).read_bytes() == (FIXTURES / "model" / f).read_bytes()


def test_expect_hash_mismatch_fails(tmp_path):
    bad = tmp_path / "h.txt"
    bad.write_text("0" * 64 + "\n")
    rc = cli.main(["train", "--labels", str(CSV), "--out", str(tmp_path / "o"), "--commit", "none",
                   "--expect-hash", str(bad)])
    assert rc == 1


def test_inputs_change_the_hash(lab, first, tmp_path):
    other = train.run(lab, tmp_path / "rounds", name="fixture", rounds=60)
    assert other.hash != first.hash
    named = train.run(lab, tmp_path / "commit", name="fixture", commit="abc123")
    assert named.hash != first.hash
    m = tomllib.loads((named.artifact_dir / artifact.MANIFEST_FILE).read_text())
    assert m["provenance"]["commit"] == "abc123"


def test_planted_signal_is_found(first):
    rep = first.report
    assert rep["held_out"]["auc"] > 0.65
    assert all(f["auc"] > 0.6 for f in rep["folds"])
    assert rep["theta"]["profitable_on_validation"]
    assert rep["held_out"]["at_theta"]["net"] > 0


def test_manifest_and_vectors(lab, first):
    m = tomllib.loads((first.artifact_dir / artifact.MANIFEST_FILE).read_text())
    assert m["contract"] == 1 and m["format"] == "gbdt" and m["output"] == "probability"
    assert m["inputs"] == list(lab.features)
    assert m["registry_hash"] == lab.meta.registry_hash
    p = m["provenance"]
    assert p["dataset_hash"] == lab.data_hash
    assert p["rows"] == len(lab)
    assert p["embargo_us"] == lab.meta.max_hold_us
    assert p["threshold"] == first.report["theta"]["value"]
    assert p["currency"] == "SOL"
    assert p["libraries"]["lightgbm"] == "4.7.0"
    assert json.loads(p["params"])["deterministic"] is True
    assert "commit" not in p  # train.run default: none given

    tv = json.loads((first.artifact_dir / artifact.TEST_VECTORS_FILE).read_text())
    rows = tv["rows"]
    assert tv["tolerance"] == train.TOLERANCE
    assert any(all(v is None for v in r["x"]) for r in rows)
    for j in range(len(lab.features)):
        assert any(r["x"][j] is None for r in rows)
    xs = np.array([[np.nan if v is None else v for v in r["x"]] for r in rows])
    ys = np.array([r["y"] for r in rows])
    assert ((ys > 0) & (ys < 1)).all()
    assert len(np.unique(ys)) > 10
    assert xs.shape == (len(rows), len(lab.features))


def test_out_dir_is_not_replaced_without_force(lab, first):
    with pytest.raises(FileExistsError):
        train.run(lab, first.artifact_dir.parent, name="fixture")

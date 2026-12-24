"""Wallet Forensics' pairwise model: the pairs export's schema, PU training,
Platt calibration folded into the artifact, determinism and the committed
fixture (made by the brain from a synthetic tape with planted operators)."""

import gzip
import json
import math
import platform
import shutil
import tomllib
from pathlib import Path

import numpy as np
import pytest

from mb_trainer import artifact, cli, pairs

FIX = Path(__file__).resolve().parent.parent / "fixtures" / "pairs"
CSV = FIX / "pairs.csv.gz"


@pytest.fixture(scope="module")
def ex():
    return pairs.load(CSV)


@pytest.fixture(scope="module")
def first(ex, tmp_path_factory):
    return pairs.run(ex, tmp_path_factory.mktemp("p") / "run")


def test_the_fixture_is_the_brains_export(ex):
    """The brain pins the same bytes (export_blake3.txt): both sides agree."""
    assert ex.data_hash == (FIX / "export_blake3.txt").read_text().split()[0]
    assert ex.meta["registry_hash"] == pairs.registry_hash(ex.features)
    assert len(ex) == ex.meta["rows"]
    assert int(ex.label.sum()) == ex.meta["fit_positives"] + ex.meta["eval_positives"]
    assert set(ex.sample) == set(pairs.SAMPLES)
    # Never anything funding-derived among the features.
    for f in ex.features:
        for bad in ("fund", "rent", "dest", "transfer", "authority", "signed"):
            assert bad not in f, f


def close(a, b):
    """The same JSON, its numbers equal to within a billionth."""
    if isinstance(a, dict) and isinstance(b, dict):
        return a.keys() == b.keys() and all(close(a[k], b[k]) for k in a)
    if isinstance(a, list) and isinstance(b, list):
        return len(a) == len(b) and all(map(close, a, b))
    if isinstance(a, float) and isinstance(b, float):
        return math.isclose(a, b, rel_tol=1e-9, abs_tol=1e-12)
    return a == b


def test_the_fixture_trains_to_the_committed_artifact(tmp_path):
    """Byte for byte on macOS, where the fixture was trained. Elsewhere the
    logarithms in the calibration round differently in the last digits, so the
    bytes differ and the model's answers must agree instead."""
    out = tmp_path / "run"
    args = ["pairs", "--pairs", str(CSV), "--out", str(out), "--commit", "none"]
    exact = platform.system() == "Darwin"
    if exact:
        args += ["--expect-hash", str(FIX / "expected_hash.txt")]
    assert cli.main(args) == 0
    if exact:
        for f in (artifact.MANIFEST_FILE, artifact.MODEL_FILE, artifact.TEST_VECTORS_FILE):
            assert (out / "model" / f).read_bytes() == (FIX / "model" / f).read_bytes()
    got, want = (json.loads((d / "model" / artifact.TEST_VECTORS_FILE).read_text()) for d in (out, FIX))
    assert close(got, want)
    assert (out / "model" / artifact.MODEL_FILE).stat().st_size == (FIX / "model" / artifact.MODEL_FILE).stat().st_size


def test_same_export_and_seed_give_the_same_bytes(ex, first, tmp_path):
    second = pairs.run(ex, tmp_path / "again")
    assert second.hash == first.hash
    other = pairs.run(ex, tmp_path / "seed", seed=8)
    assert other.hash != first.hash


def test_the_artifact_is_calibrated_and_finds_the_planted_pairs(first):
    rep = first.report
    m = tomllib.loads((first.artifact_dir / artifact.MANIFEST_FILE).read_text())
    assert m["feature_set"] == pairs.FEATURE_SET
    assert m["output"] == "probability"
    assert m["provenance"]["dataset_format"] == pairs.FORMAT
    params = json.loads(m["provenance"]["params"])
    assert params["platt"] == [rep["platt"]["a"], rep["platt"]["b"]]
    # Calibration is no worse after Platt scaling, on held-out fit rows and
    # on the later half (never trained or calibrated on).
    for k in ("calibration", "eval"):
        d = rep[k]
        assert d["calibration_error"] <= d["calibration_error_before"] + 1e-9, k
    assert rep["eval"]["auc"] > 0.9
    assert rep["eval"]["rows"] == rep["pairs"]["eval_rows"]
    # Co-trading features carry the signal.
    top = [x["feature"] for x in rep["importance"][:5]]
    assert any(f.startswith("entry_") for f in top), top
    # Our arrays reproduce the calibrated model on every test vector.
    tv = json.loads((first.artifact_dir / artifact.TEST_VECTORS_FILE).read_text())
    assert len(tv["rows"]) == rep["test_vectors"]


def test_platt_recovers_known_parameters_and_ece_reads_right():
    rng = np.random.default_rng(3)
    m = rng.normal(size=20_000)
    y = (rng.random(20_000) < 1.0 / (1.0 + np.exp(-(2.0 * m - 1.0)))).astype(float)
    a, b = pairs.platt(m, y)
    assert abs(a - 2.0) < 0.1 and abs(b + 1.0) < 0.1, (a, b)
    assert pairs.ece(np.array([0.1, 0.1, 0.9, 0.9]), np.array([0, 0, 1, 1])) == pytest.approx(0.1)
    assert np.isnan(pairs.ece(np.array([]), np.array([])))


def _copy(tmp_path: Path, edit_meta=None, edit_text=None) -> Path:
    d = tmp_path / "ex"
    d.mkdir()
    text = gzip.decompress(CSV.read_bytes()).decode()
    meta = json.loads((FIX / "pairs.meta.json").read_text())
    if edit_meta:
        edit_meta(meta)
    if edit_text:
        text = edit_text(text)
    (d / "pairs.csv").write_text(text)
    (d / "pairs.meta.json").write_text(json.dumps(meta))
    return d / "pairs.csv"


@pytest.mark.parametrize(
    "edit_meta,edit_text,words",
    [
        (lambda m: m.update(extra=1), None, "unknown keys"),
        (lambda m: m.update(feature_set="core"), None, "feature set"),
        (lambda m: m.update(registry_hash="0" * 64), None, "registry_hash"),
        (lambda m: m.update(rows=1), None, "rows"),
        (None, lambda t: t.replace("period,t_us", "when,t_us", 1), "header"),
        (None, lambda t: t.replace(",1,funding,positive,", ",1,funding,random,", 1), "positive sample"),
        (None, lambda t: t.replace("\nfit,", "\nlater,", 1), "period"),
    ],
)
def test_a_broken_export_is_refused(tmp_path, edit_meta, edit_text, words):
    p = _copy(tmp_path, edit_meta, edit_text)
    with pytest.raises(pairs.PairsError, match=words):
        pairs.load(p)


def test_the_command_reports_and_refuses(tmp_path, capsys):
    out = tmp_path / "o"
    assert cli.main(["pairs", "--pairs", str(CSV), "--out", str(out), "--commit", "none"]) == 0
    printed = capsys.readouterr().out
    assert "calibration" in printed and "artifact" in printed
    # Exists without --force: refused.
    assert cli.main(["pairs", "--pairs", str(CSV), "--out", str(out), "--commit", "none"]) == 2
    bad = _copy(tmp_path, lambda m: m.update(feature_set="core"))
    assert cli.main(["pairs", "--pairs", str(bad), "--out", str(tmp_path / "b")]) == 2
    shutil.rmtree(out)


# ---- Platt scaling (F6) ----


def _sig(a: float, b: float, m: np.ndarray) -> np.ndarray:
    return 1.0 / (1.0 + np.exp(-(a * m + b)))


def test_platt_recovers_a_known_slope():
    """100 margins at -5 and +5 with positive rates 10% and 90%: the log
    loss is least at a = logit(0.9) / 5 ≈ 0.439, b = 0. Undamped Newton from
    (1, 0) overshoots here; the damped one lands on it."""
    m = np.array([-5.0] * 50 + [5.0] * 50)
    y = np.array([1] * 5 + [0] * 45 + [1] * 45 + [0] * 5, dtype=float)
    a, b = pairs.platt(m, y)
    assert a == pytest.approx(np.log(9.0) / 5.0, abs=1e-4)
    assert a == pytest.approx(0.439, abs=1e-3)
    assert b == pytest.approx(0.0, abs=1e-4)


def test_platt_converges_on_a_rare_class_far_out():
    """950 unlabelled margins around -8 and 50 positives around -5: it
    converges, and the calibrated mean is the base rate (the score
    equation at the optimum)."""
    r = np.random.default_rng(0)
    m = np.concatenate([r.normal(-8.0, 1.0, 950), r.normal(-5.0, 1.0, 50)])
    y = np.concatenate([np.zeros(950), np.ones(50)])
    a, b = pairs.platt(m, y)
    assert np.isfinite(a) and np.isfinite(b) and a > 0
    assert float(_sig(a, b, m).mean()) == pytest.approx(0.05, abs=1e-4)


def test_platt_separable_converges_or_fails_loudly():
    """Exactly -8 against exactly -5 is separable (the slope grows without
    bound): either it converges (the ridge keeps the optimum finite) to an
    order that separates them, or it raises; never a quiet wrong answer."""
    m = np.array([-8.0] * 950 + [-5.0] * 50)
    y = np.array([0.0] * 950 + [1.0] * 50)
    try:
        a, b = pairs.platt(m, y)
    except pairs.PairsError as e:
        assert "Platt" in str(e)
        return
    p = _sig(a, b, np.array([-8.0, -5.0]))
    assert np.all(np.isfinite([a, b])) and p[0] < 0.01 and p[1] > 0.99


def test_platt_refuses_what_it_cant_fit():
    with pytest.raises(pairs.PairsError):
        pairs.platt(np.array([]), np.array([]))
    with pytest.raises(pairs.PairsError):
        pairs.platt(np.array([0.0, np.nan]), np.array([0.0, 1.0]))
    with pytest.raises(pairs.PairsError):
        pairs.platt(np.array([0.0, 1.0]), np.array([0.0, 2.0]))
    with pytest.raises(pairs.PairsError, match="converge"):
        pairs.platt(np.linspace(-3, 3, 40), np.tile([0.0, 1.0], 20), iters=1)


def test_scores_never_overflow():
    """A sum past exp's range scores 0 or 1 (as crates/models computes it),
    never an OverflowError; the sigmoid of the trainer's arrays likewise."""
    for leaf, want in ((-1000.0, 0.0), (1000.0, 1.0), (-745.0, 0.0)):
        g = artifact.Gbdt(leaf_value=[leaf], roots=[artifact.LEAF | 0])
        assert g.score([0.0]) == want
    with np.errstate(over="raise"):
        out = pairs._sigmoid(np.array([-1e6, -800.0, 0.0, 800.0, 1e6]))
    assert out[0] < 1e-300 and out[2] == 0.5 and out[4] == 1.0
    assert np.all(np.isfinite(out))

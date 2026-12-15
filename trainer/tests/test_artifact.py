import math
import tomllib

import lightgbm as lgb
import numpy as np
import pytest

from mb_trainer import artifact, train
from mb_trainer.artifact import LEAF, Gbdt

NAN = math.nan


def small_forest() -> Gbdt:
    """`small_forest` in crates/models/src/tests/models.rs."""
    return Gbdt(
        feature=[0, 1],
        threshold=[1.0, 0.0],
        left=[LEAF, LEAF | 1],
        right=[1, LEAF | 2],
        default_left=[True, False],
        leaf_value=[1.0, 2.0, 3.0, 0.25],
        roots=[0, LEAF | 3],
        base_score=0.5,
        link=artifact.LINK_IDENTITY,
    )


def test_scorer_matches_the_rust_cases():
    f = small_forest()
    assert f.score([0.5, 9.0]) == 1.75
    assert f.score([1.0, 9.0]) == 1.75  # equal to the threshold goes left
    assert f.score([2.0, -1.0]) == 2.75
    assert f.score([2.0, 1.0]) == 3.75
    assert f.score([NAN, 9.0]) == 1.75
    assert f.score([2.0, NAN]) == 3.75
    assert f.score([2.0]) == 3.75  # past the end reads as NaN


def test_postcard_encoding():
    out = bytearray()
    artifact._varint(out, 300)
    assert bytes(out) == b"\xac\x02"
    out = bytearray()
    artifact._varint(out, LEAF | 3)
    assert bytes(out) == b"\x83\x80\x80\x80\x08"
    b = small_forest().encode()
    # feature: len 2, 0, 1
    assert b[:3] == b"\x02\x00\x01"
    # threshold: len 2, 1.0, 0.0 as f64 little-endian
    assert b[3:20] == b"\x02" + np.array([1.0, 0.0], "<f8").tobytes()
    # The link variant is the last byte; base_score precedes it.
    assert b[-1] == artifact.LINK_IDENTITY
    assert b[-9:-1] == np.array([0.5], "<f8").tobytes()


def test_hash_matches_rust_pin():
    # PIN_MANIFEST / PIN_VECTORS / PIN_HASH in crates/models/src/tests/artifact.rs.
    manifest = (
        'contract = 1\nname = "pin"\nformat = "rules"\ninputs = ["f1", "f2"]\n'
        'feature_set = "core"\nregistry_hash = "0"\noutput = "score"\nexpr = "f1 > f2"\n'
    )
    vectors = '{"rows": [{"x": [2, 1], "y": 1}, {"x": [null, 1], "y": 0}], "tolerance": 0}'
    h = artifact.hash_files(manifest.encode(), None, vectors.encode())
    assert h == "4a8bb2a4391a858e217a75295c325996d6b82b6b90d0dae5f24cafcdf5cf46a9"
    assert artifact.hash_files(manifest.encode(), b"", vectors.encode()) != h


def test_manifest_toml_parses():
    text = artifact.manifest_toml(
        {"contract": 1, "name": 'a "quoted" name', "inputs": ["x", "y"], "skip": None},
        {"threshold": 0.41, "rows": 10, "params": '{"a":1}', "tiny": 1e-05, "whole": 2.0},
        {"lightgbm": "4.7.0"},
    )
    d = tomllib.loads(text)
    assert d["name"] == 'a "quoted" name'
    assert "skip" not in d
    p = d["provenance"]
    assert p["threshold"] == 0.41 and p["tiny"] == 1e-05 and isinstance(p["whole"], float)
    assert p["params"] == '{"a":1}'
    assert p["libraries"] == {"lightgbm": "4.7.0"}


def test_test_vectors_write_nan_as_null():
    b = artifact.test_vectors_json(np.array([[1.0, NAN]]), np.array([0.25]), 1e-12)
    assert b"null" in b
    with pytest.raises(artifact.ExportError):
        artifact.test_vectors_json(np.array([[math.inf]]), np.array([0.25]), 1e-12)


def _data(seed=3, n=600):
    rng = np.random.default_rng(seed)
    x = rng.normal(size=(n, 3))
    x[rng.random(n) < 0.2, 1] = NAN  # feature 1 has NaN: missing type NaN
    # Feature 0 never NaN (missing type None); push its splits below and
    # above zero.
    y = ((x[:, 0] > -0.4) & (np.nan_to_num(x[:, 1], nan=1.0) > 0) | (x[:, 2] > 1.2)).astype(float)
    return x, y


def _fit(x, y, **extra):
    p = {**train.lgb_params(1), "num_leaves": 7, "min_data_in_leaf": 10, **extra}
    ds = lgb.Dataset(x, label=y, params=p, categorical_feature=[])
    return lgb.train(p, ds, num_boost_round=20)


def test_conversion_agrees_with_lightgbm_bit_for_bit_with_nan():
    x, y = _data()
    b = _fit(x, y)
    dump = b.dump_model()
    kinds = {
        n["missing_type"]
        for t in dump["tree_info"]
        for n in _nodes(t["tree_structure"])
    }
    assert kinds == {"None", "NaN"}, kinds
    g = artifact.convert(dump, 3)
    rng = np.random.default_rng(9)
    probe = rng.normal(size=(300, 3))
    probe[rng.random(300) < 0.3, 0] = NAN  # NaN where training had none
    probe[rng.random(300) < 0.3, 1] = NAN
    probe[rng.random(300) < 0.3, 2] = NAN
    # Exactly on thresholds, and zero (where LightGBM sends a missing-type
    # None NaN).
    for n, f in enumerate(g.feature[:20]):
        r = np.array([0.1, 0.2, 0.3])
        r[f] = g.threshold[n]
        probe = np.vstack([probe, r])
    probe = np.vstack([probe, np.zeros(3), np.full(3, NAN)])
    # LightGBM's near-zero band, |x| <= 1e-35f, reads as 0.0.
    k = artifact.K_ZERO
    for v in (k, -k, 1e-40, -1e-40, -0.0, math.nextafter(k, 1.0), math.nextafter(-k, -1.0)):
        for j in range(3):
            r = np.array([0.1, 0.2, 0.3])
            r[j] = v
            probe = np.vstack([probe, r])
    want = b.predict(probe, num_threads=1)
    got = np.array([g.score(r) for r in probe])
    assert (got == want).all(), np.abs(got - want).max()


def test_effective_threshold():
    k = artifact.K_ZERO
    below = math.nextafter(-k, -math.inf)
    for t, want in [(1.5, 1.5), (k, k), (0.0, k), (k / 2, k), (-k / 2, below), (-k, below), (-1.0, -1.0)]:
        assert artifact.effective_threshold(t) == want, t
    # The rule, checked against LightGBM's reading of each input.
    def lgb_left(v, t):
        return (0.0 if abs(v) <= k else v) <= t

    vals = [-1.0, below, -k, -1e-40, -0.0, 0.0, 1e-40, k, math.nextafter(k, 1.0), 1.0]
    for t in (-1.0, below, -k, -k / 2, 0.0, k / 2, k, 1.0):
        for v in vals:
            assert (v <= artifact.effective_threshold(t)) == lgb_left(v, t), (t, v)


def _nodes(n):
    if "split_feature" in n:
        yield n
        yield from _nodes(n["left_child"])
        yield from _nodes(n["right_child"])


def test_unsupported_models_are_refused():
    x, y = _data()
    with pytest.raises(artifact.ExportError, match="missing_type"):
        artifact.convert(_fit(x, y, zero_as_missing=True).dump_model(), 3)
    xc = x.copy()
    xc[:, 2] = np.floor(np.abs(xc[:, 2]) * 3)
    b = lgb.train(
        {**train.lgb_params(1), "num_leaves": 7, "min_data_in_leaf": 5, "min_data_per_group": 5, "cat_smooth": 1},
        lgb.Dataset(xc, label=(xc[:, 2] == 1).astype(float), categorical_feature=[2]),
        num_boost_round=5,
    )
    with pytest.raises(artifact.ExportError, match="categorical"):
        artifact.convert(b.dump_model(), 3)
    reg = lgb.train(
        {**train.lgb_params(1), "objective": "regression"},
        lgb.Dataset(x, label=y),
        num_boost_round=2,
    )
    with pytest.raises(artifact.ExportError, match="objective"):
        artifact.convert(reg.dump_model(), 3)


def test_children_come_after_parents():
    x, y = _data()
    g = artifact.convert(_fit(x, y).dump_model(), 3)
    for i, (l, r) in enumerate(zip(g.left, g.right)):
        for c in (l, r):
            if not c & LEAF:
                assert c > i

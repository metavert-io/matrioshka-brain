"""Writing mb-models artifacts (crates/models/src/artifact.rs, contract 1).

An artifact is a directory of three files:
- `manifest.toml`: the manifest (see `Manifest` in artifact.rs);
- `model.bin`: the `Gbdt` struct (crates/models/src/gbdt.rs) encoded with
  postcard;
- `test_vectors.json`: `{"rows": [{"x": [...], "y": ...}], "tolerance": t}`,
  NaN written as null.

Its hash is blake3 over the three files (`hash_files` in artifact.rs).

## From LightGBM to our arrays

Our scorer goes left when `x <= threshold`, and a NaN goes left when
`default_left` is set; the score is `sigmoid(base_score + Σ leaves)`, summed
in tree order. LightGBM's numerical decision (`Tree::NumericalDecision`) is
the same for nodes with `missing_type = NaN`. For `missing_type = None` (the
feature had no missing values in training) LightGBM first turns a NaN into
0.0 and compares it, so we set `default_left = (0.0 <= threshold)` there,
which gives the same branch. LightGBM also reads any input with
|x| <= 1e-35 as 0.0; thresholds inside that band are moved to its edge
(`effective_threshold`) so raw inputs branch the same way. `missing_type = Zero` (zero treated as missing),
categorical splits, linear trees and multiclass models have no equivalent in
our format: training parameters rule them out (`zero_as_missing=False`, no
categorical features, `linear_tree=False`, binary objective) and `convert`
refuses them if they appear anyway.
"""

from __future__ import annotations

import json
import math
import struct
from dataclasses import dataclass, field
from pathlib import Path

import blake3
import numpy as np

CONTRACT = 1
MANIFEST_FILE = "manifest.toml"
MODEL_FILE = "model.bin"
TEST_VECTORS_FILE = "test_vectors.json"
LEAF = 1 << 31

LINK_IDENTITY = 0
LINK_SIGMOID = 1


class ExportError(ValueError):
    pass


@dataclass
class Gbdt:
    """Mirror of `mb_models::Gbdt`."""

    feature: list[int] = field(default_factory=list)
    threshold: list[float] = field(default_factory=list)
    left: list[int] = field(default_factory=list)
    right: list[int] = field(default_factory=list)
    default_left: list[bool] = field(default_factory=list)
    leaf_value: list[float] = field(default_factory=list)
    roots: list[int] = field(default_factory=list)
    base_score: float = 0.0
    link: int = LINK_SIGMOID

    def score(self, x) -> float:
        """Scores one row exactly as crates/models does."""
        s = self.base_score
        for root in self.roots:
            r = root
            while not r & LEAF:
                f = self.feature[r]
                v = float(x[f]) if f < len(x) else math.nan
                go_left = (v <= self.threshold[r]) or (math.isnan(v) and self.default_left[r])
                r = self.left[r] if go_left else self.right[r]
            s += self.leaf_value[r & ~LEAF]
        if self.link == LINK_SIGMOID:
            # As crates/models computes it: exp overflowing to infinity
            # gives 0 (Python raises instead, so catch it).
            try:
                e = math.exp(-s)
            except OverflowError:
                e = math.inf
            return 1.0 / (1.0 + e)
        return s

    def encode(self) -> bytes:
        """postcard encoding of the struct (fields in declaration order)."""
        out = bytearray()
        _seq(out, self.feature, _varint)
        _seq(out, self.threshold, _f64)
        _seq(out, self.left, _varint)
        _seq(out, self.right, _varint)
        _seq(out, self.default_left, lambda o, b: o.append(1 if b else 0))
        _seq(out, self.leaf_value, _f64)
        _seq(out, self.roots, _varint)
        _f64(out, self.base_score)
        _varint(out, self.link)  # enum variant index
        return bytes(out)


def _varint(out: bytearray, v: int) -> None:
    if v < 0:
        raise ExportError("postcard varint must not be negative")
    while True:
        b = v & 0x7F
        v >>= 7
        if v:
            out.append(b | 0x80)
        else:
            out.append(b)
            return


def _f64(out: bytearray, v: float) -> None:
    out += struct.pack("<d", v)


def _seq(out: bytearray, items, put) -> None:
    _varint(out, len(items))
    for it in items:
        put(out, it)


# LightGBM's `kZeroThreshold` (the float 1e-35f, widened to double).
K_ZERO = float(np.float32(1e-35))


def effective_threshold(t: float) -> float:
    """The threshold that makes our raw `x <= t'` agree with LightGBM.

    LightGBM reads any input with |x| <= K_ZERO as exactly 0.0 (its dense-row
    reader drops such values as zeros) and then compares `0.0 <= t`. The set
    of inputs that go left is therefore:
    - `x <= t` when t >= K_ZERO or t < -K_ZERO (the tiny band falls on the
      same side as 0.0 anyway);
    - `x <= K_ZERO` when 0 <= t < K_ZERO (0.0 goes left, so the whole band
      does);
    - `x < -K_ZERO` when -K_ZERO <= t < 0 (0.0 goes right, so the whole band
      does).
    LightGBM puts thresholds at exactly ±K_ZERO when a split separates zero
    from its neighbours, so the last two cases are common.
    """
    if t >= K_ZERO or t < -K_ZERO:
        return t
    if t >= 0.0:
        return K_ZERO
    return math.nextafter(-K_ZERO, -math.inf)


def convert(dump: dict, n_features: int) -> Gbdt:
    """Converts LightGBM's `Booster.dump_model()` to our arrays."""
    if dump.get("num_class") != 1 or dump.get("num_tree_per_iteration") != 1:
        raise ExportError("only single-output models are supported")
    if dump.get("objective") != "binary sigmoid:1":
        raise ExportError(f"objective {dump.get('objective')!r}: need 'binary sigmoid:1'")
    if dump.get("average_output"):
        raise ExportError("averaged output (random forest mode) is not supported")
    if dump.get("max_feature_idx", -1) >= n_features:
        raise ExportError("model uses more features than the export has")
    g = Gbdt(link=LINK_SIGMOID, base_score=0.0)

    def visit(node: dict) -> int:
        if "leaf_value" in node and "split_feature" not in node:
            v = float(node["leaf_value"])
            if not math.isfinite(v):
                raise ExportError("non-finite leaf value")
            g.leaf_value.append(v)
            return LEAF | (len(g.leaf_value) - 1)
        if node.get("decision_type") != "<=":
            raise ExportError(f"split type {node.get('decision_type')!r} (categorical) is not supported")
        missing = node.get("missing_type")
        thr = float(node["threshold"])
        if not math.isfinite(thr):
            raise ExportError("non-finite threshold")
        if missing == "NaN":
            dl = bool(node["default_left"])
        elif missing == "None":
            # LightGBM maps NaN to 0.0 before comparing.
            dl = 0.0 <= thr
        else:
            raise ExportError(f"missing_type {missing!r} is not supported")
        i = len(g.feature)
        g.feature.append(int(node["split_feature"]))
        g.threshold.append(effective_threshold(thr))
        g.default_left.append(dl)
        g.left.append(0)
        g.right.append(0)
        # Pre-order: children get larger indices than their parent.
        g.left[i] = visit(node["left_child"])
        g.right[i] = visit(node["right_child"])
        return i

    for tree in dump["tree_info"]:
        g.roots.append(visit(tree["tree_structure"]))
    return g


def _toml_str(s: str) -> str:
    # JSON string escapes are valid TOML basic-string escapes.
    return json.dumps(s, ensure_ascii=True)


def _toml_value(v) -> str:
    if isinstance(v, bool):
        return "true" if v else "false"
    if isinstance(v, int):
        return str(v)
    if isinstance(v, float):
        if not math.isfinite(v):
            raise ExportError("TOML value must be finite")
        r = repr(v)
        return r if ("." in r or "e" in r) else r + ".0"
    if isinstance(v, str):
        return _toml_str(v)
    if isinstance(v, (list, tuple)):
        return "[" + ", ".join(_toml_value(x) for x in v) + "]"
    raise ExportError(f"cannot write {type(v).__name__} to TOML")


def manifest_toml(top: dict, provenance: dict, libraries: dict[str, str]) -> str:
    """Manifest text: top-level keys in order, then [provenance] and
    [provenance.libraries]. None values are left out."""
    lines = [f"{k} = {_toml_value(v)}" for k, v in top.items() if v is not None]
    lines.append("")
    lines.append("[provenance]")
    lines += [f"{k} = {_toml_value(v)}" for k, v in provenance.items() if v is not None]
    if libraries:
        lines.append("")
        lines.append("[provenance.libraries]")
        lines += [f"{_toml_str(k)} = {_toml_str(v)}" for k, v in sorted(libraries.items())]
    return "\n".join(lines) + "\n"


def test_vectors_json(xs: np.ndarray, ys: np.ndarray, tolerance: float) -> bytes:
    rows = []
    for x, y in zip(xs, ys):
        if not math.isfinite(float(y)):
            raise ExportError("test vector output must be finite")
        xv = []
        for v in x:
            v = float(v)
            if math.isinf(v):
                raise ExportError("test vector inputs cannot hold infinities")
            xv.append(None if math.isnan(v) else v)
        rows.append({"x": xv, "y": float(y)})
    text = json.dumps({"rows": rows, "tolerance": tolerance}, indent=1, allow_nan=False)
    return (text + "\n").encode()


def hash_files(manifest: bytes, model: bytes | None, test_vectors: bytes) -> str:
    """Same as `hash_files` in artifact.rs."""
    h = blake3.blake3()
    h.update(b"mb-models artifact 1\n")
    for name, data in ((MANIFEST_FILE, manifest), (MODEL_FILE, model), (TEST_VECTORS_FILE, test_vectors)):
        h.update(name.encode() + b"\x00")
        if data is None:
            h.update(b"\x00")
        else:
            h.update(b"\x01" + struct.pack("<Q", len(data)) + data)
    return h.hexdigest()


def hash_dir(d: Path) -> str:
    model = d / MODEL_FILE
    return hash_files(
        (d / MANIFEST_FILE).read_bytes(),
        model.read_bytes() if model.exists() else None,
        (d / TEST_VECTORS_FILE).read_bytes(),
    )


def write(d: Path, manifest: str, model: Gbdt, test_vectors: bytes) -> str:
    """Writes the three files into a new directory `d` and returns the hash."""
    d.mkdir(parents=True, exist_ok=False)
    m = manifest.encode()
    b = model.encode()
    (d / MANIFEST_FILE).write_bytes(m)
    (d / MODEL_FILE).write_bytes(b)
    (d / TEST_VECTORS_FILE).write_bytes(test_vectors)
    return hash_files(m, b, test_vectors)

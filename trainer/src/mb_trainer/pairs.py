"""Wallet Forensics' pairwise model (item 7): PU learning on the brain's
pairs export (`mb-pairs/1`), written as an mb-models GBDT artifact the
brain's validation suite evaluates and, once it passes, uses only to order
behavioural links (never as evidence).

The export (written by the brain's validation pass, `mb wallets pairs`) is a
CSV (plain or gzip) with a sidecar `<stem>.meta.json`; schema in
trainer/README.md ("The pairs export"). Rows are pairs of wallets, never
addresses: labelled pairs (a paper trail joins them) and unlabelled pairs
sampled within the labelled pairs' activity strata, from the tape's earlier
half (`fit`) and later half (`eval`). Features are behaviour only (never
funding-derived): the brain's `forensics-pair/1` set, whose registry hash
the trainer checks.

Training (PU: the unlabelled pairs are not negatives, just unlabelled):
- LightGBM `binary` on labelled against unlabelled, on the fit rows but the
  last `calib` share by time (the "non-traditional" classifier: it ranks
  pairs exactly as P(related | x) would under the usual PU assumption);
- Platt scaling on the fit rows' last `calib` share by time (held out from
  the trees), folded into the artifact (leaves times `a`, `base_score` b),
  so the artifact's output is the calibrated P(labelled | x) at the
  export's sampling mix;
- the eval rows only measure (AUC, calibration error).

Deterministic as `train`: one thread, fixed seed, pinned libraries.
"""

from __future__ import annotations

import csv
import gzip
import hashlib
import io
import json
import math
import os
import re
import shutil
import tempfile
from dataclasses import dataclass
from pathlib import Path

import blake3
import lightgbm as lgb
import numpy as np

from . import __version__, artifact, metrics, train

FORMAT = "mb-pairs/1"
FEATURE_SET = "forensics-pair/1"
FIXED = ("period", "t_us", "stratum", "label", "route", "sample")
PERIODS = ("fit", "eval")
SAMPLES = ("positive", "random", "together")
ROUTES = ("", "funding", "co_signed", "both")
META_KEYS = (
    "format",
    "feature_set",
    "registry_hash",
    "features",
    "from_us",
    "split_us",
    "to_us",
    "rows",
    "fit_rows",
    "eval_rows",
    "fit_positives",
    "eval_positives",
    "neg_per_pos",
    "seed",
    "method",
    "suite",
)
_FEATURE_NAME = re.compile(r"^[a-z][a-z0-9_]*$")

DEFAULTS = {"seed": 7, "rounds": 100, "calib": 0.2}
TOLERANCE = train.TOLERANCE


class PairsError(ValueError):
    """The export does not follow the schema."""


def registry_hash(features) -> str:
    """The brain's `pairs::registry_hash`: SHA-256 over the feature set's
    name and the features' names, one a line."""
    h = hashlib.sha256(FEATURE_SET.encode())
    for f in features:
        h.update(b"\n" + f.encode())
    return h.hexdigest()


def sidecar_path(p: Path) -> Path:
    name = p.name
    for suf in (".csv.gz", ".csv"):
        if name.endswith(suf):
            return p.with_name(name[: -len(suf)] + ".meta.json")
    raise PairsError(f"{p}: the export must be .csv or .csv.gz")


@dataclass
class Pairs:
    meta: dict
    features: tuple[str, ...]
    period_eval: np.ndarray
    t_us: np.ndarray
    stratum: np.ndarray
    label: np.ndarray
    sample: tuple[str, ...]
    x: np.ndarray
    data_hash: str

    def __len__(self) -> int:
        return len(self.label)


def load(path) -> Pairs:
    path = Path(path)
    raw = path.read_bytes()
    if path.name.endswith(".gz"):
        raw = gzip.decompress(raw)
    meta = json.loads(sidecar_path(path).read_text())
    if not isinstance(meta, dict):
        raise PairsError("sidecar: not a JSON object")
    unknown = sorted(set(meta) - set(META_KEYS))
    missing = [k for k in META_KEYS if k not in meta]
    if unknown or missing:
        raise PairsError(f"sidecar: unknown keys {unknown}, missing keys {missing}")
    if meta["format"] != FORMAT:
        raise PairsError(f"format {meta['format']!r}: need {FORMAT!r}")
    if meta["feature_set"] != FEATURE_SET:
        raise PairsError(f"feature set {meta['feature_set']!r}: need {FEATURE_SET!r}")
    features = tuple(meta["features"])
    if not features or any(not isinstance(f, str) or not _FEATURE_NAME.match(f) for f in features):
        raise PairsError("sidecar: features must be lower-case names")
    if len(set(features)) != len(features):
        raise PairsError("sidecar: a feature is listed twice")
    if meta["registry_hash"] != registry_hash(features):
        raise PairsError("sidecar: registry_hash isn't the hash of its feature set and features")
    text = raw.decode("utf-8")
    rd = csv.reader(io.StringIO(text))
    header = next(rd, None)
    if header is None or tuple(header) != FIXED + features:
        raise PairsError("header: need period,t_us,stratum,label,route,sample then the sidecar's features")
    period, t_us, stratum, label, sample, xs = [], [], [], [], [], []
    for n, row in enumerate(rd, start=2):
        if len(row) != len(header):
            raise PairsError(f"line {n}: {len(row)} columns, need {len(header)}")
        p, t, s, lab, route, smp = row[:6]
        if p not in PERIODS:
            raise PairsError(f"line {n}: period {p!r}")
        if lab not in ("0", "1"):
            raise PairsError(f"line {n}: label {lab!r}")
        if route not in ROUTES or smp not in SAMPLES:
            raise PairsError(f"line {n}: route {route!r} or sample {smp!r}")
        if (lab == "1") != (smp == "positive") or (lab == "1") != (route != ""):
            raise PairsError(f"line {n}: a labelled pair is the positive sample and has a route")
        try:
            vals = [float(v) if v != "" else math.nan for v in row[6:]]
            ti, si = int(t), int(s)
        except ValueError as e:
            raise PairsError(f"line {n}: {e}") from None
        if any(math.isinf(v) for v in vals):
            raise PairsError(f"line {n}: infinities are not allowed")
        if not 0 <= si <= 3:
            raise PairsError(f"line {n}: stratum {si}")
        period.append(p == "eval")
        t_us.append(ti)
        stratum.append(si)
        label.append(int(lab))
        sample.append(smp)
        xs.append(vals)
    if len(label) != meta["rows"]:
        raise PairsError(f"{len(label)} rows, the sidecar says {meta['rows']}")
    return Pairs(
        meta=meta,
        features=features,
        period_eval=np.asarray(period, dtype=bool),
        t_us=np.asarray(t_us, dtype=np.int64),
        stratum=np.asarray(stratum, dtype=np.int64),
        label=np.asarray(label, dtype=np.int64),
        sample=tuple(sample),
        x=np.asarray(xs, dtype=np.float64).reshape(len(label), len(features)),
        data_hash=blake3.blake3(raw).hexdigest(),
    )


# The sigmoid's argument is clamped here: exp of more than about 709
# overflows (a warning, and an infinity), and beyond 700 the value is 0 or 1
# to double precision anyway.
SIGMOID_CLAMP = 700.0


def _sigmoid(z: np.ndarray) -> np.ndarray:
    z = np.clip(np.asarray(z, dtype=np.float64), -SIGMOID_CLAMP, SIGMOID_CLAMP)
    return 1.0 / (1.0 + np.exp(-z))


def _platt_loss(w: np.ndarray, m: np.ndarray, y: np.ndarray, l2: float) -> float:
    """The log loss of sigmoid(a·m + b) with the ridge, computed stably
    (log(1 + e^z) − y·z, no exp overflow)."""
    z = w[0] * m + w[1]
    return float(np.sum(np.logaddexp(0.0, z) - y * z) + 0.5 * l2 * float(w @ w))


def platt(
    m: np.ndarray, y: np.ndarray, iters: int = 200, l2: float = 1e-6, tol: float = 1e-10
) -> tuple[float, float]:
    """Platt scaling: (a, b) minimising the log loss of sigmoid(a·m + b) with
    a tiny ridge (so the optimum exists, deterministic). Damped Newton from
    (1, 0): each step is halved until the loss falls enough (Armijo), the
    sigmoid is clamped, and it stops when the Newton decrement is under
    `tol`. Raises PairsError when it hasn't converged in `iters` steps (or
    can't move while the gradient is still large): never a silent result."""
    m = np.asarray(m, dtype=np.float64)
    y = np.asarray(y, dtype=np.float64)
    if m.shape != y.shape or len(m) == 0:
        raise PairsError("Platt scaling needs one margin per label")
    if not (np.all(np.isfinite(m)) and np.all((y == 0) | (y == 1))):
        raise PairsError("Platt scaling needs finite margins and 0/1 labels")
    w = np.array([1.0, 0.0])
    f = _platt_loss(w, m, y, l2)
    for _ in range(iters):
        p = _sigmoid(w[0] * m + w[1])
        g = np.array([np.sum((p - y) * m) + l2 * w[0], np.sum(p - y) + l2 * w[1]])
        s = p * (1.0 - p)
        h = np.array([
            [np.sum(s * m * m) + l2, np.sum(s * m)],
            [np.sum(s * m), np.sum(s) + l2],
        ])
        try:
            step = np.linalg.solve(h, g)
        except np.linalg.LinAlgError:
            raise PairsError("Platt scaling: a singular Hessian") from None
        decrement = float(g @ step)
        if not math.isfinite(decrement):
            raise PairsError("Platt scaling: a step that isn't finite")
        if decrement / 2.0 < tol:
            return float(w[0]), float(w[1])
        t = 1.0
        while True:
            cand = w - t * step
            fc = _platt_loss(cand, m, y, l2)
            if math.isfinite(fc) and fc <= f - 1e-4 * t * decrement:
                break
            t *= 0.5
            if t < 1e-12:
                raise PairsError(
                    f"Platt scaling can't lower the loss (Newton decrement {decrement:.3g})"
                )
        w, f = cand, fc
    raise PairsError(f"Platt scaling didn't converge in {iters} steps")


def ece(p: np.ndarray, y: np.ndarray, bins: int = 10) -> float:
    """Expected calibration error over equal-width bins (the brain's)."""
    p = np.asarray(p, dtype=np.float64)
    y = np.asarray(y, dtype=np.float64)
    if len(p) == 0:
        return math.nan
    b = np.minimum((p * bins).astype(np.int64), bins - 1)
    out = 0.0
    for k in range(bins):
        sel = b == k
        n = int(sel.sum())
        if n:
            out += n / len(p) * abs(float(p[sel].mean()) - float(y[sel].mean()))
    return out


def vector_rows(x: np.ndarray, g: artifact.Gbdt, n_sample: int = 24) -> np.ndarray:
    """Test-vector inputs: sampled rows, all NaN, zeros and the near-zero
    band, each feature NaN in turn, and one row on each split feature's
    first threshold."""
    nf = x.shape[1]
    pick = np.linspace(0, len(x) - 1, num=min(n_sample, len(x))).astype(np.int64)
    rows = [x[i].copy() for i in pick]
    rows.append(np.full(nf, np.nan))
    for v in (0.0, artifact.K_ZERO, -artifact.K_ZERO, 1e-40):
        rows.append(np.full(nf, v))
    base = x[pick[0]]
    for j in range(nf):
        r = base.copy()
        r[j] = np.nan
        rows.append(r)
    seen: set[int] = set()
    for n, f in enumerate(g.feature):
        if f in seen:
            continue
        seen.add(f)
        r = x[pick[len(seen) % len(pick)]].copy()
        r[f] = g.threshold[n]
        rows.append(r)
    return np.asarray(rows, dtype=np.float64)


@dataclass
class Result:
    artifact_dir: Path
    hash: str
    report: dict


def run(
    pairs: Pairs,
    out: Path,
    *,
    name: str = "forensics-pair",
    seed: int = DEFAULTS["seed"],
    rounds: int = DEFAULTS["rounds"],
    calib: float = DEFAULTS["calib"],
    commit: str | None = None,
    force: bool = False,
) -> Result:
    fit = np.flatnonzero(~pairs.period_eval)
    if len(fit) == 0:
        raise PairsError("no fit rows")
    # By time, then file order: the last `calib` share calibrates.
    order = fit[np.lexsort((fit, pairs.t_us[fit]))]
    cut = int(round(len(order) * (1.0 - calib)))
    tr, cal = np.sort(order[:cut]), np.sort(order[cut:])
    y = pairs.label
    for what, idx in (("training", tr), ("calibration", cal)):
        if len(np.unique(y[idx])) < 2:
            raise PairsError(f"the {what} rows hold one class only")
    b = train.fit(pairs.x[tr], y[tr], pairs.features, seed, rounds)
    m_cal = b.predict(pairs.x[cal], raw_score=True, num_threads=1)
    a, b0 = platt(m_cal, y[cal])
    g = artifact.convert(b.dump_model(), len(pairs.features))
    g.leaf_value = [a * v for v in g.leaf_value]
    g.base_score = b0

    def calibrated(x: np.ndarray) -> np.ndarray:
        return _sigmoid(a * b.predict(x, raw_score=True, num_threads=1) + b0)

    xs = vector_rows(pairs.x[cal], g)
    ys = calibrated(xs)
    for i, (xi, yi) in enumerate(zip(xs, ys)):
        ours = g.score(xi)
        if abs(ours - float(yi)) > TOLERANCE:
            raise artifact.ExportError(f"test vector {i}: our arrays give {ours!r}, the model {yi!r}")

    def summary(idx: np.ndarray) -> dict:
        if len(idx) == 0:
            return {"rows": 0}
        p_raw = _sigmoid(b.predict(pairs.x[idx], raw_score=True, num_threads=1))
        p = calibrated(pairs.x[idx])
        return {
            "rows": int(len(idx)),
            "positives": int(y[idx].sum()),
            "auc": metrics.auc(y[idx], p),
            "calibration_error_before": ece(p_raw, y[idx]),
            "calibration_error": ece(p, y[idx]),
        }

    ev = np.flatnonzero(pairs.period_eval)
    gain = b.feature_importance(importance_type="gain")
    importance = sorted(
        ({"feature": f, "gain": float(v)} for f, v in zip(pairs.features, gain)),
        key=lambda d: (-d["gain"], d["feature"]),
    )
    params = train.lgb_params(seed)
    params_json = json.dumps(
        {**params, "num_boost_round": rounds, "platt": [a, b0], "calib": calib,
         "neg_per_pos": pairs.meta["neg_per_pos"]},
        sort_keys=True, separators=(",", ":"),
    )
    libs = train.libraries()
    manifest = artifact.manifest_toml(
        {
            "contract": artifact.CONTRACT,
            "name": name,
            "format": "gbdt",
            "inputs": list(pairs.features),
            "feature_set": pairs.meta["feature_set"],
            "registry_hash": pairs.meta["registry_hash"],
            "output": "probability",
        },
        {
            "dataset_hash": pairs.data_hash,
            "trainer": f"mb-trainer {__version__}",
            "commit": commit,
            "objective": "PU: P(a paper trail joins the pair | behaviour), labelled against unlabelled pairs sampled within activity strata; Platt-calibrated on the fit period's last share by time",
            "seed": str(seed),
            "dataset_format": FORMAT,
            "rows": len(pairs),
            "train_rows": int(len(tr)),
            "holdout_from_us": int(pairs.t_us[order[cut]]) if cut < len(order) else None,
            "params": params_json,
        },
        libs,
    )
    tv = artifact.test_vectors_json(xs, ys, TOLERANCE)
    out = Path(out)
    if out.exists():
        if not force:
            raise FileExistsError(f"{out} exists (pass --force to replace it)")
        shutil.rmtree(out)
    out.parent.mkdir(parents=True, exist_ok=True)
    tmp = Path(tempfile.mkdtemp(prefix=".mb-trainer-", dir=out.parent))
    try:
        h = artifact.write(tmp / "model", manifest, g, tv)
        report = {
            "artifact_hash": h,
            "name": name,
            "pairs": {"format": FORMAT, "data_hash": pairs.data_hash, "rows": len(pairs),
                      "fit_rows": int(len(fit)), "eval_rows": int(len(ev)),
                      "split_us": pairs.meta["split_us"], "registry_hash": pairs.meta["registry_hash"]},
            "seed": seed,
            "rounds": rounds,
            "platt": {"a": a, "b": b0},
            "training": {"rows": int(len(tr)), "positives": int(y[tr].sum())},
            "calibration": summary(cal),
            "eval": summary(ev),
            "importance": importance,
            "model": {"trees": len(g.roots), "nodes": len(g.feature), "leaves": len(g.leaf_value)},
            "test_vectors": int(len(xs)),
            "libraries": libs,
            "commit": commit,
        }
        (tmp / "report.json").write_text(json.dumps(report, indent=2) + "\n")
        os.replace(tmp, out)
    except BaseException:
        shutil.rmtree(tmp, ignore_errors=True)
        raise
    return Result(out / "model", h, report)


def format_report(rep: dict) -> str:
    def s(d: dict) -> str:
        if not d.get("rows"):
            return "no rows"
        auc = "n/a" if d["auc"] is None else f"{d['auc']:.4f}"
        return (f"rows {d['rows']:>6}  positives {d['positives']:>5}  auc {auc}  "
                f"calibration error {d['calibration_error_before']:.4f} -> {d['calibration_error']:.4f}")

    top = ", ".join(f"{x['feature']}" for x in rep["importance"][:5])
    return "\n".join([
        f"pairs        {rep['pairs']['rows']} rows ({rep['pairs']['fit_rows']} fit, {rep['pairs']['eval_rows']} eval), data {rep['pairs']['data_hash'][:16]}",
        f"training     rows {rep['training']['rows']:>6}  positives {rep['training']['positives']:>5}",
        f"calibration  {s(rep['calibration'])}",
        f"eval         {s(rep['eval'])}",
        f"platt        a {rep['platt']['a']:.4f}  b {rep['platt']['b']:.4f}",
        f"top features {top}",
        f"model        {rep['model']['trees']} trees, {rep['test_vectors']} test vectors",
        "PU: labelled pairs against unlabelled ones; the brain evaluates it again on its next validation pass",
        f"artifact     {rep['artifact_hash']}",
    ])

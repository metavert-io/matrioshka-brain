"""Training: walk-forward folds, θ on validation, the final model, the artifact.

Determinism: LightGBM runs on one thread with `deterministic=True`,
`force_row_wise=True` and one `seed` (from which LightGBM derives every other
seed); no bagging or feature subsampling; data in file order; versions pinned
in uv.lock. Nothing in the artifact depends on the clock or the machine's
paths. The same export, seed and code give the same bytes (on the same
platform: see README, "Determinism").
"""

from __future__ import annotations

import json
import os
import platform
import shutil
import subprocess
import tempfile
from dataclasses import dataclass
from pathlib import Path

import lightgbm as lgb
import numpy as np
import scipy

from . import __version__, artifact, folds, metrics
from .labels import FORMAT as LABELS_FORMAT
from .labels import Labels

# Absolute tolerance for the test vectors (outputs are probabilities in
# [0, 1]). Our scorer and LightGBM take the same branches and sum the same
# leaves in the same order, so on one machine they agree bit for bit; the
# tolerance only allows a last-bit difference in `exp` between platforms.
TOLERANCE = 1e-12

DEFAULTS = {
    "seed": 7,
    "folds": 4,
    "holdout": 0.2,
    "rounds": 100,
}


def lgb_params(seed: int) -> dict:
    """LightGBM parameters. Every entry that is not a plain modelling choice
    is there for determinism or for our artifact format (see README)."""
    return {
        # The objective: P(net positive), probability output.
        "objective": "binary",
        "sigmoid": 1.0,
        "boost_from_average": True,
        "boosting": "gbdt",
        "learning_rate": 0.05,
        "num_leaves": 15,
        "max_depth": -1,
        "min_data_in_leaf": 40,
        "min_sum_hessian_in_leaf": 1e-3,
        "lambda_l2": 1.0,
        "max_bin": 255,
        # No randomness beyond the seed: no bagging, every feature each tree.
        "bagging_fraction": 1.0,
        "bagging_freq": 0,
        "feature_fraction": 1.0,
        # Determinism.
        "deterministic": True,
        "force_row_wise": True,
        "num_threads": 1,
        "seed": seed,
        # Our format: NaN handled as LightGBM's missing type NaN or None,
        # never Zero; numeric splits only; constant leaves.
        "use_missing": True,
        "zero_as_missing": False,
        "linear_tree": False,
        "verbosity": -1,
        "metric": "None",
    }


def fit(x: np.ndarray, y: np.ndarray, features: tuple[str, ...], seed: int, rounds: int) -> lgb.Booster:
    params = lgb_params(seed)
    ds = lgb.Dataset(
        x,
        label=y,
        feature_name=list(features),
        categorical_feature=[],
        params=params,
        free_raw_data=True,
    )
    return lgb.train(params, ds, num_boost_round=rounds)


def predict(b: lgb.Booster, x: np.ndarray) -> np.ndarray:
    return b.predict(x, num_threads=1)


def git_commit(where: Path) -> str | None:
    """HEAD of the repository holding `where`, with `-dirty` when the trainer
    or its inputs have uncommitted changes; None outside git."""
    try:
        head = subprocess.run(
            ["git", "-C", str(where), "rev-parse", "HEAD"],
            capture_output=True, text=True, check=True,
        ).stdout.strip()
        dirty = subprocess.run(
            ["git", "-C", str(where), "status", "--porcelain", "--", "."],
            capture_output=True, text=True, check=True,
        ).stdout.strip()
    except (OSError, subprocess.CalledProcessError):
        return None
    return head + ("-dirty" if dirty else "") if head else None


def libraries() -> dict[str, str]:
    """Versions that can change the numbers (recorded in the manifest)."""
    return {
        "python": platform.python_version(),
        "lightgbm": lgb.__version__,
        "numpy": np.__version__,
        "scipy": scipy.__version__,
        "mb-trainer": __version__,
    }


def vector_rows(labels: Labels, plan: folds.Plan, g: artifact.Gbdt, n_sample: int = 24) -> np.ndarray:
    """Test-vector inputs: rows sampled evenly from the held-out set, one row
    of all NaN, one row with each feature NaN in turn, and rows that sit
    exactly on split thresholds (the `<=` edge)."""
    nf = len(labels.features)
    hold = plan.holdout
    pick = hold[np.linspace(0, len(hold) - 1, num=min(n_sample, len(hold))).astype(np.int64)]
    rows = [labels.x[i].copy() for i in pick]
    rows.append(np.full(nf, np.nan))
    # Zero and LightGBM's near-zero band (read as 0.0 there).
    for v in (0.0, artifact.K_ZERO, -artifact.K_ZERO, 1e-40):
        rows.append(np.full(nf, v))
    base = labels.x[pick[0]]
    for j in range(nf):
        r = base.copy()
        r[j] = np.nan
        rows.append(r)
    # One threshold edge per feature that the model splits on (first node in
    # array order), on a sampled row; and the same row with that feature NaN.
    seen: set[int] = set()
    for n, f in enumerate(g.feature):
        if f in seen:
            continue
        seen.add(f)
        r = labels.x[pick[len(seen) % len(pick)]].copy()
        r[f] = g.threshold[n]
        rows.append(r)
    return np.asarray(rows, dtype=np.float64)


@dataclass
class Result:
    artifact_dir: Path
    hash: str
    report: dict


def run(
    labels: Labels,
    out: Path,
    *,
    name: str,
    seed: int = DEFAULTS["seed"],
    n_folds: int = DEFAULTS["folds"],
    holdout: float = DEFAULTS["holdout"],
    rounds: int = DEFAULTS["rounds"],
    commit: str | None = None,
    force: bool = False,
) -> Result:
    """Trains, chooses θ, fits the final model and writes `out/model/` (the
    artifact) and `out/report.json`."""
    meta = labels.meta
    embargo = max(meta.max_hold_us, labels.max_observed_hold_us())
    plan = folds.plan(labels.t_us, labels.exit_at_us, n_folds=n_folds, holdout=holdout, embargo_us=embargo)
    x, y, r = labels.x, labels.label, labels.net_return

    # Walk-forward: out-of-fold predictions for every validation row.
    fold_reports = []
    oof_idx, oof_p = [], []
    for f in plan.folds:
        if len(np.unique(y[f.train])) < 2:
            raise folds.FoldError(f"fold {f.index}: training rows hold one class only")
        b = fit(x[f.train], y[f.train], labels.features, seed, rounds)
        p = predict(b, x[f.valid])
        oof_idx.append(f.valid)
        oof_p.append(p)
        fold_reports.append((f, p))
    oof_idx = np.concatenate(oof_idx)
    oof_p = np.concatenate(oof_p)
    min_trades = max(20, len(oof_idx) // 100)
    choice = metrics.choose_theta(oof_p, r[oof_idx], min_trades)
    theta = choice.theta

    folds_out = []
    for f, p in fold_reports:
        folds_out.append({
            "fold": f.index,
            "train_rows": int(len(f.train)),
            "train_to_us": int(labels.t_us[f.train].max()),
            "valid_from_us": f.valid_from_us,
            "valid_to_us": f.valid_to_us,
            **metrics.summary(y[f.valid], p, r[f.valid], theta),
        })

    # The exported model: every development row the embargo allows.
    final = fit(x[plan.final_train], y[plan.final_train], labels.features, seed, rounds)
    p_hold = predict(final, x[plan.holdout])
    held_out = metrics.summary(y[plan.holdout], p_hold, r[plan.holdout], theta)

    g = artifact.convert(final.dump_model(), len(labels.features))
    xs = vector_rows(labels, plan, g)
    ys = predict(final, xs)  # LightGBM's own predictions are the reference
    for i, (xi, yi) in enumerate(zip(xs, ys)):
        ours = g.score(xi)
        if abs(ours - yi) > TOLERANCE:
            raise artifact.ExportError(
                f"test vector {i}: our arrays give {ours!r}, LightGBM {yi!r}; the conversion is wrong"
            )

    params = lgb_params(seed)
    params_json = json.dumps({**params, "num_boost_round": rounds}, sort_keys=True, separators=(",", ":"))
    libs = libraries()
    manifest = artifact.manifest_toml(
        {
            "contract": artifact.CONTRACT,
            "name": name,
            "format": "gbdt",
            "inputs": list(labels.features),
            "feature_set": meta.feature_set,
            "registry_hash": meta.registry_hash,
            "output": "probability",
        },
        {
            "dataset_hash": labels.data_hash,
            "trainer": f"mb-trainer {__version__}",
            "commit": commit,
            "objective": "binary: P(net_return > 0) after all costs",
            "seed": str(seed),
            "dataset_format": LABELS_FORMAT,
            "rows": len(labels),
            "train_rows": int(len(plan.final_train)),
            "folds": n_folds,
            "embargo_us": embargo,
            "holdout_from_us": plan.holdout_from_us,
            "threshold": theta,
            "template": meta.template,
            "template_hash": meta.template_policy_hash,
            "currency": meta.accounting_currency,
            "params": params_json,
        },
        libs,
    )
    tv = artifact.test_vectors_json(xs, ys, TOLERANCE)

    out = Path(out)
    model_dir = out / "model"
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
            "labels": {
                "format": meta.format,
                "data_hash": labels.data_hash,
                "meta_hash": labels.meta_hash,
                "rows": len(labels),
                "from_us": int(labels.t_us.min()),
                "to_us": int(labels.t_us.max()),
                "features": list(labels.features),
                "template": meta.template,
                "template_policy_hash": meta.template_policy_hash,
                "accounting_currency": meta.accounting_currency,
                "registry_hash": meta.registry_hash,
                "max_hold_us": meta.max_hold_us,
            },
            "embargo_us": embargo,
            "seed": seed,
            "rounds": rounds,
            "theta": {
                "value": theta,
                "profitable_on_validation": choice.profitable,
                "min_trades": choice.min_trades,
                "validation": choice.validation.as_dict(),
                "grid": [metrics.THETA_GRID[0], metrics.THETA_GRID[-1], 0.01],
            },
            "folds": folds_out,
            "held_out": {
                "from_us": plan.holdout_from_us,
                "train_rows": int(len(plan.final_train)),
                **held_out,
            },
            "model": {"trees": len(g.roots), "nodes": len(g.feature), "leaves": len(g.leaf_value)},
            "test_vectors": int(len(xs)),
            "libraries": libs,
            "platform": f"{platform.system().lower()}-{platform.machine().lower()}",
            "commit": commit,
        }
        (tmp / "report.json").write_text(json.dumps(report, indent=2, sort_keys=False) + "\n")
        os.replace(tmp, out)
    except BaseException:
        shutil.rmtree(tmp, ignore_errors=True)
        raise
    return Result(model_dir, h, report)


def format_report(rep: dict) -> str:
    def m(d: dict) -> str:
        t = d["at_theta"]
        auc = "n/a" if d["auc"] is None else f"{d['auc']:.4f}"
        return (
            f"rows {d['rows']:>5}  auc {auc}  logloss {d['log_loss']:.4f}  "
            f"trades {t['trades']:>4}  net {t['net']:+.4f}"
        )

    th = rep["theta"]
    lines = [
        f"labels   {rep['labels']['rows']} rows, {len(rep['labels']['features'])} features, "
        f"{rep['labels']['accounting_currency']}, data {rep['labels']['data_hash'][:16]}",
        f"embargo  {rep['embargo_us'] / 1e6:g} s (one maximum hold)",
    ]
    for f in rep["folds"]:
        lines.append(f"fold {f['fold']}   train {f['train_rows']:>5}  " + m(f))
    lines.append(
        f"theta    {th['value']:.2f} (validation: {th['validation']['trades']} trades, "
        f"net {th['validation']['net']:+.4f}"
        + ("" if th["profitable_on_validation"] else ", NOT profitable")
        + ")"
    )
    lines.append(f"held-out train {rep['held_out']['train_rows']:>5}  " + m(rep["held_out"]))
    lines.append(
        f"model    {rep['model']['trees']} trees, {rep['model']['nodes']} nodes, "
        f"{rep['test_vectors']} test vectors"
    )
    lines.append("net = sum of net_return over rows with p >= theta (label-level, not a backtest)")
    lines.append(f"artifact {rep['artifact_hash']}")
    return "\n".join(lines)

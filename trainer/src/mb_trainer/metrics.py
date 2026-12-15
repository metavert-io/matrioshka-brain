"""Metrics and the choice of θ. Plain numpy, fixed summation order."""

from __future__ import annotations

import math
from dataclasses import dataclass

import numpy as np
from scipy.stats import rankdata

# Candidate thresholds: 0.01, 0.02, ..., 0.99.
THETA_GRID = tuple(round(k / 100, 2) for k in range(1, 100))


def auc(y: np.ndarray, p: np.ndarray) -> float | None:
    """Area under the ROC curve (Mann-Whitney, ties at half). None when only
    one class is present."""
    y = np.asarray(y, dtype=np.float64)
    pos = int((y == 1).sum())
    neg = len(y) - pos
    if pos == 0 or neg == 0:
        return None
    ranks = rankdata(p, method="average")
    s = float(ranks[y == 1].sum())
    return (s - pos * (pos + 1) / 2.0) / (pos * neg)


def log_loss(y: np.ndarray, p: np.ndarray, eps: float = 1e-15) -> float:
    q = np.clip(np.asarray(p, dtype=np.float64), eps, 1.0 - eps)
    y = np.asarray(y, dtype=np.float64)
    return float(-np.mean(y * np.log(q) + (1.0 - y) * np.log(1.0 - q)))


@dataclass(frozen=True)
class Trading:
    """The result of taking every row whose probability is at least θ.

    Each row counts as one trade of the same size, so `net` is in units of
    the trade size (a sum of `net_return` fractions), in the export's
    accounting currency. Rows are not de-overlapped: this is a label-level
    figure, not a backtest.
    """

    theta: float
    trades: int
    net: float
    mean: float | None
    hit_rate: float | None

    def as_dict(self) -> dict:
        return {
            "theta": self.theta,
            "trades": self.trades,
            "net": _r(self.net),
            "mean": _r(self.mean),
            "hit_rate": _r(self.hit_rate),
        }


def trade(p: np.ndarray, net_return: np.ndarray, theta: float) -> Trading:
    take = np.asarray(p) >= theta
    r = np.asarray(net_return, dtype=np.float64)[take]
    n = int(take.sum())
    total = float(math.fsum(r.tolist()))
    return Trading(
        theta=theta,
        trades=n,
        net=total,
        mean=total / n if n else None,
        hit_rate=float((r > 0).sum()) / n if n else None,
    )


@dataclass(frozen=True)
class ThetaChoice:
    theta: float
    profitable: bool  # the best θ had a positive net on validation
    validation: Trading
    min_trades: int


def choose_theta(p: np.ndarray, net_return: np.ndarray, min_trades: int) -> ThetaChoice:
    """The θ on the grid with the highest validation net among those taking at
    least `min_trades` rows; ties go to the higher θ (fewer trades). With no
    θ taking enough rows, the lowest grid θ is returned, marked unprofitable.
    """
    best: Trading | None = None
    for theta in THETA_GRID:
        t = trade(p, net_return, theta)
        if t.trades < min_trades:
            continue
        if best is None or t.net >= best.net:
            best = t
    if best is None:
        t = trade(p, net_return, THETA_GRID[0])
        return ThetaChoice(THETA_GRID[0], False, t, min_trades)
    return ThetaChoice(best.theta, best.net > 0, best, min_trades)


def summary(y: np.ndarray, p: np.ndarray, net_return: np.ndarray, theta: float) -> dict:
    a = auc(y, p)
    return {
        "rows": int(len(y)),
        "positives": int((np.asarray(y) == 1).sum()),
        "auc": _r(a),
        "log_loss": _r(log_loss(y, p)),
        "at_theta": trade(p, net_return, theta).as_dict(),
        "all_rows_net": _r(float(math.fsum(np.asarray(net_return, dtype=np.float64).tolist()))),
    }


def _r(v: float | None) -> float | None:
    """Rounded for the report (the report is for reading; the artifact holds
    the exact numbers)."""
    return None if v is None else round(float(v), 6)

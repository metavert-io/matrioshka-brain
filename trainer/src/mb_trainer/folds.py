"""Walk-forward folds by time, with an embargo before every validation window.

Rows are sorted by decision time `t_us`. The last `holdout` share of rows (by
time) is held out and never used for fitting or for choosing θ. The rest is cut
into `n_folds + 1` consecutive blocks of about equal row count; fold k (1..n)
validates on block k and trains on earlier rows.

Embargo: a training row for a window starting at `start` must satisfy both
- `t_us < start - embargo_us` (one maximum hold of the template before the
  window), and
- `exit_at_us < start` (its label was settled before the window opened).

The second rule is the one that matters for leakage (a label whose exit falls
inside the validation window has seen validation-time prices); the first keeps
a full hold of distance even if a row's recorded exit were wrong. Cut points
fall between distinct times, so rows that share a `t_us` (several assets at one
sampling instant) always land in the same block.
"""

from __future__ import annotations

from dataclasses import dataclass

import numpy as np


class FoldError(ValueError):
    pass


@dataclass(frozen=True)
class Fold:
    index: int
    train: np.ndarray  # row indices
    valid: np.ndarray  # row indices
    valid_from_us: int
    valid_to_us: int  # exclusive


@dataclass(frozen=True)
class Plan:
    embargo_us: int
    folds: tuple[Fold, ...]
    final_train: np.ndarray  # rows the exported model is fitted on
    holdout: np.ndarray
    holdout_from_us: int


def _cut(t_us: np.ndarray, at: int) -> int:
    """The boundary time at row position `at`. Blocks are `start <= t_us <
    end`, so every row sharing that time falls on the same (later) side."""
    return int(t_us[at])


def train_rows(t_us: np.ndarray, exit_at_us: np.ndarray, candidates: np.ndarray, start_us: int, embargo_us: int) -> np.ndarray:
    """Rows among `candidates` allowed to train for a window starting at `start_us`."""
    ok = (t_us[candidates] < start_us - embargo_us) & (exit_at_us[candidates] < start_us)
    return candidates[ok]


def plan(
    t_us: np.ndarray,
    exit_at_us: np.ndarray,
    *,
    n_folds: int,
    holdout: float,
    embargo_us: int,
    min_train: int = 50,
    min_valid: int = 20,
) -> Plan:
    t_us = np.asarray(t_us, dtype=np.int64)
    exit_at_us = np.asarray(exit_at_us, dtype=np.int64)
    n = len(t_us)
    if n_folds < 1:
        raise FoldError("need at least one fold")
    if not 0.0 < holdout < 1.0:
        raise FoldError("holdout must be between 0 and 1")
    if embargo_us < 0:
        raise FoldError("embargo must not be negative")
    if n == 0 or np.any(np.diff(t_us) < 0):
        raise FoldError("rows must be non-empty and sorted by t_us")
    if np.any(exit_at_us <= t_us):
        raise FoldError("every exit must come after its decision")

    rows = np.arange(n, dtype=np.int64)
    holdout_from = _cut(t_us, min(n - 1, int(n * (1.0 - holdout))))
    hold = rows[t_us >= holdout_from]
    dev = rows[t_us < holdout_from]
    if len(hold) < min_valid:
        raise FoldError(f"the held-out set has {len(hold)} rows (need {min_valid})")
    if len(dev) == 0:
        raise FoldError("no rows before the held-out set")

    # Block boundaries over the development rows, by row count.
    nd = len(dev)
    bounds = [_cut(t_us, dev[(k * nd) // (n_folds + 1)]) for k in range(1, n_folds + 1)]
    bounds.append(holdout_from)
    folds = []
    for k in range(1, n_folds + 1):
        start, end = bounds[k - 1], bounds[k]
        valid = dev[(t_us[dev] >= start) & (t_us[dev] < end)]
        train = train_rows(t_us, exit_at_us, dev, start, embargo_us)
        if len(valid) < min_valid:
            raise FoldError(f"fold {k} validates on {len(valid)} rows (need {min_valid}); use fewer folds")
        if len(train) < min_train:
            raise FoldError(
                f"fold {k} trains on {len(train)} rows after the embargo (need {min_train}); "
                "use fewer folds or more data"
            )
        folds.append(Fold(k, train, valid, start, end))

    final = train_rows(t_us, exit_at_us, dev, holdout_from, embargo_us)
    if len(final) < min_train:
        raise FoldError(f"the final model trains on {len(final)} rows (need {min_train})")
    return Plan(embargo_us, tuple(folds), final, hold, holdout_from)

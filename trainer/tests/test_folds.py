import numpy as np
import pytest

from mb_trainer import folds

S = 1_000_000  # 1 s in µs
HOLD = 300 * S


def grid(n_times=600, per_time=3, hold=None, seed=1):
    """Rows every 10 s, `per_time` assets at each time, random holds up to
    HOLD (or a fixed one)."""
    rng = np.random.default_rng(seed)
    t = np.repeat(np.arange(n_times, dtype=np.int64) * 10 * S, per_time)
    h = rng.integers(1, HOLD // S + 1, size=len(t)).astype(np.int64) * S if hold is None else np.full(len(t), hold)
    return t, t + h


def check_plan(p, t, ex, embargo):
    seen_valid = set()
    prev_end = None
    for f in p.folds:
        assert len(f.train) and len(f.valid)
        # Validation rows lie in their window, windows follow each other.
        assert (t[f.valid] >= f.valid_from_us).all() and (t[f.valid] < f.valid_to_us).all()
        if prev_end is not None:
            assert f.valid_from_us == prev_end
        prev_end = f.valid_to_us
        # The embargo: no training row's exit reaches the window, and every
        # training decision is at least one maximum hold before it.
        assert ex[f.train].max() < f.valid_from_us
        assert t[f.train].max() < f.valid_from_us - embargo
        assert not set(f.train.tolist()) & set(f.valid.tolist())
        assert not seen_valid & set(f.valid.tolist())
        seen_valid |= set(f.valid.tolist())
    hold = set(p.holdout.tolist())
    assert (t[p.holdout] >= p.holdout_from_us).all()
    assert not hold & seen_valid
    for f in p.folds:
        assert not hold & set(f.train.tolist())
    assert ex[p.final_train].max() < p.holdout_from_us
    assert t[p.final_train].max() < p.holdout_from_us - embargo


def test_walk_forward_respects_embargo():
    t, ex = grid()
    p = folds.plan(t, ex, n_folds=4, holdout=0.2, embargo_us=HOLD)
    assert len(p.folds) == 4
    check_plan(p, t, ex, HOLD)
    # Training grows fold by fold (walk-forward, expanding window).
    sizes = [len(f.train) for f in p.folds]
    assert sizes == sorted(sizes) and sizes[0] < sizes[-1]


def test_rows_sharing_a_time_stay_together():
    t, ex = grid(per_time=5)
    p = folds.plan(t, ex, n_folds=3, holdout=0.25, embargo_us=HOLD)
    for f in p.folds:
        for ts in np.unique(t[f.valid]):
            assert set(np.flatnonzero(t == ts).tolist()) <= set(f.valid.tolist())


def test_planted_rows_cannot_leak():
    """Plant rows next to a validation window: a long-held row decided before
    the embargo whose exit lands inside the window, and a short-held row
    inside the embargo whose exit is before the window. Neither may train."""
    t, ex = grid(hold=60 * S)
    p0 = folds.plan(t, ex, n_folds=3, holdout=0.2, embargo_us=HOLD)
    start = p0.folds[1].valid_from_us
    t = t.copy()
    ex = ex.copy()
    # Row a: decided just before the embargo, exits inside the window. Its
    # hold is longer than the embargo here only because we plant it so: the
    # exit rule alone must catch it.
    a = int(np.flatnonzero(t == start - HOLD - 10 * S)[0])
    ex[a] = start + 5 * S
    # Row b: decided inside the embargo, exits before the window.
    b = int(np.flatnonzero(t == start - 60 * S)[0])
    ex[b] = start - 1 * S
    # Row c: the last row allowed: decided more than an embargo before,
    # exits before the window.
    c = int(np.flatnonzero(t == start - HOLD - 10 * S)[1])
    ex[c] = start - 1 * S
    p = folds.plan(t, ex, n_folds=3, holdout=0.2, embargo_us=HOLD)
    f = p.folds[1]
    assert f.valid_from_us == start
    train = set(f.train.tolist())
    assert a not in train
    assert b not in train
    assert c in train
    check_plan(p, t, ex, HOLD)


def test_embargo_against_the_holdout():
    t, ex = grid()
    p = folds.plan(t, ex, n_folds=2, holdout=0.3, embargo_us=HOLD)
    gap = p.holdout_from_us - t[p.final_train].max()
    assert gap > HOLD


def test_zero_embargo_still_requires_settled_exits():
    t, ex = grid()
    p = folds.plan(t, ex, n_folds=3, holdout=0.2, embargo_us=0)
    for f in p.folds:
        assert ex[f.train].max() < f.valid_from_us


def test_bad_inputs():
    t, ex = grid(n_times=60)
    with pytest.raises(folds.FoldError):
        folds.plan(t, ex, n_folds=20, holdout=0.2, embargo_us=HOLD)
    with pytest.raises(folds.FoldError):
        folds.plan(t[::-1], ex[::-1], n_folds=2, holdout=0.2, embargo_us=HOLD)
    with pytest.raises(folds.FoldError):
        folds.plan(t, t, n_folds=2, holdout=0.2, embargo_us=HOLD)
    with pytest.raises(folds.FoldError):
        folds.plan(t, ex, n_folds=2, holdout=1.5, embargo_us=HOLD)

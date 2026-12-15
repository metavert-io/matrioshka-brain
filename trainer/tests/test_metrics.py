import math

import numpy as np
import pytest

from mb_trainer import metrics


def test_auc():
    y = np.array([0, 0, 1, 1])
    assert metrics.auc(y, np.array([0.1, 0.2, 0.8, 0.9])) == 1.0
    assert metrics.auc(y, np.array([0.9, 0.8, 0.2, 0.1])) == 0.0
    assert metrics.auc(y, np.full(4, 0.5)) == 0.5
    assert metrics.auc(np.ones(3), np.array([0.1, 0.2, 0.3])) is None
    # One positive above one of two negatives.
    assert metrics.auc(np.array([0, 1, 0]), np.array([0.1, 0.5, 0.9])) == 0.5


def test_log_loss():
    assert metrics.log_loss(np.array([1.0]), np.array([0.5])) == pytest.approx(math.log(2))
    assert metrics.log_loss(np.array([1.0, 0.0]), np.array([1.0, 0.0])) < 1e-12


def test_theta_picks_the_best_net():
    # Probabilities 0.05..0.95; rows at or above 0.6 make money.
    p = np.round(np.arange(5, 100, 5) / 100, 2)
    net = np.where(p >= 0.6, 0.05, -0.04)
    c = metrics.choose_theta(p, net, min_trades=1)
    assert c.theta == 0.6
    assert c.profitable
    assert c.validation.trades == int((p >= 0.6).sum())
    assert c.validation.net == pytest.approx(0.05 * c.validation.trades)


def test_theta_ties_go_higher():
    p = np.array([0.30, 0.70])
    net = np.array([0.0, 0.10])  # the 0.30 row adds nothing
    c = metrics.choose_theta(p, net, min_trades=1)
    # Every θ in (0.30, 0.70] and θ <= 0.30 give 0.10; the highest wins.
    assert c.theta == 0.7


def test_theta_honours_min_trades():
    p = np.array([0.2] * 30 + [0.9] * 2)
    net = np.array([-0.01] * 30 + [0.5] * 2)
    assert metrics.choose_theta(p, net, min_trades=1).theta == 0.9
    # Only θ <= 0.2 takes 10 rows.
    c = metrics.choose_theta(p, net, min_trades=10)
    assert c.theta == 0.2 and c.validation.trades == 32


def test_theta_reports_no_profit():
    p = np.linspace(0.1, 0.9, 50)
    net = np.full(50, -0.01)
    c = metrics.choose_theta(p, net, min_trades=5)
    assert not c.profitable
    assert c.validation.trades >= 5
    c = metrics.choose_theta(p, net, min_trades=500)
    assert not c.profitable and c.theta == metrics.THETA_GRID[0]


def test_trade():
    t = metrics.trade(np.array([0.1, 0.5, 0.6]), np.array([1.0, -0.2, 0.3]), 0.5)
    assert t.trades == 2 and t.net == pytest.approx(0.1) and t.hit_rate == 0.5
    t = metrics.trade(np.array([0.1]), np.array([1.0]), 0.5)
    assert t.trades == 0 and t.mean is None

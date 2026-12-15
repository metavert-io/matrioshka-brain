"""A small synthetic label export with a planted signal, for tests and CI.

Deterministic: the same seed gives the same CSV bytes (numpy's PCG64 stream
and Python's float formatting, with numpy pinned). The gzip file is written
with no name and mtime 0; tests compare the decompressed bytes.

The planted signal: the chance that a row is net positive rises with
`flow_imbalance_5m`, `ret_5m` and `vault_buy_share_5m` (when present) and
falls with `top10_pct`; the other features are noise. `ret_5m` is never
missing (LightGBM's missing type None), `vault_buy_share_5m` and
`top10_pct` sometimes are (missing type NaN), so the artifact exercises both.
"""

from __future__ import annotations

import gzip
import io
import json
import math
from pathlib import Path

import numpy as np

from .labels import FORMAT, header

FEATURES = (
    "ret_5m",
    "rvol_5m",
    "volume_usd_pm_5m",
    "flow_imbalance_5m",
    "quote_reserve_usd",
    "top10_pct",
    "vault_buy_share_5m",
    "mkt_sol_ret_1h",
)

# The feature registry the fixture claims (crates/features at the time it was
# written; the Rust fixture test resolves the names against the live registry).
REGISTRY_HASH = "0cee3fdb875df8932abd0534ea8f20428e1e2bfbfce47e0aefc9021cdb18d71f"
TEMPLATE = "momentum"
# A stand-in template policy hash (blake3 of the string below).
TEMPLATE_HASH_SOURCE = "fixture template: momentum"

T0_US = 1_765_000_000_000_000  # 2025-12-06T05:46:40Z
STEP_US = 10_000_000  # one row per asset every 10 s
MAX_HOLD_US = 300_000_000  # the template's maximum hold: 5 minutes
ASSETS = (
    ("FixtureMintAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA", "FixturePoolAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA"),
    ("FixtureMintBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBB", "FixturePoolBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBB"),
    ("FixtureMintCCCCCCCCCCCCCCCCCCCCCCCCCCCCCCCC", "FixturePoolCCCCCCCCCCCCCCCCCCCCCCCCCCCCCCCC"),
)


def _fmt(v: float) -> str:
    return "" if math.isnan(v) else format(v, ".6g")


def generate(steps: int = 1200, seed: int = 20261207) -> tuple[bytes, dict]:
    """Returns (CSV bytes, sidecar dict)."""
    import blake3

    rng = np.random.Generator(np.random.PCG64(seed))
    lines = [",".join(header(FEATURES))]
    n = 0
    for s in range(steps):
        t = T0_US + s * STEP_US
        sol = float(rng.normal(0.0, 0.01))  # market-wide, same for every asset
        for mint, pool in ASSETS:
            ret = float(rng.normal(0.0, 0.03))
            rvol = float(abs(rng.normal(0.02, 0.01)))
            vol = float(np.exp(rng.normal(6.0, 1.0)))
            flow = float(np.tanh(rng.normal(0.0, 0.6)))
            depth = float(np.exp(rng.normal(10.0, 0.5)))
            top10 = float(rng.uniform(10.0, 60.0)) if rng.random() >= 0.1 else math.nan
            vbs = float(rng.beta(2.0, 2.0)) if rng.random() >= 0.15 else math.nan
            logit = (
                -0.3
                + 1.6 * flow
                + 12.0 * ret
                + (2.0 * (vbs - 0.5) if not math.isnan(vbs) else 0.0)
                - (0.02 * (top10 - 35.0) if not math.isnan(top10) else 0.0)
            )
            p = 1.0 / (1.0 + math.exp(-logit))
            win = rng.random() < p
            u = float(rng.random())
            if win:
                if u < 0.8:
                    outcome, net = "take_profit", float(rng.uniform(0.03, 0.09))
                    hold = int(rng.integers(20, 290)) * 1_000_000
                else:
                    outcome, net = "timeout", float(rng.uniform(0.001, 0.02))
                    hold = MAX_HOLD_US
            else:
                if u < 0.6:
                    outcome, net = "stop_loss", -float(rng.uniform(0.04, 0.07))
                    hold = int(rng.integers(10, 290)) * 1_000_000
                elif u < 0.9:
                    outcome, net = "timeout", -float(rng.uniform(0.002, 0.03))
                    hold = MAX_HOLD_US
                else:
                    outcome, net = "rule", -float(rng.uniform(0.005, 0.04))
                    hold = int(rng.integers(30, 290)) * 1_000_000
            net = float(_fmt(net))  # what the file will hold
            label = "1" if net > 0 else "0"
            row = [str(t), mint, pool, str(t + hold)]
            row += [_fmt(v) for v in (ret, rvol, vol, flow, depth, top10, vbs, sol)]
            row += [label, _fmt(net), outcome]
            lines.append(",".join(row))
            n += 1
    data = ("\n".join(lines) + "\n").encode()
    meta = {
        "format": FORMAT,
        "feature_set": "core",
        "registry_hash": REGISTRY_HASH,
        "template": TEMPLATE,
        "template_policy_hash": blake3.blake3(TEMPLATE_HASH_SOURCE.encode()).hexdigest(),
        "accounting_currency": "SOL",
        "max_hold_us": MAX_HOLD_US,
        "sample_interval_us": STEP_US,
        "from_us": T0_US,
        "to_us": T0_US + (steps - 1) * STEP_US,
        "rows": n,
        "features": list(FEATURES),
        "note": "synthetic fixture with a planted signal (trainer/src/mb_trainer/fixture.py)",
    }
    return data, meta


def gzip_bytes(data: bytes) -> bytes:
    buf = io.BytesIO()
    with gzip.GzipFile(filename="", mode="wb", fileobj=buf, mtime=0, compresslevel=9) as f:
        f.write(data)
    return buf.getvalue()


def write(csv_path: Path, steps: int = 1200, seed: int = 20261207) -> None:
    from .labels import sidecar_path

    data, meta = generate(steps, seed)
    csv_path.parent.mkdir(parents=True, exist_ok=True)
    csv_path.write_bytes(gzip_bytes(data) if csv_path.name.endswith(".gz") else data)
    sidecar_path(csv_path).write_text(json.dumps(meta, indent=2) + "\n")

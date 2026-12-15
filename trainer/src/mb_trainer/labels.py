"""The label export (format `mb-labels/1`): reading and validating it.

See trainer/README.md for the schema. A label export is a CSV file (plain or
gzip) plus a sidecar JSON file beside it (`<stem>.meta.json`, where `<stem>` is
the CSV's name without `.csv` or `.csv.gz`).
"""

from __future__ import annotations

import csv
import gzip
import io
import json
import math
import re
from dataclasses import dataclass
from pathlib import Path

import blake3
import numpy as np

FORMAT = "mb-labels/1"

KEY_COLUMNS = ("t_us", "asset", "pool", "exit_at_us")
LABEL_COLUMNS = ("label", "net_return", "outcome")
OUTCOMES = ("take_profit", "stop_loss", "timeout", "rule")
CURRENCIES = ("SOL", "USDC")

_HEX64 = re.compile(r"^[0-9a-f]{64}$")
_FEATURE_NAME = re.compile(r"^[a-z][a-z0-9_]*$")
# The sidecar's keys: required, then optional.
_META_REQUIRED = (
    "format",
    "feature_set",
    "registry_hash",
    "template",
    "template_policy_hash",
    "accounting_currency",
    "max_hold_us",
    "sample_interval_us",
    "from_us",
    "to_us",
    "rows",
    "features",
)
_META_OPTIONAL = ("git_commit", "created_at", "note")


class LabelError(ValueError):
    """The export does not follow the schema."""


@dataclass(frozen=True)
class Meta:
    format: str
    feature_set: str
    registry_hash: str
    template: str
    template_policy_hash: str
    accounting_currency: str
    max_hold_us: int
    sample_interval_us: int
    from_us: int
    to_us: int
    rows: int
    features: tuple[str, ...]
    git_commit: str | None = None
    created_at: str | None = None
    note: str | None = None

    @staticmethod
    def from_json(obj: dict) -> "Meta":
        if not isinstance(obj, dict):
            raise LabelError("sidecar: not a JSON object")
        unknown = sorted(set(obj) - set(_META_REQUIRED) - set(_META_OPTIONAL))
        if unknown:
            raise LabelError(f"sidecar: unknown keys {unknown}")
        missing = [k for k in _META_REQUIRED if k not in obj]
        if missing:
            raise LabelError(f"sidecar: missing keys {missing}")
        if obj["format"] != FORMAT:
            raise LabelError(
                f"sidecar: format {obj['format']!r} is not supported (this trainer reads {FORMAT})"
            )
        for k in ("registry_hash", "template_policy_hash"):
            if not isinstance(obj[k], str) or not _HEX64.match(obj[k]):
                raise LabelError(f"sidecar: {k} must be 64 lowercase hex digits")
        if obj["accounting_currency"] not in CURRENCIES:
            raise LabelError(f"sidecar: accounting_currency must be one of {CURRENCIES}")
        for k in ("max_hold_us", "sample_interval_us", "from_us", "to_us", "rows"):
            if not isinstance(obj[k], int) or isinstance(obj[k], bool):
                raise LabelError(f"sidecar: {k} must be an integer")
        if obj["max_hold_us"] <= 0 or obj["sample_interval_us"] <= 0:
            raise LabelError("sidecar: max_hold_us and sample_interval_us must be positive")
        if obj["to_us"] < obj["from_us"]:
            raise LabelError("sidecar: to_us is before from_us")
        feats = obj["features"]
        if not isinstance(feats, list) or not feats:
            raise LabelError("sidecar: features must be a non-empty list")
        reserved = set(KEY_COLUMNS) | set(LABEL_COLUMNS)
        for f in feats:
            if not isinstance(f, str) or not _FEATURE_NAME.match(f) or f in reserved:
                raise LabelError(f"sidecar: bad feature name {f!r}")
        if len(set(feats)) != len(feats):
            raise LabelError("sidecar: a feature is listed twice")
        for k in ("feature_set", "template"):
            if not isinstance(obj[k], str) or not obj[k]:
                raise LabelError(f"sidecar: {k} must be a non-empty string")
        return Meta(**{**obj, "features": tuple(feats)})


@dataclass(frozen=True)
class Labels:
    """A validated label export, rows in file order (sorted by `t_us`)."""

    meta: Meta
    t_us: np.ndarray  # int64
    exit_at_us: np.ndarray  # int64
    asset: tuple[str, ...]
    pool: tuple[str, ...]
    x: np.ndarray  # float64, rows x features, NaN = missing
    label: np.ndarray  # float64 (0.0 / 1.0)
    net_return: np.ndarray  # float64
    outcome: tuple[str, ...]
    data_hash: str  # blake3 of the CSV bytes (decompressed)
    meta_hash: str  # blake3 of the sidecar bytes

    def __len__(self) -> int:
        return len(self.t_us)

    @property
    def features(self) -> tuple[str, ...]:
        return self.meta.features

    def max_observed_hold_us(self) -> int:
        return int((self.exit_at_us - self.t_us).max()) if len(self) else 0


def sidecar_path(csv_path: Path) -> Path:
    name = csv_path.name
    for suffix in (".csv.gz", ".csv"):
        if name.endswith(suffix):
            return csv_path.with_name(name[: -len(suffix)] + ".meta.json")
    raise LabelError(f"{csv_path}: a label export ends in .csv or .csv.gz")


def read_csv_bytes(path: Path) -> bytes:
    raw = path.read_bytes()
    if path.name.endswith(".gz"):
        return gzip.decompress(raw)
    return raw


def header(features: tuple[str, ...] | list[str]) -> list[str]:
    return [*KEY_COLUMNS, *features, *LABEL_COLUMNS]


def _parse_int(s: str, what: str, line: int) -> int:
    if not re.fullmatch(r"-?[0-9]+", s):
        raise LabelError(f"line {line}: {what} {s!r} is not an integer")
    return int(s)


def _parse_float(s: str, what: str, line: int, allow_missing: bool) -> float:
    if s == "" or s == "NaN":
        if allow_missing:
            return math.nan
        raise LabelError(f"line {line}: {what} is missing")
    try:
        v = float(s)
    except ValueError:
        raise LabelError(f"line {line}: {what} {s!r} is not a number") from None
    if not math.isfinite(v):
        raise LabelError(f"line {line}: {what} {s!r} is not finite")
    return v


def load(path: str | Path) -> Labels:
    """Reads and validates a label export and its sidecar."""
    path = Path(path)
    side = sidecar_path(path)
    meta_bytes = side.read_bytes()
    meta = Meta.from_json(json.loads(meta_bytes))
    data = read_csv_bytes(path)
    try:
        text = data.decode("utf-8")
    except UnicodeDecodeError as e:
        raise LabelError(f"{path}: not UTF-8: {e}") from None

    reader = csv.reader(io.StringIO(text, newline=""))
    try:
        head = next(reader)
    except StopIteration:
        raise LabelError(f"{path}: empty file") from None
    want = header(meta.features)
    if head != want:
        raise LabelError(f"{path}: header {head} differs from the schema's {want}")

    nf = len(meta.features)
    t, ex, assets, pools, xs, lab, net, out = [], [], [], [], [], [], [], []
    prev_t = None
    for i, row in enumerate(reader):
        line = i + 2
        if len(row) != len(want):
            raise LabelError(f"line {line}: {len(row)} fields, expected {len(want)}")
        ti = _parse_int(row[0], "t_us", line)
        ei = _parse_int(row[3], "exit_at_us", line)
        if prev_t is not None and ti < prev_t:
            raise LabelError(f"line {line}: rows must be sorted by t_us")
        prev_t = ti
        if not (meta.from_us <= ti <= meta.to_us):
            raise LabelError(f"line {line}: t_us {ti} is outside the sidecar's range")
        if ei <= ti:
            raise LabelError(f"line {line}: exit_at_us must be after t_us")
        if ei - ti > meta.max_hold_us:
            raise LabelError(
                f"line {line}: held {ei - ti} µs, longer than max_hold_us {meta.max_hold_us}"
            )
        if not row[1] or not row[2]:
            raise LabelError(f"line {line}: asset and pool are required")
        feats = [
            _parse_float(row[4 + j], meta.features[j], line, allow_missing=True)
            for j in range(nf)
        ]
        lbl = row[4 + nf]
        if lbl not in ("0", "1"):
            raise LabelError(f"line {line}: label must be 0 or 1")
        nr = _parse_float(row[5 + nf], "net_return", line, allow_missing=False)
        if (lbl == "1") != (nr > 0):
            raise LabelError(f"line {line}: label {lbl} disagrees with net_return {nr}")
        oc = row[6 + nf]
        if oc not in OUTCOMES:
            raise LabelError(f"line {line}: outcome {oc!r} is not one of {OUTCOMES}")
        t.append(ti)
        ex.append(ei)
        assets.append(row[1])
        pools.append(row[2])
        xs.append(feats)
        lab.append(float(lbl))
        net.append(nr)
        out.append(oc)

    if len(t) != meta.rows:
        raise LabelError(f"{path}: {len(t)} rows, the sidecar says {meta.rows}")
    if not t:
        raise LabelError(f"{path}: no rows")
    return Labels(
        meta=meta,
        t_us=np.asarray(t, dtype=np.int64),
        exit_at_us=np.asarray(ex, dtype=np.int64),
        asset=tuple(assets),
        pool=tuple(pools),
        x=np.asarray(xs, dtype=np.float64).reshape(len(t), nf),
        label=np.asarray(lab, dtype=np.float64),
        net_return=np.asarray(net, dtype=np.float64),
        outcome=tuple(out),
        data_hash=blake3.blake3(data).hexdigest(),
        meta_hash=blake3.blake3(meta_bytes).hexdigest(),
    )

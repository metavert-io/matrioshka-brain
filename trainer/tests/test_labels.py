import json
import math
import shutil
from pathlib import Path

import pytest

from mb_trainer import fixture, labels

FIXTURES = Path(__file__).resolve().parent.parent / "fixtures"
CSV = FIXTURES / "labels.csv.gz"


def test_fixture_loads():
    lab = labels.load(CSV)
    assert len(lab) == lab.meta.rows == 3600
    assert lab.features == fixture.FEATURES
    assert lab.meta.accounting_currency == "SOL"
    assert set(lab.outcome) == set(labels.OUTCOMES)
    assert ((lab.label == 1) == (lab.net_return > 0)).all()
    assert lab.max_observed_hold_us() <= lab.meta.max_hold_us
    # ret_5m is never missing; vault_buy_share_5m sometimes is.
    assert not math.isnan(lab.x[:, 0].sum())
    j = lab.features.index("vault_buy_share_5m")
    assert 0 < sum(math.isnan(v) for v in lab.x[:, j]) < len(lab)


def test_generator_reproduces_the_committed_fixture():
    data, meta = fixture.generate()
    assert data == labels.read_csv_bytes(CSV)
    assert json.loads((FIXTURES / "labels.meta.json").read_text()) == meta


def _write(tmp: Path, text: str, meta: dict | None = None) -> Path:
    p = tmp / "x.csv"
    p.write_text(text)
    _, m = fixture.generate(steps=1)
    m = {**m, **(meta or {})}
    m["rows"] = text.count("\n") - 1
    m["to_us"] = fixture.T0_US + 3600 * 1_000_000
    (tmp / "x.meta.json").write_text(json.dumps(m))
    return p


def _row(t=fixture.T0_US, ex=None, label="1", net="0.05", outcome="take_profit", feats=None):
    ex = t + 60_000_000 if ex is None else ex
    feats = feats or ["0.1"] * len(fixture.FEATURES)
    return ",".join([str(t), "A", "P", str(ex), *feats, label, net, outcome])


def _csv(*rows):
    return ",".join(labels.header(fixture.FEATURES)) + "\n" + "".join(r + "\n" for r in rows)


def test_missing_values(tmp_path):
    feats = ["", "NaN"] + ["1"] * (len(fixture.FEATURES) - 2)
    lab = labels.load(_write(tmp_path, _csv(_row(feats=feats))))
    assert math.isnan(lab.x[0, 0]) and math.isnan(lab.x[0, 1]) and lab.x[0, 2] == 1.0


@pytest.mark.parametrize(
    "rows, match",
    [
        ((_row(label="1", net="-0.01"),), "disagrees"),
        ((_row(label="0", net="0.01"),), "disagrees"),
        ((_row(t=fixture.T0_US + 10), _row(t=fixture.T0_US)), "sorted"),
        ((_row(ex=fixture.T0_US + fixture.MAX_HOLD_US + 1),), "max_hold_us"),
        ((_row(ex=fixture.T0_US),), "after t_us"),
        ((_row(outcome="moon"),), "outcome"),
        ((_row(net=""),), "missing"),
        ((_row(feats=["inf"] + ["1"] * (len(fixture.FEATURES) - 1)),), "finite"),
        ((_row()[: -len(",take_profit")],), "fields"),
    ],
)
def test_bad_rows(tmp_path, rows, match):
    with pytest.raises(labels.LabelError, match=match):
        labels.load(_write(tmp_path, _csv(*rows)))


def test_bad_header_and_sidecar(tmp_path):
    good = _csv(_row())
    with pytest.raises(labels.LabelError, match="header"):
        labels.load(_write(tmp_path, good.replace("ret_5m", "ret_6m", 1)))
    with pytest.raises(labels.LabelError, match="unknown keys"):
        labels.load(_write(tmp_path, good, {"surprise": 1}))
    with pytest.raises(labels.LabelError, match="format"):
        labels.load(_write(tmp_path, good, {"format": "mb-labels/2"}))
    with pytest.raises(labels.LabelError, match="accounting_currency"):
        labels.load(_write(tmp_path, good, {"accounting_currency": "EUR"}))
    with pytest.raises(labels.LabelError, match="registry_hash"):
        labels.load(_write(tmp_path, good, {"registry_hash": "abc"}))


def test_plain_csv_and_gzip_hash_the_same(tmp_path):
    plain = tmp_path / "labels.csv"
    plain.write_bytes(labels.read_csv_bytes(CSV))
    shutil.copy(FIXTURES / "labels.meta.json", tmp_path / "labels.meta.json")
    assert labels.load(plain).data_hash == labels.load(CSV).data_hash

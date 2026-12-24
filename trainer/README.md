# mb-trainer

Trains LightGBM models on the brain's label exports and writes them as
`crates/models` GBDT artifacts (manifest, weights, test vectors), which the
engine's scorer loads and verifies. It also trains Wallet Forensics'
pairwise model from the brain's pairs export (`make pairs`, below). Python 3.13, managed with
[uv](https://docs.astral.sh/uv/); every version is pinned in `uv.lock`.

```bash
make train                                 # from the repo root: trains on the fixture
make train LABELS=/path/labels.csv.gz OUT=/tmp/run SEED=7
make train LABELS=… STAGE=1                # then stage OUT/model on the brain for an agent to import
cd trainer && make test                    # pytest
cd trainer && make check-fixture           # the fixture's artifact must match expected_hash.txt
cd trainer && make fixture                 # regenerate the fixture, its model and the expected hash
```

`make train` prints a report and the artifact's hash, and writes `OUT/model/`
(the artifact) and `OUT/report.json` (folds, θ, held-out results, versions,
platform). `uv run python -m mb_trainer train --help` lists every option.

## Getting the model into the brain

Two ways, both through the same import checks (the feature registry, every
input, every test vector; the hash is over the files' exact bytes):

- **Import it yourself**: `mb model import OUT/model` (owner, or an agent key
  with the propose scope). An agent with a shell can also send the files to
  `model.import` itself, `model.bin` as base64.
- **Stage it for an agent without a shell**: `mb model stage OUT/model` (owner;
  `MB_API` and `MB_OWNER_TOKEN` as for any owner command), or
  `make train … STAGE=1`, which runs it after training. The brain keeps the
  exact files under `<models dir>/staging/<hash>/` (by default
  `data/models/staging/`) without importing them, checked as an import would
  check them. Staging the same files again changes nothing. An agent lists
  what is ready with `model.staged` (`mb model staged`) and imports it with
  `model.import {"staged": "<hash>"}` (`mb model import --staged <hash>`);
  the brain reads the files again and refuses them if they changed since
  they were staged. Staged artifacts are removed after 7 days; imported
  models stay.

## The label export: `mb-labels/1`

Written by the brain's label job (Phase 5 step 5.9); this is the contract
between that job and the trainer. Two files side by side:

- `<stem>.csv` or `<stem>.csv.gz`: the rows.
- `<stem>.meta.json`: the sidecar.

### Rows

UTF-8 CSV with a header, one row per sampled decision point (per asset, every
`sample_interval_us`), sorted by `t_us`. Columns, in this order:

| Column | Type | Meaning |
|---|---|---|
| `t_us` | integer | Decision time, µs since the Unix epoch. Features are as of this time (`available_at <= t_us`). |
| `asset` | string | The traded token's mint. |
| `pool` | string | The pool the template's entry was routed through. |
| `exit_at_us` | integer | When the template's exit happened (`> t_us`, at most `max_hold_us` later). |
| *features* | float | One column per feature, named as in the feature registry (`crates/features/src/registry.rs`), in the order the sidecar lists them. Empty (or `NaN`) is missing. Infinities are not allowed. |
| `label` | 0 or 1 | 1 when the trade was net positive after every cost, i.e. exactly when `net_return > 0`. |
| `net_return` | float | The trade's net result as a fraction of its size, in the accounting currency, after pool fees, network fees, tips, rent, impact and execution costs. |
| `outcome` | string | How the template exited: `take_profit`, `stop_loss`, `timeout` or `rule`. |

### Sidecar

```json
{
  "format": "mb-labels/1",
  "feature_set": "core",
  "registry_hash": "<64 hex: the feature registry's hash>",
  "template": "momentum",
  "template_policy_hash": "<64 hex: the template policy version's hash>",
  "accounting_currency": "SOL",
  "max_hold_us": 300000000,
  "sample_interval_us": 10000000,
  "from_us": 1765000000000000,
  "to_us": 1765011990000000,
  "rows": 3600,
  "features": ["ret_5m", "rvol_5m", "..."],
  "git_commit": "<optional: the brain's commit>",
  "created_at": "<optional>",
  "note": "<optional>"
}
```

`accounting_currency` is `SOL` or `USDC`. `max_hold_us` is the template's
maximum hold (its timeout); the trainer's embargo is at least this. Unknown
keys are rejected, so a new key means a new format version. The trainer checks
every rule above and refuses a file that breaks one.

The dataset hash in the manifest is blake3 over the CSV bytes (decompressed,
so a plain and a gzip copy hash the same).

## Training

- **Objective:** LightGBM `binary` on `label`: the model's output is
  P(net positive after all costs).
- **Folds:** walk-forward by `t_us`. The last 20% of rows (by time) are held
  out. The rest is cut into `folds + 1` blocks (4 folds by default); fold *k*
  validates on block *k* and trains on earlier rows. Cut points never split
  rows that share a `t_us`.
- **Embargo:** a row trains for a window starting at *s* only if
  `t_us < s - embargo` and `exit_at_us < s`, where the embargo is one maximum
  hold (`max(max_hold_us, the longest hold in the data)`). No training label
  can have seen a price from the validation window. The same rule separates
  the final model's training rows from the held-out rows.
- **θ:** chosen on the pooled out-of-fold predictions, from 0.01 to 0.99 in
  steps of 0.01: the θ whose rows (`p >= θ`) have the highest summed
  `net_return`, among those taking at least `max(20, 1%)` of the rows; ties go
  to the higher θ. The report says whether that net was positive.
- **Metrics,** per fold and on the held-out rows: AUC, log loss, and trading
  every row at or above θ (trades, net, mean, hit rate). That net is a sum of
  `net_return` per row: a label-level figure, not a backtest (overlapping
  rows of one asset all count).
- **The exported model** is trained on every development row the embargo
  allows before the held-out rows; the held-out figures are that model's.

## Determinism

The same export, seed and code give a byte-identical artifact:
- LightGBM runs single-threaded (`num_threads=1`) with `deterministic=True`,
  `force_row_wise=True` and a fixed `seed`; no bagging or feature
  subsampling; predictions also use one thread.
- Python, LightGBM, numpy and scipy are pinned (`.python-version`, `uv.lock`;
  CI uses `uv sync --locked`); their versions are recorded in the manifest.
- Rows are used in file order; nothing written depends on the clock, paths or
  the machine (the platform is recorded only in `report.json`).
- The git commit goes into the manifest (`--commit auto`: HEAD, `-dirty` when
  `trainer/` has uncommitted changes), so two runs at one commit match. The
  fixture is trained with `--commit none` so its hash is the same at every
  commit: that is what `expected_hash.txt` pins.

Checked by `tests/test_train.py` (train twice, compare bytes; train the
fixture, compare with the committed artifact) and by CI's `trainer` job. The
fixture's hash was the same on macOS arm64 and Linux x86_64. LightGBM does
not promise identical floating point across platforms or compilers; if a
pinned upgrade ever makes them differ, CI's platform is the reference.

## The artifact

`OUT/model/` is an mb-models artifact (`crates/models/src/artifact.rs`):

- `manifest.toml`: `format = "gbdt"`, `output = "probability"`, the inputs
  (feature names in column order), `feature_set` and `registry_hash` from the
  sidecar, and `[provenance]`: dataset hash and format, rows and training rows,
  folds, embargo, where the held-out rows start, θ (`threshold`), template and
  its hash, currency, seed, the LightGBM parameters (canonical JSON), the
  commit, and `[provenance.libraries]`.
- `model.bin`: the `Gbdt` arrays, postcard-encoded. Internal nodes are
  numbered in pre-order, so children come after their parents; leaf values
  include LightGBM's initial score (it folds it into the first tree), so
  `base_score` is 0; the link is the sigmoid.
- `test_vectors.json`: inputs and **LightGBM's own `predict` output** for:
  24 held-out rows; all inputs missing; each input missing in turn; all
  zero and the near-zero band; and inputs exactly on a split threshold. The
  tolerance is 1e-12 (absolute; on one machine the two agree bit for bit).
  The trainer refuses to write an artifact our arrays don't reproduce, and
  `crates/models` refuses to load one whose vectors fail
  (`crates/models/src/tests/trainer_fixture.rs` loads the committed fixture).

### What our format can't hold, and how training avoids it

Our scorer goes left when `x <= threshold`, a NaN goes left when
`default_left` is set, and the score is `sigmoid(Σ leaves)` in tree order.

| LightGBM feature | Our format | What the trainer does |
|---|---|---|
| `missing_type = NaN` (the feature had NaN in training) | Same rule | Copies `default_left`. |
| `missing_type = None` (no NaN in training): LightGBM reads a NaN as 0.0 | No such rule | Sets `default_left = (0.0 <= threshold)`, the branch 0.0 takes. A NaN in a feature never missing in training is scored as LightGBM scores it. |
| `missing_type = Zero` (`zero_as_missing`) | None | `zero_as_missing=False`; refused if present. |
| Inputs with \|x\| <= 1e-35 are read as 0.0 | Raw comparison | Thresholds inside that band (LightGBM puts splits at ±1e-35 around zero) move to its edge, so every input branches as in LightGBM. |
| Categorical splits | None | No categorical features (`categorical_feature=[]`, numeric arrays only); refused if present. |
| Linear trees, multiclass, random-forest averaging, other objectives | None | `linear_tree=False`, `objective=binary`, `sigmoid=1`; anything else is refused. |

## Tests

- `tests/test_folds.py`: the embargo on every fold and on the held-out set,
  planted rows on both sides of it, rows sharing a time, bad inputs.
- `tests/test_metrics.py`: AUC, log loss, θ selection (best net, ties,
  minimum trades, no profit).
- `tests/test_artifact.py`: postcard bytes, the artifact hash against the
  Rust pin, manifest TOML, LightGBM against our arrays bit for bit with NaN,
  zeros, the near-zero band and exact thresholds, refusal of unsupported
  models.
- `tests/test_labels.py`: the schema's rules, and the generator reproducing
  the committed fixture.
- `tests/test_train.py`: determinism, the committed fixture's hash, the
  planted signal found, manifest and vectors.
- `tests/test_pairs.py`: the pairs export's schema and refusals, the
  fixture is the brain's export (its blake3), determinism and the committed
  pairs artifact, Platt scaling (known parameters recovered, among them
  a ≈ 0.439 for margins at ±5 with positive rates 10%/90%; a rare class far
  out converges; separable margins converge or fail loudly; garbage is
  refused; calibration no worse on held-out rows), scores that can't
  overflow, the planted pairs found.

## The fixture

`fixtures/labels.csv.gz` (+ `labels.meta.json`) is synthetic: 3 assets, a row
every 10 s for 1,200 steps, 8 registry features, a planted signal (flow
imbalance, 5-minute return, vault buy share; top-10 holder share against).
`fixtures/model/` is the artifact trained from it with `--commit none`, and
`fixtures/expected_hash.txt` its hash. Generated by
`src/mb_trainer/fixture.py` (seeded); `make fixture` rewrites all three.

## Wallet Forensics' pairwise model (`make pairs`)

The second thing the trainer makes: the pairwise model the brain's Wallet
Forensics validation suite evaluates (docs/forensics-validation.md). It is
only ever used to order behavioural links the rules already found (which
are worth showing first), never as evidence, and only after a validation
pass says it passed and the owner turns `community.wallets.model` on.

```bash
mb wallets pairs --out /tmp/pairs          # the latest export (owner)
cd trainer && make pairs PAIRS=/tmp/pairs/pairs.csv PAIRS_OUT=out/pairs
mb wallets model install out/pairs/model   # the brain checks it, then evaluates it on its next pass
cd trainer && make check-pairs-fixture     # on macOS: the pairs fixture's artifact must match its hash (Linux rounds its last digits differently; `make test` compares the answers)
```

### The pairs export: `mb-pairs/1`

Written by every validation pass whose earlier half holds at least 100
paper-trail pairs. A CSV (plain or gzip) and its sidecar
`<stem>.meta.json`. No addresses: one row per pair of wallets.

| Column | Meaning |
|---|---|
| `period` | `fit` (the tape's earlier half: training and calibration) or `eval` (the later half: measured only) |
| `t_us` | the pair's latest graduate in its half (µs): the order the calibration slice is cut by |
| `stratum` | the less active wallet's activity stratum (0: under 10 coins, 1: 10–29, 2: 30–99, 3: 100 or more) |
| `label` | 1 when a paper trail joins the pair (a positive), else 0 (unlabelled, never "unrelated") |
| `route` | the positive's route: `funding` (funding, transfers, lookup-table authority), `co_signed`, `both`; empty when unlabelled |
| `sample` | `positive`, or how the unlabelled pair was drawn within the positive's stratum: `random` (over every pair of the half's traders) or `together` (pairs that entered a coin together) |
| *features* | the `forensics-pair/1` set in the sidecar's order (empty: missing): co-trading statistics, timing, fingerprint similarities with their base rates; never funding-derived |

The sidecar's keys, all required, no others: `format` (`mb-pairs/1`),
`feature_set` (`forensics-pair/1`), `registry_hash` (SHA-256 over the
feature set's name and the features' names, one a line: the brain's
`pairs::registry_hash`), `features`, `from_us`, `split_us`, `to_us`, `rows`,
`fit_rows`, `eval_rows`, `fit_positives`, `eval_positives`, `neg_per_pos`
(20), `seed`, `method`, `suite`. A labelled row is always the positive
sample with a route; an unlabelled one never has a route.

### Training (`mb-trainer pairs`)

- **PU learning.** LightGBM `binary` (the same deterministic parameters as
  `train`) on labelled against unlabelled pairs: the unlabelled ones hold
  related pairs without a paper trail, so this "non-traditional" classifier
  ranks as P(related | x) would.
- **Calibration.** The fit rows are ordered by `t_us`; the last 20%
  (`--calib`) are held out of the trees and Platt-scale them (logistic
  regression on the raw margin with a tiny ridge: damped Newton from (1, 0)
  with a backtracking line search on a stable log loss, a clamped sigmoid
  and a Newton-decrement stop; it refuses to export, rather than return a
  wrong scaling, when it doesn't converge; deterministic). The scaling
  is folded into the artifact: every leaf times `a`, `base_score` = `b`,
  so the artifact outputs the calibrated P(labelled | x) at the export's
  sampling mix. The test vectors are that calibrated output; our arrays
  must reproduce it within 1e-12.
- **Measured, not tuned, on `eval`**: AUC and calibration error before and
  after Platt scaling go into `report.json`; the brain measures the model
  again on its own next pass (AUC with an interval, calibration error, and
  whether ordering the flagged pairs by it keeps the labelled ones first).
- The manifest: `feature_set` and `registry_hash` from the sidecar,
  `dataset_format = "mb-pairs/1"`, `holdout_from_us` the calibration slice's
  start, `params` the LightGBM parameters plus `platt`, `calib` and
  `neg_per_pos`.

### The pairs fixture

`fixtures/pairs/` is the brain's export of a synthetic tape with planted
operators and confounds (`validate::planted(7, 320, 500, 0.8, 0.7)`):
`pairs.csv.gz` with its sidecar, `export_blake3.txt` (the CSV's blake3,
which the brain's `the_trainers_pairs_fixture_is_this_export` test pins
too), `model/` trained from it with `--commit none`, and
`expected_hash.txt`. When the brain's export changes:
`FORENSICS_WRITE_PAIRS_FIXTURE=1 cargo test -p mb-service the_trainers_pairs_fixture`
writes the new CSV and sidecar, then `make pairs-fixture` gzips it (no
timestamp), trains it and writes the hash. The brain's
`the_trainers_pairs_model_passes_on_its_world` loads the model and requires
it to pass the suite's model bar on that world's later half.

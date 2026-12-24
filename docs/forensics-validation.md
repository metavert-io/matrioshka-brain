# Wallet Forensics: the validation suite and the pairwise model

The suite measures how often each behavioural ("moving together") link type of `ownership/2`
(`docs/ownership-2.md`) is right, and only its measurements can put behavioural links on public pages
(decision C: at least 90% precision on the masked-funding test and two independent kinds of evidence). Its method (masked funding with every
funding-derived feature hidden, time split, activity strata, PU-aware, precision at the deployed base rate,
independent signal families, drift monitoring) is described below. The pairwise model is trained on its export, evaluated
by it, and only ever orders links.

Code: `crates/service/src/community/forensics/validate.rs` (the suite, pure), `pairs.rs` (the model's features
and loading, pure), `vjob.rs` (the job, drift, the model's install and ranker), `vhttp.rs` (routes); store
`crates/store/src/community_forensics_validation.rs`; migration `9039_community_forensics_validation.sql`; the
trainer's `pairs` command (`trainer/src/mb_trainer/pairs.py`, `trainer/README.md`). The suite's version is
`validation/1`.

## 1. What a pass reads

The tape as a run reads it (`tape::load_halves`: `done` windows only), over `community.wallets.validate_days`
(28) days, at most 8,000 graduates and 8 million swaps (the newest first; older ones are counted as
`coins_cut`). Graduates are ordered by time and split at the median (`tape::split_time`): the **earlier half**
fits the pairwise model, the **later half** is where everything is measured. With the default 28 days the later
half is about the 14 days a run reads, so the population and its base rates are the deployed ones. Each payer's
setting combinations and lookup tables are aggregated by the database within each half on its own (aggregated
over the whole span, a use would carry the first transaction's coin: a payer's later-half uses would vanish from
the later half and the earlier half would keep their counts); the whole tape still sees each payer once with
every transaction. A pass takes the link job's turn (one heavy computation at a time), and one admission covers
every pass (`VState::claim`, a compare-and-swap): a scheduled or drift look skips while another pass runs, the
owner's request gets 409, and only the pass that claimed it releases it. Measured (`validate::tests::validation_at_size`, release build,
`FORENSICS_VSIZE=6000,3000`): 8.16 million swaps over 6,000 graduates in 93 seconds with a peak of 1.41 GB (the
synthetic tape's construction included; on a busy machine).

## 2. Positives: paper trails, by two routes

A pair is **labelled** when an ownership-channel link (moderate or strong) joins it on the whole tape, computed
exactly as a run computes paper trails (`prints::links` with the confound filters and hubs). Two routes, chosen
differently, so the labels' selection can be checked:

- the **funding route**: funding, transfers, lookup-table authority (`funded`, `shared_funder`, `sent`,
  `rent_to`, `shared_destination`, `shared_sender`, `alt_authority`, `shared_alt_authority`);
- the **co-signed route**: transactions both signed (`paid_for`, `same_tx`).

Every recall is reported for each route on its own.

## 3. Masked funding

Behaviour is computed on a copy of the later half with every funding-derived and paper-trail input removed:
first funders and their times, how many wallets each funder funded (so funder hubs are gone too), every
destination and rent-return target (so destination hubs are gone too), and the ownership map's paper trails (its
coordination links, split holdings and same-slot buying, stay). Then the run's analysis (`run::analyse`, with the
confound filters) finds the behavioural links, and the question is whether they recover the labelled pairs.

## 4. The population, strata, and PU

The **population** is every pair of the later half's traders. Each pair is in the stratum of its less active
wallet (coins entered: under 10, 10–29, 30–99, 100 or more: `cotrade::STRATA`). Pairs without a paper trail are
**unlabelled**, never "unrelated": some are related pairs whose trail the tape doesn't show.

For each behavioural type at each strength it can take, over the population:

- **flagged** pairs, of them **labelled**; **recall** (labelled pairs flagged, of all labelled pairs), overall
  and per route, with Wilson 95% intervals;
- per stratum: recall, and the false-positive rate over **every** unlabelled pair of the stratum (counted
  exactly, not sampled: the flagged pairs are few and the rest are known by counting), and the
  **activity-matched** false-positive rate (the strata weighted as the positives are) with the lift;
- the **labelled precision** (labelled of flagged; every flagged unlabelled pair counted wrong): a lower bound
  on the precision;
- the **label frequency** c, the share of related pairs a paper trail shows, estimated by capture–recapture over
  the two routes: the funding route's rate among co-signed pairs estimates its rate among all related pairs, so
  related pairs ≈ funding-route pairs / that rate, and c = labelled pairs / related pairs. Used only when the two
  routes share at least 20 pairs and, for the type, the two routes' recalls agree (their intervals overlap: the
  labels look like a fair sample of related pairs, as the correction assumes); else c = 1. Positive dependence
  between the routes makes c too high, so the corrected precision too low (conservative);
- the **precision at the deployed base rate**: labelled precision / c, with the deployed base rate
  (labelled pairs / (c × population)) reported beside it;
- the **gate value**: a 95% lower bound of that precision: the exact (Clopper–Pearson) 97.5% lower end of the
  labelled precision over the 97.5% upper end of c. c's upper end comes from the exact upper end of the funding
  route's capture rate among co-signed pairs (a spread that doesn't vanish as the rate nears 1, as the Wald
  variance does). Each end misses at most 2.5% of the time, so the quotient is above the true precision at most
  5% of the time, and in the suite's enumeration at 50 flagged pairs at most 2.5% for every precision from 0.9
  to 1 (`validate::tests::the_gate_misses_at_most_its_share_at_fifty_pairs`). When c isn't used (not
  estimated, the routes' recalls disagree, or the cell's labelled share is above c's upper end: more of its
  pairs carry a paper trail than related pairs ever do, so the labels aren't a fair sample for that cell and the
  correction would overstate it, `label_frequency_fits` false) the gate is the labelled precision's exact lower
  end. It is never above 1, and 50 of 50 labelled gives about 0.929, never 1. This is what is written as
  `precision_rate` (and `error_rate` = 1 − it): a measured rate is always the cautious end.

The **two-family rule** (pairs with links of two or more coordination families) is measured the same way, as a
rule of its own.

## 5. Are the families independent?

The two-family bar treats two kinds of evidence as two; that holds only if, among unrelated pairs, one kind
doesn't make the other likelier. For each pair of coordination families (timing, settings, holdings): the pairs
both flag among unlabelled pairs (O) against what independence gives within each stratum (E = Σ n_A n_B / N),
after taking out the related pairs without a paper trail the label frequency says are among them (the labelled
pairs both flag × (1 − c) / c), and the same among labelled pairs.

- **dependent** when that excess is significantly above 3 times chance (a one-sided Poisson test at 5%) **and**
  larger than the bar's error allowance of the pairs both families flag (10% of them): it would let more
  unrelated pairs over the two-family bar than the bar tolerates;
- **not enough** when either family flagged fewer than 50 pairs;
- **independent** (close to it) otherwise.

Only family pairs the latest fresh pass found independent count together toward the bar (`Gate::validated_families`
takes the largest set of validated families that are pairwise independent).

## 6. Without the filters

The same measurement with the confound filters off (no bot classes, no software templates, no hubs, no
copy-traders) is in every report: what the filters are worth. On the suite's synthetic world the copy-traders
and the trading app's common settings bring the strong co-entries' precision from above 90% to under 60%.

Without the filters nothing stops a popular app's default settings from pairing every one of its users (the
software rule is one of the filters), which is quadratic: 10,000 payers on one combination would make about 50
million links. So in this measurement a combination used by more than 200 payers
(`validate::UNFILTERED_SETTINGS_CAP`) links only the pairs among 200 of them, chosen by the pass's seed
(`Params::settings_cap`, `prints::sampled`), and the report says which combinations were sampled and how many
pairs were left out (`without_filters_sampled`; its page says the unfiltered figures are from a sample). Runs
never sample: with the filters a combination is software at 25 payers.

## 7. Minimum samples: nothing is written below them

| what | minimum | below it |
|---|---|---|
| days of graduates on the tape (both halves) | 7 | "not enough yet": nothing measured or written |
| graduates with `done` windows in the later half | 150 | the same |
| paper-trail pairs among the later half's traders | 50 | the same |
| flagged pairs of a type at a strength | 50 | that cell isn't written ("too few to measure") |
| pairs both routes label (for c) | 20 | c = 1 (the labelled precision stands) |
| positives per route (to compare their recalls) | 20 | not compared |
| flagged pairs per family (independence) | 50 | "not enough": the pair of families doesn't count |
| paper-trail pairs in the earlier half (training export) | 100 | no export |
| the bar | 90% | the type stays internal |

A pass over too little tape stores a `not_enough` report ("Not enough yet", with the reasons) and writes nothing
to `community_forensics_validation`: every behavioural link stays "not yet measured" and internal. The tape turns
on with this release; the first passes will say so until it has collected about a week of graduates.

## 8. The pairwise model (item 7)

**Features** (`pairs::FEATURES`, set `forensics-pair/1`, registry hash SHA-256 over the set's name and the
names), each pair's computed from one tape with that tape's complete classification (`run::confounds`: the
confound filters and the copy-traders the entry test's lead–lag finds, exactly as a run tags them), for the
export's rows of both halves, the evaluation and the ranking alike: activity (coins entered, least and most), coins both entered and their share, the co-entry and co-exit
statistics exactly as `cotrade` computes them (support, chance's expectation, −log10 p), same-slot entries, the
lead share and the typical gap, uncommon settings both used and the rarest one's base rate, a shared software
template, lookup tables both used and the rarest one's users, third payers of both, the ownership map's split
holdings and same-slot buying, and how many of the two the filters leave out. **Never** funding-derived or a
paper trail: no funders, funding times, destinations, rent-return targets, lookup-table authorities, transfers or
co-signed links.

**The export** (`mb-pairs/1`, schema in `trainer/README.md`): from each half, every labelled pair among its
traders and 20 unlabelled pairs per labelled one within its stratum (half at random over the population, half
among pairs that entered a coin together), features from that half's tape alone; no addresses. Kept for the
latest four passes; `mb wallets pairs --out <dir>` writes it.

**Training** (`make pairs` in `trainer/`): PU learning (LightGBM, labelled against unlabelled: it ranks as
P(related | x)), Platt-calibrated on the fit rows' latest 20% (held out of the trees; damped Newton with a
backtracking line search on a stable log loss and a clamped sigmoid, refusing to export when it doesn't
converge), the scaling folded into the artifact; an mb-models GBDT artifact whose test vectors are the
calibrated output.

**Install and evaluation**: `mb wallets model install <dir>` (owner) checks the artifact (its inputs are exactly
the feature set by name, its feature set and registry hash are this build's, it outputs a probability, its test
vectors pass) and keeps it by hash. The next pass evaluates the latest installed model on the later half: the PU
AUC (labelled against the sampled unlabelled pairs) with a Hanley–McNeil interval, the calibration error over ten
bins, and whether ordering the flagged pairs by it keeps the labelled ones first. It **passes** with at least 50
positives, the AUC's lower end ≥ 0.8, a calibration error ≤ 0.05, and the top half of the flagged pairs by score
at least as often labelled as all of them.

A passing evaluation records what it was computed on (`model.evaluated_on`: the feature set, its registry hash,
the later half's length in days, masked, the classification).

**Use**: only with `community.wallets.model` on (default off) **and** the latest fresh pass having evaluated that
very model on this build's features and said it passed, the link job scores each behavioural link's pair and
stores the score as `facts.rank`. The features are built exactly as the evaluation built them: over the run
tape's latest window of the evaluated length (the later half's), masked, with the run's complete
classification (`vjob::rank`). It refuses to rank (`vjob::rankable`, said in `mb wallets model`) when the
evaluation didn't record that, when the feature set differs, or when runs read fewer days
(`community.wallets.link_days`) than the window; a run whose tape doesn't reach back the window isn't ranked. A
wallet's behavioural links are listed by strength, then by it (the page keeps that order). It never makes a
link, never changes a strength or the gate, and is never shown.

## 9. When it runs, drift, and the agenda

- `community.wallets.validate` (default on): a pass every `community.wallets.validate_every_days` (7) days; a day
  after a `not_enough` pass; six hours after a failed one. The owner runs one at once with
  `POST /api/community/owner/forensics/validate` or `mb wallets validate`.
- **Drift**, two ways. Every link run compares each behavioural type and strength's share of flagged pairs with a
  paper trail (50 flagged pairs or more) against the run-comparable baseline its last measurement stored
  (`run_baseline`: during the pass, the same share in a run over the tape's latest `link_days`, unmasked, computed
  exactly as the watch computes it on a run, `validate::live_shares`; never the masked labelled precision, which
  measures something else); a drop of `community.wallets.drift_points` (0.05) or more asks for an early pass (at
  most one a day) and puts an agenda item up. Every pass compares its measurements with the previous ones
  (those older than `validation_max_age_days` count for nothing): a cell that fell by the threshold, fell below
  the bar, or was above it and can't be measured now (reported once, by the pass right after the one that
  measured it) raises the agenda item `wallets_validation_drift`.
- Measurements count only while fresh: older than `community.wallets.validation_max_age_days` (35) days, a type
  is "being validated" again until a pass measures it.
- Method cards show the date their types were measured; every link's error rate says it.

## 10. The report

Every pass stores a report (`community_forensics_reports`): state (`measured`, `not_enough`, `failed`), trigger,
the span and split, the cells above the bar, the independent family pairs, the model evaluated, the report JSON
(kept as evidence: source `brain`, endpoint `wallets.validation`) and its Markdown, and the owner's failure
examples with wallets (the report others see describes them without: type, strength, stratum, coins both
entered, the statistic). Served at `GET /api/community/forensics/validation` (JSON; the owner's token adds the
wallets) and `/api/community/forensics/validation.md`, and through the developers' door at
`/api/v1/wallets/validation[.md]`, summarised in the methods answer (`validation`) and on the Forensics landing
("How well it works: the validation report"); `mb wallets validation [--md]`. While Wallet Forensics is for
holders, the report sits behind exactly the section's gate (`forensics::http::access`, as the method cards): on
the site a holder's session or the owner's token, through `/api/v1` a working developer key whose wallet holds the
minimum, a partner key, an agent token or the owner's token; answers are `private` and vary by `Authorization`
and `Cookie`.

## 11. Tables and settings

| table | what |
|---|---|
| `community_forensics_reports` | every pass (above) |
| `community_forensics_validation` (9038, + `report_id`) | the written cells: type, strength, `precision_rate` (the gate value), `error_rate`, `n` (flagged pairs), `base_rate`, the cell's report |
| `community_forensics_pairs` | the training export of the latest four passes |
| `community_forensics_models` | installed pairwise models by hash (the three files, the trainer's report) |

| setting | default | meaning |
|---|---|---|
| `community.wallets.validate` | `true` | run the suite (weekly, on drift, on the owner's request) |
| `community.wallets.validate_every_days` | `7` | days between scheduled passes |
| `community.wallets.validate_days` | `28` | days of tape a pass reads (both halves) |
| `community.wallets.drift_points` | `0.05` | the drop that is drift |
| `community.wallets.validation_max_age_days` | `35` | measurements older than this stop counting |
| `community.wallets.model` | `false` | let a passing pairwise model order behavioural links |

## 12. Checks

- `validate::tests` (synthetic worlds, deterministic seeds; 320 graduates, 500 planted operators): planted
  operators (funded, co-signing, or only moving together) with confounds (background wallets, launch snipers, a
  trading app's copy-traders on its common settings): with the filters, strong co-entries and private settings
  pass, the copy-traders' capped links don't, timing and settings are independent;
  without the filters the strong co-entries' precision drops under 60%, nothing passes and timing and settings are
  dependent; too little tape is not enough and writes nothing; masking removes every funding input; the export is
  deterministic and has no addresses; the trainer's fixture is this export and its model passes the model bar;
  the gate's exact interval and its miss rate at 50 flagged pairs; a crowded setting is sampled without the
  filters; the export and the ranking share one classification and the ranking computes the evaluation's
  features; a pass stores the run-comparable baseline.
- `crates/service/tests/community_forensics_validation.rs` (a database): storage, the gate following the
  measurements (independence and freshness), drift on the agenda, the routes behind the section's holder gate,
  one pass at a time, settings and tables read within each half, the model's install (no body read but the
  owner's), evaluation and ranking. `crates/cli/tests/wallets.rs`: `mb wallets validation --md`.
- `trainer/tests/test_pairs.py`, `make check-pairs-fixture`.

## 13. Not yet

- The real run: the tape turns on with this release; until it has collected enough, every pass says "not enough
  yet".
- New behavioural families (mutual excitation, rarity-weighted overlap, playbooks,
  lifecycle synchrony, rhythm) are measured by the same suite once they are link types.
- Disputes feeding back into the error estimates; a second decoder checked against the tape.

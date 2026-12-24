# Evaluation plan

The evaluation follows a companion analysis plan, which will be frozen, sealed in the producer's log, stamped with OpenTimestamps and deposited in a public archive before its window opens; the registered plan governs. Its seal slot and the window's start go into a separate registration receipt, so the plan's bytes never change.

## Design

The population is every graduation whose population slot falls in *W* = [*W₀*, *W₀* + 6,048,000), 28 days nominally, where *W₀* is the first slot after the seals of the plan, the rules and the pledge, set by the chain. *W* is every verifier's audit interval. Models and baselines are trained on the 28 days before a training cutoff fixed before any training.

## Questions

Protocol questions are judged against thresholds:

- **P1.** The record over *W* is `complete`.
- **P2.** At least 95% of eligible members have a counted claim under G0 and G15, with no phantom, late-claim or gap violations.
- **P3.** At least 95% of first claims are sealed in time.
- **P4.** Anchoring costs at most 0.01 SOL per epoch.

Forecast questions:

- **F1** (primary) asks whether G0's probabilities have positive Brier skill over the base rate.
- **F2** (tested only if F1 is supported) asks whether they beat, in expected Brier loss, a curve-state model of the producer's own family that sees the same information at the same time.
- **F3** (G15 against G0 on the same event), **F4** (calibration), **F5** (the label) and **S1** (the LLM agent against M60) are exploratory.

## Same information, same time

Every baseline uses only data up to its rule's cutoff: a training base rate, a rolling base rate over the previous three days' finalized outcomes, a logistic model on curve and time-matched pool state, the same features in the producer's model family, an authority rule and a constant label.

Baselines are scored on the producer's scored claims and on every eligible member, which shows whether the producer's subset is easier than the population. Features that group buyers by fee payer leave out gasless relayers, which pay fees for many buyers.

## Inference

Outcomes span a day, so draft 1's hourly clusters were far too short. Inference resamples whole days with a stationary bootstrap ([Politis and Romano 1994](https://doi.org/10.1080/01621459.1994.10476870); [Künsch 1989](https://doi.org/10.1214/aos/1176347265)) whose mean block length is chosen before freezing by simulated coverage.

F2 uses Giacomini and White's unconditional test, which allows nested models and forecasts produced by general estimation methods, such as our frozen models ([Giacomini and White 2006](https://doi.org/10.1111/j.1468-0262.2006.00718.x)), with the Clark–West adjusted difference beside it ([Clark and West 2007](https://doi.org/10.1016/j.jeconom.2006.05.023)).

Calibration is judged by equivalence bounds on the recalibration intercept and slope, so that a wide interval from too little data does not count as calibration, and shown in CORP reliability diagrams ([Dimitriadis et al. 2021](https://doi.org/10.1073/pnas.2016191118)). A minimum relevant improvement and a power calculation over days are fixed before freezing.

## Missing data and failures

Unresolved outcomes are retried with archival endpoints, never imputed, and bounded by rescoring with each set to its most and least favourable value. If the record over *W* is `failed`, the forecast hypotheses are not tested, and any earlier prefix is reported only as description.

## Considered and not adopted: a reflexivity holdout

Every claim is public before its window, so the study measures forecasting under publication. Sealing a random quarter of verdicts by hash and publishing them after their windows would estimate whether publication moves outcomes; it needs a deferred entry the protocol does not have, and those verdicts could not be shown live.

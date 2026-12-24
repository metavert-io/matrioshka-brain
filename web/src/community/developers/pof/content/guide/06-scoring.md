# Scoring

Scoring is the last step of a verifier and the first thing readers look at. This page gives the counting rule as a procedure, the coverage ladder that goes beside every score, the scores as code that agrees with the protocol's vectors, and how to show a record ([SPEC 10](spec:10)).

## Which claims count

For each rule, take every claim that cites it, in log order, and give each the first status that applies:

| Status | When |
|---|---|
| `malformed` | The claim breaks a rule of the format or of timing, or its origin didn't bring its subject into the population (`not_member`). |
| `outside` | Its subject's population slot is outside the rule's effective range, or outside the audit interval. |
| `before_count` | Its index is below the declaration's `count_from_index`. |
| `superseded` | The rule's `select` is `"first"` and an earlier claim about the same subject got past the three steps above. |
| `unsealed` | No anchor in the verified chain covers it yet. |
| `late` | Its seal slot is not strictly below its `start_slot`. |
| `pending` | The verifier's finalized slot is below the window's end. |
| `void`, `unresolvable` | The outcome method resolved it as void, or couldn't resolve it. |
| `scored` | Resolved `yes` (outcome 1) or `no` (outcome 0). |

**Counted** claims are those that get past `late`; **scored** claims are counted claims resolved `yes` or `no`. Two consequences worth testing in your own code, both in the scoring vectors' `counting` cases:

- **A late first claim still supersedes** later claims about the same subject. A producer can't retry a forecast that missed its window.
- **Whether a claim counts never depends on its outcome.** The steps up to `pending` read only the log and slots fixed before the window opened. The rule is non-anticipating, which is narrower than "independent of outcomes": a producer's choice of which subjects to forecast can still depend on what it knew. That is why the ladder sits beside every score ([The counting rule](wp:counting/the-counting-rule)).

## The coverage ladder

For each rule whose population method the verifier knows, over the audit interval, with the members from the verifier's own enumeration of the chain ([SPEC 10.4](spec:10.4)):

| Rung | Members of the rule's population… |
|---|---|
| `population` | whose population slot is in the interval: the denominator, the same for every rule on this population. |
| `eligible` | … and in the rule's effective range. |
| `listed` | … eligible, and listed in a coverage entry for the rule. |
| `claimed` | … eligible, with a claim under the rule that isn't `malformed`. |
| `counted` | … eligible, with a counted claim. |
| `resolved` | … eligible, whose counted claim resolved `yes`, `no` or `void`. |
| `scored` | … eligible, whose counted claim is `scored`. |

`rate` is `scored` / `eligible`. The scores are over exactly the `scored` rung's claims. A record must show the ladder wherever it shows a score, and must show together every rule on one population, so the best of several sibling rules can't be shown alone.

Two rules on one population, from the conformance suite: one forecasting soon after graduation, one later. The later one has the better skill, on far fewer members:

```text
Population pumpfun.graduations/1: 7 members in the interval; 2 rule(s) forecast it, shown together
  Rule conformance-reserve v1 (7506c7c88d62aa3d), event reserve_below
    ladder: population 7, eligible 7, listed 7, claimed 6, counted 5, resolved 4, scored 3 (rate 0.429)
    probability: n 3, yes 1, Brier 0.0700, base rate 0.3333, Brier skill 0.6850
  Rule conformance-reserve-later v1 (243f951d7890b1d4), event reserve_below
    ladder: population 7, eligible 7, listed 7, claimed 2, counted 2, resolved 2, scored 2 (rate 0.286)
    probability: n 2, yes 1, Brier 0.0650, base rate 0.5000, Brier skill 0.7400
```

The ladder discloses selection; it doesn't undo it. A score over 95% of a population is still a score over a selected 95%. And a record in which every member got a counted claim can still score few of them: the ladder says that too.

## Probability scores

Over the scored claims that carry `p_ppm`, summing in log order in standard double precision ([SPEC 10.2](spec:10.2)). The Rust version computes the Brier score exactly from the integers. On the scoring vectors' twelve claims all three give a Brier score of 0.1245833…, a base rate of 0.5, a Brier skill of 0.5017 and a log skill of 0.4744; the TypeScript and Python versions also give the vectors' Murphy terms.

```typescript
/** Probability scores over scored claims (SPEC 10.2): [p_ppm, outcome 0|1] in log order. */
export function scores(pairs: [number, 0 | 1][]) {
  const n = pairs.length
  const yes = pairs.reduce((a, [, o]) => a + o, 0)
  let brier = 0
  let log = 0
  for (const [ppm, o] of pairs) {
    const p = ppm / 1e6
    brier += (p - o) ** 2
    log += Math.log(o === 1 ? p : 1 - p)
  }
  brier /= n
  log /= n
  const base = yes / n
  const xlogx = (x: number) => (x === 0 ? 0 : x * Math.log(x))
  const some = base > 0 && base < 1
  const bins = Array.from({ length: 10 }, (_, k) => {
    const inBin = pairs.filter(([ppm]) => Math.min(9, Math.floor(ppm / 100_000)) === k)
    const m = inBin.length
    const mean_p = m ? inBin.reduce((a, [ppm]) => a + ppm / 1e6, 0) / m : null
    const freq = m ? inBin.reduce((a, [, o]) => a + o, 0) / m : null
    return { lo_ppm: k * 100_000, hi_ppm: (k + 1) * 100_000, n: m, mean_p, freq }
  })
  const full = bins.filter((b) => b.n > 0)
  return {
    n,
    yes,
    brier,
    log,
    base_rate: base,
    brier_skill: some ? 1 - brier / (base * (1 - base)) : null,
    log_skill: some ? 1 - log / (xlogx(base) + xlogx(1 - base)) : null,
    bins,
    reliability: full.reduce((a, b) => a + b.n * (b.mean_p! - b.freq!) ** 2, 0) / n,
    resolution: full.reduce((a, b) => a + b.n * (b.freq! - base) ** 2, 0) / n,
    uncertainty: base * (1 - base),
  }
}
```

```python
import math

def scores(pairs: list[tuple[int, int]]) -> dict:
    """Probability scores over scored claims (SPEC 10.2): (p_ppm, outcome) in log order."""
    n = len(pairs)
    yes = sum(o for _, o in pairs)
    brier = sum((ppm / 1e6 - o) ** 2 for ppm, o in pairs) / n
    log = sum(math.log(ppm / 1e6 if o else 1 - ppm / 1e6) for ppm, o in pairs) / n
    base = yes / n
    xlogx = lambda x: 0.0 if x == 0 else x * math.log(x)
    some = 0 < base < 1
    bins = []
    for k in range(10):
        b = [(ppm, o) for ppm, o in pairs if min(9, ppm // 100_000) == k]
        bins.append({"lo_ppm": k * 100_000, "hi_ppm": (k + 1) * 100_000, "n": len(b),
                     "mean_p": sum(ppm / 1e6 for ppm, _ in b) / len(b) if b else None,
                     "freq": sum(o for _, o in b) / len(b) if b else None})
    full = [b for b in bins if b["n"]]
    return {"n": n, "yes": yes, "brier": brier, "log": log, "base_rate": base,
            "brier_skill": 1 - brier / (base * (1 - base)) if some else None,
            "log_skill": 1 - log / (xlogx(base) + xlogx(1 - base)) if some else None,
            "bins": bins,
            "reliability": sum(b["n"] * (b["mean_p"] - b["freq"]) ** 2 for b in full) / n,
            "resolution": sum(b["n"] * (b["freq"] - base) ** 2 for b in full) / n,
            "uncertainty": base * (1 - base)}
```

```rust
/// Probability scores over scored claims, (p_ppm, outcome) in log order (SPEC 10.2).
/// The Brier score is exact: Σ (p_ppm − 10^6·o)² over n·10^12.
struct Scores { n: usize, brier: f64, log: f64, base_rate: f64, brier_skill: Option<f64>, log_skill: Option<f64> }

fn scores(pairs: &[(u64, u8)]) -> Scores {
    let n = pairs.len();
    let sq: u128 = pairs.iter().map(|&(ppm, o)| (ppm as i128 - 1_000_000 * o as i128).pow(2) as u128).sum();
    let brier = sq as f64 / (n as f64 * 1e12);
    let log = pairs
        .iter()
        .map(|&(ppm, o)| { let p = ppm as f64 / 1e6; if o == 1 { p.ln() } else { (1.0 - p).ln() } })
        .sum::<f64>() / n as f64;
    let base = pairs.iter().map(|&(_, o)| o as f64).sum::<f64>() / n as f64;
    let xlnx = |x: f64| if x == 0.0 { 0.0 } else { x * x.ln() };
    let some = base > 0.0 && base < 1.0;
    Scores {
        n,
        brier,
        log,
        base_rate: base,
        brier_skill: some.then(|| 1.0 - brier / (base * (1.0 - base))),
        log_skill: some.then(|| 1.0 - log / (xlnx(base) + xlnx(1.0 - base))),
    }
}
```

Compare results with an absolute tolerance of 10⁻⁹; the Brier score can also be compared exactly, as a fraction.

## Skill against the base rate

The Brier and log scores are strictly proper: a forecaster does best, on average, by stating what it believes. But a bare score depends on how common the event is. Forecasting the base rate *b* for every claim scores *b*(1 − *b*), with no skill at all, and where the event is common that looks good:

::figure brier

So a record reports **skill**: how much better the forecasts did than always forecasting the base rate of the very claims scored. Positive skill means better than that constant; zero means no better; it is undefined when every outcome was the same. The base rate is known only afterwards, so it is the best constant in hindsight, not a forecast anyone could have made, and skill against it is a descriptive summary, not itself a proper score ([Scores and the record](wp:counting/scores-and-the-record)).

## Calibration and Murphy's terms

The ten bins are by forecast probability: bin *k* is `min(9, ⌊p_ppm / 100,000⌋)`. For each, report how many claims, their mean forecast and how often the event happened. From the bins:

- **reliability** = Σ *n*ₖ (mean *p*ₖ − freqₖ)² / *n*: how far the forecasts are from what happened, bin by bin (lower is better);
- **resolution** = Σ *n*ₖ (freqₖ − *b*)² / *n*: how far the bins spread from the base rate (higher is better);
- **uncertainty** = *b*(1 − *b*), with *b* the base rate.

With binned probabilities the Brier score is close to reliability − resolution + uncertainty.

## Labels

Over scored claims that carry a label, each label predicts the event or not, by the rule's `labels`. Count true and false positives and negatives, then accuracy = (TP + TN) / *n* and Peirce's skill score = TP / (TP + FN) − FP / (FP + TN), none when a denominator is 0. Peirce's score is zero for any label that never changes, so a producer can't look skilful by labelling everything the same way. On the vectors' eight labelled claims: TP 3, FP 1, TN 3, FN 1, accuracy 0.75, Peirce 0.5 ([SPEC 10.3](spec:10.3)).

## Showing a record

- **The assurance state first.** `complete`, `qualified` (with its codes) or `failed`. A `failed` record has no scores to show.
- **The ladder beside every score.** In the same row or card, never on another page, and every rule on the same population shown together.
- **Skill before the bare score.** Where the event is common, a bare Brier score or hit count flatters anyone.
- **Say when counting began.** Show the counted-since checkpoint, and say that claims before it are listed and never counted.
- **Show what didn't count.** Outside, late, superseded, void and unresolvable claims, with their counts.
- **Say what was checked.** The verifier's level, the audit interval, the endpoints used, the finalized slot read, and the pin date when there is one. A result for any chain other than Solana mainnet is labelled a test result.
- **Say what the event is.** A forecast of a reserve predicate is not a judgement of anyone's conduct, and a `pass` label is not evidence that a coin is safe.

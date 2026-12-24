# FAQ

## Is there a token?

No, and there won't be. Proof of Foresight has no token, no coin, no fee and no on-chain program of its own. Using it costs only Solana transaction fees for the anchors.

## Does it need a smart contract?

No. Anchors are memos sent to Solana's existing Memo program. That means a fork (two histories from one checkpoint) is detected, not prevented: anyone can see it on the chain, but nothing stops it being sent. A small on-chain program that would make forks impossible is described as a possible future level, `enforced`; nothing in `{{tag}}` depends on it.

## What does it cost to run a log?

About 5,060 lamports an anchor at a compute-unit price of 1,000 micro-lamports, or about 0.0073 SOL a day at one anchor a minute. A log sends nothing while no entries are waiting, so a quiet log costs less. OpenTimestamps stamps are free ([Anchoring](guide:anchoring/what-it-costs)).

## What does it cost to check one?

Reads only: the log's files over HTTPS, and Solana RPC endpoints. The work grows with the anchors, the leaves (one bundle per 256), the population (one transaction per member) and the outcomes: each resolved claim needs every vault transaction in two hour-long spans, a handful of calls for a quiet pool and thousands for a busy one. That is the price of an outcome a one-slot trade can't move ([Cost of verification](wp:verification/cost-of-verification)).

## Does it prove that every forecast was recorded?

No. A verifier sees the log, not the producer: a forecast that was never logged is outside its view, in this log or any other. What it can show is the population side. It lists every member of the population from the chain, and the coverage ladder beside every score shows how many got a forecast that counted. Skipping the hard cases shows; it isn't prevented ([What a log can and cannot show](wp:introduction/what-a-log-can-and-cannot-show)).

## Can a producer delete a forecast that went badly?

Not once it's sealed: entries can't be withdrawn or edited, and changing a published leaf breaks a root anchored on the chain. A claim that hasn't been sealed yet could be dropped, but then it never counts, and its subject shows on the ladder as a member without a counted claim.

## Can a producer make a forecast after the fact and backdate it?

It can write any slot it likes into a claim, but only the seal slot from the chain counts: a claim counts only if the anchor that sealed it landed before its window opened.

## Can a producer keep two records and show the better one?

Not with one key: verifiers list every anchor statement the key signed, across several endpoints, and two histories from one checkpoint are a fork. With a second key, the pins say which key is the log's. With separate logs, nothing in the protocol can show that a log was the producer's only one: Proof of Foresight has no Sybil resistance. The pin date bounds when a log was committed to, and an evaluator who needs more registers the logs it will accept in advance.

## Can it run several rules and show the best?

Not without showing the others. Every rule on the same population is shown together, against the same denominator, so the best of several sibling rules can't be read alone ([Scoring](guide:scoring/the-coverage-ladder)).

## Can a trader move the outcome?

Less easily than a single reading would allow. The profile's outcome averages a pool's SOL reserve over the hour before each boundary, so a trade that drains a pool for one slot just before the end barely moves it. Someone who holds a borderline pool's reserve down for the whole hour can still flip it, the producer included, and the protocol doesn't address that. Forecasts are also public before their windows open, so a published forecast could itself move a thin market.

## What does a forecast actually predict?

What its rule's method measures, and nothing more. The first profile's event, `reserve_below`, is whether a pool's SOL reserve, averaged over an hour, is below 10% of what was deposited at graduation. It is not a measure of fraud, of whether a coin can still be sold, or of anyone's loss. A `pass` label is not evidence that a coin is safe.

## Does a good record mean the forecaster is good?

It means its counted forecasts did that well, against the base rate, on the share of the population the ladder shows. It says nothing about the future, and nothing on this site is advice.

## Does it prove the forecaster had no inside information?

No. It proves when each forecast was fixed, not how it was made or which model made it.

## What do "complete", "qualified" and "failed" mean?

A verifier's verdict on a record. `failed`: a fatal violation such as a fork or leaves that don't match the anchors; no scores. `qualified`: nothing fatal, but something weakens the guarantees, and the record says what. `complete`: neither, at the level the verifier checked ([Verifying](guide:verifying/assurance-states)).

## Can I use it for events off Solana, like elections or exchange prices?

Not in `{{tag}}`. Outcomes come only from methods over Solana data, in lamports and token units, with no oracle and no price feed. Events elsewhere would need an oracle, which is out of scope for now.

## Can I use it on devnet?

Yes, for testing. A log names its chain, and a verifier labels any result for a chain other than mainnet as a test result.

## How is this different from anchoring a hash every day?

Anchoring a root shows some bytes existed by some time. It doesn't show they were written before their outcomes, or that they are all of them. Proof of Foresight adds what a sceptic needs beyond that: one chained history, every leaf public, rules fixed before claims, a counting rule that depends only on when a forecast was sealed, outcomes recomputed from the chain, a population anyone can enumerate over the interval they choose, and a record anyone can recompute ([Related work](wp:related-work)).

## Why slots and not timestamps?

Slots are the order Solana itself gives transactions, and seal slots come from the chain. Times in entries are the producer's own clock, for people, and never used for ordering, sealing or scoring.

## Why are probabilities integers?

So that every implementation writes the same bytes for the same entry. Probabilities are in millionths (`p_ppm`, 1 to 999,999), which also makes the Brier score exactly computable.

## Is `{{tag}}` final?

No: this is draft 2 (`{{draft}}`). Wire formats may change before `{{tag}}` is final. Every log names the draft it follows, and verifiers apply that draft's rules.

## Where are the specification and the code?

The specification is on this site ([Specification](spec:introduction)), with the pump.fun profile beside it ([the profile](spec:profile)), and the reasoning behind it in the whitepaper. The specification and documents are under CC BY 4.0; the verifiers, test vectors and conformance suite under Apache-2.0.

::figure repo-status

## Who uses it?

Matrioshka's brain, the research agent behind this site, is the first producer being built to the specification. Its log will carry forecasts of the reserve outcome for pump.fun graduations, each scored beside the ladder of every graduation the chain shows. Its checks are already sealed on Solana mainnet under its first scheme, `mb-anchor/1`; its `{{tag}}` log comes next, and nothing made before that log starts sealing counts toward it ([The first implementation](wp:first-implementation)).

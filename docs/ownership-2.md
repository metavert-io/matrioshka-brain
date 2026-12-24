# ownership/2: who moves together, and who is joined by a paper trail

`ownership/2` is Wallet Forensics' model of who trades and holds together. It reads every graduate's early trading from the tape
(`docs/wallets-tape.md`: each pool's first minutes and each bonding curve's last minutes) and the ownership map
(`docs/ownership-1.md`), and answers two different questions:

- **Ownership channel**: is there a paper trail between two wallets: funding, transfers, transactions they signed
  together, a lookup table one of them controls?
- **Coordination channel**: do two wallets act at the same moments, or in the same uncommon way, more often than
  chance allows?

**Behaviour alone is coordination, never ownership.** The closest prior study (Gafarov 2026, pump.fun) found that
co-buying does not establish common ownership: groups built from co-buying predicted future co-buying no better than
raw co-buy counts, and naive clustering put 94% of wallets in one component. A pair or a group is called one operator
only when a non-behavioural channel backs it; "moving together" always says "coordination, not ownership".

The engine is `crates/service/src/community/forensics/` (`confound`, `cotrade`, `prints`, `model`, `groups`, `run`,
and for hidden ownership `paths`, `exchanges`, `cosign` are pure; `tape`, `job`, `trace`, `serve` read and store;
the non-atomic link types of §11 are in `patterns/`; the pictures, the scanner and the group answer of §7a in `scan`),
migrations `9038_community_forensics.sql`, `9040_community_forensics_paths.sql` (hidden ownership, §4a–§4c),
`9045_community_forensics_patterns.sql` (§11), `9046_community_forensics_unvalidated.sql` (§6's holders' setting) and
`9047_community_forensics_group_together.sql` (the scanner's coins together, §7a).
The JSON Schema is served at `/api/v1/wallets/schema.json`. The method version inside the format is `ownership/2.1`
(group ids hash it; 2.0 had neither the hidden-ownership links nor the non-atomic link types of §11).

Rules that hold throughout:

- Facts only: no identities, no "insider", "scam" or any word about why anyone traded, no rankings of wallets, no
  alerts that follow a wallet.
- Strength labels are **strong / moderate / weak**: never "certain" (forensic reporting standards: no certainty
  language, a stated alternative explanation, measured error rates). Every link carries its error rate: the value
  measured by the validation report, or "not yet measured".
- Every link carries the coins, the transactions and the stored answers (evidence hashes) that show it.
- Coverage is explicit: only `done` windows are observed. A coin with no `done` window is missing, never quiet.

## 1. What a run reads

Every `community.wallets.link_every_min` minutes (60), the job reads the graduates of the last
`community.wallets.link_days` days (14; at most 4,000, the newest, and past the first only while their swaps add up to
at most 8,000,000: the run's memory bound, about the 14-day span at the tape's default allowance; coins left out are
counted in the report's `coins_cut`) that have at least one `done` window, and of them only rows inside `done`
windows, between block times two hours before the span and three after (chunk exclusion on the hypertables):

- their swaps, 100 coins a query, kept compact: slot, coin, wallet, fee payer, side, and a 64-bit hash of the
  transaction's signature as its identity (32 bytes a swap, no signatures, no amounts);
- their fingerprints and destinations aggregated by the database in one query each: each payer's setting
  combinations (a count and the first transaction), each payer's lookup tables (the first transaction), each
  sender's receivers by kind (a count and the first five), the tip accounts, and the signer counts of transactions
  whose fee payer isn't the trader (indexes on `(mint, at)` for both tables, migration 9038);
- the known first funders of every wallet that traded (`community_ownership_funders`) and how many wallets each
  funder funded; the lookup tables' authorities and the relayer-rule checks read so far; the latest ownership map's
  links and services for each coin.

The transactions and stored answers behind the links found are read back afterwards, only for those links (by
coin, wallet, slot and side). Measured (`run::tests::analysis_at_size`, release build, `FORENSICS_SIZE=3000,19000`):
7.4 million swaps over 3,000 coins and 19,100 wallets analysed in 7.7 seconds with a peak of 1.15 GB (the synthetic
tape's own construction included), no link between unplanted wallets, 48 of 50 planted pairs found. The launch anchor of every timing statistic is the graduation's slot
(`community_graduations.slot`).

## 2. Confound filters (before any behaviour statistic)

| class | rule | effect |
|---|---|---|
| `sniper` | ≥ 10 pool entries, ≥ 80% of them in the first 3 slots after graduation | left out of behaviour |
| `every_launch` | entered ≥ 10 coins and ≥ 40% of the coins observed while it was active | left out of behaviour |
| `sandwich` | a buy and a sell of the same coin ≤ 1 slot apart with another wallet's swap of it in between (by slot: the tape has no order inside a slot), in ≥ 2 coins | tagged (MEV), left out |
| `arbitrage` | a buy and a sell of the same coin in one transaction, ≥ 3 times | left out |
| `copy_trader` | follows ≥ 2 wallets by a steady lag (the lead–lag test, §3) | left out of grouping |
| `template` | ≥ 80% of its transactions (and ≥ 5) sent with one *software* setting combination | kept; two wallets on the same template are at most weakly coordinated |
| `service` | its latest 1,000 signatures span under an hour (read on chain; also the ownership map's services) | never a link end, never a via |

**Hubs** (no link goes through them): a funder that first funded, a fee payer that paid for, a lookup table used by,
or a destination paid by `community.wallets.hub_fan_in` (20) wallets or more; a lookup-table authority whose tables,
together, that many payers use; Jito's tip accounts; services. A table whose authority is a hub or a service links
none of its users (not even as `shared_alt`).

**Software settings.** A transaction's combination (compute-unit limit and price, tip, top-level program path, how
token accounts were opened) used by ≥ 25 fee payers is a trading app's or bot template's default: software evidence,
never a link. Every combination's base rate (how many payers use it) is counted from the tape on every run.

A shared Jito bundle is never evidence (attackers put victims' transactions in their bundles).

## 3. Co-trading statistics (coordination)

**Events.** A wallet's entry into a coin is its first buy in the coin's `done` windows; its exit, its first sell at or
after that entry inside them. Wallets the filters leave out have none.

**Pairs.** Two wallets' events in one coin are *together* when ≤ Δ slots apart (`community.wallets.delta_slots`, 2).
The support of a pair is the number of coins in which they were together; only pairs with support ≥
`community.wallets.min_coins` (5) can be reported.

**Null model: launch-relative interval jitter.** Each event's offset from the coin's graduation slot falls in an
interval that grows with distance from the launch: `[0,1) [1,2) [2,4) [4,8) [8,16) [16,32)`, then every 32 slots,
mirrored before the graduation (`cotrade::interval`). Under the null, each wallet's event is uniform inside its own
interval, independently. This keeps each wallet's "how early do I buy" profile (exactly in the first slots, where
launch-driven buying piles up: two wallets that both buy in the launch slot carry no evidence at all) while
destroying synchrony finer than the interval. For a pair and a coin both traded, the chance `p_c` that two such draws
fall within Δ is computed exactly (`cotrade::p_near`). The count of together-coins over the pair's shared coins is a
sum of independent Bernoulli(`p_c`) under the null; its upper tail (the p-value) is computed exactly as a
Poisson-binomial (`cotrade::tail`, the mass at the observed count and above absorbed, never subtracted). The null
conditions on which coins the pair shares, so activity enters only through the pair's own coins. A global time-shift
permutation is not used (it rates launch-driven bots as significant).

**Crowds.** An interval in which more than 30 wallets entered a coin is dropped from the test (interval occupancy is
what the null conditions on, so the test stays exact).

**Multiple testing.** Benjamini–Hochberg at `community.wallets.fdr_q` (0.05) within activity strata (the less active
wallet's coins: < 10, 10–29, 30–99, ≥ 100). Each stratum's number of hypotheses is bounded from above by
Σ over coins of C(k, 2) / min_coins (k: the coin's entries by wallets at the stratum's activity or above):
conservative.

**Null, second half: each wallet's own timing profile.** Interval jitter assumes a wallet's moment is uniform inside
its interval; a bot with a steady reaction time (always 4–5 slots, or 50 slots, after the launch) breaks that, and two
such bots coincide far more often than the jitter says (on a 1,500-coin synthetic tape with such bots, the jitter alone
gave 247 false links). So each coin's chance is the larger of the jitter's `p_c` and the pair's profile chance: two
offsets drawn independently from each wallet's own launch-relative offsets (across all its coins) falling within Δ
(`cotrade::profile_near`). Two wallets with the same steady latency are no evidence; two wallets meeting at moments
that vary from coin to coin still are. Taking the larger chance keeps the test conservative against both nulls.

**Directed types** (`funded`, `sent`, `rent_to`, `paid_for`, `alt_authority`, `follows`) keep their direction:
the same type both ways between two wallets is two links. Undirected links list their ends in address order.

**Lead–lag.** Over the pair's shared coins with both events within 25 slots: same-slot, first-one-first and
second-one-first counts and a two-sided sign test. A steady lead (≥ 80% one way, sign test p < 0.01, a typical lag of
at least 2 slots, fewer than half in the same slot, at least 5 coins) is a copy-trading pattern: the link is `follows`
(weak), not `co_entry`. One slot apart is how one operator's two transactions land back to back.

**Strength.** `co_entry` / `co_exit`: strong at q ≤ 0.001 with support ≥ 10; moderate at q ≤ 0.01; weak up to the
run's level; at most weak when both wallets use the same software template.

**Leave-one-out.** A pair survives when, with any one of its shared coins left out, its support stays ≥ min_coins
and its p-value stays at or under its stratum's step-up critical value (q · R / m).

**Checks of the null.** (a) The bias check (`run::tests`): six synthetic tapes with no planted structure
(heavy-tailed activity, decreasing entry-time densities, launch-slot buyers, bots with a steady latency): no false
links, and of the ~7,100 pairs sharing five coins or more none has p ≤ 0.01 and under 0.1% p ≤ 0.05 (conservative);
planted same-slot pairs are found. At size (`analysis_at_size`, ignored: 1,500 coins, 1.1 million swaps, 6,100
wallets, 50 planted pairs in 12 coins each): no link between unplanted wallets, most planted pairs found. (b) Every
run's placebo: the same tape with every event redrawn inside its own interval (a sample of the jitter null itself);
its discoveries are in the run's report and should be about none.

## 4. Fingerprint, destination and funding links

| type | channel | family | rule | strength |
|---|---|---|---|---|
| `funded` | ownership | funding | a's first SOL went to b | strong |
| `shared_funder` | ownership | funding | same first funder within 72 h | moderate |
| `sent` | ownership | transfer | a sent b SOL (first hop) or the coin (ownership map) | strong when b receives from ≤ 3, else moderate |
| `rent_to` | ownership | transfer | a closed token accounts and sent their rent to b | as `sent` |
| `shared_destination` | ownership | transfer | both sent SOL or rent to the same third wallet | moderate once the relayer rule read it, weak until then |
| `shared_sender` | ownership | transfer | both first got the coin from the same third wallet (ownership map) | moderate |
| `paid_for` | ownership | co_signed | a paid the fee of b's trade, both signed (fee payer ≠ trader) | strong when a paid for ≤ 3 traders, else moderate |
| `same_tx` | ownership | co_signed | one transaction (ownership map) | strong |
| `alt_authority` | ownership | alt_authority | b's trades use a lookup table whose authority is a | strong when ≤ 3 payers use it, else moderate |
| `shared_alt_authority` | ownership | alt_authority | tables with the same third authority | moderate |
| `co_entry`, `co_exit` | coordination | timing | §3 | §3 |
| `follows` | coordination | timing | §3 lead–lag | weak |
| `same_slot` | coordination | timing | same slot, different transactions (ownership map) | weak |
| `same_settings` | coordination | settings | the same uncommon combination (< 25 payers) | moderate at ≤ 3 payers, else weak |
| `shared_alt` | coordination | settings | the same lookup table, authority not read or frozen | moderate at ≤ 3 payers, else weak |
| `shared_payer` | coordination | settings | the same third payer (shared tooling) | weak |
| `split` | coordination | holdings | identical balances (ownership map) | weak |
| `co_signed` | ownership | co_signed | swapped in one transaction (every one had to sign), or signed one transfer the brain decoded (§4c) | strong; moderate when either co-signed with > 3 wallets (both sources counted together) |
| `consolidated` | ownership | consolidated | sent the coin to a wallet that sold it after, with ≥ 1 other sender, each transfer confirmed by the brain's decode (§4c) | strong at ≤ 3 confirmed senders, else moderate |
| `funded_via` | ownership | funding | first SOL traced back to one wallet, ≥ 3 transfers in all (§4a) | moderate at ≤ 2 hops a side through private wallets, else weak |
| `funded_back` | ownership | funding | b's first SOL traced back to a (a wallet on the tape) through private wallets, ≥ 3 transfers (§4a) | weak (one side of ≥ 3 transfers) |
| `common_sweep` | ownership | transfer | both sent SOL to one private wallet, read and classified (§4a) | strong at ≤ 3 payers, moderate ≤ 5, else weak |
| `same_deposit` | ownership | deposit | both paid one exchange deposit address, exchange enabled and checked (§4b) | strong at ≤ 3 payers, moderate ≤ 5, none past 5 |

`co_signed` and `consolidated` are **the signed tier, ranked above every other link**: a
wallet's links list them first, the web page sorts them first and marks them `signed`, and group seeding takes a pair
they join before any other (§5). Every answered link carries `tier` (`signed`, `paper_trail`, `behaviour`).

The ownership map's `certain` links keep their paper trail as strong; its `likely` ones are moderate; same-slot
buying and split balances become coordination. Every type states its alternative explanation (`model::TYPES`), shown
beside every link.

**The sign test** is computed in log space (binomial coefficients overflow beyond about 1,030 coins).

**Chain checks** (inside the tape's daily credits and the chain watch's share for extras, at most
`community.wallets.checks_per_run` (40) reads a run): lookup tables used by two payers or more, read with
`getMultipleAccounts` (first 56 bytes: the authority is bytes 22..54 when byte 21 is 1; owner
`AddressLookupTab1e1111111111111111111111111`), and shared third wallets (payers of two traders or more, receivers
of two senders or more, funders of two wallets or more, tables' authorities), the most shared first, read by the
relayer rule (`getSignaturesForAddress`, 1,000). Each read again once its last read is older than 7 days; every
answer kept as evidence.

## 4a. Multi-hop money paths (hidden ownership item 1, candidates only)

**Who.** Only candidates: the latest run's coordination groups' members (strongest, most robust, largest first), then
the ends of its behavioural and fingerprint links (strongest first; co-trading links by their adjusted chance). Each
run reads at most `community.wallets.path_wallets` (25) candidates it hasn't read before. The first run finds no
candidates (no earlier run); reads start with the second.

**The cheapest correct source** (measured on mainnet 2026-12-21, below): Helius's `getTransfersByAddress` (10 credits a
request, flat; up to 100 parsed transfers; filters by direction, mint, amount, top-level instruction), not
`getTransactionsForAddress` (10 credits per 100 full transactions: a trading wallet's history is mostly swaps, so its
few sweeps cost pages). Helius's parsed rows are only *searched*: every transfer a link rests on is read again with
`getTransaction` (version 1, 1 credit) and decoded by the brain (`paths::decode`: each account's net change in SOL,
wrapped SOL counted with its owner, the fee given back to the payer, each owner's token changes, and the signers). A
row is confirmed when the transaction succeeded, its receiver gained ≥ 99% of the amount or signed, and its sender lost
≥ 99% or signed (an account it controls paid). This matters: on the recorded bundle, Helius's first "SOL in" of four
wallets was rent their funder paid to open their wrapped-SOL accounts; the brain's decode refuses it, and their chains
stop there (`not_confirmed`).

**Per candidate:**
1. *Funding back*: its first incoming SOL (`direction: in`, native SOL, oldest first, 10 rows; the first of at least
   an account's rent from another wallet), then that funder's, up to `community.wallets.path_hops` (3) hops. The
   ownership map's funders (read from raw transactions) are used where known. Before following a funder, the relayer
   rule on it (`getSignaturesForAddress`, 1,000, 1 credit); each funding transaction is decoded before the chain goes
   further. A chain stops before an exchange's wallet (§4b's registry), a service, a program's address, a wallet that
   first funded `hub_fan_in` (20) wallets or more (the brain's count or the reads'), a loop, an unconfirmed transfer,
   or the hop limit.
2. *Profits forward*: SOL it sent itself (`direction: out`, native SOL, top-level, ≥ 0.05 SOL: tips, fees and dust
   aside) since a day before the span. Then, for the run, each wallet two candidates or more paid is read (its SOL
   transfers both ways, 100, and its latest 1,000 signatures: 11 credits) and classified (`exchanges::classify`): an
   exchange wallet, a service (relayer rule), a hub (≥ `hub_fan_in` distinct payers, dust and exchanges aside), a
   deposit address (§4b), a memo-told shared deposit, or private.

**Links.** `funded_via`: two tape wallets whose chains meet, at the nearest meeting point, with ≥ 3 transfers in all
(1 is `funded`, 2 through one funder within 72 h is `shared_funder`, both made here too from the reads); the meeting
point is the link's `via`, every transfer is in its `path` (`from`, `to`, `tx`, `at`, `amount` in raw units of `mint`,
which is SOL or the coin, with `decimals` and `symbol` where known: a coin's amount is never shown as SOL). Moderate
when each side is ≤ 2 transfers and every wallet the money passed through first funded ≤ 3 wallets; weak otherwise
(weak links join no group). When the meeting point is one of the two wallets (a wallet on the tape is in the other's
chain; its own funding needn't have been read), the link is directed and never has an end as its `via`: 1 transfer is
`funded`, 2 make nothing (under the three a path needs), 3 or more are `funded_back` (a → b, weak). `common_sweep`: two
candidates paid one *private* receiver; `sent`: a candidate paid another wallet on the tape, never one read as a
service, a hub or a memo-told deposit. A meeting point or receiver used by `hub_fan_in` wallets or more makes nothing.
A shared-receiver link carries the receiver's read (its evidence, in the link's `evidence` and `found.receiver`), so a
later read of the receiver leaves the link's trail intact; the ten transfers a link keeps take each wallet in turn, so
every wallet's payment shows. A funder's count is the larger of the brain's (the ownership maps' funders, loaded for
every funder on a path, not only the map's) and the reads'.

**Alternative explanations.** A common source a few hops back can be a payment app, an OTC desk or a faucet the
registry doesn't know; a private receiver paid by several people can be a group purchase or a shared pool. **Failure
modes**: an exchange missing from the registry looks like a private wallet (mitigated: the relayer rule and the fan-in
rule catch busy ones); only a receiver's newest 100 transfers are read (an old, busy receiver can look private); a
wallet's sweeps older than the span, or smaller than 0.05 SOL, aren't seen; Helius's parsed rows may describe the
inside of a transaction (the second decoder refuses what the balances and signatures don't stand behind).

**Budget.** Every call is charged to the money paths' own allowance `community.wallets.path_credits` (5,000 a UTC day;
`community_outside_reads` kind `wallets.paths.credits`), to the tape's (`community.wallets.daily_credits`, kind
`wallets.credits`) and to the chain watch's day (the extras' reader); any one running out stops the reads until 00:00
UTC (the report says which). Every answer is kept as evidence and stored as a read (`community_wallet_reads`: funding
for good, the others read again after 7 days and pruned after 62), so nothing is read twice and a stopped run resumes
where it stopped. A read that fails, or a transaction the node answers null for (not found, a lagging node), is
unread, never a contradiction: stored apart from any earlier good read (state `failed`, key `failed:…`, with how many
times in a row), read again at the next run, then a week after (`paths::retry_due`); one failure never stops the rest
of its stage (only a used-up allowance does, or five failed calls in a row: the node is down). The report counts them
(`reads_failed`). The run's report has `paths_reads` (credits, calls by method, wallets read, receivers, coin reads,
transactions decoded, the exchange check, why it stopped) and `paths` (chains by stop reason, receivers by class,
deposits of exchanges not enabled, links by type, transfers awaiting the decode).

**Measured cost** (mainnet, 2026-12-21, read-only; fixtures in `crates/service/tests/fixtures/community/forensics/`):
12 traders of one graduate's first minutes read with 3 hops: 10 credits a funding read and 10 an outflow read, 1 a
relayer check and 1 a decode. A wallet whose funder is shared with others already read costs about 20 (funding and
outflow); a fresh three-hop chain about 45; a shared receiver 11. At the default 5,000 credits a day: roughly 110–250
candidates a day. (Helius's RPC answers carry no credit figure; these are its documented rates applied to the
requests actually made: 1,139 credits in all for the recording, including the exchange checks.)

## 4b. Exchange deposit addresses (hidden ownership item 2)

**The registry** (`exchanges::REGISTRY`, 42 wallets of 13 exchanges): every address was looked up on 2026-12-21 with
Helius's Wallet Identity API (`POST /v1/wallet/batch-identity`, the Orb identity database; 100 credits per 100) and is
kept only with category "Centralized Exchange", with the name it gave; the answers are the fixture `identity.json`.
An exchange wallet is never a link end, a via, or a step of a funding chain.

**A deposit address** (Victor 2020's forwarding test, `exchanges::forwarding`): of an address's SOL forwards (dust
aside; every one counts, wherever it went), ≥ 80% (and ≥ 80% of the SOL) go to the wallets of exactly one exchange,
each carrying ≥ 90% of what came in since the previous forward, within 24 hours of the last receipt. Guards: forwards
to two exchanges make a person's wallet, not a deposit; an address most of whose transactions carry a memo is a
shared, memo-told deposit and never links; exchanges' own wallets paying in and dust don't count as payers.

**`same_deposit`**: two candidates paid one deposit address of exchange E, linked only when E is listed in
`community.wallets.deposit_exchanges` (default none) **and** E's latest check says `per_customer`, and the address was
paid by ≤ 5 wallets (the checks saw per-customer addresses paid by up to ten: other exchanges' withdrawals and
payments). Deposits of exchanges not enabled are counted in the report, never linked. **Alternative explanations**: a
customer's deposit address paid by someone else (a payment, a withdrawal from another service); an address made to
look like a deposit (forwarding to an exchange) links whoever pays it (Victor's forging attack, mitigated by the
forwarding test's amount and time tolerances and the five-payer cap).

**The per-exchange check** (`exchanges::check`, method `exchange-check/1`; run by the job for a listed exchange with no
check in 30 days, about 100 credits, every answer kept in `community_wallet_exchange_checks` with the result, the
numbers and the evidence hashes). The procedure, for the owner and the job alike:
1. Read the incoming SOL (top-level, newest 100) of the exchange's sample hot wallets (`Exchange::sample`: where its
   deposit addresses were seen sweeping).
2. Sample up to 8 distinct senders of at least 0.01 SOL that aren't registry wallets.
3. Read each sender's SOL transfers (100, both directions) and its latest 100 signatures (memos).
4. Classify each (above). Result `per_customer` when ≥ 5 are deposit addresses of this exchange, none is memo-told,
   and the median one was paid by ≤ 3 wallets; `shared` when any is memo-told; else `inconclusive`.
5. Before listing the exchange in `community.wallets.deposit_exchanges`, the owner reads the check's facts (and, where
   it publishes one, the exchange's own help page on Solana deposits: no memo or tag asked for SOL, one address per
   account) and only lists an exchange whose check says `per_customer`; a later `shared` or `inconclusive` check turns
   its links off by itself.

**Checks run on 2026-12-21** (recorded mainnet answers; `check-coinbase.json`, `check-okx.json`, `check-kraken.json`):

| exchange | result | numbers |
|---|---|---|
| Coinbase | per_customer | 14 of 16 sampled senders (hot wallets 2 and 12) are deposit addresses forwarding each receipt in full to Coinbase hot wallets, no memo-told one, median paid by 1 wallet (max 10); a 15th forwards nearly all its SOL to Coinbase but only 27 of its 39 forwards (re-run 2026-12-22, every forward counted) |
| OKX | per_customer | 6 of 8 (hot wallet 1), median 3 payers; one sender a hub (25 payers), one private |
| Kraken | inconclusive | 1 sender sampled (its hot wallet's incoming transfers come mostly from registry wallets) |
| Binance | inconclusive | 0 of 9 (hot wallet 2 and Binance 5: senders were people and other exchanges; its sweep target is unknown) |
| Bybit | inconclusive | 1 of 8 (most senders forward to unlabelled wallets) |

(Coinbase, OKX and Kraken are re-run from their recorded answers by `paths::tests`; Binance's and Bybit's answers
weren't kept, so their rows are as read on 2026-12-21. Counting every forward can only turn deposits into person's
wallets, so neither could become per customer.)

None is enabled by default; listing Coinbase or OKX is the owner's decision.

## 4c. The signed tier (hidden ownership item 3)

**`co_signed`** (Meiklejohn's multi-input heuristic, the one the literature calls safe): (a) a transaction on the
tape in which several wallets each swapped: PumpSwap's and pump.fun's swaps need their `user` to sign, so all of them
signed one message; (b) the signers of a transfer the money paths decoded. Guards: a program's address (off the curve)
never signs, so a route through one links nobody; a transaction whose required signatures are fewer than its trading
wallets plus its fee payer, or whose count isn't known, links nobody; a wallet that co-signed with `hub_fan_in` others
or more (a custodial tool) links none of them, and one that co-signed with more than three makes moderate links. Both
sources are counted together (`cosign::links`): a wallet's co-signers are every wallet it signed with in either, so a
custodial key signing many decoded transfers, one each, is moderate or nothing, never strong per transaction, and a
pair gets one link at one strength. A hub (the confound filters', or a funder of `hub_fan_in` wallets or more by the
brain's count or the reads') and a service link nobody. A recorded bundle (2026-12-21, a PumpSwap pool's first slot,
`cosigned-bundle.json`): four wallets each buying in one four-signature transaction, six strong links. **Alternative
explanation**: a tool or custodial bot holding several people's keys.

**`consolidated`** (MCF26's DP1, "consolidated then sold"): the coin sent by ≥ 2 wallets (not exchanges, programs or
services) to one wallet that sold it on the tape, each transfer at or before the sale (a minute's slack), decoded by
the brain: only senders whose transfer the brain's decode confirmed count towards the two and the strength (an unread
one waits for its decode, a contradicted one never counts). Read for sellers that sold a coin without buying it in the
windows: those the ownership map shows receiving it first, then candidates (`direction: in`, the coin's mint; 10
credits; at most 10 a run). Directed: sender → seller. **Alternative explanation**: a desk or market maker selling for
clients.

**Failure modes** of the tier: shared custody (several people's keys in one tool) and desks; both stated beside every
link. The validation report should use co-signed pairs as its second positive set (prior-art §10).

## 5. Groups

Built separately for the two channels: **ownership groups** from ownership links, **coordination groups** from
coordination links among the wallets the filters keep. Only moderate or strong links join.

1. Seeds: pairs joined by the signed tier first (§4c), then by strength, then by how many link types join them, then
   by address; a pair with a member already in a group is skipped (groups are disjoint and never merge: no single-bridge merges).
2. Core: the seed pair, grown by wallets linked to every core member, up to 6.
3. Support: wallets linked to at least 2 core members (never through support members), best-backed first, up to 40
   members (then `capped`).
4. Robustness (leave-one-out): for 3 members or more, the group built again without each member in turn from its own
   links; the score is the smallest share of the rest kept. For a pair: 1 when it stays joined with any one piece of
   evidence left out (a coin of a co-trading link, a transaction of a paper trail, or a second link), else 0.
5. Ids: the first 16 hex digits of SHA-256(`"ownership/2 group\n"` ‖ method version ‖ kind ‖ sorted members):
   the same members, kind and method give the same id in every run. Every tie in steps 1–3 is broken by address
   text, never by the order addresses happened to be read, so the same links give the same groups in every run.
6. Collapse alarm: the naive union of the same links; when its largest component holds ≥ 20% of the linked wallets
   (and ≥ 50), or any group is capped, the run's report raises it and an agenda item says so.

## 6. Publication (decision C)

- Ownership-channel links and groups are public.
- Coordination links and groups are public only when the owner turns `community.wallets.public_links` on **and**
  the link type's measured precision at its strength is ≥ 90% (`community_forensics_validation`, written by the
  validation suite, `docs/forensics-validation.md`: masked funding with every funding-derived feature masked, time
  split, activity strata, PU-aware, the lower end of the 95% interval of the precision at the deployed base rate;
  a measurement older than `community.wallets.validation_max_age_days` no longer counts) **and** the pair (or
  group) has ≥ 2 independent signal families among its **validated coordination** links (timing, settings,
  holdings; a paper-trail link, or a behavioural link not measured above the bar, never counts; two families count
  together only when the latest fresh validation pass found them close to independent). A group is
  decided on all of its links (every one measured above the bar), never on the page of them an answer lists; a
  wallet's links are gated before the display limit, paper trails first.
- Until a coordination type is measured above the bar (a paper-trail type's measurement unlocks nothing), every
  public answer says behavioural findings are being validated and lists none (no counts). Once they show, an answer
  never varies with what stays hidden (a pair with only hidden findings reads like a pair with none). The owner's
  token sees them; a link or group visitors wouldn't see is marked `internal`.
- Error rates are given per type at the strengths its links actually have (a group's per type and strength; the
  methods' at every strength each type can take).
- **Coordination before validation, for holders**: the owner setting
  `community.wallets.holders_see_unvalidated` (default **off**, migration 9046; `mb settings set
  community.wallets.holders_see_unvalidated true`). On, everyone who passes the holder gate (the site, `/api/v1`, the
  MCP tool) also sees the coordination links and groups whose types are not yet validated, each carrying
  `"unvalidated": true` (never `internal`: it isn't the owner's alone); the answers' `behaviour.unvalidated` is true
  and their notes say what the mark means (the error rate isn't known yet; some of it may be chance or a shared tool).
  A link or group that passes the bar carries no mark. Paper-trail links are unaffected. The owner's view doesn't
  change (everything, marked `internal` where visitors wouldn't see it without the setting). Ask's lookups never
  show unvalidated coordination (the model would read past the mark). Off: everything above, as before.

## 7. The answers

- **Wallet** (`/api/v1/wallets/{address}`, the page `#/forensics/wallet/<address>`): role (the classes with the
  numbers that showed them; else creator, pays for others, flipper, holder), activity in `done` windows of the last 60
  days, the ownership map's entities it was in, its groups and links (each with its tier, a money path's transfers in
  `path`, what its method found in `found`, evidence, strength, method, error rate, alternative explanation). 50 links
  with 5 transactions each (a money path's own first; its later hops keep who paid whom and how much, `tx` null);
  `deep=1` with a key: every link and transaction kept (20 a link).
- **Coin** (`/api/v1/wallets/coins/{mint}`, `#/forensics/coin/<mint>`): its windows and their state (which were
  read; a window read once whose swaps the tape no longer keeps, its evidence pruned or older than 60 days, is
  `expired`, never zero buyers), its early buyers' roles with their share of the early buying, the groups with ≥ 2
  members among its early buyers with their share, and the ownership map's headline. MATRIOSHKA's own coin is
  refused by its mint, any of its pools, and whatever a pool resolves to.
- **Pair** (`/api/v1/wallets/{a}/together/{b}`): every link between them and any group holding both; a verdict
  (`paper_trail`, `coordination`, both, `none_found`) counting a shared group too (joined "through its other
  members" when no direct link).
- **Methods** (`/api/v1/wallets/methods`): the method cards, every type with its error rate per strength, the latest
  run's summary.
- Bulk (`/api/v1/wallets?addresses=`, ≤ 20). Ask's `wallets_together` and `early_buyers`, the MCP tool `wallets`,
  and `mb wallets show|together|coin|methods [--json]` answer the same.
- The coin's map and timeline fields, the scanner and the group answer: §7a. The recent reports, and asking for
  one: §7b. A coin's whole life: §7c. Links to keep or send: §7d. Five questions: §7e.

Answers are reused 30 seconds and built once at a time per question, read on the public reads' small pool.

### Who may read them, for now

Wallet Forensics is currently for MATRIOSHKA holders. The rule is the holder films' counting with a
minimum of its own: a wallet's MATRIOSHKA held plus what it has staked in the verified pools must reach the owner
setting `community.wallets.min_hold` (whole tokens, default 200,000; the films and Ask use
`community.min_hold_to_watch`, 100,000). `forensics::http::access` applies it everywhere:

- **The site** (`/api/community/forensics[/…]`): a signed-in wallet's session (Sign in with Solana) that reaches the
  minimum, or the owner's token (the page sends the one the tab keeps, as the Live and Agenda views do). A developer
  key is the API's: on the site it is no pass, and a failing one never overrides a qualifying session. Signed out:
  401 `signed_out`; below it: 403 `not_holder` ("Wallet Forensics is currently for wallets holding or staking at least
  N MATRIOSHKA; this wallet has M."). The page reads `GET /api/community/forensics/access` first (open to anyone;
  whether this caller may open the section, the minimum, and the signed-in wallet's holding when it may not; no
  forensics data) and shows anyone who may not a polite note: what the section is, what it takes, and what to do:
  connect a wallet (signed out); check again, use another wallet (signs out, then signs in with the one picked), or
  get and stake MATRIOSHKA (below the minimum). No forensics answer is requested until it opens. Pages that describe
  the section (Developers, Developer keys) read the minimum from the same route; none states a number of its own.
- **`/api/v1/wallets/…` and the MCP tool `wallets`**: a developer key, a partner key, an agent token or the owner's
  token. Through the API a holder needs a developer key, and a key works only while its wallet keeps the
  developer-key stake (`community.dev.min_stake`); that wallet must also hold plus stake the section's minimum. A
  wallet that only holds MATRIOSHKA can open the section on the site, not through the API. Without a key: 401
  `needs_key` (pointing at Developers → Developer keys; a token the brain doesn't know is told so); a key that
  doesn't work now: 403 `key_not_staked` (the key is recognised, its wallet stakes N, a key needs M); a working key
  whose wallet is below the minimum: 403 `not_holder` ("…; this developer key's wallet has N."). `schema.json` is
  documentation and stays open. `mb wallets` sends `MB_OWNER_TOKEN`, `MB_AGENT_TOKEN` or `--dev-key`/`MB_DEV_KEY`.
- **Ask**: the two lookups run only when the asking wallet's held plus staked, as Ask read them when the turn began
  (carried on the turn, so a turn running past midnight UTC is judged on what it began with), reach the minimum (a
  wallet Ask lets ask with less is told so); never for the Telegram demo bot, which asks as no wallet. An answer that
  read them (that turn or an earlier one of its conversation) is not made into a public share card, and a card made
  of one before is neither handed back nor served (its JSON, page and picture are not found). The feed carries
  nothing from Wallet Forensics.

Every answer is `Cache-Control: private` and varies by `Authorization` and `Cookie`.

## 7a. The pictures, the scanner and the group answer

Additive fields and routes for the pages' forensic map, timeline and coordination scanner (contract
`pump-forensics-visual-spec`, 2026-12-22; `forensics::scan`). Everything passes the gate of §6 before anything is
counted, ordered or cut: a hidden link or group never changes a list, a count, a family chip or a page. The format
stays `ownership/2`.

**The coin answer's map and timeline** (`/api/v1/wallets/coins/{mint}`, `/api/community/forensics/coin/{mint}`):

- `buyers`: its early buyers (a buy in a complete window), the most SOL in first (then by address), at most
  `BUYERS_SHOWN` = 200. With more of them, the 110 with the most SOL in are listed whoever they are linked to, then
  up to 90 others with a link the caller may see to another early buyer of the coin, then the rest by SOL in; the
  list itself always runs by SOL in (`forensics::reports::shown`). Each: `wallet`, `short`, `sol_in`, `sol_out`, `buys`, `sells` (inside the windows read only),
  `first_s` (seconds from graduation to its first buy, from the swaps' block times; negative on the bonding curve),
  `role` (its headline role exactly as its wallet answer gives it: the run's classes, else its last 60 days'
  trading and the coins it created), `roles` (the latest run's classes, may be empty), `left_out` (a class the
  filters leave out of the behaviour tests), `creator` (the coin's ownership map names it), `groups` (ids of the
  answer's `groups` it is in). `buyers_total`: every early buyer (the same count as `early_buying.wallets`).
- `trades`: the listed buyers' swaps inside the windows read, earliest first, at most `TRADES_SHOWN` = 3,000:
  `wallet`, `t` (seconds after graduation), `side` (`buy`/`sell`), `sol`; `trades_cut` when there were more.
- `edges`: every link of the latest run with both ends among the listed buyers, in exactly a link's shape, gated as
  a wallet's links are (each pair's validated families from all its links between them), at most `EDGES_SHOWN` = 800,
  the signed tier first, then other paper trails, then behaviour, strongest first; `edges_cut` when more were shown.
- When no window was read (`early_buying.wallets` null): `buyers`, `trades`, `edges` are empty and `buyers_total` is
  null (missing, never zero).

**The scanner** (`GET /api/v1/wallets/scan`, `GET /api/community/forensics/scan`; `mb wallets scan`, MCP `wallets`
with `scan`): finds groups without naming a wallet first. Query: `channel` (`all`, default; `ownership`;
`coordination`), `tier` (`signed`, `paper_trail`, `behaviour`; a group's best link tier), `family` (one evidence
family a group has), `min_size` (default 2), `sort` (`strength`, default; `size`; `coins`; `recent`), `limit`
(default 24, at most 100), `offset`; any other value is a 400 `bad_request` naming what the parameter takes. The
answer (`kind: "scan"`): `run`, `filters` (the query as answered), `total` (groups matching every filter), `items` (a
page: each a group in its usual shape with a page of its links, plus `tier`, `coins_together` (distinct graduates at
least two members bought early in the last 60 days read), `coins_bought_together` (up to 5 of them, most members
first, `{mint, symbol}`; `coins` keeps its usual meaning, the group's evidence coins), `sol_in` (the members' SOL in over those coins) and `members_info` (every member: `wallet`, `short`,
`role`, `sol_in` over those coins)), `families` (`{family, groups}` for the filter chips: the groups each family
would give with every other filter as asked), `behaviour`, `internal`, `words`, `sources`. The order is one of
evidence, never a judgement of the wallets: `strength` is tier (signed, paper trail, behaviour), strength,
robustness, size, coins together, id; `size`, `coins` and `recent` (the newest graduate bought together; none last)
lead with theirs and break ties the same way. The order's coins together are counted once per run, when the run job
stores it (`community_forensics_group_together`, migration 9047), so a request reads only its page's members' trading
(a run stored before then is counted on a request, and only for `coins` and `recent`). Coordination groups are listed only when `behaviour.shown`; until
then the answer lists and counts none and `behaviour.words` says they are being validated.

**A group** (`GET /api/v1/wallets/group/{id}`, `GET /api/community/forensics/group/{id}`; `mb wallets group <id>`, MCP
`wallets` with `group`): `kind: "group"`, `group` (its usual shape with a page of its links, plus `tier`,
`coins_together`, `sol_in`), `members_info` (as the scanner's, plus `first_s`, the median of its first buys' seconds
after graduation over the coins together, and `coins`, how many of them it bought), `coins` (up to 20 graduates at
least two members bought early, newest first: `mint`, `symbol`, `graduated_at`, `members` with each one's `wallet`,
`first_s`, `sol_in`, `sells`), `words`. From the latest run: an id not in it (ids change when members do) and a group
the caller may not see answer the same 404 `not_found`.

## 7b. Recent reports, and asking for one

For the bubble map the page opens on (2026-12-23; `forensics::reports`, `forensics::request`, migration 9048).

**The recent reports** (`GET /api/community/forensics/reports?limit=24`, `GET /api/v1/wallets/reports`; `mb wallets
reports`, MCP `wallets` with `reports: true`): `kind: "reports"`, `items`, `featured`, `requests`, `words`,
`sources`. `limit` is at most 60. `items` are the newest graduates (graduation order, newest first) whose windows are
read and which had at least 5 early buyers when the latest run was made, each a small map:

- `mint`, `symbol`, `graduated_at`, `buyers` (every early buyer, not only those shown);
- `money` and `together`: `{wallets, clusters}`, the connected groups of at least two among the buyers the map shows,
  through paper trails and through behaviour. `together` is null for a caller who doesn't see behaviour before its
  validation (§6);
- `bubbles`: up to 48 `[sol_in, money cluster, together cluster]`, buyers in a cluster first, then by SOL in; a
  cluster is an index from 0 by size, -1 for none.

The run job counts them once per run into `community_forensics_run_coins`, **twice**: with every link, and as if no
behavioural link existed. The second is all that a caller who may not see behaviour gets, so neither the wallets
picked, their order nor a count tells that a hidden link exists.

`featured`: the coin to open on, among the 24 newest: the one with the most wallets in clusters in both views (each
counted up to 30, at least 8 in each), the newest on a tie; when none has that, the one with the most to show; null
when there are none. It is chosen from what the caller may see.

`requests`: `{left_today, per_day}`, what the caller may still ask for today (`left_today` null: no limit, the
owner); null for a key and while the tape is off.

**Asking for one** (`POST /api/community/forensics/report` with `{"mint"}`, and `GET
/api/community/forensics/report/{mint}` for where it stands; the site only): `kind: "report_request"`, `mint`,
`symbol`, `state`, `words`, `position`, `you: {left_today, per_day}`. A pool's address is taken for its coin.

| state | meaning |
|---|---|
| `ready` | read, and in the latest run (or no later run would add it) |
| `queued` | asked for and waiting; `position` once its windows are over (1: next) |
| `reading` | part read |
| `linking` | read; the next run works out the links |
| `failed` | it couldn't be read, or not in full |
| `none` | not read and not asked for (a window waiting its automatic turn is this too), or a coin the brain doesn't know |

A signed-in wallet past the holder gate may ask for `community.wallets.requests_per_wallet` new coins a UTC day; the
owner has no such limit. A coin that is ready, being read, or already asked for (by anyone) costs nothing. The `POST`
takes a page of this site only (its `Origin`, JSON). Refusals, each `{error, code}` in plain words: 400 `bad_request`,
401 `signed_out`, 403 `not_holder`, `own_coin`, `needs_wallet` (a key), `origin`, 404 `not_graduated`, `off`, 409
`too_old` (graduated over 7 days ago and not read), 429 `daily_limit`, `reserve_spent`.

Its windows are read before all others (`docs/wallets-tape.md`). Once they are, the next run starts early, but never
within 5 minutes of the last one's end, and only while a requested coin still waits for a run. An early run is a run
like any other: the same allowances, nothing read for it alone.

## 7c. A coin's whole life

The early-window reports see a coin's first minutes. This one sees the rest (2026-12-23; `forensics::life`: `read`,
`model`, `job`, `serve`; migration 9049, table `community_forensics_life`, the latest report per coin). It is also the
only report of MATRIOSHKA itself, which stays out of the tape, the runs, the scanner, trading and every ranking.

`GET /api/community/forensics/life/{mint}` and `/api/v1/wallets/life/{mint}` (behind the same holder gate; a pool is
taken for its coin), MCP `wallets` with `life`, `mb wallets life <mint>`, the page `#/forensics/coin/<mint>/life`.
`kind: "life"`, format `coin-life/1`; 404 `not_found` in words for a coin not read this way.

**What is read** (about 1,000 to 1,500 credits, and 200 to 400 more for §7e): every trade of the coin's pool of at least 0.5% of the supply since it
graduated, through trading programs too, so a trade counts for the wallet that made it; the 20 largest accounts' owners
and who put the coin into the stakes and locks among them; those wallets' and the largest traders' transfers of at least
0.1% of the supply; which programs own the addresses met; first SOL (kept for good, `life_first`); what the other wallets
on the map hold now. Every transaction a finding or link rests on is then decoded by the brain itself: a transfer its
decode doesn't show is dropped and the analysis made again. A read that fails is counted (`read.unread`) and said.

**Never holders**: pools, bonding curves, stakes, locks, program addresses and exchanges' hot wallets, listed under
`programs`. What a wallet put into a stake or a lock, less what came back, stays its own (`locked_pct`). A program at
least 3 wallets sent the coin to and 3 got it from is a place it is traded, never a link between them.

**Links** are paper trails only: `sent` (the coin), `funded` (its first SOL), `shared_funder` (first SOL from one source
within 3 days; never a service's, and an unread source counts as one). A wallet with more than a page of transfers is
`busy` and links to no one by them.

**Findings**, each with its wallets, transactions and what else could explain it:

| kind | rule | channel |
|---|---|---|
| `linked_holders` | wallets joined by links hold ≥ 1% of the supply together (≥ 2 of them ≥ 0.1% each), stakes and locks included; `project_wallets` when one is the project's own | ownership |
| `equal_split` | one wallet sent ≥ 5 others the same amount (within 0.1%) within 5 minutes; whether it took them back or they sold within a day is said | ownership |
| `parked` | ≥ 0.5% of the supply sent away and ≥ 90% of it taken back within a day | ownership |
| `creator_funded` | wallets that bought in the coin's first 20 slots and got ≥ 0.01 SOL, in the day before, from the wallet that created the coin or from one that also paid that wallet (never a service or an exchange); §7e | ownership |
| `sold_together` | ≥ 3 wallets whose main buys fall in one 15-minute window and main sells in another, held ≥ 1 hour, ≥ 80% sold, and less likely than 1 in 100 by chance | coordination |

Chance is a binomial tail against the coin's other large traders: how often they sold within 15 minutes either side of
that moment, or would have, had they bought when these did and held as long as they did (the larger), times every
window that could have been picked. A crowd selling on the same news raises it, so it isn't reported. `sold_together`
follows §6's gate: without it the finding, and wallets only it names, are left out.

**The job** makes at most one report every 5 minutes: MATRIOSHKA's first and again every `community.wallets.life_hours`
(12), then coins holders asked for (§7b), then the latest run's coins most wallets bought early; 6 hours or more after
graduation, never twice (once more when the report was made before §7e's questions). Its credits: `community.wallets.life_credits` (10,000 a day) inside the tape's `daily_credits`;
only MATRIOSHKA's and requested ones may use the requests' reserve. None starts with less than 2,500 left; one cut
short is not stored, the earlier report stays, and it is tried again after 2 hours. The project's own wallets are the
owner setting `community.wallets.project_wallets`; its treasury and staking pools come from the configuration.

## 7d. Links

Every report and view has an address of its own, to bookmark or send; "Copy link" puts it on the clipboard. Whoever opens
one without the minimum sees the holders' note.

| page | link |
|---|---|
| a coin, a view of it | `#/forensics/coin/<mint>[/money\|/together\|/life\|/life/history]` |
| a wallet, a view of it | `#/forensics/wallet/<address>[/money\|/together]` |
| a group, a view of it | `#/forensics/group/<id>[/money\|/together]` (the id is made of its members: it ends when they change) |
| two wallets compared | `#/forensics/tools/pair/<a>/<b>` |
| a search of the groups | `#/forensics/tools/groups/<filters>` |

The front page (`#/forensics`) opens on a recent coin and puts that coin's link in the address. A coin's early-window
report can expire with the tape (60 days); its link then says so.

## 7e. Five questions

Every whole-life report also answers five questions (2026-12-24; `life::look` reads, `life::signals` decides), in
`signals`: `key`, `title`, `value` (a few words), `state`, `words`, `facts` (label and value), `alternative`, `wallets`,
`txs`, `data` (the numbers). `state` is `note` (worth a look), `clear`, or `unread`: missing, never clear. They state
what the chain shows and its other explanations; none says why, and none names who is behind a wallet. The thresholds
are ours, picked by hand and not yet measured against known cases.

| key | question | rule | `note` when |
|---|---|---|---|
| `volume` | how much of the trading goes in circles | in the pool's latest 1,000 trades: a wallet buys and sells the same amount in one transaction, or buys and sells it back (within 1%) within 60 seconds, at least 5 times inside 15 minutes | ≥ 5% of the coins traded |
| `powers` | what someone can still do to the coin, and who gets its creator fees | the mint's authorities and Token-2022 extensions; PumpSwap's creator or pump.fun's fee split, and whether the split is fixed; compared with the report before | a power is left, or powers or recipients changed |
| `start` | who bought first, and did the creator pay them | buys from the bonding curve in the creation's slot and the 20 after it (about 8 seconds), gross, with what was kept past them; SOL sent by the creator, and SOL into it and into the 8 largest first buyers, in the day before | a first buyer is tied to the creator, or the creator bought ≥ 10% of the supply |
| `liquidity` | can the pool be emptied | the pool's liquidity shares made against those left; withdrawals (coins and SOL out of the pool together), with the most that left within 5 minutes; stakes and locks, and whether their program can still be changed | ≥ 20% can leave, or ≥ 20% left within 5 minutes |
| `creator` | what else the creator launched | graduates the brain saw from the same creator; SOL (≥ 0.1) in the day before between it and wallets that created other graduates | ≥ 3 others within 30 days, or money between creators |

What they don't see: round trips spread over several wallets; payments older than a day or through a wallet in between
(§4a's paths follow those for candidates); a lock's schedule and who may cancel it; coins that never graduated or did
before the brain watched. A creator with 20 or more graduates may be a launch service, and is said to be. Swaps of a
program's own address count in the total and name no one, and the three wallets with the most round trips have a
transaction decoded by the brain before they are named.

## 8. Storage and retention

Runs (`community_forensics_runs`, with their links, groups and tagged wallets) are kept 72 hours; the latest always. Each run's reports (`community_forensics_run_coins`, §7b) go with it; who asked for which coin
(`community_wallet_requests`) is kept 60 days. Whole-life reports (§7c) are kept, the latest per coin.
The money paths' reads (`community_wallet_reads`) are kept 62 days (funding for good); exchange checks for good.
Lookup tables' authorities and relayer-rule checks are kept and read again after a week. The tape's own retention
(60 days) bounds what any run can show.

## 9. Versioning

A change to any rule or constant that changes an answer for the same tape is a new method version (group ids change
with it); a change that alters the document's shape or meaning is a new format (`ownership/3`).

## 10. Not yet

- The measured error rates themselves: the validation suite (`docs/forensics-validation.md`) runs weekly
  and writes them once the tape has collected enough (it says "not enough yet" until then); the pairwise model
  orders behavioural links only once a pass says it passed and the owner turns `community.wallets.model` on.
- Sealed snapshots and disputes. Which exchanges' deposit addresses link
  (`community.wallets.deposit_exchanges`, none by default) is the owner's setting (§4b).

## 11. Non-atomic co-movement (items 4–9)

Some wallets move together without ever sharing a transaction. This looks for them, with targeted reads only. The engine is `crates/service/src/community/forensics/patterns/` (pure, but for
`load` and `reads`), migration `9045_community_forensics_patterns.sql`, store
`crates/store/src/community_forensics_patterns.rs`. Every link here is **coordination** (behaviour), never ownership,
typed in `model::TYPES` with its alternative explanation and method card, and **hidden until the validation report
measures its type** (§6: the existing gate; their families count toward the two-family bar only once measured). The
confound filters (§2) run first: wallets they leave out have no plays in any of these tests. The rules that need only
swaps run again over the longer windows' swaps too (`confound::classify_more`: sandwich and arbitrage, every-launch
buyers, counted for a wallet seen only in longer windows against the coins read that long, and fee payers acting for
many), so a wallet seen only there is classified before it takes part (snipers are about a pool's first slots, which a
longer window never holds); then the excitation copy test runs, and its copy-traders are tagged before any other
method runs. Hubs and services take no part either. A link with a wallet left out this way is dropped, and so are the
run's own behavioural links with it (a `follows` link stays with a copy-trader; paper-trail links always stay).

### 11.1 Data: targeted reads

Through the tape's Parsed Events scan and decoder (`docs/wallets-tape.md`), inside a sub-allowance of the tape's daily
credits (`community.wallets.targeted_credits`, 10,000 by default; counted as `wallets.targeted` in
`community_outside_reads`, in the tape's own `wallets.credits` and in the chain watch's day; any of the three running
out stops the reads until 00:00 UTC). After each linking run (`reads::after_run`):

- **Longer windows** for coins that already have a candidate group or pair (any link or group of the run): the pool
  from the end of its tape window to `community.wallets.ext_minutes` (120) after graduation, read once, ranked by the
  strength of the links and groups that traded it (at most 100 a run, the highest ranked first).
- **Trade histories** for candidate wallets (group members, link ends, the best-scored pair rows; never hubs, services
  or wallets the filters leave out), ranked (core 3, support 2, a link's strength points, a quarter of a pair's score;
  at most 100 a run): the wallet's PumpSwap and pump.fun transactions (both programs in one scan) over the last
  `community.wallets.history_days` (30), oldest first, at most `community.wallets.history_requests` (10) requests; a
  busy wallet stops there (`partial`, what it covered kept; also when the cap was lowered while it was read) and its
  newest page is read backwards once (`history_newest`). A history ends two minutes before it is planned, so its last
  seconds are read once finalized and indexed. Read again after 7 days, from where the last finished one ended.

A read is taken only once its end is two minutes past (finalized and indexed), so one not ready yet never holds up the
rest. A read done, partial or being read is handled; one still waiting (pending, or failed and backing off) is planned
again in place by every run that still wants it, so it never goes stale while asked for (a failed one keeps its
back-off), and one given up (`skipped`, after 3 days unasked) is waiting again when a run asks for it.

Coverage is explicit in `community_forensics_reads`: only a `complete` read (`done`, nothing unread) is observed,
between `covered_from` and `covered_to` (a partial history: what it covered). A run's plays come only from the tape's
complete windows and complete longer windows (`load::attach`); histories from complete reads and what partial ones
covered, clipped to the trades' retention (now minus 60 days, migration 9045's policy as the database has it,
`store::trades_retention`; reads straddling it included): coverage whose swaps are gone isn't coverage, and a history
cut there has an unknown first activity. A swap counts when any read that counts covers its time, not only the read
that first stored it (one that failed after storing a page leaves its swaps to the next complete read). Everything else
is missing, never quiet. Every answer is evidence (`helius`, `parsed-events/scan`); every swap in
`community_forensics_trades` cites it and its read; evidence is pruned 62 days after a read's end (the swaps go at 60
days).

**Costs, measured on mainnet (2026-12-21, read-only, 544 credits in all)**: the scan charges 10 credits plus 1 per
1,000 transactions scanned per request of up to 100 matches, so about **11 credits per 100 matched transactions**.
A wallet's history with both programs in one request: a moderately active wallet (513 pump transactions in 30 days)
cost 67 credits for its whole month; early-window traders are mostly bots with 600+ pump transactions a day (a 30-day
history would cost 500+ credits: the request cap reads their oldest 1,000 and newest 100 for 121 credits). One wallet
whose history is mostly other programs scanned 3,885 transactions for 600 matches: 69 credits by the scan, against
about 389 by `getTransactionsForAddress` (10 per 100 of *every* transaction): the scan is the cheapest correct
per-wallet source wherever a wallet does anything else, and equal otherwise. A longer window (15 → 120 minutes) of a
coin that went quiet cost 12 credits (4 transactions); a busy one costs about 11 per 100 swaps. At the default
allowance (10,000 a day) that is roughly 100–150 histories, or a mix with a few dozen longer windows, a day.
Decoded by the reader (`reads::tests::recorded_answers_decode`), the 49 recorded answers gave 3,513 of their
subjects' own swaps from 4,547 transactions: 0.155 credits a swap overall, about 0.11 for wallets whose pages are their
own swaps. Two of the twelve wallets were fee payers for other people's trades (the reader keeps only a wallet's own
swaps, so their histories hold none), and one had most of its transactions unreadable (logs cut short with no
self-CPI copy: 51–65 of each 100), so its reads are never complete: missing, not quiet.

### 11.2 The methods

Each pair test over shared coins is a sum of per-coin Bernoulli cells with an exact Poisson-binomial tail (as §3),
Benjamini–Hochberg within activity strata at `community.wallets.fdr_q`, the hypotheses bounded by the pairs that could
share `min_coins` coins (Σ over coins of C(k, 2) / min_coins), support ≥ `min_coins`, leave-one-coin-out robustness;
strength **moderate** at q ≤ 0.001 with 8 coins or more that is robust, else **weak**: never strong on its own.

| type | family | method | statistic | null |
|---|---|---|---|---|
| `co_excite` | timing | excitation (4) | coins with an entry near an entry, or an exit near an exit, within ℓ ∈ {5, 30, 120, 300} s (up to `community.wallets.max_lag_s`), the best ℓ among those with `min_coins` hits or more, with a Bonferroni factor for every ℓ tried | one wallet's moment replaced by a random moment of the coin's own crowd (smoothed towards uniform over the coverage for thin coins), or drawn from its own launch-relative profile; the larger, both ways; a coin where more than 12 other wallets traded within 2 minutes of either moment (a burst: many people answering one signal) is left out |
| `follows` | timing | excitation (4) | coins where one wallet entered within 2 slots of a steady lag (2–25 slots, interquartile range ≤ 10) after the other (never in the same slot), on every shared coin; the lead one way (at least 80% of the leads within 25 slots, sign test p < 0.01; ties are no lead) and fewer than half the entries in the same slot, as §3's lead–lag reads a lead | the crowd at that lag and the follower's own profile; Bonferroni for the lags and sides tried. A pair that follows keeps only `follows` (items 5–8 between them are dropped: copying explains them); following two or more tags a copy-trader |
| `rare_overlap` | overlap | overlap (5) | shared coins weighted 1 / ln(1 + n) (n: the coin's wallets), in units | one wallet's coins fixed, the other's drawn as many as it played, P = min(1, k·n) among coins that graduated within 6 hours of one of its own (k solved so the draws sum to its activity), compound-Poisson tail by weight class, both ways; shared coins on ≥ 2 days, robust with any day left out; the pair must stand out (≥ 1.5× each wallet's sixth-largest overlap with anyone else) and a wallet overlapping significantly with 6 or more ("a wide interest": an audience, a narrative's fans) makes no overlap link. Candidates share two of the run's uncommon coins (at most 50 wallets, or the least popular fifth of coins, never more than 150) |
| `same_playbook` | playbook | playbooks (6) | coins both played with the same playbook: entry bucket from graduation, SOL in (log2 from 0.01), buys, first-sell timing (open at the coverage's end apart from held), share sold (the gain is the coin's, not the wallet's, and is shown only) | the coin's crowd share of that playbook (smoothed towards its share of all plays) and each wallet's own share on its other coins, the larger of four; a playbook 25 or more wallets repeat (in 3+ coins), and at least 0.5% of the wallets with plays, is **software** and counts nothing |
| `exit_level` | price | lifecycle (7) | first exits at the same price (±2%, log of the pool's reserves) more than 25 slots apart | the coin's crowd exits at that level away from that moment, and each wallet's own take-profit habit (its entry here plus each gain it took elsewhere) |
| `split_buy` | holdings | lifecycle (7) | first buys within 5 minutes that split one amount: equal (0.1%) or SOL parts summing to a round 0.1 SOL (0.05%) with neither part round | the crowd's buys nearby that would split with it (smoothed towards the amount's base rate) and each wallet's own amounts; an amount 25+ wallets use that is also a spike (4× the amounts within ±2% around it) is a default and never counts |
| `same_lifecycle` | lifecycle | lifecycle (7) | first and/or last activity (history when read, else the tape) within 6 hours, neither censored (a day from what was read; a history cut at the retention has no known first activity) | the share of other wallets from the same source as close, (k + 1)/(n + 1); asked only of pairs other evidence names; Benjamini–Hochberg over every pair asked; **weak**. Creation and first funding are funding-derived: never used |
| `same_rhythm` | rhythm | rhythm (8) | mean of the UTC-hour profiles' Bhattacharyya coefficient, the log-gap profiles' and the Jaccard index of hours inside 6-hour silences, over the hours both were read (a capped history's unread hole between its oldest and newest parts compared with nothing) | the share of population pairs (every wallet with a history of 30+ trades; all pairs or 20,000 sampled) as similar; needs 20 wallets; pairs other evidence names; **weak** |

### 11.3 Checks (synthetic tapes, deterministic seeds; `patterns::synth`)

The synthetic world: 280 coins over 14 days with heavy-tailed popularity, a random-walk price and moments when the
crowd piles in; 700 crowd wallets active in bursts of days, picking coins by popularity, half favouring one of 8
narratives, half buying into price moves, with sizes of their own (some round, defaults many share); two callers whose
60-wallet audiences buy a quarter of coins with delays of seconds to minutes; snipers, bots with a steady reaction time,
30 template bots playing one way with one amount, 4 copy-traders each following one wallet 4–6 slots behind; 30% of
coins read for two hours. Planted operators: groups of 3 wallets trading 14 uncommon coins each **non-atomically**
(each wallet 5 s – 3 min after another, the order changing by coin; their coins read for two hours), splitting one
amount (equal parts or a round sum), selling at one trigger price at different moments, sharing hours and lifetimes.

- **Pure crowds light up nothing** (4 seeds): no link of any of the seven types; the 16 `follows` links are the 4
  copy-traders, each found every time (and nothing else between them).
- **Calibration** (3 seeds, no callers or narratives, every pair of active wallets sharing 5+ coins, 51,294 pairs):
  share with p ≤ 0.01 / 0.05 / 0.1: excitation 0.0008 / 0.006 / 0.011, overlap 0.0005 / 0.017 / 0.062
  (conservative).
- **Planted operators** (2 seeds, 10 groups, 60 planted pairs): precision 1.000 for every type;
  recall co_excite 1.000, rare_overlap 1.000, exit_level 0.617, same_lifecycle 0.617, same_playbook 0.317,
  split_buy 0.350, same_rhythm 1.000; any of items 4–7 1.000.
- **Weaker operators** (7 coins, groups of 4, no longer windows): precision 1.000 for every type that fired; no
  `co_excite` at all (lags of minutes can't be told from chance inside 15-minute windows: the longer windows are what
  item 4 needs), rare_overlap recall 1.000, split_buy 0.283, same_playbook 0.033.
- **Supporting methods on random pairs**: 7,140 random crowd pairs with histories: lifecycle 0 significant of 415 with a hit,
  rhythm 0 of 5,151.
- **At size** (`PATTERNS_SIZE=3000,19000 cargo test --release -p mb-service patterns_at_size -- --ignored`): 3,000
  coins, 19,000 crowd wallets, 40 planted groups, 3.0 million swaps (1.86 million plays): the patterns in 19 s, a peak
  of 1.16 GB with the world's own construction (re-measured 2026-12-22 after the review fixes, on a machine under a
  load of about 24: 26 s, a peak of 0.92 GB). Precision 1.000 for every type that fired; recall co_excite 0.700,
  same_rhythm 0.817, same_lifecycle 0.392, split_buy 0.375, exit_level 0.083 (busy coins' exits are crowds),
  same_playbook 0.008, rare_overlap 0 (in this world every coin has 200+ traders, so no coin is uncommon: the method
  stays quiet rather than guess). 4 `follows` links: the 4 copy-traders with their leaders (11 before the copy test
  needed a one-way lead).

What these checks do not show: real operators' behaviour (their lags, sizes and habits are assumed here), and the
alternative explanations the tape can't see (a private signal group of a handful of people looks like coordination;
one person's habits copied by friends look like a playbook). Those need the validation report.

### 11.4 Groups and publication

Pattern links merge with the run's other links (§5): moderate ones join coordination groups like any behavioural link
(core and support, no merges, size cap, collapse alarm). Publication is §6's gate unchanged: hidden from visitors until
the validation report measures each type at ≥ 90% precision and the pair has two validated independent families; the
owner sees them marked internal.

### 11.5 Settings

| key | default | meaning |
|---|---|---|
| `community.wallets.patterns` | `true` | run items 4–9 in each linking run (and plan their reads) |
| `community.wallets.max_lag_s` | `300` | the longest lag mutual excitation looks at (5–900 s) |
| `community.wallets.ext_minutes` | `120` | a flagged coin's pool read up to this many minutes after graduation |
| `community.wallets.history_days` | `30` | days of a candidate wallet's history read |
| `community.wallets.targeted_credits` | `10000` | the targeted reads' credits a UTC day, inside the tape's (0: none) |
| `community.wallets.history_requests` | `10` | requests one history read may take (about 11 credits each) |

The reads also need the tape on (`community.wallets.on`) and Helius's scan.

### 11.6 What a run stores

The pattern links in `community_forensics_links` (their facts carry the method's own, `facts.pattern`, in the row's
address order like `facts.statistic`; each cites what it rests on: the swaps behind it and their answers; a lifecycle
link the swaps at both wallets' first and last activity, a rhythm link a spread of both histories' swaps and their
reads' answers), the report's
`patterns` section (per method: tested, significant, robust, hypotheses bound, cut-offs, candidates; the coverage
read), and the pair rows in `community_forensics_pattern_pairs` (item 9, below; at most 20,000 a run, the best scored first;
removed with the run).

### 11.7 Item 9: the feature schema (`forensics-patterns/1`) and the rules-only score

For the validation stream's pairwise model (which owns training and the masked-funding evaluation): one row per pair
with any behavioural link in the run, `community_forensics_pattern_pairs.features` (JSON by name; NaN stored as null) and
`patterns::score::FEATURES` in the model's input order; registry hash `patterns::score::registry_hash()` (SHA-256 of
the set's name and the names, one a line, as `forensics-pair/1`). **No feature is funding-derived** (no funders,
first-funding times, wallet creation, destinations, rent targets, lookup-table authorities, transfers or co-signed
links); the co-trading statistics are `forensics-pair/1`'s own.

| feature | meaning |
|---|---|
| `excite_support`, `excite_expected`, `excite_logp` | excitation at the best scale: coins within it, what chance gives, −log10 p |
| `excite_scale_s`, `excite_lead_share`, `excite_lag_median_s` | the best scale (s), the share of the leading side, the median lag (s) |
| `overlap_shared`, `overlap_weighted`, `overlap_expected`, `overlap_logp`, `overlap_days` | shared coins, their Adamic–Adar weight, what the null gives, −log10 p, UTC days |
| `playbook_support`, `playbook_expected`, `playbook_logp`, `playbook_software_matches` | coins played alike (non-software), chance, −log10 p, matches on software playbooks |
| `level_support`, `level_expected`, `level_logp` | exits at the same level at different moments |
| `split_support`, `split_expected`, `split_logp` | buys splitting one amount |
| `life_first_gap_h`, `life_last_gap_h`, `life_logp` | hours between first (last) activity, −log10 p (when tested) |
| `rhythm_similarity`, `rhythm_hours`, `rhythm_gaps`, `rhythm_pauses`, `rhythm_logp` | the rhythm similarities and −log10 of the population share |
| `history_both` | 1 when both wallets' histories were read |
| `extended_shared` | shared coins read with a longer window |

The **rules-only score** (until a model passes): the behavioural families between the pair (timing, settings,
holdings, overlap, playbook, price, lifecycle, rhythm), each at its strongest link's points (weak 1, moderate 2,
strong 3); `high` with three families and six points, `medium` with two families, else `low`. It orders the targeted
reads and is the owner's to see; it is never evidence and never a link.

### 11.8 Not yet

- Where the SOL of a play went (destination classes in the playbook): §4a's money-path reads could supply it.
- Validation of every type here, and with it any public showing: the validation suite (`docs/forensics-validation.md`)
  doesn't run these methods yet (its tapes carry no targeted reads), so every type here stays hidden until it does.

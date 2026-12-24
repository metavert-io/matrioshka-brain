# Wallet Forensics: the early-window swap tape

The data Wallet Forensics' statistics are built on: every swap in each graduate's early
windows, how each of those transactions was sent (fingerprints), and where SOL went from them (first-hop
destinations). Migration `9037_community_wallets.sql`; the engine is `crates/service/src/community/wallets/`; the
store is `crates/store/src/community_wallets.rs`. Off until the owner turns it on (`community.wallets.on`).

## Why early windows, not every swap

A spike on mainnet (2026-12-21) measured PumpSwap at about 1.3 million transactions an hour (30% failed, mostly bots),
about 19 million swaps a day. Recording all of them through Helius costs about 2.2 million credits a day by any source,
against a plan of 10 million a month. The tape therefore reads, for every graduate, the windows where coordinated
behaviour shows: its pool's first `pool_minutes` (default 15) after graduation and its bonding curve's last
`curve_minutes` (default 5) before it, within a daily credit allowance, in priority order. Moving to a full stream
later (a larger plan) replaces the reader (`scan`, `job`); the tables, the decoder and the fingerprints stay as they
are.

## Coverage: read it before counting anything

- **A coin's swaps are known only inside its windows that are `complete`** (state `done` and `unread` = 0). A coin
  with no complete window, or no window row at all, is **missing**, never "no trades". A complete window with zero swaps
  means no swaps happened in it.
- `skipped`: never read before the graduate was `max_age_h` old; `failed`: given up after 5 failed reads about the
  window (tried again after a 6-hour cool-down while still young enough); `pending`/`reading`: not finished yet; `done`
  with `unread` > 0: read to its end but some transactions couldn't be read in full. All of these are missing
  coverage. Partial rows of a window that is not complete may exist; don't use them as complete.
- A window covers block times `from_at <= t < to_at` (whole seconds). The curve window ends one second after the
  graduation, so the graduation's own second is in.
- Only the window's own coin is kept: a pool window keeps swaps on that pool, a curve window trades of that mint.
  Swaps the same transactions made on other pools are not on the tape.
- **Count swaps from swap events (rows of `community_wallet_swaps`), not transactions.** Many successful
  transactions naming a pool don't swap (bots checking and backing out), and one transaction can hold several swaps.
  `ix` is a swap event's ordinal among all the swap events in its transaction, so a transaction that two windows read
  (two coins' pools) keeps both windows' swaps.
- Older than 60 days: the swaps, fingerprints and destinations are gone (retention), and the answers' evidence goes
  62 days after its window ended (no row can still cite it by then); the per-day aggregate `community_wallet_coin_days`
  (400 days), each day's seal (`community_wallet_day_seals`) and the window rows (their coverage) stay.

## How it reads

- Source: Helius's Parsed Events scan, `POST /v1/parsed-events/scan` with the address (pool or curve), the program
  (PumpSwap `pAMMBay6…` or pump.fun `6EF8rrec…`), the window's time range, successful transactions only, oldest first,
  finalized, `rawTransaction: json`, up to 100 matches and 10,000 transactions scanned a request. Only the raw
  transactions are read; Helius's own parsing is ignored.
- Swaps are decoded by the brain from the programs' own Anchor events (`decode.rs`): PumpSwap's `BuyEvent`/`SellEvent`
  and pump.fun's `TradeEvent`, from the self-CPI copies in the inner instructions (attributed by program id, and never
  cut short like logs can be), or from `Program data:` log lines attributed by the invoke stack (only the runtime's
  `invoke`/`success`/`failed` lines move it, never a program's `Program log:`) when there are none. A failed
  transaction gives no swaps. One whose logs were cut short counts as `unread`,
  unless its self-CPI events account for every call of the two programs in it: a graduation's logs are always cut, and
  its events show it holds no swap. Windows counted with such a gap before 24 Dec 2026 are looked at again from their
  kept answers when the brain starts (`job::recheck`; no read).
- Billing: 10 credits a request plus 1 per 1,000 transactions scanned; each answer reports what it was charged
  (`scan.creditsCharged`). A request is charged 20 (the most) before it is made, then settled to what Helius says: the
  difference given back, or a cost past the estimate recorded even past the caps. Requests Helius doesn't bill (it
  refused, a 429 or a server error, never sent) are given back; ones it may have billed (an answer that can't be read,
  a timeout, a broken answer) stay spent at 20. Measured: about 0.115 credits per transaction read.
- Failures: an outage (network, timeout, 429, 5xx) is noted (`outages`) and never gives a window up; a failure about
  the window (refused, an unreadable answer, a paid answer that couldn't be stored) counts (`errors`), and 5 give it up
  (`failed`). Either way the window backs off: 60 s, doubling with each failure in a row, at most 30 minutes. A window
  is finished only when the scan says `windowEnd` or gives no cursor; any other stop reason with a cursor reads on, and
  an answer that says there is more without a cursor is unreadable. Cursors are opaque text, kept whole (up to 16 KB;
  longer is unreadable, never dropped).
- Credits count twice: in the tape's own allowance (`community.wallets.daily_credits`, counted as
  `community_outside_reads` kind `wallets.credits`) and in the chain watch's day (`community_chain_days`), where the tape
  may bring the day's total to 70% of `MB_COMMUNITY_CHAIN_DAILY_CREDITS` (its share for background extras). Either
  running out pauses the tape until 00:00 UTC. **The chain watch's default day (30,000) leaves the tape at most
  21,000 minus the other extras: for the tape's 60,000 the chain watch's day must be raised (about 120,000 or more).**
- Pace: the graduates' windows get the automatic part of the allowance as the UTC day goes on, a 24th each hour,
  `community.wallets.pace_head_h` (2) hours ahead; without it the backlog used the whole day's credits in its first hour
  and no coin was read until the next. The targeted reads' own share is spread the same way; coins asked for never wait.
- Order: coins someone asked for first (`community_wallet_requests`, `docs/ownership-2.md` §7b), in the order asked;
  then windows started but not finished; then tier 0 (the screen's latest verdict on the pool passed), tier 1
  (the coin is in a shown narrative, or a visitor checked it since its graduation), tier 2 (the rest); within a tier
  the fewest trades its 15-minute look counted (`estimate`; unknown last), then the oldest graduate. A window is read
  only 120 seconds after it ends (finalized and indexed).
- Requests: `community.wallets.request_credits` of the day's credits are kept for the coins asked for. The automatic
  reading (and the runs' own checks, money paths and targeted reads) stops at `daily_credits` less what is left of
  that; requested windows may use all that is left of the day, so together they never pass `daily_credits`. What they
  used is also counted apart (`community_outside_reads` kind `wallets.requested`). They are read until the graduate is
  7 days old whatever `max_age_h` says, and one given up before (`skipped`, `failed`) is read again when asked for. A
  request wakes the reader at once. The chain watch's day bounds them like everything else.
- Resumable: each answer's rows and the window's new cursor are stored in one database transaction; a stopped read
  resumes from the stored cursor, and rows read twice are kept once (unique keys). What isn't read today waits for
  the next day, until the graduate is `max_age_h` old (default 48 h): then it is `skipped` and an agenda item
  (`wallets_tape_missed`, one a day) gives the day's totals of windows given up unread and after failed reads, with
  the day's numbers behind it (the tape's credits used, the chain watch's day, the windows waiting).
- Every answer is kept as evidence (`evidence`, source `helius`, endpoint `parsed-events/scan`): the request (no key),
  the scan's summary, the cursor, and each raw transaction verbatim without its balances (slot, block time, version,
  signatures and message, and `meta.err`, `fee`, `loadedAddresses`, `innerInstructions`), and without its logs unless
  its swaps were read from them. Every row cites its answer's hash. About 0.9 KB per transaction compressed. Pruned
  62 days after the window ended.
- Days are sealed 10 days on (no more of their swaps can arrive): the day's per-wallet, per-coin figures, computed from
  the swaps exactly as the aggregate is, with the answers they came from, kept as evidence (source `brain`, endpoint
  `wallets.day_seal`) in `community_wallet_day_seals`, so the aggregate's figures keep their evidence after the swaps
  and the answers go.
- Status: the Brain Cam's `chain.wallets` (`wallets::status`): state (`off`, `waiting`, `reading`, `paused` with why,
  `failing` with why), today's (UTC) windows read, skipped and failed, swaps stored, credits used of the allowance (`requested_credits` of
  `request_credits` for coins asked for),
  and the backlog (windows ready to read, and waiting for their window to end).

## Settings (`mb settings set`)

| key | default | meaning |
|---|---|---|
| `community.wallets.on` | `false` | read graduates' windows at all |
| `community.wallets.daily_credits` | `60000` | the tape's credits a UTC day, inside the chain watch's day |
| `community.wallets.request_credits` | `10000` | of those, kept for coins people ask for (0: none kept) |
| `community.wallets.pace_head_h` | `2` | hours ahead of an even spread over the day (24: not spread) |
| `community.wallets.requests_per_wallet` | `3` | new coins a wallet may ask for a UTC day (0: only the owner may ask) |
| `community.wallets.pool_minutes` | `15` | minutes of the pool read from graduation (new graduates) |
| `community.wallets.curve_minutes` | `5` | minutes of the curve read before graduation (0: none) |
| `community.wallets.max_age_h` | `48` | hours after graduation a window may still be read; never less than a pool window needs (`pool_minutes` + 2 minutes, rounded up to hours, + 1): a smaller value is taken as that |

Fixed: answers per pass 40; a pass every 15 s while work is left, else every 60 s; 5 failed reads give a window up;
retention 60 days (tape, fingerprints, destinations, evidence), 400 days (the aggregate).

## Tables

### `community_wallet_windows` (what was read; one row per graduate and window)
| column | meaning |
|---|---|
| `mint`, `kind` | the graduate and the window: `pool_first` (its PumpSwap pool's first minutes) or `curve_last` (its bonding curve's last minutes); the key |
| `address` | what the scan read: the pool, or the curve (pump.fun's PDA `["bonding-curve", mint]`) |
| `pool` | the graduate's PumpSwap pool |
| `graduated_at` | the graduation's block time |
| `from_at`, `to_at` | block times covered: `from_at <= t < to_at` |
| `state` | `pending`, `reading`, `done` (complete), `skipped`, `failed` (see Coverage) |
| `tier`, `estimate` | the read order (see How it reads) |
| `cursor` | the scan's pagination token the next read resumes from (`NULL` once done) |
| `requests`, `transactions`, `swaps`, `credits` | answers read, transactions in them, swap rows found, credits charged |
| `unread` | transactions not read in full: listed without their raw form, or logs cut short with no other copy of their events |
| `dropped` | swaps seen but not stored (an amount past what the tape holds) |
| `errors`, `outages`, `last_error` | failed reads about the window (5 give it up), failed reads that were outages, the latest reason |
| `fails`, `retry_at` | failures in a row and when the window may be tried again (backing off; a `failed` one after its cool-down) |
| `complete` | `state = 'done' AND unread = 0`: the only complete coverage |
| `evidence` | every answer's evidence hash, in order (emptied when pruned, `pruned_at`) |
| `planned_at`, `started_at`, `done_at` | when planned, first read, finished (done, skipped or failed) |

### `community_wallet_requests` (the coins someone asked for; kept 60 days)
| column | meaning |
|---|---|
| `mint`, `day` | the coin and the UTC day it was asked for; the key, so a coin counts once a day |
| `wallet` | who asked first that day (`owner` for the owner) |
| `requested_at` | when |

### `community_wallet_swaps` (the tape; hypertable on `at`, 1-day chunks, compressed after 3 days, kept 60 days)
One row per swap event. Amounts are raw units: SOL in lamports, the coin in its smallest unit.
| column | meaning |
|---|---|
| `at`, `slot`, `signature` | the transaction's block time, slot and signature |
| `ix` | the swap event's ordinal among all the swap events in its transaction (unique key: `signature, ix, at`) |
| `venue` | `pumpswap` or `curve` |
| `mint`, `pool` | the coin (always set); the PumpSwap pool (`NULL` on the curve) |
| `wallet` | the trader: the event's `user` (the account whose tokens moved) |
| `buy` | true for a buy |
| `token_raw` | coin bought or sold |
| `sol_raw` | SOL as the event's main amount says (PumpSwap `quote_amount_in`/`_out`, the curve's `sol_amount`) |
| `wallet_sol_raw` | SOL the wallet paid (buy) or got (sell), fees included (see `decode::Swap::wallet_sol` for PumpSwap's two buy forms) |
| `fee_raw` | every fee the event reports (LP, protocol, creator) |
| `bound_raw` | the trader's bound: PumpSwap's `max_quote_amount_in` (buy; an exact-SOL buy reports what it spends here) or `min_quote_amount_out` (sell); `NULL` on the curve; `18446744073709551615` or `0` mean any price |
| `min_token_raw` | the least coin an exact-SOL PumpSwap buy accepts |
| `slippage_bps` | how far the bound sat from the fill, in basis points, 10,000 = any price (`decode::Swap::slippage_bps`) |
| `pool_sol_raw`, `pool_token_raw` | the pool's reserves the event reports (the curve's virtual reserves) |
| `ix_name` | the instruction's name when the event carries it (`buy`, `buy_exact_quote_in`, `sell`, …) |
| `fee_payer` | the transaction's fee payer (may differ from `wallet`: relayers, bots, bundlers) |
| `depth`, `caller` | how deep the venue was invoked (1: a top-level instruction) and the program that invoked it (e.g. Jupiter), `NULL` at the top |
| `window_kind` | the window the row came from |
| `evidence` | the answer's evidence hash |

### `community_wallet_fingerprints` (how each transaction with a swap on the tape was sent; one row per transaction)
| column | meaning |
|---|---|
| `at`, `slot`, `signature`, `mint` | the transaction and the window's coin (unique: `signature, mint, at`: a transaction two coins' windows read has a row for each) |
| `fee_payer`, `signers` | who paid the fee; required signatures |
| `version` | `legacy`, `0` or `1` |
| `cu_limit`, `cu_price_micro` | compute-unit limit and price (micro-lamports a unit) from the compute-budget instructions; a version-1 message's limit from its `transactionConfig` |
| `v1_priority_fee` | a version-1 message's `transactionConfig.priorityFee`, as given |
| `tip_account`, `tip_lamports` | a transfer to one of Jito's eight tip accounts, and the lamports tipped |
| `programs` | top-level programs in order (compute budget left out, runs merged) |
| `alts` | address lookup tables used (an operator creates its own: a shared private table is close to a signature) |
| `opens` | how token accounts were opened: `ata_create`, `ata_idempotent`, `seeded`, `plain` |
| `closes` | token accounts closed |
| `transfers` | SOL transfers out of the senders (the fee payer and the traders), tips included |
| `instructions` | top-level instructions |
| `sol_round` | trailing zero digits of the first swap's `wallet_sol_raw` (0.5 SOL = 8): how round the chosen amount was |
| `evidence` | the answer's evidence hash |

### `community_wallet_destinations` (where SOL went from those transactions; the first hop only)
| column | meaning |
|---|---|
| `at`, `slot`, `signature`, `mint` | the transaction and the window's coin |
| `wallet` | who sent (the fee payer or a trader), or whose token account was closed |
| `dest` | who received |
| `kind` | `sol_out` (a SOL transfer to someone else), `tip` (to a Jito tip account), `rent_return` (a token account closed with its rent sent to someone other than its owner) |
| `lamports` | lamports sent (`NULL` for `rent_return`: the closed account's balance isn't in the instruction) |
| `evidence` | the answer's evidence hash |

Transfers made by the venues themselves, by the token and account programs, and into accounts the transaction opens,
wraps or closes (the sender's own token accounts) are not destinations.

### `community_wallet_coin_days` (continuous aggregate, kept 400 days)
Per UTC day, wallet and coin: `buys`, `sells`, `sol_in_raw`/`sol_out_raw` (sums of `wallet_sol_raw`),
`token_in_raw`/`token_out_raw`, `first_buy_slot`, `last_sell_slot`, `first_at`, `last_at`. Refreshed hourly over the
last 10 days (a window may be read up to 7 days after its graduation, plus a day's bucket).

### `community_wallet_day_seals` (each day's figures as evidence)
| column | meaning |
|---|---|
| `day` | the UTC day |
| `rows`, `swaps` | wallet-coin rows and swaps in it |
| `evidence` | the sealed figures (the same as the aggregate's for that day) and the answers they came from |
| `sealed_at` | when sealed (10 days after the day) |

## Cost at the defaults

At 60,000 credits a day the tape reads about 520,000 transactions a day. A graduate's two windows cost about 395
credits on average (median about 115; 761 graduations a day), so the allowance covers roughly 150 graduates at the
average cost, or most graduates near the median; the order above decides which. Storage at the full allowance, steady
over 60 days: about 28 GB of evidence, about 5 GB of swaps (150 bytes a row compressed) and a few GB of fingerprints
and destinations.

## Not yet

- Targeted reads beyond the windows (items 4–9, `docs/ownership-2.md` §11): longer windows (up to 2 hours) for coins
  that already have a candidate group or pair, and PumpSwap/pump.fun trade histories for candidate wallets, through
  this scan and decoder inside a sub-allowance of these credits (`community.wallets.targeted_credits`), in their own
  tables (`community_forensics_reads`, `community_forensics_trades`, migration 9045). They never change this tape's
  coverage: a coin's tape windows stay what is said above.
- Destinations beyond the first hop are read for candidates only, by `ownership/2`'s money paths
  (`docs/ownership-2.md` §4a: Helius's `getTransfersByAddress`, inside the tape's allowance under its own
  `community.wallets.path_credits`), with a labelled registry of exchange wallets and the deposit-address test (§4b).
  On the tape itself a destination receiving from many unrelated wallets is still a service (an exchange, a terminal's
  fee wallet, a tip account), never evidence that its senders are one owner: use the relayer rule (`ownership/1`: a
  wallet whose latest 1,000 signatures span under an hour acts for many people) and fan-in counts before treating a
  shared `dest`, `fee_payer` or `tip_account` as a link.
- Real time: windows are read minutes after they end.

## For the linking methods

- Entries and exits within Δ slots: `community_wallet_swaps` (`wallet`, `mint`, `slot`, `buy`), only over coins whose
  windows are `complete`; treat other coins as unobserved in the null model.
- Shared operators: `fingerprints.alts` (private lookup tables), `fee_payer` ≠ `wallet`, `tip_account` with identical
  `cu_price_micro`/`cu_limit`/`tip_lamports`, `opens` patterns, `sol_round`, `slippage_bps`; destinations' `rent_return`
  and `sol_out` to the same `dest` (after the service rule).
- Every row cites its answer (`evidence`); `GET /api/evidence/{hash}` serves the raw transactions it came from. Past
  60 days use the aggregate and cite the day's seal.

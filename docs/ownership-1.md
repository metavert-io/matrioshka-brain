# ownership/1: who owns a token

`ownership/1` answers "who really owns this token, and how concentrated is it?" for any SPL token (classic or
Token-2022) at a slot, from Solana data alone. It is a documented, reproducible model (not a trained one): given the
same chain reads, any system following this document gets the same document. The brain builds it in
`crates/service/src/community/ownership/` (`model.rs` is the algorithm, `read.rs` the reads, `labels.rs` the label
registry); the JSON Schema is served at `/api/v1/ownership/schema.json`. On the site it is the "Ownership map".

Rules that hold throughout:

- Facts only. A link is a fact about transactions (who sent whom SOL or the token, who paid a fee, what landed in one
  transaction or slot); it never says who anyone is. No identities, no "scam".
- Every link carries the transactions that show it; every holder list and transaction read is kept as evidence.
- Wallets appear in full only in machine fields (`wallet`, `a`, `b`, `via`, `from`, `payer`, `accounts`): it is all
  public chain data. Every field meant to be read (`words`, `headline`, `notes`) shortens them (`8ESb…vwrr`).
- When a document is sealed (cited by a Proof of Foresight record), it carries no creator address in any form, nor
  what leads straight to it (so the creator's links carry no transactions there; below): the chain itself links each
  coin to its creator.

## 1. Holders

1. Read the mint account: its token program (its owner: Token or Token-2022), `supply` (u64 at byte 36) and
   `decimals` (byte 44). Only an initialized mint is read: 82 bytes (Token), or for Token-2022 82 bytes or longer
   with extensions and byte 165 (the account type) = 1 (mint); byte 45 (`is_initialized`) = 1. A token account or
   multisig, though its program is the same, is not a token.
2. List every token account of the mint at a slot, owner and amount only: `getProgramAccountsV2` (Helius; 1 credit per
   page) on the mint's token program with `memcmp {offset: 0, bytes: <mint>}` and `dataSlice {offset: 32, length: 40}`
   (owner = bytes 0..32, amount = u64 at 32..40 of the slice; Token and Token-2022 accounts share this layout), pages of
   5,000, at most 4 pages. `holders.source = "getProgramAccountsV2"`, `holders.complete = true`. Any RPC's
   `getProgramAccounts` with the same filter gives the same list.
3. When that isn't possible (more than 20,000 accounts, or the method refused): `getTokenLargestAccounts` (the 20
   largest accounts) and their owners (`getMultipleAccounts` with the same 40-byte slice). `holders.complete = false`;
   the supply in accounts not listed is `holders.unlisted`.
4. Zero balances are dropped; accounts are added up per owner (a holder = an owner wallet with its accounts, largest
   first). Holders are sorted by amount (largest first), ties by wallet.
5. The slot is the holder list's `context.slot`; when the answer has no context, the slot read (`getSlot`) right
   after it. A document is never at slot 0.

### Labels (set aside)

The 100 largest owners' own accounts are read (`getMultipleAccounts`, `dataSlice {offset: 0, length: 0}`: the
program that owns each, and whether it is executable). A holder is labelled, in this order:

| kind | rule | source |
|---|---|---|
| `bonding_curve` | the owner is the coin's pump.fun bonding curve (PDA `["bonding-curve", mint]` of `6EF8…F6P`) | derived from the mint |
| `pool` | the owner is the coin's canonical PumpSwap pool (PDA `["pool", 0u16, pool authority, mint, WSOL]` of `pAMM…EXA`) | derived from the mint |
| `burn` | the owner is the incinerator `1nc1nerator11111111111111111111111111111111` or the System Program | no one signs for it |
| `program` | the owner account is executable | it is a program |
| `program` | the owner account belongs to the System Program or doesn't exist, and the owner's address is off the ed25519 curve | no key signs for it: a program's authority or vault |
| (person) | the owner account belongs to the System Program, or doesn't exist (an address on the curve) | a key someone signs with |
| registry kind | the owner account belongs to a registry program (below) | the program's own documentation |
| `program` | the owner account belongs to any other program | that program's id |

Registry: pump.fun (`bonding_curve`), PumpSwap, Raydium AMM v4 / CPMM / CLMM, Meteora DLMM / DAMM v1 / DAMM v2, Orca
Whirlpool (`pool`), Raydium LaunchLab and Meteora's dynamic bonding curve (`bonding_curve`), Jupiter Lock, Streamflow
vesting and Streamflow stake pools (`locker`). Ids in `labels.rs`.

When the 100 largest owners' accounts can't be read, no document is made (pools would count as people). Owners past
the 100 largest aren't read: only the address rule (burn, off the curve) labels them, and the rest count as people;
the document says how many and their share (a note, and `measures.coverage.unclassified_pct`).

Labelled holders are listed (with `label {name, source}`) but set aside: `set_aside.pct` of the supply, by kind. What
people hold is `held = supply − set aside`.

## 2. Tracing

The largest person holders are traced, up to `depth` (default 20) and within a read budget per document; of a run of
identical balances (a split, below) at most 3 are traced (their balances join them already). For each traced holder:

- **How it got the token** (`acquired`): the signatures of its largest token account (`getSignaturesForAddress`,
  limit 1,000); with fewer than 1,000 (else `busy`), the oldest successful one is read (`getTransaction`,
  `maxSupportedTransactionVersion: 1`). The token's balance change per owner in it (pre/post token balances) gives
  `how`: `buy` when a pool, curve, labelled holder or any address off the ed25519 curve (a program's) lost tokens;
  `transfer` when another wallet lost tokens (`from` = the one that lost most); `other` otherwise. `payer` is the
  transaction's first signer.
- **Its first SOL** (`funding`): its wallet's signatures (limit 1,000; `busy` at 1,000); the oldest successful
  transaction; the funder is the account that lost the most lamports in it, other than the holder (`none` when it
  gained no SOL, or when the funder is off the curve). A transaction that doesn't read (the node answers `null` for
  it, or it doesn't decode) is `unread`, never `none`. A wallet's funding never changes: the brain keeps it per wallet
  (`community_ownership_funders`) and reads it once.
- **Shared transactions**: signatures that appear in two or more traced holders' token-account lists, most holders
  first (`trace.shared`, with each owner's balance change and whether a set-aside holder lost tokens in it, `bought`).
  One already read as a traced holder's first transaction is used as read; of the others, at most 8 are read.
- **Third wallets**: a funder, sender or fee payer (not a holder or the creator) that would join two or more traced
  holders is checked (at most 6 a document; their reads are kept back before the shared transactions are read): when
  its latest 1,000 signatures span less than an hour, it acts for many people (a relayer paying fees, an exchange) and
  no link goes through it (`services`, with the span and the evidence). A refresh keeps the earlier map's.

States: `known`, `busy` (too much history to reach the first), `none`, `unread` (the read failed, or the budget ran
out: `trace.budget_stopped`). The signature list that decides `busy` or `none`, and each third wallet's, is kept as
evidence; one that only found a transaction read isn't (the transaction is).

The creator is the one the brain recorded from PumpSwap's `CreatePoolEvent.coin_creator` at graduation, else the
bonding curve's creator field (bytes 49..81). It is a **launch service** when the brain saw it create 20 coins or more.

## 3. Links

Nodes are the person holders and the creator (a node even when it holds nothing). Each link is `{a, b, type,
strength, via?, how?, txs, words}`:

| type | certain | likely |
|---|---|---|
| `common_funder` | b's first SOL came from holder a | a's and b's first SOL came from the same third wallet `via`, within 72 hours of the first of them |
| `token_transfer` | b got the token from holder a (its first transaction), or a shared transaction moved it from a to b | a and b both got it first from the same third wallet `via` |
| `fee_payer` | holder a paid the fee of b's transaction with the token | the same third wallet `via` paid for both |
| `bundle` | a and b got the token in one transaction | a and b bought (`how = buy`) in the same slot in different transactions, at most 10 traced holders buying in that slot |
| `split` | — | a and b are in a run of 10 or more balances within 0.1% of each other whose total is at least 1% of the supply (or the 20-largest list is full of them) |
| `creator` | any of the certain links above with the creator as one end | the same when the creator is a launch service; the creator buying in the same slot as a holder, in another transaction (`how` = `same_slot`) |

In a `creator` link the creator is always `a`, and `how` says which way it went: `funded`, `sent`, `paid`, `same_tx`
(the creator to `b`, or in one transaction with it); `funded_by`, `sent_by`, `paid_by` (`b` to the creator);
`same_slot` (likely).

A group of holders sharing a third wallet (or a slot, or a split run) is joined as a star: each member to the group's
first (in wallet order, or the creator first), the fewest links that join them all. Links are merged per pair, type
and `via` (the strongest kept, transactions joined, at most 5), and sorted by type, then pair. No link goes through a
wallet in `services`.

## 4. Entities

Union-find over the nodes: the **strict** view joins by certain links only; the **likely** view by all links. An
entity is a component with at least one person holder: its holders (largest first; at most 200 listed, `size` counts
all), `amount`, `pct` (of the supply), `creator` (the creator's node is in it), the link types inside it. Entities are
ranked by amount (ties by their largest wallet): `E1`, `E2`, …

When the holders came from the 20-largest list and a split run fills it, `live::split_supply`'s estimate stands for
the copies not listed: the entity holding the run gets `estimated_pct` (about how much of the supply the copies hold
in all), and words say "about". The likely view is then ranked again with the estimate counted (by the larger of what
is listed and what is estimated), so the largest entity is first.

## 5. Measures

Over the person holders (`wallets`) and over each view's entities, side by side. With S = supply, held = S − set
aside, x the holdings listed (largest first):

- `top1_pct`, `top5_pct`, `top10_pct`: the largest 1, 5, 10 as percent of S.
- `nakamoto`: the fewest whose total exceeds held / 2; `null` (with `nakamoto_at_least` = count + 1) when the listed ones
  don't.
- `effective_holders`: 1 / Σ (x / held)²; holdings not listed count as spread out (so it is an upper bound when the
  list isn't complete).
- `gini`: the Gini coefficient of x (0 equal; near 1, one holds all).
- `gap`: the largest wallet's pct, the largest likely entity's pct (its `estimated_pct` when there is one), and the
  difference in points.
- `coverage`: `listed_pct` (person holdings listed / held), `traced_pct` (traced holdings / held), `set_aside_pct`,
  `held_pct` and `unclassified_pct` (person holdings past the 100 classified, of S).

All percents are rounded to two decimals; Gini to three.

## 6. Snapshots and changes

`stage`: `graduation` (holders and labels, no tracing), `15m` (traced to depth 20), `1h` and `6h` (refreshes: the
holders read again, the 15-minute map's traces, shared transactions and third wallets reused, at most 3 new large
holders traced; without a 15-minute map, traced as it would have been), or `demand`. A graduate's snapshots carry
`changes` since the one before: each of the earlier map's 10 largest likely entities followed by its wallets into
every holder's balance in the later read (a wallet missing from them holds nothing; when not every account was
listed, or the entity's wallet list was cut at 200, it isn't known), `sold` when it holds at least 10% fewer tokens
and that is at least 0.1% of the supply ("sold or sent elsewhere": a balance can't tell), whether a split appeared,
and the largest entity's share before and after.

## 7. The document

`format` `ownership/1`, `mint`, `token_program`, `decimals`, `supply` (raw, string), `slot`, `at`, `stage`, `depth`,
`pool` and `bonding_curve` (when they exist), `holders {source, complete, accounts, wallets, persons, classified, list,
rest, unlisted}` (the list: the 100 largest and every traced holder, each with `rank, wallet, accounts, amount, pct,
kind, label?, role?, traced, funding?, acquired?`), `set_aside`, `creator`, `services`, `links`, `entities {strict,
likely}`, `measures`, `trace {depth, traced, funders_known, acquisitions_known, shared_read, budget_stopped, shared}`,
`changes?`, `reads {calls, credits, by_method, budget, evidence}` (evidence: the stored answers' hashes and what each
shows, those an earlier map read for its reused traces included), `words {headline, notes}`, `params` (every constant
above). Answers from the API add `stored` (when and how it was built), `check` (the coin check's rule: whether the
largest likely entity holds `community.ownership.entity_check_pct` (30) percent or more; an automated check, not a
safety rating) and `sources`. The coin check itself counts that rule only from a map built within
`community.ownership.check_max_age_h` (6) hours of its own read, or after it; an older map is shown with its stage and
age and leaves the verdict alone.

### Sealed form

A sealed copy carries no creator address in any form, nor what leads straight to it: it replaces the creator's
address by `creator` (a role, not a key) wherever it appears, in values and object keys, whole or inside longer text;
drops the shortened address from words; sets `creator.wallet` to null; empties the creator holder's `accounts` (its
token accounts, made from its key) and keeps only the `state` of its `funding` and `acquired` (no transactions or
wallets); and empties the `txs` of every link with the creator at either end (`hooks::sealed`). The chain itself links
each coin to its creator.

## 8. Asking for one

- `GET /api/v1/ownership/{mint}?at=&depth=&view=`: public for one token at the public depth (20); deeper (to 50) with a
  developer key. `at`: a stage, a slot (the latest stored at or before it), or latest. A map is reused for 10 minutes
  (per token, slot band of 750 slots and depth); a new one answers `202 {state: "building", retry_after}` while it is
  built. Without a key: 3 new maps per address in 10 minutes and the site's daily count
  (`community.ownership.demand_per_day`); a key (a developer, partner or agent key): its own daily count
  (`per_key_per_day`). An asker is counted only for a build that starts. Visitors' answers are
  `Cache-Control: public`; keyed ones (and bulk) `private`; all `Vary: Authorization`.
- `GET /api/v1/ownership?mints=` (1–20, stored maps; a key), `GET /api/v1/ownership/schema.json`.
- MCP tool `ownership`, the feed's `ownership` events, Ask's `ownership` lookup, `mb ownership <mint>`.
- Every read counts in the chain watch's daily credits and the map's own (`community.ownership.daily_credits`).

## 9. Versioning

A change to any rule or constant that changes a document for the same reads is a new version (`ownership/2`). Adding
a field that changes nothing else is not.

<p align="center"><img src="web/public/mark.svg" width="96" alt="" /></p>

# Matrioshka-brain

A two-speed brain for Solana markets that AI agents operate. **System 1** perceives, decides and acts in microseconds: a deterministic decision engine fed straight from Solana. **System 2** discovers, researches and learns: it chooses which pools to watch from CoinGecko's on-chain data, screens them, keeps evidence for every number, replays history and trains models. Agents such as Claude Code work it over MCP: they take items from its agenda, write memos that cite stored evidence, and propose paper policies that the brain checks, replays and loads into System 1.

https://github.com/user-attachments/assets/ed521dff-967d-4d54-8747-2881ba663b67

A Matrioshka brain is a star-sized computer: nested shells around a sun, each running on the heat of the one inside. Here the sun is Solana's live market. The inner shell is the fast engine, the middle shell is what is known now (with evidence), and the outer shell is slow research and learning.

**Live:** https://matrioshka.metavert.io

## What it does

- **Watches the market.** It picks which pools to follow, screens them, and shows every coin that graduates from pump.fun with its first checks seconds later.
- **Wallet Forensics.** A bubble map of a coin's early buyers: who funded or paid whom, and which wallets trade alike. A whole-life report answers five questions about a coin, from circular trading to whether its pool can be emptied. Every finding lists the transactions behind it and what else could explain it. The rules are in [docs/ownership-2.md](docs/ownership-2.md) and [docs/forensics-validation.md](docs/forensics-validation.md).
- **Ownership maps.** Who really holds a token, from Solana's own records: [docs/ownership-1.md](docs/ownership-1.md).
- **Narratives.** What coins are about, how many people take part, and which trends outside crypto came first.
- **Ask the Brain.** Questions in plain words, answered from the brain's own data with its sources.
- **Tests ideas on paper.** Strategies, policies and trained models run on live data with pessimistic fills, and are measured before anything else happens.
- **Proof of Foresight.** What the brain records can be committed to Solana before the outcome is known, and checked by anyone.

There are two ways to run it. **Your own copy** has no token and no sign-in: everything is open to you, on your computer. **A community's** brain has a token: its holders sign in with their wallets, stake, vote on what it researches and ask it questions. One setting, `MB_COMMUNITY_MINT`, makes the difference.

## Run your own copy (Docker Compose)

Needs Docker with Compose and BuildKit (Docker Desktop has both; elsewhere, the `docker-compose` and `docker-buildx` plugins).

```bash
git clone https://github.com/metavert-io/matrioshka-brain && cd matrioshka-brain
cp .env.example .env      # add the keys you have; none is needed to start
docker compose up --build
```

It starts with no keys at all, and says what each missing one would turn on:

| Key | Turns on |
|---|---|
| `COINGECKO_API_KEY` | Market data: which coins and pools to follow, prices, trades, candles. Nearly everything starts here. The brain calls CoinGecko's Pro API, so the key must be from a paid plan ([plans](https://www.coingecko.com/en/api/pricing)) |
| `HELIUS_API_KEY` | Reading Solana itself: live pool reserves, graduations, coin checks, Wallet Forensics, ownership maps ([Helius](https://dashboard.helius.dev)) |
| `ANTHROPIC_API_KEY` | What a model writes: Ask the Brain, the built-in chat, research memos |

The database's password and the owner's token are made up on the first start and kept in the Docker volume `mb-secrets` (never in the log). On this computer you don't need either. If you started an earlier version with an `MB_DB_PASSWORD` of your own, leave it in `.env`: `git pull` and `docker compose up --build` upgrade it in place.

**Who may use it.** Opened at `localhost` or `127.0.0.1`, you are its owner: Ask, Wallet Forensics, the strategy lab, watchlists and developer keys all work with no login, limited only by the daily budgets you set. Published under any other name, visitors can read it, and whatever spends your keys or changes something needs the owner's token (`docker compose exec app cat /secrets/owner_token`, entered on the Live page). `MB_OPEN=1` opens it to everyone who can reach it; `MB_OPEN=0` always asks for the token. Live trading, approvals, policies and settings ask for the owner's token in every case.

The first build compiles the Rust workspace: about half an hour (27 minutes on 8 cores in our check); later builds reuse its cache. Then open **http://127.0.0.1:4361**. The System view shows the feeds filling in: the universe is chosen within a minute or two, bars and trades follow. The database and the app's data live in Docker volumes (`mb-db`, `mb-data`), and everything is published on 127.0.0.1 only.

Without `HELIUS_API_KEY`, everything from CoinGecko works, and the parts that read Solana are off and say so: the System view's Solana feeds read "needs a Solana RPC key", `/api/status` lists what is off under `limits`, and the screen marks the LP check "not checked" instead of failing pools silently.

The command line is inside the container:

```bash
docker compose exec app mb status            # feeds, engine, recorder, budget
docker compose exec app mb universe --tier hot
docker compose exec app mb keys create claude --scope propose   # an agent key (shown once)
```

`docker compose down` stops it; `docker compose down -v` also deletes its data.

## Run a community's brain

Set the token in `.env` (or your host's settings), and the site's name:

```bash
MB_COMMUNITY_MINT=<the token's mint>
MB_COMMUNITY_SYMBOL=ACORN            # how the site writes it
MB_COMMUNITY_NAME=Acorn
MB_COMMUNITY_POOLS=7:<pool>,30:<pool>,90:<pool>   # Streamflow staking pools, by days
MB_COMMUNITY_TREASURY=<a wallet>     # published; its stakes never count
MB_COMMUNITY_DOMAIN=brain.example.com
```

Holders then sign in with their wallets, and each feature's minimum is an owner setting (`mb settings`). A badge for early holders appears only when it is configured too (`MB_COMMUNITY_BADGE_*` in `.env.example`: its mint, name, picture, price and supply).

**More than one name.** `MB_COMMUNITY_ALIASES=old.example.com` makes the site work under other names as well: pages, the API, MCP, streams and signing in. With `MB_COMMUNITY_REDIRECT=temporary` (or `permanent`) a page opened under one of them moves to the same page on the main name; the API, MCP and files keep answering where they are asked, so old links and scripts go on working.

The live site at https://matrioshka.metavert.io is one of these.

## Use it from Claude Code

The brain speaks MCP over streamable HTTP at `/mcp`, with four tools: `status`, `find`, `describe` and `run`. Without a key an agent can read; a key adds a scope: `read`, `memo` (claim agenda items, write memos) or `propose` (propose paper policies, import models). Make one with `mb keys create <name> --scope propose`, then:

```bash
export MB_AGENT_TOKEN=mba_…   # the token mb printed
claude mcp add --transport http matrioshka http://127.0.0.1:4361/mcp \
  --header "Authorization: Bearer $MB_AGENT_TOKEN"
```

or in a project's `.mcp.json`:

```json
{
  "mcpServers": {
    "matrioshka": {
      "type": "http",
      "url": "http://127.0.0.1:4361/mcp",
      "headers": { "Authorization": "Bearer ${MB_AGENT_TOKEN}" }
    }
  }
}
```

Then ask Claude to "check the brain's status and work the top agenda item". The server's instructions tell an agent the loop: `status`, `find` the agenda, `describe` an item and its pool, `run agenda.claim`, write a memo whose every number cites stored evidence (`run memo.submit`), and propose a policy (`run policy.propose`). The brain adds expiry and invalidations, checks the owner's mandate, replays the policy over recorded history and loads it on paper if it passes. Everything an agent writes records its key's name. The same actions are on the HTTP API (`/api/agent/*`) and in `mb`, with `--json` everywhere.

**Models.** Train a model with `make train` (the trainer in `trainer/`), and stage it for agents with `make train STAGE=1` or `mb model stage <folder>`. An agent with no shell then lists it with `run model.staged`, imports it by hash with `run model.import`, and enters it in the paper tournament with `run model.enter`. The import is refused unless the model was trained against this brain's features and every test vector reproduces.

**What waits for the owner.** Four actions never happen on an agent's word alone:
- loading a live policy (the calibration trades);
- promoting a model;
- turning the kill switch off;
- changing the mandate.

An agent with the `propose` scope that asks for one gets `awaiting_approval` and an id. The owner approves or declines in the Agenda view, with `mb approvals`, or over MCP with the owner key. On approval the brain checks the request again against the state at that moment, and only then acts.

**Built-in chat.** The owner can also talk to the brain in the web app (`#/chat`, needs `ANTHROPIC_API_KEY`). It's Claude with the same four tools at a scope you pick per conversation, and every tool call is shown inline. Spend is capped per day by the setting `chat.daily_usd`.

**Evals.** `evals/` runs Claude Code sessions sealed to the brain's MCP server (no shell, no files) through fourteen tasks. The tasks cover the whole research loop and the refusals: a false memo, a policy over the mandate, an owner-only setting, another agent's lease, and the four actions above. Each is judged from the brain's own records, not from the agent's report. See `evals/README.md`.

## How CoinGecko's API is used

CoinGecko is the brain's map of the market: which pools exist, which matter, what they trade at, and who holds them.

| Use | Endpoints |
|---|---|
| Choosing the universe (every 30 min) | `/onchain/pools/megafilter` (Solana, by 24-hour volume; established pools by age and reserve), `/onchain/networks/solana/trending_pools` (1 h and 24 h), `/onchain/networks/solana/new_pools` |
| The new-pool scout (every few minutes) | `/onchain/networks/solana/new_pools`; tradeable pools become screening candidates |
| Sweeping every tracked pool (every 5 min) | `/onchain/networks/solana/pools/multi/{addresses}` (50 pools a call), `/simple/price` (SOL in USD) |
| Screening and token facts | `/onchain/networks/solana/tokens/{mint}/info` (authorities, GT score), `.../top_holders`, `.../holders_chart`, `.../top_traders` |
| Every pool of a tracked token (venues) | `/onchain/networks/solana/tokens/{mint}/pools`, `/onchain/networks/solana/tokens/multi/{mints}`, `/onchain/networks/solana/dexes` |
| Bars and trades | `/onchain/networks/solana/pools/{pool}/ohlcv/minute` and `/hour`, `.../trades`, and `.../trades/range` paged back in time for history |
| Live trades | WebSocket `OnchainTrade`, following the hot pools and the pools apps are watching, capped by its own daily credit share |
| Budget | `/key` (real usage, reconciled every 10 minutes) |

Every call goes through a credit governor with priorities, a per-minute rate and a daily budget (`MB_CG_DAILY_CREDITS`, `MB_CG_RPM`). Every response is stored once, byte for byte, under its blake3 hash, and every event points to the response it came from, so any number in the app, a memo or a backtest traces back to what CoinGecko said and when. The web app credits CoinGecko beside every panel that uses its data. `mb probe` checks every endpoint the program uses and records status, latency, history depth and credit cost.

## How Solana is used

- **Live state.** Through Helius on mainnet, the brain decodes PumpSwap pool accounts to find each pool's two token vaults and subscribes to them (`accountSubscribe`); every balance change becomes a reserves event with the pool's spot price. System 1 runs its own vault feed for the hot pools, so it hears the chain without going through the brain. The brain also samples slot, throughput and priority fees.
- **Screening.** Before an agent spends attention on a pool, the brain reads the pool's LP mint supply (`getTokenSupply`: is the liquidity burned?) and the token's mint (`getAccountInfo`: transfer hooks, freeze, non-transferable), and stores both responses as evidence.
- **Execution, rehearsed.** Shadow mode builds a paper trade's real transaction (PumpSwap swap, wrapped SOL, compute budget) and simulates it on mainnet without signing or sending, then compares the chain's result with the paper fill. Paper fills pay what a live trade would: pool fees, base and priority fees, tips and token-account rent.
- **Limits on chain.** The owner's mandate lives in a Swig smart wallet: the brain's session key holds a role with a SOL limit per window and a list of tokens it may sell. The owner signs every change in the browser with their own wallet (Phantom, Backpack, Solflare); the brain never sees that key.
- **Proof of foresight.** Every record the brain keeps (each decision the engine journals, policy versions, models, research memos, proposals) goes into a Merkle tree every ten minutes, and the tree's root goes on Solana in one Memo transaction signed by a key of its own. Anyone can check that a record existed, unchanged, before its outcome was known: `mb verify <record>`, `GET /api/proofs/<record>`, or `scripts/verify_anchor.py` against any public RPC. Off unless `MB_ANCHOR=1`.
- **A twin for tests.** PumpSwap and Swig run in LiteSVM on accounts copied from mainnet, and in Surfpool with a fault-injecting RPC proxy, so swap math, transaction building and the signer's checks are tested against the real programs.

## How it fits together

```
 CoinGecko REST ─┐                                    ┌─► event log (hourly segments, available_at order)
 CoinGecko WS ───┤                                    ├─► TimescaleDB (trades, bars, reserves, claims, memos)
 Solana RPC ─────┼─► mb-brain (System 2) ─► recorder ─┼─► mb-engine (System 1) ─► journal ─► paper / live fills
 Solana WS ──────┘   universe, screen, agenda,        └─► API + MCP ─► web app, mb, agents, apps
                     evidence store, replay, models
```

| Process | Role |
|---|---|
| `mb-brain` | System 2: feeds, universe, screening, agenda, credit governor, recorder, evidence store, features, replay, model registry, the paper tournament, the HTTP/WebSocket API, MCP and the web app |
| `mb-engine` | System 1: frames from a Unix socket into lock-free rings; one decision thread runs every policy's rules or model, the risk checks and the fills, and writes a crash-safe journal. The CI gate holds event → decision under 50 µs at p99 |
| `mb-signer` | The session key in its own process; signs only what the mandate allows. Off unless a key is set |
| `mb` | The command line for all of it, with `--json` on every command |

Every observation carries when it happened and when the brain could first have known it, so replays and backtests never see the future. The decision core is deterministic: `mb sim verify` replays the journal and reproduces every live decision exactly. Features (30 per pool, every 10 seconds) are one piece of code used live, in replay and in exports (`mb dataset export` → Parquet), and `make train` trains a LightGBM model the engine can run. Apps can build on the read API under `/api/v1` (universe, bars, trades, holders, features, a live stream); [Murmuration](https://murmuration.metavert.io) is built on it.

The Rust workspace is in `crates/`, the web app (React, TypeScript, Tailwind) in `web/`, the trainer (Python) in `trainer/`. `CLAUDE.md` maps every crate.

## Safety

- **Paper by default.** Every policy an agent proposes runs on paper: real market data, simulated fills with pessimistic landing and full costs. Results say "paper" wherever they're shown, in SOL and USDC.
- **Live trading is gated.** It is off unless the engine runs with `MB_LIVE=1` and a signer key is set (Docker Compose never sets one). A live policy can only load through calibration trades (`mb calibrate live`), and only when every gate passes: the live executor healthy, shadow mode simulating at least 20 trades a day with at least 90% success, a devnet run recorded, and a sell limit in the mandate for every token the calibration trades. Each live policy runs beside an identical paper twin, and the calibration ledger compares them trade by trade.
- **Limits twice.** The Swig wallet enforces the SOL limit on chain; `mb-signer` checks every transaction locally first and refuses any program, destination or amount outside the mandate, and anything it can't decode. Every request and verdict is journaled.
- **Screens before attention.** Pools whose liquidity can be withdrawn, whose mint or freeze authority is live, whose token can't be sold, or whose holders are too concentrated never reach the agenda.
- **Approvals.** Agents can ask for a live policy, a promotion, the kill switch off or a mandate change, but only the owner can grant one, and the brain re-checks the request when it's approved.
- **Stops.** `mb kill on` stops new entries at once (`--flatten` exits open positions); the engine's daily loss, exposure and open-position limits refuse new entries on their own.

## Costs

What running it costs each month, by plan rather than price (check each provider's current pricing):
- **CoinGecko:** a paid plan with the on-chain endpoints and the WebSocket stream. The brain spends within a daily credit budget (8,000 by default; `MB_CG_DAILY_CREDITS`), and the stream's share is capped separately.
- **Helius (optional):** an RPC plan for the account streams, RPC reads and simulations, each budgeted daily; the System view has a usage panel.
- **Jupiter:** quotes for the SOL↔USDC hop on the free keyless tier.
- **Hosting:** the demo runs as one container on a Fly.io machine with a 100 GB volume (`fly.toml.example` is a starting point). Locally, Docker on any recent laptop.
- **Anthropic:** only if you run agents against it (billed by your own plan).

**SOL or USDC.** Results are judged in the owner's accounting currency. In SOL mode profits are counted in SOL, so their dollar value moves with SOL's price. USDC mode converts each entry and exit through a Jupiter hop in the same transaction, which removes that exposure and pays the hops instead. Every view shows both.

## Tests

```bash
cargo test --workspace          # unit, golden wire-format, determinism, look-ahead, LiteSVM venue tests
MB_TEST_DATABASE_URL=postgres://… cargo test --workspace   # plus the database tests, on a disposable TimescaleDB
cargo clippy --workspace --all-targets -- -D warnings
(cd web && npm ci && npm run lint && npm test && npm run build)
(cd trainer && make test check-fixture)   # the trainer: pytest, and the fixture's artifact hash
MB_SMOKE_DATABASE_URL=postgres://… bash scripts/smoke.sh   # engine + brain against fake CoinGecko and Solana for a minute
bash scripts/judge-check.sh     # this README's quick start: fresh clone, docker compose up, API and MCP checks, teardown
```

Code that talks to CoinGecko or Solana is tested against local fakes (`crates/fakes`), with no keys and no credits. CI also runs a latency gate on the decision path and a benchmark gate that fails a change on a slowdown over 20%.

## Running from source

Needs Rust (stable), Docker (for TimescaleDB) and Node 22. With `.env` filled in as above:

```bash
(cd web && npm ci && npm run build)
bash scripts/dev.sh             # TimescaleDB on 127.0.0.1:5440, then the engine and the brain on 127.0.0.1:4361
```

## License

MIT © Metavert LLC. Market data from [CoinGecko](https://www.coingecko.com/en/api).

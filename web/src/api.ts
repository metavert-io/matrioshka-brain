// Read-only client for the brain's API (served under /api).
import { mergeApprovals, type Approval, type ApprovalList } from './approvals'
import type { Anchors, ProofView } from './proofs'
import type { CalibrationLedger, Gates, LiveExecStats, MandateView, SentResponse, ShadowReport, TxRequest, TxResponse } from './live'

export type FeedState = {
  state: string
  detail: string
  events: number
  age_s: number | null
  last_event_at: number | null
  stale: boolean
  stale_after_s: number
}

export type Percentiles = { count: number; p50: number; p95: number; p99: number; p999: number; max: number }

export type Status = {
  now: number
  contract: number
  feeds: Record<string, FeedState>
  engine: {
    connected: boolean
    sent: number
    dropped: number
    queue_len: number
    queue_capacity: number
    stats: null | {
      uptime_s: number
      events: number
      instruments: number
      live_instruments: number
      stale_instruments: number
      queue_high_water: number
      latency_us: Percentiles
      latency_stream_us: Percentiles
      apply_ns: Percentiles
      /** The live executor (Phase 6); absent from older engines. */
      live?: LiveExecStats
    }
  }
  recorder: { events: number; last_seq: number; db_rows: number; db_errors: number; db_queue: number; by_kind: Record<string, number> }
  governor: {
    daily_budget: number
    spent_today: number
    spent_today_ws: number
    calls_last_minute: number
    rpm_limit: number
    denied_today: number
    monthly_limit: number | null
    monthly_used: number | null
    monthly_remaining: number | null
    month_end_forecast: number | null
    monthly_checked_at: string | null
  }
  universe: { tracked: number; hot: number; warm?: number; refreshed_at?: number | null }
  helius_calls_today: number
  helius?: ProviderUsage | null
}

export type ProductTotal = { product: string; calls: number; messages: number; bytes: number; credits: number }

/** This brain's own use of a metered provider (Helius), at the provider's
 * published rates. The account may serve other apps; each reports its own. */
export type ProviderUsage = {
  plan: string
  plan_credits_month: number
  brain: {
    enabled: boolean
    measured_since: number | null
    today: ProductTotal[]
    last_24h: ProductTotal[]
    last_24h_credits: number
    window_s: number
    month_to_date_credits: number
    projected_month: number | null
  }
  checked_at: number
}

export type Series = { key: string; points: [number, number][] }
export type LatencySeries = { source: string; points: [number, number, number, number][] }

export type Evidence = {
  hash_hex: string
  source: string
  endpoint: string
  status: number
  fetched_at: string
  latency_ms: number | null
  bytes: number
  stored_bytes: number
  items: number
}

async function get<T>(path: string): Promise<T> {
  const r = await fetch(`/api${path}`)
  if (!r.ok) throw new Error(`${path}: HTTP ${r.status}`)
  return r.json() as Promise<T>
}

export const api = {
  status: () => get<Status>('/status'),
  telemetry: (keys: string[], hours: number, bucket: number) =>
    get<{ series: Series[] }>(`/telemetry?keys=${encodeURIComponent(keys.join(','))}&hours=${hours}&bucket=${bucket}`),
  latency: (hours: number, bucket: number) => get<{ series: LatencySeries[] }>(`/latency?hours=${hours}&bucket=${bucket}`),
  evidence: (limit: number) => get<{ evidence: Evidence[] }>(`/evidence?limit=${limit}`),
}

// Client data API (/api/v1).

export type TokenRef = { mint: string; symbol: string | null; name: string | null; image_url: string | null; decimals: number | null }

/** CoinGecko's pool figures. Prices and changes are the base token's;
 * `quote_price_usd` is the quote token's price. */
export type PoolStats = {
  at: string
  price_usd: number | null
  quote_price_usd: number | null
  fdv_usd: number | null
  market_cap_usd: number | null
  reserve_usd: number | null
  change_m5: number | null
  change_h1: number | null
  change_h24: number | null
  volume_h24_usd: number | null
  buys_h24: number | null
  sells_h24: number | null
  buyers_h24: number | null
  sellers_h24: number | null
  evidence: string | null
}

export type UniversePool = {
  address: string
  instrument_id: number
  dex: string | null
  name: string | null
  tier: 'hot' | 'warm' | 'cold'
  tier_reason: string | null
  sources: string[]
  created_at: string | null
  base: TokenRef
  quote: TokenRef
  token_side: 'base' | 'quote' | 'none'
  volume_h24_usd: number | null
  stats: PoolStats | null
}

/** [unix seconds, open, high, low, close, volume USD] */
export type BarRow = [number, number, number, number, number, number]

export type TradeRow = {
  id: string
  tx: string
  at: number
  available_at: number
  side: 'buy' | 'sell'
  base_amount: number | null
  quote_amount: number | null
  price_usd: number | null
  volume_usd: number | null
  trader: string | null
  source: string
  evidence: string | null
}

export type Holder = { address: string; pct: number | null; amount: number | null; label: string | null }

export type HolderInfo = {
  info: null | {
    at: string
    holders: number | null
    top10_pct: number | null
    gt_score: number | null
    mint_authority: boolean | null
    freeze_authority: boolean | null
    evidence: string | null
  }
  top: null | { at: string; holders: Holder[]; top10_pct_from_list: number | null; supply: number | null; evidence: string | null }
  history: null | { at: string; points: [number, number][]; evidence: string | null }
}

/** `at` in microseconds. */
export type FeatureVector = { at: number; registry: string; values: Record<string, number | null> }
export type FeatureDef = { name: string; version: number; unit: string; window_s: number; about: string }

/** The token a pool trades (not SOL or a stablecoin). */
export function traded(p: UniversePool) {
  return p.token_side === 'quote' ? p.quote : p.base
}

/** The USD price of the token `traded()` names. */
export function tradedPrice(p: UniversePool): number | null | undefined {
  return p.token_side === 'quote' ? p.stats?.quote_price_usd : p.stats?.price_usd
}

/** CoinGecko's price changes measure the base token, so they describe the
 * traded token only when it is the base. */
export function tradedChange(p: UniversePool, k: 'change_h1' | 'change_h24'): number | null | undefined {
  return p.token_side === 'quote' ? null : p.stats?.[k]
}

export const v1 = {
  universe: () => get<{ pools: UniversePool[] }>('/v1/universe'),
  bars: (pool: string, tf: '1m' | '5m' | '1h', fromS: number) => get<{ bars: Record<string, BarRow[]> }>(`/v1/pools/${pool}/bars?tf=${tf}&from=${fromS}`),
  trades: (pool: string, limit: number) => get<{ trades: Record<string, TradeRow[]> }>(`/v1/pools/${pool}/trades?limit=${limit}`),
  holders: (pool: string) => get<{ pools: Record<string, { mint: string; holders: HolderInfo | null }> }>(`/v1/holders?pools=${pool}`),
  features: (pool: string) => get<{ pool: string; vector: FeatureVector }>(`/v1/pools/${pool}/features`),
  featureSeries: (pool: string, fromS: number) =>
    get<{ columns: string[]; rows: (number | null)[][]; step_s: number }>(`/v1/pools/${pool}/features/series?from=${fromS}`),
  registry: () => get<{ features: FeatureDef[] }>('/v1/features/registry'),
}

// Paper trading: the engine's policies, decisions and latency.

export type FeedStats = {
  state: string
  detail: string
  accounts: number
  events: number
  forwarded: number
  forward_dropped: number
  credits_today: number
  daily_credits: number
  /** µs since the epoch, while paused for the daily budget. */
  paused_until: number | null
}

export type EngineExec = {
  decide_ns: Percentiles
  chain_to_receipt_us: Percentiles
  receipt_to_decision_us: Percentiles
  apply_ns: Percentiles
  latency_stream_us: Percentiles
  feed: FeedStats
  policies_active: number
  open_positions: number
  kill_engaged: boolean
  journal_seq: number
  journal_durable_seq: number
  /** Feed ring push → the decision thread starting on it (includes waking a parked thread). */
  wake_us?: Percentiles
  /** Dry runs of the decision path while idle, in the current minute. */
  warm?: { on: boolean; runs: number; us: number }
}

export type Intent = {
  id: number
  policy: string
  instrument: number
  side: 'buy' | 'sell'
  position: number
  amount_in: number
  expected_out: number
  expected_price: number
  reason: string
  slot: number
  inputs: [string, number][]
}

export type Fill = {
  intent: number
  ok: boolean
  failure: string
  filled_at: number
  amount_in: number
  amount_out: number
  fees_quote: number
  price: number | null
  expected_price: number
  slippage_bps: number | null
  latency_us: number
}

export type Outcome = {
  position: number
  policy: string
  /** The pool it was opened in. */
  instrument: number
  /** The token (base58); absent before contract 5. */
  asset?: string
  /** The pool it was closed in; absent before contract 5 (the same pool). */
  exit_instrument?: number
  /** Network costs over the position's life, lamports; in pnl_quote. */
  network_quote?: number
  /** The currency it was judged in; absent before contract 5 (SOL). */
  currency?: 'sol' | 'usdc'
  /** USDC through the hop legs, micro-USDC (USDC mode). */
  usdc_in?: number
  usdc_out?: number
  /** Net P&L in USDC mode, micro-USDC. */
  pnl_usdc?: number
  /** SOL's USD price when it opened and closed (null if unknown). */
  sol_usd_open?: number | null
  sol_usd_close?: number | null
  opened_at: number
  closed_at: number
  quote_in: number
  quote_out: number
  pnl_quote: number
  pnl_pct: number
  exit_reason: string
}

export type JournalEntry = {
  seq: number
  kind: string
  at: string
  policy: string | null
  instrument: number | null
  record: Record<string, unknown>
}

export type Execution = {
  mode: 'paper'
  engine_connected: boolean
  engine: EngineExec | null
  positions: { intent: Intent; fill: Fill }[]
  fills: { seq: number; at: string; policy: string | null; instrument: number | null; record: Fill; intent: Intent | null }[]
  outcomes: (JournalEntry & { record: Outcome })[]
  refusals_24h: { check: string; count: number }[]
  pnl: { today_sol: number; trades_today: number; wins_today: number; all_sol: number; trades_all: number; wins_all: number }
  journal: JournalEntry[]
}

export type PolicyRow = {
  name: string
  version: number
  hash: string
  loaded_at: string
  policy: { description?: string; entry?: string; size?: { quote_per_trade: number }; latency_budget_ms?: number }
  owner_state: string | null
  owner_reason: string | null
  engine: null | {
    state: string
    reason: string
    since: number
    version: number
    hash: string
    open_positions: number
    entries_last_hour: number
    realized_pnl_today_sol: number
  }
}

async function post<T>(path: string, body: unknown, token: string): Promise<T> {
  const r = await fetch(`/api${path}`, {
    method: 'POST',
    headers: { 'content-type': 'application/json', authorization: `Bearer ${token}` },
    body: JSON.stringify(body),
  })
  const v = await r.json().catch(() => null)
  if (!r.ok) throw new Error(r.status === 401 || r.status === 403 ? 'The owner token was not accepted.' : (v?.error ?? `HTTP ${r.status}`))
  return v as T
}

/** The Live view: the mandate (reads public; changes owner-only) and shadow mode. */
export const liveApi = {
  mandate: () => get<MandateView>('/mandate'),
  shadow: (hours = 168) => get<ShadowReport>(`/shadow?hours=${hours}`),
  calibration: (hours = 24 * 14) => get<CalibrationLedger>(`/calibration?hours=${hours}`),
  gates: () => get<Gates>('/calibration/gates'),
  mandateTx: (token: string, req: TxRequest) => post<TxResponse>('/mandate/tx', req, token),
  mandateSent: (token: string, signature: string) => post<SentResponse>('/mandate/sent', { signature }, token),
}

async function getOwner<T>(path: string, token: string): Promise<T> {
  const r = await fetch(`/api${path}`, { headers: { authorization: `Bearer ${token}` } })
  const v = await r.json().catch(() => null)
  if (!r.ok) throw new Error(r.status === 401 || r.status === 403 ? 'The owner token was not accepted.' : (v?.error ?? `HTTP ${r.status}`))
  return v as T
}

/** Requests from agents waiting for the owner (owner token). */
export const approvalsApi = {
  /** Every pending request (the brain lists only pending ones without
   * `all`), plus the 20 most recent of any status for the decided history.
   * One list of the newest 50 of every status would drop a pending request
   * once 50 newer ones exist. */
  list: async (token: string) => {
    const [pending, recent] = await Promise.all([
      getOwner<ApprovalList>('/approvals?limit=500', token),
      getOwner<ApprovalList>('/approvals?all=true&limit=20', token),
    ])
    return mergeApprovals(pending.approvals, recent.approvals)
  },
  decide: (token: string, id: number, decision: 'approve' | 'decline', reason?: string) =>
    post<Approval>(`/approvals/${id}/${decision}`, { reason: reason || null }, token),
}

export const exec = {
  execution: () => get<Execution>('/execution'),
  policies: () => get<{ mode: 'paper'; policies: PolicyRow[] }>('/policies'),
  kill: (token: string, engaged: boolean, flatten: boolean) => post<{ sent_to_engine: boolean }>('/kill', { engaged, flatten }, token),
  policyAction: (token: string, name: string, action: 'suspend' | 'resume') =>
    post<{ sent_to_engine: boolean }>(`/policies/${encodeURIComponent(name)}/${action}`, {}, token),
}

// The agent interface (read side): what agents found, wrote and proposed.

export type AgendaItem = {
  id: number
  subject: string
  kind: string
  reason: string
  score: number
  evidence: unknown[]
  created_at: string
  expires_at: string
  state: 'open' | 'done' | 'dismissed' | 'expired'
  claimed_by: string | null
  claimed_until: string | null
  done_at: string | null
  done_by: string | null
  outcome: Record<string, unknown> | null
}

export type Candidate = {
  screen: number
  pool: string
  mint: string
  at: string
  pass: boolean
  config: string
  failed: { rule: string; reason: string }[]
}

export type Verdict = { rule: string; pass: boolean; expr: string; reason: string; read: Record<string, number | null> }
export type Fact = { value: number | null; evidence: unknown[]; note?: string | null }
export type Screen = {
  id: number
  pool: string
  mint: string
  at: string
  config_hash: string
  pass: boolean
  rules: Verdict[]
  facts: Record<string, Fact>
}

export type MemoBrief = {
  id: number
  subject: string
  title: string
  grounded: boolean
  numbers: number
  author: string
  model: string | null
  reads: number
  fed_policy: string | null
  supersedes: number | null
  created_at: string
}

export type Statement = { text: string; cites: Record<string, unknown>[] }
export type Memo = MemoBrief & {
  body: {
    sections: { heading: string; statements: Statement[] }[]
    links: { section: number; statement: number; start: number; end: number; cite: number }[]
  }
  session: string | null
  agenda_id: number | null
}

export type Check = { check: string; pass: boolean; detail: string }
export type ProposalBrief = {
  id: number
  policy: string
  hash: string | null
  author: string
  accepted: boolean
  memo: number | null
  screen: number | null
  warnings: string[]
  failed: Check[] | null
  created_at: string
}

export type SimSummary = {
  mode?: 'paper'
  hours?: number
  trades?: number
  wins?: number
  pnl_sol?: number
  entries?: number
  refusals?: Record<string, number>
  exits_by_reason?: Record<string, number>
  skipped?: string
}

export type Proposal = {
  id: number
  policy_name: string
  policy_hash: string | null
  body: Record<string, unknown> | null
  author: string
  session: string | null
  model: string | null
  memo_id: number | null
  screen_id: number | null
  agenda_id: number | null
  checks: Check[]
  sim: SimSummary | null
  warnings: string[]
  accepted: boolean
  created_at: string
}

export type PolicyDetail = {
  mode: 'paper'
  policy: PolicyRow
  generated: boolean
  proposal: Proposal | null
  memo: Memo | null
  screen: Screen | null
}

export type AgentStatus = {
  agenda: Record<string, number>
  generated_policies: { active: string[]; max: number }
  memos_7d: { grounded: number; read: number; fed_a_policy: number }
}

async function find<T>(kind: string, args: Record<string, unknown> = {}): Promise<T[]> {
  const r = await fetch('/api/agent/find', {
    method: 'POST',
    headers: { 'content-type': 'application/json' },
    body: JSON.stringify({ kind, ...args }),
  })
  const v = await r.json().catch(() => null)
  if (!r.ok) throw new Error(v?.error ?? `find ${kind}: HTTP ${r.status}`)
  return (v?.items ?? []) as T[]
}

export const agent = {
  status: () => get<AgentStatus>('/agent/status'),
  agenda: (state: string) => find<AgendaItem>('agenda', { state, limit: 100 }),
  candidates: (hours: number) => find<Candidate>('candidates', { hours, limit: 200 }),
  memos: (subject?: string) => find<MemoBrief>('memos', { subject, limit: 50 }),
  proposals: () => find<ProposalBrief>('proposals', { limit: 100 }),
  describe: <T>(kind: string, id: string | number) => get<T>(`/agent/describe/${kind}/${encodeURIComponent(String(id))}`),
}

// The Lab: the model registry, the paper tournament, the venue report and
// honest results (Phase 5). Everything here is paper or a backtest.

export type Stage = 'candidate' | 'trial' | 'promoted' | 'retired'

/** A row of `GET /api/models` (models.rs `summary`). */
export type ModelSummary = {
  hash: string
  name: string
  format: 'linear' | 'gbdt' | 'rules'
  stage: Stage
  stage_at: string
  imported_at: string
  imported_by: string
  /** How many inputs. */
  inputs: number | null
  threshold: number | null
  template: string | null
  currency: string | null
  registry_matches: boolean
}

/** Where a model came from, as its manifest records it (artifact.rs `Provenance`). */
export type Provenance = {
  dataset_hash?: string
  trainer?: string
  commit?: string
  objective?: string
  seed?: string
  dataset_format?: string
  rows?: number
  train_rows?: number
  folds?: number
  embargo_us?: number
  holdout_from_us?: number
  threshold?: number
  template?: string
  template_hash?: string
  currency?: string
  params?: string
  libraries?: Record<string, string>
}

/** One entry of the append-only stage journal. */
export type StageChange = { id: number; hash: string; from_stage: Stage | null; to_stage: Stage; author: string; reason: string; at: string }

/** A policy whose current version runs a model. `expires_at` in µs. */
export type ModelPolicy = { model: string; name: string; version: number; hash: string; state: string; reason: string; expires_at: number | null; loaded_at: string }

/** `GET /api/models/{hash}` (models.rs `model_show`). */
export type ModelDetail = {
  mode: 'paper'
  hash: string
  name: string
  format: ModelSummary['format']
  stage: Stage
  stage_at: string
  imported_at: string
  imported_by: string
  inputs: string[]
  output: 'score' | 'probability'
  feature_set: string
  registry: { model: string; brain: string; matches: boolean }
  threshold: number | null
  provenance: Provenance
  artifact: { verified: true; test_vectors: number } | { verified: false; error: string }
  history: StageChange[]
  policies: ModelPolicy[]
}

/** Profit in both currencies: SOL and USDC, in whole units (not lamports or
 * micro-USDC), as report.rs `Both` serializes. Either is null when there
 * is no figure for it (e.g. no trades judged in USDC). */
export type Both = { sol: number | null; usdc: number | null }

/** One policy of a tournament entrant (service tournament.rs `EntrantPolicy`). */
export type EntrantPolicy = { name: string; version: number; hash: string; state: string }

/** A lower confidence bound on a mean (stats.rs `MeanBound`); `lower` is
 * null (NaN) with fewer than two trades. */
export type MeanBound = { trades: number; mean: number; std_error: number; confidence: number; lower: number | null }

/** The promotion rule's verdict for an entrant (engine tournament.rs
 * `Promotion`), stored by the hourly pass. */
export type Promotion = {
  verdict: 'too_few_trades' | 'too_young' | 'fails_bound' | 'loses_to_incumbent' | 'passes'
  eligible: boolean
  passes: boolean
  reason: string
  closed_trades: number
  min_trades: number
  days: number
  min_days: number
  bound: MeanBound
  tail_rate: number
  lower_after_tail: number | null
  incumbent: string | null
  incumbent_after_tail: number | null
}

/** The demotion check's verdict for a promoted model (service
 * `tournament_pass`). An entrant that was demoted back to trial carries
 * this in `promotion` until the next pass judges it as an entrant. */
export type Demotion = { demoted: boolean; reason: string }

/** The stressed p90 replay from the latest hourly pass. `from`/`to` in µs;
 * `sol`/`usdc` null when the replay failed (`error`). Backtest. */
export type StressedStanding = {
  sol: number | null
  usdc: number | null
  delay_s: number
  from: number
  to: number
  computed_at: string
  error: string | null
  /** The accounting currency of that pass ("sol" or "usdc"). */
  currency: string
  trades?: number
  summary?: TradeSummary
  incumbent?: unknown
}

/**
 * An entrant's standings in the paper tournament (service tournament.rs
 * `standing_json`): live from the journal, the stressed replay and verdict
 * from the latest hourly pass (null before the first one).
 */
export type Standings = {
  /** Closed paper trades, and wins, since it entered. */
  trades: number
  wins: number
  /** Days since it entered. */
  days: number
  entered_at: string
  /** Live paper P&L, net of every cost. Paper. */
  pnl: Both
  /** In the accounting currency. */
  net: number
  /** The accounting currency, "SOL" or "USDC". */
  currency: string
  stressed_p90: StressedStanding | null
  /** Whether it has enough trades and days to be judged, and the count. */
  eligible: boolean
  eligibility: string
  /** Entrants: the promotion rule's verdict (a demotion verdict right
   * after a demotion). Null for promoted models and before the first pass. */
  promotion: Promotion | Demotion | null
  /** Promoted models: the demotion check's verdict. */
  demotion: Demotion | null
}

type EntrantCommon = {
  /** `model:<hash>` or `policy:<name>`: unique per entrant. */
  subject: string
  policies: EntrantPolicy[]
  standings: Standings
  /** The entrant's honest report. The API doesn't send one yet. */
  report?: HonestReport | null
}

/** A model in trial (or promoted): its registry summary. */
export type ModelEntrant = ModelSummary & EntrantCommon & { kind: 'model' }

/** A rule-search candidate entered with `policy.propose`: no model, no hash. */
export type SearchEntrant = EntrantCommon & {
  kind: 'search'
  hash: null
  name: string | null
  format: 'rules'
  stage: 'trial'
  stage_at: string
  imported_by: string | null
  search_id: string | null
  proposal: number | null
}

export type Entrant = ModelEntrant | SearchEntrant

/** `GET /api/tournament` (service tournament.rs `tournament_overview`). */
export type Tournament = {
  mode: 'paper'
  max_entrants: number
  /** Trial models and search entrants still running. */
  places_taken: number
  currency: string
  rules: { min_trades: number; min_days: number; confidence: number; tail_loss_rate: number; p90_delay_s: number; stressed: string[] }
  incumbent: { policy: string } | null
  entrants: Entrant[]
  /** Promoted models, with `standings.demotion`. */
  promoted: Entrant[]
}

// ---- honest results (`mb report`, engine report.rs; stats in stats.rs) ----
// A NaN goes out as null; the fields that can be NaN are typed so.

/** Amounts are in whole units of the report's accounting currency. */
export type TradeSummary = {
  trades: number
  wins: number
  net_pnl: number
  win_rate: number
  mean_pnl: number
  std_pnl: number
  sharpe_per_trade: number
  max_drawdown: number
  break_even_cost_per_round_trip: number
}

/** `retained` is null where Rust's is NaN (the first edge isn't positive). */
export type CurvePoint = { x: number; trades: number; net_pnl: number; edge: number; retained: number | null }

/** Edge against entry delay; `x` in seconds (0.4, 1, 2, 5, 10). */
export type DecayCurve = {
  points: CurvePoint[]
  half_life_s: number | null
  break_even_delay_s: number | null
  p90_delay_s: number | null
  edge_at_p90: number | null
}

/** Edge against size; `x` is the size per trade in SOL (quote) whatever the
 * accounting currency; `edge` is in the accounting currency. */
export type CapacityCurve = { points: CurvePoint[]; edge_per_unit: number[]; best_size: number | null; max_profitable_size: number | null }

export type DeflatedSharpe = {
  sharpe: number
  trades: number
  skew: number
  kurtosis: number
  /** Variants tried to find this one. */
  trials: number
  sr_variance: number
  /** The Sharpe the best of `trials` edgeless variants would show. */
  bar: number
  psr: number
  /** Probability the true Sharpe is above the bar. */
  dsr: number
}

export type TailLoss = {
  trades: number
  total_loss_rate: number
  size: number
  mean_pnl: number
  expected_pnl_per_trade: number
  expected_net_pnl: number
  expected_tail_cost: number
  break_even_loss_rate: number
}

/** What the trades paid, in the accounting currency. Hop legs (USDC↔SOL
 * through Jupiter) are a quote, not modelled: `hop_modelled` is false and
 * `hop_legs` is what the quotes said (null in SOL mode). */
export type Costs = { pool_fees: number; network: number; hop_legs: number | null; hop_modelled: boolean }

/** One replay's results (report.rs `Run`). */
export type Run = {
  summary: TradeSummary
  pnl: Both
  costs: Costs
  entries: number
  fills_ok: number
  fills_failed: number
  fill_failures: Record<string, number>
  refusals: Record<string, number>
  open_at_end: number
  mean_slippage_bps: number
  decisions_digest: string
}

/** What "stressed" means (report.rs `Stress`). Durations in µs. */
export type Stress = {
  extra_delay_us: number
  impact_half_life_mult: number
  impact_half_life_min_us: number
  sandwich_rate_mult: number
  sandwich_rate_floor_bps: number
  exit_sandwich_floor_bps: number
  fail_mult: number
  fail_floor_bps: number
  fail_per_move_floor_bps: number
  selloffs_per_day: number
  selloff_share: number
  selloff_loss_pct: number
  seed: number
}

/** The landing model (contracts exec.rs `LandingModel`). Durations in µs. */
export type LandingModel = {
  seed: number
  delay_us: [number, number, number, number]
  fail_bps: number
  fail_per_move_bps: number
  impact_half_life_us: number
  exit_sandwich_bps: number
  no_chasing: boolean
}

/** What a stressed run did (report.rs `Scenario`): `description` in words,
 * one line per stress; sell-off `moments` in µs. */
export type Scenario = {
  description: string[]
  stress: Stress
  landing: LandingModel
  selloff: { moments: number[]; forced: number; share: number; loss_pct: number }
}

/** A stressed run: its results and what stressed it. */
export type StressedRun = Run & { scenario: Scenario; delay_s?: number }

/** `mb report --json`, format `mb-report/1` (report.rs `HonestReport`). */
export type HonestReport = {
  format: 'mb-report/1'
  basis: 'backtest'
  mode: 'paper'
  subject: { kind: 'policy'; name: string; hash?: string }
  currency: 'SOL' | 'USDC'
  /** `from` and `to` in µs. */
  window: { from: number; to: number; days: number }
  /** Quote (SOL) per trade. */
  size: number
  base: Run
  /** The same trades at worse conditions; `scenario` says which. */
  stressed: StressedRun
  /** Stressed, every transaction at the p90 delay plus a slot: what promotion judges. */
  stressed_p90: StressedRun
  decay: DecayCurve
  capacity: CapacityCurve
  variants: { tried: number; deflated: DeflatedSharpe; confidence: number; passes: boolean; deflated_stressed_p90: DeflatedSharpe }
  tail: TailLoss
  tail_stressed_p90: TailLoss
  missed_vs_filled: { filled: TradeSummary; missed: TradeSummary; fill_rate: number; mean_difference: number; welch_t: number | null; missed_better: boolean; failed_entries: number; unmatched: number }
  break_even_cost_per_round_trip: number
  profit: { sol: number | null; sol_trades: number | null; usdc: number | null; usdc_trades: number | null; note: string | null }
  /** How the pools were chosen, and what that does to the result. */
  universe: { pools: number; tokens: number; selection: string; caveat: string }
}

// ---- the venue report (service venues.rs) ----

export type VenueRow = {
  dex: string
  venue: string | null
  /** "exact", "external" or "none". */
  support: string
  tokens: number
  canonical_tokens: number
  pools: number
  pools_known: number
  volume_h24_usd: number
  depth_usd: number
}

export type HopQuote = {
  venue: string
  mint_in: string
  mint_out: string
  amount_in: string
  amount_out: string
  min_out: string
  slippage_bps: number
  context_slot: number | null
  price_impact_pct: number | null
  route_label: string
  valid_for_us: number
  event_time: string
  available_at: string
  evidence: string | null
  age_s: number
  stale: boolean
}

export type VenueReport = {
  venues: VenueRow[]
  tokens: number
  pools: number
  screen: string
  rules_left_out: string[]
  refresh_cost: { credits_24h: number; calls_24h: number; credits_today: number; calls_today: number; client: string }
  dexes: { id: string; name: string; venue: string | null; support: string; pools: number; last_seen: string }[]
  hop_quotes: HopQuote[]
  hop_note: string
  source: string
}

export const lab = {
  models: () => get<{ mode: 'paper'; models: ModelSummary[] }>('/models'),
  model: (hash: string) => get<ModelDetail>(`/models/${encodeURIComponent(hash)}`),
  tournament: () => get<Tournament>('/tournament'),
  venues: () => get<VenueReport>('/venues'),
}

/** Proof of foresight (public reads): the recent anchor batches and one
 * record's proof. A record the brain doesn't know still answers
 * mb-proof-view/1 (state not_found), whatever the HTTP status. */
export const proofsApi = {
  anchors: (limit = 20) => get<Anchors>(`/anchors?limit=${limit}`),
  proof: async (record: string): Promise<ProofView> => {
    const r = await fetch(`/api/proofs/${record.split(':').map(encodeURIComponent).join(':')}`)
    const v = (await r.json().catch(() => null)) as (Partial<ProofView> & { error?: string }) | null
    if (v?.format === 'mb-proof-view/1') return v as ProofView
    if (r.status >= 400 && r.status < 500 && typeof v?.error === 'string') throw new Error(v.error)
    throw new Error(`/proofs: HTTP ${r.status}`)
  },
}

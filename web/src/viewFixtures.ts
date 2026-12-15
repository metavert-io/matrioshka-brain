// Fixtures for the views the end-to-end checks load with a mocked API:
// System, Markets, Asset, Execution, Discover, Agenda, Opportunities and a
// memo. Shapes follow api.ts; times are built from `now` (ms) so nothing
// looks stale. Each view also has an empty form: a brain that has just
// started, with nothing recorded yet.
import type {
  AgendaItem,
  AgentStatus,
  BarRow,
  Candidate,
  Evidence,
  Execution,
  FeatureDef,
  HolderInfo,
  LatencySeries,
  Memo,
  MemoBrief,
  PolicyDetail,
  PolicyRow,
  ProposalBrief,
  Screen,
  Series,
  Status,
  TradeRow,
  UniversePool,
} from './api'

export const BONK_POOL = 'BonkPoo1111111111111111111111111111111111111'
export const WIF_POOL = 'WifPoo11111111111111111111111111111111111111'
export const CAT_POOL = 'CatPoo11111111111111111111111111111111111111'
const BONK = 'DezXAZ8z7PnrnRJjz3wXBoRgixCa6xjnB7YaB1pPB263'
const WIF = 'EKpQGSJtjMFqKZ9KQanSqYXRcF8fBopzLHYxdM65zcjm'
const CAT = 'CATxv7Eg2Yt5x1gHJb3n8vGfN4cRu6qQ2mKpTsLdWz9A'
const SOL = 'So11111111111111111111111111111111111111112'
const HASH = 'b3f1c2d4e5a6978812345678abcdef0123456789abcdef0123456789abcdef01'

const iso = (ms: number) => new Date(ms).toISOString()
const pct = (count: number, p50: number) => ({ count, p50, p95: p50 * 2, p99: p50 * 3, p999: p50 * 4, max: p50 * 6 })

const sol = { mint: SOL, symbol: 'SOL', name: 'Wrapped SOL', image_url: null, decimals: 9 }

export function pools(now: number): UniversePool[] {
  const stats = (price: number, vol: number, reserve: number, h1: number, h24: number) => ({
    at: iso(now - 60_000),
    price_usd: price,
    quote_price_usd: 227.41,
    fdv_usd: reserve * 40,
    market_cap_usd: reserve * 30,
    reserve_usd: reserve,
    change_m5: 0.4,
    change_h1: h1,
    change_h24: h24,
    volume_h24_usd: vol,
    buys_h24: 4211,
    sells_h24: 3890,
    buyers_h24: 1200,
    sellers_h24: 1100,
    evidence: HASH,
  })
  return [
    {
      address: BONK_POOL,
      instrument_id: 7,
      dex: 'pumpswap',
      name: 'BONK / SOL',
      tier: 'hot',
      tier_reason: 'top volume on PumpSwap',
      sources: ['top_volume', 'trending_pumpswap'],
      created_at: iso(now - 40 * 86_400_000),
      base: { mint: BONK, symbol: 'BONK', name: 'Bonk', image_url: null, decimals: 5 },
      quote: sol,
      token_side: 'base',
      volume_h24_usd: 18_400_000,
      stats: stats(0.00002412, 18_400_000, 2_310_000, 1.2, -4.8),
    },
    {
      address: WIF_POOL,
      instrument_id: 9,
      dex: 'pumpswap',
      name: 'WIF / SOL',
      tier: 'warm',
      tier_reason: 'established',
      sources: ['established'],
      created_at: iso(now - 200 * 86_400_000),
      base: { mint: WIF, symbol: 'WIF', name: 'dogwifhat', image_url: null, decimals: 6 },
      quote: sol,
      token_side: 'base',
      volume_h24_usd: 880_000,
      stats: stats(1.84, 880_000, 512_000, -0.6, 12.3),
    },
    {
      address: CAT_POOL,
      instrument_id: 11,
      dex: 'raydium',
      name: 'SOL / CAT',
      tier: 'warm',
      tier_reason: 'new',
      sources: ['new'],
      created_at: iso(now - 5 * 3_600_000),
      base: sol,
      quote: { mint: CAT, symbol: 'CAT', name: 'A cat with a very long name that should truncate in narrow columns', image_url: null, decimals: 6 },
      token_side: 'quote',
      volume_h24_usd: 51_200,
      stats: stats(227.41, 51_200, 40_100, 0.1, 0.3),
    },
  ]
}

export function status(now: number): Status {
  return {
    now: now * 1000,
    contract: 5,
    feeds: {
      coingecko_rest: { state: 'up', detail: '3 hot pools, 12 warm', events: 18_204, age_s: 4, last_event_at: now * 1000, stale: false, stale_after_s: 120 },
      coingecko_ws: { state: 'up', detail: '', events: 240_118, age_s: 0.4, last_event_at: now * 1000, stale: false, stale_after_s: 30 },
      solana_rpc: { state: 'budget', detail: 'paused until 00:00 UTC', events: 902, age_s: 3600, last_event_at: null, stale: false, stale_after_s: 600 },
      solana_ws: { state: 'up', detail: '6 vault accounts', events: 51_200, age_s: 1, last_event_at: now * 1000, stale: false, stale_after_s: 30 },
    },
    engine: {
      connected: true,
      sent: 309_000,
      dropped: 0,
      queue_len: 2,
      queue_capacity: 65_536,
      stats: {
        uptime_s: 86_000,
        events: 309_000,
        instruments: 15,
        live_instruments: 3,
        stale_instruments: 0,
        queue_high_water: 41,
        latency_us: pct(300_000, 180),
        latency_stream_us: pct(250_000, 120),
        apply_ns: pct(300_000, 900),
      },
    },
    recorder: { events: 309_412, last_seq: 309_412, db_rows: 1_840_000, db_errors: 0, db_queue: 3, by_kind: { trade: 200_000, pool_reserves: 90_000 } },
    governor: {
      daily_budget: 16_000,
      spent_today: 9_120,
      spent_today_ws: 2_400,
      calls_last_minute: 31,
      rpm_limit: 500,
      denied_today: 0,
      monthly_limit: 500_000,
      monthly_used: 212_000,
      monthly_remaining: 288_000,
      month_end_forecast: 431_000,
      monthly_checked_at: iso(now - 600_000),
    },
    universe: { tracked: 15, hot: 3, warm: 12, refreshed_at: now * 1000 },
    helius_calls_today: 902,
    helius: {
      plan: 'Developer',
      plan_credits_month: 10_000_000,
      brain: {
        enabled: true,
        measured_since: (now - 86_400_000) * 1000,
        today: [{ product: 'rpc', calls: 902, messages: 0, bytes: 0, credits: 902 }],
        last_24h: [
          { product: 'rpc', calls: 1_804, messages: 0, bytes: 0, credits: 1_804 },
          { product: 'websocket', calls: 0, messages: 51_200, bytes: 48_000_000, credits: 960 },
        ],
        last_24h_credits: 2_764,
        window_s: 86_400,
        month_to_date_credits: 22_000,
        projected_month: 83_000,
      },
      checked_at: now * 1000,
    },
  }
}

/** A brain a few seconds after starting: nothing recorded, no feeds yet. */
export function statusEmpty(now: number): Status {
  const s = status(now)
  return {
    ...s,
    feeds: {},
    engine: { connected: false, sent: 0, dropped: 0, queue_len: 0, queue_capacity: 65_536, stats: null },
    recorder: { events: 0, last_seq: 0, db_rows: 0, db_errors: 0, db_queue: 0, by_kind: {} },
    governor: { ...s.governor, spent_today: 0, spent_today_ws: 0, calls_last_minute: 0, monthly_limit: null, monthly_used: null, month_end_forecast: null, monthly_checked_at: null },
    universe: { tracked: 0, hot: 0, warm: 0, refreshed_at: null },
    helius: null,
  }
}

export function telemetry(now: number, keys: string[]): { series: Series[] } {
  const t0 = Math.floor(now / 1000) - 3600
  return {
    series: keys.map((key, k) => ({
      key,
      points: Array.from({ length: 60 }, (_, i): [number, number] => [t0 + i * 60, key.startsWith('engine') ? 80 + k * 60 + (i % 7) * 5 : key === 'cg.daily_budget' ? 16_000 : 20 + k * 3 + (i % 5)]),
    })),
  }
}

export function latency(now: number): { series: LatencySeries[] } {
  const t0 = Math.floor(now / 1000) - 3600
  return { series: [{ source: 'coingecko_rest', points: Array.from({ length: 12 }, (_, i): [number, number, number, number] => [t0 + i * 300, 180 + i, 420 + i * 3, 40]) }] }
}

export function evidence(now: number): { evidence: Evidence[] } {
  return {
    evidence: [
      { hash_hex: HASH, source: 'coingecko_rest', endpoint: '/onchain/networks/solana/pools/multi/BonkPoo1111,WifPoo1111?include=base_token,quote_token', status: 200, fetched_at: iso(now - 4000), latency_ms: 212, bytes: 18_204, stored_bytes: 4_100, items: 2 },
      { hash_hex: HASH.replace('b3', 'c4'), source: 'solana_ws', endpoint: 'accountSubscribe', status: 200, fetched_at: iso(now - 9000), latency_ms: null, bytes: 412, stored_bytes: 412, items: 1 },
    ],
  }
}

export function bars(now: number): BarRow[] {
  const t0 = Math.floor(now / 60_000) * 60 - 6 * 3600
  return Array.from({ length: 120 }, (_, i): BarRow => {
    const p = 0.000024 * (1 + Math.sin(i / 9) * 0.04)
    return [t0 + i * 180, p, p * 1.01, p * 0.99, p * 1.002, 12_000 + (i % 11) * 900]
  })
}

export function featureSeries(now: number) {
  const t0 = Math.floor(now / 1000) - 6 * 3600
  return {
    columns: ['at', 'price_usd', 'flow_imbalance_5m'],
    rows: Array.from({ length: 120 }, (_, i) => [t0 + i * 180, 0.000024 * (1 + Math.sin(i / 9) * 0.04), Math.sin(i / 5) * 0.3]),
    step_s: 10,
  }
}

export const registry: { features: FeatureDef[] } = {
  features: [
    { name: 'flow_imbalance_5m', version: 1, unit: 'ratio', window_s: 300, about: 'Buy volume less sell volume over the last 5 minutes, over their sum' },
    { name: 'price_usd', version: 1, unit: 'usd', window_s: 0, about: 'The pool price in USD, on-chain when known' },
    { name: 'trades_pm_5m', version: 1, unit: '1/min', window_s: 300, about: 'Trades per minute over the last 5 minutes' },
  ],
}

export function features(now: number) {
  return {
    pool: BONK_POOL,
    vector: { at: now * 1000, registry: 'f00dfeed12345678', values: { price_usd: 0.00002412, flow_imbalance_5m: 0.18, trades_pm_5m: 42.5, unique_traders_5m: 61, reserve_drop_1m: null } },
  }
}

export function trades(now: number): TradeRow[] {
  return Array.from({ length: 8 }, (_, i) => ({
    id: `t${i}`,
    tx: `5xTx${i}`.padEnd(88, 'a'),
    at: Math.floor(now / 1000) - i * 7,
    available_at: Math.floor(now / 1000) - i * 7 + 1,
    side: i % 3 ? 'buy' : 'sell',
    base_amount: 1_200_000 + i,
    quote_amount: 0.12,
    price_usd: 0.00002412,
    volume_usd: 28.5 + i * 10,
    trader: 'TraderWa11et1111111111111111111111111111111',
    source: 'coingecko_ws',
    evidence: HASH,
  }))
}

export function holders(now: number): HolderInfo {
  return {
    info: { at: iso(now - 3_600_000), holders: 912_440, top10_pct: 21.4, gt_score: 88.1, mint_authority: false, freeze_authority: false, evidence: HASH },
    top: {
      at: iso(now - 3_600_000),
      holders: [
        { address: BONK_POOL, pct: 8.2, amount: 1e12, label: 'the pool' },
        { address: 'Ho1der222222222222222222222222222222222222222', pct: 3.1, amount: 4e11, label: null },
      ],
      top10_pct_from_list: 21.0,
      supply: 9e13,
      evidence: HASH,
    },
    history: null,
  }
}

export const policies: PolicyRow[] = [
  {
    name: 'momentum',
    version: 3,
    hash: HASH,
    loaded_at: '2026-12-07T10:00:00Z',
    policy: { description: 'Buys a hot pool when five-minute flow turns strongly positive', entry: 'flow_imbalance_5m > 0.25 and trades_pm_5m > 20', size: { quote_per_trade: 0.02 } },
    owner_state: null,
    owner_reason: null,
    engine: { state: 'active', reason: '', since: 0, version: 3, hash: HASH, open_positions: 1, entries_last_hour: 2, realized_pnl_today_sol: 0.0466 },
  },
  {
    name: 'bonk-breakout-a1',
    version: 1,
    hash: HASH,
    loaded_at: '2026-12-08T09:00:00Z',
    policy: { description: 'Proposed by an agent for one pool', entry: 'change_h1 > 3' },
    owner_state: null,
    owner_reason: null,
    engine: { state: 'suspended', reason: 'its daily loss limit was reached', since: 0, version: 1, hash: HASH, open_positions: 0, entries_last_hour: 0, realized_pnl_today_sol: -0.0121 },
  },
]

export function execution(now: number): Execution {
  const us = now * 1000
  const intent = { id: 41, policy: 'momentum', instrument: 7, side: 'buy' as const, position: 12, amount_in: 20_000_000, expected_out: 830_000_000, expected_price: 0.0000001067, reason: 'entry', slot: 300_000_000, inputs: [] as [string, number][] }
  const fill = { intent: 41, ok: true, failure: '', filled_at: us - 90_000_000, amount_in: 20_000_000, amount_out: 829_000_000, fees_quote: 50_000, price: 0.0000001069, expected_price: 0.0000001067, slippage_bps: 12.4, latency_us: 620_000 }
  return {
    mode: 'paper',
    engine_connected: true,
    engine: {
      decide_ns: pct(4_200, 6_100),
      chain_to_receipt_us: pct(800, 410_000),
      receipt_to_decision_us: pct(800, 140),
      apply_ns: pct(4_200, 900),
      latency_stream_us: pct(4_200, 120),
      wake_us: pct(800, 18),
      warm: { on: true, runs: 58_000, us: 1000 },
      feed: { state: 'up', detail: '', accounts: 6, events: 51_200, forwarded: 51_000, forward_dropped: 0, credits_today: 902, daily_credits: 3_000, paused_until: null },
      policies_active: 1,
      open_positions: 1,
      kill_engaged: false,
      journal_seq: 18_204,
      journal_durable_seq: 18_204,
    },
    positions: [{ intent, fill }],
    fills: [
      { seq: 18_200, at: iso(now - 90_000), policy: 'momentum', instrument: 7, record: fill, intent },
      { seq: 18_100, at: iso(now - 900_000), policy: 'momentum', instrument: 11, record: { ...fill, ok: false, failure: 'reserve_moved', price: null, slippage_bps: null }, intent: { ...intent, instrument: 11 } },
    ],
    outcomes: [
      {
        seq: 18_050,
        kind: 'outcome',
        at: iso(now - 3_600_000),
        policy: 'momentum',
        instrument: 7,
        record: {
          position: 10,
          policy: 'momentum',
          instrument: 7,
          exit_instrument: 7,
          network_quote: 15_000,
          currency: 'sol',
          sol_usd_open: 227.1,
          sol_usd_close: 227.41,
          opened_at: us - 4_000_000_000,
          closed_at: us - 3_600_000_000,
          quote_in: 20_000_000,
          quote_out: 20_932_000,
          pnl_quote: 917_000,
          pnl_pct: 4.6,
          exit_reason: 'take_profit',
        },
      },
    ],
    refusals_24h: [
      { check: 'min_liquidity', count: 41 },
      { check: 'ref_gap', count: 6 },
    ],
    pnl: { today_sol: 0.0466, trades_today: 3, wins_today: 2, all_sol: 0.1312, trades_all: 19, wins_all: 11 },
    journal: [
      { seq: 18_204, kind: 'fill', at: iso(now - 90_000), policy: 'momentum', instrument: 7, record: { ok: true, price: 0.0000001069, slippage_bps: 12.4 } },
      { seq: 18_203, kind: 'intent', at: iso(now - 91_000), policy: 'momentum', instrument: 7, record: { side: 'buy', reason: 'entry', expected_price: 0.0000001067 } },
      { seq: 18_202, kind: 'refusal', at: iso(now - 120_000), policy: 'momentum', instrument: 9, record: { check: 'min_liquidity', detail: 'reserve 4.1 SOL under 20 SOL' } },
    ],
  }
}

export function executionEmpty(): Execution {
  return {
    mode: 'paper',
    engine_connected: false,
    engine: null,
    positions: [],
    fills: [],
    outcomes: [],
    refusals_24h: [],
    pnl: { today_sol: 0, trades_today: 0, wins_today: 0, all_sol: 0, trades_all: 0, wins_all: 0 },
    journal: [],
  }
}

const screen = (now: number): Screen => ({
  id: 88,
  pool: BONK_POOL,
  mint: BONK,
  at: iso(now - 3_600_000),
  config_hash: 'c0ffee12',
  pass: true,
  rules: [
    { rule: 'authorities renounced', pass: true, expr: 'mint_authority == 0 and freeze_authority == 0', reason: '', read: {} },
    { rule: 'deep enough', pass: true, expr: 'reserve_usd >= 50000', reason: '', read: {} },
  ],
  facts: {
    mint_authority: { value: 0, evidence: [{ hash: HASH }] },
    gt_score: { value: 88.1, evidence: [{ hash: HASH }] },
    reserve_usd: { value: 2_310_000, evidence: [{ hash: HASH }] },
  },
})

export function candidates(now: number): Candidate[] {
  return [
    { screen: 88, pool: BONK_POOL, mint: BONK, at: iso(now - 3_600_000), pass: true, config: 'c0ffee12', failed: [] },
    {
      screen: 87,
      pool: CAT_POOL,
      mint: CAT,
      at: iso(now - 5_400_000),
      pass: false,
      config: 'c0ffee12',
      failed: [{ rule: 'old enough', reason: 'the pool is 5 hours old; the rule needs 24' }],
    },
  ]
}

export function agenda(now: number): AgendaItem[] {
  return [
    {
      id: 301,
      subject: `pool:${BONK_POOL}`,
      kind: 'candidate',
      reason: 'passed the screen; 24 h volume $18.4M on CoinGecko',
      score: 8.4,
      evidence: [],
      created_at: iso(now - 3_600_000),
      expires_at: iso(now + 20 * 3_600_000),
      state: 'open',
      claimed_by: 'agent:research',
      claimed_until: iso(now + 1_800_000),
      done_at: null,
      done_by: null,
      outcome: null,
    },
    {
      id: 300,
      subject: 'policy:bonk-breakout-a1',
      kind: 'policy_suspended',
      reason: 'its daily loss limit was reached',
      score: 6.1,
      evidence: [],
      created_at: iso(now - 7_200_000),
      expires_at: iso(now + 10 * 3_600_000),
      state: 'open',
      claimed_by: null,
      claimed_until: null,
      done_at: null,
      done_by: null,
      outcome: null,
    },
  ]
}

export function memos(now: number): MemoBrief[] {
  return [
    {
      id: 17,
      subject: `pool:${BONK_POOL}`,
      title: 'BONK / SOL: flow turns before price on PumpSwap',
      grounded: true,
      numbers: 6,
      author: 'agent:research',
      model: 'claude-sonnet-5-5',
      reads: 4,
      fed_policy: 'bonk-breakout-a1',
      supersedes: null,
      created_at: iso(now - 86_400_000),
    },
  ]
}

export function memo(now: number): Memo {
  return {
    ...memos(now)[0],
    body: {
      sections: [
        {
          heading: 'What the data shows',
          statements: [{ text: 'Volume over the last day was $18.4M with 4211 buys.', cites: [{ kind: 'evidence', hash: HASH, source: 'coingecko_rest' }] }],
        },
      ],
      links: [{ section: 0, statement: 0, start: 29, end: 35, cite: 0 }],
    },
    session: 'mcp-session-1',
    agenda_id: 301,
  }
}

export function proposals(now: number): ProposalBrief[] {
  return [
    { id: 5, policy: 'bonk-breakout-a1', hash: HASH, author: 'agent:research', accepted: true, memo: 17, screen: 88, warnings: [], failed: null, created_at: iso(now - 80_000_000) },
    {
      id: 6,
      policy: 'wif-dip-b2',
      hash: null,
      author: 'agent:research',
      accepted: false,
      memo: null,
      screen: null,
      warnings: [],
      failed: [{ check: 'mandate', pass: false, detail: 'size 0.5 SOL is over the mandate’s 0.05 SOL per trade' }],
      created_at: iso(now - 40_000_000),
    },
  ]
}

export const agentStatus: AgentStatus = { agenda: { open: 2 }, generated_policies: { active: ['bonk-breakout-a1'], max: 3 }, memos_7d: { grounded: 1, read: 4, fed_a_policy: 1 } }
export const agentStatusEmpty: AgentStatus = { agenda: {}, generated_policies: { active: [], max: 3 }, memos_7d: { grounded: 0, read: 0, fed_a_policy: 0 } }

export function policyDetail(now: number): PolicyDetail {
  return {
    mode: 'paper',
    policy: policies[1],
    generated: true,
    proposal: {
      id: 5,
      policy_name: 'bonk-breakout-a1',
      policy_hash: HASH,
      body: null,
      author: 'agent:research',
      session: 'mcp-session-1',
      model: 'claude-sonnet-5-5',
      memo_id: 17,
      screen_id: 88,
      agenda_id: 301,
      checks: [
        { check: 'mandate', pass: true, detail: 'within every limit' },
        { check: 'replay', pass: true, detail: '12 trades over 48 h' },
      ],
      sim: { mode: 'paper', hours: 48, trades: 12, wins: 7, pnl_sol: 0.0312 },
      warnings: [],
      accepted: true,
      created_at: iso(now - 80_000_000),
    },
    memo: memo(now),
    screen: screen(now),
  }
}

export const screenFixture = screen

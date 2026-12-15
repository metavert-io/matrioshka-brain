// Fixture JSON for the Lab, shaped like the brain's responses (models.rs,
// venues.rs, tournament.rs) and the engine's honest report (report.rs). Used by lab.test.ts and
// the Playwright check (e2e/lab.spec.ts); the app never imports it.

import type { Both, Costs, DeflatedSharpe, Entrant, EntrantPolicy, HonestReport, MeanBound, ModelDetail, ModelSummary, Promotion, Run, Scenario, Standings, TailLoss, Tournament, TradeSummary, VenueReport } from './api.ts'

export const GBDT = '955a0d88ba1f35b0731e2f5c0fff0443ce878a5ec4d010e65aa0c44cb7c8c3dc'
export const RULES = '3b1f6c0e9d2a4b5c8e7f60123456789abcdef0123456789abcdef0123456789a'
export const OLD = 'aa11bb22cc33dd44ee55ff6600778899aabbccddeeff00112233445566778899'

export const models: { mode: 'paper'; models: ModelSummary[] } = {
  mode: 'paper',
  models: [
    {
      hash: GBDT,
      name: 'gbdt-net-positive',
      format: 'gbdt',
      stage: 'trial',
      stage_at: '2026-12-06T14:05:00Z',
      imported_at: '2026-12-06T13:58:00Z',
      imported_by: 'agent:lab-1',
      inputs: 8,
      threshold: 0.41,
      template: 'momentum',
      currency: 'SOL',
      registry_matches: true,
    },
    {
      hash: RULES,
      name: 'search-momentum-c7',
      format: 'rules',
      stage: 'candidate',
      stage_at: '2026-12-07T09:12:00Z',
      imported_at: '2026-12-07T09:12:00Z',
      imported_by: 'owner',
      inputs: 3,
      threshold: 1,
      template: 'momentum',
      currency: 'USDC',
      registry_matches: true,
    },
    {
      hash: OLD,
      name: 'linear-first-try',
      format: 'linear',
      stage: 'retired',
      stage_at: '2026-12-05T18:30:00Z',
      imported_at: '2026-12-05T10:00:00Z',
      imported_by: 'agent:lab-1',
      inputs: 5,
      threshold: 0.55,
      template: 'momentum',
      currency: 'SOL',
      registry_matches: false,
    },
  ],
}

export const gbdtDetail: ModelDetail = {
  mode: 'paper',
  hash: GBDT,
  name: 'gbdt-net-positive',
  format: 'gbdt',
  stage: 'trial',
  stage_at: '2026-12-06T14:05:00Z',
  imported_at: '2026-12-06T13:58:00Z',
  imported_by: 'agent:lab-1',
  inputs: ['ret_5m', 'rvol_5m', 'volume_usd_pm_5m', 'flow_imbalance_5m', 'quote_reserve_usd', 'top10_pct', 'vault_buy_share_5m', 'mkt_sol_ret_1h'],
  output: 'probability',
  feature_set: 'core',
  registry: { model: '0cee3fdb875df8932abd0534ea8f20428e1e2bfbfce47e0aefc9021cdb18d71f', brain: '0cee3fdb875df8932abd0534ea8f20428e1e2bfbfce47e0aefc9021cdb18d71f', matches: true },
  threshold: 0.41,
  provenance: {
    dataset_hash: 'c95ab380db7bd2b5ef91b3d9d8623f5648c9a96aea62a5332dbae330e10058b1',
    trainer: 'mb-trainer 0.1.0',
    objective: 'binary: P(net_return > 0) after all costs',
    seed: '7',
    dataset_format: 'mb-labels/1',
    rows: 3600,
    train_rows: 2790,
    folds: 4,
    embargo_us: 300000000,
    holdout_from_us: 1765009600000000,
    threshold: 0.41,
    template: 'momentum',
    template_hash: '0d1405caa8f704d1bfea990481cc8575e662384ef671efeefc7b43c621ffc901',
    currency: 'SOL',
    libraries: { lightgbm: '4.7.0', 'mb-trainer': '0.1.0', numpy: '2.5.5', python: '3.13.18', scipy: '1.18.1' },
  },
  artifact: { verified: true, test_vectors: 32 },
  history: [
    { id: 4, hash: GBDT, from_stage: null, to_stage: 'candidate', author: 'agent:lab-1', reason: 'imported', at: '2026-12-06T13:58:00Z' },
    { id: 5, hash: GBDT, from_stage: 'candidate', to_stage: 'trial', author: 'agent:lab-1', reason: 'entered as gbdt-momentum-4q1u v1 (proposal 17)', at: '2026-12-06T14:05:00Z' },
  ],
  policies: [
    {
      model: GBDT,
      name: 'gbdt-momentum-4q1u',
      version: 1,
      hash: '7b9dc40a90c52bdae948fd4aa972918663a40fb0e1bc43391dfbcbdb32a53578',
      state: 'active',
      reason: '',
      expires_at: null,
      loaded_at: '2026-12-06T14:05:01Z',
    },
  ],
}

export const oldDetail: ModelDetail = {
  ...gbdtDetail,
  hash: OLD,
  name: 'linear-first-try',
  format: 'linear',
  stage: 'retired',
  stage_at: '2026-12-05T18:30:00Z',
  imported_at: '2026-12-05T10:00:00Z',
  inputs: ['ret_5m', 'rvol_5m', 'flow_imbalance_5m', 'top10_pct', 'mkt_sol_ret_1h'],
  registry: { model: 'ab'.repeat(32), brain: gbdtDetail.registry.brain, matches: false },
  threshold: 0.55,
  provenance: { folds: 3, embargo_us: 60000000, threshold: 0.55, template: 'momentum', currency: 'SOL' },
  artifact: { verified: false, error: 'feature registry mismatch: the model was trained against another registry' },
  history: [
    { id: 1, hash: OLD, from_stage: null, to_stage: 'candidate', author: 'agent:lab-1', reason: 'imported', at: '2026-12-05T10:00:00Z' },
    { id: 2, hash: OLD, from_stage: 'candidate', to_stage: 'trial', author: 'agent:lab-1', reason: 'entered as linear-momentum v1 (proposal 9)', at: '2026-12-05T10:05:00Z' },
    { id: 3, hash: OLD, from_stage: 'trial', to_stage: 'retired', author: 'owner', reason: 'stressed P&L negative at p90 delay', at: '2026-12-05T18:30:00Z' },
  ],
  policies: [],
}

const usAt = (y: number, m: number, d: number) => Date.UTC(y, m - 1, d) * 1000

/** Fills and refusals for a run; the figures that matter are passed in. */
const run = (summary: TradeSummary, pnl: Both, costs: Costs): Run => ({
  summary,
  pnl,
  costs,
  entries: summary.trades + 6,
  fills_ok: summary.trades,
  fills_failed: 6,
  fill_failures: { never_landed: 4, slippage: 2 },
  refusals: { cooldown: 11, max_open: 3 },
  open_at_end: 0,
  mean_slippage_bps: 41.5,
  decisions_digest: '5f0c3a9e1b7d2468',
})

const STRESS = {
  extra_delay_us: 400_000,
  impact_half_life_mult: 2,
  impact_half_life_min_us: 40_000_000,
  sandwich_rate_mult: 2,
  sandwich_rate_floor_bps: 1_000,
  exit_sandwich_floor_bps: 300,
  fail_mult: 2,
  fail_floor_bps: 500,
  fail_per_move_floor_bps: 100,
  selloffs_per_day: 3,
  selloff_share: 0.5,
  selloff_loss_pct: 15,
  seed: 42,
}

/** report.rs `Stress::describe` for the standard stress. */
export const STRESS_LINES = [
  'one extra slot of delay: every delay quantile +400 ms',
  'double impact: our fills stay in the pool 2x as long (impact half-life at least 40 s)',
  'sandwiches up to the slippage limit: each pool’s sandwich rate x2, at least 10%; an exit loses x2, at least 3%',
  'some exits failing: the chance a transaction never lands x2, at least 5% (+1% per 1% move)',
  'correlated sell-offs: 3 a day, each forcing out half the open positions at a 15% loss',
]

const scenario = (delay_us: number): Scenario => ({
  description: STRESS_LINES,
  stress: STRESS,
  landing: { seed: 7, delay_us: [delay_us, delay_us, delay_us, delay_us], fail_bps: 500, fail_per_move_bps: 100, impact_half_life_us: 40_000_000, exit_sandwich_bps: 300, no_chasing: true },
  selloff: { moments: [usAt(2026, 12, 1) + 3_600e6, usAt(2026, 12, 3) + 7_200e6], forced: 9, share: 0.5, loss_pct: 15 },
})

const stressedSummary: TradeSummary = { trades: 131, wins: 58, net_pnl: 0.1874, win_rate: 0.4427, mean_pnl: 0.001431, std_pnl: 0.0436, sharpe_per_trade: 0.0328, max_drawdown: 0.472, break_even_cost_per_round_trip: 0.001431 }
const deflated: DeflatedSharpe = { sharpe: 0.1477, trades: 142, skew: 0.42, kurtosis: 4.1, trials: 48, sr_variance: 0.00709, bar: 0.1873, psr: 0.9601, dsr: 0.3127 }
const tail: TailLoss = {
  trades: 142,
  total_loss_rate: 0.01,
  size: 0.1,
  mean_pnl: 0.006086,
  expected_pnl_per_trade: 0.005025,
  expected_net_pnl: 0.7136,
  expected_tail_cost: 0.1506,
  break_even_loss_rate: 0.0574,
}

/** `mb report --json` (mb-report/1), as report.rs serializes it: window in
 * µs, the scenario an object, capacity sizes in SOL. */
export const report: HonestReport = {
  format: 'mb-report/1',
  basis: 'backtest',
  mode: 'paper',
  subject: { kind: 'policy', name: 'gbdt-momentum-4q1u', hash: GBDT },
  currency: 'SOL',
  window: { from: usAt(2026, 11, 30), to: usAt(2026, 12, 6), days: 6 },
  size: 0.1,
  base: run(
    { trades: 142, wins: 71, net_pnl: 0.8642, win_rate: 0.5, mean_pnl: 0.006086, std_pnl: 0.0412, sharpe_per_trade: 0.1477, max_drawdown: 0.3105, break_even_cost_per_round_trip: 0.006086 },
    { sol: 0.8642, usdc: 196.38 },
    { pool_fees: 0.71, network: 0.0284, hop_legs: null, hop_modelled: false },
  ),
  stressed: { ...run(stressedSummary, { sol: 0.1874, usdc: 42.59 }, { pool_fees: 0.9825, network: 0.0393, hop_legs: null, hop_modelled: false }), scenario: scenario(1_200_000) },
  stressed_p90: {
    ...run({ ...stressedSummary, trades: 128, net_pnl: 0.0912, mean_pnl: 0.000713 }, { sol: 0.0912, usdc: 20.73 }, { pool_fees: 0.99, network: 0.04, hop_legs: null, hop_modelled: false }),
    scenario: scenario(2_000_000),
    delay_s: 2,
  },
  decay: {
    points: [
      { x: 0.4, trades: 142, net_pnl: 0.8642, edge: 0.006086, retained: 1 },
      { x: 1, trades: 140, net_pnl: 0.672, edge: 0.0048, retained: 0.7887 },
      { x: 2, trades: 136, net_pnl: 0.3808, edge: 0.0028, retained: 0.4601 },
      { x: 5, trades: 128, net_pnl: -0.064, edge: -0.0005, retained: -0.0822 },
      { x: 10, trades: 119, net_pnl: -0.357, edge: -0.003, retained: -0.4929 },
    ],
    half_life_s: 1.8,
    break_even_delay_s: 4.5,
    p90_delay_s: 2,
    edge_at_p90: 0.0028,
  },
  capacity: {
    points: [
      { x: 0.025, trades: 142, net_pnl: 0.8642, edge: 0.006086, retained: 1 },
      { x: 0.05, trades: 142, net_pnl: 1.633, edge: 0.0115, retained: 1.8896 },
      { x: 0.1, trades: 142, net_pnl: 1.704, edge: 0.012, retained: 1.9717 },
      { x: 0.2, trades: 139, net_pnl: 0.278, edge: 0.002, retained: 0.3286 },
      { x: 0.4, trades: 133, net_pnl: -2.394, edge: -0.018, retained: -2.9576 },
    ],
    edge_per_unit: [0.24344, 0.23, 0.12, 0.01, -0.045],
    best_size: 0.1,
    max_profitable_size: 0.22,
  },
  variants: { tried: 48, confidence: 0.95, passes: false, deflated, deflated_stressed_p90: { ...deflated, sharpe: 0.0164, dsr: 0.0412 } },
  tail,
  tail_stressed_p90: { ...tail, mean_pnl: 0.000713, expected_pnl_per_trade: -0.000294, expected_net_pnl: -0.0376, break_even_loss_rate: 0.0071 },
  missed_vs_filled: {
    filled: { trades: 142, wins: 71, net_pnl: 0.8642, win_rate: 0.5, mean_pnl: 0.006086, std_pnl: 0.0412, sharpe_per_trade: 0.1477, max_drawdown: 0.3105, break_even_cost_per_round_trip: 0.006086 },
    missed: { trades: 6, wins: 4, net_pnl: 0.0521, win_rate: 0.6667, mean_pnl: 0.008683, std_pnl: 0.03, sharpe_per_trade: 0.2894, max_drawdown: 0.012, break_even_cost_per_round_trip: 0.008683 },
    fill_rate: 0.9595,
    mean_difference: 0.002597,
    welch_t: 0.21,
    missed_better: true,
    failed_entries: 6,
    unmatched: 0,
  },
  break_even_cost_per_round_trip: 0.006086,
  profit: { sol: 0.8642, sol_trades: 142, usdc: 196.38, usdc_trades: 142, note: null },
  universe: {
    pools: 24,
    tokens: 21,
    selection: 'Hot PumpSwap pools on 2026-12-06 that passed every screen rule',
    caveat: 'Chosen after the fact from pools that were still trading: the ones that died are missing, so results lean optimistic.',
  },
}

/** The same report judged in USDC: the capacity curve's x stays SOL. */
export const reportUsdc: HonestReport = { ...report, currency: 'USDC' }

const entrantPolicies: EntrantPolicy[] = gbdtDetail.policies.map(({ name, version, hash, state }) => ({ name, version, hash, state }))

const bound: MeanBound = { trades: 23, mean: -0.000935, std_error: 0.0061, confidence: 0.95, lower: -0.011409 }

/** The promotion rule's verdict, as the hourly pass stores it. */
export const promotion: Promotion = {
  verdict: 'too_few_trades',
  eligible: false,
  passes: false,
  reason: '23 closed trades; judged from 30',
  closed_trades: 23,
  min_trades: 30,
  days: 1.2,
  min_days: 2,
  bound,
  tail_rate: 0.01,
  lower_after_tail: -0.012295,
  incumbent: null,
  incumbent_after_tail: null,
}

/** Standings after the hourly pass. */
export const standings: Standings = {
  trades: 23,
  wins: 11,
  days: 1.2,
  entered_at: '2026-12-06T14:05:00Z',
  pnl: { sol: -0.0215, usdc: -4.89 },
  net: -0.0215,
  currency: 'SOL',
  stressed_p90: {
    sol: 0.1874,
    usdc: 42.59,
    delay_s: 2,
    from: usAt(2026, 12, 6) + 50_700e6,
    to: usAt(2026, 12, 7) + 36_000e6,
    computed_at: '2026-12-07T10:00:03Z',
    error: null,
    currency: 'sol',
    trades: 21,
    summary: { ...stressedSummary, trades: 21 },
    incumbent: null,
  },
  eligible: false,
  eligibility: '23 of 30 closed trades, 1.2 of 2 days',
  promotion,
  demotion: null,
}

/** A trial model in the tournament, as `tournament_overview` sends it. */
export const entrant: Entrant = {
  ...models.models[0],
  kind: 'model',
  subject: `model:${GBDT}`,
  policies: entrantPolicies,
  standings,
  report,
}

/** A rule-search candidate: no model, so `hash` is null and it has no detail page. */
export const searchEntrant: Entrant = {
  hash: null,
  name: null,
  format: 'rules',
  stage: 'trial',
  stage_at: '2026-12-07T08:00:00Z',
  imported_by: 'agent:lab-1',
  search_id: 'srch-4f2a91c07e3b',
  proposal: 21,
  kind: 'search',
  subject: 'policy:momentum-search-c7',
  policies: [{ name: 'momentum-search-c7', version: 1, hash: 'c7'.repeat(32), state: 'active' }],
  report: { ...reportUsdc, subject: { kind: 'policy', name: 'momentum-search-c7' } },
  standings: {
    ...standings,
    trades: 41,
    wins: 24,
    days: 2.3,
    entered_at: '2026-12-04T23:00:00Z',
    pnl: { sol: 0.0466, usdc: 10.6 },
    net: 0.0466,
    eligible: true,
    eligibility: '41 of 30 closed trades, 2.3 of 2 days: eligible',
    promotion: { ...promotion, verdict: 'passes', eligible: true, passes: true, closed_trades: 41, days: 2.3, reason: 'stressed lower bound 0.000412 after the tail, above zero' },
  },
}

/** A model the hourly pass demoted back to trial: until the next pass its
 * `promotion` is the demotion check's verdict. */
export const demotedEntrant: Entrant = {
  ...models.models[1],
  stage: 'trial',
  kind: 'model',
  subject: `model:${RULES}`,
  policies: [],
  standings: {
    ...standings,
    trades: 64,
    days: 5.1,
    eligible: true,
    eligibility: '64 of 30 closed trades, 5.1 of 2 days: eligible',
    promotion: { demoted: true, reason: 'stressed mean per trade since promotion is below zero' },
  },
}

const rules = {
  min_trades: 30,
  min_days: 2,
  confidence: 0.95,
  tail_loss_rate: 0.01,
  p90_delay_s: 2,
  stressed: STRESS_LINES,
}

/** Before the first hourly pass: live standings, no stressed replay, no verdict. */
export const tournamentBare: Tournament = {
  mode: 'paper',
  max_entrants: 6,
  places_taken: 1,
  currency: 'SOL',
  rules,
  incumbent: null,
  entrants: [{ ...entrant, report: undefined, standings: { ...standings, stressed_p90: null, promotion: null } }],
  promoted: [],
}

export const tournament: Tournament = {
  mode: 'paper',
  max_entrants: 6,
  places_taken: 3,
  currency: 'SOL',
  rules,
  incumbent: { policy: 'momentum' },
  entrants: [entrant, searchEntrant, demotedEntrant],
  promoted: [],
}

export const venues: VenueReport = {
  venues: [
    { dex: 'raydium', venue: null, support: 'none', tokens: 14, canonical_tokens: 11, pools: 19, pools_known: 41, volume_h24_usd: 18_400_000, depth_usd: 6_250_000 },
    { dex: 'pumpswap', venue: 'pumpswap', support: 'exact', tokens: 21, canonical_tokens: 12, pools: 24, pools_known: 30, volume_h24_usd: 9_820_000, depth_usd: 2_140_000 },
    { dex: 'meteora-damm-v2', venue: null, support: 'none', tokens: 6, canonical_tokens: 3, pools: 7, pools_known: 18, volume_h24_usd: 2_310_000, depth_usd: 880_000 },
    { dex: 'orca', venue: 'orca', support: 'external', tokens: 2, canonical_tokens: 0, pools: 2, pools_known: 9, volume_h24_usd: 410_000, depth_usd: 300_500 },
  ],
  tokens: 38,
  pools: 98,
  screen: '5e1d9a7c3b2f8e6d',
  rules_left_out: ['canonical'],
  refresh_cost: { credits_24h: 312, calls_24h: 312, credits_today: 141, calls_today: 141, client: 'pools' },
  dexes: [],
  hop_quotes: [
    {
      venue: 'jupiter',
      mint_in: 'So11111111111111111111111111111111111111112',
      mint_out: 'EPjFWdd5AufqSSqeM2qN1xzybapC8G4wEGGkZwyTDt1v',
      amount_in: '1000000000',
      amount_out: '227410000',
      min_out: '226273000',
      slippage_bps: 50,
      context_slot: 389000123,
      price_impact_pct: 0.0012,
      route_label: 'Whirlpool',
      valid_for_us: 30000000,
      event_time: '2026-12-07T12:00:00Z',
      available_at: '2026-12-07T12:00:00.2Z',
      evidence: null,
      age_s: 12,
      stale: false,
    },
  ],
  hop_note: 'Jupiter quotes for the SOL/USDC hop: an external route, not modelled.',
  source: 'Pool, DEX and market data: CoinGecko. Hop quotes: Jupiter.',
}

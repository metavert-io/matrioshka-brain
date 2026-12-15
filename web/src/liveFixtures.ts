// Fixtures for the Live view: shapes the brain sends (mb-mandate-view/1,
// mb-shadow/1) and the calibration ledger's documented type, used by the
// unit tests, the Playwright checks and, for the ledger, the panel itself
// until 6.10 brings its API.
import type { CalibrationLedger, CalibrationPair, Gates, Leg, MandateView, ShadowReport } from './live.ts'

export const OWNER = 'BrLnkXNnuuN5bTmuZx7xEmTfUPfRAQhAtafnRzqA5hpm'
export const SESSION = 'Ama5GvWfwq9gpPvgFCSd6bp2tJ4n7ivSgvHE3m1DnrCw'
export const CONFIG = '7mJb6PQoWqVZgMUnSJRtYoTXpfKZK1vxQ1e5vtE1p8TJ'
export const WALLET = '9xQeWvG816bUx9EPjHmaT23yvVM2ZWbrrpZb9PusVFin'
export const USDC = 'EPjFWdd5AufqSSqeM2qN1xzybapC8G4wEGGkZwyTDt1v'
export const CAL = 'CAL7gZ2bVbqK9cXy6mVq1Wb5nT8uPz3rHs4dYfEw2kJx'

const network = { name: 'devnet', label: 'DEVNET', public_rpc: 'https://api.devnet.solana.com', chain: 'solana:devnet' } as const

const defaults = {
  sol_per_window: 0.5,
  window_hours: 24,
  tokens: [{ mint: USDC, symbol: 'USDC', amount: 75 }],
  programs: [
    { name: 'PumpSwap', id: 'pAMMBay6oceH9fJKBRHGP5D4bD4sWpmSwMn52FMfXEA' },
    { name: 'Jupiter', id: 'JUP6LkbZbjS1jKKwapdHNy74zcZ3tLUZoi5QNyVTaV4' },
  ],
  max_tokens_create: 5,
  max_tokens_change: 6,
  wallet_reserve_lamports: 890_880,
}

const programs = ['PumpSwap', 'Jupiter', 'Token', 'Token-2022', 'Associated Token', 'Compute Budget', 'System'].map((name, i) => ({ id: `Prog${i}`, name }))

const signerUp = {
  running: true,
  session_key: SESSION,
  mandate: null,
  left: { lamports: 500_000_000, quote: {} },
  error: null,
}

/** No Swig wallet yet; the signer runs. */
export const mandateEmpty: MandateView = {
  format: 'mb-mandate-view/1',
  configured: true,
  network,
  signer: signerUp,
  owner: null,
  swig: null,
  in_sync: false,
  history: [],
  pending: 0,
  defaults,
  note: 'The Swig wallet holds the brain’s money; your wallet stays its owner and signs every change.',
}

/** A wallet with the brain's role: 0.12 SOL of 0.5 used today, a calibration token listed. */
export const mandateLive: MandateView = {
  ...mandateEmpty,
  owner: OWNER,
  in_sync: true,
  swig: {
    config: CONFIG,
    wallet: WALLET,
    exists: true,
    slot: 320_000_000,
    balance_lamports: 312_500_000,
    brain_role: 3,
    roles: [
      { id: 0, kind: 'owner', authority: OWNER, all: true, programs: [], sol: null, tokens: [] },
      {
        id: 3,
        kind: 'brain',
        authority: SESSION,
        all: false,
        programs,
        sol: { limit: 500_000_000, left: 380_000_000, window_slots: 216_000, last_reset: 319_990_000 },
        tokens: [
          { mint: 'So11111111111111111111111111111111111111112', symbol: 'SOL', decimals: 9, limit: 500_000_000, left: 380_000_000, window_slots: 216_000, last_reset: 319_990_000 },
          { mint: USDC, symbol: 'USDC', decimals: 6, limit: 75_000_000, left: 75_000_000, window_slots: 216_000, last_reset: 0 },
          { mint: CAL, symbol: 'CAL', decimals: 6, limit: 1_000_000_000, left: 400_000_000, window_slots: 216_000, last_reset: 319_990_000 },
        ],
      },
    ],
  },
  history: [{ at: '2026-12-07T15:02:11Z', signature: '5sig'.padEnd(88, 'x'), action: 'create', summary: 'Create the Swig wallet and give the brain its limits', status: 'landed', error: null }],
}

export const mandateOff: MandateView = { format: 'mb-mandate-view/1', configured: false, reason: 'no RPC for devnet: set HELIUS_API_KEY or MB_MANDATE_RPC_URL' }

const dist = (n: number, p50: number | null, p90: number | null) => ({ n, p50, p90, mean: p50, min: p50, max: p90 })

const row = (i: number, outcome: string, why: string, paperOut: number, simOut: number | null): ShadowReport['recent'][number] => ({
  intent: 4000 + i,
  decided_us: 1_765_100_000_000_000 + i * 60_000_000,
  policy: 'momentum',
  instrument: 7,
  side: i % 2 ? 'sell' : 'buy',
  reason: 'entry',
  simulated_at: new Date(Date.UTC(2026, 11, 7, 14, i)).toISOString(),
  outcome,
  why,
  detail: '',
  simulated_as: 'payer',
  paper_ok: true,
  paper_failure: '',
  paper_in: 20_000_000,
  paper_out: paperOut,
  paper_fees: 50_000,
  sim_in: simOut == null ? null : 20_000_000,
  sim_out: simOut,
  sim_fees: simOut == null ? null : 50_500,
  balance_change: null,
  out_diff_bps: simOut == null ? null : ((simOut - paperOut) / paperOut) * 1e4,
  fees_diff_bps: simOut == null ? null : 100,
  compute_units: simOut == null ? null : 98_000,
  compute_limit: 200_000,
  intent_slot: 320_000_000 + i,
  sim_slot: simOut == null ? null : 320_000_004 + i,
  rpc_calls: 2,
})

export const shadow: ShadowReport = {
  format: 'mb-shadow/1',
  mode: 'paper',
  note: 'Shadow mode: paper intents built as real transactions and simulated on mainnet; nothing is signed or sent. The chain is read when the shadow runs, after the decision.',
  window_hours: 168,
  shadowed: 10,
  simulated: 7,
  ok: 4,
  failed: 3,
  success_rate: 4 / 7,
  failures: { ExceededSlippage: 2, 'custom:6023': 1 },
  skipped: { budget: 1, no_holder: 1 },
  errors: { rpc: 1 },
  disagreements: 2,
  out_diff_bps: dist(4, -50, 100),
  abs_out_diff_bps: dist(4, 50, 200),
  fees_diff_bps: dist(4, 100, 100),
  compute_units: dist(7, 98_000, 100_000),
  slot_lag: dist(7, 4, 6),
  rpc_calls: 20,
  recent: [row(0, 'ok', '', 1_000_000, 1_010_000), row(1, 'failed', 'ExceededSlippage', 1_000_000, null), row(2, 'skipped', 'budget', 1_000_000, null)],
  state: { enabled: true, off_reason: '', per_hour: 20, last_hour: 3, last_error: null },
}

export const shadowEmpty: ShadowReport = {
  ...shadow,
  shadowed: 0,
  simulated: 0,
  ok: 0,
  failed: 0,
  success_rate: null,
  failures: {},
  skipped: {},
  errors: {},
  disagreements: 0,
  out_diff_bps: dist(0, null, null),
  abs_out_diff_bps: dist(0, null, null),
  fees_diff_bps: dist(0, null, null),
  compute_units: dist(0, null, null),
  slot_lag: dist(0, null, null),
  rpc_calls: 0,
  recent: [],
  state: { enabled: false, off_reason: 'MB_SHADOW_PAYER not set', per_hour: 20, last_hour: 0, last_error: null },
}

const leg = (entry_ok: boolean | null, landing_ms: number | null, slippage: number | null, network: number | null, pnl: number | null, exit: string | null, failure: string | null = null): Leg => ({
  entry_ok,
  failure,
  landing_us: landing_ms == null ? null : landing_ms * 1000,
  slippage_bps: slippage,
  network_lamports: network,
  pnl_lamports: pnl,
  exit_reason: exit,
})

const DAY = Date.UTC(2026, 11, 10, 9) * 1000
const pair = (i: number, live: Leg, paper: Leg): CalibrationPair => ({
  decided_at: DAY + i * 420_000_000,
  pool: [7, 12, 31][i % 3],
  live,
  paper,
  shortfall_lamports: live.pnl_lamports != null && paper.pnl_lamports != null ? live.pnl_lamports - paper.pnl_lamports : null,
})

/** The ledger as GET /api/calibration sends it: five live trades with their twins. */
export const calibration: CalibrationLedger = {
  format: 'mb-calibration/1',
  basis: 'live',
  trades: 5,
  pairs: [
    pair(0, leg(true, 620, -18, 12_000, -150_000, 'max_hold'), leg(true, 800, -25, 15_000, -100_000, 'max_hold')),
    pair(1, leg(true, 540, -22, 11_500, 40_000, 'take_profit'), leg(true, 800, -25, 15_000, 60_000, 'take_profit')),
    pair(2, leg(true, 1_480, -64, 31_000, -420_000, 'stop_loss'), leg(true, 800, -25, 15_000, -200_000, 'stop_loss')),
    pair(3, leg(false, null, null, 5_000, null, null, 'not_landed'), leg(true, 800, -25, 15_000, -90_000, 'max_hold')),
    pair(4, leg(null, null, null, null, null, null), leg(null, null, null, null, null, null)),
  ],
  fit: {
    landing: { seed: 1, delay_us: [400_000, 1_200_000, 4_000_000, 12_000_000], fail_bps: 1500, fail_per_move_bps: 300, impact_half_life_us: 0, exit_sandwich_bps: 100, no_chasing: true },
    costs: { base_fee: 5_000, priority_default: 200_000, priority_percentile: 90, tip: 1_000_000, token_account_rent: 2_039_280 },
    note: {
      live_entries_filled: 3,
      live_entries_attempted: 4,
      not_landed: 1,
      delay_quantiles_from_data: false,
      fail_rate_from_data: false,
      mean_shortfall_lamports: -76_666.7,
      costs: 'network costs stay at the pessimistic defaults until per-transaction fees are broken out by the executor',
    },
  },
  load_with: "MB_LANDING_JSON='<fit.landing>' MB_COSTS_JSON='<fit.costs>' on the engine",
}

export const calibrationEmpty: CalibrationLedger = { ...calibration, trades: 0, pairs: [], fit: { ...calibration.fit, note: { ...calibration.fit.note, live_entries_filled: 0, live_entries_attempted: 0, not_landed: 0, mean_shortfall_lamports: null } } }

export const gates: Gates = {
  all_pass: false,
  gates: [
    { gate: 'live', pass: true, detail: 'the engine trades live, with a signer and a mandate' },
    { gate: 'shadow', pass: false, detail: '12 paper decisions simulated on mainnet in the last day, 92% would succeed (need 20 and 90%)' },
    { gate: 'devnet', pass: false, detail: 'no devnet run recorded (setting calibration.devnet_signature)' },
  ],
  note: "Starting the calibration trades is the owner's (POST /api/calibrate with confirm, or mb calibrate live).",
}

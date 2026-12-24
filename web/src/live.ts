// The Live view's data: the mandate (GET /api/mandate, mb-mandate-view/1),
// shadow mode's agreement report (GET /api/shadow, mb-shadow/1), the
// calibration ledger (GET /api/calibration, mb-calibration/1) and its gates
// (GET /api/calibration/gates). Pure functions only, so `node --test` runs
// them without a browser or a wallet.

export const LAMPORTS = 1e9

// ---- the mandate ----

export type Network = { name: 'devnet' | 'mainnet' | 'localnet'; label: string; public_rpc: string; chain: string }

export type RoleLimit = { limit: number; left: number; window_slots: number; last_reset: number }
export type TokenRoleLimit = RoleLimit & { mint: string; symbol: string; decimals: number }

export type Role = {
  id: number
  kind: 'owner' | 'brain' | 'other'
  authority: string | null
  all: boolean
  programs: { id: string | null; name: string }[]
  sol: RoleLimit | null
  tokens: TokenRoleLimit[]
}

export type SwigState = {
  config: string
  wallet: string
  exists?: boolean
  slot?: number
  balance_lamports?: number
  brain_role?: number | null
  roles?: Role[]
  error?: string
}

export type MandateJson = {
  schema: string
  mode: 'swig' | 'direct'
  swig: string | null
  wallet: string | null
  role_id: number | null
  session_key: string | null
  programs: { name: string; id: string }[]
  window_slots: number
  local_window_secs: number
  sol_out_per_window: number
  quote_assets: { symbol: string; mint: string; decimals: number; per_window: number }[]
}

export type SignerView = {
  running: boolean
  session_key: string | null
  mandate: MandateJson | null
  left: { lamports: number; quote: Record<string, number> } | null
  error: string | null
}

export type HistoryEntry = { at: string; signature: string; action: string | null; summary: string | null; status: string; error: string | null }

export type MandateView =
  | { format: 'mb-mandate-view/1'; configured: false; reason: string }
  | {
      format: 'mb-mandate-view/1'
      configured: true
      network: Network
      signer: SignerView
      owner: string | null
      swig: SwigState | null
      in_sync: boolean
      history: HistoryEntry[]
      pending: number
      defaults: {
        sol_per_window: number
        window_hours: number
        tokens: { mint: string; symbol: string; amount: number }[]
        programs: { name: string; id: string }[]
        max_tokens_create: number
        max_tokens_change: number
        wallet_reserve_lamports: number
      }
      note: string
    }

export type Action = 'create' | 'update' | 'revoke' | 'fund' | 'withdraw'

export type TxRequest = {
  action: Action
  owner: string
  limits?: { sol_per_window: number; window_hours?: number; tokens: { mint: string; amount: number; symbol?: string }[] }
  lamports?: number
}

export type TxResponse = {
  action: Action
  network: string
  tx: string
  bytes: number
  message: string
  summary: string
  lines: string[]
  swig: { config: string; wallet: string }
  last_valid_block_height: number
}

export type SentResponse = {
  signature: string
  status: 'landed' | 'failed' | 'not_landed' | 'unknown'
  error: string | null
  action: Action | null
  summary: string | null
  mandate_written: boolean
  signer_reloaded: boolean
  note: string | null
  view: MandateView
}

/** The engine's live executor (status.engine.stats.live). */
export type LiveExecStats = {
  state: 'off' | 'ok' | 'mismatch' | 'degraded' | string
  detail: string
  in_flight: number
  unresolved: number
  sent: number
  landed: number
  failed: number
  not_landed: number
  unknown: number
  mismatches: { asset: string; expected: number; found: number }[]
  reconciled_at: number
}

const solFmt = new Intl.NumberFormat('en-US', { maximumFractionDigits: 4 })
const unitFmt = new Intl.NumberFormat('en-US', { maximumFractionDigits: 6 })

/** 0.5 SOL, 1,250 SOL. */
export const solAmount = (lamports: number) => `${solFmt.format(lamports / LAMPORTS)} SOL`

const feeFmt = new Intl.NumberFormat('en-US', { maximumSignificantDigits: 3 })

/** Fees are thousands of lamports: three significant digits, 0.000012 SOL. */
export const feeAmount = (lamports: number) => `${feeFmt.format(lamports / LAMPORTS)} SOL`

/** A raw token amount in its own units: 75 (USDC, 6 decimals). */
export const tokenAmount = (raw: number, decimals: number) => unitFmt.format(raw / 10 ** decimals)

/** SOL typed by the owner → lamports (null when it isn't a positive amount). */
export function toLamports(sol: string | number): number | null {
  const v = typeof sol === 'number' ? sol : Number(sol.trim())
  if (!Number.isFinite(v) || v <= 0) return null
  return Math.round(v * LAMPORTS)
}

/** Explorer links name the cluster (devnet) or none (mainnet). */
export function explorer(kind: 'address' | 'tx', id: string, network: Network['name']): string {
  const q = network === 'mainnet' ? '' : network === 'devnet' ? '?cluster=devnet' : '?cluster=custom'
  return `https://explorer.solana.com/${kind}/${encodeURIComponent(id)}${q}`
}

/** A window in slots, in words: "day", "12 hours". */
export function windowWords(slots: number): string {
  const hours = (slots * 0.4) / 3600
  if (Math.abs(hours - 24) < 0.01) return 'day'
  return `${Math.round(hours * 10) / 10} hours`
}

/** One row of the limits table: what may leave per window, and what's left now. */
export type LimitRow = { key: string; label: string; perWindow: string; left: string; used: number; limit: number; window: string }

/** The brain's role as table rows: SOL first, then each token. */
export function limitRows(role: Role | null | undefined): LimitRow[] {
  if (!role) return []
  const rows: LimitRow[] = []
  if (role.sol) {
    rows.push({
      key: 'sol',
      label: 'SOL out',
      perWindow: solAmount(role.sol.limit),
      left: solAmount(role.sol.left),
      used: role.sol.limit - role.sol.left,
      limit: role.sol.limit,
      window: windowWords(role.sol.window_slots),
    })
  }
  for (const t of role.tokens) {
    const wsol = t.mint === WSOL
    rows.push({
      key: t.mint,
      label: wsol ? 'Wrapped SOL out' : `${t.symbol} out`,
      perWindow: wsol ? solAmount(t.limit) : `${tokenAmount(t.limit, t.decimals)} ${t.symbol}`,
      left: wsol ? solAmount(t.left) : `${tokenAmount(t.left, t.decimals)} ${t.symbol}`,
      used: t.limit - t.left,
      limit: t.limit,
      window: windowWords(t.window_slots),
    })
  }
  return rows
}

export const WSOL = 'So11111111111111111111111111111111111111112'

/** A view and a time on one monotonic clock (`performance.now()`). */
export type Stamped<T> = { view: T; at: number }

/**
 * The mandate view to show. `poll`: the 10 s poll's latest, stamped with
 * when it was asked for; `fresh`: the one the owner's last action returned,
 * stamped with when it arrived. The action's answer wins until a poll asked
 * after it arrived comes back; a poll already on its way may have been
 * answered before the action and never replaces it.
 */
export function newestView<T>(poll: Stamped<T> | null, fresh: Stamped<T> | null): T | null {
  if (!fresh) return poll?.view ?? null
  if (!poll || poll.at <= fresh.at) return fresh.view
  return poll.view
}

/** The brain's role on chain, if it has one. */
export function brainRole(v: MandateView | null): Role | null {
  if (!v?.configured || !v.swig?.roles) return null
  return v.swig.roles.find((r) => r.kind === 'brain') ?? null
}

/** The limits form: SOL per window, the window, and the token list. */
export type LimitsForm = { sol: string; hours: string; tokens: { mint: string; symbol: string; amount: string }[] }

/** The form starts from the role on chain, else the defaults. */
export function formFrom(v: MandateView | null): LimitsForm {
  if (!v?.configured) return { sol: '0.5', hours: '24', tokens: [] }
  const r = brainRole(v)
  if (r?.sol) {
    return {
      sol: String(r.sol.limit / LAMPORTS),
      hours: String(Math.round(((r.sol.window_slots * 0.4) / 3600) * 100) / 100),
      tokens: r.tokens.filter((t) => t.mint !== WSOL).map((t) => ({ mint: t.mint, symbol: t.symbol, amount: String(t.limit / 10 ** t.decimals) })),
    }
  }
  return {
    sol: String(v.defaults.sol_per_window),
    hours: String(v.defaults.window_hours),
    tokens: v.defaults.tokens.map((t) => ({ mint: t.mint, symbol: t.symbol, amount: String(t.amount) })),
  }
}

const BASE58 = /^[1-9A-HJ-NP-Za-km-z]{32,44}$/

/** The form as a request's limits, or the first problem in plain words. */
export function limitsFromForm(f: LimitsForm, maxTokens: number): { ok: true; limits: NonNullable<TxRequest['limits']> } | { ok: false; error: string } {
  const sol = Number(f.sol.trim())
  if (!Number.isFinite(sol) || sol <= 0) return { ok: false, error: 'SOL per window must be a positive amount.' }
  const hours = Number(f.hours.trim())
  if (!Number.isFinite(hours) || hours < 1 || hours > 720) return { ok: false, error: 'The window must be 1 to 720 hours.' }
  const tokens: { mint: string; amount: number; symbol?: string }[] = []
  const seen = new Set<string>()
  for (const t of f.tokens) {
    const mint = t.mint.trim()
    if (!mint && !t.amount.trim()) continue
    if (!BASE58.test(mint)) return { ok: false, error: `“${mint || '(empty)'}” is not a token mint address.` }
    if (mint === WSOL) return { ok: false, error: 'Wrapped SOL follows the SOL limit; list other tokens only.' }
    if (seen.has(mint)) return { ok: false, error: `${mint.slice(0, 4)}… is listed twice.` }
    seen.add(mint)
    const amount = Number(t.amount.trim())
    if (!Number.isFinite(amount) || amount <= 0) return { ok: false, error: `The amount for ${t.symbol.trim() || mint.slice(0, 4) + '…'} must be positive.` }
    tokens.push({ mint, amount, ...(t.symbol.trim() ? { symbol: t.symbol.trim() } : {}) })
  }
  if (tokens.length > maxTokens) return { ok: false, error: `At most ${maxTokens} tokens fit in one transaction.` }
  return { ok: true, limits: { sol_per_window: sol, window_hours: hours, tokens } }
}

/** What the result of `sent` means, in a few words, and how it looks. */
export function sentWords(r: Pick<SentResponse, 'status' | 'signer_reloaded' | 'note'>): { health: 'good' | 'warning' | 'critical'; text: string } {
  switch (r.status) {
    case 'landed':
      return {
        health: r.signer_reloaded ? 'good' : 'warning',
        text: r.signer_reloaded ? 'Done. The signer has the new mandate.' : `Done on chain. ${r.note ?? 'The signer has not picked it up yet.'}`,
      }
    case 'failed':
      return { health: 'critical', text: r.note ?? 'It landed and failed.' }
    case 'not_landed':
      return { health: 'critical', text: r.note ?? "It didn't land." }
    default:
      return { health: 'warning', text: r.note ?? 'Not confirmed yet.' }
  }
}

// ---- shadow mode (mb-shadow/1) ----

export type Dist = { n: number; p50: number | null; p90: number | null; mean: number | null; min: number | null; max: number | null }

export type ShadowRow = {
  intent: number
  decided_us: number
  policy: string
  instrument: number
  side: string
  reason: string
  simulated_at: string
  outcome: 'ok' | 'failed' | 'skipped' | 'error' | string
  why: string
  detail: string
  simulated_as: string
  paper_ok: boolean
  paper_failure: string
  paper_in: number
  paper_out: number
  paper_fees: number
  sim_in: number | null
  sim_out: number | null
  sim_fees: number | null
  balance_change: number | null
  out_diff_bps: number | null
  fees_diff_bps: number | null
  compute_units: number | null
  compute_limit: number | null
  intent_slot: number
  sim_slot: number | null
  rpc_calls: number
}

export type ShadowReport = {
  format: 'mb-shadow/1'
  mode: 'paper'
  note: string
  window_hours: number
  shadowed: number
  simulated: number
  ok: number
  failed: number
  success_rate: number | null
  failures: Record<string, number>
  skipped: Record<string, number>
  errors: Record<string, number>
  disagreements: number
  out_diff_bps: Dist
  abs_out_diff_bps: Dist
  fees_diff_bps: Dist
  compute_units: Dist
  slot_lag: Dist
  rpc_calls: number
  recent: ShadowRow[]
  state?: { enabled: boolean; off_reason: string; per_hour: number; last_hour: number; last_error: string | null }
}

const bpsFmt = new Intl.NumberFormat('en-US', { maximumFractionDigits: 1, signDisplay: 'exceptZero' })
const absFmt = new Intl.NumberFormat('en-US', { maximumFractionDigits: 1 })
const intFmt = new Intl.NumberFormat('en-US', { maximumFractionDigits: 0 })

/** bps, signed: +12.5 bps; absolute ones unsigned. */
export const bps = (v: number | null | undefined, signed = true) => (v == null ? '–' : `${(signed ? bpsFmt : absFmt).format(v)} bps`)

/** The agreement table: one row per measure, p50 and p90. */
export function agreementRows(r: ShadowReport): { label: string; n: number; p50: string; p90: string }[] {
  const row = (label: string, d: Dist, f: (v: number | null) => string) => ({ label, n: d.n, p50: f(d.p50), p90: f(d.p90) })
  const n = (v: number | null) => (v == null ? '–' : intFmt.format(v))
  return [
    row('Out amount, chain vs paper', r.out_diff_bps, (v) => bps(v)),
    row('Out amount, size of the gap', r.abs_out_diff_bps, (v) => bps(v, false)),
    row('Pool fees, chain vs paper', r.fees_diff_bps, (v) => bps(v)),
    row('Compute units', r.compute_units, n),
    row('Slots from decision to simulation', r.slot_lag, n),
  ]
}

/** Counts by reason as bars, largest first; `share` is of the largest. */
export function reasonBars(counts: Record<string, number>): { reason: string; count: number; share: number }[] {
  const rows = Object.entries(counts)
    .filter(([, c]) => c > 0)
    .sort((a, b) => b[1] - a[1] || a[0].localeCompare(b[0]))
  const max = rows[0]?.[1] ?? 0
  return rows.map(([reason, count]) => ({ reason, count, share: max > 0 ? count / max : 0 }))
}

/** A success rate as shown: 57.1%. */
export const rate = (v: number | null) => (v == null ? '–' : `${absFmt.format(v * 100)}%`)

// ---- the calibration ledger (6.10: GET /api/calibration, mb-calibration/1) ----

/** One side of a calibration trade: the live trade or its paper twin. */
export type Leg = {
  /** The entry filled (true), failed (false), or hasn't resolved (null). */
  entry_ok: boolean | null
  failure: string | null
  /** Decision to fill, µs. */
  landing_us: number | null
  slippage_bps: number | null
  /** Network costs the trade paid, lamports. */
  network_lamports: number | null
  pnl_lamports: number | null
  exit_reason: string | null
}

/** A live trade beside its paper twin, decided at the same moment. */
export type CalibrationPair = {
  /** µs. */
  decided_at: number
  /** The pool's instrument id. */
  pool: number | null
  live: Leg
  paper: Leg
  /** Live P&L less paper P&L, lamports (negative: reality cost more). */
  shortfall_lamports: number | null
}

export type LandingFit = {
  seed: number
  /** p10, p50, p90, p99, µs. */
  delay_us: [number, number, number, number]
  fail_bps: number
  fail_per_move_bps: number
  impact_half_life_us: number
  exit_sandwich_bps: number
  no_chasing: boolean
}

export type CostFit = { base_fee: number; priority_default: number; priority_percentile: number; tip: number; token_account_rent: number }

export type CalibrationLedger = {
  format: 'mb-calibration/1'
  basis: 'live'
  trades: number
  pairs: CalibrationPair[]
  fit: {
    landing: LandingFit
    costs: CostFit
    note: {
      live_entries_filled: number
      live_entries_attempted: number
      not_landed: number
      delay_quantiles_from_data: boolean
      fail_rate_from_data: boolean
      mean_shortfall_lamports: number | null
      costs?: string
    }
  }
  load_with?: string
}

export type Gate = { gate: 'live' | 'shadow' | 'devnet' | string; pass: boolean; detail: string }
export type Gates = { all_pass: boolean; gates: Gate[]; note: string }

const msFmt = new Intl.NumberFormat('en-US', { maximumFractionDigits: 0 })

/** µs as ms: 640 ms; null as a dash. */
export const ms = (us: number | null | undefined) => (us == null ? '–' : `${msFmt.format(us / 1000)} ms`)

/** Signed lamports in SOL: +0.0012 SOL, -0.00042 SOL. */
export function signedSol(lamports: number | null | undefined): string {
  if (lamports == null) return '–'
  const s = feeAmount(Math.abs(lamports))
  return lamports > 0 ? `+${s}` : lamports < 0 ? `-${s}` : s
}

/** How an entry went: Filled, Not landed, Failed (reason), Open. */
export function entryWords(l: Leg): string {
  if (l.entry_ok === true) return 'Filled'
  if (l.entry_ok === false) return l.failure === 'not_landed' ? 'Not landed' : `Failed${l.failure ? ` (${l.failure})` : ''}`
  return 'Pending'
}

export type LedgerSummary = { pairs: number; attempted: number; filled: number; notLanded: number; landingP50: number | null; landingP90: number | null; networkLamports: number; shortfallMean: number | null }

/** The ledger's headline figures (live side). */
export function ledgerSummary(l: CalibrationLedger): LedgerSummary {
  const live = l.pairs.map((p) => p.live)
  const landing = live.filter((x) => x.entry_ok === true && x.landing_us != null).map((x) => x.landing_us as number)
  return {
    pairs: l.trades,
    attempted: l.fit.note.live_entries_attempted,
    filled: l.fit.note.live_entries_filled,
    notLanded: l.fit.note.not_landed,
    landingP50: percentile(landing, 0.5),
    landingP90: percentile(landing, 0.9),
    networkLamports: live.reduce((s, x) => s + (x.network_lamports ?? 0), 0),
    shortfallMean: l.fit.note.mean_shortfall_lamports,
  }
}

/** The fitted landing model as rows; each says whether data or the pessimistic default set it. */
export function fitRows(l: CalibrationLedger): { label: string; value: string; from: 'data' | 'default' }[] {
  const f = l.fit.landing
  const n = l.fit.note
  const q = n.delay_quantiles_from_data ? 'data' : 'default'
  return [
    { label: 'Landing delay p10', value: ms(f.delay_us[0]), from: q },
    { label: 'Landing delay p50', value: ms(f.delay_us[1]), from: q },
    { label: 'Landing delay p90', value: ms(f.delay_us[2]), from: q },
    { label: 'Landing delay p99', value: ms(f.delay_us[3]), from: q },
    { label: 'Never lands', value: `${absFmt.format(f.fail_bps / 100)}%`, from: n.fail_rate_from_data ? 'data' : 'default' },
    { label: 'Network costs', value: `${feeAmount(l.fit.costs.base_fee)} a signature, tip ${feeAmount(l.fit.costs.tip)}`, from: 'default' },
  ]
}

/** Nearest-rank percentile (as the brain's reports compute it). */
export function percentile(values: number[], q: number): number | null {
  const v = values.filter((x) => Number.isFinite(x)).sort((a, b) => a - b)
  if (!v.length) return null
  const rank = Math.max(1, Math.ceil(q * v.length))
  return v[Math.min(rank, v.length) - 1]
}

/** Base64 → bytes (the unsigned transaction from the API). */
export function fromBase64(b64: string): Uint8Array {
  const s = atob(b64)
  const out = new Uint8Array(s.length)
  for (let i = 0; i < s.length; i++) out[i] = s.charCodeAt(i)
  return out
}

// The coins the brain has a map for, newest first, each with a thumbnail
// (GET /api/community/forensics/reports), and asking it to make one for a coin
// (POST /report, then GET /report/<mint> until it is ready).
import { API, FORMAT, getAnswer, isAddress, ownerToken, type Got } from './forensics.ts'

type Obj = Record<string, unknown>
const isObj = (v: unknown): v is Obj => typeof v === 'object' && v !== null && !Array.isArray(v)
const n0 = (v: unknown): number => (typeof v === 'number' && Number.isFinite(v) ? v : 0)
const text = (v: unknown, max: number): string => (typeof v === 'string' ? v.slice(0, max) : '')

export type Joined = { wallets: number; clusters: number }
export type Report = { mint: string; symbol: string | null; graduatedAt: string; buyers: number; money: Joined; together: Joined | null; bubbles: [number, number, number][] }
export type Allowance = { leftToday: number | null; perDay: number }
export type Reports = { items: Report[]; featured: string | null; you: Allowance | null }
export type RequestState = 'ready' | 'queued' | 'reading' | 'linking' | 'failed' | 'none'
export type ReportRequest = { mint: string; symbol: string | null; state: RequestState; words: string; position: number | null; you: Allowance | null }

export const REPORTS = `${API}/reports?limit=24`
export const requestPath = (mint: string) => `${API}/report/${encodeURIComponent(mint)}`

const joinedOf = (v: unknown): Joined | null => (isObj(v) ? { wallets: n0(v.wallets), clusters: n0(v.clusters) } : null)
const youOf = (v: unknown): Allowance | null => (isObj(v) ? { leftToday: typeof v.left_today === 'number' ? v.left_today : null, perDay: n0(v.per_day) } : null)
const cluster = (v: unknown) => (typeof v === 'number' && Number.isInteger(v) && v >= 0 ? v : -1)

export function reportsOf(v: unknown): Reports | null {
  if (!isObj(v) || v.format !== FORMAT || v.kind !== 'reports' || !Array.isArray(v.items)) return null
  const items = v.items
    .filter(isObj)
    .filter((r) => isAddress(r.mint))
    .slice(0, 60)
    .map((r) => ({
      mint: r.mint as string,
      symbol: text(r.symbol, 16) || null,
      graduatedAt: text(r.graduated_at, 40),
      buyers: n0(r.buyers),
      money: joinedOf(r.money) ?? { wallets: 0, clusters: 0 },
      together: joinedOf(r.together),
      bubbles: (Array.isArray(r.bubbles) ? r.bubbles : [])
        .filter(Array.isArray)
        .slice(0, 48)
        .map((b) => [Math.max(0, n0(b[0])), cluster(b[1]), cluster(b[2])] as [number, number, number]),
    }))
  const featured = isAddress(v.featured) ? v.featured : (items[0]?.mint ?? null)
  return { items, featured, you: youOf(v.requests) }
}

const STATES: RequestState[] = ['ready', 'queued', 'reading', 'linking', 'failed', 'none']
export function requestOf(v: unknown): ReportRequest | null {
  if (!isObj(v) || v.format !== FORMAT || v.kind !== 'report_request' || !isAddress(v.mint)) return null
  const state = STATES.find((s) => s === v.state)
  if (!state) return null
  return { mint: v.mint, symbol: text(v.symbol, 16) || null, state, words: text(v.words, 300), position: typeof v.position === 'number' ? v.position : null, you: youOf(v.you) }
}

/** Asks the brain to make a coin's report (or says it is there already). */
export async function askReport(mint: string, f: typeof fetch = fetch, token: string | null = ownerToken()): Promise<Got<ReportRequest>> {
  const post: typeof fetch = (url, init) =>
    f(url, { ...init, method: 'POST', headers: { 'content-type': 'application/json', ...(token ? { authorization: `Bearer ${token}` } : {}) }, body: JSON.stringify({ mint }) })
  return getAnswer(`${API}/report`, requestOf, post, token)
}

/** "just now", "40 min ago", "14 h ago", "3 days ago". */
export function agoWords(iso: string | null, now: number = Date.now()): string {
  const t = iso ? Date.parse(iso) : NaN
  if (!Number.isFinite(t)) return ''
  const m = Math.max(0, Math.round((now - t) / 60_000))
  if (m < 2) return 'just now'
  if (m < 60) return `${m} min ago`
  const h = Math.round(m / 60)
  if (h < 48) return `${h} h ago`
  return `${Math.round(h / 24)} days ago`
}

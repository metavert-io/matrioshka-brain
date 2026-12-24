// A coin's whole life (GET …/forensics/life/<mint>), as the page reads it:
// today's holders and everyone who mattered since it graduated, sized by the
// share of the supply they have (or had at their peak), the paper trails
// between them, what programs hold, and what the brain found.
import { API, isAddress, linkOf, type Link } from './forensics.ts'

export type LifeWallet = { wallet: string; now: number | null; locked: number; peak: number; bought: number; sold: number; firstAt: number | null; busy: boolean; label: string | null }
export type LifeProgram = { address: string; pct: number; name: string; kind: string }
export type LifeFinding = { kind: string; coordination: boolean; title: string; words: string; alternative: string; wallets: string[]; at: number; txs: string[]; checked: number; internal: boolean; unvalidated: boolean }
/** One of the five questions every report answers: `note` is worth a look, `unread` couldn't be read (never "clear"). */
export type LifeSignal = { key: string; title: string; value: string; state: 'clear' | 'note' | 'unread'; words: string; alternative: string; facts: { label: string; value: string }[]; wallets: string[]; txs: string[] }
export type Life = {
  mint: string
  symbol: string | null
  own: boolean
  builtAt: string | null
  headline: string
  notes: string[]
  wallets: LifeWallet[]
  programs: LifeProgram[]
  links: Link[]
  findings: LifeFinding[]
  /** Empty for a report made before the questions were. */
  signals: LifeSignal[]
}

export const lifePath = (m: string) => `${API}/life/${encodeURIComponent(m)}`

type Obj = Record<string, unknown>
const isObj = (v: unknown): v is Obj => typeof v === 'object' && v !== null && !Array.isArray(v)
const arr = (v: unknown): Obj[] => (Array.isArray(v) ? v.filter(isObj) : [])
const text = (v: unknown, n = 600): string => (typeof v === 'string' ? v.slice(0, n) : '')
const num = (v: unknown): number => (typeof v === 'number' && Number.isFinite(v) ? v : 0)
const texts = (v: unknown, n: number): string[] => (Array.isArray(v) ? v.filter((x): x is string => typeof x === 'string').slice(0, n) : [])

export function lifeOf(v: unknown): Life | null {
  if (!isObj(v) || v.kind !== 'life' || !isAddress(v.mint)) return null
  const words = isObj(v.words) ? v.words : {}
  return {
    mint: v.mint,
    symbol: text(v.symbol, 40) || null,
    own: v.own === true,
    builtAt: text(v.built_at, 40) || null,
    headline: text(words.headline),
    notes: texts(words.notes, 12).map((n) => n.slice(0, 800)),
    wallets: arr(v.wallets)
      .filter((w) => isAddress(w.wallet))
      .map((w) => ({
        wallet: w.wallet as string,
        now: typeof w.now_pct === 'number' ? num(w.now_pct) : null,
        locked: num(w.locked_pct),
        peak: num(w.peak_pct),
        bought: num(w.bought_pct),
        sold: num(w.sold_pct),
        firstAt: typeof w.first_at === 'number' ? w.first_at : null,
        busy: w.busy === true,
        label: text(w.label, 80) || null,
      })),
    programs: arr(v.programs)
      .filter((p) => isAddress(p.address))
      .map((p) => ({ address: p.address as string, pct: num(p.pct), name: text(p.name, 80), kind: text(p.kind, 40) })),
    links: arr(v.links).flatMap((l) => linkOf(l) ?? []),
    findings: arr(v.findings).map((f) => ({
      kind: text(f.kind, 40),
      coordination: f.channel === 'coordination',
      title: text(f.title, 200),
      words: text(f.words, 1200),
      alternative: text(f.alternative, 400),
      wallets: texts(f.wallets, 200).filter(isAddress),
      at: num(f.at),
      txs: texts(f.txs, 40),
      checked: num(f.checked),
      internal: f.internal === true,
      unvalidated: f.unvalidated === true,
    })),
    signals: arr(v.signals)
      .slice(0, 8)
      .map((g) => ({
        key: text(g.key, 40),
        title: text(g.title, 60),
        value: text(g.value, 60),
        state: g.state === 'clear' || g.state === 'note' ? g.state : ('unread' as const),
        words: text(g.words, 1600),
        alternative: text(g.alternative, 400),
        facts: arr(g.facts)
          .slice(0, 16)
          .map((f) => ({ label: text(f.label, 120), value: text(f.value, 160) })),
        wallets: texts(g.wallets, 40).filter(isAddress),
        txs: texts(g.txs, 12),
      })),
  }
}

/** What a wallet has now, its stakes and locks counted as its own. */
export const has = (w: LifeWallet): number => (w.now ?? 0) + w.locked

/** The wallets a view draws and how big: today's holders, or everyone at the most they held. */
export function lifeWallets(l: Life, past: boolean): { wallet: string; value: number }[] {
  return l.wallets.map((w) => ({ wallet: w.wallet, value: past ? Math.max(w.peak, has(w)) : has(w) })).filter((w) => past || w.value > 0)
}

/** A share of the supply: 6.4%, 0.65%, under 0.01%. */
export const share = (p: number): string => (p <= 0 ? '0%' : p < 0.01 ? 'under 0.01%' : `${p >= 1 ? p.toFixed(1) : p.toFixed(2)}%`)

/** A finding's wallets all still hold: it can be shown among today's holders. */
export const stillHere = (l: Life, f: LifeFinding): boolean => {
  const now = new Set(lifeWallets(l, false).map((w) => w.wallet))
  return f.wallets.every((w) => now.has(w))
}

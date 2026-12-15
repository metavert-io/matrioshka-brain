const compactFmt = new Intl.NumberFormat('en-US', { notation: 'compact', maximumFractionDigits: 1 })
const intFmt = new Intl.NumberFormat('en-US', { maximumFractionDigits: 0 })
const oneFmt = new Intl.NumberFormat('en-US', { maximumFractionDigits: 1 })

/** 1,284 under 10,000; 12.9K above. */
export const num = (v: number) => (Math.abs(v) < 10_000 ? (Math.abs(v) < 10 ? oneFmt : intFmt).format(v) : compactFmt.format(v))
export const int = (v: number) => intFmt.format(v)

export function micros(us: number) {
  if (us < 1000) return `${intFmt.format(us)} µs`
  if (us < 1_000_000) return `${oneFmt.format(us / 1000)} ms`
  return `${oneFmt.format(us / 1_000_000)} s`
}

export function nanos(ns: number) {
  return ns < 1000 ? `${intFmt.format(ns)} ns` : micros(ns / 1000)
}

export function ago(seconds: number | null) {
  if (seconds == null) return 'never'
  if (seconds < 1) return 'just now'
  if (seconds < 90) return `${Math.round(seconds)} s ago`
  if (seconds < 5400) return `${Math.round(seconds / 60)} min ago`
  return `${oneFmt.format(seconds / 3600)} h ago`
}

export function bytes(n: number) {
  if (n < 1024) return `${n} B`
  if (n < 1024 * 1024) return `${oneFmt.format(n / 1024)} KB`
  return `${oneFmt.format(n / 1024 / 1024)} MB`
}

const timeFmt = new Intl.DateTimeFormat(undefined, { hour: '2-digit', minute: '2-digit', second: '2-digit' })
export const clock = (d: Date) => timeFmt.format(d)

const dayFmt = new Intl.DateTimeFormat(undefined, { month: 'short', day: 'numeric', hour: '2-digit', minute: '2-digit' })
export const when = (d: Date) => dayFmt.format(d)

const usdCompact = new Intl.NumberFormat('en-US', { style: 'currency', currency: 'USD', notation: 'compact', maximumFractionDigits: 1 })
const usdFull = new Intl.NumberFormat('en-US', { style: 'currency', currency: 'USD', maximumFractionDigits: 2 })
const sigFmt = new Intl.NumberFormat('en-US', { maximumSignificantDigits: 4 })

/** Dollar amounts: $1.2M, $512.40. */
export const usd = (v: number | null | undefined) => (v == null ? '–' : Math.abs(v) >= 10_000 ? usdCompact.format(v) : usdFull.format(v))

/** Token prices run from $0.00000012 to $150: four significant digits. */
export const price = (v: number | null | undefined) => (v == null ? '–' : Math.abs(v) >= 1 ? usdFull.format(v) : `$${sigFmt.format(v)}`)

/** A signed percentage: +4.2%. */
export const pct = (v: number | null | undefined) => (v == null ? '–' : `${v > 0 ? '+' : ''}${oneFmt.format(v)}%`)

/** A Solana address, shortened: 4q1u…Ly8f. */
export const short = (a: string) => `${a.slice(0, 4)}…${a.slice(-4)}`

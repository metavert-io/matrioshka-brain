// A memo statement's text split into plain runs and numbers, each number
// carrying the cite the brain's grounding checker found it in. The checker
// records the spans (in characters, i.e. Unicode code points) when the memo
// is stored, so this only cuts the text where it says.

export type Cite = Record<string, unknown>
export type Link = { section: number; statement: number; start: number; end: number; cite: number }
export type Segment = { text: string; cite?: Cite; citeIndex?: number }

/** Cuts `text` at the links' spans. Overlapping or out-of-range spans are
 * ignored, so a bad record never garbles the text. */
export function segments(text: string, links: Link[], cites: Cite[]): Segment[] {
  const chars = Array.from(text)
  const sorted = [...links].sort((a, b) => a.start - b.start)
  const out: Segment[] = []
  let at = 0
  for (const l of sorted) {
    if (l.start < at || l.end <= l.start || l.end > chars.length || !cites[l.cite]) continue
    if (l.start > at) out.push({ text: chars.slice(at, l.start).join('') })
    out.push({ text: chars.slice(l.start, l.end).join(''), cite: cites[l.cite], citeIndex: l.cite })
    at = l.end
  }
  if (at < chars.length) out.push({ text: chars.slice(at).join('') })
  return out
}

function evidenceHref(c: Cite): string | null {
  const h = (c.evidence ?? c.hash) as string | undefined
  if (typeof h !== 'string') return null
  const q = new URLSearchParams()
  if (typeof c.index === 'number') q.set('index', String(c.index))
  if (typeof c.path === 'string') q.set('path', c.path)
  const qs = q.toString()
  return `/api/agent/describe/evidence/${h}${qs ? `?${qs}` : ''}`
}

/** Where a cite's data can be read: stored evidence, a claim or a screen
 * (as JSON). A computation links to its first input. */
export function citeHref(c: Cite): string | null {
  if (typeof c.calc === 'string') {
    const inputs = (c.inputs ?? {}) as Record<string, Cite>
    for (const k of Object.keys(inputs).sort()) {
      const h = citeHref(inputs[k])
      if (h) return h
    }
    return null
  }
  if (typeof c.claim === 'number') return `/api/agent/describe/claim/${c.claim}`
  if (typeof c.screen === 'number') return `/api/agent/describe/screen/${c.screen}`
  return evidenceHref(c)
}

/** A short description of a cite, for a tooltip. */
export function citeLabel(c: Cite): string {
  if (typeof c.calc === 'string') {
    const inputs = (c.inputs ?? {}) as Record<string, Cite>
    const parts = Object.keys(inputs)
      .sort()
      .map((k) => `${k} = ${citeLabel(inputs[k])}`)
    return `computed: ${c.calc} where ${parts.join('; ')}`
  }
  if (typeof c.claim === 'number') return `claim ${c.claim}`
  if (typeof c.screen === 'number') return `screen ${c.screen}${typeof c.fact === 'string' ? `, fact ${c.fact}` : ''}`
  const h = (c.evidence ?? c.hash) as string | undefined
  if (typeof h === 'string') {
    const where = [typeof c.index === 'number' ? `row ${c.index}` : '', typeof c.path === 'string' ? c.path : ''].filter(Boolean).join(' ')
    return `evidence ${h.slice(0, 10)}…${where ? ` ${where}` : ''}`
  }
  return 'cite'
}

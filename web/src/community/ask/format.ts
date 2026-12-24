// Ask the Brain: the answer's formatting, parsed into a small tree the panel
// turns into React elements (Answer.tsx) — never HTML. The brain writes
// markdown-lite; only this much of it means anything: paragraphs, "- " (or
// "1. ") lists, **bold**, `code`, citation markers [e3] (only ids the answer's
// evidence lists), and links to this site's own pages, [words](#/…).
// Everything else stays plain text: HTML and script tags are just characters,
// an image becomes its words, a link anywhere else becomes its words with no
// link, and a ``` block is shown as plain monospace text (a ```chart block is
// dropped: the brain sends the chart on its own, already checked). Numbers
// the brain flagged (it couldn't match them to what it read) are marked.
// No React here, so `npm test` runs it directly.

export type Inline =
  | { t: 'text'; v: string }
  | { t: 'bold'; c: Inline[] }
  | { t: 'code'; v: string }
  | { t: 'cite'; id: string }
  | { t: 'link'; href: string; c: Inline[] }
  | { t: 'flag'; v: string }

export type Block = { t: 'p'; c: Inline[] } | { t: 'h'; c: Inline[] } | { t: 'ul'; items: Inline[][] } | { t: 'ol'; items: Inline[][] } | { t: 'pre'; v: string }

export type FormatOptions = {
  /** Evidence ids the answer may cite; a marker naming anything else is dropped. */
  cites?: Iterable<string>
  /** Numbers to mark, as the brain flagged them. */
  flagged?: Iterable<string>
}

/** A link to one of this site's own pages: "#/" and plain path characters only. */
export const INTERNAL = /^#\/[A-Za-z0-9/_\-.?=&%~]*$/

const NUMBER = /[-+]?\$?\d[\d,]*(?:\.\d+)?%?(?:\s?[kKmMbB]\b)?/

/** The number in a flag's detail ("42%", "1,200 SOL (not in what it read)" → "1,200"). */
export function flaggedNumber(detail: string): string | null {
  const m = NUMBER.exec(detail)
  return m ? m[0].trim() : null
}

export function parseAnswer(text: string, opts: FormatOptions = {}): Block[] {
  const cites = new Set(opts.cites ?? [])
  const flags = [...new Set([...(opts.flagged ?? [])].map((f) => f.trim()).filter((f) => f.length > 0))].sort((a, b) => b.length - a.length)
  const blocks: Block[] = []
  const lines = text.replace(/\r\n?/g, '\n').split('\n')
  let para: string[] = []
  let list: { t: 'ul' | 'ol'; items: string[] } | null = null
  const inl = (s: string) => inlines(s, cites, flags)
  const flushPara = () => {
    if (para.length) blocks.push({ t: 'p', c: inl(para.join(' ')) })
    para = []
  }
  const flushList = () => {
    if (list) blocks.push({ t: list.t, items: list.items.map(inl) })
    list = null
  }
  for (let i = 0; i < lines.length; i++) {
    const line = lines[i]
    const fence = /^\s*```\s*([A-Za-z0-9_-]*)\s*$/.exec(line)
    if (fence) {
      flushPara()
      flushList()
      const body: string[] = []
      i++
      while (i < lines.length && !/^\s*```\s*$/.test(lines[i])) body.push(lines[i++])
      if (fence[1].toLowerCase() !== 'chart' && body.some((b) => b.trim())) blocks.push({ t: 'pre', v: body.join('\n') })
      continue
    }
    const trimmed = line.trim()
    if (!trimmed) {
      flushPara()
      flushList()
      continue
    }
    const bullet = /^\s*(?:[-*•])\s+(.*)$/.exec(line)
    const numbered = /^\s*\d{1,3}[.)]\s+(.*)$/.exec(line)
    if (bullet || numbered) {
      flushPara()
      const t = bullet ? 'ul' : 'ol'
      if (list && list.t !== t) flushList()
      list ??= { t, items: [] }
      list.items.push((bullet ?? numbered)![1])
      continue
    }
    const heading = /^\s*#{1,6}\s+(.*)$/.exec(line)
    if (heading) {
      flushPara()
      flushList()
      blocks.push({ t: 'h', c: inl(heading[1].replace(/\s*#+\s*$/, '')) })
      continue
    }
    if (list) {
      // A line that carries on the list item above it.
      if (/^\s{2,}/.test(line)) {
        const l = list as { items: string[] }
        l.items[l.items.length - 1] += ` ${trimmed}`
        continue
      }
      flushList()
    }
    para.push(trimmed)
  }
  flushPara()
  flushList()
  return blocks
}

// The inline marks, tried in this order at each position.
// A link's target may hold one level of parentheses.
const TARGET = String.raw`\(((?:[^()\n]|\([^()\n]*\))*)\)`
const INLINE = new RegExp(String.raw`(\*\*([^*\n]+?)\*\*)|(` + '`([^`\\n]+)`' + String.raw`)|(!\[([^\]\n]*)\]` + TARGET + String.raw`)|(\[([^\]\n]+)\]` + TARGET + String.raw`)|(\[(e\d+(?:\s*,\s*e\d+)*)\])`, 'g')

function inlines(s: string, cites: Set<string>, flags: string[], depth = 0): Inline[] {
  const out: Inline[] = []
  const text = (v: string) => {
    if (!v) return
    for (const x of marked(v, flags)) out.push(x)
  }
  let last = 0
  const re = new RegExp(INLINE.source, 'g')
  let m: RegExpExecArray | null
  while ((m = re.exec(s))) {
    text(s.slice(last, m.index))
    last = m.index + m[0].length
    if (m[1] && depth === 0) out.push({ t: 'bold', c: inlines(m[2], cites, flags, depth + 1) })
    else if (m[1]) text(m[2])
    else if (m[3]) out.push({ t: 'code', v: m[4] })
    else if (m[5]) text(m[6])
    else if (m[8]) {
      const href = m[10].trim()
      const label = inlines(m[9], cites, flags, depth + 1)
      if (INTERNAL.test(href)) out.push({ t: 'link', href, c: label })
      else out.push(...label)
    } else if (m[11]) {
      const ids = m[12].split(',').map((x) => x.trim()).filter((id) => cites.has(id))
      // The space before a reference number goes ("its pool [e1]:" reads "its pool¹:").
      const prev = out[out.length - 1]
      if (ids.length && prev?.t === 'text') prev.v = prev.v.replace(/\s+$/, '')
      for (const id of ids) out.push({ t: 'cite', id })
    }
  }
  text(s.slice(last))
  return merge(out)
}

/** Plain text with the flagged numbers in it marked (whole numbers only: "42" isn't marked inside "142"). */
function marked(v: string, flags: string[]): Inline[] {
  if (!flags.length) return [{ t: 'text', v }]
  const out: Inline[] = []
  let rest = v
  while (rest) {
    let best: { at: number; f: string } | null = null
    for (const f of flags) {
      let from = 0
      for (;;) {
        const at = rest.indexOf(f, from)
        if (at < 0) break
        const before = rest[at - 1] ?? ''
        const after = rest[at + f.length] ?? ''
        if (!/[\d.,]/.test(before) && !/\d/.test(after) && !(after === '.' && /\d/.test(rest[at + f.length + 1] ?? ''))) {
          if (!best || at < best.at) best = { at, f }
          break
        }
        from = at + 1
      }
    }
    if (!best) {
      out.push({ t: 'text', v: rest })
      break
    }
    if (best.at) out.push({ t: 'text', v: rest.slice(0, best.at) })
    out.push({ t: 'flag', v: best.f })
    rest = rest.slice(best.at + best.f.length)
  }
  return out
}

function merge(xs: Inline[]): Inline[] {
  const out: Inline[] = []
  for (const x of xs) {
    const prev = out[out.length - 1]
    if (x.t === 'text' && prev?.t === 'text') prev.v += x.v
    else out.push(x.t === 'text' ? { ...x } : x)
  }
  return out
}

/** The answer's text as plain words (for a title, or the screen reader's summary). */
export function plainText(blocks: Block[]): string {
  const of = (c: Inline[]): string =>
    c
      .map((x) => {
        switch (x.t) {
          case 'text':
          case 'code':
          case 'flag':
            return x.v
          case 'bold':
          case 'link':
            return of(x.c)
          case 'cite':
            return ''
        }
      })
      .join('')
  return blocks
    .map((b) => (b.t === 'pre' ? b.v : b.t === 'ul' || b.t === 'ol' ? b.items.map(of).join(' ') : of(b.c)))
    .join(' ')
    .replace(/\s+/g, ' ')
    .trim()
}

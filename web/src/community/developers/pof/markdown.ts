// A small Markdown reader for the Proof of Foresight docs (the whitepaper, the
// Developer's Guide and SPEC.md): the subset they use, read into plain data
// that MarkdownView.tsx draws as React elements. Nothing here ever becomes HTML:
// every piece of text ends up as a React text node, so the pages never write
// HTML from a string and stay inside the Content-Security-Policy.
//
// Blocks: ATX headings, paragraphs, fenced code (``` or ~~~, with a language),
// bullet and ordered lists (nested, with continuation lines), block quotes,
// GFM pipe tables, thematic breaks and one directive of our own,
// `::figure <name>` (a diagram or a callout the page draws). Inlines: code
// spans, **strong**, *emphasis* (asterisks only, so snake_case stays text),
// [links](href), <autolinks> and bare https:// URLs, and backslash escapes.
// No React here, so `npm test` runs it directly.

export type Inline =
  | { t: 'text'; v: string }
  | { t: 'code'; v: string }
  | { t: 'em'; c: Inline[] }
  | { t: 'strong'; c: Inline[] }
  | { t: 'link'; href: string; c: Inline[] }

export type Align = 'left' | 'right' | 'center' | null

export type Block =
  | { t: 'h'; level: number; text: string; id: string }
  | { t: 'p'; text: string }
  | { t: 'code'; lang: string; code: string }
  | { t: 'list'; ordered: boolean; start: number; items: Block[][] }
  | { t: 'quote'; blocks: Block[] }
  | { t: 'table'; head: string[]; align: Align[]; rows: string[][] }
  | { t: 'hr' }
  | { t: 'figure'; name: string }

const FENCE = /^( {0,3})(`{3,}|~{3,})\s*([^`\s]*)[^`]*$/
const HEADING = /^ {0,3}(#{1,6})(?:\s+(.*?))?(?:\s+#+)?\s*$/
const HR = /^ {0,3}(?:(?:-\s*){3,}|(?:\*\s*){3,}|(?:_\s*){3,})$/
const FIGURE = /^::figure\s+([a-z0-9-]+)\s*$/
const QUOTE = /^ {0,3}> ?(.*)$/
const MARKER = /^( {0,3})([-*+]|(\d{1,9})[.)])(?:( +)(.*))?$/
const TABLE_RULE = /^\s*\|?\s*:?-{3,}:?\s*(?:\|\s*:?-{3,}:?\s*)*\|?\s*$/

const blank = (l: string) => l.trim() === ''
const indentOf = (l: string) => l.length - l.trimStart().length

/** Whether a line starts a block that ends a paragraph (a list only when it's a bullet or starts at 1). */
function interrupts(line: string): boolean {
  if (FENCE.test(line) || HEADING.test(line) || HR.test(line) || FIGURE.test(line) || QUOTE.test(line)) return true
  const m = MARKER.exec(line)
  return !!m && m[5] !== undefined && m[5].trim() !== '' && (!m[3] || m[3] === '1')
}

/** Splits a table row at its unescaped pipes outside code spans. */
export function splitRow(line: string): string[] {
  let s = line.trim()
  if (s.startsWith('|')) s = s.slice(1)
  if (s.endsWith('|') && !s.endsWith('\\|')) s = s.slice(0, -1)
  const cells: string[] = []
  let cur = ''
  let tick = 0
  for (let i = 0; i < s.length; i++) {
    const ch = s[i]
    if (ch === '\\' && s[i + 1] === '|') {
      // GFM turns `\|` into `|` before it reads the cell's inlines, code spans included.
      cur += '|'
      i++
      continue
    }
    if (ch === '`') {
      let n = 1
      while (s[i + n] === '`') n++
      tick = tick === n ? 0 : tick || n
      cur += '`'.repeat(n)
      i += n - 1
      continue
    }
    if (ch === '|' && !tick) {
      cells.push(cur.trim())
      cur = ''
      continue
    }
    cur += ch
  }
  cells.push(cur.trim())
  return cells
}

function alignOf(cell: string): Align {
  const c = cell.trim()
  const l = c.startsWith(':')
  const r = c.endsWith(':')
  return l && r ? 'center' : r ? 'right' : l ? 'left' : null
}

/** Reads Markdown into blocks. Headings get no id here (see `pof.ts`). */
export function parseBlocks(md: string): Block[] {
  return blocksOf(md.replace(/\r\n?/g, '\n').replace(/\t/g, '    ').split('\n'))
}

function blocksOf(lines: string[]): Block[] {
  const out: Block[] = []
  let i = 0
  while (i < lines.length) {
    const line = lines[i]
    if (blank(line)) {
      i++
      continue
    }
    const fence = FENCE.exec(line)
    if (fence) {
      const [, ind, mark, lang] = fence
      const body: string[] = []
      i++
      while (i < lines.length) {
        const l = lines[i]
        const close = new RegExp(`^ {0,3}${mark[0] === '`' ? '`' : '~'}{${mark.length},}\\s*$`)
        if (close.test(l)) {
          i++
          break
        }
        // Up to the opening fence's indentation is taken off each line.
        let k = 0
        while (k < ind.length && l[k] === ' ') k++
        body.push(l.slice(k))
        i++
      }
      out.push({ t: 'code', lang: lang.toLowerCase(), code: body.join('\n') })
      continue
    }
    const heading = HEADING.exec(line)
    if (heading) {
      out.push({ t: 'h', level: heading[1].length, text: (heading[2] ?? '').trim(), id: '' })
      i++
      continue
    }
    if (HR.test(line)) {
      out.push({ t: 'hr' })
      i++
      continue
    }
    const figure = FIGURE.exec(line)
    if (figure) {
      out.push({ t: 'figure', name: figure[1] })
      i++
      continue
    }
    if (QUOTE.test(line)) {
      const inner: string[] = []
      while (i < lines.length && !blank(lines[i])) {
        const q = QUOTE.exec(lines[i])
        if (q) inner.push(q[1])
        else if (interrupts(lines[i])) break
        else inner.push(lines[i]) // a lazy continuation of the quote's paragraph
        i++
      }
      out.push({ t: 'quote', blocks: blocksOf(inner) })
      continue
    }
    if (tableAt(lines, i)) {
      const head = splitRow(line)
      const align = splitRow(lines[i + 1]).map(alignOf)
      i += 2
      const rows: string[][] = []
      while (i < lines.length && !blank(lines[i]) && lines[i].includes('|')) {
        const cells = splitRow(lines[i])
        rows.push(head.map((_, k) => cells[k] ?? ''))
        i++
      }
      out.push({ t: 'table', head, align: head.map((_, k) => align[k] ?? null), rows })
      continue
    }
    const marker = MARKER.exec(line)
    if (marker && marker[4] !== undefined) {
      const [list, next] = listAt(lines, i)
      out.push(list)
      i = next
      continue
    }
    // A paragraph: up to a blank line or the start of another block.
    const para: string[] = [line.trim()]
    i++
    while (i < lines.length && !blank(lines[i]) && !interrupts(lines[i]) && !tableAt(lines, i)) {
      para.push(lines[i].trim())
      i++
    }
    out.push({ t: 'p', text: para.join('\n') })
  }
  return out
}

/** Whether a table starts at line `i`: a row with a pipe, then a delimiter row that has a pipe too and as many cells
 * as the header (GFM), so a line with a pipe followed by a thematic break stays a paragraph and a rule. */
function tableAt(lines: string[], i: number): boolean {
  const head = lines[i]
  const rule = lines[i + 1]
  if (rule === undefined || !head.includes('|') || !rule.includes('|') || !rule.includes('-') || !TABLE_RULE.test(rule)) return false
  return splitRow(rule).length === splitRow(head).length
}

/** A list starting at line `start`: its items (each read as blocks of its own) and the line after it. */
function listAt(lines: string[], start: number): [Block, number] {
  const first = MARKER.exec(lines[start])!
  const ordered = !!first[3]
  const delim = ordered ? first[2].slice(-1) : first[2]
  const base = first[1].length
  const items: Block[][] = []
  let i = start
  while (i < lines.length) {
    const m = MARKER.exec(lines[i])
    if (!m || m[1].length !== base || !!m[3] !== ordered || (ordered ? m[2].slice(-1) : m[2]) !== delim) break
    const spaces = m[4]?.length ?? 1
    const width = m[1].length + m[2].length + (spaces > 4 ? 1 : spaces)
    const body: string[] = [spaces > 4 ? ' '.repeat(spaces - 1) + (m[5] ?? '') : (m[5] ?? '')]
    i++
    while (i < lines.length) {
      const l = lines[i]
      if (blank(l)) {
        // A blank line stays in the item only if the item goes on after it.
        let j = i
        while (j < lines.length && blank(lines[j])) j++
        if (j < lines.length && indentOf(lines[j]) >= width) {
          for (let k = i; k < j; k++) body.push('')
          i = j
          continue
        }
        break
      }
      if (indentOf(l) >= width) {
        body.push(l.slice(width))
        i++
        continue
      }
      const sibling = MARKER.exec(l)
      if (sibling) break
      if (interrupts(l)) break
      // A lazy continuation of the item's last paragraph.
      if (body.length && !blank(body[body.length - 1])) {
        body.push(l.trim())
        i++
        continue
      }
      break
    }
    items.push(blocksOf(body))
    // Blank lines between items.
    let j = i
    while (j < lines.length && blank(lines[j])) j++
    const again = j < lines.length ? MARKER.exec(lines[j]) : null
    if (again && again[1].length === base && !!again[3] === ordered && (ordered ? again[2].slice(-1) : again[2]) === delim) i = j
    else break
  }
  return [{ t: 'list', ordered, start: ordered ? Number(first[3]) : 1, items }, i]
}

// ---- inlines ----

const PUNCT = /[!-/:-@[-`{-~]/
const URL_RE = /^https?:\/\/[^\s<>]*[^\s<>.,;:!?'")\]]/

/** Reads one paragraph's (or cell's, or heading's) text into inline pieces. Soft line breaks become spaces. Inside a
 * link's text (`inLink`) nothing becomes another link: no link inside a link. */
export function parseInline(src: string, inLink = false): Inline[] {
  const s = src.replace(/ *\\?\n */g, ' ')
  const out: Inline[] = []
  let text = ''
  const flush = () => {
    if (text) out.push({ t: 'text', v: text })
    text = ''
  }
  let i = 0
  while (i < s.length) {
    const ch = s[i]
    if (ch === '\\' && i + 1 < s.length && PUNCT.test(s[i + 1])) {
      text += s[i + 1]
      i += 2
      continue
    }
    if (ch === '`') {
      let n = 1
      while (s[i + n] === '`') n++
      const fence = '`'.repeat(n)
      // The span closes on the next run of exactly n backticks; longer or shorter runs inside it are its text.
      let j = -1
      for (let k = s.indexOf('`', i + n); k >= 0; ) {
        let m = 1
        while (s[k + m] === '`') m++
        if (m === n) {
          j = k
          break
        }
        k = s.indexOf('`', k + m)
      }
      if (j < 0) {
        text += fence
        i += n
        continue
      }
      let v = s.slice(i + n, j)
      if (v.length > 2 && v.startsWith(' ') && v.endsWith(' ') && v.trim()) v = v.slice(1, -1)
      flush()
      out.push({ t: 'code', v })
      i = j + n
      continue
    }
    if (ch === '*' && s[i + 1] === '*' && s[i + 2] && s[i + 2] !== ' ') {
      let j = s.indexOf('**', i + 2)
      // "***" closes an emphasis inside and then the strong: the strong takes the last two.
      while (j > 0 && s[j + 2] === '*') j++
      if (j > i + 2 && s[j - 1] !== ' ') {
        flush()
        out.push({ t: 'strong', c: parseInline(s.slice(i + 2, j), inLink) })
        i = j + 2
        continue
      }
    }
    if (ch === '*' && s[i + 1] && s[i + 1] !== ' ' && s[i + 1] !== '*') {
      let j = i + 1
      while (j < s.length) {
        if (s[j] === '`') {
          const k = s.indexOf('`', j + 1)
          j = k < 0 ? s.length : k + 1
          continue
        }
        if (s[j] === '*' && s[j + 1] !== '*' && s[j - 1] !== ' ' && s[j - 1] !== '*') break
        if (s[j] === '*' && s[j + 1] === '*') {
          j += 2
          continue
        }
        j++
      }
      if (j < s.length) {
        flush()
        out.push({ t: 'em', c: parseInline(s.slice(i + 1, j), inLink) })
        i = j + 1
        continue
      }
    }
    if (ch === '[' && !inLink) {
      const close = matchingBracket(s, i)
      if (close > 0 && s[close + 1] === '(') {
        const end = hrefEnd(s, close + 2)
        if (end > 0) {
          const href = s.slice(close + 2, end).trim()
          if (href && !/\s/.test(href)) {
            flush()
            out.push({ t: 'link', href, c: parseInline(s.slice(i + 1, close), true) })
            i = end + 1
            continue
          }
        }
      }
    }
    if (ch === '<' && !inLink) {
      const m = /^<(https?:\/\/[^\s<>]+)>/.exec(s.slice(i))
      if (m) {
        flush()
        out.push({ t: 'link', href: m[1], c: [{ t: 'text', v: m[1] }] })
        i += m[0].length
        continue
      }
    }
    if (ch === 'h' && !inLink && (i === 0 || /[\s(]/.test(s[i - 1]))) {
      const m = URL_RE.exec(s.slice(i))
      if (m) {
        flush()
        out.push({ t: 'link', href: m[0], c: [{ t: 'text', v: m[0] }] })
        i += m[0].length
        continue
      }
    }
    text += ch
    i++
  }
  flush()
  return out
}

/** Where a link's destination ends: the `)` that balances the one before it, counting parentheses inside it (an escaped
 * one doesn't count). -1 when there is none. */
function hrefEnd(s: string, from: number): number {
  let depth = 0
  for (let i = from; i < s.length; i++) {
    if (s[i] === '\\') {
      i++
      continue
    }
    if (s[i] === '(') depth++
    if (s[i] === ')') {
      if (depth === 0) return i
      depth--
    }
  }
  return -1
}

function matchingBracket(s: string, open: number): number {
  let depth = 0
  for (let i = open; i < s.length; i++) {
    if (s[i] === '\\') {
      i++
      continue
    }
    if (s[i] === '`') {
      const k = s.indexOf('`', i + 1)
      if (k < 0) return -1
      i = k
      continue
    }
    if (s[i] === '[') depth++
    if (s[i] === ']' && --depth === 0) return i
  }
  return -1
}

/** The words of some inline Markdown, without its marks: for ids, titles and the outline. */
export function plainText(src: string): string {
  const walk = (xs: Inline[]): string => xs.map((x) => (x.t === 'text' || x.t === 'code' ? x.v : walk(x.c))).join('')
  return walk(parseInline(src))
}

/** A heading's id: its words in lower case, every run of other characters one hyphen. */
export function slugify(s: string): string {
  return s
    .normalize('NFKD')
    .replace(/[̀-ͯ]/g, '')
    .toLowerCase()
    .replace(/[^a-z0-9]+/g, '-')
    .replace(/^-+|-+$/g, '')
    .slice(0, 80)
    .replace(/-+$/, '')
}

/** Where a link may go: https (or http), mailto, or one of the docs' own schemes and the site's hash routes. Anything
 * else (javascript:, data:, a relative path) is drawn as plain text. */
export function linkKind(href: string): 'external' | 'internal' | 'site' | null {
  if (/^https?:\/\/[^\s]+$/i.test(href) || /^mailto:[^\s]+$/i.test(href)) return 'external'
  if (/^(spec|wp|guide|pof):[A-Za-z0-9./-]*$/.test(href)) return 'internal'
  if (/^#\/[A-Za-z0-9/_.:-]*$/.test(href)) return 'site'
  return null
}

// Proof of Foresight under Developers (#/developers/pof[/<doc>[/<page>[/<heading>]]]): the pure pieces. The four
// parts and their addresses, the settings the lead flips (the protocol repository's link while it is private, the
// Brain's own log once it is live), and the docs model: Markdown files read into pages with ids, an outline, prev and
// next, and the docs' own link schemes resolved to addresses (`spec:6.1`, `wp:design/anchoring`,
// `guide:quickstart`). No React here, so `npm test` runs it directly; the pages are drawn by PofView.tsx.
import { parseBlocks, parseInline, plainText, slugify, type Block, type Inline } from './markdown.ts'
import { pofHref, type PofDoc } from './routes.ts'
import { ORIGIN } from '../../site.ts'

// ---- settings the lead flips ----

/** The protocol's repository. */
export const POF_REPO = 'https://github.com/metavert-io/proof-of-foresight'
/** False while the repository is private: its links show as text with "opens to the public later". Flip to true when
 * Jon makes it public. */
export const POF_REPO_PUBLIC = false
/** The Brain's own log (SPEC 5.5: the origin; 7.1: where its files are served). */
export const BRAIN_ORIGIN = 'matrioshka.metavert.io/pof'
export const BRAIN_LOG_URL = 'https://matrioshka.metavert.io/pof/'
/** False until the Brain's pof/1 log is anchoring on mainnet: the pages then say it is being built. */
export const BRAIN_LOG_LIVE = false
/** The draft the pages describe (SPEC: "Document id for `log` entries"). */
export const SPEC_DRAFT = 'pof/1-draft2'
export const SPEC_TAG = 'pof/1'

// ---- the whitepaper as a paper: its version, its PDF, its DOI ----

/** The whitepaper's version and date, as the paper (paper/paper.md) states them. Unlike the protocol, it is not a draft. */
export const PAPER_VERSION = '1.0'
export const PAPER_DATE = '21 December 2026'
export const PAPER_TITLE = 'Proof of Foresight: A Transparency-Log Protocol for Population-Auditable Forecast Track Records'
export const PAPER_AUTHOR = { family: 'Radoff', given: 'Jon', affiliation: 'Metavert' }
/** The PDF, built from the paper with Tectonic and served from web/public (this site, so the CSP is unaffected). */
export const PAPER_PDF = '/developers/pof/proof-of-foresight-v1.0.pdf'
/** Where the whitepaper lives on this site: what a citation points at until it has a DOI. */
export const PAPER_URL = `${ORIGIN}/#/developers/pof/whitepaper`
/** Zenodo's DOI for this version, and its concept DOI, which stands for every version (deposited 2026-12-22,
 * zenodo.org/records/25524316). Null before a deposit; the DOI line and the citation follow them. */
export const PAPER_DOI: string | null = '10.5281/zenodo.25524316'
export const PAPER_CONCEPT_DOI: string | null = '10.5281/zenodo.25524315'

const DOI = /^10\.\d{4,9}\/[-._;()/:A-Za-z0-9]+$/
const doiUrl = (doi: string) => `https://doi.org/${doi}`

/** The DOI lines under the whitepaper's title: the concept DOI (every version) first, then this version's. Empty while
 * neither is set; a value that isn't a DOI is left out rather than linked. */
export function doiLines(doi: string | null, concept: string | null): { label: string; doi: string; href: string; note: string }[] {
  const out: { label: string; doi: string; href: string; note: string }[] = []
  if (concept && DOI.test(concept)) out.push({ label: 'DOI', doi: concept, href: doiUrl(concept), note: 'all versions' })
  if (doi && DOI.test(doi) && doi !== concept) out.push({ label: 'This version', doi, href: doiUrl(doi), note: `version ${PAPER_VERSION}` })
  return out
}

/** "Cite this": a plain citation and BibTeX for this version, pointing at this version's DOI when there is one (the
 * citation names version 1.0, and the concept DOI resolves to the latest version; review F4), else the concept DOI,
 * else this site. */
export function citation(doi: string | null, concept: string | null): { text: string; bibtex: string; href: string } {
  const id = [doi, concept].find((d): d is string => !!d && DOI.test(d)) ?? null
  const href = id ? doiUrl(id) : PAPER_URL
  const year = PAPER_DATE.slice(-4)
  // The publisher is the archive once there is a DOI (as Zenodo cites its records), else the author's organisation.
  const publisher = id ? 'Zenodo' : PAPER_AUTHOR.affiliation
  const text = `${PAPER_AUTHOR.family}, ${PAPER_AUTHOR.given[0]}. (${year}). ${PAPER_TITLE} (Version ${PAPER_VERSION}). ${publisher}. ${href}`
  const bibtex = [
    `@misc{radoff${year}foresight,`,
    `  author    = {${PAPER_AUTHOR.family}, ${PAPER_AUTHOR.given}},`,
    // Double braces keep the title's capitals in every BibTeX style.
    `  title     = {{${PAPER_TITLE}}},`,
    `  year      = {${year}},`,
    `  month     = ${PAPER_DATE.split(' ')[1].slice(0, 3).toLowerCase()},`,
    `  version   = {${PAPER_VERSION}},`,
    `  publisher = {${publisher}},`,
    ...(id ? [`  doi       = {${id}},`] : []),
    `  url       = {${href}},`,
    `}`,
  ].join('\n')
  return { text, bibtex, href }
}

/** The words the docs' Markdown may use as {{name}}. */
export const VARS: Record<string, string> = {
  repo: POF_REPO,
  origin: BRAIN_ORIGIN,
  'log-url': BRAIN_LOG_URL,
  draft: SPEC_DRAFT,
  tag: SPEC_TAG,
}

/** Puts the settings into a page's Markdown. An unknown {{name}} stays as it is (a test fails on any left). */
export const fillVars = (md: string, vars: Record<string, string> = VARS) => md.replace(/\{\{([a-z-]+)\}\}/g, (all, k: string) => vars[k] ?? all)

/** The diagrams and callouts a page may place with `::figure <name>` (PofFigures.tsx draws each). The first seven are
 * the whitepaper's Figures 1 to 7, drawn from the paper's (draft 2); `merkle` and `brier` illustrate the guide. */
export const FIGURES = ['overview', 'memo-chain', 'timeline', 'reserve', 'ladder', 'scoring', 'rules', 'merkle', 'brier', 'brain-status', 'repo-status'] as const
export type FigureName = (typeof FIGURES)[number]
export const isFigure = (s: string): s is FigureName => (FIGURES as readonly string[]).includes(s)

// ---- the four parts and their addresses (routes.ts, which the app's router and menu load without the rest) ----

export { POF_DOCS, pofHref, pofRoute, type PofDoc, type PofRoute } from './routes.ts'

// ---- the docs model ----

export type Heading = { level: number; id: string; text: string }
export type DocPage = {
  id: string
  /** The page's title (its H1). */
  title: string
  /** Its name in the sidebar (the title, unless shorter is clearer). */
  label: string
  /** The page's Markdown, read, its headings with ids. */
  blocks: Block[]
  /** Its H2 and H3 headings, in order, for "On this page". */
  outline: Heading[]
}
export type Doc = { id: Exclude<PofDoc, 'intro'>; title: string; pages: DocPage[] }

/** Gives every heading on a page an id that is unique on it (a repeat gets -2, -3…). */
function withIds(blocks: Block[]): { blocks: Block[]; outline: Heading[] } {
  const seen = new Map<string, number>()
  const outline: Heading[] = []
  const walk = (bs: Block[]): Block[] =>
    bs.map((b) => {
      if (b.t === 'h') {
        const base = slugify(plainText(b.text)) || 'section'
        const n = (seen.get(base) ?? 0) + 1
        seen.set(base, n)
        const id = n === 1 ? base : `${base}-${n}`
        if (b.level === 2 || b.level === 3) outline.push({ level: b.level, id, text: plainText(b.text) })
        return { ...b, id }
      }
      if (b.t === 'list') return { ...b, items: b.items.map(walk) }
      if (b.t === 'quote') return { ...b, blocks: walk(b.blocks) }
      return b
    })
  return { blocks: walk(blocks), outline }
}

/** One page from one file: its `# Title` and the rest. `id` is the file's name without its order number. */
export function pageOf(file: string, md: string, vars: Record<string, string> = VARS): DocPage {
  const blocks = parseBlocks(fillVars(md, vars))
  const h1 = blocks.findIndex((b) => b.t === 'h' && b.level === 1)
  const title = h1 >= 0 ? plainText((blocks[h1] as { text: string }).text) : file
  const rest = h1 >= 0 ? [...blocks.slice(0, h1), ...blocks.slice(h1 + 1)] : blocks
  const id = file.replace(/^.*\//, '').replace(/\.md$/, '').replace(/^\d+-/, '')
  return { id, title, label: title, ...withIds(rest) }
}

/** A part made of one file a page, in the files' order (their names start with a number). */
export function docOf(id: Doc['id'], title: string, files: Record<string, string>, vars: Record<string, string> = VARS): Doc {
  const names = Object.keys(files).sort((a, b) => a.replace(/^.*\//, '').localeCompare(b.replace(/^.*\//, ''), 'en', { numeric: true }))
  return { id, title, pages: names.map((n) => pageOf(n, files[n], vars)) }
}

/** The page id of the pump.fun profile (`profiles/pumpfun.md`, `pof-pumpfun/1`), after the specification's appendices. */
export const PROFILE_PAGE = 'profile-pumpfun'

/** SPEC.md as pages: what comes before its first numbered section ("Introduction", with its contents and its
 * changelog, its headings at their own levels), then a page per numbered `##` section and appendix, each section's
 * `###` and `####` headings one level up (H2 and H3 on its page); then, when given, the pump.fun profile as one more
 * page, its `##` sections its H2s. The text itself is unchanged. */
export function specDoc(md: string, profile?: string): Doc {
  const blocks = parseBlocks(md)
  const pages: DocPage[] = []
  let cur: { title: string; label: string; blocks: Block[] } | null = null
  const intro: Block[] = []
  let introTitle = 'Specification'
  const close = () => {
    if (!cur) return
    const id = slugify(cur.title) || `section-${pages.length}`
    pages.push({ id, title: cur.title, label: cur.label, ...withIds(cur.blocks) })
  }
  for (const b of blocks) {
    if (b.t === 'h' && b.level === 1 && !cur) {
      introTitle = plainText(b.text)
      continue
    }
    // A numbered section or an appendix starts a page; another `##` (the spec's "Contents") stays on the page it is in.
    if (b.t === 'h' && b.level === 2 && /^(\d+\.|Appendix [A-Z]\.)\s/.test(plainText(b.text))) {
      close()
      const t = plainText(b.text)
      cur = { title: t, label: t, blocks: [] }
      continue
    }
    // Only a numbered section's headings move up a level (its own `##` became the page's title).
    if (cur) cur.blocks.push(b.t === 'h' ? { ...b, level: Math.max(2, b.level - 1) } : b)
    else if (b.t !== 'hr') intro.push(b)
  }
  close()
  // The thematic break that ends the introduction belongs to no page.
  const first: DocPage = { id: 'introduction', title: introTitle, label: 'Introduction', ...withIds(intro.filter((b) => b.t !== 'hr')) }
  const all = [first, ...pages.map((p) => ({ ...p, blocks: p.blocks.filter((b, i, a) => !(b.t === 'hr' && i === a.length - 1)) }))]
  if (profile !== undefined) {
    const pb = parseBlocks(profile)
    const h1 = pb.findIndex((b) => b.t === 'h' && b.level === 1)
    const title = h1 >= 0 ? plainText((pb[h1] as { text: string }).text) : 'Profile pof-pumpfun/1'
    all.push({ id: PROFILE_PAGE, title, label: 'Profile: pof-pumpfun/1', ...withIds(h1 >= 0 ? [...pb.slice(0, h1), ...pb.slice(h1 + 1)] : pb) })
  }
  return { id: 'spec', title: 'Specification', pages: all }
}

/** The page a route names in a part, else the part's first page. */
export function pageIn(doc: Doc, id: string | null): DocPage {
  return doc.pages.find((p) => p.id === id) ?? doc.pages[0]
}

/** The pages before and after one, inside its part. */
export function neighbours(doc: Doc, id: string): { prev: DocPage | null; next: DocPage | null } {
  const i = doc.pages.findIndex((p) => p.id === id)
  if (i < 0) return { prev: null, next: null }
  return { prev: doc.pages[i - 1] ?? null, next: doc.pages[i + 1] ?? null }
}

/** Every heading id on a page, outline or not (H4 and below included). */
export function headingIds(page: DocPage): Set<string> {
  const ids = new Set<string>()
  const walk = (bs: Block[]) =>
    bs.forEach((b) => {
      if (b.t === 'h') ids.add(b.id)
      if (b.t === 'list') b.items.forEach(walk)
      if (b.t === 'quote') walk(b.blocks)
    })
  walk(page.blocks)
  return ids
}

export type Docs = { whitepaper: Doc; guide: Doc; spec: Doc }

/** A spec section by its number ("6.1", "10", "A"): its page and heading (null for a whole section's page). */
export function specSection(spec: Doc, n: string): { page: string; section: string | null } | null {
  const want = n.replace(/\.$/, '')
  const appendix = /^[A-Z]$/.test(want)
  const top = appendix ? want : want.split('.')[0]
  const page = spec.pages.find((p) => (appendix ? p.title.startsWith(`Appendix ${want}.`) : p.title.startsWith(`${top}. `)))
  if (!page) return null
  if (want === top) return { page: page.id, section: null }
  const h = allHeadings(page).find((x) => x.text.split(/\s/)[0] === want)
  return h ? { page: page.id, section: h.id } : null
}

function allHeadings(page: DocPage): Heading[] {
  const out: Heading[] = []
  const walk = (bs: Block[]) =>
    bs.forEach((b) => {
      if (b.t === 'h') out.push({ level: b.level, id: b.id, text: plainText(b.text) })
      if (b.t === 'list') b.items.forEach(walk)
      if (b.t === 'quote') walk(b.blocks)
    })
  walk(page.blocks)
  return out
}

/** Where one of the docs' own links goes: `spec:6.1` (a spec section by number), `spec:profile[/<heading>]` (the
 * pump.fun profile), `wp:<page>[/<heading>]`, `guide:<page>[/<heading>]`, `pof:intro`. Null when it names nothing
 * that exists. */
export function resolveLink(href: string, docs: Docs): string | null {
  const m = /^(spec|wp|guide|pof):(.*)$/.exec(href)
  if (!m) return null
  const [, scheme, rest] = m
  if (scheme === 'pof') return rest === 'intro' || rest === '' ? pofHref('intro') : null
  if (scheme === 'spec') {
    if (rest === '' || rest === 'introduction') return pofHref('spec')
    if (rest === 'profile' || rest.startsWith('profile/')) {
      const p = docs.spec.pages.find((x) => x.id === PROFILE_PAGE)
      const section = rest.slice('profile/'.length) || null
      if (!p || (section && !headingIds(p).has(section))) return null
      return pofHref('spec', p.id, section)
    }
    const s = specSection(docs.spec, rest)
    return s ? pofHref('spec', s.page, s.section) : null
  }
  const doc = scheme === 'wp' ? docs.whitepaper : docs.guide
  const [page, section] = rest.split('/')
  const p = doc.pages.find((x) => x.id === page)
  if (!p) return null
  if (section && !headingIds(p).has(section)) return null
  return pofHref(doc.id, p.id, section || null)
}

/** Every link on a page, for the check that none is broken: as the Markdown reader reads them. */
export function linksOf(page: DocPage): string[] {
  const out: string[] = []
  const hrefs = (xs: Inline[]): void =>
    xs.forEach((x) => {
      if (x.t === 'link') out.push(x.href)
      if (x.t === 'em' || x.t === 'strong' || x.t === 'link') hrefs(x.c)
    })
  const inl = (s: string) => hrefs(parseInline(s))
  const walk = (bs: Block[]) =>
    bs.forEach((b) => {
      if (b.t === 'p' || b.t === 'h') inl(b.text)
      if (b.t === 'table') [b.head, ...b.rows].forEach((r) => r.forEach(inl))
      if (b.t === 'list') b.items.forEach(walk)
      if (b.t === 'quote') walk(b.blocks)
    })
  walk(page.blocks)
  return out
}

/** Every figure a page places. */
export function figuresOf(page: DocPage): string[] {
  const out: string[] = []
  const walk = (bs: Block[]) =>
    bs.forEach((b) => {
      if (b.t === 'figure') out.push(b.name)
      if (b.t === 'list') b.items.forEach(walk)
      if (b.t === 'quote') walk(b.blocks)
    })
  walk(page.blocks)
  return out
}

/** The heading the reader is at: the last one whose top has passed `offset` pixels from the window's top. */
export function currentHeading(tops: { id: string; top: number }[], offset = 96): string | null {
  let at: string | null = tops[0]?.id ?? null
  for (const t of tops) if (t.top - offset <= 0) at = t.id
  return at
}

/** The Proof of Foresight film as the brain's public films list gives it (GET /api/community/films). */
export type PofFilm = { title: string; note: string; url: string; poster: string | null }
export const POF_FILM = 'pof'
/** The film to show, from the public films list: only when it is uploaded, and only from this site's own film routes. */
export function filmOf(v: unknown): PofFilm | null {
  const films = (v as { films?: unknown } | null)?.films
  if (!Array.isArray(films)) return null
  const f = films.find((x) => (x as { id?: unknown })?.id === POF_FILM) as Record<string, unknown> | undefined
  if (!f || f.available !== true) return null
  const url = ownRoute(f.url, `/api/community/films/${POF_FILM}`)
  if (!url) return null
  return {
    title: typeof f.title === 'string' && f.title ? f.title : 'Proof of Foresight',
    note: typeof f.note === 'string' ? f.note : '',
    url,
    poster: ownRoute(f.poster, `/api/community/films/${POF_FILM}/poster`),
  }
}

/** `s` when it is exactly this site's `path` (after the browser's own normalising), with at most a version (`?v=`
 * digits); null otherwise (another route, another site, `..` tricks). */
function ownRoute(s: unknown, path: string): string | null {
  if (typeof s !== 'string') return null
  let u: URL
  try {
    u = new URL(s, 'https://site.invalid')
  } catch {
    return null
  }
  if (u.origin !== 'https://site.invalid' || u.pathname !== path || u.hash) return null
  if (u.search && !/^\?v=\d{1,20}$/.test(u.search)) return null
  return u.pathname + u.search
}

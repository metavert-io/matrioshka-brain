// Proof of Foresight under Developers: the addresses (routes.ts), the
// footer's group (navModel.ts), the Markdown reader (markdown.ts), and the docs
// model (pof.ts) over the real text: the whitepaper's and the guide's pages in
// order, each page's outline, previous / next, every link and figure on every
// page resolving, no placeholder or open author decision on any page, and the
// bundled SPEC.md and pump.fun profile matching the hashes their sync script
// recorded (scripts/sync-pof-spec.sh).
import { test } from 'node:test'
import assert from 'node:assert/strict'
import { createHash } from 'node:crypto'
import { readFileSync, readdirSync } from 'node:fs'
import { parseBlocks, parseInline, linkKind, plainText, slugify, splitRow, type Block } from './developers/pof/markdown.ts'
import {
  FIGURES,
  PAPER_CONCEPT_DOI,
  PAPER_DOI,
  PAPER_PDF,
  PAPER_URL,
  PAPER_VERSION,
  POF_DOCS,
  citation,
  doiLines,
  filmOf,
  PROFILE_PAGE,
  VARS,
  currentHeading,
  docOf,
  figuresOf,
  fillVars,
  headingIds,
  linksOf,
  neighbours,
  pageIn,
  pofHref,
  pofRoute,
  resolveLink,
  specDoc,
  specSection,
  type Docs,
} from './developers/pof/pof.ts'
import { PROFILE_SOURCE, SPEC_SOURCE } from './developers/pof/spec/source.ts'
import { footerLinks, navModel, menuOf } from './navModel.ts'

const dir = (part: string) => new URL(`./developers/pof/content/${part}/`, import.meta.url)
const files = (part: string) => Object.fromEntries(readdirSync(dir(part)).filter((f) => f.endsWith('.md')).map((f) => [`./content/${part}/${f}`, readFileSync(new URL(f, dir(part)), 'utf8')]))
const SPEC_MD = readFileSync(new URL('./developers/pof/spec/SPEC.md', import.meta.url), 'utf8')
const PROFILE_MD = readFileSync(new URL('./developers/pof/spec/pumpfun.md', import.meta.url), 'utf8')
const DOCS: Docs = {
  whitepaper: docOf('whitepaper', 'Whitepaper', files('whitepaper')),
  guide: docOf('guide', 'Developer’s Guide', files('guide')),
  spec: specDoc(SPEC_MD, PROFILE_MD),
}

// ---- addresses and the menu ----

test('the addresses: #/developers/pof[/<part>[/<page>[/<heading>]]], anything unknown the introduction', () => {
  assert.deepEqual(pofRoute([]), { view: 'pof', doc: 'intro', page: null, section: null })
  assert.deepEqual(pofRoute(['nope']), { view: 'pof', doc: 'intro', page: null, section: null })
  assert.deepEqual(pofRoute(['whitepaper']), { view: 'pof', doc: 'whitepaper', page: null, section: null })
  assert.deepEqual(pofRoute(['whitepaper', 'protocol', 'anchoring-on-solana']), { view: 'pof', doc: 'whitepaper', page: 'protocol', section: 'anchoring-on-solana' })
  assert.deepEqual(pofRoute(['spec', '6-anchoring', '6-1-the-memo']), { view: 'pof', doc: 'spec', page: '6-anchoring', section: '6-1-the-memo' })
  // Only lower-case ids: anything else (markup, a bad escape) is no page.
  assert.deepEqual(pofRoute(['guide', '<img src=x>', 'a%2']), { view: 'pof', doc: 'guide', page: null, section: null })
  assert.equal(pofRoute(['guide', 'Quickstart']).page, null)
  // A long heading's id (slugify keeps 80 characters) with a repeat suffix still routes.
  const long = slugify('word '.repeat(30))
  assert.equal(long.length, 79)
  const twice = docOf('guide', 'G', { './01-a.md': `# A\n\n## ${'Word '.repeat(30)}\n\n## ${'Word '.repeat(30)}` }).pages[0].outline.map((h) => h.id)
  assert.deepEqual(twice, [long, `${long}-2`])
  assert.equal(pofRoute(['guide', 'a', `${long}-2`]).section, `${long}-2`)
  assert.equal(pofRoute(['guide', 'a', 'x'.repeat(91)]).section, null)
  assert.equal(pofHref('intro'), '#/developers/pof')
  assert.equal(pofHref('spec'), '#/developers/pof/spec')
  assert.equal(pofHref('guide', 'quickstart'), '#/developers/pof/guide/quickstart')
  assert.equal(pofHref('whitepaper', 'protocol', 'assurance-states'), '#/developers/pof/whitepaper/protocol/assurance-states')
  // A heading without its page names only the part.
  assert.equal(pofHref('guide', null, 'x'), '#/developers/pof/guide')
  for (const d of POF_DOCS) {
    const parts = pofHref(d.id).replace(/^#\/developers\/pof\/?/, '').split('/').filter(Boolean)
    assert.equal(pofRoute(parts).doc, d.id)
  }
})

test('the footer’s Proof of Foresight group: its introduction as the heading, then its other three parts (the Developers menu moved to the footer)', () => {
  const f = footerLinks({ view: 'pof', doc: 'whitepaper', page: 'protocol', section: null })
  const pof = f.find((g) => g.label === 'Proof of Foresight')!
  assert.equal(pof.href, '#/developers/pof')
  assert.deepEqual(pof.links.map((l) => `${l.label} ${l.href}`), ['Whitepaper #/developers/pof/whitepaper', 'Developer’s Guide #/developers/pof/guide', 'Specification #/developers/pof/spec'])
  // The part being read is marked (and nothing else, in the footer or the top menu).
  const on = (g: typeof f) => g.flatMap((x) => [x, ...x.links]).filter((l) => l.on).map((l) => l.label)
  assert.deepEqual(on(f), ['Whitepaper'])
  const n = navModel({ view: 'pof', doc: 'whitepaper', page: 'protocol', section: null }, 'on')
  assert.deepEqual(n.filter((e) => e.on).map((e) => e.label), [])
  assert.equal(menuOf(n, 'Specification'), null)
  assert.deepEqual(on(footerLinks({ view: 'pof', doc: 'intro', page: null, section: null })), ['Proof of Foresight'])
  // A Developers page marks its own link only.
  assert.deepEqual(on(footerLinks({ view: 'developers', page: 'api' })), ['Data API'])
})

// ---- the Markdown reader ----

const kinds = (bs: Block[]) => bs.map((b) => b.t)

test('Markdown blocks: headings, paragraphs, fenced code with its language, quotes, rules and figures', () => {
  const b = parseBlocks('# Title\n\nOne\nline.\n\n## Two `code` #\n\n```rust\nfn x() {}\n\n  // kept\n```\n\n> **Draft.** a\n> b\n\n---\n\n::figure flow\n\n~~~\nplain\n~~~')
  assert.deepEqual(kinds(b), ['h', 'p', 'h', 'code', 'quote', 'hr', 'figure', 'code'])
  assert.deepEqual(b[0], { t: 'h', level: 1, text: 'Title', id: '' })
  assert.deepEqual(b[1], { t: 'p', text: 'One\nline.' })
  assert.equal((b[2] as { text: string }).text, 'Two `code`')
  assert.deepEqual(b[3], { t: 'code', lang: 'rust', code: 'fn x() {}\n\n  // kept' })
  assert.deepEqual((b[4] as { blocks: Block[] }).blocks, [{ t: 'p', text: '**Draft.** a\nb' }])
  assert.deepEqual(b[6], { t: 'figure', name: 'flow' })
  assert.deepEqual(b[7], { t: 'code', lang: '', code: 'plain' })
})

test('Markdown lists: continuation lines, nested lists, starts, and a starred word that is not a bullet', () => {
  const b = parseBlocks('3. first\n   goes on\n   *T*’s slot\n4. second\n\n   - nested\n   - again\n\n- a\n- b')
  assert.deepEqual(kinds(b), ['list', 'list'])
  const ol = b[0] as Extract<Block, { t: 'list' }>
  assert.equal(ol.ordered, true)
  assert.equal(ol.start, 3)
  assert.equal(ol.items.length, 2)
  assert.deepEqual(ol.items[0], [{ t: 'p', text: 'first\ngoes on\n*T*’s slot' }])
  assert.deepEqual(kinds(ol.items[1]), ['p', 'list'])
  assert.equal((ol.items[1][1] as Extract<Block, { t: 'list' }>).items.length, 2)
  assert.equal((b[1] as Extract<Block, { t: 'list' }>).items.length, 2)
})

test('Markdown tables: alignment, and pipes inside code or escaped stay in their cell', () => {
  const b = parseBlocks('| A | B |\n|:---|---:|\n| `x | y` | a \\| b |\n| short |')
  assert.deepEqual(b, [{ t: 'table', head: ['A', 'B'], align: ['left', 'right'], rows: [['`x | y`', 'a | b'], ['short', '']] }])
  assert.deepEqual(splitRow('|`a`|b|'), ['`a`', 'b'])
  // An escaped pipe is a pipe, inside a code span too (GFM).
  assert.deepEqual(splitRow('| `a \\| b` | c \\| d |'), ['`a | b`', 'c | d'])
  const cell = (parseBlocks('| H |\n|---|\n| `x \\| y` |')[0] as Extract<Block, { t: 'table' }>).rows[0][0]
  assert.deepEqual(parseInline(cell), [{ t: 'code', v: 'x | y' }])
})

test('Markdown tables need a delimiter row with a pipe and as many cells as the header', () => {
  // A line with a pipe, then a thematic break: a paragraph and a rule, not a one-column table.
  assert.deepEqual(kinds(parseBlocks('a | b\n---')), ['p', 'hr'])
  assert.deepEqual(kinds(parseBlocks('intro\na | b\n---')), ['p', 'hr'])
  // Cells that don't match the header: no table.
  assert.deepEqual(kinds(parseBlocks('| a | b |\n|---|')), ['p'])
  assert.deepEqual(kinds(parseBlocks('a | b\n---|---\n1 | 2')), ['table'])
  assert.deepEqual(kinds(parseBlocks('| one |\n|---|\n| 1 |')), ['table'])
})

test('Markdown inlines: code, strong, emphasis, links and escapes; snake_case stays text', () => {
  assert.deepEqual(parseInline('a `b*c` **d *e*** [f](spec:6.1) \\*g\\* max_seal_delay_slots'), [
    { t: 'text', v: 'a ' },
    { t: 'code', v: 'b*c' },
    { t: 'text', v: ' ' },
    { t: 'strong', c: [{ t: 'text', v: 'd ' }, { t: 'em', c: [{ t: 'text', v: 'e' }] }] },
    { t: 'text', v: ' ' },
    { t: 'link', href: 'spec:6.1', c: [{ t: 'text', v: 'f' }] },
    { t: 'text', v: ' *g* max_seal_delay_slots' },
  ])
  assert.deepEqual(parseInline('see https://c2sp.org/. and <https://x.org/a>'), [
    { t: 'text', v: 'see ' },
    { t: 'link', href: 'https://c2sp.org/', c: [{ t: 'text', v: 'https://c2sp.org/' }] },
    { t: 'text', v: '. and ' },
    { t: 'link', href: 'https://x.org/a', c: [{ t: 'text', v: 'https://x.org/a' }] },
  ])
  // A lone star, a multiplication, is text.
  assert.deepEqual(parseInline('5 * 3'), [{ t: 'text', v: '5 * 3' }])
  // No link inside a link: a link whose text is a URL (or an autolink) is one link.
  assert.deepEqual(parseInline('[https://c2sp.org/](https://c2sp.org/)'), [{ t: 'link', href: 'https://c2sp.org/', c: [{ t: 'text', v: 'https://c2sp.org/' }] }])
  assert.deepEqual(parseInline('[see <https://x.org/> **https://y.org/**](https://z.org/)'), [
    { t: 'link', href: 'https://z.org/', c: [{ t: 'text', v: 'see <https://x.org/> ' }, { t: 'strong', c: [{ t: 'text', v: 'https://y.org/' }] }] },
  ])
  // A destination's parentheses balance; the link ends at the one that closes it.
  assert.deepEqual(parseInline('[w](https://en.wikipedia.org/wiki/Foo_(bar)) after'), [
    { t: 'link', href: 'https://en.wikipedia.org/wiki/Foo_(bar)', c: [{ t: 'text', v: 'w' }] },
    { t: 'text', v: ' after' },
  ])
  assert.deepEqual(parseInline('[w](https://x.org/a\\)b)'), [{ t: 'link', href: 'https://x.org/a\\)b', c: [{ t: 'text', v: 'w' }] }])
  // A code span closes only on a run of exactly as many backticks as opened it.
  assert.deepEqual(parseInline('`a ``` b` c'), [{ t: 'code', v: 'a ``` b' }, { t: 'text', v: ' c' }])
  assert.deepEqual(parseInline('``a ` b ``` c`` d'), [{ t: 'code', v: 'a ` b ``` c' }, { t: 'text', v: ' d' }])
  assert.deepEqual(parseInline('`never closed ``'), [{ t: 'text', v: '`never closed ``' }])
  assert.equal(plainText('4.4 `log`: the *declaration*'), '4.4 log: the declaration')
  assert.equal(slugify('4.2.1 pof/1 entries'), '4-2-1-pof-1-entries')
  assert.equal(slugify('Rules: pre-registration as a log entry'), 'rules-pre-registration-as-a-log-entry')
})

test('only safe links: https, mailto, the site’s routes and the docs’ own schemes', () => {
  assert.equal(linkKind('https://c2sp.org/'), 'external')
  assert.equal(linkKind('mailto:a@b.c'), 'external')
  assert.equal(linkKind('spec:6.1'), 'internal')
  assert.equal(linkKind('wp:protocol/assurance-states'), 'internal')
  assert.equal(linkKind('spec:profile/4-recommended-rules'), 'internal')
  assert.equal(linkKind('#/developers'), 'site')
  for (const bad of ['javascript:alert(1)', 'JavaScript:x', 'data:text/html,x', '//evil.example', '/relative', 'vbscript:x', 'spec:<x>']) assert.equal(linkKind(bad), null, bad)
})

// ---- the docs ----

// The paper's sections, in its order (paper draft 2): the abstract, twelve numbered sections, the disclosure, the references
// and four appendices.
const WHITEPAPER = [
  'abstract',
  'introduction',
  'related-work',
  'threat-model',
  'protocol',
  'counting',
  'verification',
  'privacy',
  'first-implementation',
  'evaluation-plan',
  'results',
  'limitations-and-ethics',
  'conclusion',
  'disclosure',
  'references',
  'appendix-a',
  'appendix-b',
  'appendix-c',
  'appendix-d',
]
const GUIDE = ['quickstart', 'producing', 'anchoring', 'publishing', 'verifying', 'scoring', 'conformance', 'privacy', 'faq']

test('the whitepaper’s nineteen chapters (the paper’s sections) and the guide’s nine pages, in order, each with its title', () => {
  assert.deepEqual(DOCS.whitepaper.pages.map((p) => p.id), WHITEPAPER)
  assert.deepEqual(DOCS.guide.pages.map((p) => p.id), GUIDE)
  assert.deepEqual(DOCS.whitepaper.pages.map((p) => p.title), [
    'Abstract',
    'Introduction',
    'Related work',
    'Threat model',
    'Protocol',
    'Counting, outcomes and coverage',
    'Verification and security argument',
    'Privacy and data',
    'The first implementation',
    'Evaluation plan',
    'Results',
    'Limitations and ethics',
    'Conclusion',
    'Disclosure and availability',
    'References',
    'Appendix A. Protocol details',
    'Appendix B. The pof-pumpfun/1 profile',
    'Appendix C. The first implementation in detail, and status',
    'Appendix D. Planned results',
  ])
  assert.deepEqual(DOCS.guide.pages.map((p) => p.title), ['Quickstart', 'Producing a log', 'Anchoring', 'Publishing', 'Verifying', 'Scoring', 'Conformance', 'Privacy', 'FAQ'])
  // The H1 is the page's title, never repeated in its body.
  for (const d of [DOCS.whitepaper, DOCS.guide]) for (const p of d.pages) assert.ok(!p.blocks.some((b) => b.t === 'h' && b.level === 1), `${d.id}/${p.id}`)
})

test('each page’s outline: its H2 and H3 headings, ids unique on the page', () => {
  const protocol = pageIn(DOCS.whitepaper, 'protocol')
  assert.deepEqual(
    protocol.outline.filter((h) => h.level === 2).map((h) => h.id),
    ['overview', 'entries-and-the-log', 'anchoring-on-solana', 'pins-rotation-and-compromise', 'data-availability-and-evidence', 'assurance-states'],
  )
  assert.ok(protocol.outline.some((h) => h.level === 3 && h.id === 'why-a-memo-and-not-a-contract'))
  // The paper's subsections are the chapters' headings.
  assert.deepEqual(
    pageIn(DOCS.whitepaper, 'counting').outline.map((h) => h.id),
    ['rules-and-claims', 'the-counting-rule', 'outcomes-from-the-chain', 'populations-the-audit-interval-and-the-ladder', 'scores-and-the-record'],
  )
  assert.deepEqual(pageIn(DOCS.whitepaper, 'threat-model').outline.map((h) => h.id), ['parties-and-adversary', 'assumptions', 'attacks-and-responses', 'out-of-scope'])
  for (const d of Object.values(DOCS))
    for (const p of d.pages) {
      const ids = p.outline.map((h) => h.id)
      assert.equal(new Set(ids).size, ids.length, `${d.id}/${p.id}: unique ids`)
      assert.ok(p.outline.every((h) => h.level === 2 || h.level === 3))
      assert.ok(ids.every((id) => headingIds(p).has(id)))
    }
  // A repeated heading gets -2.
  const twice = docOf('guide', 'G', { './01-a.md': '# A\n\n## Same\n\n## Same' })
  assert.deepEqual(twice.pages[0].outline.map((h) => h.id), ['same', 'same-2'])
})

test('previous and next stay inside a part; an unknown page is the part’s first', () => {
  assert.deepEqual(
    (({ prev, next }) => [prev?.id ?? null, next?.id ?? null])(neighbours(DOCS.whitepaper, 'abstract')),
    [null, 'introduction'],
  )
  assert.deepEqual(
    (({ prev, next }) => [prev?.id ?? null, next?.id ?? null])(neighbours(DOCS.whitepaper, 'appendix-d')),
    ['appendix-c', null],
  )
  assert.deepEqual(
    (({ prev, next }) => [prev?.id ?? null, next?.id ?? null])(neighbours(DOCS.guide, 'faq')),
    ['privacy', null],
  )
  assert.deepEqual(
    (({ prev, next }) => [prev?.id ?? null, next?.id ?? null])(neighbours(DOCS.spec, '6-anchoring')),
    ['5-the-log', '7-data-availability'],
  )
  assert.deepEqual(
    (({ prev, next }) => [prev?.id ?? null, next?.id ?? null])(neighbours(DOCS.spec, PROFILE_PAGE)),
    ['appendix-b-references', null],
  )
  assert.equal(pageIn(DOCS.guide, 'nope').id, 'quickstart')
  assert.equal(pageIn(DOCS.guide, null).id, 'quickstart')
})

test('every link on every page goes somewhere: the docs’ own links resolve, the rest are https', () => {
  let internal = 0
  for (const d of [DOCS.whitepaper, DOCS.guide])
    for (const p of d.pages)
      for (const href of linksOf(p)) {
        const kind = linkKind(href)
        assert.ok(kind === 'internal' || (kind === 'external' && href.startsWith('https://')) || kind === 'site', `${d.id}/${p.id}: ${href}`)
        if (kind === 'internal') {
          internal++
          assert.ok(resolveLink(href, DOCS), `${d.id}/${p.id}: ${href} names nothing`)
        }
      }
  assert.ok(internal > 60, `${internal} internal links`)
  assert.equal(resolveLink('spec:6.1', DOCS), '#/developers/pof/spec/6-anchoring/6-1-the-memo')
  assert.equal(resolveLink('spec:10', DOCS), '#/developers/pof/spec/10-scoring-and-the-record')
  assert.equal(resolveLink('spec:A', DOCS), '#/developers/pof/spec/appendix-a-constants')
  assert.equal(resolveLink('wp:protocol/assurance-states', DOCS), '#/developers/pof/whitepaper/protocol/assurance-states')
  assert.equal(resolveLink('spec:profile', DOCS), '#/developers/pof/spec/profile-pumpfun')
  assert.equal(resolveLink('spec:profile/3-outcome-pumpswap-reserve-twab-below-1', DOCS), '#/developers/pof/spec/profile-pumpfun/3-outcome-pumpswap-reserve-twab-below-1')
  assert.equal(resolveLink('guide:quickstart', DOCS), '#/developers/pof/guide/quickstart')
  assert.equal(resolveLink('pof:intro', DOCS), '#/developers/pof')
  for (const bad of ['spec:99', 'spec:6.99', 'spec:profile/nope', 'spec:profiles', 'wp:nope', 'wp:protocol/nope', 'guide:faq/nope', 'pof:other']) assert.equal(resolveLink(bad, DOCS), null, bad)
  // Without the profile, its links name nothing.
  assert.equal(resolveLink('spec:profile', { ...DOCS, spec: specDoc(SPEC_MD) }), null)
})

test('every figure placed exists, every {{setting}} is filled, and every code block names its language', () => {
  const seen = new Set<string>()
  for (const d of [DOCS.whitepaper, DOCS.guide])
    for (const p of d.pages) {
      for (const f of figuresOf(p)) {
        assert.ok((FIGURES as readonly string[]).includes(f), `${d.id}/${p.id}: ::figure ${f}`)
        seen.add(f)
      }
      const walk = (bs: Block[]): void =>
        bs.forEach((b) => {
          if (b.t === 'code') assert.ok(b.lang, `${d.id}/${p.id}: a code block without a language`)
          if (b.t === 'p') assert.ok(!/\{\{[a-z-]+\}\}/.test(b.text), `${d.id}/${p.id}: ${b.text.slice(0, 60)}`)
          if (b.t === 'list') b.items.forEach(walk)
          if (b.t === 'quote') walk(b.blocks)
        })
      walk(p.blocks)
    }
  // Every figure is used somewhere (the pitch page draws "overview" and the two callouts too).
  for (const f of FIGURES) assert.ok(seen.has(f), `::figure ${f} is placed somewhere`)
  // The paper's seven figures are in the whitepaper, in the paper's order.
  const wpFigures = DOCS.whitepaper.pages.flatMap((p) => figuresOf(p)).filter((f) => !['brain-status', 'repo-status'].includes(f))
  assert.deepEqual([...new Set(wpFigures)], ['overview', 'memo-chain', 'timeline', 'reserve', 'ladder', 'scoring', 'rules'])
  for (const part of ['whitepaper', 'guide']) for (const md of Object.values(files(part))) assert.ok(!/\{\{[a-z-]+\}\}/.test(fillVars(md)), 'no {{name}} left')
  assert.equal(fillVars('{{origin}} {{nope}}', VARS), `${VARS.origin} {{nope}}`)
})

test('the whitepaper is version 1.0 of the paper and describes pof/1 draft 2; no page claims the protocol is final', () => {
  assert.equal(VARS.draft, 'pof/1-draft2')
  const abstract = JSON.stringify(pageIn(DOCS.whitepaper, 'abstract').blocks)
  assert.match(abstract, /Version 1\.0, 21 December 2026/)
  assert.match(abstract, /draft 2/)
  assert.match(abstract, /pof\/1-draft2/)
  assert.doesNotMatch(abstract, /Draft 2, 20 December|for author review|Not for circulation/)
  // Paper 1.0's changes (proof-of-foresight eaafc44): "an earlier draft", mainnet sealing, Appendix C's status.
  const intro = JSON.stringify(pageIn(DOCS.whitepaper, 'introduction').blocks)
  assert.match(intro, /which an earlier draft of this paper conflated/)
  assert.match(intro, /As of 21 December 2026 the specification is at draft 2, the producer's first scheme, `mb-anchor\/1`, now seals its checks on Solana mainnet/)
  const status = (pageIn(DOCS.whitepaper, 'appendix-c').blocks.find((b) => b.t === 'table') as Extract<Block, { t: 'table' }>).rows
  const row = (c: string) => status.find((r) => r[0].startsWith(c))?.[1]
  assert.match(row('Producer: `mb-anchor/1`') ?? '', /^On Solana mainnet since 21 December 2026, 13:50 UTC/)
  assert.equal(row('Interim upgrade'), 'Deployed 21 December 2026')
  assert.match(row('Mainnet anchoring') ?? '', /^On for `mb-anchor\/1`/)
  for (const d of [DOCS.whitepaper, DOCS.guide]) for (const p of d.pages) assert.ok(!/pof\/1 is final|final version of pof|pof\/1-draft1\b(?![^.]*draft 2)/i.test(JSON.stringify(p.blocks)), `${d.id}/${p.id}`)
})

// What the site may not say while the paper and the producer are as they are (paper 1.0, archived on Zenodo on 22
// December 2026): no placeholder or open author decision from the paper, no Zenodo DOI but the paper's own two, no
// claim that the repository can be cloned or that the Brain's log is live, and none of draft 1's withdrawn claims.
test('no placeholder, open author decision or withdrawn claim on any page', () => {
  const md = [...Object.values(files('whitepaper')), ...Object.values(files('guide'))].join('\n')
  const view = ['PofView.tsx', 'PofFigures.tsx', 'PofCard.tsx'].map((f) => readFileSync(new URL(`./developers/pof/${f}`, import.meta.url), 'utf8')).join('\n')
  for (const text of [md, view]) {
    for (const bad of [
      /PLACEHOLDER/i,
      /for the author/i,
      /author to (decide|confirm)/i,
      /trading statement/i,
      /not for circulation/i,
      /\[public URL/i,
      /\[pending/i,
      /\[archive/i,
      /\[wording/i,
      /suggested text/i,
      // Quoted or asked, as what pof/1 does not claim, it may appear.
      /(?<!"|that )every forecast (is|was|gets|goes) (recorded|logged|sealed)/i,
      // Draft 1's erasure claim (deleting a salt) may be described only as withdrawn; nothing may offer erasure.
      /(can|could|may|will) be erased|erasure (is|works)|delete (the|its|your) salt|creators? (are|is) (carried|kept) as salted/i,
      /pof-reveal|creator_commit/,
      /pool-sol-below/,
    ])
      assert.ok(!bad.test(text), `${bad}: ${text.match(bad)?.[0]}`)
    // Zenodo only as the paper's own deposit: this version's DOI and the concept DOI, nothing else.
    for (const z of text.match(/zenodo\.\d+/gi) ?? []) assert.ok(['zenodo.25524316', 'zenodo.25524315'].includes(z.toLowerCase()), z)
    // The repository opens later; nothing says it can be cloned now.
    assert.ok(!/git clone|opens to the public soon/i.test(text), 'the repository is private')
  }
  // Outcome tampering is detected, not prevented (the paper's Table 2).
  const table = pageIn(DOCS.whitepaper, 'threat-model').blocks.find((b) => b.t === 'table') as Extract<Block, { t: 'table' }>
  const status = (attack: string) => table.rows.find((r) => r[0] === attack)?.[2]
  assert.equal(status('Outcome tampering'), 'Detected')
  assert.equal(status('Forecasts never logged'), 'Not addressed')
  assert.equal(status('Many logs, keys or models (Sybil)'), 'Not addressed')
  assert.equal(status('Omission'), 'Disclosed')
  // The disclosure as the paper decided it (proof-of-foresight 89deed8): use of AI, competing interests, trading.
  const disclosure = pageIn(DOCS.whitepaper, 'disclosure')
  assert.deepEqual(disclosure.outline.map((h) => h.text), ['Use of AI', 'Competing interests', 'Trading', 'Availability'])
  const words = JSON.stringify(disclosure.blocks)
  assert.match(words, /written with the assistance of AI models \(Anthropic's Claude\), working under the author's direction/)
  assert.match(words, /Every cited source was opened and checked before it was cited\. The author reviewed and takes responsibility for all content\./)
  assert.match(words, /The author and the service do not trade coins the producer forecasts\./)
  assert.match(words, /never forecasts that token/)
  // Results are pending, and say so.
  assert.match(JSON.stringify(pageIn(DOCS.whitepaper, 'results').blocks), /Results are pending/)
})

// ---- the paper: its PDF, its DOI, how to cite it ----

test('the PDF is on this site, under web/public, and is a PDF', () => {
  assert.equal(PAPER_VERSION, '1.0')
  assert.match(PAPER_PDF, /^\/developers\/pof\/proof-of-foresight-v1\.0\.pdf$/)
  const pdf = readFileSync(new URL(`../../public${PAPER_PDF}`, import.meta.url))
  assert.equal(pdf.subarray(0, 5).toString('latin1'), '%PDF-')
  assert.ok(pdf.length > 100_000, `${pdf.length} bytes`)
})

test('the DOI line: shown only when a DOI is set, the concept DOI first as "all versions", linked to doi.org', () => {
  // The deposited paper (Zenodo, 2026-12-22): the concept DOI first, then this version's.
  assert.equal(PAPER_DOI, '10.5281/zenodo.25524316')
  assert.equal(PAPER_CONCEPT_DOI, '10.5281/zenodo.25524315')
  assert.deepEqual(doiLines(PAPER_DOI, PAPER_CONCEPT_DOI), [
    { label: 'DOI', doi: '10.5281/zenodo.25524315', href: 'https://doi.org/10.5281/zenodo.25524315', note: 'all versions' },
    { label: 'This version', doi: '10.5281/zenodo.25524316', href: 'https://doi.org/10.5281/zenodo.25524316', note: 'version 1.0' },
  ])
  // No DOI: no line.
  assert.deepEqual(doiLines(null, null), [])
  // A fixture: the DOIs Zenodo gives.
  assert.deepEqual(doiLines(null, '10.5281/zenodo.1234567'), [{ label: 'DOI', doi: '10.5281/zenodo.1234567', href: 'https://doi.org/10.5281/zenodo.1234567', note: 'all versions' }])
  assert.deepEqual(doiLines('10.5281/zenodo.1234568', '10.5281/zenodo.1234567'), [
    { label: 'DOI', doi: '10.5281/zenodo.1234567', href: 'https://doi.org/10.5281/zenodo.1234567', note: 'all versions' },
    { label: 'This version', doi: '10.5281/zenodo.1234568', href: 'https://doi.org/10.5281/zenodo.1234568', note: 'version 1.0' },
  ])
  // Something that isn't a DOI is never linked.
  assert.deepEqual(doiLines('javascript:alert(1)', 'https://evil.example/'), [])
})

test('"Cite this": this version\'s DOI when set, else the concept DOI, else this site; BibTeX that parses as one entry', () => {
  const site = citation(null, null)
  assert.equal(site.href, PAPER_URL)
  assert.equal(
    site.text,
    `Radoff, J. (2026). Proof of Foresight: A Transparency-Log Protocol for Population-Auditable Forecast Track Records (Version 1.0). Metavert. ${PAPER_URL}`,
  )
  assert.match(site.bibtex, /^@misc\{radoff2026foresight,\n/)
  assert.match(site.bibtex, /\n  month     = dec,\n/)
  assert.match(site.bibtex, /\n  version   = \{1\.0\},\n/)
  assert.doesNotMatch(site.bibtex, /doi\s*=/)
  assert.match(site.bibtex, /\n\}$/)
  const zen = citation('10.5281/zenodo.1234568', '10.5281/zenodo.1234567')
  // It names version 1.0, so it cites that version's DOI, never the concept DOI that follows later versions (review F4).
  assert.equal(zen.href, 'https://doi.org/10.5281/zenodo.1234568')
  assert.ok(zen.text.endsWith('(Version 1.0). Zenodo. https://doi.org/10.5281/zenodo.1234568'), zen.text)
  assert.match(zen.bibtex, /\n  publisher = \{Zenodo\},\n/)
  assert.match(zen.bibtex, /\n  title     = \{\{Proof of Foresight: /)
  assert.ok(site.text.includes('(Version 1.0). Metavert. http://localhost/'), site.text)
  assert.match(zen.bibtex, /\n  doi       = \{10\.5281\/zenodo\.1234568\},\n/)
  assert.match(zen.bibtex, /\n  publisher = \{Zenodo\},\n/)
  // Only this version's DOI: that one. Only the concept DOI: that one.
  assert.equal(citation('10.5281/zenodo.1234568', null).href, 'https://doi.org/10.5281/zenodo.1234568')
  assert.equal(citation(null, '10.5281/zenodo.1234567').href, 'https://doi.org/10.5281/zenodo.1234567')
  // Braces balance in both.
  for (const b of [site.bibtex, zen.bibtex]) assert.equal((b.match(/\{/g) ?? []).length, (b.match(/\}/g) ?? []).length)
})

// ---- the specification ----

test('SPEC.md and the pump.fun profile are bundled byte for byte as the sync script recorded them', () => {
  for (const [file, src] of [
    ['SPEC.md', SPEC_SOURCE],
    ['pumpfun.md', PROFILE_SOURCE],
  ] as const) {
    const sha = createHash('sha256').update(readFileSync(new URL(`./developers/pof/spec/${file}`, import.meta.url))).digest('hex')
    assert.equal(sha, src.sha256, `${file} changed: rerun scripts/sync-pof-spec.sh instead of editing it`)
    assert.match(src.commit, /^[0-9a-f]{40}$/)
    assert.match(src.committed, /^\d{4}-\d{2}-\d{2}$/)
  }
  assert.equal(PROFILE_SOURCE.path, 'profiles/pumpfun.md')
  // Draft 2, as the pages say.
  assert.match(SPEC_MD, /Status: \*\*draft 2\*\*/)
  assert.match(SPEC_MD, /pof\/1-draft2/)
  assert.match(PROFILE_MD, /Status: \*\*draft 2\*\*/)
})

test('the specification as pages: its introduction, its fifteen sections and two appendices, with their numbers, then the profile', () => {
  const spec = DOCS.spec
  assert.equal(spec.pages.length, 19)
  assert.equal(spec.pages[0].id, 'introduction')
  assert.equal(spec.pages[0].label, 'Introduction')
  assert.match(spec.pages[0].title, /^Proof of Foresight: protocol pof\/1$/)
  // Headings before the first numbered section keep their levels; only a numbered section's move up one.
  const small = specDoc('# T\n\n## Changes\n\n### One change\n\n## 1. First\n\n### 1.1 Part\n\n#### 1.1.1 Detail')
  assert.deepEqual(small.pages[0].outline.map((h) => [h.id, h.level]), [['changes', 2], ['one-change', 3]])
  assert.deepEqual(small.pages[1].outline.map((h) => [h.id, h.level]), [['1-1-part', 2], ['1-1-1-detail', 3]])
  // The changelog and the contents stay on the introduction.
  assert.deepEqual(
    spec.pages[0].outline.map((h) => h.id),
    ['changes-in-draft-2', 'contents'],
  )
  assert.deepEqual(
    spec.pages.slice(1, -1).map((p) => p.title.split(' ')[0] === 'Appendix' ? p.title.slice(0, 10) : p.title.split('.')[0]),
    ['1', '2', '3', '4', '5', '6', '7', '8', '9', '10', '11', '12', '13', '14', '15', 'Appendix A', 'Appendix B'],
  )
  // The profile is its own page, last, its sections its headings.
  const profile = spec.pages.at(-1)!
  assert.equal(profile.id, PROFILE_PAGE)
  assert.equal(profile.label, 'Profile: pof-pumpfun/1')
  assert.match(profile.title, /^Proof of Foresight profile pof-pumpfun\/1: pump\.fun graduations and PumpSwap reserves$/)
  assert.deepEqual(profile.outline.filter((h) => h.level === 2).map((h) => h.id), [
    '1-what-the-methods-measure',
    '2-population-pumpfun-graduations-1',
    '3-outcome-pumpswap-reserve-twab-below-1',
    '4-recommended-rules',
    '5-vectors',
  ])
  for (const m of PROFILE_MD.matchAll(/^#{2,4} (.+)$/gm)) assert.ok(headingIds(profile).has(slugify(plainText(m[1]))), m[1])
  // A section number never lands on the profile.
  assert.equal(specSection(spec, '3')?.page, '3-roles-and-trust')
  // Every word of the spec is on some page: each `##`/`###` heading appears as a page or a heading.
  for (const m of SPEC_MD.matchAll(/^#{2,4} (.+)$/gm)) {
    const words = plainText(m[1])
    assert.ok(spec.pages.some((p) => p.title === words || headingIds(p).has(slugify(words))), words)
  }
  assert.deepEqual(specSection(spec, '6.1'), { page: '6-anchoring', section: '6-1-the-memo' })
  assert.deepEqual(specSection(spec, '4.2.1'), { page: '4-entries', section: '4-2-1-pof-1-entries' })
  assert.deepEqual(specSection(spec, '9'), { page: '9-verification', section: null })
  assert.deepEqual(specSection(spec, 'B'), { page: 'appendix-b-references', section: null })
  assert.equal(specSection(spec, '16'), null)
  // The tables and code survive: the violation codes' table has every code.
  const codes = pageIn(spec, '9-verification').blocks.find((b) => b.t === 'table' && b.head[0] === 'Code') as Extract<Block, { t: 'table' }>
  assert.ok(codes.rows.length >= 20)
})

test('"On this page" follows the reader: the last heading scrolled past the top', () => {
  assert.equal(currentHeading([]), null)
  assert.equal(currentHeading([{ id: 'a', top: 300 }, { id: 'b', top: 900 }]), 'a')
  assert.equal(currentHeading([{ id: 'a', top: -200 }, { id: 'b', top: 50 }, { id: 'c', top: 600 }]), 'b')
  assert.equal(currentHeading([{ id: 'a', top: -900 }, { id: 'b', top: -300 }]), 'b')
})

test('the film panel: only an uploaded Proof of Foresight film from this site’s own film route', () => {
  const ok = { id: 'pof', title: 'Proof of Foresight: a new protocol', note: 'What it is.', available: true, url: '/api/community/films/pof', poster: '/api/community/films/pof/poster' }
  assert.deepEqual(filmOf({ films: [ok] }), { title: ok.title, note: ok.note, url: ok.url, poster: ok.poster })
  // Not uploaded, another film, or nothing: no panel.
  assert.equal(filmOf({ films: [{ ...ok, available: false }] }), null)
  assert.equal(filmOf({ films: [{ ...ok, id: 'launch' }] }), null)
  for (const v of [null, undefined, 'x', {}, { films: 'x' }]) assert.equal(filmOf(v), null)
  // Only this site's own film route plays; anything else is no panel, and a foreign title card is dropped.
  for (const url of ['https://evil.example/pof.mp4', '/api/community/vision/file?t=x', 'javascript:alert(1)', '/api/community/films/pof/../../vision/file?film=launch&t=x', '/api/community/films/pofX', '//evil.example/api/community/films/pof', '/api/community/films/pof?t=x']) assert.equal(filmOf({ films: [{ ...ok, url }] }), null, url)
  // A version (each upload's own address) is kept.
  assert.equal(filmOf({ films: [{ ...ok, url: '/api/community/films/pof?v=1797950000', poster: '/api/community/films/pof/poster?v=1797950000' }] })?.url, '/api/community/films/pof?v=1797950000')
  assert.equal(filmOf({ films: [{ ...ok, poster: 'https://evil.example/p.jpg' }] })?.poster, null)
})

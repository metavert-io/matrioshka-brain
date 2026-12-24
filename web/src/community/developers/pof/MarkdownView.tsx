// MarkdownView: draws the blocks markdown.ts read as React elements: every piece of text is a
// React text node (never HTML), links only to https, mailto, the site's own
// hash routes and the docs' own schemes (spec:, wp:, guide:, pof:), each
// resolved to its address; a link that names nothing is drawn as text. Code
// blocks use the Developers pages' Code (with its copy button); adjacent code
// blocks in different languages (Rust, Python, TypeScript…) become one block
// with a tab for each. Headings carry an id and a link to themselves.
import { Fragment, useId, useRef, useState, type KeyboardEvent, type ReactNode } from 'react'
import { onHeadingLink } from './headingLink'
import { C, Code, CopyButton } from '../parts'
import { linkKind, parseInline, plainText, type Block, type Inline } from './markdown'
import { POF_REPO, POF_REPO_PUBLIC, isFigure, pofHref, resolveLink, type Docs, type FigureName, type PofDoc } from './pof'

export type Ctx = {
  docs: Docs
  /** The page being drawn, for its headings' own links. */
  doc: Exclude<PofDoc, 'intro'>
  page: string
  figure: (name: FigureName) => ReactNode
}

const LANGS: Record<string, string> = {
  rust: 'Rust',
  rs: 'Rust',
  python: 'Python',
  py: 'Python',
  typescript: 'TypeScript',
  ts: 'TypeScript',
  javascript: 'JavaScript',
  js: 'JavaScript',
  go: 'Go',
  sh: 'Shell',
  shell: 'Shell',
  bash: 'Shell',
  json: 'JSON',
  text: '',
  dns: 'DNS',
  http: 'HTTP',
}
/** Languages that make tabs when blocks in several of them sit together. */
const TABBED = new Set(['Rust', 'Python', 'TypeScript', 'JavaScript', 'Go'])
const langName = (lang: string) => (lang in LANGS ? LANGS[lang] : lang.toUpperCase())

export function Markdown({ blocks, ctx }: { blocks: Block[]; ctx: Ctx }) {
  return <>{groups(blocks).map((g, i) => (Array.isArray(g) ? <CodeTabs key={i} blocks={g} /> : <BlockView key={i} b={g} ctx={ctx} />))}</>
}

type CodeBlock = Extract<Block, { t: 'code' }>

/** Runs of two or more adjacent code blocks, each in a different tabbed language, as one group. */
function groups(blocks: Block[]): (Block | CodeBlock[])[] {
  const out: (Block | CodeBlock[])[] = []
  let run: CodeBlock[] = []
  const flush = () => {
    if (run.length > 1) out.push(run)
    else if (run.length === 1) out.push(run[0])
    run = []
  }
  for (const b of blocks) {
    const name = b.t === 'code' ? langName(b.lang) : ''
    if (b.t === 'code' && TABBED.has(name) && !run.some((r) => langName(r.lang) === name)) {
      run.push(b)
      continue
    }
    flush()
    if (b.t === 'code' && TABBED.has(name)) run.push(b)
    else out.push(b)
  }
  flush()
  return out
}

function BlockView({ b, ctx }: { b: Block; ctx: Ctx }) {
  switch (b.t) {
    case 'h':
      return <HeadingView b={b} ctx={ctx} />
    case 'p':
      return <p className="max-w-[74ch]">{inlines(parseInline(b.text), ctx)}</p>
    case 'code':
      return <Code code={b.code} label={langName(b.lang)} />
    case 'list': {
      const items = b.items.map((item, i) => (
        <li key={i} className="pl-1">
          <div className="flex flex-col gap-2">
            <Markdown blocks={item} ctx={ctx} />
          </div>
        </li>
      ))
      return b.ordered ? (
        <ol start={b.start} className="flex max-w-[74ch] list-decimal flex-col gap-1.5 pl-6 marker:text-muted">
          {items}
        </ol>
      ) : (
        <ul className="flex max-w-[74ch] list-disc flex-col gap-1.5 pl-5 marker:text-muted">{items}</ul>
      )
    }
    case 'quote':
      return (
        <div className="flex max-w-[74ch] flex-col gap-2 rounded-[3px] border-l-2 border-accent bg-surface px-4 py-3" data-k="callout">
          <Markdown blocks={b.blocks} ctx={ctx} />
        </div>
      )
    case 'table':
      return (
        <div className="scroll-x min-w-0 overflow-x-auto">
          <table className="w-full text-sm">
            <thead className="text-left text-xs text-muted">
              <tr>
                {b.head.map((h, i) => (
                  <th key={i} className="py-1.5 pr-4 align-bottom font-medium" style={b.align[i] ? { textAlign: b.align[i]! } : undefined}>
                    {inlines(parseInline(h), ctx)}
                  </th>
                ))}
              </tr>
            </thead>
            <tbody>
              {b.rows.map((r, i) => (
                <tr key={i} className="border-t border-line align-top">
                  {r.map((c, k) => (
                    <td key={k} className={`py-1.5 pr-4 ${k === 0 ? 'min-w-[7rem]' : 'min-w-[9rem]'}`} style={b.align[k] ? { textAlign: b.align[k]! } : undefined}>
                      {inlines(parseInline(c), ctx)}
                    </td>
                  ))}
                </tr>
              ))}
            </tbody>
          </table>
        </div>
      )
    case 'hr':
      return <hr className="border-line" />
    case 'figure':
      return isFigure(b.name) ? <>{ctx.figure(b.name)}</> : null
  }
}

function HeadingView({ b, ctx }: { b: Extract<Block, { t: 'h' }>; ctx: Ctx }) {
  const level = Math.min(6, Math.max(2, b.level))
  const href = pofHref(ctx.doc, ctx.page, b.id)
  const words = plainText(b.text)
  const cls = level === 2 ? 'mt-5 text-lg font-medium tracking-tight' : level === 3 ? 'mt-3 text-base font-medium' : 'mt-2 text-sm font-medium'
  const body = (
    <>
      {inlines(parseInline(b.text), ctx)}
      <a
        href={href}
        onClick={(e) => onHeadingLink(e, b.id)}
        aria-label={`Link to “${words}”`}
        className="ml-2 text-muted no-underline opacity-0 transition-opacity group-hover:opacity-100 focus-visible:opacity-100 [@media(hover:none)]:opacity-40"
      >
        #
      </a>
    </>
  )
  const props = { id: `h-${b.id}`, 'data-heading': b.id, className: `group scroll-mt-4 ${cls}` }
  if (level === 2) return <h2 {...props}>{body}</h2>
  if (level === 3) return <h3 {...props}>{body}</h3>
  if (level === 4) return <h4 {...props}>{body}</h4>
  if (level === 5) return <h5 {...props}>{body}</h5>
  return <h6 {...props}>{body}</h6>
}

/** A link to the protocol’s repository, while it is private: its words, and that it opens to the public later. */
export function RepoLink({ href = POF_REPO, children }: { href?: string; children: ReactNode }) {
  if (POF_REPO_PUBLIC)
    return (
      <a href={href} target="_blank" rel="noreferrer">
        {children}
      </a>
    )
  return (
    <span data-k="repo-private">
      {children} <span className="text-xs text-muted">(the repository opens to the public later)</span>
    </span>
  )
}

function inlines(xs: Inline[], ctx: Pick<Ctx, 'docs'>): ReactNode[] {
  return xs.map((x, i) => {
    switch (x.t) {
      case 'text':
        return <Fragment key={i}>{x.v}</Fragment>
      case 'code':
        return <C key={i}>{x.v}</C>
      case 'em':
        return <em key={i}>{inlines(x.c, ctx)}</em>
      case 'strong':
        return (
          <strong key={i} className="font-semibold">
            {inlines(x.c, ctx)}
          </strong>
        )
      case 'link': {
        const kind = linkKind(x.href)
        const words = inlines(x.c, ctx)
        if (kind === 'external') {
          if (x.href.startsWith(POF_REPO)) return <RepoLink key={i} href={x.href}>{words}</RepoLink>
          return (
            <a key={i} href={x.href} target="_blank" rel="noreferrer">
              {words}
            </a>
          )
        }
        if (kind === 'site')
          return (
            <a key={i} href={x.href}>
              {words}
            </a>
          )
        if (kind === 'internal') {
          const to = resolveLink(x.href, ctx.docs)
          if (to)
            return (
              <a key={i} href={to}>
                {words}
              </a>
            )
        }
        return <Fragment key={i}>{words}</Fragment>
      }
    }
  })
}

/** Code in several languages, one tab each (arrow keys move between tabs), with the copy button for the one showing. */
function CodeTabs({ blocks }: { blocks: CodeBlock[] }) {
  const [chosen, setAt] = useState(0)
  // Never past the last block, whatever was chosen before.
  const at = Math.min(chosen, blocks.length - 1)
  const id = useId()
  const ref = useRef<HTMLElement>(null)
  const tabs = useRef<(HTMLButtonElement | null)[]>([])
  const key = (e: KeyboardEvent) => {
    if (e.key !== 'ArrowRight' && e.key !== 'ArrowLeft') return
    e.preventDefault()
    const n = (at + (e.key === 'ArrowRight' ? 1 : blocks.length - 1)) % blocks.length
    setAt(n)
    tabs.current[n]?.focus()
  }
  const cur = blocks[at]
  return (
    <figure className="flex min-w-0 flex-col gap-1" data-testid="pof-code-tabs">
      <figcaption className="flex min-h-6 items-end justify-between gap-3 text-xs text-muted">
        <span role="tablist" aria-label="Language" className="flex flex-wrap gap-1" onKeyDown={key}>
          {blocks.map((b, i) => (
            <button
              key={i}
              ref={(el) => {
                tabs.current[i] = el
              }}
              type="button"
              role="tab"
              id={`${id}-t${i}`}
              aria-selected={i === at}
              aria-controls={`${id}-p`}
              tabIndex={i === at ? 0 : -1}
              onClick={() => setAt(i)}
              className={`-mb-px cursor-pointer border-b-2 px-2 py-1 text-xs ${i === at ? 'border-ink font-medium text-ink' : 'border-transparent text-muted hover:text-ink'}`}
            >
              {langName(b.lang)}
            </button>
          ))}
        </span>
        <CopyButton text={cur.code} target={() => ref.current} />
      </figcaption>
      <pre id={`${id}-p`} role="tabpanel" aria-labelledby={`${id}-t${at}`} className="max-h-[32rem] min-w-0 overflow-auto rounded-[3px] border border-line bg-surface p-3 font-mono text-xs leading-relaxed">
        <code ref={ref}>{cur.code}</code>
      </pre>
    </figure>
  )
}

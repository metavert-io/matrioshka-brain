// The reference a Developers page draws from /developers/openapi.json (read by
// openapi.ts): the page's operations in groups, each with its method and path,
// what it does, who may call it, its parameters, request body and responses
// (with examples, folded) and a line to try it. Everything from the document
// is drawn as React text. Read once per page load and shared by the pages.
import { useEffect, useState } from 'react'
import { Notice } from '../../components/ui'
import { cantLoad } from '../../states'
import { Tag } from '../ui'
import { OPENAPI_URL, PAGE_OPS, SITE } from './developers'
import { curlLine, exampleText, groupOps, opAnchor, readSpec, type Operation, type Spec } from './openapi'
import { Code, Section } from './parts'

let cached: Promise<Spec> | null = null
function loadSpec(): Promise<Spec> {
  cached ??= fetch(OPENAPI_URL, { credentials: 'omit' })
    .then(async (r) => {
      if (!r.ok) throw new Error(`/developers/openapi.json: HTTP ${r.status}`)
      const spec = readSpec(await r.json(), SITE)
      if (!spec) throw new Error('the reference file isn’t an OpenAPI 3 document')
      return spec
    })
    .catch((e: unknown) => {
      cached = null
      throw e
    })
  return cached
}

export function Reference({ page, title = 'Reference' }: { page: keyof typeof PAGE_OPS; title?: string }) {
  const [spec, setSpec] = useState<Spec | null>(null)
  const [error, setError] = useState<string | null>(null)
  // Read again every 30 seconds until it reads, as the error says.
  const [attempt, setAttempt] = useState(0)
  useEffect(() => {
    let live = true
    let again: ReturnType<typeof setTimeout> | undefined
    loadSpec().then(
      (s) => {
        if (!live) return
        setSpec(s)
        setError(null)
      },
      (e: unknown) => {
        if (!live) return
        setError((e as Error).message || 'unreadable')
        again = setTimeout(() => setAttempt((n) => n + 1), 30_000)
      },
    )
    return () => {
      live = false
      clearTimeout(again)
    }
  }, [attempt])
  if (!spec)
    return (
      <Section title={title}>
        {error ? <Notice state="error">{cantLoad('the reference', error)}</Notice> : <div data-state="loading" aria-label="Loading the reference" className="h-40 rounded-[3px] bg-surface" />}
      </Section>
    )
  const ops = spec.operations.filter(PAGE_OPS[page])
  if (!ops.length)
    return (
      <Section title={title}>
        <Notice state="empty">The reference has no routes for this page yet. They appear here once the brain’s OpenAPI file lists them.</Notice>
      </Section>
    )
  return (
    <div className="flex min-w-0 flex-col gap-4" data-testid="dev-reference" data-page={page}>
      <p className="text-xs text-muted">
        From the OpenAPI file at{' '}
        <a href={OPENAPI_URL} target="_blank" rel="noreferrer">
          /developers/openapi.json
        </a>
        {spec.version && ` (version ${spec.version})`}. Every operation has a line to try it; examples are folded under each response.
      </p>
      {groupOps(ops, spec.tags).map((g) => (
        <Section key={g.name} title={g.name} note={g.description || undefined}>
          <div className="flex flex-col divide-y divide-line">
            {g.ops.map((o) => (
              <Op key={o.id} o={o} server={spec.server} />
            ))}
          </div>
        </Section>
      ))}
    </div>
  )
}

/** Text from the document with its `code` spans as inline code: React text either way, never HTML. */
function Words({ text }: { text: string }) {
  return (
    <>
      {text.split('`').map((part, i) =>
        i % 2 ? (
          <code key={i} className="rounded-[2px] bg-surface px-1 font-mono text-[0.85em] break-words">
            {part}
          </code>
        ) : (
          part
        ),
      )}
    </>
  )
}

/** Who may call it, in words: "Key optional", "Needs a partner key or owner token". */
function authWords(o: Operation): string | null {
  if (o.auth === 'none') return null
  if (o.auth === 'optional') return 'Key optional'
  const names = o.needs.map((n) => n.words)
  if (!names.length) return 'Key needed'
  return `Needs a ${names.length > 1 ? `${names.slice(0, -1).join(', ')} or ${names[names.length - 1]}` : names[0]}`
}

function Op({ o, server }: { o: Operation; server: string }) {
  const auth = authWords(o)
  return (
    <article id={opAnchor(o)} data-op={`${o.method} ${o.path}`} className="flex min-w-0 flex-col gap-3 py-4 first:pt-0 last:pb-0">
      <header className="flex min-w-0 flex-wrap items-center gap-x-2 gap-y-1">
        <span className="rounded-[3px] border border-ink px-1.5 py-px font-mono text-xs font-medium">{o.websocket ? 'WS' : o.method}</span>
        <code className="min-w-0 font-mono text-sm break-all">{o.path}</code>
        {o.websocket && <Tag>WebSocket</Tag>}
        {auth && <Tag strong={o.auth === 'required'}>{auth}</Tag>}
        {o.deprecated && <Tag>Deprecated</Tag>}
      </header>
      {o.summary && <p className="font-medium">{o.summary}</p>}
      {o.description && (
        <p className="max-w-[80ch] whitespace-pre-line text-muted">
          <Words text={o.description} />
        </p>
      )}
      {o.params.length > 0 && <Params o={o} />}
      {o.body && (
        <div className="flex flex-col gap-1">
          <p className="text-xs text-muted">
            Request body ({o.body.contentType}
            {o.body.type ? `, ${o.body.type}` : ''}){o.body.required ? '' : ', optional'}
            {o.body.description ? `: ${o.body.description}` : ''}
          </p>
          {o.body.example !== undefined && <Code code={exampleText(o.body.example)} />}
        </div>
      )}
      {o.responses.length > 0 && (
        <div className="flex flex-col gap-1.5">
          <p className="text-xs text-muted">Responses</p>
          <ul className="flex flex-col gap-1.5">
            {o.responses.map((r) => (
              <li key={r.status} data-status={r.status} className="min-w-0">
                {r.example !== undefined ? (
                  <details className="min-w-0">
                    <summary className="cursor-pointer">
                      <span className="num font-mono text-xs font-medium">{r.status}</span> <Words text={r.description} />
                      {r.type ? <span className="text-muted"> · {r.type}</span> : null}
                    </summary>
                    <div className="mt-1.5">
                      <Code code={exampleText(r.example)} label={`Example ${r.status}`} />
                    </div>
                  </details>
                ) : (
                  <p>
                    <span className="num font-mono text-xs font-medium">{r.status}</span> <Words text={r.description} />
                  </p>
                )}
              </li>
            ))}
          </ul>
        </div>
      )}
      <Code code={curlLine(o, server)} label="Try it" testId="dev-curl" />
    </article>
  )
}

function Params({ o }: { o: Operation }) {
  return (
    <div className="min-w-0 overflow-x-auto">
      <table className="w-full min-w-[32rem] text-sm">
        <thead className="text-left text-xs text-muted">
          <tr>
            <th className="py-1 pr-3 font-medium">Parameter</th>
            <th className="py-1 pr-3 font-medium">In</th>
            <th className="py-1 pr-3 font-medium">Type</th>
            <th className="py-1 font-medium">What it is</th>
          </tr>
        </thead>
        <tbody>
          {o.params.map((p) => (
            <tr key={`${p.in}:${p.name}`} className="border-t border-line align-top">
              <td className="py-1.5 pr-3 font-mono text-xs whitespace-nowrap">
                {p.name}
                {p.required && <span className="text-muted"> (required)</span>}
              </td>
              <td className="py-1.5 pr-3 text-xs text-muted">{p.in}</td>
              <td className="py-1.5 pr-3 text-xs">{p.type || '–'}</td>
              <td className="py-1.5 text-xs">
                {p.description ? <Words text={p.description} /> : p.example == null ? '–' : ''}
                {p.example != null && (
                  <span className="text-muted">
                    {p.description ? ' ' : ''}
                    e.g. <code className="font-mono break-all">{p.example}</code>
                  </span>
                )}
              </td>
            </tr>
          ))}
        </tbody>
      </table>
    </div>
  )
}

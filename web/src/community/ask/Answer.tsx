// A checked answer, drawn from format.ts's tree as React elements (never HTML):
// its text with numbered references to what the brain read, any numbers it
// couldn't match marked, its charts (each after the paragraph its `at` names),
// the chips of what it read (each opens the card or page it came from), who the
// data came from (CoinGecko credited wherever its data shows), and notes on
// anything the brain's checks took out. A held-back answer shows only
// why.
import type { ReactNode } from 'react'
import { Attribution } from '../../components/ui'
import { AskChart } from './AskChart'
import { ChainLinks } from './ChainLinks'
import { chipLabel, evidenceTarget, type Answer, type Evidence } from './ask'
import { chartSlots } from './chartFormat'
import { flaggedNumber, parseAnswer, type Block, type Inline } from './format'
import { answerTags } from '../narratives/narratives'
import { Tags } from '../narratives/TagChips'

const FLAG_NOTES: Record<string, string> = {
  number: 'Numbers marked like this couldn’t be matched to what the brain read: check them before you rely on them.',
  citation: 'A reference to something the brain hadn’t read was taken out.',
  link: 'A link to another site was taken out.',
  chart: 'A chart was left out: its numbers didn’t match what the brain read.',
}

export function AnswerView({ a, onEvidence }: { a: Answer; onEvidence: (e: Evidence) => void }) {
  if (a.held_back)
    return (
      <div data-testid="ask-held" className="rounded-[3px] border-l-2 bg-surface px-3 py-2 text-sm" style={{ borderColor: 'var(--st-warning)' }}>
        <p className="font-medium">The brain held this answer back</p>
        <p className="text-muted">{a.held_back}</p>
      </div>
    )
  const numbers = a.flagged.filter((f) => f.kind === 'number').map((f) => flaggedNumber(f.detail) ?? '')
  const blocks = parseAnswer(a.text, { cites: a.evidence.map((e) => e.id), flagged: numbers.filter(Boolean) })
  const index = new Map(a.evidence.map((e, i) => [e.id, i + 1]))
  const byId = new Map(a.evidence.map((e) => [e.id, e]))
  const kinds = [...new Set(a.flagged.map((f) => f.kind))]
  const r = { index, byId, onEvidence }
  // The text in runs of paragraphs, each chart between them where it was placed.
  const slots = chartSlots(blocks.length, a.charts)
  const body: ReactNode[] = []
  let run: ReactNode[] = []
  const flush = (k: number) => {
    if (run.length)
      body.push(
        <div key={`t${k}`} className="flex flex-col gap-2 text-sm leading-relaxed">
          {run}
        </div>,
      )
    run = []
  }
  for (let i = 0; i <= blocks.length; i++) {
    if (slots[i].length) {
      flush(i)
      for (const c of slots[i]) body.push(<AskChart key={`c${c}`} chart={a.charts[c]} />)
    }
    if (i < blocks.length) run.push(block(blocks[i], i, r))
  }
  flush(blocks.length + 1)
  const tags = answerTags({ evidence: a.evidence })
  return (
    <div data-testid="ask-answer" className="flex flex-col gap-3">
      {body}
      {tags.length > 0 && (
        <p data-testid="ask-tags" className="flex flex-wrap items-center gap-1.5 text-xs text-muted">
          {tags.length === 1 ? 'Narrative' : 'Narratives'}
          <Tags tags={tags.filter((t) => t.parent === null)} />
          <Tags tags={tags.filter((t) => t.parent !== null)} />
        </p>
      )}
      {a.evidence.length > 0 && (
        <div className="flex flex-col gap-1.5">
          <p className="text-xs text-muted">What it read</p>
          <ul className="flex flex-wrap gap-1.5" aria-label="What it read">
            {a.evidence.map((e, i) => (
              <li key={e.id}>
                <Chip e={e} n={i + 1} onEvidence={onEvidence} />
              </li>
            ))}
          </ul>
        </div>
      )}
      <ChainLinks evidence={a.evidence} onEvidence={onEvidence} />
      {/* In Ask, Jupiter is where SOL's price comes from. */}
      {a.sources.length > 0 && <Attribution sources={a.sources.map((s) => (s === 'jupiter' ? 'jupiter_price' : s))} />}
      {kinds.length > 0 && (
        <ul data-testid="ask-flags" className="flex flex-col gap-1 text-xs text-muted">
          {kinds.map((k) => (
            <li key={k} data-flag-kind={k}>
              {FLAG_NOTES[k] ?? 'Something the brain’s checks didn’t accept was taken out.'}
            </li>
          ))}
        </ul>
      )}
    </div>
  )
}

type R = { index: Map<string, number>; byId: Map<string, Evidence>; onEvidence: (e: Evidence) => void }

function block(b: Block, key: number, r: R): ReactNode {
  switch (b.t) {
    case 'p':
      return <p key={key}>{inlines(b.c, r)}</p>
    case 'h':
      return (
        <p key={key} className="font-medium">
          {inlines(b.c, r)}
        </p>
      )
    case 'ul':
      return (
        <ul key={key} className="flex list-disc flex-col gap-1 pl-5">
          {b.items.map((it, i) => (
            <li key={i}>{inlines(it, r)}</li>
          ))}
        </ul>
      )
    case 'ol':
      return (
        <ol key={key} className="flex list-decimal flex-col gap-1 pl-5">
          {b.items.map((it, i) => (
            <li key={i}>{inlines(it, r)}</li>
          ))}
        </ol>
      )
    case 'pre':
      return (
        <pre key={key} className="overflow-x-auto rounded-[3px] bg-surface p-2 font-mono text-xs whitespace-pre-wrap">
          {b.v}
        </pre>
      )
  }
}

function inlines(c: Inline[], r: R): ReactNode[] {
  return c.map((x, i) => {
    switch (x.t) {
      case 'text':
        return x.v
      case 'bold':
        return (
          <strong key={i} className="font-semibold">
            {inlines(x.c, r)}
          </strong>
        )
      case 'code':
        return (
          <code key={i} className="rounded-[2px] bg-surface px-1 font-mono text-[0.85em]">
            {x.v}
          </code>
        )
      case 'link':
        return (
          <a key={i} href={x.href}>
            {inlines(x.c, r)}
          </a>
        )
      case 'flag':
        return (
          <span key={i} data-flag="number" title="Couldn’t be matched to what the brain read" className="underline decoration-dotted underline-offset-2" style={{ textDecorationColor: 'var(--st-warning)' }}>
            {x.v}
            <span className="sr-only"> (not matched to what the brain read)</span>
          </span>
        )
      case 'cite': {
        const e = r.byId.get(x.id)
        const n = r.index.get(x.id)
        if (!e || !n) return null
        return (
          <sup key={i}>
            <button type="button" data-cite={x.id} onClick={() => r.onEvidence(e)} title={chipLabel(e.label)} aria-label={`Source ${n}: ${chipLabel(e.label)}`} className="ml-0.5 cursor-pointer rounded-[2px] px-0.5 text-[0.7em] text-accent hover:bg-surface">
              {n}
            </button>
          </sup>
        )
      }
    }
  })
}

function Chip({ e, n, onEvidence }: { e: Evidence; n: number; onEvidence: (e: Evidence) => void }) {
  const target = evidenceTarget(e)
  const body = (
    <>
      <span className="text-muted tabular-nums">{n}</span>
      <span className="truncate">{chipLabel(e.label)}</span>
    </>
  )
  const cls = 'inline-flex max-w-[16rem] items-center gap-1.5 rounded-full border border-line px-2.5 py-0.5 text-xs'
  if (!target)
    return (
      <span className={cls} data-evidence={e.kind}>
        {body}
      </span>
    )
  return (
    <button type="button" className={`${cls} cursor-pointer text-ink hover:bg-surface`} data-evidence={e.kind} onClick={() => onEvidence(e)} title={chipLabel(e.label, 120)}>
      {body}
    </button>
  )
}

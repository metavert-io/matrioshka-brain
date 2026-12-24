// The frame every Wallet Forensics page shares: its header with the way back,
// its loading, empty and error states, the words that behaviour is being
// validated, and the answer's notes at the foot with its source and JSON.
import type { ReactNode } from 'react'
import { Attribution, Notice, PageHeader } from '../../components/ui'
import { Section } from '../developers/parts'
import type { Got } from './forensics'

export function Back() {
  return (
    <a href="#/forensics" className="text-sm">
      ← Wallet Forensics
    </a>
  )
}

export function Frame({ title, note, children, got }: { title: ReactNode; note?: ReactNode; children?: ReactNode; got: Got<unknown> | null }) {
  return (
    <>
      <PageHeader title={title} note={note}>
        <Back />
      </PageHeader>
      {!got ? (
        <div data-state="loading" aria-label="Loading" className="h-40 rounded-[4px] bg-surface" />
      ) : got.kind === 'error' ? (
        <Section title="Not available">
          <Notice state="error">{got.words}</Notice>
        </Section>
      ) : got.kind === 'none' ? (
        <Section title="Not available">
          <Notice state="empty">{got.words}</Notice>
        </Section>
      ) : (
        children
      )}
    </>
  )
}

/** The brain's words that behaviour is still being validated (nothing when it is shown). */
export function Behaviour({ words }: { words: string | null }) {
  if (!words) return null
  return (
    <p data-testid="forensics-validating" className="rounded-[4px] border border-line bg-surface px-3 py-2 text-sm">
      {words}
    </p>
  )
}

/** The answer's notes, less what the page already says (its validating box, and "coordination, not ownership",
 * which the page's legend says once). */
export function Notes({ notes, json, shown }: { notes: string[]; json: string; shown?: string | null }) {
  return (
    <div className="flex flex-col gap-1">
      {notes
        .filter((n) => n !== shown && !/coordination, not ownership/i.test(n))
        .map((n) => (
          <p key={n} className="text-xs text-muted">
            {n}
          </p>
        ))}
      <div className="flex flex-wrap items-center justify-between gap-2">
        <Attribution sources={['solana']} />
        <a href={json} target="_blank" rel="noreferrer" className="text-xs">
          The whole answer (ownership/2, JSON)
        </a>
      </div>
    </div>
  )
}

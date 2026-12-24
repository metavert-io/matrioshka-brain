// Pieces the Developers pages share: a section card, a code block with a copy
// button, inline code, a definition list, the credits-and-terms footer every
// page ends with (CoinGecko credited, the Terms linked), and the copy helper.
import { useRef, useState, type ReactNode } from 'react'
import { Attribution, type Source } from '../../components/ui'
import { PRIVACY_URL, TERMS_URL } from '../terms'
import { plain } from '../ui'

export function Section({ title, children, id, note, aside }: { title: string; children: ReactNode; id?: string; note?: ReactNode; aside?: ReactNode }) {
  return (
    <section aria-label={title} id={id} className="flex min-w-0 flex-col gap-3 rounded-[4px] border border-line bg-card p-5">
      <div className="flex flex-wrap items-start justify-between gap-x-4 gap-y-2">
        <div className="min-w-0">
          <h2 className="text-base font-medium">{title}</h2>
          {note && <p className="mt-0.5 max-w-[72ch] text-sm text-muted">{note}</p>}
        </div>
        {aside}
      </div>
      <div className="flex min-w-0 flex-col gap-3 text-sm leading-relaxed">{children}</div>
    </section>
  )
}

/** Inline code. */
export const C = ({ children }: { children: ReactNode }) => <code className="rounded-[2px] bg-surface px-1 py-px font-mono text-[0.85em] break-words">{children}</code>

/** Copies `text`; where the clipboard is refused, selects `el`'s text for the reader to copy. */
async function copyText(text: string, el: Element | null): Promise<'copied' | 'selected'> {
  try {
    await navigator.clipboard.writeText(text)
    return 'copied'
  } catch {
    if (el) getSelection()?.selectAllChildren(el)
    return 'selected'
  }
}

export function CopyButton({ text, target, label = 'Copy', testId }: { text: string; target: () => Element | null; label?: string; testId?: string }) {
  const [state, setState] = useState<'copied' | 'selected' | null>(null)
  return (
    <button
      type="button"
      className={`${plain} px-2 py-0.5 text-xs`}
      data-testid={testId}
      onClick={async () => {
        setState(await copyText(text, target()))
        setTimeout(() => setState(null), 2500)
      }}
    >
      {state === 'copied' ? 'Copied' : state === 'selected' ? 'Selected: copy it' : label}
    </button>
  )
}

/** A block of code (or a JSON example), scrolling sideways inside itself, with a copy button above it. */
export function Code({ code, label, testId }: { code: string; label?: string; testId?: string }) {
  const ref = useRef<HTMLElement>(null)
  return (
    <figure className="flex min-w-0 flex-col gap-1" data-testid={testId}>
      <figcaption className="flex min-h-6 items-end justify-between gap-3 text-xs text-muted">
        <span>{label}</span>
        <CopyButton text={code} target={() => ref.current} />
      </figcaption>
      <pre className="max-h-[28rem] min-w-0 overflow-auto rounded-[3px] border border-line bg-surface p-3 font-mono text-xs leading-relaxed">
        <code ref={ref}>{code}</code>
      </pre>
    </figure>
  )
}

/** Terms and facts, one per row; the term above its fact on a phone. */
export function Facts({ rows }: { rows: [ReactNode, ReactNode][] }) {
  return (
    <dl className="grid gap-x-6 gap-y-2 sm:grid-cols-[minmax(9rem,max-content)_minmax(0,1fr)]">
      {rows.map(([k, v], i) => (
        <div key={i} className="contents">
          <dt className="text-muted">{k}</dt>
          <dd className="min-w-0 break-words">{v}</dd>
        </div>
      ))}
    </dl>
  )
}

/** A link to another site. */
export const Out = ({ href, children }: { href: string; children: ReactNode }) => (
  <a href={href} target="_blank" rel="noreferrer">
    {children}
  </a>
)

/** Where every Developers page ends: who the data is from (CoinGecko credited), and the Terms. */
export function CreditsAndTerms({ sources = ['coingecko', 'solana'] }: { sources?: Source[] }) {
  return (
    <section aria-label="Credits and terms" data-testid="dev-credits" className="flex flex-col gap-2 border-t border-line pt-4 text-xs text-muted">
      <Attribution sources={sources} />
      <p className="max-w-[80ch]">
        Prices, volumes, reserves, bars, trades and holders come from CoinGecko’s on-chain data (GeckoTerminal). Wherever your app shows them, credit CoinGecko with a link, as this site does. The brain trades on paper only, and nothing it says is advice.
      </p>
      <p>
        Using the API, the stream or MCP means agreeing to Metavert’s <Out href={TERMS_URL}>Terms of Service</Out> ·{' '}
        <Out href={PRIVACY_URL}>Privacy Policy</Out>
      </p>
    </section>
  )
}

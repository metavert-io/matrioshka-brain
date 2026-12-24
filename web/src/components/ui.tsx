import { useState, type ReactNode } from 'react'

/** Where a panel's data comes from; CoinGecko is credited beside every panel that uses it. */
export type Source = 'coingecko' | 'solana' | 'brain' | 'jupiter' | 'jupiter_price' | 'github'

const SOURCES: Record<Source, ReactNode> = {
  coingecko: (
    <>
      Data from{' '}
      <a href="https://www.coingecko.com/en/api" target="_blank" rel="noreferrer">
        CoinGecko
      </a>{' '}
      /{' '}
      <a href="https://www.geckoterminal.com" target="_blank" rel="noreferrer">
        GeckoTerminal
      </a>
    </>
  ),
  solana: <>Solana mainnet via Helius</>,
  brain: <>Measured by the brain</>,
  jupiter: (
    <>
      Hop quotes from{' '}
      <a href="https://dev.jup.ag" target="_blank" rel="noreferrer">
        Jupiter
      </a>
    </>
  ),
  jupiter_price: (
    <>
      SOL price from{' '}
      <a href="https://jup.ag" target="_blank" rel="noreferrer">
        Jupiter
      </a>
    </>
  ),
  github: (
    <>
      Code facts from{' '}
      <a href="https://github.com" target="_blank" rel="noreferrer">
        GitHub
      </a>
    </>
  ),
}

const BASIS = { paper: 'Paper', backtest: 'Backtest', live: 'Live', simulation: 'Simulation', fixture: 'Fixture data' } as const

/** Says what a figure is: paper trading, a replay, real money on chain
 * (live), a chain simulation, or placeholder data. Live is drawn in ink. */
export function BasisTag({ basis }: { basis: keyof typeof BASIS }) {
  return (
    <span
      data-basis={basis}
      className={`inline-block whitespace-nowrap rounded-[3px] border px-1.5 py-0.5 align-middle text-xs font-medium leading-4 ${basis === 'live' ? 'border-ink text-ink' : 'border-line text-muted'}`}
    >
      {BASIS[basis]}
    </span>
  )
}

export function Attribution({ sources }: { sources: Source[] }) {
  return (
    <p className="text-xs text-muted" data-attribution={sources.join(' ')}>
      {sources.map((s, i) => (
        <span key={s}>
          {i > 0 && ' · '}
          {SOURCES[s]}
        </span>
      ))}
    </p>
  )
}

/** A view's title, what it shows in a sentence or two, and anything that
 * belongs beside the title (basis tags, a range picker). Every view opens with one. */
export function PageHeader({ title, note, children }: { title: ReactNode; note?: ReactNode; children?: ReactNode }) {
  return (
    <header className="flex flex-wrap items-end justify-between gap-x-6 gap-y-3">
      <div className="flex min-w-0 flex-col gap-1">
        <h1 className="text-2xl font-medium tracking-tight">{title}</h1>
        {note && <p className="max-w-[80ch] text-sm text-muted">{note}</p>}
      </div>
      {children && <div className="flex w-full flex-wrap items-center gap-3 sm:w-auto">{children}</div>}
    </header>
  )
}

/** What a panel shows while it has nothing else: loading, an error said
 * plainly, or empty with what would fill it. `data-state` lets the
 * end-to-end checks find each one. */
export function Notice({ state, children, className = '' }: { state: 'loading' | 'empty' | 'error'; children: ReactNode; className?: string }) {
  if (state === 'error')
    return (
      <p data-state="error" role="status" className={`flex items-start gap-1.5 py-3 text-sm ${className}`}>
        <svg viewBox="0 0 16 16" className="mt-0.5 h-4 w-4 shrink-0" fill="none" stroke="var(--st-critical)" strokeWidth="2" strokeLinecap="round" aria-hidden="true">
          {ICONS.critical}
        </svg>
        <span>{children}</span>
      </p>
    )
  return (
    <p data-state={state} className={`py-3 text-sm text-muted ${className}`}>
      {children}
    </p>
  )
}

export type TableData = { columns: string[]; rows: (string | number)[][] }

export function Panel({
  title,
  subtitle,
  sources,
  children,
  table,
  legend,
  className = '',
}: {
  title: string
  subtitle?: string
  sources: Source[]
  children: ReactNode
  table?: TableData
  legend?: ReactNode
  className?: string
}) {
  const [view, setView] = useState<'chart' | 'table'>('chart')
  return (
    <section aria-label={title} className={`flex min-w-0 flex-col gap-3 rounded-[4px] border border-line bg-card p-5 ${className}`}>
      <header className="flex items-start justify-between gap-4">
        <div>
          <h2 className="text-base font-medium">{title}</h2>
          {subtitle && <p className="text-sm text-muted">{subtitle}</p>}
        </div>
        {table && (
          <div className="flex shrink-0 rounded-[3px] border border-line text-xs" role="group" aria-label={`${title}: view`}>
            {(['chart', 'table'] as const).map((v) => (
              <button
                key={v}
                type="button"
                aria-pressed={view === v}
                onClick={() => setView(v)}
                className={`px-2.5 py-1 capitalize transition-colors ${view === v ? 'bg-ink text-bg' : 'text-muted hover:text-ink'}`}
              >
                {v}
              </button>
            ))}
          </div>
        )}
      </header>
      {legend && view === 'chart' && legend}
      {view === 'chart' || !table ? children : <DataTable table={table} />}
      <Attribution sources={sources} />
    </section>
  )
}

function DataTable({ table }: { table: TableData }) {
  return (
    <div className="max-h-56 overflow-auto">
      <table className="w-full text-sm">
        <thead className="sticky top-0 bg-card text-left text-xs text-muted">
          <tr>
            {table.columns.map((c, i) => (
              <th key={c} className={`py-1 pr-3 font-medium ${i > 0 ? 'text-right' : ''}`}>
                {c}
              </th>
            ))}
          </tr>
        </thead>
        <tbody className="num font-mono text-xs">
          {table.rows.map((r, i) => (
            <tr key={i} className="border-t border-line">
              {r.map((c, j) => (
                <td key={j} className={`py-1 pr-3 ${j > 0 ? 'text-right' : ''}`}>
                  {c}
                </td>
              ))}
            </tr>
          ))}
        </tbody>
      </table>
    </div>
  )
}

export function Legend({ items }: { items: { label: string; color: string }[] }) {
  return (
    <ul className="flex flex-wrap gap-x-4 gap-y-1 text-xs text-muted">
      {items.map((it) => (
        <li key={it.label} className="flex items-center gap-1.5">
          <span className="inline-block h-0.5 w-3 rounded-full" style={{ background: `var(${it.color})` }} />
          {it.label}
        </li>
      ))}
    </ul>
  )
}

export function StatTile({ label, value, note }: { label: string; value: ReactNode; note?: ReactNode }) {
  return (
    <div className="flex flex-col gap-1 rounded-[4px] border border-line bg-card p-4">
      <span className="text-sm text-muted">{label}</span>
      <span className="num text-2xl font-semibold tracking-tight">{value}</span>
      {note && <span className="text-xs text-muted">{note}</span>}
    </div>
  )
}

/** A bar for a share of a limit, with an optional marker (a forecast). */
export function Meter({ value, max, marker, label }: { value: number; max: number; marker?: number; label: string }) {
  const pct = (v: number) => `${Math.min(100, Math.max(0, (v / max) * 100))}%`
  const over = marker != null && marker > max
  const fill = value / max > 0.9 ? 'var(--st-critical)' : value / max > 0.75 ? 'var(--st-warning)' : 'var(--c-s1)'
  return (
    <div className="relative h-2 w-full rounded-full" style={{ background: 'var(--c-track)' }} role="meter" aria-label={label} aria-valuemin={0} aria-valuemax={max} aria-valuenow={value}>
      <div className="h-2 rounded-full" style={{ width: pct(value), background: fill }} />
      {marker != null && (
        <div
          className="absolute -top-1 h-4 w-0.5 rounded-full"
          style={{ left: `calc(${pct(marker)} - 1px)`, background: over ? 'var(--st-critical)' : 'var(--p-ink)' }}
          title="Month-end forecast"
        />
      )}
    </div>
  )
}

export type Health = 'good' | 'warning' | 'serious' | 'critical'

const ICONS: Record<Health, ReactNode> = {
  good: <path d="M3.5 8.5l3 3 6-7" />,
  warning: <path d="M6 4v8M10 4v8" />,
  serious: (
    <>
      <circle cx="8" cy="8" r="5.5" />
      <path d="M8 5v3.5l2 1.5" />
    </>
  ),
  critical: <path d="M4.5 4.5l7 7M11.5 4.5l-7 7" />,
}

/** Status always pairs its colour with an icon and a label. */
export function Badge({ health, label }: { health: Health; label: string }) {
  return (
    <span className="inline-flex items-start gap-1.5 text-sm">
      <svg viewBox="0 0 16 16" className="mt-0.5 h-4 w-4 shrink-0" fill="none" stroke={`var(--st-${health})`} strokeWidth="2" strokeLinecap="round" strokeLinejoin="round" aria-hidden="true">
        {ICONS[health]}
      </svg>
      {label}
    </span>
  )
}

export function Mark({ className = '' }: { className?: string }) {
  return (
    <svg viewBox="0 0 64 64" className={className} aria-hidden="true">
      <circle cx="32" cy="32" r="7.5" fill="#d97706" />
      <path d="M44.56 28.64A13 13 0 1 1 35.36 19.44" fill="none" stroke="currentColor" strokeWidth="3" />
      <path d="M51.80 26.69A20.5 20.5 0 1 1 37.31 12.20" fill="none" stroke="currentColor" strokeWidth="2.5" strokeDasharray="5.4 2.6" />
      <path d="M59.05 24.75A28 28 0 1 1 39.25 4.95" fill="none" stroke="currentColor" strokeWidth="2" strokeDasharray="2.2 2.6" />
    </svg>
  )
}

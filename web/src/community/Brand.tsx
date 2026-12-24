// The header's name with the brain's status under it.
// The same link and words as before ("Live · time", "Brain unreachable",
// "Connecting…"), smaller. App.tsx hooks it in with one line.
import { Mark } from '../components/ui'
import { clock } from '../format'

/** `now`: the brain's clock (µs) from the last status, null before one; `error`: the last read failed. */
export function Brand({ now, error }: { now: number | null; error: boolean }) {
  const health = error ? 'critical' : now != null ? 'good' : null
  const label = error ? 'Brain unreachable' : now != null ? `Live · ${clock(new Date(now / 1000))}` : 'Connecting…'
  return (
    <div className="flex items-center gap-3">
      <Mark className="h-9 w-9" />
      <div className="flex flex-col">
        <span className="text-xl leading-6 font-medium tracking-tight">Matrioshka</span>
        <a href="#/" title="The brain’s overview" className="inline-flex items-start gap-1 text-xs whitespace-nowrap no-underline" style={{ color: 'var(--p-muted)' }}>
          {health && (
            <svg viewBox="0 0 16 16" className="mt-0.5 h-3 w-3 shrink-0" fill="none" stroke={`var(--st-${health})`} strokeWidth="2" strokeLinecap="round" strokeLinejoin="round" aria-hidden="true">
              <path d={health === 'good' ? 'M3.5 8.5l3 3 6-7' : 'M4.5 4.5l7 7M11.5 4.5l-7 7'} />
            </svg>
          )}
          {label}
        </a>
      </div>
    </div>
  )
}

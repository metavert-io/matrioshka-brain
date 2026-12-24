// The Developers pages' two small charts, by the dataviz rules: one hue (the
// chart blue) on one baseline, columns at most 24 px wide with 4 px rounded
// tops, values in text tokens beside them, and a tooltip on hover and on
// keyboard focus that repeats what the text says. A day's requests (each
// key's last seven days) and a ranked list (requests by endpoint).
import { ShareBar } from '../ui'
import { count, plural } from './developers'

export type Day = { day: string; label: string; weekday: string; requests: number }

/** Requests a day as columns, oldest on the left; a day with none shows only the baseline. */
export function DayBars({ days, label }: { days: Day[]; label: string }) {
  const max = Math.max(1, ...days.map((d) => d.requests))
  return (
    <figure className="flex min-w-0 flex-col gap-1" aria-label={label} data-testid="dev-daybars">
      <div className="flex h-14 items-end gap-0.5 border-b" style={{ borderColor: 'var(--c-axis)' }}>
        {days.map((d, i) => {
          const pos = i < 2 ? 'left-0' : i > days.length - 3 ? 'right-0' : 'left-1/2 -translate-x-1/2'
          const words = `${d.weekday} ${d.label}: ${plural(d.requests, 'request')}`
          return (
            <div key={d.day} tabIndex={0} role="img" aria-label={words} data-day={d.day} data-requests={d.requests} className="group relative flex h-full min-w-0 flex-1 items-end justify-center outline-none">
              {d.requests > 0 && (
                <div className="w-full max-w-[24px] rounded-t-[4px] transition-[filter] group-hover:brightness-110" style={{ height: `${Math.max(6, (d.requests / max) * 100)}%`, background: 'var(--c-s1)' }} />
              )}
              <span role="tooltip" className={`pointer-events-none absolute bottom-full z-10 mb-1 hidden whitespace-nowrap rounded-[3px] border border-line bg-card px-2 py-1 text-xs shadow-sm group-hover:block group-focus-visible:block ${pos}`}>
                {words}
              </span>
            </div>
          )
        })}
      </div>
      <div className="flex gap-0.5 text-[10px] text-muted" aria-hidden="true">
        {days.map((d) => (
          <span key={d.day} className="min-w-0 flex-1 truncate text-center">
            {d.weekday}
          </span>
        ))}
      </div>
    </figure>
  )
}

/** Rows ranked by size: a name, a bar on one baseline, its count; the bar under the name on a phone. */
export function RankedBars({ rows, label, what = 'request' }: { rows: { name: string; value: number; of_max: number }[]; label: string; what?: string }) {
  return (
    <ul aria-label={label} className="flex flex-col gap-1.5">
      {rows.map((r) => (
        <li key={r.name} data-row={r.name} className="grid grid-cols-[minmax(0,1fr)_auto] items-center gap-x-3 sm:grid-cols-[minmax(10rem,18rem)_minmax(0,1fr)_5rem]">
          <span className="min-w-0 truncate font-mono text-xs" title={r.name}>
            {r.name}
          </span>
          <span className="order-last col-span-2 sm:order-none sm:col-span-1">
            <ShareBar value={r.of_max} label={`${r.name}: ${plural(r.value, what)}`} tip={`${r.name}: ${plural(r.value, what)}`} />
          </span>
          <span className="num text-right font-mono text-xs">{count(r.value)}</span>
        </li>
      ))}
    </ul>
  )
}

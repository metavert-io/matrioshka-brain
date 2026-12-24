// Ranked horizontal bars for breadth's numbers (the dataviz skill's form for
// comparing parts): one hue (series slot 1; one series, so the title names
// it and no legend box), 4px rounded ends on one baseline, a 2px gap
// between bars, the value as a direct label in text ink, an optional tick
// for the window before (a second legend line says what it is), and a
// tooltip on hover and keyboard focus (one tab stop, arrows move). The
// numbers are also in a table under each chart.
import type { ReactNode } from 'react'
import { Said, Tooltip } from '../ask/charts/common'
import { useMarks, useWidth, type TipRow } from '../ask/charts/hooks'

export type Bar = { key: string; label: ReactNode; text: string; value: number; before?: number | null; valueText: string; tip: TipRow[] }

export function Bars({ bars, label, max, testid, beforeWords }: { bars: Bar[]; label: string; max?: number; testid?: string; beforeWords?: string }) {
  const [ref, width] = useWidth<HTMLDivElement>()
  const marks = useMarks(bars.length)
  const top = Math.max(1, max ?? 0, ...bars.flatMap((b) => [b.value, b.before ?? 0]))
  const ROW = 26
  const active = marks.active != null ? bars[marks.active] : null
  const hasBefore = bars.some((b) => b.before != null)
  return (
    <div className="flex flex-col gap-1.5">
      <div ref={ref} className="relative" data-testid={testid}>
        <ul aria-label={label} className="flex flex-col gap-[2px] outline-none focus-visible:outline-2 focus-visible:outline-offset-2" {...marks.keys} onPointerLeave={() => marks.set(null)}>
          {bars.map((b, i) => (
            <li key={b.key} data-bar={b.key} className="grid grid-cols-[minmax(6rem,11rem)_1fr_auto] items-center gap-2 text-xs" style={{ height: ROW }} onPointerMove={() => marks.set(i)}>
              <span className="truncate">{b.label}</span>
              <span className="relative h-3.5">
                <span aria-hidden="true" className="absolute inset-y-0 left-0 rounded-[4px]" style={{ width: `${(b.value / top) * 100}%`, minWidth: b.value > 0 ? 2 : 0, background: 'var(--c-s1)', outline: i === marks.active ? '2px solid var(--color-ink)' : undefined }} />
                {b.before != null && <span aria-hidden="true" data-before className="absolute -inset-y-0.5 w-[2px] rounded-full" style={{ left: `calc(${(b.before / top) * 100}% - 1px)`, background: 'var(--c-text)' }} />}
              </span>
              <span className="num whitespace-nowrap text-right">{b.valueText}</span>
            </li>
          ))}
        </ul>
        {active && marks.active != null && <Tooltip x={Math.min(width - 40, 180 + (active.value / top) * Math.max(0, width - 240))} y={marks.active * (ROW + 2) + ROW / 2} width={width} title={active.text} rows={active.tip} />}
        {active && <Said>{`${active.text}: ${active.tip.map((t) => `${t.label} ${t.value}`).join(', ')}`}</Said>}
      </div>
      {hasBefore && beforeWords && (
        <p className="flex items-center gap-1.5 text-xs text-muted">
          <svg width="12" height="10" aria-hidden="true" className="shrink-0">
            <rect x="1" y="2" width="10" height="6" rx="2" fill="var(--c-s1)" />
          </svg>
          this window
          <svg width="8" height="12" aria-hidden="true" className="ml-2 shrink-0">
            <rect x="3" y="0" width="2" height="12" rx="1" fill="var(--c-text)" />
          </svg>
          {beforeWords}
        </p>
      )}
    </div>
  )
}

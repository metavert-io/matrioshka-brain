// The narrative weather: each big narrative's share of the
// people taking part on Pump, day by day over 28 days, as a stack of smooth
// bands that fills the height (100%), so AI swelling while animals fade
// shows as one band widening and another thinning. One axis (share, 0–100%);
// the bands in a fixed order that keeps every two neighbours' colours apart
// (viz.ts `WEATHER_ORDER`), each in its big narrative's own colour, a
// hairline of the surface between them; names inside the bands wide enough
// for them; a crosshair with every band's share that day (hover; keyboard:
// one tab stop, arrows move a day); the legend in the bands' order; the
// numbers in a table. A day with nobody counted is a gap.
import { useMemo, type KeyboardEvent } from 'react'
import { Attribution } from '../../components/ui'
import { Key, Said, Tooltip } from '../ask/charts/common'
import { useDark, useMarks, useWidth } from '../ask/charts/hooks'
import { num } from './narratives'
import { inkOn, markColor, stackWeather, weatherWords, type Weather } from './viz'

const M = { top: 8, right: 10, bottom: 26, left: 38 }

/** Fritsch–Carlson tangents: a smooth curve through the points that never overshoots them. */
function tangents(xs: number[], ys: number[]): number[] {
  const n = xs.length
  const d = xs.slice(0, -1).map((x, i) => (ys[i + 1] - ys[i]) / (xs[i + 1] - x))
  const t = xs.map((_, i) => (i === 0 ? d[0] : i === n - 1 ? d[n - 2] : d[i - 1] * d[i] <= 0 ? 0 : (d[i - 1] + d[i]) / 2))
  for (let i = 0; i < n - 1; i++) {
    if (d[i] === 0) {
      t[i] = 0
      t[i + 1] = 0
      continue
    }
    const a = t[i] / d[i]
    const b = t[i + 1] / d[i]
    const s = a * a + b * b
    if (s > 9) {
      const k = 3 / Math.sqrt(s)
      t[i] = k * a * d[i]
      t[i + 1] = k * b * d[i]
    }
  }
  return t
}

/** The curve through the points, forward or backward, as path commands after the first point. */
function curve(xs: number[], ys: number[], back: boolean): string {
  if (xs.length < 2) return ''
  const t = tangents(xs, ys)
  const idx = xs.map((_, i) => i)
  if (back) idx.reverse()
  let s = ''
  for (let k = 0; k < idx.length - 1; k++) {
    const i = idx[k]
    const j = idx[k + 1]
    const h = (xs[j] - xs[i]) / 3
    s += ` C${(xs[i] + h).toFixed(1)},${(ys[i] + t[i] * h).toFixed(1)} ${(xs[j] - h).toFixed(1)},${(ys[j] - t[j] * h).toFixed(1)} ${xs[j].toFixed(1)},${ys[j].toFixed(1)}`
  }
  return s
}

const short = (d: string) => new Date(`${d}T00:00:00Z`).toLocaleDateString('en-GB', { day: 'numeric', month: 'short', timeZone: 'UTC' })

export function NarrativeWeather({ w }: { w: Weather }) {
  const [ref, width] = useWidth<HTMLDivElement>()
  const dark = useDark()
  const narrow = width < 640
  const height = narrow ? 280 : 320
  const stacked = useMemo(() => stackWeather(w), [w])
  const n = w.dates.length
  const marks = useMarks(n)
  const pw = Math.max(0, width - M.left - M.right)
  const ph = height - M.top - M.bottom
  const xs = (i: number) => M.left + (n > 1 ? (i / (n - 1)) * pw : 0)
  const ys = (v: number) => M.top + (1 - v / 100) * ph
  // Runs of days with somebody counted.
  const runs = useMemo(() => {
    const out: number[][] = []
    let cur: number[] = []
    w.pump.forEach((p, i) => {
      if (p > 0) cur.push(i)
      else if (cur.length) {
        out.push(cur)
        cur = []
      }
    })
    if (cur.length) out.push(cur)
    return out
  }, [w])
  const fills = stacked.map((s) => markColor(s.band.tag.color, dark))
  const day = marks.active
  const lede = weatherWords(w)
  const onKey = (e: KeyboardEvent) => marks.keys.onKeyDown(e)
  const pick = (clientX: number, el: Element) => {
    const x = clientX - el.getBoundingClientRect().left
    const i = Math.round(((x - M.left) / Math.max(1, pw)) * (n - 1))
    marks.set(Math.max(0, Math.min(n - 1, i)))
  }
  // A band's name where it is widest (inside its run of days, never at a run's ends), when it is tall enough.
  const names = stacked.map((s, k) => {
    const label = s.band.tag.label
    const lw = label.length * 6.4
    let best = -1
    let tall = 0
    let run: number[] = []
    for (const r of runs) {
      if (xs(r[r.length - 1]) - xs(r[0]) < lw + 8) continue
      for (const i of r.slice(1, -1)) {
        const t = (((s.y1[i] as number) - (s.y0[i] as number)) / 100) * ph
        if (t > tall) {
          tall = t
          best = i
          run = r
        }
      }
    }
    if (best < 0 || tall < 17 || lw > pw * 0.4) return null
    const x = Math.max(xs(run[0]) + 4, Math.min(xs(run[run.length - 1]) - lw - 4, xs(best) - lw / 2))
    const y = ys(((s.y0[best] as number) + (s.y1[best] as number)) / 2) + 4
    return { x, y, label, ink: inkOn(fills[k]) }
  })
  const ticks = narrow ? [0, Math.floor((n - 1) / 2), n - 1] : [0, 7, 14, 21, n - 1].filter((i) => i < n)
  return (
    <section data-testid="narrative-weather" aria-label="Narrative weather" className="flex flex-col gap-3 rounded-[4px] border border-line bg-card p-4 sm:p-5">
      <div>
        <h2 className="text-base font-medium">Narrative weather, the last {n} days</h2>
        <p className="mt-0.5 max-w-[72ch] text-sm text-muted">Each big narrative’s share of everyone taking part on Pump, day by day (UTC; today so far at the right). A band widening is a narrative swelling.</p>
      </div>
      {lede && (
        <p className="text-sm" data-testid="weather-lede">
          {lede}
        </p>
      )}
      <div ref={ref} className="relative w-full" style={{ height }}>
        {width > 0 && (
          <svg
            width={width}
            height={height}
            role="img"
            aria-label={`Narrative weather: each big narrative's share of the people on Pump by the day, ${w.dates[0]} to ${w.dates[n - 1]}.${lede ? ` ${lede}` : ''}`}
            className="block outline-none focus-visible:outline-2 focus-visible:outline-offset-2"
            {...marks.keys}
            onKeyDown={onKey}
            onPointerMove={(e) => pick(e.clientX, e.currentTarget)}
            onPointerDown={(e) => pick(e.clientX, e.currentTarget)}
            onPointerLeave={() => marks.set(null)}
          >
            {[0, 25, 50, 75, 100].map((v) => (
              <g key={v}>
                <line x1={M.left} x2={M.left + pw} y1={ys(v)} y2={ys(v)} stroke="var(--c-grid)" strokeWidth={1} />
                <text x={M.left - 6} y={ys(v) + 3.5} fontSize={10} textAnchor="end" fill="var(--c-text-2)" className="num">
                  {v}%
                </text>
              </g>
            ))}
            {stacked.map((s, k) =>
              runs.map((run) => {
                const x = run.map(xs)
                const top = run.map((i) => ys(s.y1[i] as number))
                const bottom = run.map((i) => ys(s.y0[i] as number))
                if (run.length === 1) {
                  return <rect key={`${s.band.tag.slug}-${run[0]}`} x={x[0] - 2} y={top[0]} width={4} height={Math.max(0, bottom[0] - top[0])} fill={fills[k]} />
                }
                const d = `M${x[0].toFixed(1)},${top[0].toFixed(1)}${curve(x, top, false)} L${x[x.length - 1].toFixed(1)},${bottom[bottom.length - 1].toFixed(1)}${curve(x, bottom, true)} Z`
                return <path key={`${s.band.tag.slug}-${run[0]}`} data-band={s.band.tag.slug} d={d} fill={fills[k]} stroke="var(--c-surface)" strokeWidth={1.5} strokeLinejoin="round" />
              }),
            )}
            {names.map((x, k) =>
              x ? (
                <text key={`n-${stacked[k].band.tag.slug}`} x={x.x} y={x.y} fontSize={11} fontWeight={600} fill={x.ink} pointerEvents="none">
                  {x.label}
                </text>
              ) : null,
            )}
            <line x1={M.left} x2={M.left + pw} y1={ys(0)} y2={ys(0)} stroke="var(--c-axis)" strokeWidth={1} />
            {ticks.map((i) => (
              <text key={`t${i}`} x={xs(i)} y={height - 8} fontSize={10} textAnchor={i === 0 ? 'start' : i === n - 1 ? 'end' : 'middle'} fill="var(--c-text-2)">
                {short(w.dates[i])}
              </text>
            ))}
            {day != null && <line x1={xs(day)} x2={xs(day)} y1={M.top} y2={M.top + ph} stroke="var(--c-axis)" strokeWidth={1} />}
          </svg>
        )}
        {day != null && (
          <Tooltip
            x={xs(day)}
            y={M.top + ph / 3}
            width={width}
            title={`${short(w.dates[day])} · ${w.pump[day] > 0 ? `${num(w.pump[day])} people` : 'nobody counted'}`}
            rows={
              w.pump[day] > 0
                ? [...stacked]
                    .map((s, k) => ({ s, k }))
                    .reverse()
                    .map(({ s, k }) => ({ label: s.band.tag.label, value: `${Math.round(((s.y1[day] as number) - (s.y0[day] as number)) * 10) / 10}%`, color: fills[k], shape: 'rect' as const }))
                : []
            }
          />
        )}
        {day != null && <Said>{`${w.dates[day]}: ${stacked.map((s) => `${s.band.tag.label} ${s.band.share[day] ?? 0}%`).join(', ')}`}</Said>}
      </div>
      <ul data-testid="weather-legend" className="flex flex-wrap gap-x-3 gap-y-1 text-xs text-muted" aria-label="Big narratives, top band first">
        {[...stacked]
          .map((s, k) => ({ s, k }))
          .reverse()
          .map(({ s, k }) => (
            <li key={s.band.tag.slug} className="flex items-center gap-1.5">
              <Key color={fills[k]} shape="rect" />
              <span>{s.band.tag.label}</span>
            </li>
          ))}
      </ul>
      <details className="text-xs">
        <summary className="cursor-pointer text-muted">The numbers (share of the day’s people)</summary>
        <div className="scroll-x mt-1 overflow-x-auto">
          <table className="w-full">
            <thead className="text-left text-muted">
              <tr>
                <th className="py-0.5 pr-3 font-normal whitespace-nowrap">Day (UTC)</th>
                <th className="py-0.5 pr-3 text-right font-normal">People</th>
                {[...stacked].reverse().map((s) => (
                  <th key={s.band.tag.slug} className="py-0.5 pr-3 text-right font-normal whitespace-nowrap">
                    {s.band.tag.label}
                  </th>
                ))}
              </tr>
            </thead>
            <tbody className="num">
              {w.dates.map((d, i) => (
                <tr key={d} className="border-t border-line">
                  <td className="py-0.5 pr-3 whitespace-nowrap">{d}</td>
                  <td className="py-0.5 pr-3 text-right">{num(w.pump[i])}</td>
                  {[...stacked].reverse().map((s) => (
                    <td key={s.band.tag.slug} className="py-0.5 pr-3 text-right">
                      {s.band.share[i] == null ? '–' : `${s.band.share[i]}%`}
                    </td>
                  ))}
                </tr>
              ))}
            </tbody>
          </table>
        </div>
      </details>
      <Attribution sources={['solana']} />
    </section>
  )
}

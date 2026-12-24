// Ask the Brain's categorical charts, drawn as React SVG elements (never SVG
// or HTML strings): bars (grouped for 2–4 series, either side of a zero line
// for one series with losses), a line or area over categories, a donut, a
// scatter and a heatmap. The shapes follow Hearthloom's chart-svg.js; the
// marks follow the dataviz rules: thin bars with a 4 px rounded end and a
// square base, 2 px lines, 8 px markers ringed in the surface colour, a 2 px
// surface gap between touching fills, hairline recessive grid, text in text
// colours, and a tooltip per mark on hover and on keyboard focus.
import type { PointerEvent, ReactNode, RefCallback } from 'react'
import type { BarChart, DonutChart, HeatmapChart, LineChart, ScatterChart } from '../ask'
import { categories, cut, donutSlices, formatValue, heatStep, isDiverging, niceTicks, num, shareWords, text, textWidth, tickFormat } from '../chartFormat'
import { Key, Said, Tooltip } from './common'
import { seriesColor, useMarks, useWidth, type TipRow } from './hooks'

const TICK = { fontSize: 11, fill: 'var(--c-text-2)' } as const
const LABEL = { fontSize: 11, fill: 'var(--c-text)' } as const
const max0 = (xs: number[]) => (xs.length ? Math.max(...xs) : 0)
const clamp = (v: number, lo: number, hi: number) => Math.min(hi, Math.max(lo, v))
const nums = (xs: (number | null)[]) => xs.filter((v): v is number => v != null)

/** A horizontal bar from the baseline x0 to the data end x1: 4 px rounded at the end, square at the base. */
function barPath(x0: number, x1: number, y: number, h: number): string {
  const len = Math.abs(x1 - x0)
  if (len < 0.5) return ''
  const r = Math.min(4, h / 2, len)
  const e = x1 >= x0 ? x1 - r : x1 + r
  return `M${x0},${y}H${e}Q${x1},${y} ${x1},${y + r}V${y + h - r}Q${x1},${y + h} ${e},${y + h}H${x0}Z`
}

/** The chart's box: measured, relative (for the tooltip), and the one image a screen reader hears. */
function Frame({ boxRef, height, children }: { boxRef: RefCallback<HTMLDivElement>; height: number; children: ReactNode }) {
  return (
    <div ref={boxRef} className="relative w-full" style={{ minHeight: height }}>
      {children}
    </div>
  )
}

// ---- bars ----

export function Bars({ chart: c, label }: { chart: BarChart; label: string }) {
  const [ref, w] = useWidth<HTMLDivElement>()
  const marks = useMarks(c.data.length)
  const n = c.series.length
  const div = isDiverging(c)
  const f = (v: number) => formatValue(v, c.unit, { signed: div })
  const th = n === 1 ? 14 : 8
  const group = n * th + (n - 1) * 2
  const band = group + (n === 1 ? 10 : 12)
  const top = 2
  const axisH = n > 1 ? 20 : 0
  const height = top + band * c.data.length + axisH + 2
  if (!w) return <Frame boxRef={ref} height={height}>{null}</Frame>

  const names = c.data.map((r) => text(r, c.xKey))
  const labelW = clamp(max0(names.map((s) => textWidth(s))) + 10, 40, Math.round(w * 0.36))
  const chars = Math.max(3, Math.floor((labelW - 10) / (11 * 0.56)))
  const all = nums(c.data.flatMap((r) => c.series.map((s) => num(r, s.key))))
  const lo = Math.min(0, ...all)
  const hi = Math.max(0, ...all)
  // Room for the values at the tips (one series) or the series' names at the first row's tips (2–4).
  const tip = (v: number) => textWidth(f(v), 11, true) + 8
  let x0 = labelW
  let x1 = w - 4
  if (n === 1 && div) {
    x0 = labelW + max0(all.filter((v) => v < 0).map(tip))
    x1 = w - max0(all.filter((v) => v >= 0).map(tip))
  } else if (n === 1) x1 = w - max0(all.map(tip))
  else x1 = w - (max0(c.series.map((s) => textWidth(cut(s.label, 14)))) + 10)
  const ticks = n > 1 ? niceTicks(lo, hi, Math.max(2, Math.floor((x1 - x0) / 70)), true) : null
  const dLo = ticks ? ticks.lo : lo
  const dHi = ticks ? ticks.hi : hi > lo ? hi : lo + 1
  const sx = (v: number) => x0 + ((v - dLo) / (dHi - dLo)) * (x1 - x0)
  const base = sx(clamp(0, dLo, dHi))
  const tf = ticks ? tickFormat(c.unit, ticks) : null
  const rowY = (i: number) => top + i * band + (band - group) / 2
  const colour = (k: number, v: number) => (div ? (v >= 0 ? 'var(--c-up)' : 'var(--c-down)') : seriesColor(k))

  const a = marks.active
  let tipBox: { x: number; y: number; rows: TipRow[]; title: string } | null = null
  if (a != null && c.data[a]) {
    const r = c.data[a]
    const ends = c.series.map((s) => sx(num(r, s.key) ?? 0))
    tipBox = {
      x: clamp(Math.max(...ends), x0, w),
      y: rowY(a) + group / 2,
      title: names[a],
      rows: c.series.map((s, k) => ({ label: s.label, value: num(r, s.key) == null ? '–' : f(num(r, s.key)!), color: colour(k, num(r, s.key) ?? 0), shape: 'rect' })),
    }
  }
  return (
    <Frame boxRef={ref} height={height}>
      <svg width={w} height={height} role="img" aria-label={label} className="block overflow-visible" {...marks.keys} onPointerLeave={() => marks.set(null)}>
        {a != null && <rect x={0} y={top + a * band} width={w} height={band} rx={3} fill="var(--c-grid)" opacity={0.7} />}
        {ticks &&
          ticks.ticks.map((t) => (
            <g key={t}>
              <line x1={sx(t)} x2={sx(t)} y1={top} y2={height - axisH} stroke="var(--c-grid)" strokeWidth={1} />
              <text x={sx(t)} y={height - 6} textAnchor="middle" className="font-mono" {...TICK}>
                {tf!(t)}
              </text>
            </g>
          ))}
        {c.data.map((r, i) => {
          const y = rowY(i)
          return (
            <g key={i}>
              <text x={labelW - 8} y={y + group / 2} textAnchor="end" dominantBaseline="central" {...LABEL}>
                {cut(names[i], chars)}
              </text>
              {c.series.map((s, k) => {
                const v = num(r, s.key)
                const yy = y + k * (th + 2)
                if (v == null) return null
                const end = sx(v)
                const neg = v < 0
                return (
                  <g key={s.key}>
                    <path d={barPath(base, end, yy, th)} fill={colour(k, v)} />
                    {n === 1 && (
                      <text x={neg ? end - 4 : end + 4} y={yy + th / 2} textAnchor={neg ? 'end' : 'start'} dominantBaseline="central" className="font-mono" {...LABEL}>
                        {f(v)}
                      </text>
                    )}
                    {n > 1 && i === 0 && (
                      // A loss's bar runs left: its name sits right of zero, in its own (empty) lane, never over the row's label.
                      <text x={(neg ? base : end) + 4} y={yy + th / 2} textAnchor="start" dominantBaseline="central" {...TICK}>
                        {cut(s.label, 14)}
                      </text>
                    )}
                  </g>
                )
              })}
            </g>
          )
        })}
        <line x1={base} x2={base} y1={top} y2={height - axisH} stroke="var(--c-axis)" strokeWidth={1} />
        {c.data.map((_r, i) => (
          <rect key={i} data-mark={i} x={0} y={top + i * band} width={w} height={band} fill="transparent" onPointerEnter={() => marks.set(i)} />
        ))}
      </svg>
      {tipBox && <Tooltip x={tipBox.x} y={tipBox.y} width={w} title={tipBox.title} rows={tipBox.rows} />}
      {tipBox && <Said>{`${tipBox.title}: ${tipBox.rows.map((r) => `${r.label} ${r.value}`).join(', ')}`}</Said>}
    </Frame>
  )
}

// ---- a line or area over categories ----

export function CategoryLine({ chart: c, label }: { chart: LineChart; label: string }) {
  const [ref, w] = useWidth<HTMLDivElement>()
  const marks = useMarks(c.data.length)
  const H = 200
  if (!w) return <Frame boxRef={ref} height={H}>{null}</Frame>
  const f = (v: number) => formatValue(v, c.unit)
  const n = c.series.length
  const len = c.data.length
  const all = nums(c.data.flatMap((r) => c.series.map((s) => num(r, s.key))))
  const ticks = niceTicks(Math.min(...all), Math.max(...all), 4, c.type === 'area')
  const tf = tickFormat(c.unit, ticks)
  const yAxisW = max0(ticks.ticks.map((t) => textWidth(tf(t), 11, true))) + 8
  const last = (k: string) => {
    for (let i = len - 1; i >= 0; i--) if (num(c.data[i], k) != null) return i
    return -1
  }
  const endW = n === 1 ? textWidth(f(num(c.data[last(c.series[0].key)], c.series[0].key) ?? 0), 11, true) + 12 : n <= 4 ? Math.min(96, max0(c.series.map((s) => textWidth(cut(s.label, 14)))) + 14) : 8
  const top = 10
  const bottom = 22
  const x0 = yAxisW
  const x1 = w - endW
  const sx = (i: number) => (len > 1 ? x0 + (i * (x1 - x0)) / (len - 1) : (x0 + x1) / 2)
  const sy = (v: number) => top + ((ticks.hi - v) / (ticks.hi - ticks.lo)) * (H - top - bottom)
  const baseY = sy(clamp(0, ticks.lo, ticks.hi))
  // Runs of points with values: a missing value breaks the line.
  const runs = (k: string) => {
    const out: number[][] = []
    let cur: number[] = []
    c.data.forEach((r, i) => {
      if (num(r, k) == null) {
        if (cur.length) out.push(cur)
        cur = []
      } else cur.push(i)
    })
    if (cur.length) out.push(cur)
    return out
  }
  const every = Math.ceil(len / Math.max(2, Math.floor((x1 - x0) / 64)))
  const markers = len <= 24
  const onMove = (e: PointerEvent<SVGRectElement>) => {
    const box = e.currentTarget.ownerSVGElement!.getBoundingClientRect()
    const px = e.clientX - box.left
    marks.set(clamp(Math.round(((px - x0) / Math.max(1, x1 - x0)) * (len - 1)), 0, len - 1))
  }
  // Direct labels at the line ends; one that would collide is left to the legend.
  const ends = c.series
    .map((s, k) => ({ k, i: last(s.key), s }))
    .filter((e) => e.i >= 0)
    .map((e) => ({ ...e, y: sy(num(c.data[e.i], e.s.key)!) }))
    .sort((p, q) => p.y - q.y)
  const placed: typeof ends = []
  for (const e of ends) if (!placed.length || e.y - placed[placed.length - 1].y >= 13) placed.push(e)
  const a = marks.active
  const tipRows: TipRow[] | null = a == null ? null : c.series.map((s, k) => ({ label: s.label, value: num(c.data[a], s.key) == null ? '–' : f(num(c.data[a], s.key)!), color: seriesColor(k), shape: 'line' }))
  const tipY = a == null ? 0 : Math.min(...nums(c.series.map((s) => num(c.data[a], s.key))).map(sy))
  return (
    <Frame boxRef={ref} height={H}>
      <svg width={w} height={H} role="img" aria-label={label} className="block overflow-visible" {...marks.keys} onPointerLeave={() => marks.set(null)}>
        {ticks.ticks.map((t) => (
          <g key={t}>
            <line x1={x0} x2={x1} y1={sy(t)} y2={sy(t)} stroke="var(--c-grid)" strokeWidth={1} />
            <text x={x0 - 6} y={sy(t)} textAnchor="end" dominantBaseline="central" className="font-mono" {...TICK}>
              {tf(t)}
            </text>
          </g>
        ))}
        <line x1={x0} x2={x1} y1={baseY} y2={baseY} stroke="var(--c-axis)" strokeWidth={1} />
        {c.data.map((r, i) =>
          i % every === 0 ? (
            <text key={i} x={sx(i)} y={H - 6} textAnchor={i === 0 && len > 1 ? 'start' : 'middle'} {...TICK}>
              {cut(text(r, c.xKey), 10)}
            </text>
          ) : null,
        )}
        {a != null && <line x1={sx(a)} x2={sx(a)} y1={top} y2={H - bottom} stroke="var(--c-axis)" strokeWidth={1} />}
        {c.series.map((s, k) =>
          runs(s.key).map((run, j) => {
            const pts = run.map((i) => `${sx(i).toFixed(1)},${sy(num(c.data[i], s.key)!).toFixed(1)}`)
            return (
              <g key={`${s.key}-${j}`}>
                {c.type === 'area' && run.length > 1 && <path d={`M${sx(run[0])},${baseY}L${pts.join('L')}L${sx(run[run.length - 1])},${baseY}Z`} fill={seriesColor(k)} fillOpacity={0.1} />}
                <path d={`M${pts.join('L')}`} fill="none" stroke={seriesColor(k)} strokeWidth={2} strokeLinejoin="round" strokeLinecap="round" />
              </g>
            )
          }),
        )}
        {c.series.map((s, k) =>
          c.data.map((r, i) => {
            const v = num(r, s.key)
            if (v == null || !(markers || i === a || i === last(s.key))) return null
            return <circle key={`${s.key}-${i}`} cx={sx(i)} cy={sy(v)} r={i === a ? 5 : 4} fill={seriesColor(k)} stroke="var(--c-surface)" strokeWidth={2} />
          }),
        )}
        {placed.map((e) => (
          <text key={e.s.key} x={sx(e.i) + 8} y={e.y} dominantBaseline="central" className={n === 1 ? 'font-mono' : undefined} {...(n === 1 ? LABEL : TICK)}>
            {n === 1 ? f(num(c.data[e.i], e.s.key)!) : cut(e.s.label, 14)}
          </text>
        ))}
        <rect x={x0 - 8} y={top} width={x1 - x0 + 16} height={H - top - bottom} fill="transparent" onPointerMove={onMove} onPointerDown={onMove} />
      </svg>
      {a != null && tipRows && <Tooltip x={sx(a)} y={tipY} width={w} title={text(c.data[a], c.xKey)} rows={tipRows} />}
      {a != null && tipRows && <Said>{`${text(c.data[a], c.xKey)}: ${tipRows.map((r) => `${r.label} ${r.value}`).join(', ')}`}</Said>}
    </Frame>
  )
}

// ---- donut ----

function arc(cx: number, cy: number, r0: number, r1: number, a0: number, a1: number): string {
  // A whole ring can't be one arc: draw it as two halves.
  if (a1 - a0 >= Math.PI * 2 - 1e-6) return `${arc(cx, cy, r0, r1, a0, a0 + Math.PI)}${arc(cx, cy, r0, r1, a0 + Math.PI, a1)}`
  const large = a1 - a0 > Math.PI ? 1 : 0
  const p = (a: number, r: number) => `${(cx + Math.cos(a) * r).toFixed(2)},${(cy + Math.sin(a) * r).toFixed(2)}`
  return `M${p(a0, r1)}A${r1},${r1} 0 ${large} 1 ${p(a1, r1)}L${p(a1, r0)}A${r0},${r0} 0 ${large} 0 ${p(a0, r0)}Z`
}

export function Donut({ chart: c, label }: { chart: DonutChart; label: string }) {
  const [ref, w] = useWidth<HTMLDivElement>()
  const slices = donutSlices(c)
  const marks = useMarks(slices.length)
  // Beside the ring when there's room for whole names; under it on a phone.
  const side = w >= 400
  const D = Math.max(120, Math.min(170, side ? Math.floor(w * 0.4) : w))
  const f = (v: number) => formatValue(v, c.unit)
  const total = slices.reduce((s, x) => s + x.value, 0)
  const cx = D / 2
  const cy = D / 2
  const r1 = D / 2 - 4
  const r0 = r1 * 0.62
  // Each slice's angles, clockwise from twelve o'clock.
  const geo = slices.map((_s, i) => {
    const before = slices.slice(0, i).reduce((t, x) => t + x.share, 0)
    return { a0: -Math.PI / 2 + before * Math.PI * 2, a1: -Math.PI / 2 + (before + slices[i].share) * Math.PI * 2 }
  })
  const a = marks.active
  const mid = a == null ? 0 : (geo[a].a0 + geo[a].a1) / 2
  return (
    <div ref={ref} className={`flex w-full gap-4 ${side ? 'flex-row items-center' : 'flex-col items-center'}`} onPointerLeave={() => marks.set(null)}>
      <div className="relative shrink-0" style={{ width: D, height: D }}>
        {w > 0 && (
          <svg width={D} height={D} role="img" aria-label={label} className="block" {...marks.keys}>
            {slices.map((s, i) =>
              s.value > 0 ? (
                <path key={i} data-mark={i} d={arc(cx, cy, r0, i === a ? r1 + 3 : r1, geo[i].a0, geo[i].a1)} fill={s.color} stroke="var(--c-surface)" strokeWidth={2} strokeLinejoin="round" onPointerEnter={() => marks.set(i)} />
              ) : null,
            )}
            <text x={cx} y={cy - 4} textAnchor="middle" className="font-mono" fontSize={13} fontWeight={500} fill="var(--c-text)">
              {f(total)}
            </text>
            <text x={cx} y={cy + 12} textAnchor="middle" {...TICK}>
              in all
            </text>
          </svg>
        )}
        {a != null && (
          <Tooltip x={cx + Math.cos(mid) * r1 * 0.85} y={cy + Math.sin(mid) * r1 * 0.85} width={D} title={slices[a].name} rows={[{ label: 'Share', value: shareWords(slices[a].share) }, { label: 'Value', value: f(slices[a].value) }]} />
        )}
        {a != null && <Said>{`${slices[a].name}: ${f(slices[a].value)}, ${shareWords(slices[a].share)}`}</Said>}
      </div>
      {/* The legend names every slice with its value and share (the direct labels a narrow ring has no room for). */}
      <ul data-testid="ask-chart-legend" className="flex w-full min-w-0 flex-col gap-1 text-xs">
        {slices.map((s, i) => (
          <li key={i} className={`flex items-center gap-2 rounded-[2px] px-1 ${i === a ? 'bg-surface' : ''}`} onPointerEnter={() => marks.set(i)}>
            <Key color={s.color} shape="rect" />
            <span className="min-w-0 flex-1 truncate text-muted">{s.name}</span>
            <span className="num font-mono">{f(s.value)}</span>
            <span className="num w-10 text-right font-mono text-muted">{shareWords(s.share)}</span>
          </li>
        ))}
      </ul>
    </div>
  )
}

// ---- scatter ----

export function Scatter({ chart: c, label }: { chart: ScatterChart; label: string }) {
  const [ref, w] = useWidth<HTMLDivElement>()
  const marks = useMarks(c.data.length)
  const H = 230
  if (!w) return <Frame boxRef={ref} height={H}>{null}</Frame>
  const xs = c.data.map((r) => num(r, c.xKey)!)
  const ys = c.data.map((r) => num(r, c.yKey)!)
  const yt = niceTicks(Math.min(...ys), Math.max(...ys), 4)
  const yf = tickFormat(c.unit, yt)
  const yAxisW = max0(yt.ticks.map((t) => textWidth(yf(t), 11, true))) + 8
  const top = c.yLabel ? 22 : 10
  const bottom = c.xLabel ? 38 : 22
  const x0 = yAxisW
  const xt = niceTicks(Math.min(...xs), Math.max(...xs), Math.max(2, Math.floor((w - x0) / 80)))
  const xf = tickFormat(null, xt)
  const x1 = w - Math.ceil(textWidth(xf(xt.hi), 11, true) / 2) - 2
  const sx = (v: number) => x0 + ((v - xt.lo) / (xt.hi - xt.lo)) * (x1 - x0)
  const sy = (v: number) => top + ((yt.hi - v) / (yt.hi - yt.lo)) * (H - top - bottom)
  // Point names only where they fit and don't collide (12 points at most); the tooltip and table have the rest.
  const names: { i: number; x: number; y: number; t: string; end: boolean }[] = []
  if (c.nameKey && c.data.length <= 12) {
    const boxes: [number, number, number, number][] = []
    c.data.forEach((r, i) => {
      const t = cut(text(r, c.nameKey!), 12)
      if (!t) return
      const tw = textWidth(t)
      const px = sx(xs[i])
      const py = sy(ys[i])
      const end = px + 7 + tw > w
      const bx = end ? px - 7 - tw : px + 7
      const box: [number, number, number, number] = [bx, py - 7, bx + tw, py + 7]
      if (boxes.some((b) => box[0] < b[2] && box[2] > b[0] && box[1] < b[3] && box[3] > b[1])) return
      boxes.push(box)
      names.push({ i, x: end ? px - 7 : px + 7, y: py, t, end })
    })
  }
  const a = marks.active
  const xName = c.xLabel ?? c.xKey
  const yName = c.yLabel ?? c.yKey
  return (
    <Frame boxRef={ref} height={H}>
      <svg width={w} height={H} role="img" aria-label={label} className="block overflow-visible" {...marks.keys} onPointerLeave={() => marks.set(null)}>
        {c.yLabel && (
          <text x={0} y={10} {...TICK}>
            {cut(c.yLabel, 40)}
          </text>
        )}
        {yt.ticks.map((t) => (
          <g key={t}>
            <line x1={x0} x2={x1} y1={sy(t)} y2={sy(t)} stroke="var(--c-grid)" strokeWidth={1} />
            <text x={x0 - 6} y={sy(t)} textAnchor="end" dominantBaseline="central" className="font-mono" {...TICK}>
              {yf(t)}
            </text>
          </g>
        ))}
        <line x1={x0} x2={x1} y1={H - bottom} y2={H - bottom} stroke="var(--c-axis)" strokeWidth={1} />
        {xt.ticks.map((t) => (
          <text key={t} x={sx(t)} y={H - bottom + 15} textAnchor="middle" className="font-mono" {...TICK}>
            {xf(t)}
          </text>
        ))}
        {c.xLabel && (
          <text x={(x0 + x1) / 2} y={H - 4} textAnchor="middle" {...TICK}>
            {cut(c.xLabel, 40)}
          </text>
        )}
        {c.data.map((_r, i) => (
          <circle key={i} cx={sx(xs[i])} cy={sy(ys[i])} r={i === a ? 6 : 4} fill="var(--c-s1)" stroke="var(--c-surface)" strokeWidth={2} />
        ))}
        {names.map((p) => (
          <text key={p.i} x={p.x} y={p.y} textAnchor={p.end ? 'end' : 'start'} dominantBaseline="central" {...TICK}>
            {p.t}
          </text>
        ))}
        {c.data.map((_r, i) => (
          <circle key={i} data-mark={i} cx={sx(xs[i])} cy={sy(ys[i])} r={12} fill="transparent" onPointerEnter={() => marks.set(i)} />
        ))}
      </svg>
      {a != null && (
        <Tooltip
          x={sx(xs[a])}
          y={sy(ys[a])}
          width={w}
          title={c.nameKey ? text(c.data[a], c.nameKey) : undefined}
          rows={[
            { label: xName, value: formatValue(xs[a], null) },
            { label: yName, value: formatValue(ys[a], c.unit) },
          ]}
        />
      )}
      {a != null && <Said>{`${c.nameKey ? `${text(c.data[a], c.nameKey)}: ` : ''}${xName} ${formatValue(xs[a], null)}, ${yName} ${formatValue(ys[a], c.unit)}`}</Said>}
    </Frame>
  )
}

// ---- heatmap ----

export function Heatmap({ chart: c, label }: { chart: HeatmapChart; label: string }) {
  const [ref, w] = useWidth<HTMLDivElement>()
  const xs = categories(c.data, c.xKey)
  const ys = categories(c.data, c.yKey)
  const at = new Map(c.data.map((r) => [`${text(r, c.xKey)}\u0000${text(r, c.yKey)}`, r]))
  const cols = xs.length
  // Arrows move along a row (left/right) or a column (up/down).
  const marks = useMarks(cols * ys.length, (from, key) =>
    key === 'ArrowRight' ? Math.min(from + 1, cols * ys.length - 1) : key === 'ArrowLeft' ? Math.max(0, from - 1) : key === 'ArrowDown' ? (from + cols < cols * ys.length ? from + cols : from) : key === 'ArrowUp' ? (from - cols >= 0 ? from - cols : from) : null,
  )
  const cellH = ys.length <= 6 ? 26 : 22
  const H = ys.length * cellH + 20
  const vs = c.data.map((r) => num(r, c.valueKey)!)
  const lo = Math.min(...vs)
  const hi = Math.max(...vs)
  const f = (v: number) => formatValue(v, c.unit)
  const yLabelW = clamp(max0(ys.map((s) => textWidth(s))) + 10, 32, Math.round(w * 0.3))
  const chars = Math.max(3, Math.floor((yLabelW - 10) / (11 * 0.56)))
  const cellW = (w - yLabelW) / cols
  const every = Math.ceil(cols / Math.max(1, Math.floor((w - yLabelW) / 44)))
  const a = marks.active
  const ax = a == null ? 0 : a % cols
  const ay = a == null ? 0 : Math.floor(a / cols)
  const cell = a == null ? undefined : at.get(`${xs[ax]}\u0000${ys[ay]}`)
  return (
    <div className="flex w-full flex-col gap-2">
      <Frame boxRef={ref} height={H}>
        {w > 0 && (
        <svg width={w} height={H} role="img" aria-label={label} className="block overflow-visible" {...marks.keys} onPointerLeave={() => marks.set(null)}>
          {ys.map((y, yi) => (
            <text key={y} x={yLabelW - 8} y={yi * cellH + cellH / 2} textAnchor="end" dominantBaseline="central" {...LABEL}>
              {cut(y, chars)}
            </text>
          ))}
          {xs.map((x, xi) =>
            xi % every === 0 ? (
              <text key={x} x={yLabelW + xi * cellW + cellW / 2} y={H - 5} textAnchor="middle" {...TICK}>
                {cut(x, 8)}
              </text>
            ) : null,
          )}
          {ys.map((y, yi) =>
            xs.map((x, xi) => {
              const r = at.get(`${x}\u0000${y}`)
              const i = yi * cols + xi
              const box = { x: yLabelW + xi * cellW + 1, y: yi * cellH + 1, width: Math.max(1, cellW - 2), height: cellH - 2 }
              return (
                <rect
                  key={i}
                  data-mark={i}
                  {...box}
                  rx={2}
                  fill={r ? `var(--c-seq-${heatStep(num(r, c.valueKey)!, lo, hi) + 1})` : 'transparent'}
                  stroke={i === a ? 'var(--c-text)' : r ? 'none' : 'var(--c-grid)'}
                  strokeWidth={i === a ? 1.5 : 1}
                  onPointerEnter={() => marks.set(i)}
                />
              )
            }),
          )}
        </svg>
        )}
        {a != null && w > 0 && (
          <Tooltip x={yLabelW + ax * cellW + cellW / 2} y={ay * cellH + cellH / 2} width={w} title={`${ys[ay]} · ${xs[ax]}`} rows={[{ label: 'Value', value: cell ? f(num(cell, c.valueKey)!) : 'no value' }]} />
        )}
        {a != null && <Said>{`${ys[ay]}, ${xs[ax]}: ${cell ? f(num(cell, c.valueKey)!) : 'no value'}`}</Said>}
      </Frame>
      <div data-testid="ask-chart-scale" className="flex items-center gap-1.5 text-xs text-muted" style={{ paddingLeft: yLabelW }}>
        <span className="num font-mono">{f(lo)}</span>
        <span className="flex gap-0.5" aria-hidden="true">
          {[1, 2, 3, 4, 5].map((k) => (
            <span key={k} className="inline-block h-2.5 w-4 rounded-[2px]" style={{ background: `var(--c-seq-${k})` }} />
          ))}
        </span>
        <span className="num font-mono">{f(hi)}</span>
      </div>
    </div>
  )
}

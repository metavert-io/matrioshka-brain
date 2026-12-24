// Stacked bars (alive / dying / dead at each look):
// one horizontal bar per row, its series end to end in their colours with a
// 2 px surface gap between segments, the last segment's end rounded, the
// row's total at its tip, a recessive grid with ticks under it, and a tooltip
// per row (each series and the total) on hover and on keyboard focus. React
// SVG elements only, like the other categorical charts.
import type { BarChart } from '../ask'
import { cut, formatValue, niceTicks, num, text, textWidth, tickFormat } from '../chartFormat'
import { Said, Tooltip } from './common'
import { stackColor } from './stackColor'
import { useMarks, useWidth, type TipRow } from './hooks'

const TICK = { fontSize: 11, fill: 'var(--c-text-2)' } as const
const LABEL = { fontSize: 11, fill: 'var(--c-text)' } as const
const clamp = (v: number, lo: number, hi: number) => Math.min(hi, Math.max(lo, v))

/** A segment from x0 to x1: square, or rounded 4 px at its end when it is the row's last. */
function segPath(x0: number, x1: number, y: number, h: number, round: boolean): string {
  const len = x1 - x0
  if (len < 0.5) return ''
  if (!round) return `M${x0},${y}H${x1}V${y + h}H${x0}Z`
  const r = Math.min(4, h / 2, len)
  return `M${x0},${y}H${x1 - r}Q${x1},${y} ${x1},${y + r}V${y + h - r}Q${x1},${y + h} ${x1 - r},${y + h}H${x0}Z`
}

export function StackedBars({ chart: c, label }: { chart: BarChart; label: string }) {
  const [ref, w] = useWidth<HTMLDivElement>()
  const marks = useMarks(c.data.length)
  const th = 16
  const band = th + 12
  const top = 2
  const axisH = 20
  const height = top + band * c.data.length + axisH + 2
  if (!w)
    return (
      <div ref={ref} className="relative w-full" style={{ minHeight: height }}>
        {null}
      </div>
    )
  const f = (v: number) => formatValue(v, c.unit)
  const names = c.data.map((r) => text(r, c.xKey))
  const totals = c.data.map((r) => c.series.reduce((t, s) => t + Math.max(0, num(r, s.key) ?? 0), 0))
  const labelW = clamp(Math.max(0, ...names.map((s) => textWidth(s))) + 10, 40, Math.round(w * 0.32))
  const chars = Math.max(3, Math.floor((labelW - 10) / (11 * 0.56)))
  const x0 = labelW
  const x1 = w - (Math.max(0, ...totals.map((t) => textWidth(f(t), 11, true))) + 10)
  const ticks = niceTicks(0, Math.max(1, ...totals), Math.max(2, Math.floor((x1 - x0) / 70)), true)
  const sx = (v: number) => x0 + ((v - ticks.lo) / (ticks.hi - ticks.lo)) * (x1 - x0)
  const tf = tickFormat(c.unit, ticks)
  const rowY = (i: number) => top + i * band + (band - th) / 2

  const a = marks.active
  let tip: { x: number; y: number; rows: TipRow[]; title: string } | null = null
  if (a != null && c.data[a]) {
    const r = c.data[a]
    tip = {
      x: clamp(sx(totals[a]), x0, w),
      y: rowY(a) + th / 2,
      title: names[a],
      rows: [
        ...c.series.map((s, k) => ({ label: s.label, value: num(r, s.key) == null ? '–' : f(num(r, s.key)!), color: stackColor(c, k), shape: 'rect' as const })),
        { label: 'Total', value: f(totals[a]), shape: 'none' as const },
      ],
    }
  }
  return (
    <div ref={ref} className="relative w-full" style={{ minHeight: height }} data-stacked="true">
      <svg width={w} height={height} role="img" aria-label={label} className="block overflow-visible" {...marks.keys} onPointerLeave={() => marks.set(null)}>
        {a != null && <rect x={0} y={top + a * band} width={w} height={band} rx={3} fill="var(--c-grid)" opacity={0.7} />}
        {ticks.ticks.map((t) => (
          <g key={t}>
            <line x1={sx(t)} x2={sx(t)} y1={top} y2={height - axisH} stroke="var(--c-grid)" strokeWidth={1} />
            <text x={sx(t)} y={height - 6} textAnchor="middle" className="font-mono" {...TICK}>
              {tf(t)}
            </text>
          </g>
        ))}
        {c.data.map((r, i) => {
          const y = rowY(i)
          const parts = c.series.map((s, k) => ({ k, v: Math.max(0, num(r, s.key) ?? 0) })).filter((p) => p.v > 0)
          let at = 0
          return (
            <g key={i}>
              <text x={labelW - 8} y={y + th / 2} textAnchor="end" dominantBaseline="central" {...LABEL}>
                {cut(names[i], chars)}
              </text>
              {parts.map((p, j) => {
                const from = sx(at)
                at += p.v
                const last = j === parts.length - 1
                // A 2 px gap in the surface colour between touching segments.
                const to = last ? sx(at) : Math.max(from, sx(at) - 2)
                return <path key={p.k} data-segment={c.series[p.k].key} d={segPath(from, to, y, th, last)} fill={stackColor(c, p.k)} />
              })}
              <text x={sx(totals[i]) + 4} y={y + th / 2} textAnchor="start" dominantBaseline="central" className="font-mono" {...LABEL}>
                {f(totals[i])}
              </text>
            </g>
          )
        })}
        <line x1={sx(0)} x2={sx(0)} y1={top} y2={height - axisH} stroke="var(--c-axis)" strokeWidth={1} />
        {c.data.map((_r, i) => (
          <rect key={i} data-mark={i} x={0} y={top + i * band} width={w} height={band} fill="transparent" onPointerEnter={() => marks.set(i)} />
        ))}
      </svg>
      {tip && <Tooltip x={tip.x} y={tip.y} width={w} title={tip.title} rows={tip.rows} />}
      {tip && <Said>{`${tip.title}: ${tip.rows.map((r) => `${r.label} ${r.value}`).join(', ')}`}</Said>}
    </div>
  )
}

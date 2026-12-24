// Ask the Brain's time charts on uPlot, as components/TimeChart.tsx draws
// them (colours from the CSS variables, rebuilt when the colour scheme
// changes, a vertical crosshair, a tooltip with the full local time and every
// value): a line or area over time, and candles. Candles: up in --c-up and
// hollow, down in --c-down and filled (colour is never the only cue), wicks
// from low to high, drawn in a draw hook (uPlot has no candles of its own).
// Whenever there is volume (a candle's, or a line's volumeKey), a volume pane
// sits under the price with its own scale (never a second axis on the price),
// its bars coloured by the move's direction at low emphasis. The panes share
// one cursor. The tooltip is React elements; nothing is written as HTML.
// A chart may carry an overlay (a coin's markers, community/chart): a strip
// under the time axis drawn by its owner from where the time axis sits, and
// a guide line across the panes at the moment in focus.
import { useEffect, useId, useMemo, useRef, useState, type KeyboardEvent, type ReactNode } from 'react'
import uPlot from 'uplot'
import type { CandleChart, LineChart } from '../ask'
import { cut, fitRange, formatValue, fullTime, intervalMs, intervalWords, logTicks, niceTicks, num, placeOf, textWidth, tickFormat, timeAxis, unusualPoints, volumeUnit, type Geom, type Scale, type Span, type Ticks } from '../chartFormat'
import { Said, Tooltip } from './common'
import { cssVar, seriesColor, useDark, withAlpha, type TipRow } from './hooks'

type Colors = { surface: string; text: string; text2: string; grid: string; axis: string; up: string; down: string; series: string[] }

/** The chart's colours as its own element sees them (a dark panel sets its own). */
const readColors = (el: Element): Colors => ({
  surface: cssVar('--c-surface', el),
  text: cssVar('--c-text', el),
  text2: cssVar('--c-text-2', el),
  grid: cssVar('--c-grid', el),
  axis: cssVar('--c-axis', el),
  up: cssVar('--c-up', el),
  down: cssVar('--c-down', el),
  series: [1, 2, 3, 4].map((i) => cssVar(`--c-s${i}`, el)),
})

/** What a chart's owner draws with it: a strip of `height` px under the time axis, and a guide line at `guide` (ms). */
export type Overlay = { height: number; render: (g: Geom) => ReactNode; guide: number | null }

type Pane = {
  height: number
  /** The pane's series values, one array per series (aligned with x). */
  data: (number | null)[][]
  series: (c: Colors) => uPlot.Series[]
  ticks: Ticks
  format: (v: number) => string
  /** Marks uPlot doesn't draw itself, in canvas pixels. */
  draw?: (u: uPlot, c: Colors) => void
  /** The time axis is drawn under the bottom pane only. */
  axis: boolean
  points: boolean
  /** A log scale (values at or under zero sit on its floor). */
  log?: boolean
}

type Axis = { ticks: Ticks; format: (v: number) => string; log: boolean; off: number[]; floor: number }

/** The price axis for a scale: everything (normal); the points that aren't far out (fit, the others left off it and
 * marked); or a log scale over all of it (log). */
function priceAxis(spans: Span[], unit: Parameters<typeof formatValue>[1], scale: Scale, zero: boolean): Axis {
  const ok = spans.filter((p) => Number.isFinite(p.high) && Number.isFinite(p.low))
  const lo = Math.min(...ok.map((p) => p.low))
  const hi = Math.max(...ok.map((p) => p.high))
  if (scale === 'log') {
    const pos = ok.map((p) => p.low).filter((v) => v > 0)
    const ticks = logTicks(pos.length ? Math.min(...pos) : hi / 1e6, hi)
    return { ticks, format: (v) => formatValue(v, unit), log: true, off: [], floor: ticks.lo }
  }
  const unusual = scale === 'fit' ? unusualPoints(spans) : []
  const [flo, fhi] = unusual.length ? fitRange(spans, unusual) : [lo, hi]
  // Three steps or so: a pane is short, and a tiny price's ticks are long.
  const ticks = niceTicks(flo, fhi, 3, zero)
  return { ticks, format: tickFormat(unit, ticks), log: false, off: unusual, floor: -Infinity }
}

/** Marks for the points a fitted axis leaves off: ▲ with the high above the top, ▼ with the low under the bottom. */
function offMarks(u: uPlot, c: Colors, x: number[], spans: Span[], off: number[], ticks: Ticks, unit: Parameters<typeof formatValue>[1]) {
  if (!off.length) return
  const ctx = u.ctx
  const pr = uPlot.pxRatio
  const { left, top, width, height } = u.bbox
  ctx.save()
  ctx.font = `${10 * pr}px ${cssVar('--font-mono') || 'monospace'}`
  ctx.fillStyle = c.text
  ctx.textBaseline = 'middle'
  // One line per mark, stacked down from the top (▲) and up from the bottom (▼), so marks side by side never overprint.
  let above = 0
  let below = 0
  for (const i of off) {
    const cx = u.valToPos(x[i], 'x', true)
    const right = cx > left + width * 0.6
    ctx.textAlign = right ? 'right' : 'left'
    const tx = cx + (right ? -6 : 6) * pr
    if (spans[i].high > ticks.hi) ctx.fillText(`▲ ${formatValue(spans[i].high, unit)}`, tx, top + (7 + 13 * above++) * pr)
    if (spans[i].low < ticks.lo) ctx.fillText(`▼ ${formatValue(spans[i].low, unit)}`, tx, top + height - (7 + 13 * below++) * pr)
  }
  ctx.restore()
}

type Spec = {
  /** Seconds (uPlot's time unit). */
  x: number[]
  panes: Pane[]
  xRange: [number, number] | null
  rightPad: number
  tip: (idx: number) => { title: string; rows: TipRow[] }
}

/** The bars of a volume pane: one per point, coloured by the direction of the move, at low emphasis. */
function volumeBars(u: uPlot, c: Colors, vols: (number | null)[], up: boolean[], step: number) {
  const ctx = u.ctx
  const pr = uPlot.pxRatio
  const { left, top, width, height } = u.bbox
  const x = u.data[0]
  const col = Math.abs(u.valToPos(x[0] + step, 'x', true) - u.valToPos(x[0], 'x', true))
  const bw = Math.max(Math.round(pr), Math.min(24 * pr, Math.round(col * 0.62)))
  const y0 = u.valToPos(0, 'y', true)
  ctx.save()
  ctx.beginPath()
  ctx.rect(left, top, width, height)
  ctx.clip()
  ctx.globalAlpha = 0.45
  vols.forEach((v, i) => {
    if (v == null || v <= 0) return
    const y = u.valToPos(v, 'y', true)
    ctx.fillStyle = up[i] ? c.up : c.down
    ctx.fillRect(Math.round(u.valToPos(x[i], 'x', true) - bw / 2), y, bw, Math.max(Math.round(pr), y0 - y))
  })
  ctx.restore()
  // Its baseline, and what the pane is, in the axis' gutter.
  ctx.save()
  ctx.fillStyle = c.axis
  ctx.fillRect(left, Math.round(y0), width, Math.max(1, Math.round(pr)))
  ctx.font = `${10 * pr}px ${cssVar('--font-text') || 'sans-serif'}`
  ctx.fillStyle = c.text2
  ctx.textAlign = 'right'
  ctx.textBaseline = 'middle'
  ctx.fillText('Volume', left - 6 * pr, top + height / 2)
  ctx.restore()
}

/** Stacked uPlot panes with one cursor, one tooltip and one tab stop (arrows move along the points). */
function Panes({ spec, label, overlay }: { spec: Spec; label: string; overlay?: Overlay }) {
  const box = useRef<HTMLDivElement>(null)
  const plots = useRef<uPlot[]>([])
  const dark = useDark()
  const key = useId()
  const [hover, setHover] = useState<{ idx: number; left: number } | null>(null)
  const [width, setWidth] = useState(0)
  const [geom, setGeom] = useState<Geom | null>(null)

  useEffect(() => {
    const el = box.current
    if (!el) return
    const c = readColors(el)
    // Where the time axis sits once drawn (and redrawn at a new size), for the overlay.
    const place = (u: uPlot) => {
      const pr = uPlot.pxRatio
      const min = u.scales.x.min
      const max = u.scales.x.max
      if (min == null || max == null) return
      const g = { left: u.bbox.left / pr, width: u.bbox.width / pr, x0: min * 1000, x1: max * 1000 }
      setGeom((o) => (o && o.left === g.left && o.width === g.width && o.x0 === g.x0 && o.x1 === g.x1 ? o : g))
    }
    const font = `11px ${cssVar('--font-mono') || 'monospace'}`
    const span = (spec.x[spec.x.length - 1] - spec.x[0]) * 1000
    const ax = timeAxis(span)
    // Room on the right for the last time label (uPlot cuts off what spills past the canvas).
    const rightPad = Math.max(spec.rightPad, Math.ceil(textWidth(ax.format(spec.x[spec.x.length - 1] * 1000), 11, true) / 2) + 2)
    // One y-axis width for every pane, so their times line up.
    const ySize = Math.max(textWidth('Volume', 10), ...spec.panes.flatMap((p) => p.ticks.ticks.map((t) => textWidth(p.format(t), 11, true)))) + 14
    const made: uPlot[] = spec.panes.map((p, pi) => {
      const holder = document.createElement('div')
      el.appendChild(holder)
      const opts: uPlot.Options = {
        width: el.clientWidth,
        height: p.height,
        // Room under a pane without the time axis for its lowest tick's label.
        padding: [pi === 0 ? 8 : 10, rightPad, p.axis ? 0 : 10, 0],
        legend: { show: false },
        cursor: {
          y: false,
          drag: { x: false, y: false, setScale: false },
          points: p.points ? { size: 9, width: 2, stroke: c.surface } : { show: false },
          sync: { key, setSeries: false },
        },
        // Ticks on UTC hours, as the answers tell time.
        tzDate: (ts: number) => uPlot.tzDate(new Date(ts * 1e3), 'Etc/UTC'),
        scales: {
          x: spec.xRange ? { time: true, range: () => spec.xRange! } : { time: true },
          y: p.log ? { distr: 3, log: 10, range: () => [p.ticks.lo, p.ticks.hi] } : { range: () => [p.ticks.lo, p.ticks.hi] },
        },
        axes: [
          {
            show: p.axis,
            stroke: c.text2,
            font,
            size: 26,
            grid: { show: false },
            ticks: { stroke: c.axis, width: 1, size: 4 },
            space: ax.space,
            values: (_u, ts) => ts.map((t) => ax.format(t * 1000)),
          },
          {
            stroke: c.text2,
            font,
            size: ySize,
            gap: 6,
            grid: { stroke: c.grid, width: 1 },
            ticks: { show: false },
            splits: () => p.ticks.ticks,
            values: (_u, vs) => vs.map((v) => (v == null ? '' : p.format(v))),
          },
        ],
        series: [{}, ...p.series(c)],
        hooks: {
          draw: [...(p.draw ? [(u: uPlot) => p.draw!(u, c)] : []), ...(pi === 0 ? [place] : [])],
          setCursor:
            pi === 0
              ? [
                  (u) => {
                    const idx = u.cursor.idx
                    const left = u.cursor.left
                    if (idx == null || left == null || left < 0) setHover(null)
                    else setHover({ idx, left: left + u.bbox.left / uPlot.pxRatio })
                  },
                ]
              : [],
        },
      }
      return new uPlot(opts, [spec.x, ...p.data] as uPlot.AlignedData, holder)
    })
    plots.current = made
    setWidth(el.clientWidth)
    const ro = new ResizeObserver(() => {
      made.forEach((u, i) => u.setSize({ width: el.clientWidth, height: spec.panes[i].height }))
      setWidth(el.clientWidth)
    })
    ro.observe(el)
    return () => {
      ro.disconnect()
      made.forEach((u) => u.destroy())
      el.replaceChildren()
      plots.current = []
    }
  }, [spec, dark, key])

  // The keyboard moves the shared cursor along the points.
  const move = (idx: number | null) => {
    for (const u of plots.current) {
      if (idx == null) u.setCursor({ left: -10, top: -10 })
      else u.setCursor({ left: u.valToPos(spec.x[idx], 'x'), top: 8 })
    }
  }
  const onKeyDown = (e: KeyboardEvent) => {
    const n = spec.x.length
    const at = hover?.idx ?? n - 1
    // Escape hides a tooltip that's showing (and stops there); with none, it closes the panel as anywhere else.
    const to = e.key === 'ArrowRight' || e.key === 'ArrowUp' ? Math.min(n - 1, at + 1) : e.key === 'ArrowLeft' || e.key === 'ArrowDown' ? Math.max(0, at - 1) : e.key === 'Home' ? 0 : e.key === 'End' ? n - 1 : e.key === 'Escape' && hover ? null : undefined
    if (to === undefined) return
    e.preventDefault()
    if (to === null) e.stopPropagation()
    move(to)
  }
  const tip = hover ? spec.tip(hover.idx) : null
  const height = spec.panes.reduce((s, p) => s + p.height, 0)
  const first = spec.panes[0]
  const guide = overlay && geom && overlay.guide != null ? placeOf(geom, overlay.guide) : null
  return (
    <div className="ask-time relative w-full" style={{ minHeight: height + (overlay?.height ?? 0) }} data-y-top={first ? first.format(first.ticks.hi) : ''} data-y-log={first?.log ? 'true' : 'false'}>
      <div role="img" aria-label={label} tabIndex={0} onKeyDown={onKeyDown} onFocus={() => move(hover?.idx ?? spec.x.length - 1)} onBlur={() => move(null)}>
        <div ref={box} />
      </div>
      {guide != null && <div aria-hidden="true" data-testid="chart-guide" className="pointer-events-none absolute top-0 w-px" style={{ left: Math.round(guide), height, background: 'var(--c-text-2)', opacity: 0.55 }} />}
      {overlay && (
        <div className="relative w-full" style={{ height: overlay.height }}>
          {geom && overlay.render(geom)}
        </div>
      )}
      {hover && tip && <Tooltip x={hover.left} y={44} width={width} title={tip.title} rows={tip.rows} />}
      {hover && tip && <Said>{`${tip.title}: ${tip.rows.map((r) => `${r.label} ${r.value}`).join(', ')}`}</Said>}
    </div>
  )
}

const HEIGHT = 210
const PRICE_WITH_VOLUME = 156
const VOLUME = 70

function volumePane(vols: (number | null)[], up: boolean[], step: number, unit: ReturnType<typeof volumeUnit>): Pane {
  const top = Math.max(0, ...vols.map((v) => v ?? 0))
  // A short pane that shows the volume's shape: no ticks (a number here sat right under the price's lowest one and
  // read as the same axis), its name in the gutter, every value in the tooltip and the table.
  const hi = niceTicks(0, top, 2, true).hi
  const ticks: Ticks = { lo: 0, hi, step: hi, ticks: [] }
  const fmt = (v: number) => formatValue(v, unit)
  return {
    height: VOLUME,
    data: [vols],
    series: () => [{ label: 'Volume', paths: () => null, points: { show: false } }],
    ticks,
    format: fmt,
    draw: (u, c) => volumeBars(u, c, vols, up, step),
    axis: true,
    points: false,
  }
}

/** The panel reads each turn's charts again whenever it renders: build the panes again only when a chart's content
 * changes, or every render would start uPlot over (and drop the cursor under the pointer). */
const useContent = <T,>(c: T): T => {
  const sig = JSON.stringify(c)
  // eslint-disable-next-line react-hooks/exhaustive-deps
  return useMemo(() => c, [sig])
}

/** Each point of a line over time as a span: its highest and lowest series value (NaN with none). */
function spansOfLine(c: LineChart): Span[] {
  return c.data.map((r) => {
    const vs = c.series.map((s) => num(r, s.key)).filter((v): v is number => v != null)
    return vs.length ? { high: Math.max(...vs), low: Math.min(...vs) } : { high: NaN, low: NaN }
  })
}

/** A line or area over time (xKey epoch ms), with a volume pane when it has volume. */
export function TimeLine({ chart, label, scale = 'normal', overlay }: { chart: LineChart; label: string; scale?: Scale; overlay?: Overlay }) {
  const c = useContent(chart)
  const spec = useMemo((): Spec => {
    const x = c.data.map((r) => (r[c.xKey] as number) / 1000)
    const f = (v: number) => formatValue(v, c.unit)
    const spans = spansOfLine(c)
    const axis = priceAxis(spans, c.unit, scale, c.type === 'area' && scale !== 'log')
    const ticks = axis.ticks
    const n = c.series.length
    const vols = c.volumeKey ? c.data.map((r) => num(r, c.volumeKey!)) : null
    const lastOf = (k: string) => {
      for (let i = c.data.length - 1; i >= 0; i--) if (num(c.data[i], k) != null) return i
      return -1
    }
    const endText = n === 1 ? f(num(c.data[lastOf(c.series[0].key)], c.series[0].key) ?? 0) : ''
    const rightPad = n === 1 ? textWidth(endText, 11, true) + 16 : n <= 4 ? Math.min(100, Math.max(...c.series.map((s) => textWidth(cut(s.label, 14)))) + 18) : 12
    let gap = Infinity
    for (let i = 1; i < x.length; i++) gap = Math.min(gap, x[i] - x[i - 1])
    const step = Number.isFinite(gap) ? gap : 60
    // Direct labels at the line ends: the value for one series, the names for 2–4 (a label that would collide is
    // left to the legend).
    const ends = (u: uPlot, col: Colors) => {
      const ctx = u.ctx
      const pr = uPlot.pxRatio
      const pts = c.series
        .map((s, k) => ({ k, i: lastOf(s.key), s }))
        .filter((e) => e.i >= 0)
        .map((e) => ({ ...e, x: u.valToPos(x[e.i], 'x', true), y: u.valToPos(num(c.data[e.i], e.s.key)!, 'y', true) }))
      ctx.save()
      for (const e of pts) {
        ctx.beginPath()
        ctx.arc(e.x, e.y, 4 * pr, 0, Math.PI * 2)
        ctx.fillStyle = col.series[e.k]
        ctx.strokeStyle = col.surface
        ctx.lineWidth = 2 * pr
        ctx.fill()
        ctx.stroke()
      }
      if (n <= 4) {
        ctx.font = `${11 * pr}px ${n === 1 ? cssVar('--font-mono') || 'monospace' : cssVar('--font-text') || 'sans-serif'}`
        ctx.fillStyle = n === 1 ? col.text : col.text2
        ctx.textBaseline = 'middle'
        ctx.textAlign = 'left'
        let last = -Infinity
        for (const e of [...pts].sort((p, q) => p.y - q.y)) {
          if (e.y - last < 14 * pr) continue
          ctx.fillText(n === 1 ? endText : cut(e.s.label, 14), e.x + 9 * pr, e.y)
          last = e.y
        }
      }
      ctx.restore()
    }
    const price: Pane = {
      height: vols ? PRICE_WITH_VOLUME : HEIGHT,
      data: c.series.map((s) => c.data.map((r) => {
        const v = num(r, s.key)
        return v == null ? null : axis.log ? Math.max(v, axis.floor) : v
      })),
      series: (col) =>
        c.series.map((s, k) => ({
          label: s.label,
          stroke: col.series[k],
          width: 2,
          fill: c.type === 'area' ? withAlpha(col.series[k], 0.1) : undefined,
          points: { show: false },
          spanGaps: false,
        })),
      ticks,
      format: axis.format,
      draw: (u, col) => {
        ends(u, col)
        offMarks(u, col, x, spans, axis.off, ticks, c.unit)
      },
      axis: !vols,
      points: true,
      log: axis.log,
    }
    // A move is up when the first series rose from the point before.
    const k0 = c.series[0].key
    const up = c.data.map((r, i) => i === 0 || (num(r, k0) ?? 0) >= (num(c.data[i - 1], k0) ?? 0))
    const vu = volumeUnit(c.unit)
    return {
      x,
      panes: vols ? [price, volumePane(vols, up, step, vu)] : [price],
      xRange: vols ? [x[0] - step / 2, x[x.length - 1] + step / 2] : null,
      rightPad,
      tip: (i) => ({
        title: fullTime(c.data[i][c.xKey] as number),
        rows: [
          ...c.series.map((s, k): TipRow => ({ label: s.label, value: num(c.data[i], s.key) == null ? '–' : f(num(c.data[i], s.key)!), color: seriesColor(k), shape: 'line' })),
          ...(vols ? [{ label: 'Volume', value: vols[i] == null ? '–' : formatValue(vols[i]!, vu), shape: 'none' as const }] : []),
        ],
      }),
    }
  }, [c, scale])
  return <Panes spec={spec} label={label} overlay={overlay} />
}

/** Candles: hollow up, filled down, wicks from low to high; a volume pane when the candles carry volume. */
export function Candles({ chart, label, scale = 'normal', overlay }: { chart: CandleChart; label: string; scale?: Scale; overlay?: Overlay }) {
  const c = useContent(chart)
  const spec = useMemo((): Spec => {
    const d = c.data
    const x = d.map((k) => k.t / 1000)
    const f = (v: number) => formatValue(v, c.unit)
    const spans = d.map((k) => ({ high: k.high, low: k.low }))
    const axis = priceAxis(spans, c.unit, scale, false)
    const ticks = axis.ticks
    // On a log scale a price at or under zero sits on the floor.
    const at = (v: number) => (axis.log ? Math.max(v, axis.floor) : v)
    const step = intervalMs(c.interval, d.map((k) => k.t)) / 1000
    const hasVol = d.some((k) => k.volume != null)
    const draw = (u: uPlot, col: Colors) => {
      const ctx = u.ctx
      const pr = uPlot.pxRatio
      const { left, top, width, height } = u.bbox
      const colPx = Math.abs(u.valToPos(x[0] + step, 'x', true) - u.valToPos(x[0], 'x', true))
      const bw = Math.max(Math.round(pr), Math.min(24 * pr, Math.round(colPx * 0.62)))
      const lw = Math.max(1, Math.round(pr))
      ctx.save()
      ctx.beginPath()
      ctx.rect(left, top, width, height)
      ctx.clip()
      for (let i = 0; i < d.length; i++) {
        const k = d[i]
        const cx = Math.round(u.valToPos(x[i], 'x', true))
        const yo = u.valToPos(at(k.open), 'y', true)
        const yc = u.valToPos(at(k.close), 'y', true)
        const yh = u.valToPos(at(k.high), 'y', true)
        const yl = u.valToPos(at(k.low), 'y', true)
        const up = k.close >= k.open
        const hue = up ? col.up : col.down
        const bt = Math.round(Math.min(yo, yc))
        const bh = Math.max(lw, Math.round(Math.max(yo, yc)) - bt)
        const bx = Math.round(cx - bw / 2)
        const wx = Math.round(cx - lw / 2)
        // Wicks above and below the body (never through a hollow one).
        ctx.fillStyle = hue
        ctx.fillRect(wx, Math.round(yh), lw, Math.max(0, bt - Math.round(yh)))
        ctx.fillRect(wx, bt + bh, lw, Math.max(0, Math.round(yl) - (bt + bh)))
        if (up && bw >= 4 * pr && bh >= 3 * pr) {
          ctx.fillStyle = col.surface
          ctx.fillRect(bx, bt, bw, bh)
          ctx.strokeStyle = hue
          ctx.lineWidth = lw
          ctx.strokeRect(bx + lw / 2, bt + lw / 2, bw - lw, bh - lw)
        } else {
          ctx.fillStyle = hue
          ctx.fillRect(bx, bt, bw, bh)
        }
      }
      ctx.restore()
      offMarks(u, col, x, spans, axis.off, ticks, c.unit)
    }
    const price: Pane = {
      height: hasVol ? PRICE_WITH_VOLUME : HEIGHT,
      data: [d.map((k) => at(k.close))],
      series: () => [{ label: 'Close', paths: () => null, points: { show: false } }],
      ticks,
      format: axis.format,
      draw,
      axis: !hasVol,
      points: false,
      log: axis.log,
    }
    const vu = volumeUnit(c.unit)
    const kind = c.interval ? ` · ${intervalWords(c.interval)} candle` : ''
    return {
      x,
      panes: hasVol
        ? [
            price,
            volumePane(
              d.map((k) => k.volume),
              d.map((k) => k.close >= k.open),
              step,
              vu,
            ),
          ]
        : [price],
      xRange: [x[0] - step / 2, x[x.length - 1] + step / 2],
      rightPad: 12,
      tip: (i) => {
        const k = d[i]
        const change = k.open !== 0 ? ((k.close - k.open) / Math.abs(k.open)) * 100 : 0
        return {
          title: `${fullTime(k.t)}${kind}`,
          rows: [
            { label: 'Open', value: f(k.open) },
            { label: 'High', value: f(k.high) },
            { label: 'Low', value: f(k.low) },
            { label: 'Close', value: f(k.close) },
            { label: k.close >= k.open ? 'Up' : 'Down', value: formatValue(change, 'pct', { signed: true }) },
            ...(hasVol ? [{ label: 'Volume', value: k.volume == null ? '–' : formatValue(k.volume, vu) }] : []),
          ],
        }
      },
    }
  }, [c, scale])
  return <Panes spec={spec} label={label} overlay={overlay} />
}

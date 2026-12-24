// A chart an answer carries (already checked by the brain, read again by
// chartsOf): a figure with its title as the caption, a legend for two or more
// series (direct labels ride the marks for up to four), the chart itself (one
// image for a screen reader, its summary as the label; a tooltip per mark on
// hover and on keyboard focus), and every number it draws as a table under
// it. Time charts (a line or area over time, candles) are drawn on uPlot,
// the rest as SVG elements. A coin's own price history (`coin`) carries the
// brain's markers for that coin on its time axis, and what happened in its
// span under it (community/chart).
import { useState, type ReactNode } from 'react'
import { Timeline } from '../chart/Markers'
import { useMarkers } from '../chart/useMarkers'
import { eventsSummary, spanOf, timeline } from '../chart/chart'
import { useCoinEvents } from '../chart/useCoinEvents'
import type { Chart } from './ask'
import { chartSummary, intervalMs, isDiverging, numbersTable, spansOf, unusualPoints, type Scale } from './chartFormat'
import { Legend, type LegendItem } from './charts/common'
import { seriesColor } from './charts/hooks'
import { Bars, CategoryLine, Donut, Heatmap, Scatter } from './charts/svg'
import { StackedBars } from './charts/stacked'
import { stackColor } from './charts/stackColor'
import { Candles, TimeLine, type Overlay } from './charts/time'
import { BubbleMap } from '../ownership/BubbleMap'

function legendOf(c: Chart): LegendItem[] {
  switch (c.type) {
    case 'bar':
      if (c.stacked) return c.series.map((s, i) => ({ label: s.label, color: stackColor(c, i), shape: 'rect' }))
      if (isDiverging(c))
        return [
          { label: 'Up', color: 'var(--c-up)', shape: 'rect' },
          { label: 'Down', color: 'var(--c-down)', shape: 'rect' },
        ]
      return c.series.length > 1 ? c.series.map((s, i) => ({ label: s.label, color: seriesColor(i), shape: 'rect' })) : []
    case 'line':
    case 'area':
      return c.series.length > 1 ? c.series.map((s, i) => ({ label: s.label, color: seriesColor(i), shape: c.type === 'area' ? 'rect' : 'line' })) : []
    case 'candle':
      return [
        { label: 'Up (hollow)', color: 'var(--c-up)', shape: 'hollow' },
        { label: 'Down (filled)', color: 'var(--c-down)', shape: 'rect' },
      ]
    default:
      // A donut names its slices beside it; a heatmap shows its scale under it; a scatter is one series.
      return []
  }
}

function plot(c: Chart, label: string, scale: Scale, overlay?: Overlay): ReactNode {
  switch (c.type) {
    case 'bar':
      return c.stacked ? <StackedBars chart={c} label={label} /> : <Bars chart={c} label={label} />
    case 'line':
    case 'area':
      return c.time ? <TimeLine chart={c} label={label} scale={scale} overlay={overlay} /> : <CategoryLine chart={c} label={label} />
    case 'donut':
      return <Donut chart={c} label={label} />
    case 'scatter':
      return <Scatter chart={c} label={label} />
    case 'heatmap':
      return <Heatmap chart={c} label={label} />
    case 'candle':
      return <Candles chart={c} label={label} scale={scale} overlay={overlay} />
    case 'bubbles':
      return <BubbleMap data={c.map} view={c.view} testId="ask-bubble-map" />
  }
}

/** The time a chart spans (ms), for a coin's markers: its first point to its last, half a step either side. */
function timeSpan(c: Chart): [number, number] | null {
  if (c.type === 'candle') return spanOf(c.data, intervalMs(c.interval, c.data.map((k) => k.t)))
  if ((c.type === 'line' || c.type === 'area') && c.time) {
    const ts = c.data.map((r) => r[c.xKey] as number)
    return spanOf(
      ts.map((t) => ({ t })),
      intervalMs(null, ts),
    )
  }
  return null
}

const SCALES: { scale: Scale; label: string }[] = [
  { scale: 'normal', label: 'As it is' },
  { scale: 'fit', label: 'Fit to the rest' },
  { scale: 'log', label: 'Log scale' },
]

/** When a time chart has points far outside the rest (one wild candle flattens everything else), the holder may fit
 * the scale to the rest (the others marked with their values) or use a log scale. */
export function ScaleChoice({ chart, n, scale, onScale }: { chart: Chart; n: number; scale: Scale; onScale: (s: Scale) => void }) {
  const what = chart.type === 'candle' ? (n === 1 ? 'One candle is' : `${n} candles are`) : n === 1 ? 'One point is' : `${n} points are`
  return (
    <div className="flex flex-wrap items-center gap-x-2 gap-y-1 text-xs" data-testid="ask-chart-scale-choice">
      <span className="text-muted">{what} far outside the rest, which flattens the chart.</span>
      <div role="radiogroup" aria-label="How to scale the chart" className="inline-flex overflow-hidden rounded-[3px] border border-line">
        {SCALES.map((o) => (
          <button
            key={o.scale}
            type="button"
            role="radio"
            aria-checked={scale === o.scale}
            onClick={() => onScale(o.scale)}
            className={`px-2 py-0.5 ${scale === o.scale ? 'bg-surface font-medium' : 'text-muted'} border-l border-line first:border-l-0`}
          >
            {o.label}
          </button>
        ))}
      </div>
    </div>
  )
}

export function AskChart({ chart }: { chart: Chart }) {
  const [scale, setScale] = useState<Scale>('normal')
  const span = timeSpan(chart)
  const ev = useCoinEvents(span ? (chart.coin ?? null) : null)
  const m = useMarkers(ev, span)
  // Counted in the chart's span whether or not the list shows the rest.
  const inChart = timeline(m.markers, m.off, span, false)
  const spans = spansOf(chart)
  const unusual = spans ? unusualPoints(spans).length : 0
  const summary = chartSummary(chart)
  const legend = legendOf(chart)
  const table = numbersTable(chart)
  const head = table.head.some(Boolean)
  return (
    <figure data-testid="ask-chart" data-chart={chart.type} data-at={chart.at ?? ''} data-scale={scale} className="m-0 flex min-w-0 flex-col gap-2 rounded-[3px] border border-line p-3">
      {chart.title && <figcaption className="text-xs font-medium">{chart.title}</figcaption>}
      {legend.length > 0 && <Legend items={legend} />}
      {unusual > 0 && <ScaleChoice chart={chart} n={unusual} scale={scale} onScale={setScale} />}
      {plot(chart, summary, unusual > 0 ? scale : 'normal', ev ? m.overlay : undefined)}
      {ev && m.markers.length > 0 && (
        <details className="text-xs" data-testid="ask-chart-events">
          <summary className="cursor-pointer text-muted">{eventsSummary(inChart.entries.length, inChart.outside)}</summary>
          <Timeline s={m} className="mt-1" listClass="max-h-72" />
        </details>
      )}
      <details className="text-xs" data-testid="ask-chart-numbers">
        <summary className="cursor-pointer text-muted">The numbers</summary>
        <div className="mt-1 max-h-72 overflow-auto">
          <table className="w-full">
            {head && (
              <thead>
                <tr className="border-b border-line text-muted">
                  {table.head.map((h, i) => (
                    <th key={i} scope="col" className={`py-0.5 font-normal ${i >= table.lead ? 'pl-3 text-right' : 'pr-3 text-left'}`}>
                      {h}
                    </th>
                  ))}
                </tr>
              </thead>
            )}
            <tbody>
              {table.rows.map((r, i) => (
                <tr key={i} className="border-b border-line/60">
                  {r.map((v, j) => (
                    <td key={j} className={`py-0.5 whitespace-nowrap ${j >= table.lead ? 'num pl-3 text-right' : 'pr-3'}`}>
                      {v}
                    </td>
                  ))}
                </tr>
              ))}
            </tbody>
          </table>
        </div>
      </details>
    </figure>
  )
}

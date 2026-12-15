import { useEffect, useRef, useState } from 'react'
import uPlot from 'uplot'

type Props = {
  /** The settings measured (a delay, a size), ascending; also the x ticks. */
  x: number[]
  y: number[]
  /** Shown in the tooltip beside each point. */
  trades?: number[]
  formatX: (v: number) => string
  formatY: (v: number) => string
  /** The x tick labels, when shorter than `formatX` (e.g. without the unit the subtitle names). */
  tickX?: (v: number) => string
  /** Aria label: what the curve shows. */
  label: string
  /** A vertical rule at one x, e.g. the delay promotion judges at. */
  marker?: { x: number; label: string }
  height?: number
}

const css = (name: string) => getComputedStyle(document.documentElement).getPropertyValue(name).trim()

function useDark() {
  const [dark, setDark] = useState(() => matchMedia('(prefers-color-scheme: dark)').matches)
  useEffect(() => {
    const m = matchMedia('(prefers-color-scheme: dark)')
    const on = () => setDark(m.matches)
    m.addEventListener('change', on)
    return () => m.removeEventListener('change', on)
  }, [])
  return dark
}

/** One edge curve over a log x axis: a 2px line, a ringed dot at each
 * measured setting, a zero rule, and a tooltip that snaps to the nearest
 * setting. The table view (the Panel's) carries every value too. */
export function CurveChart({ x, y, trades, formatX, formatY, tickX, label, marker, height = 200 }: Props) {
  const box = useRef<HTMLDivElement>(null)
  const dark = useDark()
  const key = `${x.join(',')}|${y.join(',')}|${marker?.x}|${dark}`

  useEffect(() => {
    const el = box.current
    if (!el || x.length === 0) return
    const surface = css('--c-surface')
    const text2 = css('--c-text-2')
    const grid = css('--c-grid')
    const axis = css('--c-axis')
    const colour = css('--c-s1')
    const mono = css('--font-mono') || 'monospace'
    const font = `12px ${mono}`

    const tooltip = document.createElement('div')
    tooltip.className = 'pointer-events-none absolute z-10 hidden min-w-36 rounded-[3px] border border-line bg-card px-3 py-2 text-xs shadow-sm'
    const tipX = document.createElement('div')
    tipX.className = 'mb-1 text-muted'
    const tipRow = document.createElement('div')
    tipRow.className = 'flex items-center justify-between gap-4'
    const swatch = document.createElement('span')
    swatch.className = 'inline-block h-0.5 w-3 rounded-full'
    swatch.style.background = colour
    const tipV = document.createElement('span')
    tipV.className = 'num font-mono font-medium text-ink'
    tipRow.append(swatch, tipV)
    const tipN = document.createElement('div')
    tipN.className = 'mt-0.5 text-muted'
    tooltip.append(tipX, tipRow, tipN)

    const lo = Math.min(...x)
    const hi = Math.max(...x)
    const u = new uPlot(
      {
        width: el.clientWidth,
        height,
        padding: [14, 18, 0, 0],
        legend: { show: false },
        cursor: { y: false, points: { size: 11, width: 2, stroke: surface, fill: colour }, drag: { x: false, y: false } },
        scales: {
          x: { time: false, distr: 3, log: 10, range: () => [lo / 1.25, hi * 1.25] },
          y: {
            range: (_u, min, max) => {
              const a = Math.min(0, min)
              const b = Math.max(0, max)
              const pad = (b - a) * 0.12 || Math.abs(b) || 1
              return [a < 0 ? a - pad : 0, b > 0 ? b + pad : pad]
            },
          },
        },
        axes: [
          {
            stroke: text2,
            font,
            grid: { show: false },
            ticks: { stroke: axis, width: 1, size: 4 },
            // A tick at each measured setting; a log axis would otherwise
            // drop the labels that aren't 1 × 10ⁿ.
            splits: () => x,
            filter: (_u, splits) => splits,
            // Left to right, a label that would touch the one before it is
            // left out (narrow screens); the tooltip and table have them all.
            values: (u, vs) => {
              let lastEnd = -Infinity
              return vs.map((v) => {
                if (v == null) return ''
                const t = (tickX ?? formatX)(v)
                const w = t.length * 7.5
                const at = u.valToPos(v, 'x')
                if (at - w / 2 < lastEnd + 8) return ''
                lastEnd = at + w / 2
                return t
              })
            },
          },
          {
            stroke: text2,
            font,
            // Wide enough for the longest label, sign included.
            size: (_u, vs) => (vs?.length ? Math.max(...vs.map((v) => v.length)) * 7.5 + 16 : 60),
            grid: { stroke: grid, width: 1 },
            ticks: { show: false },
            values: (_u, vs) => vs.map((v) => (v == null ? '' : formatY(v))),
          },
        ],
        series: [
          {},
          {
            label,
            stroke: colour,
            width: 2,
            points: { show: true, size: 9, width: 2, stroke: surface, fill: colour },
          },
        ],
        hooks: {
          init: [(p) => p.over.appendChild(tooltip)],
          drawAxes: [
            (p) => {
              const ctx = p.ctx
              const dpr = devicePixelRatio || 1
              ctx.save()
              // The zero rule: above it the edge pays, below it it costs.
              const y0 = p.valToPos(0, 'y', true)
              ctx.strokeStyle = axis
              ctx.lineWidth = dpr
              ctx.beginPath()
              ctx.moveTo(p.bbox.left, y0)
              ctx.lineTo(p.bbox.left + p.bbox.width, y0)
              ctx.stroke()
              if (marker) {
                const mx = p.valToPos(marker.x, 'x', true)
                ctx.strokeStyle = text2
                ctx.beginPath()
                ctx.moveTo(mx, p.bbox.top)
                ctx.lineTo(mx, p.bbox.top + p.bbox.height)
                ctx.stroke()
                ctx.fillStyle = text2
                ctx.font = `${12 * dpr}px ${mono}`
                const right = mx > p.bbox.left + p.bbox.width * 0.6
                ctx.textAlign = right ? 'right' : 'left'
                ctx.textBaseline = 'top'
                ctx.fillText(marker.label, mx + (right ? -6 : 6) * dpr, p.bbox.top + 2 * dpr)
              }
              ctx.restore()
            },
          ],
          setCursor: [
            (p) => {
              const i = p.cursor.idx
              if (i == null || p.cursor.left == null || p.cursor.left < 0) {
                tooltip.classList.add('hidden')
                return
              }
              tipX.textContent = formatX(x[i])
              tipV.textContent = formatY(y[i])
              tipN.textContent = trades ? `${trades[i]} trades` : ''
              tooltip.classList.remove('hidden')
              const w = tooltip.offsetWidth
              const left = p.cursor.left + 14 + w > p.over.clientWidth ? p.cursor.left - w - 14 : p.cursor.left + 14
              tooltip.style.left = `${Math.max(0, left)}px`
              tooltip.style.top = `${Math.max(0, (p.cursor.top ?? 0) - 10)}px`
            },
          ],
        },
      },
      [x, y] as uPlot.AlignedData,
      el,
    )
    const ro = new ResizeObserver(() => u.setSize({ width: el.clientWidth, height }))
    ro.observe(el)
    return () => {
      ro.disconnect()
      u.destroy()
    }
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [key, height])

  return <div ref={box} role="img" aria-label={label} className="relative w-full" />
}

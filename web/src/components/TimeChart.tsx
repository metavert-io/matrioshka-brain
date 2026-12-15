import { useEffect, useRef, useState } from 'react'
import uPlot from 'uplot'

export type ChartSeries = {
  label: string
  /** CSS variable holding the series colour, e.g. "--c-s1". */
  color: string
  values: (number | null)[]
}

type Props = {
  x: number[]
  series: ChartSeries[]
  format: (v: number) => string
  height?: number
  log?: boolean
  /** Fill the area under a single series with a 10% wash. */
  area?: boolean
  /** A horizontal reference rule, e.g. a budget. */
  reference?: { value: number; label: string }
  /** Direct labels at the line ends (on by default for 2+ series). */
  endLabels?: boolean
}

const css = (name: string) => getComputedStyle(document.documentElement).getPropertyValue(name).trim()

function useScheme() {
  const [dark, setDark] = useState(() => matchMedia('(prefers-color-scheme: dark)').matches)
  useEffect(() => {
    const m = matchMedia('(prefers-color-scheme: dark)')
    const on = () => setDark(m.matches)
    m.addEventListener('change', on)
    return () => m.removeEventListener('change', on)
  }, [])
  return dark
}

const timeFmt = new Intl.DateTimeFormat(undefined, { hour: '2-digit', minute: '2-digit' })
const fullFmt = new Intl.DateTimeFormat(undefined, { month: 'short', day: 'numeric', hour: '2-digit', minute: '2-digit', second: '2-digit' })

export function TimeChart({ x, series, format, height = 200, log, area, reference, endLabels }: Props) {
  const box = useRef<HTMLDivElement>(null)
  const plot = useRef<uPlot | null>(null)
  const dark = useScheme()
  const labels = endLabels ?? series.length > 1
  const shape = `${series.map((s) => s.label + s.color).join('|')}|${log}|${area}|${labels}|${reference?.label}|${dark}`

  // Build the chart when its shape changes; feed new data with setData.
  useEffect(() => {
    const el = box.current
    if (!el) return
    const surface = css('--c-surface')
    const text2 = css('--c-text-2')
    const grid = css('--c-grid')
    const axis = css('--c-axis')
    const colours = series.map((s) => css(s.color))
    const font = `12px ${css('--font-mono') || 'monospace'}`
    const ref = reference

    const tooltip = document.createElement('div')
    tooltip.className =
      'pointer-events-none absolute z-10 hidden min-w-40 rounded-[3px] border border-line bg-card px-3 py-2 text-xs shadow-sm'

    const opts: uPlot.Options = {
      width: el.clientWidth,
      height,
      padding: [12, labels ? 110 : 36, 0, 0],
      legend: { show: false },
      cursor: { points: { size: 9, width: 2, stroke: surface }, drag: { x: false, y: false } },
      scales: {
        x: { time: true },
        y: log
          ? { distr: 3, log: 10 }
          : {
              range: (_u, min, max) => {
                const hi = Math.max(max, ref?.value ?? 0)
                return [Math.min(0, min), hi <= 0 ? 1 : hi * 1.08]
              },
            },
      },
      axes: [
        {
          stroke: text2,
          font,
          grid: { show: false },
          ticks: { stroke: axis, width: 1, size: 4 },
          // Room for a whole "11:00 AM" per tick, so labels never collide on a phone.
          space: 90,
          values: (_u, ts) => ts.map((t) => timeFmt.format(new Date(t * 1000))),
        },
        {
          stroke: text2,
          font,
          // Wide enough for the longest label ("$5,000.00"), never cut off.
          size: (_u, values) => (values?.length ? Math.max(48, Math.ceil(Math.max(...values.map((v) => String(v ?? '').length)) * 7.4) + 18) : 64),
          grid: { stroke: grid, width: 1 },
          ticks: { show: false },
          // On a log scale, only whole powers of ten get a line and a label.
          splits: log
            ? (u) => {
                const { min, max } = u.scales.y
                const out: number[] = []
                for (let p = 1; p <= 1e9; p *= 10) if (p >= (min ?? 1) && p <= (max ?? 1e9)) out.push(p)
                return out
              }
            : undefined,
          values: (_u, vs) => vs.map((v) => (v == null ? '' : format(v))),
        },
      ],
      series: [
        {},
        ...series.map((s, i) => ({
          label: s.label,
          stroke: colours[i],
          width: 2,
          fill: area && series.length === 1 ? css('--c-s1-wash') : undefined,
          points: { show: false },
          spanGaps: false,
        })),
      ],
      hooks: {
        init: [(u) => u.over.appendChild(tooltip)],
        draw: [
          (u) => {
            const ctx = u.ctx
            const dpr = devicePixelRatio || 1
            if (ref) {
              const y = u.valToPos(ref.value, 'y', true)
              ctx.save()
              ctx.strokeStyle = text2
              ctx.lineWidth = 1 * dpr
              ctx.beginPath()
              ctx.moveTo(u.bbox.left, y)
              ctx.lineTo(u.bbox.left + u.bbox.width, y)
              ctx.stroke()
              ctx.fillStyle = text2
              ctx.font = `${12 * dpr}px ${css('--font-mono') || 'monospace'}`
              ctx.textAlign = 'right'
              ctx.fillText(ref.label, u.bbox.left + u.bbox.width, y - 6 * dpr)
              ctx.restore()
            }
            if (!labels) return
            // End markers and direct labels; a label that would collide is left to the legend.
            const ends: { y: number; x: number; i: number }[] = []
            u.series.forEach((_s, si) => {
              if (si === 0) return
              const ys = u.data[si] as (number | null)[]
              for (let k = ys.length - 1; k >= 0; k--) {
                const v = ys[k]
                if (v != null && (!log || v > 0)) {
                  ends.push({ x: u.valToPos(u.data[0][k], 'x', true), y: u.valToPos(v, 'y', true), i: si - 1 })
                  break
                }
              }
            })
            ctx.save()
            for (const e of ends) {
              ctx.beginPath()
              ctx.arc(e.x, e.y, 4 * dpr, 0, Math.PI * 2)
              ctx.fillStyle = colours[e.i]
              ctx.strokeStyle = surface
              ctx.lineWidth = 2 * dpr
              ctx.fill()
              ctx.stroke()
            }
            ctx.font = `${12 * dpr}px ${css('--font-text') || 'sans-serif'}`
            ctx.fillStyle = text2
            ctx.textBaseline = 'middle'
            ctx.textAlign = 'left'
            let last = -Infinity
            for (const e of [...ends].sort((a, b) => a.y - b.y)) {
              if (e.y - last < 15 * dpr) continue
              ctx.fillText(series[e.i].label, e.x + 10 * dpr, e.y)
              last = e.y
            }
            ctx.restore()
          },
        ],
        setCursor: [
          (u) => {
            const idx = u.cursor.idx
            if (idx == null || u.cursor.left == null || u.cursor.left < 0) {
              tooltip.classList.add('hidden')
              return
            }
            const rows = series
              .map((s, i) => {
                const v = u.data[i + 1][idx]
                return `<div class="flex items-center justify-between gap-4"><span class="flex items-center gap-2"><span style="background:${colours[i]}" class="inline-block h-2 w-2 rounded-full"></span><span>${s.label}</span></span><span class="num font-mono">${v == null ? '–' : format(v)}</span></div>`
              })
              .join('')
            tooltip.innerHTML = `<div class="mb-1 text-muted">${fullFmt.format(new Date(u.data[0][idx] * 1000))}</div>${rows}`
            tooltip.classList.remove('hidden')
            const w = tooltip.offsetWidth
            const left = u.cursor.left + 14 + w > u.over.clientWidth ? u.cursor.left - w - 14 : u.cursor.left + 14
            tooltip.style.left = `${left}px`
            tooltip.style.top = `${Math.max(0, (u.cursor.top ?? 0) - 10)}px`
          },
        ],
      },
    }
    const data = [x, ...series.map((s) => s.values)] as uPlot.AlignedData
    const u = new uPlot(opts, data, el)
    plot.current = u
    const ro = new ResizeObserver(() => u.setSize({ width: el.clientWidth, height }))
    ro.observe(el)
    return () => {
      ro.disconnect()
      u.destroy()
      plot.current = null
    }
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [shape, height])

  useEffect(() => {
    plot.current?.setData([x, ...series.map((s) => s.values)] as uPlot.AlignedData)
  }, [x, series])

  return <div ref={box} className="relative w-full" />
}

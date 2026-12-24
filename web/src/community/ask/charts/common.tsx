// The pieces every Ask chart draws: the tooltip (React elements, the value
// strong and its name secondary, a short line key per series), series keys,
// the legend, and what a screen reader hears for the mark in focus.
import { useLayoutEffect, useRef, type ReactNode } from 'react'
import type { TipRow } from './hooks'

/** The hover/focus readout beside (x, y) within its chart's box: to the right of the mark, else to its left, else
 * as far in as it fits; never above the box. Measured once drawn, before it shows. */
export function Tooltip({ x, y, width, title, rows }: { x: number; y: number; width: number; title?: string; rows: TipRow[] }) {
  const ref = useRef<HTMLDivElement>(null)
  useLayoutEffect(() => {
    const el = ref.current
    if (!el) return
    const tw = el.offsetWidth
    const th = el.offsetHeight
    let left = x + 12
    if (left + tw > width) left = x - 12 - tw
    if (left < 0) left = Math.max(0, Math.min(width - tw, x - tw / 2))
    el.style.left = `${Math.round(left)}px`
    el.style.top = `${Math.round(Math.max(0, y - th / 2))}px`
    el.style.visibility = 'visible'
  })
  return (
    <div
      ref={ref}
      data-testid="ask-chart-tip"
      role="presentation"
      className="pointer-events-none absolute z-10 w-max max-w-[15rem] rounded-[3px] border border-line bg-card px-2.5 py-1.5 text-xs shadow-sm"
      style={{ left: 0, top: 0, visibility: 'hidden' }}
    >
      {title && <div className="mb-0.5 text-muted">{title}</div>}
      {rows.map((r, i) => (
        <div key={i} className="flex items-center justify-between gap-3">
          <span className="flex min-w-0 items-center gap-1.5 text-muted">
            {r.color && r.shape !== 'none' && <Key color={r.color} shape={r.shape ?? 'line'} />}
            <span className="truncate">{r.label}</span>
          </span>
          <span className="num font-mono font-medium text-ink">{r.value}</span>
        </div>
      ))}
    </div>
  )
}

/** A series' key: a short stroke for a line, a small block for bars and areas. */
export function Key({ color, shape }: { color: string; shape: 'line' | 'rect' | 'hollow' }) {
  return (
    <svg width="12" height="10" aria-hidden="true" className="shrink-0">
      {shape === 'line' && <line x1="1" x2="11" y1="5" y2="5" stroke={color} strokeWidth="2" strokeLinecap="round" />}
      {shape === 'rect' && <rect x="1" y="1" width="10" height="8" rx="2" fill={color} />}
      {shape === 'hollow' && <rect x="1.5" y="1.5" width="9" height="7" rx="1" fill="none" stroke={color} strokeWidth="1.5" />}
    </svg>
  )
}

export type LegendItem = { label: string; color: string; shape: 'line' | 'rect' | 'hollow' }

/** The legend: one row of keys and names in text colours (identity is never colour alone). */
export function Legend({ items }: { items: LegendItem[] }) {
  return (
    <ul data-testid="ask-chart-legend" className="flex flex-wrap gap-x-3 gap-y-1 text-xs text-muted">
      {items.map((it) => (
        <li key={it.label} className="flex items-center gap-1.5">
          <Key color={it.color} shape={it.shape} />
          <span>{it.label}</span>
        </li>
      ))}
    </ul>
  )
}

/** A screen reader hears the mark the keyboard is on (the chart itself is one image). */
export function Said({ children }: { children: ReactNode }) {
  return (
    <p className="sr-only" aria-live="polite">
      {children}
    </p>
  )
}

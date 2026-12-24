// What every Ask chart shares, as hooks and helpers: its measured width
// (marks are drawn at real pixels, so text stays its size on a phone), the
// colour scheme (uPlot paints a canvas and needs the colours resolved), and
// the mark the pointer or the keyboard is on (one tab stop per chart; arrows
// move between its marks).
import { useCallback, useEffect, useRef, useState, type KeyboardEvent, type RefCallback } from 'react'

/** The element's width in CSS px, kept up to date (0 until it has been measured). A callback ref, so it follows
 * the element when React replaces it; a node taken out of the page is never read (it would say 0). */
export function useWidth<T extends HTMLElement>(): [RefCallback<T>, number] {
  const [w, setW] = useState(0)
  const ro = useRef<ResizeObserver | null>(null)
  const ref = useCallback((el: T | null) => {
    ro.current?.disconnect()
    ro.current = null
    if (!el) return
    const read = () => {
      if (el.isConnected) setW(Math.floor(el.clientWidth))
    }
    read()
    ro.current = new ResizeObserver(read)
    ro.current.observe(el)
  }, [])
  useEffect(() => () => ro.current?.disconnect(), [])
  return [ref, w]
}

const DARK = '(prefers-color-scheme: dark)'

/** Whether the page is in dark mode (follows the system setting as it changes). */
export function useDark(): boolean {
  const [dark, setDark] = useState(() => typeof matchMedia !== 'undefined' && matchMedia(DARK).matches)
  useEffect(() => {
    const m = matchMedia(DARK)
    const on = () => setDark(m.matches)
    m.addEventListener('change', on)
    return () => m.removeEventListener('change', on)
  }, [])
  return dark
}

/** A CSS variable's value (a colour for a canvas): as `el` sees it (a dark panel can set its own), else the page's. */
export const cssVar = (name: string, el?: Element | null) => getComputedStyle(el ?? document.documentElement).getPropertyValue(name).trim()

/** A #rrggbb colour at an opacity, for a canvas fill. */
export function withAlpha(hex: string, a: number): string {
  const m = /^#?([0-9a-f]{6})$/i.exec(hex.trim())
  if (!m) return hex
  const n = parseInt(m[1], 16)
  return `rgba(${(n >> 16) & 255}, ${(n >> 8) & 255}, ${n & 255}, ${a})`
}

export type Marks = {
  active: number | null
  set: (i: number | null) => void
  /** Spread on the chart's one focusable element. */
  keys: {
    tabIndex: number
    onKeyDown: (e: KeyboardEvent) => void
    onFocus: () => void
    onBlur: () => void
  }
}

/** The mark under the pointer or the keyboard: arrows (or `step` for two-way grids) move it, Home/End jump, Escape
 * hides the tooltip. */
export function useMarks(count: number, step?: (from: number, key: string) => number | null): Marks {
  const [active, setActive] = useState<number | null>(null)
  const set = useCallback((i: number | null) => setActive(i), [])
  const onKeyDown = (e: KeyboardEvent) => {
    if (!count) return
    const from = active ?? 0
    let to: number | null = null
    const custom = step?.(from, e.key)
    if (custom !== undefined && custom !== null) to = custom
    else if (e.key === 'ArrowRight' || e.key === 'ArrowDown') to = Math.min(count - 1, active == null ? 0 : from + 1)
    else if (e.key === 'ArrowLeft' || e.key === 'ArrowUp') to = Math.max(0, active == null ? 0 : from - 1)
    else if (e.key === 'Home') to = 0
    else if (e.key === 'End') to = count - 1
    else if (e.key === 'Escape') {
      // A tooltip showing: Escape hides it and stops there; none: it closes the panel as anywhere else.
      if (active == null) return
      e.preventDefault()
      e.stopPropagation()
      setActive(null)
      return
    }
    if (to == null) return
    e.preventDefault()
    setActive(to)
  }
  return {
    active,
    set,
    keys: { tabIndex: 0, onKeyDown, onFocus: () => setActive((a) => a ?? 0), onBlur: () => setActive(null) },
  }
}

export type TipRow = { label: string; value: string; color?: string; shape?: 'line' | 'rect' | 'none' }

export const seriesColor = (i: number) => `var(--c-s${i + 1})`

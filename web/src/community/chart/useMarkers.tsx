// The markers' shared state for a coin's chart and its timeline (Markers.tsx):
// the kinds filtered out, the events under the pointer or keyboard, those
// tapped, and the overlay the chart draws them on.
import { useCallback, useMemo, useState } from 'react'
import type { Geom } from '../ask/chartFormat'
import type { Overlay } from '../ask/charts/time'
import { MarkerStrip } from './Markers'
import { kindsPresent, shown, timeline, type Events } from './chart'

/** The strip of markers under the time axis (px). */
const STRIP_HEIGHT = 30

/** The markers' shared state: kinds filtered out, the events under the pointer or keyboard (hover), and those tapped
 * (picked, which stay lit until tapped again). */
export function useMarkers(events: Events | null, span: [number, number] | null) {
  const [off, setOff] = useState<ReadonlySet<string>>(() => new Set())
  const [hover, setHover] = useState<string[] | null>(null)
  const [picked, setPicked] = useState<string[] | null>(null)
  const [all, setAll] = useState(false)
  const markers = useMemo(() => events?.events ?? [], [events])
  const activeIds = hover ?? picked
  const active = useMemo(() => new Set(activeIds ?? []), [activeIds])
  const pick = useCallback((ids: string[]) => setPicked((p) => (p && p.join(' ') === ids.join(' ') ? null : ids)), [])
  const toggle = useCallback(
    (kind: string) => {
      setOff((o) => {
        const n = new Set(o)
        if (n.has(kind)) n.delete(kind)
        else n.add(kind)
        return n
      })
      // A picked event of a kind filtered out is no longer picked.
      const of = new Set(markers.filter((m) => m.kind === kind).map((m) => m.id))
      setPicked((p) => {
        const left = p?.filter((id) => !of.has(id)) ?? null
        return left && left.length ? left : null
      })
    },
    [markers],
  )
  const visible = shown(markers, off)
  // The guide follows the first lit event that is still shown.
  const guide = visible.find((m) => active.has(m.id))?.at ?? null
  const overlay: Overlay | undefined = markers.length
    ? { height: STRIP_HEIGHT, guide, render: (g: Geom) => <MarkerStrip markers={visible} geom={g} active={active} onHover={setHover} onPick={pick} /> }
    : undefined
  const list = timeline(markers, off, span, all)
  return { markers, off, toggle, active, setHover, pick, overlay, list, all, setAll, kinds: events ? kindsPresent(events) : [] }
}

export type MarkerState = ReturnType<typeof useMarkers>

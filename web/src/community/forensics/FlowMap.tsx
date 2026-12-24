// The bubble map (bubbles.ts places it): wallets as bubbles sized by the SOL
// they put in, a cluster in one colour, everyone else grey; arrows where money
// went, dashes where wallets only moved together. Drag to move, pinch or the
// buttons to zoom, tap a bubble to light up its cluster. The same wallets
// glide to their places when the view changes. One tab stop: the arrow keys
// move between the linked wallets, Enter opens one, Escape lets go.
import { useEffect, useMemo, useRef, useState, type KeyboardEvent, type PointerEvent as RPointerEvent } from 'react'
import { Said, Tooltip } from '../ask/charts/common'
import { useWidth, type TipRow } from '../ask/charts/hooks'
import { keyAct, segment } from './graph'
import { clusterColor, layoutMap, type MapGraph, type MapLine } from './bubbles'

export type Sel = { kind: 'wallet'; id: string } | { kind: 'cluster'; index: number } | null
type View = { k: number; x: number; y: number }
const HOME: View = { k: 1, x: 0, y: 0 }
const WIDTH = { strong: 2.4, moderate: 1.6, weak: 1.1 } as const

const CSS = `.fx-node{transition:transform 650ms cubic-bezier(.3,.7,.2,1),opacity 160ms}.fx-node circle{transition:fill 300ms,r 400ms}.fx-lines{animation:fx-in 500ms 250ms both}@keyframes fx-in{from{opacity:0}}@media (prefers-reduced-motion: reduce){.fx-node,.fx-node circle{transition:none}.fx-lines{animation:none}}`

export function FlowMap({ g, view, seed, sel, hover, lit: some, onSel, onHover, onLine, tip, label, mark, height, testId = 'bubble-map' }: { g: MapGraph; view: string; seed: string; sel: Sel; hover: Sel; /** Wallets lit while nothing is picked or pointed at. */ lit?: Set<string> | null; onSel: (s: Sel) => void; onHover: (s: Sel) => void; onLine: (l: MapLine) => void; tip: (id: string) => { title: string; rows: TipRow[] }; label: string; mark?: string | null; height?: number; testId?: string }) {
  const [box, measured] = useWidth<HTMLDivElement>()
  // Laid out again only when the width changes by a step (so a resize doesn't reshuffle it).
  const W = Math.max(200, measured || 760)
  const step = Math.max(240, Math.round(W / 80) * 80)
  const shape = step < 560 ? 1.08 : 0.66
  const H = height ?? Math.round(Math.min(580, W * shape))
  const lay = useMemo(() => layoutMap(g, step, Math.min(580, step * shape), seed), [g, step, shape, seed])
  // Fitted to the box here (not by a transform), so bubbles glide from one view's places to the other's.
  const at = useMemo(() => {
    const fit = lay.w > 0 ? Math.min(W / lay.w, H / lay.h, 2.2) : 1
    return new Map([...lay.at].map(([id, p]) => [id, { id, x: (p.x - lay.w / 2) * fit + W / 2, y: (p.y - lay.h / 2) * fit + H / 2, r: p.r * fit }]))
  }, [lay, W, H])
  const [v, setV] = useState<View>(HOME)
  const [was, setWas] = useState(`${seed}/${view}`)
  if (was !== `${seed}/${view}`) {
    setWas(`${seed}/${view}`)
    setV(HOME)
  }
  const k = v.k
  const sx = (x: number) => (x - W / 2) * k + W / 2 + v.x
  const sy = (y: number) => (y - H / 2) * k + H / 2 + v.y
  const zoom = (by: number, cx = W / 2, cy = H / 2) =>
    setV((o) => {
      const nk = Math.min(8, Math.max(1, o.k * by))
      if (nk === 1) return HOME
      const f = nk / o.k
      return { k: nk, x: cx - W / 2 - (cx - W / 2 - o.x) * f, y: cy - H / 2 - (cy - H / 2 - o.y) * f }
    })
  const svg = useRef<SVGSVGElement>(null)
  // A trackpad pinch (and Ctrl or ⌘ with the wheel) zooms; a plain scroll still scrolls the page. React's own wheel
  // listener can't stop the browser zooming the page.
  const zoomer = useRef(zoom)
  useEffect(() => {
    zoomer.current = zoom
  })
  useEffect(() => {
    const el = svg.current
    if (!el) return
    const on = (e: WheelEvent) => {
      if (!e.ctrlKey && !e.metaKey) return
      e.preventDefault()
      const b = el.getBoundingClientRect()
      zoomer.current(Math.exp(-e.deltaY * 0.01), e.clientX - b.left, e.clientY - b.top)
    }
    el.addEventListener('wheel', on, { passive: false })
    return () => el.removeEventListener('wheel', on)
  }, [])
  const fingers = useRef(new Map<number, { x: number; y: number }>())
  const moved = useRef(false)
  const down = (e: RPointerEvent) => {
    moved.current = false
    fingers.current.set(e.pointerId, { x: e.clientX, y: e.clientY })
  }
  const move = (e: RPointerEvent) => {
    const was = fingers.current.get(e.pointerId)
    if (!was) return
    const others = [...fingers.current].filter(([id]) => id !== e.pointerId).map(([, p]) => p)
    const now = { x: e.clientX, y: e.clientY }
    if (others.length) {
      const o = others[0]
      const b = svg.current!.getBoundingClientRect()
      const d0 = Math.hypot(was.x - o.x, was.y - o.y)
      if (d0 > 0) zoom(Math.hypot(now.x - o.x, now.y - o.y) / d0, (now.x + o.x) / 2 - b.left, (now.y + o.y) / 2 - b.top)
      moved.current = true
    } else {
      if (!moved.current && Math.hypot(now.x - was.x, now.y - was.y) < 4) return
      if (e.pointerType !== 'mouse' && v.k === 1) return
      if (!moved.current) svg.current?.setPointerCapture(e.pointerId)
      moved.current = true
      setV((o) => ({ ...o, x: o.x + now.x - was.x, y: o.y + now.y - was.y }))
    }
    fingers.current.set(e.pointerId, now)
  }
  const up = (e: RPointerEvent) => fingers.current.delete(e.pointerId)
  const tap = (f: () => void) => () => {
    if (!moved.current) f()
  }

  // What is lit: a cluster, or a wallet's whole cluster (its own lines strongest).
  const lit = hover ?? sel
  const dim = !lit && some ? some : null
  const litCluster = !lit ? null : lit.kind === 'cluster' ? lit.index : (g.clusterOf.get(lit.id) ?? null)
  const litWallet = lit?.kind === 'wallet' ? lit.id : null
  const nodeLit = (id: string) => (dim ? dim.has(id) : !lit) || id === litWallet || (litCluster != null && g.clusterOf.get(id) === litCluster)

  const order = useMemo(() => [...g.clusters.flatMap((c) => c.members), ...g.nodes.filter((n) => !n.hub && !g.clusterOf.has(n.id)).map((n) => n.id)], [g])
  const [kbd, setKbd] = useState<number | null>(null)
  const go = (i: number | null) => {
    setKbd(i)
    onHover(i == null || !order[i] ? null : { kind: 'wallet', id: order[i] })
  }
  const onKey = (e: KeyboardEvent) => {
    if (e.target !== e.currentTarget) return
    const a = keyAct(e.key, kbd, order.length)
    if (!a) {
      if (e.key === 'Escape' && sel) onSel(null)
      return
    }
    e.preventDefault()
    if (a.act === 'pick') onSel({ kind: 'wallet', id: order[a.at] })
    else go(a.act === 'move' ? a.to : null)
  }
  const tipAt = hover?.kind === 'wallet' ? at.get(hover.id) : undefined
  const tipBody = hover?.kind === 'wallet' && tipAt ? tip(hover.id) : null
  const button = 'flex h-9 w-9 items-center justify-center text-base leading-none hover:bg-surface disabled:opacity-40'
  return (
    <div ref={box} className="relative min-w-0 select-none" data-testid={testId} data-view={view} data-zoom={v.k.toFixed(2)}>
      <style>{CSS}</style>
      <svg
        ref={svg}
        width={W}
        height={H}
        role="group"
        aria-roledescription="map"
        aria-label={`${label} Use the arrow keys to move between wallets and Enter to open one.`}
        tabIndex={0}
        onKeyDown={onKey}
        onBlur={() => kbd != null && go(null)}
        onPointerDown={down}
        onPointerMove={move}
        onPointerUp={up}
        onPointerCancel={up}
        onPointerLeave={(e) => {
          if (e.pointerType === 'mouse') up(e)
          onHover(null)
        }}
        onClick={(e) => {
          if (e.target === e.currentTarget && !moved.current) onSel(null)
        }}
        className="block max-w-full cursor-grab overflow-hidden rounded-[4px] outline-none focus-visible:outline-2 focus-visible:outline-offset-2 focus-visible:outline-[var(--p-accent)] active:cursor-grabbing"
        style={{ touchAction: v.k > 1 ? 'none' : 'pan-y' }}
      >
        <g transform={`translate(${W / 2 + v.x} ${H / 2 + v.y}) scale(${k}) translate(${-W / 2} ${-H / 2})`}>
          <g key={`${seed}/${view}`} className="fx-lines" data-part="lines">
            {g.lines.map((l) => {
              const a = at.get(l.from)
              const b = at.get(l.to)
              const s = a && b ? segment(a, b) : null
              if (!s) return null
              const ci = g.clusterOf.get(l.from)
              const near = litWallet ? l.from === litWallet || l.to === litWallet : litCluster != null && ci === litCluster
              const color = clusterColor(ci)
              const w = (WIDTH[l.strength] + (near ? 0.7 : 0)) / k
              const dashed = l.style === 'coord' || l.style === 'unvalidated' || l.style === 'internal'
              const ang = Math.atan2(s.y2 - s.y1, s.x2 - s.x1)
              const tipLen = 7 / Math.sqrt(k)
              const head = (d: number, side: number) => `${(s.x2 - Math.cos(ang) * d + Math.sin(ang) * side).toFixed(1)},${(s.y2 - Math.sin(ang) * d - Math.cos(ang) * side).toFixed(1)}`
              return (
                <g key={l.key} data-line-key={l.key} data-style={l.style} data-arrow={l.arrow ? 'yes' : undefined} aria-hidden="true" className="cursor-pointer" opacity={dim ? (dim.has(l.from) && dim.has(l.to) ? 1 : 0.08) : !lit ? 0.6 : near ? 1 : litCluster === ci ? 0.35 : 0.08} onClick={tap(() => onLine(l))}>
                  <line {...s} stroke="transparent" strokeWidth={12 / k} />
                  <line {...s} stroke={color} strokeWidth={w} strokeDasharray={dashed ? `${5 / k} ${3.5 / k}` : undefined} strokeLinecap={dashed ? 'butt' : 'round'} />
                  {l.arrow && <polygon points={`${head(0, 0)} ${head(tipLen, tipLen * 0.42)} ${head(tipLen, -tipLen * 0.42)}`} fill={color} />}
                </g>
              )
            })}
          </g>
          <g data-part="nodes">
            {g.nodes.map((n) => {
              const p = at.get(n.id)
              if (!p) return null
              const ci = g.clusterOf.get(n.id)
              const chosen = sel?.kind === 'wallet' && sel.id === n.id
              const color = clusterColor(ci)
              return (
                <g
                  key={n.id}
                  className="fx-node cursor-pointer"
                  data-node={n.id}
                  data-cluster={ci}
                  data-hub={n.hub ?? undefined}
                  data-lit={(lit || dim) && nodeLit(n.id) ? 'yes' : undefined}
                  data-active={litWallet === n.id ? 'true' : undefined}
                  aria-hidden="true"
                  opacity={nodeLit(n.id) ? 1 : 0.16}
                  style={{ transform: `translate(${p.x.toFixed(2)}px,${p.y.toFixed(2)}px)` }}
                  onPointerEnter={(e) => e.pointerType === 'mouse' && !fingers.current.size && onHover({ kind: 'wallet', id: n.id })}
                  onPointerLeave={(e) => e.pointerType === 'mouse' && onHover(null)}
                  onClick={tap(() => onSel(chosen ? null : { kind: 'wallet', id: n.id }))}
                >
                  <circle r={Math.max(p.r, 11 / k)} fill="transparent" />
                  <circle r={p.r} fill={n.hub ? 'var(--c-surface)' : color} stroke={n.hub ? color : 'var(--c-surface)'} strokeWidth={(n.hub ? 2.4 : 1) / k} />
                  {n.hub && <circle r={p.r * 0.36} fill={color} />}
                  {mark === n.id && <circle r={Math.max(1.8, p.r * 0.28)} fill="var(--c-surface)" />}
                  {(chosen || litWallet === n.id) && <circle r={p.r + 3 / k} fill="none" stroke="var(--p-ink)" strokeWidth={2 / k} />}
                </g>
              )
            })}
          </g>
        </g>
        <g data-part="labels" aria-hidden="true" pointerEvents="none">
          {(g.clusters.length > 1 ? g.clusters.slice(0, 8) : []).map((c) => {
            const ps = [...c.members, ...c.hubs].flatMap((w) => at.get(w) ?? [])
            if (!ps.length || dim || (lit && litCluster !== c.index)) return null
            const t = ps.reduce((a, b) => (b.y - b.r < a.y - a.r ? b : a))
            return (
              <text key={c.id} className="fx-lines" x={sx(t.x)} y={sy(t.y - t.r) - 5} textAnchor="middle" fontSize="12" fontWeight="600" fill="var(--c-text)" stroke="var(--c-surface)" strokeWidth="3.5" paintOrder="stroke" strokeLinejoin="round">
                {c.index + 1}
              </text>
            )
          })}
        </g>
      </svg>
      <div className={`flex overflow-hidden rounded-[4px] border border-line bg-card ${W < 560 ? 'mt-2 ml-auto w-fit flex-row-reverse' : 'absolute right-2 bottom-2 flex-col'}`} role="group" aria-label="Zoom">
        <button type="button" className={button} aria-label="Zoom in" onClick={() => zoom(1.5)}>
          +
        </button>
        <button type="button" className={button} aria-label="Zoom out" disabled={v.k <= 1} onClick={() => zoom(1 / 1.5)}>
          −
        </button>
        {(v.k !== 1 || v.x !== 0 || v.y !== 0) && (
          <button type="button" className={`${button} text-[10px]`} aria-label="Show the whole map" onClick={() => setV(HOME)}>
            Fit
          </button>
        )}
      </div>
      {tipAt && tipBody && <Tooltip x={sx(tipAt.x)} y={sy(tipAt.y)} width={W} title={tipBody.title} rows={tipBody.rows} />}
      <Said>{kbd != null && tipBody ? `${tipBody.title}: ${tipBody.rows.map((r) => `${r.label} ${r.value}`).join(', ')}` : ''}</Said>
    </div>
  )
}

/** The map's key: only what this view draws. */
export function MapKey({ g, view, sized = true, size = 'SOL put in' }: { g: MapGraph; view: 'money' | 'together'; sized?: boolean; size?: string }) {
  const hubs = g.nodes.some((n) => n.hub)
  const lone = g.nodes.some((n) => !n.hub && !g.clusterOf.has(n.id))
  const arrows = g.lines.some((l) => l.arrow)
  const item = 'inline-flex items-center gap-1.5'
  return (
    <p className="flex flex-wrap items-center gap-x-4 gap-y-1 text-xs text-muted" data-testid="map-key">
      {g.clusters.length > 1 && (
      <span className={item}>
        <svg width="26" height="12" aria-hidden="true">
          <circle cx="6" cy="6" r="5" fill="var(--fx-k1)" />
          <circle cx="19" cy="6" r="5" fill="var(--fx-k2)" />
        </svg>
        A colour is a cluster
      </span>
      )}
      {lone && (
      <span className={item}>
        <svg width="12" height="12" aria-hidden="true">
          <circle cx="6" cy="6" r="4.5" fill="var(--fx-lone)" stroke="var(--c-axis)" strokeWidth="0.75" />
        </svg>
        Not linked
      </span>
      )}
      {view === 'money' && arrows && (
        <span className={item}>
          <svg width="24" height="10" aria-hidden="true">
            <path d="M1 5h16" stroke="var(--c-text-2)" strokeWidth="1.6" />
            <path d="M23 5l-7-3.4v6.8z" fill="var(--c-text-2)" />
          </svg>
          Money or coins went this way
        </span>
      )}
      {hubs && (
        <span className={item}>
          <svg width="14" height="14" aria-hidden="true">
            <circle cx="7" cy="7" r="5" fill="none" stroke="var(--c-text-2)" strokeWidth="2" />
            <circle cx="7" cy="7" r="1.8" fill="var(--c-text-2)" />
          </svg>
          A wallet in between
        </span>
      )}
      {view === 'together' && (
        <span className={item}>
          <svg width="24" height="6" aria-hidden="true">
            <path d="M1 3h22" stroke="var(--c-text-2)" strokeWidth="1.6" strokeDasharray="5 3.5" />
          </svg>
          Traded alike
        </span>
      )}
      {sized && <span>Size: {size}</span>}
    </p>
  )
}


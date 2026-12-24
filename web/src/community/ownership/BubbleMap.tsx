// The ownership map's bubble map (shared by the Ownership map panel and Ask's
// `bubbles` chart): one bubble per large holder, its area its share of the
// supply, coloured by the entity it belongs to in the view shown (three
// entities at most; everyone else "Other"), the links between holders as
// hairlines (certain ones stronger), placed without overlapping by
// `layout` (deterministic). Hover or focus a bubble for its wallet
// (shortened), share and entity; tap or press Enter on a link for why it's
// there (its type, its words and the transaction that proves it). The
// legend sits above it; the table view is the panel's (or the chart's).
// "Certain links only" (strict) draws only certain links, as its entities
// are joined by them. Wallet Forensics passes `drawLink` to draw the lines in
// its own vocabulary (a paper trail solid, moving together dashed).
import { useMemo, useState, type KeyboardEvent, type ReactNode } from 'react'
import { Legend, Said, Tooltip } from '../ask/charts/common'
import { useWidth, type TipRow } from '../ask/charts/hooks'
import { colorOf, colouredEntities, entityPct, layout, legendOf, linkLine, mapSummary, pairsOf, pctWords, segment, type MapData, type MapLink, type Pair, type View } from './ownership'

/** Draws one pair's visible line (the hit area is the map's own). */
export type DrawLink = (p: Pair, seg: { x1: number; y1: number; x2: number; y2: number }, on: boolean) => ReactNode

const WIDTH = 640
const HEIGHT = 380

function onKeys(e: KeyboardEvent, act: () => void) {
  if (e.key === 'Enter' || e.key === ' ') {
    e.preventDefault()
    act()
  }
}

export function BubbleMap({ data, view, testId = 'bubble-map', drawLink }: { data: MapData; view: View; testId?: string; drawLink?: DrawLink }) {
  const [box, measured] = useWidth<HTMLDivElement>()
  const { placed, w, h } = useMemo(() => layout(data, view, WIDTH, HEIGHT), [data, view])
  const coloured = useMemo(() => colouredEntities(data, view), [data, view])
  const at = useMemo(() => new Map(placed.map((p) => [p.id, p])), [placed])
  const byId = useMemo(() => new Map(data.nodes.map((n) => [n.id, n])), [data])
  const [tip, setTip] = useState<{ x: number; y: number; title: string; rows: TipRow[] } | null>(null)
  const [picked, setPicked] = useState<{ view: View; i: number } | null>(null)
  const [said, setSaid] = useState('')
  const width = measured || WIDTH
  const scale = w > 0 ? Math.min(1, width / w) : 1
  // The largest wallet of each coloured entity carries its id (inside, when it fits).
  const labelled = useMemo(() => {
    const out = new Map<string, string>()
    for (const id of coloured) {
      const best = data.nodes.filter((n) => n[view] === id).sort((a, b) => b.pct - a.pct)[0]
      const p = best && at.get(best.id)
      if (p && p.r >= 13) out.set(best.id, id)
    }
    return out
  }, [coloured, data, view, at])
  const legend = legendOf(data, view)
  // "Certain links only" draws only certain links, as its entities join by them.
  const pairs = useMemo(() => pairsOf(data, view), [data, view])
  // A link tapped in one view isn't one of the other's (their pairs differ).
  const on = picked?.view === view ? picked.i : null
  const links = on != null ? (pairs[on]?.links ?? null) : null
  const show = (id: string) => {
    const n = byId.get(id)
    const p = at.get(id)
    if (!n || !p) return
    const ent = n[view] ? data.entities[view].find((e) => e.id === n[view]) : null
    const rows: TipRow[] = [{ label: 'Share of the supply', value: pctWords(n.pct), shape: 'none' }]
    if (ent && ent.size > 1) rows.push({ label: `${ent.id}: ${ent.size} linked wallets`, value: entityPct(ent), color: colorOf(n, view, coloured), shape: 'line' })
    else rows.push({ label: 'Linked to', value: 'none of the largest', shape: 'none' })
    if (n.creator) rows.push({ label: 'The coin’s creator', value: 'yes', shape: 'none' })
    setTip({ x: p.x * scale, y: p.y * scale, title: n.label, rows })
    setSaid(`${n.label} holds ${pctWords(n.pct)}${ent && ent.size > 1 ? `, in ${ent.id} with ${ent.size - 1} other wallets` : ''}.`)
  }
  const pick = (i: number) => {
    setPicked(i === on ? null : { view, i })
    const p = pairs[i]
    if (p) setSaid(p.links.map((l) => `${linkLine(l).title}: ${l.words}`).join('. '))
  }
  return (
    <div className="flex min-w-0 flex-col gap-2" data-testid={testId} data-view={view}>
      <Legend items={legend.map((x) => ({ ...x, shape: 'rect' as const }))} />
      <div ref={box} className="relative w-full" onPointerLeave={() => setTip(null)}>
        <svg
          viewBox={`0 0 ${w.toFixed(1)} ${h.toFixed(1)}`}
          width="100%"
          style={{ maxHeight: 420 }}
          role="img"
          aria-label={mapSummary(data, view)}
          className="block overflow-visible"
        >
          <g data-part="bubbles">
            {placed.map((p) => {
              const n = byId.get(p.id)!
              const fill = colorOf(n, view, coloured)
              return (
                <g
                  key={p.id}
                  tabIndex={0}
                  role="img"
                  aria-label={`${n.label}, ${pctWords(n.pct)}${n[view] ? `, ${n[view]}` : ''}`}
                  data-node={p.id}
                  data-entity={n[view] ?? ''}
                  className="outline-none"
                  onPointerEnter={() => show(p.id)}
                  onFocus={() => show(p.id)}
                  onBlur={() => setTip(null)}
                >
                  <circle cx={p.x} cy={p.y} r={Math.max(p.r + 4, 12)} fill="transparent" />
                  <circle cx={p.x} cy={p.y} r={p.r} fill={fill} stroke="var(--c-surface)" strokeWidth={2} />
                  {n.creator && <circle cx={p.x} cy={p.y} r={Math.max(2, p.r * 0.28)} fill="var(--c-surface)" aria-hidden="true" />}
                  {labelled.has(p.id) && (
                    <text x={p.x} y={p.y} dy="0.35em" textAnchor="middle" fontSize={11} fontWeight={600} fill="#ffffff" aria-hidden="true">
                      {labelled.get(p.id)}
                    </text>
                  )}
                </g>
              )
            })}
          </g>
          <g data-part="links">
            {pairs.map((pr, i) => {
              const a = at.get(pr.a)
              const b = at.get(pr.b)
              const seg = a && b ? segment(a, b) : null
              if (!seg) return null
              const isOn = i === on
              const words = pr.links.map((l) => `${linkLine(l).title}: ${l.words}`).join('. ')
              return (
                <g
                  key={`${pr.a}-${pr.b}`}
                  role="button"
                  tabIndex={0}
                  aria-label={words}
                  aria-pressed={isOn}
                  data-link={pr.links.map((l) => l.type).join(' ')}
                  data-strength={pr.strength}
                  className="cursor-pointer outline-none [&:focus-visible>line:last-child]:stroke-[var(--c-text)]"
                  onClick={() => pick(i)}
                  onKeyDown={(e) => onKeys(e, () => pick(i))}
                >
                  <line {...seg} stroke="transparent" strokeWidth={18} />
                  {drawLink ? (
                    drawLink(pr, seg, isOn)
                  ) : (
                    <line
                      {...seg}
                      stroke={isOn ? 'var(--c-text)' : 'var(--c-text-2)'}
                      strokeOpacity={isOn ? 1 : pr.strength === 'certain' ? 0.85 : 0.4}
                      strokeWidth={isOn ? 2.5 : pr.strength === 'certain' ? 1.5 : 1}
                      strokeLinecap="round"
                    />
                  )}
                </g>
              )
            })}
          </g>
        </svg>
        {tip && <Tooltip x={tip.x} y={tip.y} width={width} title={tip.title} rows={tip.rows} />}
        <Said>{said}</Said>
      </div>
      <LinkWhy links={links} onClose={() => setPicked(null)} />
      <p className="text-xs text-muted">
        Bubbles are the largest holders, sized by their share; colour is the entity they belong to. A dot inside marks the coin’s creator. Tap a line to see why two holders are linked.
      </p>
    </div>
  )
}

function LinkWhy({ links, onClose }: { links: MapLink[] | null; onClose: () => void }) {
  if (!links?.length) return null
  return (
    <div data-testid="ownership-link-why" className="flex items-start justify-between gap-3 rounded-[3px] border border-line px-3 py-2 text-sm">
      <ul className="flex min-w-0 flex-col gap-2">
        {links.map((x, i) => {
          const l = linkLine(x)
          return (
            <li key={i}>
              <p className="font-medium">{l.title}</p>
              <p className="text-muted">{l.words}</p>
              {l.href && (
                <a href={l.href} target="_blank" rel="noreferrer" className="text-xs">
                  The transaction that shows it
                </a>
              )}
            </li>
          )
        })}
      </ul>
      <button type="button" onClick={onClose} className="text-xs text-muted underline">
        Close
      </button>
    </div>
  )
}

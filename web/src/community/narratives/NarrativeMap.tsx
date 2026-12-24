// The narrative map: one bubble per narrative. Across: how its
// share of the people taking part moved against the window before (a
// quarter … the same … four times; a narrative nobody took part in before
// sits in its own "new" column); up: how many of its coins were alive an
// hour after graduating; size: the people taking part; colour: its big
// narrative (the owner's colour, everywhere the same; a step darker on the
// dark surface). A big narrative is a ring, a cultural one a dot inside its
// colour. Identity is never colour alone: the biggest carry their names,
// the legend's big narratives pick one out (the rest go grey), every bubble
// has a tooltip (hover, keyboard focus: one tab stop, arrows move, Enter
// opens), a click opens the narrative, and the numbers are in a table.
// While the window before can't be compared by people (the movement's
// `compare`), across is each narrative's share of the people on Pump (a log
// scale, its ticks spanning every bubble as drawn: `shareAxis`) and the axis
// says how its share moved waits for a whole window before read live.
import { useMemo, useState, type KeyboardEvent } from 'react'
import { Attribution } from '../../components/ui'
import { Said, Tooltip } from '../ask/charts/common'
import { useDark, useMarks, useWidth } from '../ask/charts/hooks'
import { STAGE_WORDS, num } from './narratives'
import { tagHref, type TagRef } from './tags'
import { LASTED_MIN, WAITING, X_MAX, X_MIN, X_NEW, X_TICKS, lastedOf, liveWords, mapPoints, markColor, momentumWords, pctWords, shareAxis, type Movement, type Point } from './viz'

const M = { top: 14, right: 12, bottom: 40, left: 40 }
const LABELLED = 5

export function NarrativeMap({ m }: { m: Movement }) {
  const [ref, width] = useWidth<HTMLDivElement>()
  const dark = useDark()
  const [pick, setPick] = useState<string | null>(null)
  const [peek, setPeek] = useState<string | null>(null)
  const picked = peek ?? pick
  const narrow = width < 640
  const height = narrow ? 340 : 400
  const { points, left_out } = useMemo(() => mapPoints(m, narrow ? 26 : 36, narrow ? 4 : 5), [m, narrow])
  const marks = useMarks(points.length)
  const active = marks.active != null ? points[marks.active] : null
  const pw = Math.max(0, width - M.left - M.right)
  const ph = height - M.top - M.bottom
  // Across by share while the window before waits: the share ticks that span the points as drawn (log10 of the
  // percent; the fallback share and the 0.1% floor included, so no bubble sits off the plot).
  const waiting = !m.compare.people
  const axis = useMemo(() => shareAxis(points), [points])
  const sTicks = axis.ticks
  const [x0, x1] = waiting ? [axis.x0, axis.x1] : [X_MIN - 0.35, X_NEW + 0.45]
  const xs = (x: number) => M.left + ((x - x0) / (x1 - x0)) * pw
  const ys = (y: number) => M.top + (1 - y / 100) * ph
  const newEdge = xs((X_MAX + X_NEW) / 2 - 0.05)
  const pump = lastedOf(m.pump)
  const bigs: TagRef[] = useMemo(() => {
    const seen = new Map<string, TagRef>()
    for (const p of points) {
      const b = p.m.kind === 'big' ? p.m.tag : (m.narratives.find((n) => n.tag.slug === p.m.tag.parent)?.tag ?? null)
      if (b && !seen.has(b.slug)) seen.set(b.slug, b)
    }
    return [...seen.values()]
  }, [points, m])
  const bigOf = (p: Point) => (p.m.kind === 'big' ? p.m.tag.slug : p.m.tag.parent)
  const colour = (p: Point) => markColor(p.m.tag.color, dark)
  const dimmed = (p: Point) => picked != null && bigOf(p) !== picked
  // Names beside the biggest bubbles, where they don't run into one already placed.
  const labels = (() => {
    const placed: { x: number; y: number; w: number }[] = []
    const out: { p: Point; x: number; y: number; anchor: 'start' | 'end' }[] = []
    for (const p of [...points].sort((a, b) => b.m.people - a.m.people).slice(0, LABELLED)) {
      const w = p.m.tag.label.length * 6.4
      const cx = xs(p.x)
      const cy = ys(p.y)
      // A side is free when it stays in the plot and runs into no other name and no other bubble.
      const free = (x0: number) =>
        x0 >= M.left &&
        x0 + w <= M.left + pw &&
        !placed.some((b) => Math.abs(b.y - cy) < 13 && x0 < b.x + b.w && b.x < x0 + w) &&
        !points.some((o) => {
          if (o === p) return false
          const ox = xs(o.x)
          const oy = ys(o.y)
          const nx = Math.max(x0, Math.min(ox, x0 + w))
          const ny = Math.max(cy - 7, Math.min(oy, cy + 7))
          return (ox - nx) ** 2 + (oy - ny) ** 2 < (o.r + 2) ** 2
        })
      const right = cx + p.r + 4
      const left = cx - p.r - 4 - w
      const side = free(right) ? 'start' : free(left) ? 'end' : null
      if (!side) continue
      const x0 = side === 'start' ? right : left
      placed.push({ x: x0, y: cy, w })
      out.push({ p, x: side === 'start' ? right : cx - p.r - 4, y: cy + 4, anchor: side })
    }
    return out
  })()
  const open = (p: Point) => {
    location.hash = tagHref(p.m.tag.slug)
  }
  const onKey = (e: KeyboardEvent) => {
    if (e.key === 'Enter' && active) {
      e.preventDefault()
      open(active)
      return
    }
    marks.keys.onKeyDown(e)
  }
  const before = m.days === 1 ? 'the 24 hours before' : `the ${m.days} days before`
  const moveSaid = (p: Point) => (waiting ? `${pctWords(p.m.share.people)} of the people on Pump` : p.m.new ? 'new this window' : `share ${momentumWords(p.m.momentum.people, false)}`)
  const said = (p: Point) => `${p.m.tag.label}: ${num(p.m.people)} people, ${moveSaid(p)}, ${pctWords(lastedOf(p.m))} alive at 1 hour${p.m.stage ? `, ${STAGE_WORDS[p.m.stage].toLowerCase()}` : ''}`
  return (
    <section data-testid="narrative-map" aria-label="Narrative map" className="flex flex-col gap-3 rounded-[4px] border border-line bg-card p-4 sm:p-5">
      <div>
        <h2 className="text-base font-medium">Narrative map</h2>
        <p className="mt-0.5 max-w-[72ch] text-sm text-muted">
          {waiting
            ? `Across: a narrative’s share of the people taking part (how that share moved against ${before} shows here once ${liveWords(m.days, m.compare.peopleBy)}). `
            : `Across: how a narrative’s share of the people taking part moved against ${before}. `}
          Up: how many of its coins were alive an hour after graduating. Size: the people taking part. History, not a forecast.
        </p>
        {waiting && (
          <p data-testid="map-waiting" className="mt-1 max-w-[72ch] text-xs text-muted">
            How each share moved waits for {before}: {m.compare.words ?? 'they aren’t read yet.'}
          </p>
        )}
      </div>
      {bigs.length > 1 && (
        <div className="flex flex-wrap items-center gap-1.5" role="group" aria-label="Pick out a big narrative" data-testid="map-legend">
          {bigs.map((b) => (
            <button
              key={b.slug}
              type="button"
              aria-pressed={pick === b.slug}
              onClick={() => setPick(pick === b.slug ? null : b.slug)}
              onPointerEnter={(e) => e.pointerType === 'mouse' && setPeek(b.slug)}
              onPointerLeave={() => setPeek(null)}
              className={`inline-flex cursor-pointer items-center gap-1.5 rounded-full border px-2 py-0.5 text-xs ${picked === b.slug ? 'border-ink' : 'border-line'}`}
            >
              <span aria-hidden="true" className="inline-block size-2 rounded-full" style={{ background: markColor(b.color, dark) }} />
              {b.label}
            </button>
          ))}
          <span className="text-xs text-muted">
            Ring: a big narrative · dot: a cultural narrative in it{pump != null ? ` · the level line: Pump overall, ${Math.round(pump)}% alive at 1 hour` : ''}
          </span>
        </div>
      )}
      <div ref={ref} className="relative w-full" style={{ height }}>
        {width > 0 && points.length > 0 && (
          <svg
            width={width}
            height={height}
            role="img"
            aria-label={`Narrative map${waiting ? ', across by share of people while how it moved waits' : ''}: ${points.map((p) => `${p.m.tag.label} ${waiting ? pctWords(p.m.share.people) : p.m.new ? 'new' : momentumWords(p.m.momentum.people, false)}, ${pctWords(lastedOf(p.m))} alive`).join('; ')}`}
            className="block outline-none focus-visible:outline-2 focus-visible:outline-offset-2"
            {...marks.keys}
            onKeyDown={onKey}
            onPointerLeave={() => marks.set(null)}
          >
            {/* Grid: hairlines; the "same" line and Pump overall's survival a step stronger. */}
            {[0, 25, 50, 75, 100].map((v) => (
              <g key={`y${v}`}>
                <line x1={M.left} x2={M.left + pw} y1={ys(v)} y2={ys(v)} stroke="var(--c-grid)" strokeWidth={1} />
                <text x={M.left - 6} y={ys(v) + 3.5} fontSize={10} textAnchor="end" fill="var(--c-text-2)" className="num">
                  {v}%
                </text>
              </g>
            ))}
            {waiting
              ? sTicks.map(([v, words], i) => (
                  <g key={`s${v}`} data-share-tick={v}>
                    <line x1={xs(Math.log10(v))} x2={xs(Math.log10(v))} y1={M.top} y2={M.top + ph} stroke="var(--c-grid)" strokeWidth={1} />
                    {(!narrow || i % 2 === 0 || i === sTicks.length - 1) && (
                      <text x={xs(Math.log10(v))} y={M.top + ph + 14} fontSize={10} textAnchor="middle" fill="var(--c-text-2)">
                        {words}
                      </text>
                    )}
                  </g>
                ))
              : X_TICKS.map(([v, words]) => (
                  <g key={`x${v}`}>
                    <line x1={xs(v)} x2={xs(v)} y1={M.top} y2={M.top + ph} stroke={v === 0 ? 'var(--c-axis)' : 'var(--c-grid)'} strokeWidth={1} />
                    {(!narrow || v % 2 === 0) && (
                      <text x={xs(v)} y={M.top + ph + 14} fontSize={10} textAnchor="middle" fill="var(--c-text-2)">
                        {words}
                      </text>
                    )}
                  </g>
                ))}
            {!waiting && (
              <>
                <line x1={newEdge} x2={newEdge} y1={M.top} y2={M.top + ph} stroke="var(--c-axis)" strokeWidth={1} />
                <text x={xs(X_NEW)} y={M.top + ph + 14} fontSize={10} textAnchor="middle" fill="var(--c-text-2)">
                  new
                </text>
              </>
            )}
            <text data-testid="map-x-title" x={M.left + pw / 2} y={height - 6} fontSize={10} textAnchor="middle" fill="var(--c-text-2)">
              {waiting ? (narrow ? 'share of people → (its move waits)' : `share of the people on Pump → (how it moved waits for ${before})`) : `share of people against ${before} →`}
            </text>
            {pump != null && <line data-testid="map-pump-line" x1={M.left} x2={waiting ? M.left + pw : newEdge} y1={ys(pump)} y2={ys(pump)} stroke="var(--c-axis)" strokeWidth={1} />}
            {points.map((p, i) => {
              const c = colour(p)
              const cx = xs(p.x)
              const cy = ys(p.y)
              const big = p.m.kind === 'big'
              const on = i === marks.active
              return (
                <g key={p.m.tag.slug} data-bubble={p.m.tag.slug} data-kind={p.m.kind} opacity={dimmed(p) ? 0.15 : 1} className="cursor-pointer" onPointerMove={() => marks.set(i)} onClick={() => open(p)}>
                  {/* The hit area: at least 24 px across. */}
                  <circle cx={cx} cy={cy} r={Math.max(p.r + 2, 12)} fill="transparent" />
                  {big ? (
                    <circle cx={cx} cy={cy} r={p.r} fill={c} fillOpacity={0.14} stroke={c} strokeWidth={on ? 3 : 2} />
                  ) : (
                    <circle cx={cx} cy={cy} r={p.r} fill={c} stroke="var(--c-surface)" strokeWidth={2} />
                  )}
                  {on && <circle cx={cx} cy={cy} r={p.r + 4} fill="none" stroke="var(--color-ink)" strokeWidth={1.5} />}
                </g>
              )
            })}
            {labels.map((l) => (
              <text key={`l-${l.p.m.tag.slug}`} x={l.x} y={l.y} fontSize={11} fontWeight={600} textAnchor={l.anchor} fill="var(--color-ink)" opacity={dimmed(l.p) ? 0.15 : 1} pointerEvents="none">
                {l.p.m.tag.label}
              </text>
            ))}
          </svg>
        )}
        {width > 0 && points.length === 0 && <p className="py-6 text-sm text-muted">No narrative has enough coins looked at an hour after graduating to place yet.</p>}
        {active && (
          <Tooltip
            x={xs(active.x)}
            y={ys(active.y)}
            width={width}
            title={active.m.tag.label}
            rows={[
              { label: 'People taking part', value: num(active.m.people) },
              waiting ? { label: 'Share of Pump', value: pctWords(active.m.share.people) } : { label: 'Share moved', value: active.m.new ? 'new' : momentumWords(active.m.momentum.people, false) },
              { label: 'Alive at 1 hour', value: `${pctWords(lastedOf(active.m))} (${num(active.m.alive_1h)} of ${num(active.m.known_1h)})` },
              ...(active.m.stage ? [{ label: 'Stage', value: STAGE_WORDS[active.m.stage] }] : []),
            ]}
          />
        )}
        {active && <Said>{said(active)}</Said>}
      </div>
      {left_out.length > 0 && (
        <p className="text-xs text-muted" data-testid="map-left-out">
          Not on the map: {left_out.map((n) => n.tag.label).join(', ')} (fewer than {LASTED_MIN} of {left_out.length === 1 ? 'its' : 'their'} coins looked at an hour after graduating). They’re in the table.
        </p>
      )}
      <details className="text-xs">
        <summary className="cursor-pointer text-muted">The numbers</summary>
        <div className="scroll-x mt-1 overflow-x-auto">
          <table className="w-full min-w-[30rem]">
            <thead className="text-left text-muted">
              <tr>
                <th className="py-0.5 pr-3 font-normal">Narrative</th>
                <th className="py-0.5 pr-3 text-right font-normal">People</th>
                <th className="py-0.5 pr-3 text-right font-normal">Share moved</th>
                <th className="py-0.5 pr-3 text-right font-normal">Alive at 1 h</th>
                <th className="py-0.5 font-normal">Stage</th>
              </tr>
            </thead>
            <tbody className="num">
              {m.narratives
                .filter((n) => n.people > 0)
                .map((n) => (
                  <tr key={n.tag.slug} className="border-t border-line">
                    <td className="py-0.5 pr-3">
                      <a href={tagHref(n.tag.slug)}>{n.tag.label}</a>
                    </td>
                    <td className="py-0.5 pr-3 text-right">{num(n.people)}</td>
                    <td className="py-0.5 pr-3 text-right">{waiting ? WAITING : momentumWords(n.momentum.people, n.new)}</td>
                    <td className="py-0.5 pr-3 text-right">{n.known_1h ? `${num(n.alive_1h)} of ${num(n.known_1h)}` : '–'}</td>
                    <td className="py-0.5">{n.stage ? STAGE_WORDS[n.stage] : '–'}</td>
                  </tr>
                ))}
            </tbody>
          </table>
        </div>
      </details>
      <Attribution sources={['solana']} />
    </section>
  )
}

// What the brain saw, pinned to a coin's chart: the markers on the time axis
// (one neutral icon per kind of event, never an arrow; events that would
// overlap share one mark with a count), the guide line at the moment in
// focus, and the "what happened" timeline with its filter by kind. Hovering,
// focusing or tapping a marker lights its entries, and the reverse; every
// entry links to its evidence. Used by the coin chart (CoinChart.tsx) and by
// Ask's price charts (AskChart.tsx). Logic in chart.ts.
import { useEffect, useRef, type ReactNode } from 'react'
import type { MarkerState } from './useMarkers'
import { placeOf, type Geom } from '../ask/chartFormat'
import { evidenceOf, groupLabel, groupMarkers, iconOf, whenWords, type Icon, type KindInfo, type Marker } from './chart'

const PATHS: Record<Icon, ReactNode> = {
  cap: (
    <>
      <path d="M1.5 6.5L8 3.5l6.5 3L8 9.5z" />
      <path d="M4.5 8.2v2.6c1 .9 2.2 1.4 3.5 1.4s2.5-.5 3.5-1.4V8.2" />
    </>
  ),
  'check-pass': (
    <>
      <circle cx="8" cy="8" r="5.8" />
      <path d="M5.4 8.2l1.8 1.8 3.4-3.7" />
    </>
  ),
  'check-fail': (
    <>
      <circle cx="8" cy="8" r="5.8" />
      <path d="M6 6l4 4m0-4l-4 4" />
    </>
  ),
  eye: (
    <>
      <path d="M1.5 8s2.4-4.3 6.5-4.3S14.5 8 14.5 8s-2.4 4.3-6.5 4.3S1.5 8 1.5 8z" />
      <circle cx="8" cy="8" r="1.9" />
    </>
  ),
  'pool-in': (
    <>
      <path d="M8 1.8c2.3 3 4.2 5.2 4.2 7.4a4.2 4.2 0 0 1-8.4 0c0-2.2 1.9-4.4 4.2-7.4z" />
      <path d="M6.2 9.4h3.6M8 7.6v3.6" />
    </>
  ),
  'pool-out': (
    <>
      <path d="M8 1.8c2.3 3 4.2 5.2 4.2 7.4a4.2 4.2 0 0 1-8.4 0c0-2.2 1.9-4.4 4.2-7.4z" />
      <path d="M6.2 9.4h3.6" />
    </>
  ),
  'pool-drop': (
    <>
      <path d="M8 1.8c2.3 3 4.2 5.2 4.2 7.4a4.2 4.2 0 0 1-8.4 0c0-2.2 1.9-4.4 4.2-7.4z" />
      <path d="M8 6.6v2.9M8 11.3v.1" />
    </>
  ),
  bell: (
    <>
      <path d="M4.2 10.8V7.4a3.8 3.8 0 0 1 7.6 0v3.4l1.1 1.4H3.1z" />
      <path d="M6.8 14h2.4" />
    </>
  ),
  quote: <path d="M2.5 3.2h11v7.3H7.6l-3 2.4v-2.4H2.5z" />,
  sprout: (
    <>
      <path d="M8 14V8.2" />
      <path d="M8 8.2C8 5.7 6.2 4 3.4 4c0 2.6 1.9 4.2 4.6 4.2z" />
      <path d="M8 9.6c0-2.1 1.6-3.6 4.6-3.6 0 2.3-1.8 3.6-4.6 3.6z" />
    </>
  ),
  seal: (
    <>
      <rect x="3.4" y="7.2" width="9.2" height="6.4" rx="1.2" />
      <path d="M5.4 7.2V5.3a2.6 2.6 0 0 1 5.2 0v1.9" />
    </>
  ),
  'seal-open': (
    <>
      <rect x="3.4" y="7.2" width="9.2" height="6.4" rx="1.2" />
      <path d="M5.4 7.2V5.3a2.6 2.6 0 0 1 5.1-.7" />
    </>
  ),
  dot: <circle cx="8" cy="8" r="2.6" fill="currentColor" />,
}

/** A marker's icon (neutral: an event's shape, in the chart's ink). */
export function MarkerIcon({ icon, className = 'h-3.5 w-3.5' }: { icon: Icon; className?: string }) {
  return (
    <svg viewBox="0 0 16 16" className={`shrink-0 ${className}`} fill="none" stroke="currentColor" strokeWidth="1.5" strokeLinecap="round" strokeLinejoin="round" aria-hidden="true" data-icon={icon}>
      {PATHS[icon]}
    </svg>
  )
}

/** The markers along the time axis: one button per group, its icon (and a count when events share it). */
export function MarkerStrip({ markers, geom, active, onHover, onPick }: { markers: Marker[]; geom: Geom; active: ReadonlySet<string>; onHover: (ids: string[] | null) => void; onPick: (ids: string[]) => void }) {
  const groups = groupMarkers(markers, (ms) => placeOf(geom, ms))
  return (
    <div data-testid="chart-markers" className="absolute inset-0">
      <div aria-hidden="true" className="absolute top-[14px] h-px" style={{ left: geom.left, width: geom.width, background: 'var(--c-grid)' }} />
      {groups.map((g) => {
        const ids = g.markers.map((m) => m.id)
        const on = ids.some((id) => active.has(id))
        const first = g.markers[0]
        const icon = iconOf(first)
        return (
          <button
            key={ids.join(' ')}
            type="button"
            data-testid="chart-marker"
            data-kind={first.kind}
            data-icon={icon}
            data-ids={ids.join(' ')}
            data-active={on ? 'true' : 'false'}
            aria-label={groupLabel(g)}
            aria-pressed={on}
            title={groupLabel(g)}
            onPointerEnter={(e) => e.pointerType === 'mouse' && onHover(ids)}
            onPointerLeave={(e) => e.pointerType === 'mouse' && onHover(null)}
            // The keyboard's focus lights it as the pointer does; a tap's focus doesn't (a tap picks it instead).
            onFocus={(e) => e.currentTarget.matches(':focus-visible') && onHover(ids)}
            onBlur={() => onHover(null)}
            onClick={() => onPick(ids)}
            className="absolute top-[3px] flex h-[23px] w-[23px] -translate-x-1/2 cursor-pointer items-center justify-center rounded-full border"
            style={{
              left: Math.round(g.x),
              color: on ? 'var(--c-surface)' : 'var(--c-text)',
              background: on ? 'var(--c-text)' : 'var(--c-surface)',
              borderColor: on ? 'var(--c-text)' : 'var(--c-axis)',
            }}
          >
            <MarkerIcon icon={icon} />
            {g.markers.length > 1 && (
              <span
                aria-hidden="true"
                className="absolute -top-1.5 -right-2 min-w-[15px] rounded-full px-1 text-center font-mono text-[10px] leading-[15px]"
                style={{ background: 'var(--c-text)', color: 'var(--c-surface)' }}
              >
                {g.markers.length}
              </span>
            )}
          </button>
        )
      })}
    </div>
  )
}



/** Toggles for each kind present (all on to start). */
function KindFilter({ kinds, off, toggle }: { kinds: KindInfo[]; off: ReadonlySet<string>; toggle: (k: string) => void }) {
  if (kinds.length < 2) return null
  return (
    <div role="group" aria-label="Show these kinds of event" className="flex flex-wrap gap-1" data-testid="timeline-filter">
      {kinds.map((k) => {
        const on = !off.has(k.kind)
        return (
          <button
            key={k.kind}
            type="button"
            aria-pressed={on}
            data-kind={k.kind}
            onClick={() => toggle(k.kind)}
            className={`inline-flex items-center gap-1 rounded-full border px-1.5 py-px text-[11px] leading-4 ${on ? 'border-line bg-surface text-ink' : 'border-line/60 text-muted line-through decoration-1'}`}
          >
            <MarkerIcon icon={iconOf({ kind: k.kind, tone: k.kind === 'check' ? 'passed' : k.kind === 'money' ? 'in' : k.kind === 'receipt' ? 'sealed' : null })} className="h-3 w-3" />
            {k.label}
          </button>
        )
      })}
    </div>
  )
}

/** The "what happened" timeline: the filter, then each event (its icon, time, title, words and evidence), oldest
 * first; the one in focus on the chart lit, and the reverse. */
export function Timeline({ s, onCard, title = 'What happened', className = '', listClass = '' }: { s: MarkerState; onCard?: (pool: string) => void; title?: string; className?: string; listClass?: string }) {
  const list = useRef<HTMLOListElement>(null)
  const firstActive = s.list.entries.find((e) => s.active.has(e.id))?.id ?? null
  // The entry lit from the chart comes into view inside the list (never the page).
  useEffect(() => {
    const ol = list.current
    if (!ol || !firstActive) return
    const li = ol.querySelector<HTMLElement>(`[data-id="${CSS.escape(firstActive)}"]`)
    if (!li) return
    const top = li.offsetTop - ol.offsetTop
    if (top < ol.scrollTop || top + li.offsetHeight > ol.scrollTop + ol.clientHeight) ol.scrollTo({ top: Math.max(0, top - 8), behavior: 'smooth' })
  }, [firstActive])
  return (
    <section aria-label={title} data-testid="coin-timeline" className={`flex min-w-0 flex-col gap-2 ${className}`}>
      <h4 className="text-sm font-medium">{title}</h4>
      <KindFilter kinds={s.kinds} off={s.off} toggle={s.toggle} />
      {s.list.entries.length === 0 ? (
        <p className="text-sm text-muted" data-state="empty">
          {s.markers.length === 0 ? 'The brain has no records of this coin to show here yet.' : s.list.outside > 0 ? 'Nothing the brain recorded falls in this range.' : 'Every kind is filtered out.'}
        </p>
      ) : (
        <ol ref={list} className={`flex flex-col gap-1 overflow-auto ${listClass}`}>
          {s.list.entries.map((m) => {
            const on = s.active.has(m.id)
            const links = evidenceOf(m, { card: !!onCard })
            return (
              <li
                key={m.id}
                data-testid="timeline-entry"
                data-id={m.id}
                data-kind={m.kind}
                data-active={on ? 'true' : 'false'}
                onPointerEnter={(e) => e.pointerType === 'mouse' && s.setHover([m.id])}
                onPointerLeave={(e) => e.pointerType === 'mouse' && s.setHover(null)}
                onFocus={(e) => (e.target as Element).matches(':focus-visible') && s.setHover([m.id])}
                onBlur={() => s.setHover(null)}
                className={`flex gap-2.5 rounded-[3px] border p-2 text-sm ${on ? 'border-ink/40 bg-surface' : 'border-transparent'}`}
              >
                <button type="button" onClick={() => s.pick([m.id])} aria-pressed={on} aria-label={`Show on the chart: ${m.title}, ${whenWords(m.at)}`} className="mt-0.5 flex h-6 w-6 shrink-0 cursor-pointer items-center justify-center rounded-full border border-line text-ink">
                  <MarkerIcon icon={iconOf(m)} />
                </button>
                <div className="min-w-0 flex-1">
                  <p className="text-xs text-muted">{whenWords(m.at)}</p>
                  <p className="font-medium">{m.title}</p>
                  {m.words && <p className="text-muted">{m.words}</p>}
                  {links.length > 0 && (
                    <p className="mt-0.5 flex flex-wrap gap-x-3 text-xs">
                      {links.map((l) =>
                        'card' in l ? (
                          <button key={l.text} type="button" data-link="card" className="cursor-pointer text-accent hover:underline" onClick={() => onCard?.(l.card)}>
                            {l.text}
                          </button>
                        ) : (
                          <a key={l.text} data-link={l.text} href={l.href} {...(l.external ? { target: '_blank', rel: 'noreferrer' } : {})}>
                            {l.text}
                          </a>
                        ),
                      )}
                    </p>
                  )}
                </div>
              </li>
            )
          })}
        </ol>
      )}
      {s.list.outside > 0 && !s.all && (
        <button type="button" className="self-start text-xs text-accent hover:underline" onClick={() => s.setAll(true)}>
          {s.list.outside === 1 ? '1 more outside this range: show it' : `${s.list.outside} more outside this range: show them`}
        </button>
      )}
      {s.all && (
        <button type="button" className="self-start text-xs text-accent hover:underline" onClick={() => s.setAll(false)}>
          Only this range
        </button>
      )}
    </section>
  )
}

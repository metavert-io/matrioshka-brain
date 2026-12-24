// Culture vs Pump (`#/narratives/culture`, the Culture vs Pump stream):
// every trend the culture radar sees beside the Pump narrative it links to,
// which came first as the radar saw it and how strong each side is; a
// quadrant of the linked narratives (x: culture heat in source-days, y:
// people taking part on a log scale, one dot each, coloured by big
// narrative: at most three colours that tell apart, the rest "Other"); the
// narratives ranked by culture match (the chart's table view); each source's
// record; the formula in words. Only narratives whose coins had real buyers
// are compared (the brain leaves the rest out: "hot in culture, no Pump coins
// with real buyers yet" reads close to a tip). One filter row above
// everything (window, big narrative); a new read keeps the old one on screen,
// dimmed. Outside titles are drawn as React text; links only to each
// source's own https pages (`signalUrl`). Facts about the past, not advice.
// While no cultural
// narrative can be compared the brain compares big narratives, and the page
// says so in the brain's words, which give the real reason (every cultural
// tag waits for the owner's review, or none had both a linked trend and real
// buyers in these days); with nothing to compare at all, the quadrant's
// frame stays with the reason in it and what the radar saw per source and
// day under it (small multiples, one quiet colour). A first read shows a
// skeleton.
import { useEffect, useMemo, useState, type ReactNode } from 'react'
import { Attribution, Notice, PageHeader } from '../../components/ui'
import { CvpSkeleton, Loading } from '../narratives/Skeleton'
import { cantLoad } from '../../states'
import { buttonShown, openAsk } from '../ask/ask'
import { Spark } from '../ask/AskButton'
import { useAskInfo } from '../ask/useAskInfo'
import { Said, Tooltip } from '../ask/charts/common'
import { useMarks, useWidth } from '../ask/charts/hooks'
import { cut, textWidth } from '../ask/chartFormat'
import { num, signalUrl } from '../narratives/narratives'
import { Chip } from '../narratives/TagChips'
import { tagHref } from '../narratives/tags'
import {
  QUADRANT_WORDS,
  SORT_WORDS,
  activityRows,
  bigsOf,
  dayWords,
  dotColours,
  firstShort,
  heatWords,
  levelParts,
  loadCvp,
  peoplePos,
  quadrantTicks,
  shownBig,
  sorted,
  sourceLabel,
  tickWords,
  trendFirstWords,
  whenWords,
  type Cvp,
  type CvpNarrative,
  type CvpTrend,
  type SortKey,
} from './cvp'

/** The page's address under the narratives. */
export const CULTURE_PAGE = 'culture'

/** The link from the narratives' index. */
export function CvpLink() {
  return (
    <p className="text-sm">
      <a href={`#/narratives/${CULTURE_PAGE}`} data-testid="cvp-link">
        Culture vs Pump: which came first, and which narratives match culture ›
      </a>
    </p>
  )
}

const NOTE =
  'Every trend the culture radar sees, beside the Pump narrative it links to: which came first as the radar saw it, and how strong each side is. Only narratives whose coins had real buyers are compared. Facts about the past, not a forecast and not advice.'

const ASK = 'Which narratives match culture right now?'
const EVERY_MS = 2 * 60_000
const TRENDS_SHOWN = 30

function Toggle({ on, onClick, children, testid }: { on: boolean; onClick: () => void; children: ReactNode; testid?: string }) {
  return (
    <button type="button" aria-pressed={on} data-testid={testid} onClick={onClick} className={`cursor-pointer rounded-full border px-2.5 py-0.5 text-xs ${on ? 'border-ink bg-ink text-bg' : 'border-line text-ink hover:bg-surface'}`}>
      {children}
    </button>
  )
}

/** The page's read for a window: the last answer stays while the next one loads. */
function useCvp(days: number): { data: Cvp | null | undefined; error: string | null; busy: boolean } {
  const [s, setS] = useState<{ days: number; data: Cvp | null | undefined; error: string | null }>({ days, data: undefined, error: null })
  useEffect(() => {
    let live = true
    const read = () =>
      loadCvp(days).then(
        (data) => live && setS({ days, data, error: null }),
        // A failed read of another window says so, never the last window's answer under this one's button.
        (e: Error & { status?: number }) => live && setS((p) => ({ days, data: p.days === days ? p.data : undefined, error: e.status === 404 ? 'off' : e.message })),
      )
    void read()
    const t = setInterval(() => void read(), EVERY_MS)
    return () => {
      live = false
      clearInterval(t)
    }
  }, [days])
  return { data: s.data, error: s.error, busy: s.days !== days }
}

/** `onTag`: the brain says a tag is stored under the page's slug (made before it was reserved): that tag keeps the address. */
export default function CultureVsPump({ onTag }: { onTag?: () => void } = {}) {
  const [days, setDays] = useState(7)
  const [picked, setBig] = useState<string | null>(null)
  const [sort, setSort] = useState<SortKey>('match')
  const [allTrends, setAllTrends] = useState(false)
  const { data, error, busy } = useCvp(days)
  const info = useAskInfo()
  const tagHere = !!data?.cultureTag
  useEffect(() => {
    if (tagHere) onTag?.()
  }, [tagHere, onTag])
  const bigs = useMemo(() => (data ? bigsOf(data.narratives) : []), [data])
  // A filter this window has nothing for is no filter (the window's own "All").
  const big = shownBig(picked, bigs)
  const narratives = useMemo(() => (data ? data.narratives.filter((n) => !big || n.big?.slug === big) : []), [data, big])
  const trends = useMemo(() => (data ? data.trends.filter((t) => !big || t.big?.slug === big) : []), [data, big])
  const back = (
    <a href="#/narratives" className="text-sm">
      ‹ All narratives
    </a>
  )
  return (
    <>
      {back}
      <PageHeader title="Culture vs Pump" note={NOTE}>
        <div className="flex rounded-[3px] border border-line text-xs" role="group" aria-label="Window">
          {[1, 7, 28].map((d) => (
            <button key={d} type="button" aria-pressed={days === d} onClick={() => setDays(d)} className={`px-2.5 py-1 ${days === d ? 'bg-ink text-bg' : 'text-muted hover:text-ink'}`}>
              {d === 1 ? '24 hours' : `${d} days`}
            </button>
          ))}
        </div>
        {buttonShown(info) && (
          <button type="button" data-testid="cvp-ask" onClick={() => openAsk({ question: ASK })} className="inline-flex items-center gap-1.5 rounded-lg border border-line px-3 py-1.5 text-sm hover:bg-card">
            <Spark className="h-3.5 w-3.5" />
            Ask which match culture
          </button>
        )}
      </PageHeader>
      {error === 'off' ? (
        <Notice state="empty">Narratives aren’t on for this brain yet.</Notice>
      ) : error && !data ? (
        <Notice state="error">{cantLoad('Culture vs Pump', error)}</Notice>
      ) : data === undefined ? (
        <Loading words="Setting culture against Pump…" testid="cvp-loading">
          <CvpSkeleton />
        </Loading>
      ) : data === null ? (
        <Notice state="error">{cantLoad('Culture vs Pump', 'the brain answered with something this page can’t read')}</Notice>
      ) : (
        <div data-testid="cvp" data-level={data.level} aria-busy={busy} className={`flex flex-col gap-4 transition-opacity ${busy ? 'opacity-60' : ''}`}>
          {data.level === 'big' && <LevelNote data={data} />}
          {(bigs.length > 1 || big) && (
            <div className="flex flex-wrap items-center gap-1.5" role="group" aria-label="Big narrative" data-testid="cvp-filters">
              <Toggle on={!big} onClick={() => setBig(null)}>
                All
              </Toggle>
              {bigs.map((b) => (
                <Toggle key={b.slug} on={big === b.slug} onClick={() => setBig(big === b.slug ? null : b.slug)}>
                  <span aria-hidden="true" className="mr-1 inline-block size-1.5 rounded-full align-middle" style={{ background: b.color ?? 'currentColor' }} />
                  {b.label}
                </Toggle>
              ))}
            </div>
          )}
          <QuadrantCard data={data} list={narratives} focus={big} />
          <Ranked data={data} list={narratives} sort={sort} setSort={setSort} />
          <TrendsCard data={data} trends={trends} all={allTrends} showAll={() => setAllTrends(true)} />
          <SourcesCard data={data} />
          <Method data={data} />
        </div>
      )}
    </>
  )
}

/** Why the page is by big narrative, in the brain's words (the real reason: its heading, then the rest). */
function LevelNote({ data }: { data: Cvp }) {
  const { head, detail } = levelParts(data.levelWords)
  return (
    <div data-testid="cvp-level" data-reason={data.levelReason ?? ''} className="flex flex-col gap-0.5 rounded-[3px] border-l-2 bg-card px-3 py-2" style={{ borderColor: 'var(--c-axis)' }}>
      <p className="text-sm font-medium">{head}</p>
      {detail && <p className="text-xs text-muted">{detail}</p>}
    </div>
  )
}

function Card({ label, testid, children }: { label: string; testid: string; children: ReactNode }) {
  return (
    <section aria-label={label} data-testid={testid} className="flex flex-col gap-3 rounded-[4px] border border-line bg-card p-4 sm:p-5">
      {children}
    </section>
  )
}

function windowWords(days: number) {
  return days === 1 ? 'the last 24 hours' : `the last ${days} days`
}

/** "Parts: culture 0.86 · Pump 0.98 · timing 1.00". */
const partsWords = (n: CvpNarrative) => `Parts: culture ${n.match.parts.culture.toFixed(2)} · Pump ${n.match.parts.pump.toFixed(2)} · timing ${n.match.parts.timing.toFixed(2)}`

/** Under which came first: the radar's view, the first source when culture came first, or why it isn't known. */
function firstDetail(n: CvpNarrative, radarSince: number | null): string {
  switch (n.first) {
    case 'culture':
      return n.cultureSource ? `as the radar saw it, first on ${sourceLabel(n.cultureSource, n)}` : 'as the radar saw it'
    case 'pump':
    case 'together':
      return 'as the radar saw it'
    case 'not_known':
      return radarSince != null ? `its first coin came before the radar started reading on ${dayWords(radarSince)}` : 'its first coin came before the radar started reading'
    case 'no_signal':
      return 'no outside signal linked to it yet'
    default:
      return 'the radar works it out every hour'
  }
}

// ---- the quadrant ----

function QuadrantCard({ data, list, focus }: { data: Cvp; list: CvpNarrative[]; focus: string | null }) {
  const colours = useMemo(() => dotColours(list, focus), [list, focus])
  const legend: { label: string; color: string }[] = bigsOf(list)
    .filter((b) => colours.has(b.slug))
    .map((b) => ({ label: b.label, color: colours.get(b.slug)! }))
  const others = list.some((n) => !n.big || !colours.has(n.big.slug))
  const big = data.level === 'big'
  return (
    <Card label="Culture against Pump" testid="cvp-quadrant">
      <h2 className="text-base font-medium">Culture against Pump{big ? ', by big narrative' : ''}</h2>
      <p className="text-sm text-muted">
        One dot per {big ? 'big narrative' : 'narrative'} linked to culture, over {windowWords(data.days)}: across, how often outside sources showed it (source-days); up, the people taking part on Pump.
        {data.split ? ' The lines split the narratives at their middle values.' : ` The quarters show from ${data.minSplit} narratives.`}
      </p>
      {list.length === 0 ? (
        <>
          <div className="relative" data-testid="cvp-empty-frame">
            <Quadrant list={[]} split={null} colours={colours} />
            <div className="absolute inset-0 flex items-center justify-center px-6 pb-10">
              <p data-state="empty" className="max-w-md rounded-[3px] bg-card/90 px-3 py-2 text-center text-sm text-muted">
                No narrative linked to culture had coins with real buyers in {windowWords(data.days)}. The radar links outside trends to Pump’s narratives as they come; people take part when coins graduate.
              </p>
            </div>
          </div>
          <ActivityChart data={data} />
        </>
      ) : (
        <>
          <Quadrant list={list} split={data.split} colours={colours} named={big ? 10 : 4} />
          {(legend.length + (others ? 1 : 0) > 1 || legend.length === 0) && (
            <ul data-testid="cvp-legend" className="flex flex-wrap gap-x-3 gap-y-1 text-xs text-muted">
              {legend.map((l) => (
                <li key={l.label} className="flex items-center gap-1.5">
                  <Dot color={l.color} />
                  <span>{l.label}</span>
                </li>
              ))}
              {others && (
                <li className="flex items-center gap-1.5">
                  <Dot color="var(--c-other)" />
                  <span>{legend.length ? 'Other big narratives' : 'Narratives'}</span>
                </li>
              )}
            </ul>
          )}
        </>
      )}
      <p data-testid="cvp-not-shown" className="text-xs text-muted">
        {data.notShown}
      </p>
    </Card>
  )
}

/** What the radar saw while there's nothing to compare: trends per source per day, one row of thin bars each (small
 * multiples in one quiet colour, each row's own name and total beside it; the numbers in a table). */
function ActivityChart({ data }: { data: Cvp }) {
  const { dates, rows, top } = useMemo(() => activityRows(data.activity, data.days, data.at), [data])
  const credit = rows.some((r) => r.source === 'coingecko')
  return (
    <div data-testid="cvp-activity" className="flex flex-col gap-2">
      <h3 className="text-sm font-medium">What the radar saw, {windowWords(data.days)}</h3>
      {rows.length === 0 ? (
        <p className="text-sm text-muted">The radar hasn’t read any outside source in {windowWords(data.days)} yet.</p>
      ) : (
        <>
          <p className="text-xs text-muted">Trends each outside source showed per day (UTC), counted once a day each; a trend the site’s owner hid isn’t counted.</p>
          <ul className="flex flex-col gap-1.5" aria-label="Trends per source per day">
            {rows.map((r) => (
              <ActivityRow key={r.source} label={r.label} source={r.source} days={r.days} dates={dates} top={top} total={r.total} />
            ))}
          </ul>
          <p className="flex justify-between pr-12 pl-28 text-xs text-muted sm:pl-32">
            <span>{dates[0]}</span>
            <span>{dates[dates.length - 1]}</span>
          </p>
          <details className="text-xs">
            <summary className="cursor-pointer text-muted">The numbers</summary>
            <div className="scroll-x mt-1 overflow-x-auto">
              <table className="w-full min-w-[18rem]">
                <thead className="text-left text-muted">
                  <tr>
                    <th className="py-0.5 pr-3 font-normal">Source</th>
                    <th className="py-0.5 pr-3 text-right font-normal">Trends</th>
                    <th className="py-0.5 text-right font-normal">Busiest day</th>
                  </tr>
                </thead>
                <tbody className="num">
                  {rows.map((r) => {
                    const peak = r.days.indexOf(Math.max(...r.days))
                    return (
                      <tr key={r.source} className="border-t border-line">
                        <td className="py-0.5 pr-3">{r.label}</td>
                        <td className="py-0.5 pr-3 text-right">{num(r.total)}</td>
                        <td className="py-0.5 text-right">
                          {dates[peak]} ({num(r.days[peak])})
                        </td>
                      </tr>
                    )
                  })}
                </tbody>
              </table>
            </div>
          </details>
          {credit && <Attribution sources={['coingecko']} />}
        </>
      )}
    </div>
  )
}

function ActivityRow({ label, source, days, dates, top, total }: { label: string; source: string; days: number[]; dates: string[]; top: number; total: number }) {
  const W = 100
  const H = 20
  const bw = W / days.length
  return (
    <li data-activity={source} className="flex items-center gap-2 text-xs">
      <span className="w-26 shrink-0 truncate sm:w-30">{label}</span>
      <svg viewBox={`0 0 ${W} ${H}`} preserveAspectRatio="none" className="block h-6 min-w-0 flex-1" role="img" aria-label={`${label}: ${days.map((d, i) => `${dates[i]} ${d}`).join(', ')}`}>
        <line x1={0} y1={H - 0.25} x2={W} y2={H - 0.25} stroke="var(--c-axis)" strokeWidth={0.5} vectorEffect="non-scaling-stroke" />
        {days.map((d, i) =>
          d > 0 ? (
            <rect key={dates[i]} x={i * bw + bw * 0.15} y={H - Math.max(1, (d / top) * (H - 1))} width={bw * 0.7} height={Math.max(1, (d / top) * (H - 1))} fill="var(--c-s1)">
              <title>{`${label}, ${dates[i]}: ${num(d)} ${d === 1 ? 'trend' : 'trends'}`}</title>
            </rect>
          ) : null,
        )}
      </svg>
      <span className="num w-10 shrink-0 text-right text-muted">{num(total)}</span>
    </li>
  )
}

function Dot({ color }: { color: string }) {
  return (
    <svg width="10" height="10" aria-hidden="true" className="shrink-0">
      <circle cx="5" cy="5" r="4" fill={color} />
    </svg>
  )
}

const TICK = { fontSize: 11, fill: 'var(--c-text-2)' } as const
const CORNER = { fontSize: 11, fill: 'var(--c-text-2)', fontStyle: 'italic' } as const

/** Dots on the same culture heat spread a little sideways (± a fifth of a source-day) so none hides another. */
function spread(list: CvpNarrative[]): number[] {
  const seen = new Map<number, number[]>()
  list.forEach((n, i) => seen.set(n.heat, [...(seen.get(n.heat) ?? []), i]))
  const out = list.map((n) => n.heat)
  for (const idx of seen.values()) {
    if (idx.length < 2) continue
    idx.forEach((i, k) => (out[i] += -0.2 + (0.4 * k) / (idx.length - 1)))
  }
  return out
}

/** `named`: how many of the best matches carry their names (by big narrative, every one that fits: a few dots, each
 * its own narrative, at most three of them coloured). */
function Quadrant({ list, split, colours, named = 4 }: { list: CvpNarrative[]; split: { heat: number; people: number } | null; colours: Map<string, string>; named?: number }) {
  const [ref, w] = useWidth<HTMLDivElement>()
  const marks = useMarks(list.length)
  const H = w && w < 520 ? 300 : 340
  const { x: xt, y: yt } = quadrantTicks(list, split)
  const xTop = xt[xt.length - 1]
  const yTop = yt[yt.length - 1]
  const x0 = Math.max(...yt.map((t) => textWidth(tickWords(t), 11, true))) + 10
  const x1 = w - 8
  const top = 24
  const bottom = 40
  // A little room inside the axis, so a dot at 0 doesn't sit on it.
  const pad = 10
  const sx = (v: number) => x0 + pad + (Math.max(0, v) / xTop) * (x1 - x0 - pad)
  const sy = (p: number) => top + (1 - peoplePos(p, yTop)) * (H - top - bottom)
  const xs = spread(list)
  const colour = (n: CvpNarrative) => (n.big && colours.get(n.big.slug)) || 'var(--c-other)'
  // Whole numbers: hot is above the middle value, so the line sits half-way to the next whole number.
  const vx = split ? sx(Math.floor(split.heat) + 0.5) : null
  const hy = split ? sy(Math.floor(split.people) + 0.5) : null
  // Names beside the best matches only (`named` at most), where they don't collide; the table has every one.
  const names: { i: number; x: number; y: number; t: string; end: boolean }[] = []
  if (w) {
    const boxes: [number, number, number, number][] = []
    const best = list
      .map((n, i) => ({ n, i }))
      .sort((a, b) => b.n.match.score - a.n.match.score)
      .slice(0, named)
    for (const { n, i } of best) {
      const t = cut(n.tag.label, 18)
      const tw = textWidth(t)
      const px = sx(xs[i])
      const py = sy(n.people)
      const end = px + 9 + tw > x1
      const bx = end ? px - 9 - tw : px + 9
      const box: [number, number, number, number] = [bx, py - 8, bx + tw, py + 8]
      if (boxes.some((b) => box[0] < b[2] && box[2] > b[0] && box[1] < b[3] && box[3] > b[1])) continue
      boxes.push(box)
      names.push({ i, x: end ? px - 9 : px + 9, y: py, t, end })
    }
  }
  const a = marks.active
  const open = (i: number) => (location.hash = tagHref(list[i].tag.slug))
  const said = (n: CvpNarrative) =>
    `${n.tag.label}: culture match ${n.match.score}, ${heatWords(n)}, ${num(n.people)} people taking part, ${firstShort(n.first, n.leadHours).toLowerCase()}${n.quadrant ? `, ${QUADRANT_WORDS[n.quadrant]}` : ''}`
  return (
    <div ref={ref} className="relative w-full" style={{ minHeight: H }} data-testid="cvp-chart">
      {w > 0 && (
        <svg
          width={w}
          height={H}
          role="img"
          aria-label={`Culture against Pump: ${list.length} narratives. ${list.map(said).join('. ')}`}
          className="block overflow-visible"
          {...marks.keys}
          onKeyDown={(e) => {
            // An empty quadrant (the frame with nothing to compare) is focusable too: Enter opens only a dot that is there.
            if (e.key === 'Enter' && a != null && list[a]) open(a)
            else marks.keys.onKeyDown(e)
          }}
          onPointerLeave={() => marks.set(null)}
        >
          <text x={0} y={12} {...TICK}>
            People taking part · each line ×10
          </text>
          {yt.map((t) => (
            <g key={t}>
              <line x1={x0} x2={x1} y1={sy(t)} y2={sy(t)} stroke="var(--c-grid)" strokeWidth={1} />
              <text x={x0 - 6} y={sy(t)} textAnchor="end" dominantBaseline="central" className="font-mono" {...TICK}>
                {tickWords(t)}
              </text>
            </g>
          ))}
          <line x1={x0} x2={x1} y1={H - bottom} y2={H - bottom} stroke="var(--c-axis)" strokeWidth={1} />
          <line x1={x0} x2={x0} y1={top} y2={H - bottom} stroke="var(--c-axis)" strokeWidth={1} />
          {xt.map((t) => (
            <text key={t} x={sx(t)} y={H - bottom + 15} textAnchor="middle" className="font-mono" {...TICK}>
              {t}
            </text>
          ))}
          <text x={(x0 + x1) / 2} y={H - 4} textAnchor="middle" {...TICK}>
            Culture heat (source-days)
          </text>
          {vx != null && hy != null && (
            <g data-testid="cvp-split">
              <line x1={vx} x2={vx} y1={top} y2={H - bottom} stroke="var(--c-axis)" strokeWidth={1} />
              <line x1={x0} x2={x1} y1={hy} y2={hy} stroke="var(--c-axis)" strokeWidth={1} />
              <text x={x1 - 4} y={top + 12} textAnchor="end" {...CORNER} data-quadrant="both_hot">
                {QUADRANT_WORDS.both_hot}
              </text>
              <text x={x0 + 6} y={top + 12} {...CORNER} data-quadrant="pump_alone">
                {QUADRANT_WORDS.pump_alone}
              </text>
              <text x={x0 + 6} y={H - bottom - 8} {...CORNER} data-quadrant="fading">
                {QUADRANT_WORDS.fading}
              </text>
            </g>
          )}
          {list.map((n, i) => (
            <circle key={n.tag.slug} data-dot={n.tag.slug} data-colour={colour(n)} cx={sx(xs[i])} cy={sy(n.people)} r={i === a ? 7 : 5} fill={colour(n)} stroke="var(--c-surface)" strokeWidth={2} />
          ))}
          {names.map((p) => (
            <text key={p.i} x={p.x} y={p.y} textAnchor={p.end ? 'end' : 'start'} dominantBaseline="central" fontSize={11} fill="var(--c-text)" data-name={list[p.i].tag.slug}>
              {p.t}
            </text>
          ))}
          {list.map((n, i) => (
            <circle key={n.tag.slug} data-mark={n.tag.slug} cx={sx(xs[i])} cy={sy(n.people)} r={12} fill="transparent" className="cursor-pointer" onPointerEnter={() => marks.set(i)} onClick={() => open(i)} />
          ))}
        </svg>
      )}
      {a != null && list[a] && (
        <Tooltip
          x={sx(xs[a])}
          y={sy(list[a].people)}
          width={w}
          title={list[a].tag.label}
          rows={[
            { label: 'Culture match', value: String(list[a].match.score), color: colour(list[a]), shape: 'none' },
            { label: 'Culture heat', value: `${list[a].heat} source-day${list[a].heat === 1 ? '' : 's'}` },
            { label: 'People', value: num(list[a].people) },
            { label: 'Graduated', value: num(list[a].graduations) },
            { label: 'First', value: firstShort(list[a].first, list[a].leadHours) },
          ]}
        />
      )}
      {a != null && list[a] && <Said>{said(list[a])}</Said>}
    </div>
  )
}

// ---- the narratives, ranked (the chart's table view) ----

function Ranked({ data, list, sort, setSort }: { data: Cvp; list: CvpNarrative[]; sort: SortKey; setSort: (k: SortKey) => void }) {
  const rows = sorted(list, sort)
  return (
    <Card label="Narratives by culture match" testid="cvp-ranked">
      <div className="flex flex-wrap items-center justify-between gap-2">
        <h2 className="text-base font-medium">{data.level === 'big' ? 'Big narratives by culture match' : 'Narratives by culture match'}</h2>
        <div className="flex rounded-[3px] border border-line text-xs" role="group" aria-label="Sort by">
          {(Object.keys(SORT_WORDS) as SortKey[]).map((k) => (
            <button key={k} type="button" aria-pressed={sort === k} onClick={() => setSort(k)} className={`px-2.5 py-1 ${sort === k ? 'bg-ink text-bg' : 'text-muted hover:text-ink'}`}>
              {SORT_WORDS[k]}
            </button>
          ))}
        </div>
      </div>
      {rows.length === 0 ? (
        <Notice state="empty">Nothing to rank in {windowWords(data.days)} yet.</Notice>
      ) : (
        <ol className="flex flex-col divide-y divide-line" aria-label="Narratives">
          {rows.map((n, i) => (
            <li key={n.tag.slug} data-narrative={n.tag.slug} className="flex gap-3 py-2.5 text-sm">
              <span className="w-5 shrink-0 pt-0.5 text-right text-muted tabular-nums">{i + 1}</span>
              <div className="flex min-w-0 flex-1 flex-col gap-1.5">
                <div className="flex items-start justify-between gap-3">
                  <span className="flex min-w-0 flex-col gap-1">
                    <a href={tagHref(n.tag.slug)} className="font-medium text-ink">
                      {n.tag.label}
                    </a>
                    <span className="flex flex-wrap items-center gap-1.5 text-xs text-muted">
                      {n.big && <Chip t={n.big} />}
                      {n.quadrant && <span data-quadrant={n.quadrant}>{QUADRANT_WORDS[n.quadrant]}</span>}
                    </span>
                  </span>
                  <span className="shrink-0 text-right" title={partsWords(n)}>
                    <span data-testid="cvp-score" className="block text-lg leading-6 font-medium">
                      {n.match.score}
                    </span>
                    <span className="block text-xs text-muted">culture match</span>
                  </span>
                </div>
                <div className="grid gap-x-6 gap-y-1 text-xs sm:grid-cols-3">
                  <span>
                    <span className="block font-medium">{firstShort(n.first, n.leadHours)}</span>
                    <span className="text-muted">{firstDetail(n, data.radarSince)}</span>
                  </span>
                  <span>Culture: {heatWords(n)}</span>
                  <span>
                    Pump: {num(n.people)} people, {num(n.graduations)} graduated
                  </span>
                </div>
                <span className="text-xs text-muted">{partsWords(n)}</span>
              </div>
            </li>
          ))}
        </ol>
      )}
    </Card>
  )
}

// ---- the trends, each beside its narrative ----

function TrendRow({ t, radarSince }: { t: CvpTrend; radarSince: number | null }) {
  const url = signalUrl(t.url)
  return (
    <li data-trend={t.id} data-source={t.source} className="flex flex-col gap-1 py-2.5 text-sm sm:flex-row sm:gap-4">
      <span className="flex min-w-0 flex-1 flex-col gap-0.5">
        {url ? (
          <a href={url} target="_blank" rel="noreferrer noopener" className="font-medium break-words text-ink">
            {t.title}
          </a>
        ) : (
          <span className="font-medium break-words">{t.title}</span>
        )}
        <span className="text-xs text-muted">
          {t.label}
          {t.strength ? ` · ${t.strength}` : ''} · first seen {whenWords(t.at)}
        </span>
        <span className="text-xs">{trendFirstWords(t, radarSince)}</span>
        {t.record && (
          <span className="text-xs text-muted">
            {t.record.label} before Pump so far: {t.record.words}
          </span>
        )}
      </span>
      <span className="flex shrink-0 flex-col gap-0.5 sm:w-56">
        <span className="flex flex-wrap items-center gap-1">
          <span className="text-xs text-muted" aria-hidden="true">
            →
          </span>
          <Chip t={t.tag} />
        </span>
        <span className="text-xs text-muted">
          {num(t.people)} people, {num(t.graduations)} graduated
        </span>
      </span>
    </li>
  )
}

function TrendsCard({ data, trends, all, showAll }: { data: Cvp; trends: CvpTrend[]; all: boolean; showAll: () => void }) {
  const shown = all ? trends : trends.slice(0, TRENDS_SHOWN)
  return (
    <Card label="Trends beside their narrative" testid="cvp-trends">
      <h2 className="text-base font-medium">Trends beside their narrative</h2>
      <p className="text-sm text-muted">
        What the radar saw outside Pump in {windowWords(data.days)}, newest first, each with the {data.level === 'big' ? 'big narrative' : 'narrative'} it links to and how many people took part on Pump. {data.times}
      </p>
      {trends.length === 0 ? (
        <Notice state="empty">
          No trend linked to a {data.level === 'big' ? 'big narrative' : 'narrative'} with real buyers in {windowWords(data.days)}.
        </Notice>
      ) : (
        <>
          <ul className="flex flex-col divide-y divide-line" aria-label="Trends">
            {shown.map((t) => (
              <TrendRow key={`${t.id}-${t.tag.slug}`} t={t} radarSince={data.radarSince} />
            ))}
          </ul>
          {shown.length < trends.length && (
            <button type="button" onClick={showAll} className="self-start rounded-lg border border-line px-3 py-1.5 text-sm hover:bg-surface">
              Show all {trends.length} trends
            </button>
          )}
        </>
      )}
    </Card>
  )
}

// ---- each source's record ----

function SourcesCard({ data }: { data: Cvp }) {
  return (
    <Card label="How often each source came first" testid="cvp-sources">
      <h2 className="text-base font-medium">How often each source came first</h2>
      {data.sources.length === 0 ? (
        <Notice state="empty">Nothing judged yet: once a day the radar counts how often each source showed a narrative before people took part in it on Pump.</Notice>
      ) : (
        <>
          <table className="w-full text-sm">
            <thead className="text-left text-xs text-muted">
              <tr>
                <th className="py-1 pr-3 font-normal">Source</th>
                <th className="py-1 font-normal">Before Pump so far</th>
              </tr>
            </thead>
            <tbody>
              {data.sources.map((s) => (
                <tr key={s.source} data-source={s.source} className="border-t border-line/60">
                  <td className="py-1 pr-3 align-top">{s.label}</td>
                  <td className="py-1">{s.words}</td>
                </tr>
              ))}
            </tbody>
          </table>
          <p className="text-xs text-muted">
            From the radar’s daily run{data.runDay ? ` of ${data.runDay}` : ''}: a source came first when a narrative it showed then drew people on Pump. Under {data.minTries} signals judged it’s too few to say; counts only until {data.minRateTries}, then a percentage.
          </p>
        </>
      )}
    </Card>
  )
}

// ---- how it's worked out ----

function Method({ data }: { data: Cvp }) {
  return (
    <Card label="How it’s worked out" testid="cvp-method">
      <h2 className="text-base font-medium">How it’s worked out</h2>
      <p data-testid="cvp-formula" className="text-sm">
        {data.formula}
      </p>
      <p className="text-xs text-muted">{data.heatMeans}</p>
      <p className="text-xs text-muted">People taking part: {data.peopleMeans}</p>
      <p className="text-xs text-muted">
        {data.times}
        {data.radarSince != null ? ` The radar has been reading since ${whenWords(data.radarSince)}.` : ''}
      </p>
      <p className="text-xs text-muted">Outside sources: Google Trends, Wikipedia, Bluesky, news counted by GDELT, Polymarket, Kalshi, CoinGecko’s trending list.</p>
      <Attribution sources={['coingecko', 'solana']} />
    </Card>
  )
}

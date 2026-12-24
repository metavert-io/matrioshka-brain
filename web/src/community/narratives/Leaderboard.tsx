// The leaderboard with movement: the ranking's narratives, each
// with how its place moved against the window before (▲3 ▼2, "new"), its
// people over the last 7 days as a sparkline (a quiet line, today's dot in
// its big narrative's colour), the people and their share of Pump, coins,
// how its coins lasted (alive at 1 hour) and its stage; sorted by people,
// momentum (how its share of people moved), how coins lasted (from at least
// 3 coins looked at) or culture match (Culture vs Pump's `culture_match` on the
// ranking, read by cvp.ts's `cultureMatchOf`: the score 0–100 and which came
// first; the switch shows only when the ranking carries it). While the
// window before can't be compared by people (the movement's `compare`), its
// places say "—" (never "new" for everything) and there's no momentum sort;
// people compare once a whole window before was read live (by `people_by`):
// the look-back's coins never have their buyers counted. `movement` is of
// the ranking's own window, or null (NarrativesView never pairs two).
// Sized by the page's switch (views.ts): `by` picks the measure the
// first sort and the main column use (people, volume, SOL still in pools,
// graduations), its places moved and its momentum (each waiting until the
// window before compares by it); by volume a row says the SOL traded per
// person and, where it is three times Pump overall's or more, says so.
// The Breadth column (breadth/BreadthCell.tsx) shows under every
// measure once the breadth read answers: how many entities made half of each
// narrative's early buying (its own read, apart from the movement's
// readiness and the size switch).
import { useState } from 'react'
import { useDark } from '../ask/charts/hooks'
import { STAGE_WORDS, coinsWords, num, peopleWords, shareOf, type Ranked, type Stage } from './narratives'
import { tagHref, type TagRef } from './tags'
import { Tags } from './TagChips'
import { firstShort } from '../cvp/cvp'
import { BreadthCell } from '../breadth/BreadthCell'
import type { BreadthRow } from '../breadth/breadth'
import { LASTED_MIN, SORT_WORDS, STAGE_COLOR, WAITING, boardRows, liveWords, markColor, momentumWords, prevValue, rankChangeSaid, rankChangeWords, rankedValue, sortBoard, sortsShown, sparkPath, sparkSaid, value, waitWords, type Measure, type Moved, type Movement, type Sort } from './viz'
import { byShort, inSol, perPersonWords, solWords } from './views'

/** A narrative's places moved by a measure (people: the movement's own). */
function placeOf(m: Moved, k: Measure): Pick<Moved, 'rank_change' | 'new'> {
  if (k === 'people') return m
  const p = m.places[k]
  return { rank_change: p.rank_change, new: p.rank != null && prevValue(m, k) <= 0 && value(m, k) > 0 }
}


export function StagePill({ stage }: { stage: Stage | null | undefined }) {
  if (!stage) return <span className="text-xs text-muted">Too few coins to say</span>
  return (
    <span data-stage={stage} className="inline-flex items-center gap-1 text-xs whitespace-nowrap">
      <span aria-hidden="true" className="inline-block size-2 rounded-full" style={{ background: STAGE_COLOR[stage] }} />
      {STAGE_WORDS[stage]}
    </span>
  )
}

function Spark({ values, color, from }: { values: number[]; color: string; from: string }) {
  const W = 72
  const H = 22
  const d = sparkPath(values, W, H)
  if (!d) return <span className="inline-block w-[72px]" />
  const top = Math.max(1, ...values)
  const last = values[values.length - 1]
  const x = W - 2
  const y = H - 2 - (last / top) * (H - 4)
  return (
    <svg width={W} height={H} role="img" aria-label={`People per day, the last ${values.length} days: ${sparkSaid(values, from)}`} className="shrink-0" data-testid="spark">
      <title>{`People per day (UTC): ${sparkSaid(values, from)}`}</title>
      <path d={d} fill="none" stroke="var(--c-axis)" strokeWidth={1.5} strokeLinejoin="round" strokeLinecap="round" />
      <circle cx={x} cy={y} r={3} fill={color} stroke="var(--c-surface)" strokeWidth={1.5} />
    </svg>
  )
}

/** `by`: the size measure (the page's switch); `total`: Pump overall by it; `breadth`: each narrative's breadth row. */
export function Leaderboard({ list, movement, total, bigs, days, by = 'people', breadth }: { list: Ranked[]; movement: Movement | null; total: number; bigs: TagRef[]; days: number; by?: Measure; breadth?: Map<string, BreadthRow> | null }) {
  const [sort, setSort] = useState<Sort>('people')
  const dark = useDark()
  const rows = boardRows(list, movement)
  // The places moved and the share's move, only once the window before compares by the measure.
  const moved = !!movement && movement.compare[by]
  const sorts = sortsShown(rows, moved)
  const s = sorts.includes(sort) ? sort : 'people'
  const sorted = sortBoard(rows, s, by)
  const words = (k: Sort) => (k === 'people' ? byShort(by) : SORT_WORDS[k])
  const before = days === 1 ? 'the 24 hours before' : `the ${days} days before`
  // By when the measure compares, if the brain knows (people, volume).
  const waitBy = by === 'people' ? (movement?.compare.peopleBy ?? null) : by === 'volume' ? (movement?.compare.volumeBy ?? null) : null
  return (
    <>
      <div className="flex flex-wrap items-center gap-2 text-xs" role="group" aria-label="Sort by" data-testid="board-sort">
        <span className="text-muted">Sort by</span>
        <div className="flex rounded-[3px] border border-line">
          {sorts.map((k) => (
            <button key={k} type="button" aria-pressed={s === k} onClick={() => setSort(k)} data-sort={k} className={`px-2.5 py-1 ${s === k ? 'bg-ink text-bg' : 'text-muted hover:text-ink'}`}>
              {words(k)}
            </button>
          ))}
        </div>
      </div>
      <ol className="flex flex-col divide-y divide-line" aria-label="Ranked">
        {sorted.map(({ r: n, m, culture }, i) => {
          const lasted = n.survival['1h'].known >= LASTED_MIN ? Math.round((n.survival['1h'].alive / n.survival['1h'].known) * 100) : null
          const place = m ? placeOf(m, by) : null
          const v = rankedValue(n, by)
          const share = shareOf(v, total)
          return (
            <li key={n.tag.slug} data-narrative={n.tag.slug} className="flex flex-wrap items-center gap-x-4 gap-y-1 py-2.5 text-sm">
              <span className="w-5 shrink-0 text-right text-muted tabular-nums">{i + 1}</span>
              <span
                className={`w-9 shrink-0 text-xs tabular-nums ${m && !moved ? 'text-muted' : ''}`}
                data-rank-change={place ? rankChangeWords(place, moved) : ''}
                title={place ? rankChangeSaid(place, days, moved, waitBy, by) : undefined}
                aria-label={place ? rankChangeSaid(place, days, moved, waitBy, by) : undefined}
              >
                {place ? rankChangeWords(place, moved) : ''}
              </span>
              <span className="flex min-w-0 flex-1 basis-56 flex-col gap-0.5">
                <a href={tagHref(n.tag.slug)} className="font-medium text-ink">
                  {n.tag.label}
                </a>
                <span className="flex flex-wrap items-center gap-1.5 text-xs text-muted">
                  {n.tag.parent ? <Tags tags={bigs.filter((b) => b.slug === n.tag.parent)} label={false} /> : <span>Big narrative</span>}
                  {n.description && <span className="line-clamp-1">{n.description}</span>}
                </span>
              </span>
              <span className="flex basis-full flex-wrap items-center gap-x-4 gap-y-1 pl-[3.75rem] sm:basis-auto sm:pl-0">
                {m && m.spark.length > 1 && <Spark values={m.spark} color={markColor(n.tag.color, dark)} from={movement?.spark_from ?? ''} />}
                {by === 'people' ? (
                  <span className="num w-28 sm:text-right" title={peopleWords(n)} data-value={by}>
                    <span className="font-medium">{num(n.participation)}</span> <span className="text-muted">people</span>
                    {share != null && n.kind === 'big' && <span className="block text-xs text-muted">{share}% of Pump</span>}
                  </span>
                ) : (
                  <span className="num w-32 sm:text-right" data-value={by} title={peopleWords(n)}>
                    <span className="font-medium">{inSol(by) ? solWords(v) : num(v)}</span> <span className="text-muted">{by === 'volume' ? 'traded' : by === 'pool_sol' ? 'in pools' : 'graduated'}</span>
                    <span className="block text-xs text-muted">
                      {share != null && n.kind === 'big' ? `${share}% of Pump · ` : ''}
                      {num(n.participation)} people
                    </span>
                  </span>
                )}
                {by === 'volume' && (
                  <span className="w-36 text-xs" data-per-person={n.per_person_high || undefined} title={n.per_person_words ?? 'SOL traded in the window per person taking part'}>
                    {perPersonWords(n.per_person, n.per_person_x)}
                    {n.per_person_high && <span className="block font-medium">Much SOL per person</span>}
                    {n.only_traded && <span className="block text-muted">only traded this window</span>}
                  </span>
                )}
                {s === 'momentum' && m && (
                  <span className="w-24 text-xs" data-momentum title={`How its share of ${by === 'people' ? 'the people' : byShort(by).toLowerCase()} on Pump moved against the window before`}>
                    share {momentumWords(m.momentum[by], prevValue(m, by) <= 0 && value(m, by) > 0)}
                  </span>
                )}
                {s === 'culture' && (
                  <span className="w-32 text-xs" data-culture-match>
                    {culture ? (
                      <>
                        <span data-culture-score>
                          culture match <span className="font-medium tabular-nums">{culture.score}</span>
                        </span>
                        {culture.first && <span className="block text-muted">{firstShort(culture.first, culture.leadHours)}</span>}
                      </>
                    ) : (
                      <span className="text-muted">no culture match</span>
                    )}
                  </span>
                )}
                <span className="w-32 text-xs text-muted">{coinsWords(n)}</span>
                <span className="w-28 text-xs" title="Alive: its pool kept at least half its starting SOL">
                  {n.survival['1h'].known ? `${Math.round((n.survival['1h'].alive / n.survival['1h'].known) * 100)}% alive at 1 h` : <span className="text-muted">no 1 h looks yet</span>}
                  {s === 'lasted' && lasted == null && n.survival['1h'].known > 0 && <span className="block text-muted">too few to rank</span>}
                </span>
                {breadth && (
                  <span className="w-28">
                    <BreadthCell r={breadth.get(n.tag.slug)} />
                  </span>
                )}
                <span className="w-24">
                  <StagePill stage={n.stage?.stage} />
                </span>
              </span>
            </li>
          )
        })}
      </ol>
      {movement && moved && (
        <p className="text-xs text-muted">
          ▲▼: places moved against {before}, by {by === 'people' ? 'people' : byShort(by).toLowerCase()}. The line: people per day over the last 7 days (UTC), today so far at its dot.
        </p>
      )}
      {movement && !moved && by === 'people' && (
        <p className="text-xs text-muted" data-testid="board-waiting">
          {WAITING}: places moved by people against {before} show once {liveWords(days, movement.compare.peopleBy)}: the brain’s look-back reads older coins after their first hour, so their buyers are never counted. The line: people per day over the last 7 days (UTC), today so far at its dot.
        </p>
      )}
      {movement && !moved && by !== 'people' && (
        <p className="text-xs text-muted" data-testid="board-waiting">
          {WAITING}: places moved by {byShort(by).toLowerCase()} against {before} show once {waitWords(by, days, waitBy)}.{' '}
          {by === 'volume' ? (movement.compare.volumeWords ?? '') : by === 'pool_sol' ? (movement.compare.poolSolWords ?? '') : (movement.compare.words ?? '')} The line: people per day over the last 7 days (UTC), today so far at its dot.
        </p>
      )}
    </>
  )
}

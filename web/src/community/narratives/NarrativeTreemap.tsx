// The narratives treemap: every narrative
// against the others by ACTIVITY, never gains or losses. Area: its share of
// the people taking part over the window (or of the graduations); colour:
// how that share moved against the window of the same length before it (a
// diverging scale, red falling ↔ blue rising, grey "about the same"); big
// narratives as blocks, split into their cultural narratives (and the rest
// of the big narrative's coins) by graduations, where the counts add up and
// a block has room (by people they don't: one creator can take part in
// several, so a big narrative is one block, said under the chart), so a
// brain with few public cultural tags still reads right; a block's header
// opens the big narrative. Labels inside a block only when
// they fit (never clipped); a tooltip on hover and keyboard focus (one tab
// stop, arrows move, Enter opens); a click opens the narrative; the numbers
// in a table. No day scrubber: one day's shares swing too much to read,
// and the narrative weather shows the days.
// While the window before can't be compared by the measure (the look-back was
// still reading
// those coins, so every narrative was "new"), the colour is how its coins
// survived instead: alive at 1 hour against Pump overall, on the same
// diverging scale (red fewer ↔ blue more, grey within 5 points; an
// outlined block when too few were looked at), said in the legend and a
// note; it goes back to the share's move by itself once that window can be
// compared (by graduations once it is read, by people once a whole window
// before was read live).
// More ways to size it (views.ts): the page's size switch
// picks the measure (people, volume, SOL still in pools, graduations; volume
// and SOL in pools split into cultural narratives as graduations do), and
// the colour switch here (`COLOUR_MODES`, a list other streams add to) picks
// how the share moved or SOL traded per person taking part against Pump
// overall's (sequential, one hue; an outline where it isn't known). Wherever
// volume shows, its caveat (every trade, bots included) and GeckoTerminal's
// credit.
// Breadth (breadth item 9) is one of those colour modes, once the breadth
// read answers: how many entities made half of each narrative's early
// buying, an ordinal one-hue ramp (few → several → broad; grey when too few
// or not read) from breadth/breadth.ts, apart from whether the window before
// compares; a big narrative's rest of coins has no breadth of its own and
// shows grey. The tooltip and the numbers carry each narrative's breadth
// under every measure.
import { useMemo, useState, type KeyboardEvent } from 'react'
import { Attribution } from '../../components/ui'
import { Key, Said, Tooltip } from '../ask/charts/common'
import { useDark, useMarks, useWidth } from '../ask/charts/hooks'
import { BINS as BREADTH_BINS, LEGEND_WORDS, breadthFill, breadthInk, breadthShort, bySlug, halfWords, type BreadthClass, type BreadthList } from '../breadth/breadth'
import { STAGE_WORDS, num } from './narratives'
import {
  BINS,
  BIN_WORDS,
  GAP,
  HEADER,
  LASTED_MIN,
  MEASURE_WORDS,
  SURVIVAL_WORDS,
  TOO_FEW_WORDS,
  binFill,
  binInk,
  NEW_BEFORE,
  colourBy,
  fitLabel,
  lastedOf,
  momentumWords,
  pctWords,
  pointsWords,
  prevValue,
  pumpOf,
  splits,
  treemap,
  value,
  waitWords,
  type Bin,
  type Measure,
  type Movement,
  type Tile,
} from './viz'
import { tagHref } from './tags'
import { COLOUR_MODES, PER_PERSON_BIN_WORDS, SEQ_BINS, byPhrase, inSol, measureWords, perPersonWords, seqFill, seqInk, solWords, type ColourMode, type SeqBin } from './views'

const windowWords = (days: number) => (days === 1 ? 'the last 24 hours' : `the last ${days} days`)
const beforeWords = (days: number) => (days === 1 ? 'the 24 hours before' : `the ${days} days before`)
const valueWords = (n: number, k: Measure) => measureWords(n, k)
const aliveWords = (alive: number, known: number) => (known > 0 ? `${Math.round((alive / known) * 100)}% alive` : 'none looked at')
/** A survival step's fill: its diverging step, or none (an outline) when too few were looked at. */
const sFill = (b: Bin | null) => (b == null ? 'none' : binFill(b))
const sInk = (b: Bin | null) => (b == null ? 'var(--color-ink)' : binInk(b))
/** A per-person step's fill: its sequential step, or none (an outline) when it isn't known. */
const pFill = (b: SeqBin | null) => (b == null ? 'none' : seqFill(b))
const pInk = (b: SeqBin | null) => (b == null ? 'var(--color-ink)' : seqInk(b))

/** What a measure's window before waits for, in words, with by when it compares if the brain knows. */
function waitFor(m: Movement, k: Measure, days: number): string {
  return waitWords(k, days, k === 'people' ? m.compare.peopleBy : k === 'volume' ? m.compare.volumeBy : null)
}

/** `by`: what sizes the blocks (the page's size switch); the colour is this chart's own switch. `breadth`: the
 * narratives' breadth (its colour mode, tooltip row and column), when the read answers. */
export function NarrativeTreemap({ m, by = 'people', breadth }: { m: Movement; by?: Measure; breadth?: BreadthList | null }) {
  const measure = by
  const [colour, setColour] = useState<ColourMode>('moved')
  const modes = COLOUR_MODES.filter((x) => !x.needs || (x.needs === 'breadth' ? !!breadth : m.available[x.needs]))
  const mode: ColourMode = modes.some((x) => x.key === colour) ? colour : 'moved'
  const perPerson = mode === 'per_person'
  const broad = mode === 'breadth'
  const byBreadth = useMemo(() => bySlug(breadth), [breadth])
  const dark = useDark()
  const classOf = (t: Tile): BreadthClass | null => (t.rest ? null : (byBreadth.get(t.slug)?.class ?? null))
  const breadthSaid = (t: Tile) => breadthShort(t.rest ? undefined : byBreadth.get(t.slug))
  const [ref, width] = useWidth<HTMLDivElement>()
  const height = width < 640 ? Math.max(380, Math.round(width * 1.2)) : Math.round(Math.min(440, Math.max(320, width * 0.4)))
  // Coloured by SOL per person, a big narrative stays one block: its cultural ones' people don't add up to its own.
  const groups = useMemo(() => (width ? treemap(m, measure, width, height, !perPerson) : []), [m, measure, width, height, perPerson])
  const tiles: Tile[] = useMemo(() => groups.flatMap((g) => g.tiles), [groups])
  const marks = useMarks(tiles.length)
  const active = marks.active != null ? tiles[marks.active] : null
  const days = m.days
  const movedBy = colourBy(m, measure)
  const survival = !perPerson && !broad && movedBy === 'survival'
  const coloured = perPerson ? 'per_person' : broad ? 'breadth' : movedBy
  const pumpLasted = lastedOf(m.pump)
  const total = pumpOf(m.pump, measure)[0]
  // What it waits for: by graduations, the window before read; by people, a whole window before read live (the
  // look-back's coins never have their buyers counted, so reading them doesn't bring it); by volume, the reads.
  const waiting = waitFor(m, measure, days)
  // Whether the measure compares with the window before: the numbers' columns and the waiting words follow it,
  // whatever the colour (review F10).
  const comparable = m.compare[measure]
  const measureWait = measure === 'volume' ? m.compare.volumeWords : measure === 'pool_sol' ? m.compare.poolSolWords : m.compare.words
  // Volume shows (the measure, the colour or a tooltip's row): its caveat and GeckoTerminal's credit.
  const volumeShown = m.available.volume && (m.pump.volume ?? 0) > 0
  const pumpPP = m.pump.per_person
  const fmt = (n: number) => (inSol(measure) ? solWords(n) : num(n))
  const open = (t: Tile) => {
    location.hash = t.href
  }
  const onKey = (e: KeyboardEvent) => {
    if (e.key === 'Enter' && active) {
      e.preventDefault()
      open(active)
      return
    }
    marks.keys.onKeyDown(e)
  }
  const said = (t: Tile) =>
    `${t.label}: ${valueWords(t.value, measure)}, ${pctWords(t.share)} of Pump, ${
      broad
        ? `breadth: ${breadthSaid(t).toLowerCase()}`
        : perPerson
        ? t.perPerson == null
          ? 'SOL per person not known'
          : perPersonWords(t.perPerson, t.perPersonX)
        : survival
          ? t.sbin == null
            ? 'too few of its coins looked at an hour after graduating'
            : `${aliveWords(t.alive, t.known)} at 1 hour (Pump overall ${pctWords(pumpLasted)})`
          : t.isNew
            ? 'new this window'
            : `share ${momentumWords(t.momentum, false).replace('▲', 'up ').replace('▼', 'down ')}`
    }${t.stage ? `, ${STAGE_WORDS[t.stage].toLowerCase()}` : ''}${!broad && breadth ? `, breadth: ${breadthSaid(t).toLowerCase()}` : ''}`
  const rows = m.narratives.filter((n) => value(n, measure) > 0)
  const high = volumeShown ? rows.filter((n) => n.per_person_high && n.per_person_words) : []
  return (
    <section data-testid="narrative-treemap" data-by={measure} aria-label="Where the activity is" className="flex flex-col gap-3 rounded-[4px] border border-line bg-card p-4 sm:p-5">
      <div className="flex flex-wrap items-start justify-between gap-x-4 gap-y-2">
        <div className="min-w-0">
          <h2 className="text-base font-medium">Where the activity is</h2>
          <p className="mt-0.5 max-w-[72ch] text-sm text-muted">
            Each block is a narrative’s share of {byPhrase(measure)} on Pump over {windowWords(days)};{' '}
            {broad
              ? 'its colour is how broad its early buying is: how many entities (wallets linked on chain) made half of it.'
              : perPerson
              ? `its colour is the SOL traded in it per person taking part, against Pump overall’s${pumpPP != null ? ` (${solWords(pumpPP)})` : ''}.`
              : survival
                ? `its colour is how many of its coins were alive an hour after graduating, against Pump overall${pumpLasted != null ? ` (${pctWords(pumpLasted)})` : ''}.`
                : `its colour is how that share moved against ${beforeWords(days)}.`}{' '}
            Activity, not price: it says nothing about gains or losses.
          </p>
          {survival && (
            <div data-testid="treemap-colour-note" className="mt-1.5 flex max-w-[72ch] flex-col gap-0.5">
              <p className="text-sm">Colour shows how its coins survived, until {waiting}.</p>
              {measureWait && <p className="text-xs text-muted">{measureWait}</p>}
            </div>
          )}
          {(perPerson || broad) && !comparable && (
            <div data-testid="treemap-wait-note" className="mt-1.5 flex max-w-[72ch] flex-col gap-0.5">
              <p className="text-sm">
                How each share moved against {beforeWords(days)} shows once {waiting}; the numbers show how its coins survived until then.
              </p>
              {measureWait && <p className="text-xs text-muted">{measureWait}</p>}
            </div>
          )}
          {measure === 'volume' && !survival && !m.compare.volumeWhole && m.compare.volumeWords && (
            <p data-testid="treemap-volume-read" className="mt-1 max-w-[72ch] text-xs text-muted">
              {m.compare.volumeWords}
            </p>
          )}
          {(measure === 'volume' || perPerson) && (
            <p data-testid="treemap-volume-note" className="mt-0.5 max-w-[72ch] text-xs text-muted">
              {m.volume.note}
              {m.volume.method ? ` ${m.volume.method}` : ''}
            </p>
          )}
          {!splits(measure) && (
            <p data-testid="treemap-unsplit" className="mt-0.5 max-w-[72ch] text-xs text-muted">
              By people, big narratives aren’t split into their cultural ones: one creator can take part in several, so their people don’t add up. Graduations shows the split.
            </p>
          )}
          {splits(measure) && perPerson && (
            <p data-testid="treemap-unsplit" className="mt-0.5 max-w-[72ch] text-xs text-muted">
              Coloured by SOL per person, big narratives aren’t split into their cultural ones: their people don’t add up. The numbers below list each one.
            </p>
          )}
        </div>
        {modes.length > 1 && (
          <div className="flex items-center gap-2 text-xs">
            <span className="text-muted">Colour</span>
            <div className="flex rounded-[3px] border border-line" role="group" aria-label="Colour">
              {modes.map((x) => (
                <button key={x.key} type="button" aria-pressed={mode === x.key} data-colour-mode={x.key} onClick={() => setColour(x.key)} className={`px-2.5 py-1 ${mode === x.key ? 'bg-ink text-bg' : 'text-muted hover:text-ink'}`}>
                  {x.words}
                </button>
              ))}
            </div>
          </div>
        )}
      </div>
      <div ref={ref} className="relative w-full" style={{ height }}>
        {width > 0 && total > 0 && (
          <svg
            width={width}
            height={height}
            role="img"
            aria-label={`Treemap of narratives by ${MEASURE_WORDS[measure].toLowerCase()}, ${windowWords(days)}: ${tiles
              .slice()
              .sort((a, b) => b.value - a.value)
              .slice(0, 8)
              .map((t) => `${t.label} ${pctWords(t.share)}`)
              .join(', ')}`}
            className="block cursor-pointer outline-none focus-visible:outline-2 focus-visible:outline-offset-2"
            {...marks.keys}
            onKeyDown={onKey}
            onPointerLeave={() => marks.set(null)}
          >
            {groups.map((g) => {
              if (!g.header) return null
              const big = g.big
              const how = broad
                ? breadthShort(byBreadth.get(big.tag.slug)).toLowerCase()
                : perPerson
                ? big.per_person != null
                  ? `${solWords(big.per_person)}/person`
                  : 'per person not known'
                : survival
                  ? big.known_1h >= LASTED_MIN
                    ? aliveWords(big.alive_1h, big.known_1h)
                    : 'too few looked at'
                  : momentumWords(big.momentum[measure], prevValue(big, measure) <= 0)
              const head = fitLabel(`${big.tag.label} · ${valueWords(value(big, measure), measure)} · ${how}`, g.header.w - 24)
              return (
                <g key={`h-${big.tag.slug}`} data-group={big.tag.slug} onClick={() => (location.hash = tagHref(big.tag.slug))}>
                  <rect x={g.header.x + GAP / 2} y={g.header.y + GAP / 2} width={Math.max(0, g.header.w - GAP)} height={HEADER - GAP} rx={4} fill="var(--color-surface)" />
                  <circle cx={g.header.x + 10} cy={g.header.y + HEADER / 2} r={4} fill={big.tag.color ?? 'var(--color-muted)'} />
                  {head && (
                    <text x={g.header.x + 18} y={g.header.y + HEADER / 2 + 4} fontSize={11} fontWeight={600} fill="var(--color-ink)">
                      {head}
                    </text>
                  )}
                </g>
              )
            })}
            {tiles.map((t, i) => {
              const r = t.rect
              const x = r.x + GAP / 2
              const y = r.y + GAP / 2
              const w = Math.max(0, r.w - GAP)
              const h = Math.max(0, r.h - GAP)
              const name = h >= 18 ? fitLabel(t.label, w - 10) : null
              const val = h >= 34 && name ? fitLabel(valueWords(t.value, measure), w - 10) : null
              const cls = classOf(t)
              const third = broad
                ? cls === 'broad' || cls === 'some' || cls === 'few'
                  ? halfWords(byBreadth.get(t.slug)?.nakamoto ?? null)
                  : 'not known'
                : perPerson
                  ? t.perPerson == null
                    ? 'per person not known'
                    : `${solWords(t.perPerson)}/person`
                  : survival
                    ? t.sbin == null
                      ? 'too few looked at'
                      : aliveWords(t.alive, t.known)
                    : t.isNew
                      ? 'new'
                      : momentumWords(t.momentum, false)
              const mv = h >= 50 && name ? fitLabel(third, w - 10) : null
              const ink = broad ? breadthInk(cls, dark) : perPerson ? pInk(t.ppBin) : survival ? sInk(t.sbin) : binInk(t.bin)
              const fill = broad ? breadthFill(cls) : perPerson ? pFill(t.ppBin) : survival ? sFill(t.sbin) : binFill(t.bin)
              // An outlined block (too few looked at, or not known) keeps a hairline; the active block a 2 px ring.
              const stroke = i === marks.active ? 'var(--color-ink)' : fill === 'none' ? 'var(--c-axis)' : 'none'
              return (
                <g
                  key={`${t.slug}${t.rest ? '-rest' : ''}`}
                  data-tile={t.slug}
                  data-rest={t.rest || undefined}
                  data-colour={coloured}
                  data-bin={survival || perPerson || broad ? undefined : t.bin}
                  data-sbin={survival ? (t.sbin ?? 'few') : undefined}
                  data-pbin={perPerson ? (t.ppBin ?? 'none') : undefined}
                  data-breadth={cls ?? 'unknown'}
                  onPointerMove={() => marks.set(i)}
                  onClick={() => open(t)}
                >
                  <rect x={x + (fill === 'none' ? 0.5 : 0)} y={y + (fill === 'none' ? 0.5 : 0)} width={Math.max(0, w - (fill === 'none' ? 1 : 0))} height={Math.max(0, h - (fill === 'none' ? 1 : 0))} rx={4} fill={fill === 'none' ? 'var(--c-surface)' : fill} stroke={stroke} strokeWidth={i === marks.active ? 2 : 1} />
                  {name && (
                    <text x={x + 6} y={y + 15} fontSize={12} fontWeight={600} fill={ink}>
                      {name}
                    </text>
                  )}
                  {val && (
                    <text x={x + 6} y={y + 30} fontSize={11} fill={ink} className="num">
                      {val}
                    </text>
                  )}
                  {mv && (
                    <text x={x + 6} y={y + 45} fontSize={11} fontWeight={600} fill={ink} className="num">
                      {mv}
                    </text>
                  )}
                </g>
              )
            })}
          </svg>
        )}
        {width > 0 && total === 0 && (
          <div className="flex flex-col gap-1 py-6 text-sm text-muted" data-testid="treemap-empty">
            <p>
              {measure === 'volume' ? `No volume read in ${windowWords(days)} yet.` : measure === 'pool_sol' ? `No pools looked at in ${windowWords(days)} yet.` : `Nobody counted in ${windowWords(days)} yet.`}
            </p>
            {measure === 'volume' && m.compare.volumeWords && <p className="text-xs">{m.compare.volumeWords}</p>}
          </div>
        )}
        {active && (
          <Tooltip
            x={active.rect.x + active.rect.w / 2}
            y={active.rect.y + Math.min(active.rect.h / 2, 40)}
            width={width}
            title={active.label}
            rows={[
              { label: MEASURE_WORDS[measure], value: fmt(active.value) },
              { label: 'Share of Pump', value: pctWords(active.share) },
              ...(perPerson
                ? [
                    { label: 'SOL per person', value: active.perPerson == null ? (active.rest ? 'not split by people' : 'not known') : solWords(active.perPerson) },
                    { label: 'Against Pump overall', value: active.perPersonX == null ? '–' : `${Math.round(active.perPersonX * 10) / 10}×` },
                  ]
                : survival || (broad && !comparable)
                  ? [
                      { label: 'Alive at 1 hour', value: active.known > 0 ? `${num(active.alive)} of ${num(active.known)} (${aliveWords(active.alive, active.known).replace(' alive', '')})` : 'none looked at' },
                      { label: 'Against Pump overall', value: active.sbin == null ? 'too few to say' : pointsWords(active.alive, active.known, pumpLasted) },
                    ]
                  : [
                      { label: beforeWords(days).replace(/^the /, 'The '), value: active.isNew ? NEW_BEFORE[measure] : pctWords(active.share_prev) },
                      { label: 'Share moved', value: active.isNew ? 'new' : momentumWords(active.momentum, false) },
                    ]),
              ...(volumeShown && measure !== 'volume' ? [{ label: 'Volume', value: solWords(active.volume) }] : []),
              ...(volumeShown && !perPerson ? [{ label: 'SOL per person', value: active.perPerson == null ? (active.rest ? 'not split by people' : '–') : perPersonWords(active.perPerson, active.perPersonX) }] : []),
              ...(active.stage ? [{ label: 'Stage', value: STAGE_WORDS[active.stage] }] : []),
              ...(breadth ? [{ label: 'Breadth', value: breadthSaid(active) }] : []),
            ]}
          />
        )}
        {active && <Said>{said(active)}</Said>}
      </div>
      {broad ? (
        <ul data-testid="treemap-legend" data-colour="breadth" className="flex flex-wrap gap-x-3 gap-y-1 text-xs text-muted" aria-label="Colour: how broad its early buying is">
          {BREADTH_BINS.map((b) => (
            <li key={b} className="flex items-center gap-1.5">
              <Key color={breadthFill(b === 'unknown' ? null : b)} shape="rect" />
              <span>{LEGEND_WORDS[b]}</span>
            </li>
          ))}
        </ul>
      ) : (
        <ul
          data-testid="treemap-legend"
          data-colour={coloured}
          className="flex flex-wrap gap-x-3 gap-y-1 text-xs text-muted"
          aria-label={
            perPerson
              ? `Colour: SOL traded per person against Pump overall’s${pumpPP != null ? ` (${solWords(pumpPP)})` : ''}`
              : survival
                ? `Colour: its coins alive at 1 hour against Pump overall${pumpLasted != null ? ` (${pctWords(pumpLasted)})` : ''}`
                : 'Colour: how its share moved'
          }
        >
          {survival && <li className="font-medium text-ink">Alive at 1 hour against Pump overall{pumpLasted != null ? ` (${pctWords(pumpLasted)})` : ''}:</li>}
          {perPerson && <li className="font-medium text-ink">SOL traded per person against Pump overall’s{pumpPP != null ? ` (${solWords(pumpPP)})` : ''}:</li>}
          {perPerson &&
            SEQ_BINS.map((b) => (
              <li key={`p${b}`} className="flex items-center gap-1.5">
                <Key color={seqFill(b)} shape="rect" />
                <span>{PER_PERSON_BIN_WORDS[b]}</span>
              </li>
            ))}
          {perPerson && (
            <li className="flex items-center gap-1.5">
              <Key color="var(--c-axis)" shape="hollow" />
              <span>Not known (nobody counted)</span>
            </li>
          )}
          {!perPerson &&
            BINS.map((b) => (
              <li key={b} className="flex items-center gap-1.5">
                <Key color={binFill(b)} shape="rect" />
                <span>{survival ? SURVIVAL_WORDS[b] : BIN_WORDS[b]}</span>
              </li>
            ))}
          {survival && (
            <li className="flex items-center gap-1.5">
              <Key color="var(--c-axis)" shape="hollow" />
              <span>{TOO_FEW_WORDS}</span>
            </li>
          )}
        </ul>
      )}
      {high.length > 0 && (
        <ul data-testid="treemap-per-person" className="flex flex-col gap-0.5 text-xs text-muted">
          {high.map((n) => (
            <li key={n.tag.slug}>
              <span className="font-medium text-ink">{n.tag.label}</span>: {n.per_person_words}
            </li>
          ))}
        </ul>
      )}
      <details className="text-xs">
        <summary className="cursor-pointer text-muted">The numbers</summary>
        <div className="scroll-x mt-1 overflow-x-auto">
          <table className="w-full min-w-[34rem]">
            <thead className="text-left text-muted">
              <tr>
                <th className="py-0.5 pr-3 font-normal">Narrative</th>
                <th className="py-0.5 pr-3 text-right font-normal">{MEASURE_WORDS[measure]}</th>
                <th className="py-0.5 pr-3 text-right font-normal">Share of Pump</th>
                {!comparable ? (
                  <>
                    <th className="py-0.5 pr-3 text-right font-normal">Alive at 1 h</th>
                    <th className="py-0.5 pr-3 text-right font-normal">Against Pump</th>
                  </>
                ) : (
                  <>
                    <th className="py-0.5 pr-3 text-right font-normal">{beforeWords(days).replace(/^the /, 'The ')}</th>
                    <th className="py-0.5 pr-3 text-right font-normal">Moved</th>
                  </>
                )}
                {volumeShown && measure !== 'volume' && <th className="py-0.5 pr-3 text-right font-normal">Volume</th>}
                {volumeShown && <th className="py-0.5 pr-3 text-right font-normal">SOL per person</th>}
                <th className="py-0.5 font-normal">Stage</th>
                {breadth && <th className="py-0.5 pl-3 font-normal">Breadth</th>}
              </tr>
            </thead>
            <tbody className="num">
              {rows.map((n) => (
                <tr key={n.tag.slug} className="border-t border-line">
                  <td className="py-0.5 pr-3">
                    <a href={tagHref(n.tag.slug)}>{n.tag.label}</a>
                    {n.kind === 'culture' && <span className="text-muted"> (cultural)</span>}
                  </td>
                  <td className="py-0.5 pr-3 text-right">{fmt(value(n, measure))}</td>
                  <td className="py-0.5 pr-3 text-right">{pctWords(n.share[measure])}</td>
                  {!comparable ? (
                    <>
                      <td className="py-0.5 pr-3 text-right">{n.known_1h ? `${num(n.alive_1h)} of ${num(n.known_1h)}` : '–'}</td>
                      <td className="py-0.5 pr-3 text-right">{n.known_1h >= LASTED_MIN ? pointsWords(n.alive_1h, n.known_1h, pumpLasted) : 'too few'}</td>
                    </>
                  ) : (
                    <>
                      <td className="py-0.5 pr-3 text-right">{prevValue(n, measure) > 0 ? pctWords(n.share_prev[measure]) : '–'}</td>
                      <td className="py-0.5 pr-3 text-right">{momentumWords(n.momentum[measure], prevValue(n, measure) <= 0)}</td>
                    </>
                  )}
                  {volumeShown && measure !== 'volume' && <td className="py-0.5 pr-3 text-right">{solWords(n.volume)}</td>}
                  {volumeShown && (
                    <td className="py-0.5 pr-3 text-right" data-per-person={n.per_person_high || undefined}>
                      {perPersonWords(n.per_person, n.per_person_x)}
                    </td>
                  )}
                  <td className="py-0.5">{n.stage ? STAGE_WORDS[n.stage] : '–'}</td>
                  {breadth && <td className="py-0.5 pl-3">{breadthShort(byBreadth.get(n.tag.slug))}</td>}
                </tr>
              ))}
            </tbody>
          </table>
        </div>
      </details>
      <Attribution sources={volumeShown ? ['coingecko', 'solana'] : ['solana']} />
    </section>
  )
}

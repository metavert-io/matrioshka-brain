// Exploring narratives (item 25): `#/narratives`, the index ranked by the
// people who took part (filters: big narrative, stage, culture-linked,
// code-backed), and `#/narratives/<slug>`, one narrative: what it is, its
// stage and why, who took part this week against Pump overall, day by day,
// survival against Pump, its culture timeline (hidden when that
// endpoint answers 404 or has no signals), its coins with their substance
// labels (carried on the page's own answer) and its coins by substance class
// (hidden until one is checked), the market's sector, related
// narratives, "Ask about it" ("Tell me about #tag" in Ask) and "Share" (the
// narrative's card for the day, ShareNarrative.tsx). The code-backed filter
// reads the ranking's own counts. Loaded on demand.
// The index draws them too (the window switch above
// scopes all but the weather): where the activity is (the treemap, at the
// top), the leaderboard with movement (Leaderboard.tsx), the narrative map
// (a bubble per narrative) and the narrative weather (28 days of the big
// narratives' shares); each hidden when its read answers 404. Under the
// header, the link to Culture vs Pump (`#/narratives/culture`, Culture vs Pump's page,
// cvp/CultureVsPump.tsx; "culture" is a reserved slug no tag takes).
// Narrative breadth (breadth/): the leaderboard's Breadth column,
// the treemap's Breadth colour, the week's coordinated-buying alerts under
// the emerging ones, "Where buyers went" (flows between narratives) after
// the leaderboard, and a narrative's "Who's moving it" after who took part;
// each hidden when its read answers 404.
// Everything from outside is drawn as text.
// Loading: a first read shows skeletons shaped like what's
// coming under the page's words (Skeleton.tsx: the treemap, the
// leaderboard, the charts, a narrative's page); a new window keeps the
// last one on screen, dimmed and busy, until it answers.
// More ways to size them (views.ts): a size switch above
// the treemap scopes it and the leaderboard (people, volume, SOL still in
// pools, graduations; the ranking is read by it, `by`); the choice carries
// to a narrative's page (this tab's session), where its coins are drawn as a
// treemap of their own (CoinTreemap.tsx).
import { useCallback, useEffect, useMemo, useState, type ReactNode } from 'react'
import { Attribution, Notice, PageHeader } from '../../components/ui'
import { cantLoad } from '../../states'
import { openAsk } from '../ask/ask'
import { buttonShown } from '../ask/ask'
import { useAskInfo } from '../ask/useAskInfo'
import { Spark } from '../ask/AskButton'
import { tagHref, type TagRef } from './tags'
import {
  FATE_WORDS,
  NO_FILTERS,
  STAGES,
  STAGE_WORDS,
  SUBSTANCE_WORDS,
  agoWords,
  aliveOf,
  askAbout,
  coinsWords,
  dayRange,
  filtered,
  linkedSlugs,
  narrativesApi,
  num,
  orderWords,
  peopleWords,
  recordWords,
  seriesOf,
  seriesSlots,
  shareOf,
  substanceShown,
  survivalWords,
  timeline,
  valueWords,
  type Alerts,
  type Culture,
  type Filters,
  type MarketRow,
  type Narrative,
  type Ranking,
  type Series,
  type Stage,
  type TagSubstance,
  type Window,
} from './narratives'
import { Chip } from './TagChips'
import { Leaderboard, StagePill } from './Leaderboard'
import { NarrativeMap } from './NarrativeMap'
import { NarrativeTreemap } from './NarrativeTreemap'
import { NarrativeWeather } from './NarrativeWeather'
import { ShareNarrative } from './ShareNarrative'
import { STAGE_COLOR, vizApi, type Movement, type Weather } from './viz'
import CultureVsPump, { CULTURE_PAGE, CvpLink } from '../cvp/CultureVsPump'
import { breadthApi, bySlug, type BreadthList, type BreadthOne } from '../breadth/breadth'
import { BreadthPanel, CampaignAlerts } from '../breadth/BreadthPanel'
import { RotationFlows } from '../breadth/RotationFlows'
import { ChartSkeleton, IndexSkeleton, Loading, NarrativeSkeleton, TreemapSkeleton } from './Skeleton'
import { CoinTreemap } from './CoinTreemap'
import { SIZE_BY, rememberBy, rememberedBy, type By } from './views'

export default function NarrativesView({ slug }: { slug: string | null }) {
  return slug === CULTURE_PAGE ? <CultureRoute /> : slug ? <NarrativePage key={slug} slug={slug} /> : <Index />
}

/** Culture vs Pump's address; a tag stored under that slug before it was reserved keeps its own page there. */
function CultureRoute() {
  const [tag, setTag] = useState(false)
  const onTag = useCallback(() => setTag(true), [])
  return tag ? <NarrativePage slug={CULTURE_PAGE} /> : <CultureVsPump onTag={onTag} />
}

const NOTE =
  'What the coins with real trading are about, ranked by the people who took part: distinct creators (copies by one creator, or by wallets one wallet funded, count once) plus organic buyers in each coin’s first hour after graduating. Never launch counts, which are easy to fake. Facts from Solana, not advice.'

function Toggle({ on, onClick, children, testid }: { on: boolean; onClick: () => void; children: ReactNode; testid?: string }) {
  return (
    <button type="button" aria-pressed={on} data-testid={testid} onClick={onClick} className={`cursor-pointer rounded-full border px-2.5 py-0.5 text-xs ${on ? 'border-ink bg-ink text-bg' : 'border-line text-ink hover:bg-surface'}`}>
      {children}
    </button>
  )
}

/** A read keyed by `key` (a new key reads again; until it answers, nothing, or with `keep` the last key's answer,
 * `busy`, so a page already drawn stays on screen while the next one loads). */
function useRead<T>(key: string, load: (key: string) => Promise<T>, keep = false): { data: T | undefined; error: string | null; busy: boolean } {
  const [s, setS] = useState<{ key: string; data: T | undefined; error: string | null } | null>(null)
  useEffect(() => {
    let live = true
    load(key).then(
      (data) => live && setS({ key, data, error: null }),
      (e: Error & { status?: number }) => live && setS({ key, data: undefined, error: e.status === 404 ? 'off' : e.message }),
    )
    return () => {
      live = false
    }
  }, [key, load])
  if (s && s.key === key) return { ...s, busy: false }
  // A failed read of another key is never kept under this one.
  return keep && s && !s.error ? { data: s.data, error: null, busy: true } : { data: undefined, error: null, busy: !!s }
}

/** The leaderboard's region, by its measure. */
const BOARD_LABEL: Record<By, string> = { people: 'Narratives by people', volume: 'Narratives by volume', pool_sol: 'Narratives by SOL in pools', graduations: 'Narratives by graduations' }

/** The ranking's read, keyed `<days>:<by>`. */
const loadRanking = (key: string) => {
  const [days, by] = key.split(':')
  return narrativesApi.ranking(Number(days), (by || 'people') as By)
}
const loadNarrative = (slug: string) => narrativesApi.narrative(slug)
const loadMovement = (days: string) => vizApi.movement(Number(days))
const loadBreadth = (days: string) => breadthApi.list(Number(days))
const loadBreadthOne = (slug: string) => breadthApi.one(slug, 7)

// ---- the index ----

function Index() {
  const [days, setDays] = useState(7)
  const [by, setByState] = useState<By>(rememberedBy)
  const setBy = (k: By) => {
    setByState(k)
    rememberBy(k)
  }
  const [f, setF] = useState<Filters>(NO_FILTERS)
  const { data: r, error, busy: rBusy } = useRead<Ranking>(`${days}:${by}`, loadRanking, true)
  const { data: movement, busy: mBusy } = useRead<Movement | null>(String(days), loadMovement, true)
  const { data: breadth } = useRead<BreadthList | null>(String(days), loadBreadth)
  const breadthRows = useMemo(() => (breadth ? bySlug(breadth) : null), [breadth])
  const busy = rBusy || mBusy
  // Each read keeps its last window until the new one answers, so for a moment the ranking and the movement can be of
  // different windows: the leaderboard never pairs them (no places moved, no momentum sort; review F4), and the line
  // about Pump overall waits until the ranking is of the window picked.
  const paired = r && movement && movement.days === r.days ? movement : null
  // undefined: still reading; null: nothing to draw (or a brain without it).
  const [weather, setWeather] = useState<Weather | null | undefined>(undefined)
  const [alerts, setAlerts] = useState<Alerts | null>(null)
  const [market, setMarket] = useState<MarketRow[] | null>(null)
  const [linked, setLinked] = useState<Set<string> | null>(null)
  const [now] = useState(() => Date.now())
  useEffect(() => {
    let live = true
    void narrativesApi.alerts(168).then((v) => live && setAlerts(v))
    void narrativesApi.market().then((v) => live && setMarket(v))
    void vizApi.weather(28).then((v) => live && setWeather(v))
    // Culture-linked needs the culture radar's trends: the filter shows once they answer.
    void narrativesApi.trends(168).then((t) => live && setLinked(t && t.length ? linkedSlugs(t) : null))
    return () => {
      live = false
    }
  }, [])
  // Code-backed: the ranking carries each narrative's coins by class; the
  // filter shows once some coin in the window has been checked.
  const substanceOn = r ? substanceShown(r) : false
  const bigs: TagRef[] = useMemo(() => (r ? r.narratives.filter((n) => n.kind === 'big').map((n) => n.tag) : []), [r])
  const list = r ? filtered(r.narratives, { ...f, code: f.code && substanceOn }, linked) : []
  // Culture match reads the culture radar, whose sources include CoinGecko's trending list: credited beside the board.
  const matched = r ? r.narratives.some((n) => n.culture_match) : false
  // The sizes the brain answers (an older brain: people and graduations alone); the board follows the ranking's own.
  const sizes = SIZE_BY.filter((x) => !movement || movement.available[x.key])
  const boardBy: By = r?.measured.by ?? 'people'
  const volumeShown = !!r && boardBy === 'volume' && r.measured.credited
  const total = r ? (boardBy === 'people' ? r.pump.participation : boardBy === 'graduations' ? r.pump.graduations : boardBy === 'volume' ? (r.measured.pump.volume ?? 0) : (r.measured.pump.pool_sol ?? 0)) : 0
  return (
    <>
      <PageHeader title="Narratives" note={NOTE}>
        <div className="flex rounded-[3px] border border-line text-xs" role="group" aria-label="Window">
          {[1, 7, 28].map((d) => (
            <button key={d} type="button" aria-pressed={days === d} onClick={() => setDays(d)} className={`px-2.5 py-1 ${days === d ? 'bg-ink text-bg' : 'text-muted hover:text-ink'}`}>
              {d === 1 ? '24 hours' : `${d} days`}
            </button>
          ))}
        </div>
      </PageHeader>
      <CvpLink />
      {alerts && alerts.alerts.length > 0 && (
        <section data-testid="narrative-alerts" aria-label="Emerging trends" className="flex flex-col gap-1.5">
          <h2 className="text-sm font-medium">Emerging this week</h2>
          <ul className="flex flex-col gap-1.5">
            {alerts.alerts.map((a) => (
              <li key={a.id} className="flex flex-wrap items-baseline gap-x-2 gap-y-1 rounded-[3px] border-l-2 bg-card px-3 py-2 text-sm" style={{ borderColor: a.tag.color ?? 'var(--color-accent)' }}>
                <Chip t={a.tag} />
                <a href={a.page} className="min-w-0 flex-1 no-underline hover:underline" style={{ color: 'var(--color-ink)' }}>
                  {a.words}
                </a>
                <span className="text-xs text-muted tabular-nums">{agoWords(a.at, now)}</span>
              </li>
            ))}
          </ul>
          {alerts.rule && <p className="text-xs text-muted">{alerts.rule}</p>}
        </section>
      )}
      {breadth && breadth.campaigns.length > 0 && <CampaignAlerts alerts={breadth.campaigns} now={now} />}
      {error === 'off' ? (
        <Notice state="empty">Narratives aren’t on for this brain yet.</Notice>
      ) : error ? (
        <Notice state="error">{cantLoad('the narratives', error)}</Notice>
      ) : !r ? (
        <Loading words="Reading the narratives…" testid="narratives-loading">
          <IndexSkeleton />
        </Loading>
      ) : (
        <div data-testid="narratives-index" aria-busy={busy} className={`flex flex-col gap-6 transition-opacity ${busy ? 'opacity-60' : ''}`}>
          {sizes.length > 1 && (
            <div className="flex flex-wrap items-center gap-2 text-xs" data-testid="size-by">
              <span className="text-muted">Size by</span>
              <div className="flex flex-wrap rounded-[3px] border border-line" role="group" aria-label="Size by">
                {sizes.map((x) => (
                  <button key={x.key} type="button" aria-pressed={by === x.key} data-by={x.key} onClick={() => setBy(x.key)} className={`px-2.5 py-1 ${by === x.key ? 'bg-ink text-bg' : 'text-muted hover:text-ink'}`}>
                    {x.words}
                  </button>
                ))}
              </div>
              <span className="text-muted">The treemap and the leaderboard.</span>
            </div>
          )}
          {movement === undefined ? (
            <Loading words="Drawing where the activity is…" testid="treemap-loading">
              <TreemapSkeleton />
            </Loading>
          ) : (
            movement && movement.narratives.length > 0 && <NarrativeTreemap m={movement} by={movement.available[by] ? by : 'people'} breadth={breadth ?? null} />
          )}
          <section aria-label={BOARD_LABEL[boardBy]} data-by={boardBy} className="flex flex-col gap-3 rounded-[4px] border border-line bg-card p-4 sm:p-5">
            <h2 className="text-base font-medium">Leaderboard</h2>
            <div className="flex flex-col gap-2" data-testid="narrative-filters">
              <div className="flex flex-wrap items-center gap-1.5" role="group" aria-label="Big narrative">
                <Toggle on={!f.big} onClick={() => setF({ ...f, big: null })}>
                  All
                </Toggle>
                {bigs.map((b) => (
                  <Toggle key={b.slug} on={f.big === b.slug} onClick={() => setF({ ...f, big: f.big === b.slug ? null : b.slug })}>
                    <span aria-hidden="true" className="mr-1 inline-block size-1.5 rounded-full align-middle" style={{ background: b.color ?? 'currentColor' }} />
                    {b.label}
                  </Toggle>
                ))}
              </div>
              <div className="flex flex-wrap items-center gap-1.5" role="group" aria-label="Stage">
                {STAGES.map((s) => (
                  <Toggle key={s} on={f.stage === s} onClick={() => setF({ ...f, stage: f.stage === s ? null : s })}>
                    {STAGE_WORDS[s]}
                  </Toggle>
                ))}
                {linked && (
                  <Toggle testid="filter-culture" on={f.culture} onClick={() => setF({ ...f, culture: !f.culture })}>
                    Culture-linked
                  </Toggle>
                )}
                {substanceOn && (
                  <Toggle testid="filter-code" on={f.code} onClick={() => setF({ ...f, code: !f.code })}>
                    Code-backed
                  </Toggle>
                )}
              </div>
            </div>
            {r.narratives.length === 0 ? (
              <Notice state="empty">No coins with real trading have been read in this window yet. The brain reads what each graduate is about within minutes and counts the people who take part.</Notice>
            ) : list.length === 0 ? (
              <Notice state="empty">No narrative matches these filters.</Notice>
            ) : (
              <Leaderboard list={list} movement={paired} total={total} bigs={bigs} days={r.days} by={boardBy} breadth={breadthRows} />
            )}
            {r.days === days && (
              <p className="text-xs text-muted" data-testid="pump-overall">
                Pump overall, {r.days === 1 ? 'last 24 hours' : `last ${r.days} days`}: {num(r.pump.participation)} people ({peopleWords(r.pump)}), {coinsWords(r.pump)}
                {survivalWords(r.pump.survival['1h']) ? `, ${survivalWords(r.pump.survival['1h'])} at 1 hour` : ''}.
              </p>
            )}
            {r.pump.read_later && (
              <p className="text-xs text-muted" data-testid="read-later-window">
                {r.pump.read_later}
              </p>
            )}
            {boardBy === 'volume' && (
              <p className="text-xs text-muted" data-testid="board-volume-note">
                {r.measured.note} {r.measured.method ?? ''} {r.measured.words ?? ''}
              </p>
            )}
            <Attribution sources={matched || volumeShown ? ['coingecko', 'solana'] : ['solana']} />
          </section>
          <RotationFlows />
          {movement === undefined ? (
            <Loading words="Drawing the narrative map…" testid="map-loading">
              <ChartSkeleton testid="map" />
            </Loading>
          ) : (
            movement && movement.narratives.length > 0 && <NarrativeMap m={movement} />
          )}
          {weather === undefined ? (
            <Loading words="Reading 28 days of narrative weather…" testid="weather-loading">
              <ChartSkeleton testid="weather" height={280} marks="area" />
            </Loading>
          ) : (
            weather && <NarrativeWeather w={weather} />
          )}
        </div>
      )}
      {market && market.length > 0 && <MarketCard rows={market} />}
    </>
  )
}

const RELATION: Record<string, string> = { leading: 'Pump first', pump_only: 'Pump alone', following: 'Market first', together: 'Together', unclear: 'Unclear', no_sector: 'No sector' }

function MarketCard({ rows, only }: { rows: MarketRow[]; only?: string }) {
  const shown = only ? rows.filter((r) => r.tag.slug === only) : rows
  if (!shown.length) return null
  return (
    <section data-testid="narrative-market" aria-label="Pump against the market" className="flex flex-col gap-2 rounded-[4px] border border-line bg-card p-4 sm:p-5">
      <h2 className="text-base font-medium">Pump against the market</h2>
      <p className="text-sm text-muted">Each big narrative’s share of the people on Pump this week, next to its sector’s move in the wider market (CoinGecko’s categories).</p>
      <ul className="flex flex-col divide-y divide-line text-sm">
        {shown.map((m) => (
          <li key={m.tag.slug} className="flex flex-wrap items-baseline gap-x-4 gap-y-1 py-2">
            <span className="w-44 shrink-0">
              <Chip t={m.tag} />
            </span>
            <span className="num w-40">
              {m.share_pct}% of Pump <span className="text-xs text-muted">(was {m.share_before_pct}%)</span>
            </span>
            <span className="w-44 text-xs text-muted">{m.sector ? `${m.sector.names.join(', ') || 'Its sector'}${m.sector.move_7d_pct != null ? `: ${m.sector.move_7d_pct > 0 ? '+' : ''}${m.sector.move_7d_pct}% in 7 days` : ''}` : 'No market sector'}</span>
            <span className="min-w-0 basis-full sm:flex-1 sm:basis-0">
              <span className="mr-2 text-xs font-medium">{RELATION[m.relation] ?? m.relation}</span>
              <span className="text-muted">{m.words}</span>
            </span>
          </li>
        ))}
      </ul>
      <Attribution sources={['coingecko', 'solana']} />
    </section>
  )
}

// ---- one narrative ----

function Stat({ label, value, note }: { label: string; value: ReactNode; note?: ReactNode }) {
  return (
    <div className="flex flex-col gap-0.5 rounded-[3px] border border-line p-3">
      <span className="text-xs text-muted">{label}</span>
      <span className="num text-xl font-medium">{value}</span>
      {note && <span className="text-xs text-muted">{note}</span>}
    </div>
  )
}

function NarrativePage({ slug }: { slug: string }) {
  const { data: n, error } = useRead<Narrative | null>(slug, loadNarrative)
  const { data: breadthOne } = useRead<BreadthOne | null>(slug, loadBreadthOne)
  const [now] = useState(() => Date.now())
  // undefined: still reading (a skeleton where its timeline goes); null: none to show.
  const [culture, setCulture] = useState<Culture | null | undefined>(undefined)
  const [substance, setSubstance] = useState<TagSubstance | null>(null)
  const [market, setMarket] = useState<MarketRow[] | null>(null)
  const info = useAskInfo()
  useEffect(() => {
    let live = true
    void narrativesApi.culture(slug).then((v) => live && setCulture(v))
    void narrativesApi.tagSubstance(slug).then((v) => live && setSubstance(v))
    void narrativesApi.market().then((v) => live && setMarket(v))
    return () => {
      live = false
    }
  }, [slug])
  // A merged tag's address leads to the tag it went into.
  useEffect(() => {
    if (n?.status === 'merged') location.replace(tagHref(n.merged_into))
  }, [n])
  const back = (
    <a href="#/narratives" className="text-sm">
      ‹ All narratives
    </a>
  )
  if (error || n === null)
    return (
      <>
        {back}
        <PageHeader title="Narrative" />
        {error && error !== 'off' ? <Notice state="error">{cantLoad('this narrative', error)}</Notice> : <Notice state="empty">No narrative goes by that address. It may have been retired.</Notice>}
      </>
    )
  if (!n)
    return (
      <>
        {back}
        <PageHeader title="Narrative" />
        <Loading words="Reading the narrative…" testid="narrative-loading">
          <NarrativeSkeleton />
        </Loading>
      </>
    )
  if (n.status === 'merged')
    return (
      <>
        {back}
        <PageHeader title="Narrative" />
        <Notice state="empty">
          This tag was merged into another: <a href={tagHref(n.merged_into)}>open it</a>.
        </Notice>
      </>
    )
  if (n.status === 'retired')
    return (
      <>
        {back}
        <PageHeader title="Narrative" />
        <Notice state="empty">This narrative tag was retired by the site’s owner.</Notice>
      </>
    )
  const w = n.week
  const parent = n.kind === 'culture' ? n.related[0] : null
  const sectorSlug = n.kind === 'big' ? n.tag.slug : n.tag.parent
  return (
    <>
      {back}
      <PageHeader
        title={
          <span className="inline-flex flex-wrap items-center gap-3">
            <span aria-hidden="true" className="inline-block size-3 rounded-full" style={{ background: n.tag.color ?? 'var(--color-muted)' }} />
            {n.tag.label}
          </span>
        }
        note={n.description || undefined}
      >
        <StagePill stage={n.stage?.stage} />
        <ShareNarrative slug={n.tag.slug} label={n.tag.label} />
        {buttonShown(info) && (
          <button type="button" data-testid="narrative-ask" onClick={() => openAsk({ question: askAbout(n.tag.slug) })} className="inline-flex items-center gap-1.5 rounded-lg border border-line px-3 py-1.5 text-sm hover:bg-card">
            <Spark className="h-3.5 w-3.5" />
            Ask about it
          </button>
        )}
      </PageHeader>
      <p className="flex flex-wrap items-center gap-2 text-sm text-muted">
        {parent ? (
          <>
            A cultural tag in <Chip t={parent} />
          </>
        ) : (
          <>A big narrative</>
        )}
        {n.aliases.length > 0 && <span>· Also goes by {n.aliases.join(', ')}</span>}
      </p>

      <section aria-label="Who took part" className="flex flex-col gap-3 rounded-[4px] border border-line bg-card p-4 sm:p-5">
        <h2 className="text-base font-medium">Who took part, last 7 days</h2>
        <div className="grid grid-cols-2 gap-2 sm:grid-cols-4">
          <Stat label="People" value={num(w.participation)} note={shareOf(w.participation, n.pump_week.participation) != null ? `${shareOf(w.participation, n.pump_week.participation)}% of everyone on Pump` : undefined} />
          <Stat label="Creators" value={num(w.creators)} note="one creator’s copies count once" />
          <Stat label="First-hour buyers" value={num(w.buyers)} note="snipers and same-funder groups left out" />
          <Stat label="Coins" value={num(w.coins)} note={`${num(w.graduations)} graduated`} />
        </div>
        {n.stage && (
          <p className="text-sm" data-testid="narrative-stage">
            {n.stage.words}
          </p>
        )}
        <StageStrip stages={n.stages} />
        <p className="text-xs text-muted">{n.participation}</p>
        <DayBars days={n.days} color={n.tag.color} until={n.stage?.day || null} />
        <Attribution sources={['solana']} />
      </section>

      {breadthOne && <BreadthPanel b={breadthOne} />}
      <CoinTreemap slug={n.tag.slug} label={n.tag.label} />

      <SurvivalCard n={n} />

      {culture === undefined ? (
        <Loading words="Reading its culture timeline…" testid="culture-loading">
          <ChartSkeleton testid="culture" height={160} marks="none" />
        </Loading>
      ) : (
        culture && <CultureCard c={culture} />
      )}

      <section aria-label="Its coins" className="flex flex-col gap-2 rounded-[4px] border border-line bg-card p-4 sm:p-5">
        <h2 className="text-base font-medium">Its coins</h2>
        <p className="text-xs text-muted">Each line sums up what the coin says it’s about (its own name, description and picture), not the site’s view of it.</p>
        {n.coins.length === 0 ? (
          <Notice state="empty">No coins with real trading in this narrative yet.</Notice>
        ) : (
          <ul className="flex flex-col divide-y divide-line">
            {n.coins.map((c) => {
              return (
                <li key={c.mint} data-coin={c.mint} className="flex flex-wrap items-baseline gap-x-3 gap-y-1 py-2 text-sm">
                  <a href={`#/check/${c.mint}`} className="w-28 shrink-0 font-medium">
                    {c.symbol ? `$${c.symbol}` : `${c.mint.slice(0, 4)}…${c.mint.slice(-4)}`}
                  </a>
                  <span className="min-w-0 flex-1 basis-56" title={c.about ? 'What the coin says it’s about' : undefined}>
                    {c.about ?? <span className="text-muted">{c.name ?? ''}</span>}
                  </span>
                  <span className="text-xs text-muted">
                    {[
                      c.graduated ? 'graduated' : 'on its curve',
                      c.organic_buyers != null ? `${num(c.organic_buyers)} first-hour buyers` : c.buyers_state === 'pending' ? 'buyers not counted yet' : null,
                      c.at_1h ? `${FATE_WORDS[c.at_1h]} at 1 h` : null,
                      c.at_24h ? `${FATE_WORDS[c.at_24h]} at 24 h` : null,
                      agoWords(c.started_at, now),
                    ]
                      .filter(Boolean)
                      .join(' · ')}
                  </span>
                  {c.graduated && (
                    <a href={`#/forensics/coin/${c.mint}`} data-testid="narrative-forensics-link" className="text-xs">
                      Early buyers
                    </a>
                  )}
                  {c.substance && (
                    <span data-substance={c.substance} className="rounded-full border border-line px-1.5 text-[11px] text-muted" title="What backs it: from its own links and the code they point to">
                      {SUBSTANCE_WORDS[c.substance]}
                    </span>
                  )}
                  {c.read_later && (
                    <span data-testid="read-later" className="basis-full text-xs text-muted">
                      {c.read_later}
                    </span>
                  )}
                </li>
              )
            })}
          </ul>
        )}
        <p className="text-xs text-muted">Alive: its pool kept at least half the SOL it graduated with; dying: a tenth to a half; dead: less than a tenth.</p>
      </section>

      {substance && <SubstanceCard s={substance} />}

      {market && sectorSlug && <MarketCard rows={market} only={sectorSlug} />}
      {n.kind === 'big' && n.sector && n.sector.categories.length > 0 && (
        <p className="text-xs text-muted">Its market sector: CoinGecko’s {n.sector.categories.join(', ')}.</p>
      )}

      {n.related.length > 0 && (
        <section aria-label="Related narratives" className="flex flex-col gap-2">
          <h2 className="text-sm font-medium">{n.kind === 'big' ? 'Its cultural tags' : 'Its big narrative'}</h2>
          <div className="flex flex-wrap gap-1.5">
            {n.related.map((t) => (
              <Chip key={t.slug} t={t} />
            ))}
          </div>
        </section>
      )}
    </>
  )
}

/** The stage day by day: a strip of small squares (up to 8 weeks). */
function StageStrip({ stages }: { stages: { day: string; stage: Stage | null }[] }) {
  if (stages.length < 2) return null
  return (
    <div className="flex flex-col gap-1" data-testid="narrative-stages">
      <div className="flex flex-wrap gap-0.5" role="img" aria-label={`Its stage day by day: ${stages.map((s) => `${s.day} ${s.stage ?? 'too few coins'}`).join(', ')}`}>
        {stages.map((s) => (
          <span key={s.day} title={`${s.day}: ${s.stage ? STAGE_WORDS[s.stage] : 'too few coins'}`} className="inline-block h-3 w-3 rounded-[2px]" style={{ background: s.stage ? STAGE_COLOR[s.stage] : 'var(--color-line)' }} />
        ))}
      </div>
      <p className="flex flex-wrap gap-x-3 text-xs text-muted">
        {STAGES.map((s) => (
          <span key={s} className="inline-flex items-center gap-1">
            <span aria-hidden="true" className="inline-block size-2 rounded-[2px]" style={{ background: STAGE_COLOR[s] }} />
            {STAGE_WORDS[s]}
          </span>
        ))}
      </p>
    </div>
  )
}

/** People day by day: thin bars, a recessive baseline, and the numbers below. */
function DayBars({ days: some, color, until }: { days: { day: string; participation: number; coins: number; graduations: number }[]; color: string | null; until: string | null }) {
  if (!some.length) return null
  const days = dayRange(some, until)
  const top = Math.max(1, ...days.map((d) => d.participation))
  const W = 100
  const H = 32
  const bw = W / days.length
  return (
    <div className="flex flex-col gap-1">
      <h3 className="text-xs text-muted">People day by day (UTC)</h3>
      <svg viewBox={`0 0 ${W} ${H}`} preserveAspectRatio="none" className="block h-20 w-full" role="img" aria-label={`People day by day: ${days.map((d) => `${d.day} ${d.participation}`).join(', ')}`}>
        <line x1={0} y1={H - 0.25} x2={W} y2={H - 0.25} stroke="var(--c-axis)" strokeWidth={0.5} vectorEffect="non-scaling-stroke" />
        {days.map((d, i) => {
          const h = (d.participation / top) * (H - 2)
          return (
            <rect key={d.day} x={i * bw + bw * 0.15} y={H - h} width={bw * 0.7} height={h} fill={color ?? 'var(--c-s1)'} opacity={0.8}>
              <title>{`${d.day}: ${num(d.participation)} people, ${num(d.coins)} coins, ${num(d.graduations)} graduated`}</title>
            </rect>
          )
        })}
      </svg>
      <p className="flex justify-between text-xs text-muted">
        <span>{days[0].day}</span>
        <span>{days[days.length - 1].day}</span>
      </p>
      <details className="text-xs">
        <summary className="cursor-pointer text-muted">The numbers (days with coins; the others had none)</summary>
        <table className="mt-1 w-full">
          <thead className="text-left text-muted">
            <tr>
              <th className="py-0.5 pr-3 font-normal">Day</th>
              <th className="py-0.5 pr-3 text-right font-normal">People</th>
              <th className="py-0.5 pr-3 text-right font-normal">Coins</th>
              <th className="py-0.5 text-right font-normal">Graduated</th>
            </tr>
          </thead>
          <tbody className="num">
            {days.filter((d) => d.coins > 0 || d.participation > 0).map((d) => (
              <tr key={d.day} className="border-t border-line">
                <td className="py-0.5 pr-3">{d.day}</td>
                <td className="py-0.5 pr-3 text-right">{num(d.participation)}</td>
                <td className="py-0.5 pr-3 text-right">{num(d.coins)}</td>
                <td className="py-0.5 text-right">{num(d.graduations)}</td>
              </tr>
            ))}
          </tbody>
        </table>
      </details>
    </div>
  )
}

function Bar({ label, w, pump }: { label: string; w: Window['survival']['1h']; pump: Window['survival']['1h'] }) {
  const pct = (s: typeof w) => (s.known ? Math.round((s.alive / s.known) * 100) : null)
  const a = pct(w)
  const b = pct(pump)
  return (
    <div className="flex flex-col gap-1 text-sm" data-survival={label}>
      <p className="flex flex-wrap justify-between gap-2">
        <span>{label}</span>
        <span className="text-muted">{survivalWords(w) ?? 'no looks yet'}</span>
      </p>
      <span className="relative block h-2 overflow-hidden rounded-full bg-surface" aria-hidden="true">
        {a != null && <span className="absolute inset-y-0 left-0 rounded-full" style={{ width: `${a}%`, background: 'var(--c-s1)' }} />}
        {b != null && <span className="absolute inset-y-[-2px] w-0.5" style={{ left: `${b}%`, background: 'var(--color-ink)' }} title={`Pump overall: ${b}%`} />}
      </span>
      {b != null && <p className="text-xs text-muted">Pump overall: {b}% alive ({num(pump.alive)} of {num(pump.known)})</p>}
    </div>
  )
}

function SurvivalCard({ n }: { n: Extract<Narrative, { status: 'active' }> }) {
  return (
    <section aria-label="Survival" className="flex flex-col gap-3 rounded-[4px] border border-line bg-card p-4 sm:p-5">
      <h2 className="text-base font-medium">How its coins held up, last 28 days</h2>
      <div className="grid gap-4 sm:grid-cols-2">
        <Bar label="At 1 hour" w={n.month.survival['1h']} pump={n.pump_month.survival['1h']} />
        <Bar label="At 24 hours" w={n.month.survival['24h']} pump={n.pump_month.survival['24h']} />
      </div>
      <p className="text-xs text-muted">Alive: the pool kept at least half the SOL it graduated with. The line marks Pump overall. History, not a forecast.</p>
      {n.month.read_later && (
        <p className="text-xs text-muted" data-testid="read-later-window">
          {n.month.read_later}
        </p>
      )}
    </section>
  )
}

function CultureCard({ c }: { c: Culture }) {
  const { items, left_out } = timeline(c)
  const order = orderWords(c)
  const series = seriesOf(c)
  return (
    <section data-testid="narrative-culture" aria-label="Culture and Pump" className="flex flex-col gap-3 rounded-[4px] border border-line bg-card p-4 sm:p-5">
      <h2 className="text-base font-medium">Culture and Pump, on one timeline</h2>
      {order && (
        <p className="text-sm font-medium" data-testid="culture-order">
          {order}
        </p>
      )}
      {series.map((x) => (
        <SeriesStrip key={x.source} s={x} days={c.days} />
      ))}
      {left_out > 0 && <p className="text-xs text-muted">The newest {items.length} of {items.length + left_out}.</p>}
      <ol className="relative flex flex-col gap-2 border-l border-line pl-4 text-sm">
        {items.map((it, i) => (
          <li key={i} data-kind={it.kind} className="relative">
            <span aria-hidden="true" className="absolute top-1.5 -left-[1.3rem] inline-block size-2 rounded-full" style={{ background: it.kind === 'culture' ? 'var(--c-s2)' : 'var(--c-s1)' }} />
            <span className="mr-2 text-xs text-muted tabular-nums">{new Date(it.at).toISOString().slice(0, 16).replace('T', ' ')} UTC</span>
            {it.kind === 'culture' ? (
              <>
                <span className="mr-1 text-xs font-medium">{it.signal.label}</span>
                {it.signal.url ? (
                  <a href={it.signal.url} target="_blank" rel="noopener noreferrer nofollow">
                    {it.signal.title}
                  </a>
                ) : (
                  <span>{it.signal.title}</span>
                )}
                {valueWords(it.signal.value, it.signal.unit) && <span className="text-muted"> · {valueWords(it.signal.value, it.signal.unit)}</span>}
                {it.signal.kind === 'series' && <span className="text-muted">, a rise began</span>}
              </>
            ) : (
              <>
                <span className="mr-1 text-xs font-medium">Pump</span>
                {num(it.coins)} {it.coins === 1 ? 'coin' : 'coins'}, {num(it.organic_buyers)} first-hour buyers, {num(it.graduations)} graduated
              </>
            )}
          </li>
        ))}
      </ol>
      {c.sources.length > 0 && (
        <details className="text-xs">
          <summary className="cursor-pointer text-muted">Which sources tend to come first</summary>
          <table className="mt-1 w-full">
            <thead className="text-left text-muted">
              <tr>
                <th className="py-0.5 pr-3 font-normal">Source</th>
                <th className="py-0.5 pr-3 text-right font-normal">Came before Pump</th>
                <th className="py-0.5 text-right font-normal">Usual lead</th>
              </tr>
            </thead>
            <tbody className="num">
              {c.sources.map((s) => {
                const w = recordWords(s, c.min_tries, c.min_rate_tries)
                return (
                  <tr key={s.source} data-source={s.source} className="border-t border-line">
                    <td className="py-0.5 pr-3">{s.label}</td>
                    <td className="py-0.5 pr-3 text-right">{w.first}</td>
                    <td className="py-0.5 text-right">{w.lead}</td>
                  </tr>
                )
              })}
            </tbody>
          </table>
          <p className="mt-1 text-muted">Over every narrative in the latest daily run; a record starts at {c.min_tries} signals judged, and the usual lead at {c.min_rate_tries}.</p>
        </details>
      )}
      <p className="text-xs text-muted">Titles, terms and links only, each stored as evidence when it was read. Which came first is history, not a forecast.</p>
    </section>
  )
}

/** A followed series by the day (thin bars over the window, the day a rise
 * began at full strength), its highest day in words. */
function SeriesStrip({ s, days }: { s: Series; days: number }) {
  const slots = seriesSlots(s, Math.min(Math.max(days, 7), 60))
  if (s.days.length < 2 || !slots.length) return null
  const top = Math.max(1, ...s.days.map((d) => d.value))
  const peak = s.days.reduce((a, b) => (b.value > a.value ? b : a))
  const W = 100
  const H = 16
  const bw = W / slots.length
  return (
    <div className="flex flex-col gap-1" data-series={s.source}>
      <p className="flex flex-wrap justify-between gap-x-3 text-xs">
        <span className="font-medium">{s.label}, by the day</span>
        <span className="text-muted">
          highest: {valueWords(peak.value, s.unit)?.replace(' that day', '')} on {new Date(peak.at).toISOString().slice(0, 10)}
        </span>
      </p>
      <svg viewBox={`0 0 ${W} ${H}`} preserveAspectRatio="none" className="block h-8 w-full" role="img" aria-label={`${s.label} by the day: ${s.days.map((d) => `${new Date(d.at).toISOString().slice(0, 10)} ${num(d.value)}`).join(', ')}`}>
        <line x1={0} y1={H - 0.25} x2={W} y2={H - 0.25} stroke="var(--c-axis)" strokeWidth={0.5} vectorEffect="non-scaling-stroke" />
        {slots.map((d, i) =>
          d.value == null ? null : (
            <rect key={d.day} x={i * bw + bw * 0.15} y={H - Math.max(0.5, (d.value / top) * (H - 1))} width={bw * 0.7} height={Math.max(0.5, (d.value / top) * (H - 1))} fill="var(--c-s2)" opacity={d.rise ? 1 : 0.45}>
              <title>{`${d.day}: ${valueWords(d.value, s.unit)}${d.rise ? ', a rise began' : ''}`}</title>
            </rect>
          ),
        )}
      </svg>
      <p className="flex justify-between text-xs text-muted">
        <span>{slots[0].day}</span>
        <span>{slots[slots.length - 1].day}</span>
      </p>
    </div>
  )
}

function SubstanceCard({ s }: { s: TagSubstance }) {
  return (
    <section data-testid="narrative-substance" aria-label="Substance" className="flex flex-col gap-2 rounded-[4px] border border-line bg-card p-4 sm:p-5">
      <h2 className="text-base font-medium">Narrative or code, last 30 days</h2>
      <p className="text-sm text-muted">Its coins by what backs them, from each coin’s own links and the code they point to. A coin that uses a project’s name is never taken as its developers’.</p>
      {s.words && <p className="text-sm">{s.words}</p>}
      <div className="overflow-x-auto">
        <table className="w-full text-sm">
          <thead className="text-left text-xs text-muted">
            <tr>
              <th className="py-1 pr-3 font-normal">Class</th>
              <th className="py-1 pr-3 text-right font-normal">Coins</th>
              <th className="py-1 pr-3 text-right font-normal">Graduated</th>
              <th className="py-1 pr-3 text-right font-normal">Alive at 1 h</th>
              <th className="py-1 text-right font-normal">Alive at 24 h</th>
            </tr>
          </thead>
          <tbody className="num">
            {s.classes.map((c) => (
              <tr key={c.class} data-class={c.class} className="border-t border-line">
                <td className="py-1 pr-3">{SUBSTANCE_WORDS[c.class]}</td>
                <td className="py-1 pr-3 text-right">{num(c.coins)}</td>
                <td className="py-1 pr-3 text-right">{num(c.graduated)}</td>
                <td className="py-1 pr-3 text-right">{aliveOf(c.alive_1h, c.known_1h)}</td>
                <td className="py-1 text-right">{aliveOf(c.alive_24h, c.known_24h)}</td>
              </tr>
            ))}
          </tbody>
        </table>
      </div>
      <p className="text-xs text-muted">
        Alive: the pool kept at least half the SOL it graduated with, of the coins whose pool was read then.{s.unchecked > 0 ? ` ${num(s.unchecked)} ${s.unchecked === 1 ? 'coin is' : 'coins are'} not checked yet.` : ''}
      </p>
      <Attribution sources={['github', 'solana']} />
    </section>
  )
}

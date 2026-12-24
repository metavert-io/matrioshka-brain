// Past rounds with their memos, the holder-only preview film, the rules and
// the disclosures.
import { useEffect, useRef, useState } from 'react'
import { Attribution, Badge, Notice } from '../components/ui'
import { cantLoad } from '../states'
import { communityApi } from './api'
import {
  dayTime,
  hhmm,
  DISCLOSURES,
  TOKEN,
  TREASURY_SENTENCES,
  fallbackRules,
  memoParagraphs,
  percent,
  roundOutcome,
  roundState,
  settingRows,
  solscan,
  short,
  tokensFull,
  tokensShort,
  treasuryOf,
  watchGate,
  type CommunityOn,
  type Me,
  type Round,
  filmsOf,
  type FilmLink,
} from './community'
import { AddressLink, Card, Tag } from './ui'

export function PastRounds({ c, rounds, error }: { c: CommunityOn; rounds: Round[] | undefined; error: string | null }) {
  const closed = (rounds ?? []).filter((r) => r.id !== c.round?.id && r.state !== 'open')
  return (
    <Card title="Past rounds" note="What each round chose and what the brain found. Memos link to the full research with its sources.">
      {!rounds ? (
        error ? <Notice state="error">{cantLoad('the past rounds', error)}</Notice> : <Notice state="loading">Loading…</Notice>
      ) : closed.length === 0 ? (
        <Notice state="empty">
          {c.round ? `No round has closed yet. The first result appears here when round ${c.round.id} closes at ${hhmm(Date.parse(c.round.closes_at))}.` : 'No round has closed yet. Results appear here as rounds close.'}
        </Notice>
      ) : (
        <ol className="flex flex-col" data-k="rounds">
          {closed.map((r, i) => {
            const st = roundState(r.state)
            const cast = r.weights.reduce((a, x) => a + x.weight, 0)
            const voters = r.weights.reduce((a, x) => a + x.voters, 0)
            // Below quorum nothing wins: the brain researches its own top item.
            const own = !r.winner && r.state === 'no_quorum' ? (r.research?.item ?? null) : null
            return (
              <li key={r.id} data-round={r.id} data-state-name={r.state} className={`flex flex-col gap-2 py-4 ${i > 0 ? 'border-t border-line' : 'pt-0'}`}>
                <div className="flex flex-wrap items-center justify-between gap-2">
                  <span className="text-sm text-muted">
                    <span className="font-medium text-ink">Round {r.id}</span> · {dayTime(Date.parse(r.opens_at))}–{hhmm(Date.parse(r.closes_at))}
                  </span>
                  <Badge health={st.health} label={st.label} />
                </div>
                {(r.winner || own) && (
                  <div className="flex flex-col gap-1" data-k="winner">
                    <div className="flex flex-wrap items-center gap-1.5">
                      <Tag>{r.state === 'no_quorum' ? 'The brain’s own pick' : r.winner?.kind === 'agenda' ? 'Winning agenda item' : 'Winning holder question'}</Tag>
                    </div>
                    <p className="font-medium leading-snug">{r.winner?.title ?? own?.title}</p>
                  </div>
                )}
                <p className="text-sm text-muted">
                  {r.state !== 'no_quorum' && r.winner && cast > 0 && (
                    <span className="num">
                      {tokensShort(r.winner.weight)} of {tokensShort(cast)} weight ({percent(r.winner.weight / cast)}) · {voters} {voters === 1 ? 'voter' : 'voters'} ·{' '}
                    </span>
                  )}
                  {roundOutcome(r)}
                </p>
                {r.research?.memos.map((m) => (
                  <details key={m.id} className="group rounded-[3px] bg-surface px-3 py-2" data-memo={m.id}>
                    <summary className="flex cursor-pointer list-none flex-wrap items-center gap-2 text-sm">
                      <span className="text-muted transition-transform group-open:rotate-90" aria-hidden="true">
                        ›
                      </span>
                      <span className="font-medium">Memo: {m.title}</span>
                      {m.grounded ? <Badge health="good" label="Every number checked against stored data" /> : <Badge health="warning" label="Not fully grounded" />}
                    </summary>
                    <div className="mt-2 flex flex-col gap-2 text-sm leading-relaxed">
                      {memoParagraphs(m.body).map((sec, j) => (
                        <div key={j} className="flex flex-col gap-1.5">
                          {sec.heading && <h4 className="font-medium">{sec.heading}</h4>}
                          {sec.paragraphs.map((p, k) => (
                            <p key={k}>{p}</p>
                          ))}
                        </div>
                      ))}
                      <a href={`#/memo/${m.id}`} className="self-start text-sm">
                        The full memo, with its sources
                      </a>
                    </div>
                  </details>
                ))}
              </li>
            )
          })}
        </ol>
      )}
      <Attribution sources={['coingecko']} />
    </Card>
  )
}

type Films = { state: 'ready'; films: FilmLink[] } | { state: 'none' } | { state: 'error'; text: string }

/** A fresh link for the film `id`, or null. */
async function renewFilm(id: string): Promise<FilmLink | null> {
  const l = await communityApi.visionLink().catch(() => null)
  return (l && filmsOf(l).find((f) => f.id === id)) || null
}

export function VisionPanel({ c, me }: { c: CommunityOn; me: Me | null | undefined }) {
  const gate = watchGate(me ?? null, c)
  const can = !!me && gate.ok
  const who = can ? me.wallet : ''
  // The answer for the wallet it was asked for; anything else is still loading.
  const [got, setGot] = useState<{ who: string; films: Films } | null>(null)
  const films: Films | { state: 'loading' } = got && got.who === who ? got.films : { state: 'loading' }

  useEffect(() => {
    if (!who) return
    let live = true
    communityApi
      .visionLink()
      .then((link) => {
        if (!live) return
        const ready = link ? filmsOf(link).filter((f) => f.available) : []
        setGot({ who, films: ready.length ? { state: 'ready', films: ready } : { state: 'none' } })
      })
      .catch((e: Error) => live && setGot({ who, films: { state: 'error', text: cantLoad('the film', e.message) } }))
    return () => {
      live = false
    }
  }, [who])

  const n = films.state === 'ready' ? films.films.length : 1
  return (
    <Card
      title="Holder preview"
      note={`${n > 1 ? 'Films' : 'The vision film'}, for wallets holding or staking at least ${new Intl.NumberFormat('en-US').format(c.settings.min_hold_to_watch)} ${TOKEN}.`}
    >
      {!can ? (
        <p className="text-sm text-muted" data-k="film-locked">
          {me === undefined ? 'Checking your session…' : gate.reason}
        </p>
      ) : films.state === 'ready' ? (
        <div className="grid gap-4 sm:grid-cols-2" data-k="films">
          {films.films.map((f) => (
            <FilmPlayer key={f.id} initial={f} titled={films.films.length > 1} />
          ))}
        </div>
      ) : films.state === 'none' ? (
        <Notice state="empty" className="py-0">
          The holders' preview film is coming soon.
        </Notice>
      ) : films.state === 'error' ? (
        <Notice state="error">{films.text}</Notice>
      ) : (
        <div className="grid gap-4 sm:grid-cols-2">
          <div data-state="loading" aria-label="Loading the film" className="aspect-video w-full rounded-[4px] bg-surface" />
        </div>
      )}
    </Card>
  )
}

/** One film, with its title card as the poster when it has one. Its link lasts 15 minutes: when it has run out (or nearly), a
 * fresh one, every time; on another error, a fresh one once. Either way
 * playback resumes where it was, playing if it was. */
function FilmPlayer({ initial, titled }: { initial: FilmLink; titled: boolean }) {
  const [state, setState] = useState<{ s: 'ready'; link: FilmLink } | { s: 'gone' } | { s: 'error'; text: string }>({ s: 'ready', link: initial })
  /** One renewal for an error while the link is still fresh (then it is
   * the browser, not the link); an expired link is always renewed. */
  const retried = useRef(false)
  /** Where to pick up once a renewed link has loaded. */
  const resume = useRef<{ at: number; play: boolean } | null>(null)
  const video = useRef<HTMLVideoElement>(null)

  const onError = async () => {
    if (state.s !== 'ready') return
    const v = video.current
    const at = v?.currentTime ?? 0
    const play = !!v && !v.paused
    const probe = await fetch(state.link.url, { headers: { range: 'bytes=0-0' } }).catch(() => null)
    if (probe?.status === 404) return setState({ s: 'gone' })
    const expired = Date.parse(state.link.expires_at) - Date.now() < 60_000
    if (expired || !retried.current) {
      if (!expired) retried.current = true
      const link = await renewFilm(initial.id)
      if (link?.url) {
        resume.current = { at, play }
        setState({ s: 'ready', link })
        return
      }
    }
    setState({ s: 'error', text: 'The film couldn’t play in this browser. Try reloading the page.' })
  }
  const onLoaded = () => {
    const v = video.current
    const r = resume.current
    if (!v || !r) return
    resume.current = null
    v.currentTime = r.at
    if (r.play) void v.play().catch(() => {})
  }
  const title = initial.title ?? 'Vision film, holder preview'

  return (
    <figure className="flex flex-col gap-2" data-film={initial.id}>
      {titled && initial.title && <figcaption className="text-sm font-medium">{initial.title}</figcaption>}
      {state.s === 'ready' ? (
        <video
          ref={video}
          key={state.link.url}
          src={state.link.url}
          poster={state.link.poster ?? undefined}
          controls
          playsInline
          preload="metadata"
          controlsList="nodownload"
          onContextMenu={(e) => e.preventDefault()}
          onError={() => void onError()}
          onLoadedMetadata={onLoaded}
          className="aspect-video w-full rounded-[4px] bg-black"
          data-k="film"
          aria-label={title}
        />
      ) : state.s === 'gone' ? (
        <Notice state="empty" className="py-0">
          This film is coming soon.
        </Notice>
      ) : (
        <Notice state="error">{state.text}</Notice>
      )}
      {state.s === 'ready' && (
        <p className="text-xs text-muted">
          {initial.note ?? 'For holders only: please don’t share it yet.'} The link renews itself while you watch.
        </p>
      )}
    </figure>
  )
}

export function RulesPanel({ c }: { c: CommunityOn }) {
  const rules = c.rules.length ? c.rules : fallbackRules(c.settings)
  const rows = settingRows(c.settings)
  return (
    <Card title="The rules" note="How votes are counted, exactly as the brain applies them.">
      <ol className="flex flex-col gap-2.5 text-sm leading-relaxed" data-k="rules">
        {rules.map((r, i) => (
          <li key={i} className="grid grid-cols-[1.5rem_minmax(0,1fr)] gap-2">
            <span className="num font-medium text-muted">{i + 1}.</span>
            <span>{r}</span>
          </li>
        ))}
      </ol>
      <div className="border-t border-line pt-3">
        <h3 className="mb-2 text-sm font-medium">Settings</h3>
        <dl className="grid grid-cols-1 gap-x-4 gap-y-1.5 text-sm sm:grid-cols-[auto_minmax(0,1fr)]" data-k="settings">
          {rows.map((r) => (
            <div key={r.key} className="contents">
              <dt className="text-muted">{r.label}</dt>
              <dd className="num mb-1.5 sm:mb-0 sm:text-right" data-setting={r.key}>
                {r.value}
                {r.next && <span className="block text-xs text-muted">then {r.next}</span>}
              </dd>
            </div>
          ))}
        </dl>
        <p className="mt-2 text-xs text-muted">A change to a setting applies from a later round, shown beside it.</p>
      </div>
    </Card>
  )
}

export function DisclosuresPanel({ c }: { c: CommunityOn }) {
  return (
    <Card title="Disclosures" note="Read these before you stake.">
      <ul className="flex flex-col gap-2.5 text-sm leading-relaxed" data-k="disclosures">
        {DISCLOSURES.map((d) => (
          <li key={d} className="grid grid-cols-[1rem_minmax(0,1fr)] gap-2">
            <span className="text-muted" aria-hidden="true">
              –
            </span>
            <span>{d}</span>
          </li>
        ))}
      </ul>
      <TreasuryBlock c={c} />
      <dl className="grid grid-cols-1 gap-x-4 gap-y-1 border-t border-line pt-3 text-sm sm:grid-cols-[auto_minmax(0,1fr)]" data-k="addresses">
        <dt className="text-muted">Staking program (Streamflow)</dt>
        <dd className="sm:text-right">
          <AddressLink address={c.program} network={c.network} />
        </dd>
        <dt className="text-muted">Token program</dt>
        <dd className="sm:text-right">
          Token-2022 <AddressLink address={c.token_program} network={c.network} />
        </dd>
        <dt className="text-muted">{TOKEN} mint</dt>
        <dd className="sm:text-right">
          <AddressLink address={c.mint} network={c.network} />
        </dd>
        {c.pools.map((p) => (
          <div key={p.address} className="contents">
            <dt className="text-muted">{p.days}-day pool</dt>
            <dd className="sm:text-right">
              <AddressLink address={p.address} network={c.network} />
            </dd>
          </div>
        ))}
      </dl>
    </Card>
  )
}

/** The operator's treasury wallet: its address (Solscan), its MATRIOSHKA, and what it does and never does. */
function TreasuryBlock({ c }: { c: CommunityOn }) {
  const t = treasuryOf(c)
  return (
    <section aria-label="The site's treasury" className="flex flex-col gap-2 rounded-[4px] bg-surface p-4" data-k="treasury">
      <div className="flex flex-wrap items-baseline justify-between gap-x-4 gap-y-1">
        <h3 className="text-sm font-medium">The site’s treasury</h3>
        {t ? (
          <a href={solscan(t.address, c.network)} target="_blank" rel="noreferrer" className="num font-mono text-xs" title={t.address} data-k="treasury-link">
            {short(t.address)} on Solscan
          </a>
        ) : (
          <span className="text-xs text-muted">No treasury wallet published</span>
        )}
      </div>
      {t && (
        <p className="text-sm" data-k="treasury-holding">
          <span className="text-muted">Holds </span>
          {t.holding == null ? <span className="font-medium">unavailable</span> : <span className="num font-medium">{tokensFull(t.holding)} {TOKEN}</span>}
        </p>
      )}
      <ul className="flex flex-col gap-1 text-sm leading-relaxed">
        {TREASURY_SENTENCES.map((x) => (
          <li key={x}>{x}</li>
        ))}
      </ul>
    </section>
  )
}

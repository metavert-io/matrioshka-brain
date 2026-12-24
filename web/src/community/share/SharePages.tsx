// The pages a shared link opens: a shared answer (/s/<id>: the question, the
// checked answer with its charts and what the brain read, frozen when it was
// shared; never the wallet) and a day's Brain Brief (/brief/<date>: its
// picture and the same facts in words). The brain puts each page's preview
// tags in on the server; here the app reads the address and shows it. Loaded
// on demand.
import { useEffect, useState } from 'react'
import { Attribution, Notice, PageHeader } from '../../components/ui'
import { Cards, type Open } from '../braincam/Cards'
import { AnswerView } from '../ask/Answer'
import { evidenceTarget, openAsk, shortAddress, type Evidence } from '../ask/ask'
import { plain, primary } from '../ui'
import { ShareError, shareApi, snapshotAnswer, type Brief, type ShareSnapshot } from './share'
import { useShareReport } from '../go/useGo'

type Load<T> = { data: T | null; error: string | null; missing: boolean }

function useLoad<T>(load: () => Promise<T | null>, key: string): Load<T> {
  const [s, set] = useState<Load<T>>({ data: null, error: null, missing: false })
  useEffect(() => {
    let live = true
    load().then(
      (d) => live && set({ data: d, error: null, missing: d == null }),
      (e: unknown) => {
        if (!live) return
        if (e instanceof ShareError && e.status === 404) set({ data: null, error: null, missing: true })
        else set({ data: null, error: e instanceof ShareError ? e.message : 'The brain didn’t answer; it may be restarting.', missing: false })
      },
    )
    return () => {
      live = false
    }
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [key])
  return s
}

const when = (t: number) => new Date(t).toLocaleString('en-GB', { day: 'numeric', month: 'short', year: 'numeric', hour: '2-digit', minute: '2-digit', timeZone: 'UTC' }) + ' UTC'

/** The page the address names (App.tsx loads this file on demand). */
export default function SharePages({ route }: { route: { view: 'share'; id: string } | { view: 'brief'; date: string } }) {
  return route.view === 'share' ? <SharePage id={route.id} /> : <BriefPage date={route.date} />
}

export function SharePage({ id }: { id: string }) {
  const s = useLoad<ShareSnapshot>(() => shareApi.get(id), id)
  useShareReport(id, s.data?.kind, !!s.data)
  const [card, setCard] = useState<Open | null>(null)
  const [now, setNow] = useState(() => Date.now())
  const onEvidence = (e: Evidence) => {
    const t = evidenceTarget(e)
    if (!t) return
    if ('open' in t) {
      setNow(Date.now())
      setCard(t.open.kind === 'today' ? { kind: 'today', tab: 'graduated' } : t.open)
    } else location.hash = t.href
  }
  const lab = s.data?.kind === 'lab'
  // A narrative's card: its title in place of a question, and a way to its
  // page.
  const narrative = s.data?.kind === 'narrative'
  const page = narrative && typeof s.data?.narrative?.page === 'string' && /^#\/narratives\/[a-z0-9-]{1,40}$/.test(s.data.narrative.page) ? s.data.narrative.page : null
  return (
    <div data-testid="share-page" data-kind={lab ? 'lab' : narrative ? 'narrative' : 'answer'} className="mx-auto flex w-full max-w-[56rem] flex-col gap-5">
      {narrative ? (
        <PageHeader title="A narrative on Pump" note="One narrative’s week as the brain counted it from Solana: the people taking part, its coins, how they lasted. Frozen the day the card was made; the narrative’s page has it now." />
      ) : lab ? (
        <PageHeader title="A shared paper strategy" note="A holder wrote a trading rule in the strategy lab, the brain replayed it over the coins it saw graduate, and they shared the results. Frozen when shared; on paper only." />
      ) : (
        <PageHeader title="A shared answer" note="A holder asked the brain and shared its answer. It was frozen when they shared it; the brain may know more now." />
      )}
      {s.missing ? (
        <section className="rounded-[4px] border border-line bg-card px-5 py-2" data-state="missing">
          <Notice state="empty">This shared answer isn’t here: whoever shared it may have deleted it.</Notice>
        </section>
      ) : s.error ? (
        <section className="rounded-[4px] border border-line bg-card px-5 py-2" data-state="error">
          <Notice state="error">{s.error}</Notice>
        </section>
      ) : !s.data ? (
        <div data-state="loading" aria-label="Loading" className="h-48 rounded-[4px] bg-surface" />
      ) : (
        <article data-testid="share-answer" className="flex flex-col gap-4 rounded-[4px] border border-line bg-card p-5">
          <p className="text-xs text-muted">
            {narrative ? 'Counted' : lab ? 'Replayed' : 'Asked'} {when(s.data.asked_at)} · shared {when(s.data.created_at)}
            {s.data.about && ` · about the coin ${shortAddress(s.data.about)}`}
          </p>
          {narrative ? (
            <p data-testid="share-question" className="text-lg font-medium break-words">
              {s.data.title}
            </p>
          ) : (
            <p data-testid="share-question" className="rounded-[4px] border border-line bg-surface px-3 py-2 text-base whitespace-pre-wrap break-words">
              {s.data.question}
            </p>
          )}
          <AnswerView a={snapshotAnswer(s.data)} onEvidence={onEvidence} />
          {s.data.bags && <p className="text-xs text-muted">This answer is about coins in someone’s wallet: the wallet and the amounts are left out.</p>}
          <p className="text-xs text-muted">Paper only · not advice. The brain answers from what it has read, and can be wrong.</p>
        </article>
      )}
      <div className="flex flex-wrap gap-2">
        {narrative ? (
          <a href={page ?? '#/narratives'} className={`${primary} no-underline`} data-k="share-narrative">
            {page ? 'Open the narrative' : 'See the narratives'}
          </a>
        ) : lab ? (
          <a href="#/strategy" className={`${primary} no-underline`} data-k="share-lab">
            Try the strategy lab
          </a>
        ) : (
          <button type="button" className={primary} onClick={() => openAsk()} data-k="share-ask">
            Ask the Brain yourself
          </button>
        )}
        <a href="#/braincam" className={`${plain} no-underline`} style={{ color: 'inherit' }}>
          Watch the Brain Cam
        </a>
      </div>
      {card && <Cards open={card} onOpen={setCard} onClose={() => setCard(null)} research={null} now={now} />}
    </div>
  )
}

export function BriefPage({ date }: { date: string }) {
  const b = useLoad<Brief>(() => shareApi.brief(date), date)
  return (
    <div data-testid="brief-page" className="mx-auto flex w-full max-w-[60rem] flex-col gap-5">
      <PageHeader title={b.data?.title ?? 'Brain Brief'} note="One picture a day: the coins that graduated from pump.fun the day before (UTC), how many died, the worst and the best. Made by the brain from what it read, in code, at 00:05 UTC." />
      {b.missing ? (
        <section className="rounded-[4px] border border-line bg-card px-5 py-2" data-state="missing">
          <Notice state="empty">There’s no Brain Brief for {date}. A brief is made at 00:05 UTC for the day before.</Notice>
        </section>
      ) : b.error ? (
        <section className="rounded-[4px] border border-line bg-card px-5 py-2" data-state="error">
          <Notice state="error">{b.error}</Notice>
        </section>
      ) : !b.data ? (
        <div data-state="loading" aria-label="Loading" className="aspect-video rounded-[4px] bg-surface" />
      ) : (
        <BriefBody b={b.data} />
      )}
      <div className="flex flex-wrap gap-2">
        <a href="#/braincam" className={`${plain} no-underline`} style={{ color: 'inherit' }}>
          Watch the Brain Cam
        </a>
        <button type="button" className={plain} onClick={() => openAsk()}>
          Ask the Brain
        </button>
      </div>
    </div>
  )
}

function BriefBody({ b }: { b: Brief }) {
  const w = b.words
  return (
    <article data-testid="brief-body" className="flex flex-col gap-4 rounded-[4px] border border-line bg-card p-5">
      <img src={b.image_wide} alt={`The Brain Brief for ${w.date}: ${b.summary}`} width={1200} height={675} className="h-auto w-full rounded-[4px] bg-surface" />
      <p className="text-sm">{b.summary}</p>
      <dl className="grid gap-3 sm:grid-cols-2">
        {w.tiles.map((t) => (
          <div key={t.what} className="rounded-[4px] bg-surface p-3">
            <dt className="text-xs text-muted">{t.what}</dt>
            <dd className="num text-2xl font-semibold">{t.figure}</dd>
            <dd className="text-xs text-muted">{t.of}</dd>
          </div>
        ))}
      </dl>
      <p className="text-xs text-muted">{w.note}</p>
      <dl className="flex flex-col gap-2">
        {w.rows.map((r) => (
          <div key={r.label}>
            <dt className="text-xs font-medium tracking-wide text-muted uppercase">{r.label}</dt>
            <dd className="text-sm">{r.text}</dd>
          </div>
        ))}
      </dl>
      <p className="flex flex-wrap gap-x-4 text-xs">
        <a href={b.image} target="_blank" rel="noopener">
          The square picture
        </a>
        <a href={b.image_wide} target="_blank" rel="noopener">
          The wide picture
        </a>
      </p>
      <Attribution sources={['brain', 'solana', 'jupiter']} />
    </article>
  )
}

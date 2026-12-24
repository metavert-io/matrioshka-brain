// The current round: its countdown, snapshot and quorum; the candidates with
// their live weights and the vote; asking a question.
import { useState, type ReactNode } from 'react'
import { Attribution, Badge, Notice } from '../components/ui'
import { ApiError, communityApi } from './api'
import {
  dayTime,
  hhmm,
  candidateRows,
  countdown,
  durationWords,
  noRoundNotice,
  percent,
  questionProblem,
  quorumView,
  submitGate,
  tokensFull,
  tokensShort,
  voteGate,
  type CommunityOn,
  type Me,
} from './community'
import { useNow } from './hooks'
import { Card, Check, QuorumMeter, ShareBar, Tag, input, plain, primary } from './ui'

const int = new Intl.NumberFormat('en-US')

export function RoundPanel({ c }: { c: CommunityOn }) {
  const now = useNow(1000)
  if (!c.round) return <NoRoundPanel c={c} now={now} />
  const closes = Date.parse(c.round.closes_at)
  const cd = countdown(closes, now)
  const snap = c.round.snapshot
  const q = quorumView(c.quorum, snap?.total_weight ?? null)
  return (
    <section aria-label="This round" className="flex min-w-0 flex-col gap-5 rounded-[4px] border border-line bg-card p-5 sm:p-6">
      <div className="flex flex-wrap items-center justify-between gap-3">
        <h2 className="text-base font-medium">
          Round <span className="num">{c.round.id}</span>
        </h2>
        <Badge health={cd.done ? 'serious' : 'good'} label={cd.done ? 'Closing: the tally runs within a minute' : 'Voting open'} />
      </div>
      <div className="flex flex-col gap-1">
        <span className="text-sm text-muted">{cd.done ? 'Voting has closed' : 'Voting closes in'}</span>
        <span data-k="countdown" className="text-5xl font-semibold tracking-tight sm:text-6xl" style={{ fontVariantNumeric: 'tabular-nums' }} aria-live="off">
          {cd.text}
        </span>
        <span className="text-sm text-muted">
          at {hhmm(closes)} your time · opened {hhmm(Date.parse(c.round.opens_at))} · a round every {c.settings.round_hours === 1 ? 'hour' : `${c.settings.round_hours} hours`}
        </span>
      </div>

      <dl className="grid grid-cols-2 gap-x-6 gap-y-3 border-t border-line pt-4 text-sm sm:grid-cols-4" data-k="snapshot">
        {snap ? (
          <>
            <Fact label="Snapshot slot" value={<a href={`https://explorer.solana.com/block/${snap.slot}${c.network === 'devnet' ? '?cluster=devnet' : ''}`} target="_blank" rel="noreferrer">{int.format(snap.slot)}</a>} />
            <Fact label="Taken" value={dayTime(Date.parse(snap.at))} />
            <Fact label="Stakers" value={int.format(snap.stakers)} />
            <Fact label="Total weight" value={tokensShort(snap.total_weight)} />
          </>
        ) : (
          <p className="col-span-full text-muted">The snapshot of stakes is being taken; weights appear when it is stored.</p>
        )}
      </dl>
      <p className="-mt-2 text-xs text-muted">Weights for this whole round come from this snapshot of Solana, taken when the round opened. A stake made since counts from the next round.</p>

      <div className="flex flex-col gap-2 border-t border-line pt-4" data-k="quorum">
        <div className="flex flex-wrap items-baseline justify-between gap-2">
          <h3 className="text-sm font-medium">Quorum</h3>
          {q.met ? <Badge health="good" label="Met: the winner will be researched" /> : <span className="num text-sm text-muted">{percent(q.fill)} of the way</span>}
        </div>
        <QuorumMeter fill={q.fill} label={`Quorum: ${q.line}`} />
        <p className="text-xs text-muted">
          <span className="num">{q.line}</span> ({q.rule}). Below it, the brain researches its own top agenda item instead.
        </p>
      </div>
    </section>
  )
}

/** No round open: before the first snapshot succeeds, or while a failing
 * snapshot keeps the next one from opening. Staking, the rules and the
 * disclosures don't need a round. */
function NoRoundPanel({ c, now }: { c: CommunityOn; now: number }) {
  return (
    <section aria-label="This round" className="flex min-w-0 flex-col gap-4 rounded-[4px] border border-line bg-card p-5 sm:p-6" data-k="no-round">
      <div className="flex flex-wrap items-center justify-between gap-3">
        <h2 className="text-base font-medium">No round open</h2>
        <Badge health={c.problem ? 'warning' : 'serious'} label={c.problem ? 'Waiting for the snapshot' : 'Opening soon'} />
      </div>
      <Notice state={c.problem ? 'error' : 'empty'}>{noRoundNotice(c, now)}</Notice>
      {c.problem_detail && <p className="-mt-3 text-xs break-words text-muted" data-k="problem-detail">Detail: {c.problem_detail}</p>}
      <p className="border-t border-line pt-4 text-sm text-muted">
        A round opens every {c.settings.round_hours} {c.settings.round_hours === 1 ? 'hour' : 'hours'} with a snapshot of the stakes. You can stake, and read the rules and disclosures below, while you wait.
      </p>
    </section>
  )
}

function Fact({ label, value }: { label: string; value: ReactNode }) {
  return (
    <div className="flex min-w-0 flex-col gap-0.5">
      <dt className="text-xs text-muted">{label}</dt>
      <dd className="num truncate font-medium">{value}</dd>
    </div>
  )
}

export function CandidatesPanel({ c, me, onVoted }: { c: CommunityOn; me: Me | null | undefined; onVoted: () => Promise<void> }) {
  const [busy, setBusy] = useState<number | null>(null)
  const [err, setErr] = useState<string | null>(null)
  const gate = voteGate(me ?? null, c)
  const myVote = me?.vote?.candidate_id ?? null
  const rows = candidateRows(c.candidates, myVote)
  const cast = rows.reduce((a, r) => a + r.weight, 0)

  const vote = async (id: number) => {
    setErr(null)
    setBusy(id)
    try {
      await communityApi.vote(id)
      await onVoted()
    } catch (e) {
      setErr(e instanceof ApiError ? (e.detail ?? `The brain didn't take the vote (HTTP ${e.status}).`) : (e as Error).message)
    } finally {
      setBusy(null)
    }
  }

  return (
    <Card
      title="Candidates"
      note={`What the brain could research next. Weights update as holders vote; ${tokensShort(cast)} cast so far.`}
      aside={me ? <span className="text-sm text-muted">{myVote ? 'You can move your vote until the round closes.' : 'One vote per wallet.'}</span> : undefined}
    >
      {!gate.ok && me !== undefined && (
        <p className="rounded-[3px] bg-surface px-3 py-2 text-sm" data-k="vote-gate">
          {gate.reason}
        </p>
      )}
      {rows.length === 0 ? (
        <Notice state="empty">
          {c.round ? 'No candidates yet.' : 'No round is open, so there are no candidates yet.'} The brain's open agenda items appear here when a round opens, and holders' questions as they're asked.
        </Notice>
      ) : (
        <ol className="flex flex-col" data-k="candidates">
          {rows.map((r, i) => (
            <li key={r.id} data-candidate={r.id} className={`flex flex-col gap-2 py-4 ${i > 0 ? 'border-t border-line' : 'pt-1'}`}>
              <div className="flex items-start justify-between gap-4">
                <div className="flex min-w-0 flex-col gap-1.5">
                  <div className="flex flex-wrap items-center gap-1.5">
                    <Tag>{r.kind === 'agenda' ? 'Agenda item' : `Holder question${r.by ? ` · ${r.by}` : ''}`}</Tag>
                    {r.leading && <Tag strong>Leading</Tag>}
                  </div>
                  <h3 className="text-[15px] leading-snug font-medium">{r.title}</h3>
                  {r.detail && <p className="text-sm text-muted">{r.detail}</p>}
                </div>
                <div className="shrink-0 pt-0.5">
                  {gate.excluded ? (
                    <span className="inline-block rounded-[3px] bg-surface px-3 py-1.5 text-sm text-muted" data-k="cant-vote">
                      This wallet can't vote
                    </span>
                  ) : r.mine ? (
                    <span className="inline-flex items-center gap-1.5 rounded-[3px] border border-ink px-3 py-1.5 text-sm font-medium" data-k="my-vote">
                      <Check /> Your vote
                    </span>
                  ) : (
                    <button type="button" className={myVote ? plain : primary} disabled={!gate.ok || busy != null} onClick={() => vote(r.id)} aria-label={`${myVote ? 'Move my vote to' : 'Vote for'}: ${r.title}`}>
                      {busy === r.id ? 'Voting…' : myVote ? 'Move vote here' : 'Vote'}
                    </button>
                  )}
                </div>
              </div>
              <div className="grid grid-cols-1 items-center gap-x-4 sm:grid-cols-[minmax(0,1fr)_auto]">
                <ShareBar value={r.share} label={`${r.title}: share of the weight cast`} tip={`${tokensFull(r.weight)} weight · ${percent(r.share)} · ${r.voters} ${r.voters === 1 ? 'voter' : 'voters'}`} />
                <span className="num text-sm" data-k="weight">
                  <span className="font-medium">{tokensShort(r.weight)}</span>
                  <span className="text-muted">
                    {' '}
                    · {percent(r.share)} · {r.voters} {r.voters === 1 ? 'voter' : 'voters'}
                  </span>
                </span>
              </div>
            </li>
          ))}
        </ol>
      )}
      {err && (
        <p role="alert">
          <Badge health="critical" label={err} />
        </p>
      )}
      <div className="flex flex-col gap-1 border-t border-line pt-3">
        <p className="text-xs text-muted">Agenda items are the brain's own research leads, found in pool data it reads from CoinGecko and GeckoTerminal.</p>
        <Attribution sources={['coingecko']} />
      </div>
    </Card>
  )
}

export function AskPanel({ c, me, onAsked }: { c: CommunityOn; me: Me | null | undefined; onAsked: () => Promise<void> }) {
  const now = useNow(30_000)
  const [text, setText] = useState('')
  const [busy, setBusy] = useState(false)
  const [result, setResult] = useState<{ ok: boolean; text: string } | null>(null)
  const gate = submitGate(me ?? null, c)
  const max = c.settings.question_max_chars
  const n = Array.from(text).length

  const submit = async () => {
    setResult(null)
    const p = questionProblem(text, c)
    if (p) return setResult({ ok: false, text: p })
    setBusy(true)
    try {
      const a = await communityApi.ask(text.trim())
      if ('refused' in a) setResult({ ok: false, text: `Not added: ${a.refused}` })
      else {
        setResult({ ok: true, text: 'Added to this round’s candidates.' })
        setText('')
        await onAsked()
      }
    } catch (e) {
      setResult({ ok: false, text: e instanceof ApiError ? (e.detail ?? `The brain didn't take the question (HTTP ${e.status}).`) : (e as Error).message })
    } finally {
      setBusy(false)
    }
  }

  return (
    <Card title="Ask a question" note={`Staked holders may add one question a round. The brain checks it is a research question about Solana tokens, pools or markets (not about this token, not a promotion) before it joins the candidates.`}>
      {me?.question && c.round && (
        <p className="text-sm" data-k="my-question">
          <Badge health="good" label={`Your question for round ${c.round.id} is in (${me.question.state}).`} />
        </p>
      )}
      <label className="flex flex-col gap-1.5 text-sm">
        <span className="sr-only">Your question</span>
        <textarea
          value={text}
          onChange={(e) => setText(e.target.value)}
          rows={3}
          disabled={!gate.ok || busy}
          placeholder="e.g. Do PumpSwap pools with more than 500 holders keep their depth longer?"
          className={`${input} resize-y leading-relaxed`}
          aria-label="Your question"
        />
      </label>
      <div className="flex flex-wrap items-center justify-between gap-3">
        <span className={`num text-xs ${n > max ? 'font-medium text-ink' : 'text-muted'}`} data-k="chars">
          {n} / {max}
        </span>
        <button type="button" className={primary} disabled={!gate.ok || busy || n === 0} onClick={submit}>
          {busy ? 'Checking…' : 'Submit question'}
        </button>
      </div>
      {!gate.ok && me !== undefined && <p className="text-sm text-muted">{gate.reason}</p>}
      {result && (
        <p role={result.ok ? 'status' : 'alert'} data-k="ask-result" data-ok={result.ok}>
          <Badge health={result.ok ? 'good' : 'warning'} label={result.text} />
        </p>
      )}
      {c.round && <p className="text-xs text-muted">Closes with the round in {durationWords(Math.max(0, (Date.parse(c.round.closes_at) - now) / 1000))}.</p>}
    </Card>
  )
}

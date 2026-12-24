// Ask the Brain (beta): the panel that slides in from the right (the whole
// screen on a phone). A holder signs in with their wallet and asks in plain
// words; the brain looks things up in what it has read (each lookup shown as a
// line while it works), streams a draft, then shows its checked answer with
// what it read. The header says today's site-wide asks left and the wallet's
// own (from its share of MATRIOSHKA). Every state is said in words: closed,
// a closed test, signed out, not a holder, asks used up (the wallet's, the
// site's, or all the answering the brain can do today), the brain unreachable.
// History: the wallet's conversations, opened to carry on, deleted with a
// styled confirm. Opened from a coin's card or check with that coin as its
// subject. A turn whose coin the brain had no data for says the brain is
// collecting it (the open conversation is read again each minute until it's
// ready), then offers "Data ready: ask again"; a research question the lookups
// can't answer offers "Put this on the research ballot" (the holders' vote,
// POST /api/community/questions with the session). Loaded on demand (it
// carries the wallet adapter).
import { useCallback, useEffect, useId, useRef, useState, type KeyboardEvent, type ReactNode, type RefObject } from 'react'
import { HAS_TOKEN, TOKEN } from '../site'
import { WalletShell } from '../../wallet'
import { Cards, type Open } from '../braincam/Cards'
import { Suggested } from './Suggested'
import { suggestedOf } from './viral'
import { withPopular } from '../watch/watch'
import { ApiError, communityApi } from '../api'
import { publicRpc, type Network } from '../community'
import { useHolderWallet } from '../hooks'
import { communityInfo } from '../landing'
import { Modal } from '../Modal'
import { SignIn } from '../SignIn'
import { Tag, plain, primary } from '../ui'
import { AnswerView } from './Answer'
import { MyShares, ShareTurn } from '../share/ShareButton'
import { readsWalletSoFar } from '../share/share'
import { Spark } from './AskButton'
import { useAskError, useAskInfo } from './useAskInfo'
import {
  AskError,
  MAX_CHARS,
  PRIVACY_LINE,
  acquiringOf,
  acquiringWords,
  answerOf,
  ballotWords,
  applyEvent,
  askApi,
  askInfoNow,
  evidenceTarget,
  liveTurn,
  mergeAcquiring,
  panelState,
  quotaLine,
  refreshAskInfo,
  setAskInfo,
  shortAddress,
  startLive,
  stateWords,
  tokenUrl,
  waitingOnData,
  withQuota,
  type AskInfo,
  type ConversationSummary,
  type Evidence,
  type Live,
  type PanelState,
  type Turn,
} from './ask'

type Request = { about: string | null; question?: string | null; n: number }

export default function AskPanel({ open, request, onClose }: { open: boolean; request: Request; onClose: () => void }) {
  const [network, setNetwork] = useState<Network>('mainnet')
  useEffect(() => {
    void communityInfo().then((c) => c && setNetwork(c.network))
  }, [])
  return (
    <WalletShell endpoint={publicRpc(network)} autoConnect>
      <Panel open={open} request={request} onClose={onClose} />
    </WalletShell>
  )
}

type Conv = { id: number | null; title: string | null; turns: Turn[] }
const NEW: Conv = { id: null, title: null, turns: [] }

/** Where the panel remembers being full width. */
const WIDE_KEY = 'mb.ask_wide'

const STYLE =
  '.ask-panel[open]{animation:ask-in .22s ease-out}' +
  '@keyframes ask-in{from{transform:translateX(100%)}to{transform:none}}' +
  '@media (prefers-reduced-motion: reduce){.ask-panel[open]{animation:none}}' +
  '.ask-panel::backdrop{background:rgba(0,0,0,0.4)}'

function Panel({ open, request, onClose }: { open: boolean; request: Request; onClose: () => void }) {
  const ref = useRef<HTMLDialogElement>(null)
  const titleId = useId()
  const info = useAskInfo()
  const loadError = useAskError()
  const [now, setNow] = useState(() => Date.now())
  const [view, setView] = useState<'chat' | 'history'>('chat')
  // Side panel or full width, remembered on this browser.
  const [wide, setWide] = useState(() => {
    try {
      return localStorage.getItem(WIDE_KEY) === '1'
    } catch {
      return false
    }
  })
  const toggleWide = () => {
    const next = !wide
    setWide(next)
    try {
      localStorage.setItem(WIDE_KEY, next ? '1' : '0')
    } catch {
      // Storage off: the choice lasts until the page closes.
    }
  }
  const [conv, setConv] = useState<Conv>(NEW)
  const [live, setLive] = useState<Live | null>(null)
  const [refused, setRefused] = useState<string | null>(null)
  const [about, setAbout] = useState<string | null>(null)
  const [text, setText] = useState('')
  const [card, setCard] = useState<Open | null>(null)
  const ctl = useRef<AbortController | null>(null)
  /** Bumped when the wallet changes: an answer started before belongs to the last wallet. */
  const gen = useRef(0)
  const box = useRef<HTMLTextAreaElement>(null)
  const closeBtn = useRef<HTMLButtonElement>(null)
  const scroller = useRef<HTMLDivElement>(null)

  const load = useCallback(async () => {
    await refreshAskInfo()
  }, [])

  // The dialog follows `open`; while open, the quota is read again each minute.
  useEffect(() => {
    const d = ref.current
    if (!d) return
    if (open && !d.open) d.showModal()
    if (!open && d.open) d.close()
    if (!open) return
    const id = setInterval(() => {
      setNow(Date.now())
      void load()
    }, 60_000)
    return () => clearInterval(id)
  }, [open, load])

  // Each time it's asked to open: the subject it was opened about (a new
  // conversation when it changes; set while rendering, React's way to follow
  // a prop), then a fresh read and the focus.
  const [seen, setSeen] = useState(-1)
  if (open && request.n !== seen) {
    setSeen(request.n)
    setCard(null)
    if (request.about && request.about !== about) {
      if (conv.turns.length > 0 && !(live && !live.done)) {
        setConv(NEW)
        setView('chat')
      }
      setAbout(request.about)
    }
    if (request.question) setText(request.question)
  }
  useEffect(() => {
    if (!open) return
    const t = setTimeout(() => {
      void load()
      setNow(Date.now())
      const ready = panelState(askInfoNow()) === 'ready'
      ;(ready ? box.current : closeBtn.current)?.focus()
    }, 40)
    return () => clearTimeout(t)
  }, [request.n, open, load])

  useEffect(() => {
    const s = scroller.current
    if (s) s.scrollTop = s.scrollHeight
  }, [conv.turns.length, live])

  // A turn waiting on data the brain is collecting: the conversation is read again each minute, so its
  // "Data ready: ask again" shows once the data is in.
  const waiting = open && conv.id != null && conv.turns.some(waitingOnData)
  useEffect(() => {
    if (!waiting || conv.id == null) return
    const id = conv.id
    const g = gen.current
    const t = setInterval(() => {
      void askApi.conversation(id).then(
        (v) => {
          if (gen.current === g) setConv((cv) => (cv.id === id ? { ...cv, turns: mergeAcquiring(cv.turns, v.turns ?? []) } : cv))
        },
        () => {
          // Tried again next minute.
        },
      )
    }, 60_000)
    return () => clearInterval(t)
  }, [waiting, conv.id])

  // Another wallet (or none) signed in: the last one's conversation, history view and question go, and an answer still
  // streaming for it is stopped, so nothing of one wallet's shows to the next or is sent under its conversation.
  const wallet = info ? info.wallet : undefined
  const walletSeen = useRef<string | null | undefined>(undefined)
  useEffect(() => {
    if (wallet === undefined) return
    if (walletSeen.current !== undefined && walletSeen.current !== wallet) {
      gen.current += 1
      ctl.current?.abort()
      setConv(NEW)
      setLive(null)
      setView('chat')
      setAbout(null)
      setRefused(null)
      setText('')
    }
    walletSeen.current = wallet
  }, [wallet])

  const state: PanelState = info === null ? 'closed' : panelState(info, loadError)
  const running = !!live && !live.done
  const max = info?.max_chars || MAX_CHARS

  const send = async (raw: string) => {
    const question = raw.trim()
    const cur0 = askInfoNow()
    if (!question || running || !cur0 || panelState(cur0) !== 'ready' || question.length > max) return
    setText('')
    setRefused(null)
    let cur = startLive(question, about, conv.id)
    setLive(cur)
    const c = new AbortController()
    ctl.current = c
    const g = gen.current
    let started = false
    try {
      await askApi.ask(
        { text: question, conversation: conv.id, about },
        (e) => {
          if (e.type === 'start') started = true
          cur = applyEvent(cur, e)
          setLive(cur)
        },
        c.signal,
      )
      if (!cur.answer && !cur.error) cur = { ...cur, error: 'The answer stopped part way. Ask again in a minute.', done: true }
    } catch (e) {
      if (gen.current !== g) return
      if (!started && e instanceof AskError) {
        // Refused before it began: nothing was counted; the question goes back in the box.
        ctl.current = null
        setLive(null)
        setText(question)
        setRefused(e.message)
        void load()
        return
      }
      cur = {
        ...cur,
        error: c.signal.aborted
          ? 'You stopped this answer. It still counts as one of today’s asks; the brain finishes the step it was on, then your wallet is free to ask again.'
          : 'The brain stopped answering part way; it may be restarting. Ask again in a minute.',
        done: true,
      }
    }
    if (gen.current !== g) return
    ctl.current = null
    const turn = liveTurn(cur, Date.now())
    setConv((cv) => ({ id: cur.conversation ?? cv.id, title: cv.title ?? cur.title ?? question, turns: [...cv.turns, turn] }))
    setLive(null)
    const latest = askInfoNow()
    if (cur.quota && latest) setAskInfo(withQuota(latest, cur.quota))
    else void load()
  }

  const newConversation = () => {
    if (running) return
    setConv(NEW)
    setAbout(null)
    setRefused(null)
    setView('chat')
    setTimeout(() => box.current?.focus(), 0)
  }

  const onEvidence = (e: Evidence) => {
    const t = evidenceTarget(e)
    if (!t) return
    if ('open' in t) setCard(t.open.kind === 'today' ? { kind: 'today', tab: 'graduated' } : t.open)
    else {
      onClose()
      location.hash = t.href
    }
  }

  const go = (href: string) => {
    onClose()
    location.hash = href
  }

  const words = info ? stateWords(info, state, now) : null
  const signedIn = !!info?.signed_in
  // Closed (or not on the test list): nothing to ask, so no examples and no history.
  const shut = state === 'closed' || state === 'test_closed' || state === 'error' || state === 'loading'

  return (
    <dialog
      ref={ref}
      aria-labelledby={titleId}
      data-testid="ask-panel"
      onCancel={(e) => {
        e.preventDefault()
        onClose()
      }}
      onClick={(e) => {
        if (e.target === e.currentTarget) onClose()
      }}
      data-wide={wide ? 'true' : 'false'}
      className={`ask-panel m-0 ml-auto h-dvh max-h-none w-full max-w-none border-0 bg-card p-0 text-ink shadow-2xl sm:border-l sm:border-line ${wide ? 'sm:w-full' : 'sm:w-[30rem]'}`}
    >
      <style>{STYLE}</style>
      {open && (
        <div className="flex h-full flex-col">
          <div className="flex items-center gap-2 border-b border-line px-4 py-3">
            <Spark className="h-5 w-5 text-accent" />
            <h2 id={titleId} className="text-base font-medium tracking-tight">
              Ask the Brain
            </h2>
            <Tag>beta</Tag>
            <div className="ml-auto flex items-center gap-1.5">
              {signedIn && !shut && (
                <button type="button" className={`${plain} px-2 py-1 text-xs`} onClick={() => setView(view === 'history' ? 'chat' : 'history')} disabled={running} data-k="ask-history-toggle" aria-pressed={view === 'history'}>
                  {view === 'history' ? 'Back' : 'History'}
                </button>
              )}
              {view === 'chat' && conv.turns.length > 0 && (
                <button type="button" className={`${plain} px-2 py-1 text-xs`} onClick={newConversation} disabled={running} data-k="ask-new">
                  New
                </button>
              )}
              {/* On a phone the panel is already the whole width. */}
              <button
                type="button"
                className={`${plain} px-2 py-1 text-xs max-sm:hidden`}
                onClick={toggleWide}
                aria-pressed={wide}
                data-k="ask-wide-toggle"
                title={wide ? 'Back to the side panel' : 'Use the full width of the window'}
              >
                {wide ? 'Side panel' : 'Expand'}
              </button>
              <button ref={closeBtn} type="button" aria-label="Close Ask the Brain" className="rounded-[3px] px-2 py-1 text-lg leading-none text-muted hover:bg-surface hover:text-ink" onClick={onClose}>
                ×
              </button>
            </div>
          </div>
          {info && state !== 'closed' && state !== 'test_closed' && (
            <p data-testid="ask-quota" className="num border-b border-line px-4 py-2 text-xs text-muted">
              {quotaLine(info)}
            </p>
          )}

          {/* Full width keeps a readable column: the answers and charts never stretch past 56rem. */}
          <div ref={scroller} className={`flex min-h-0 flex-1 flex-col gap-5 overflow-y-auto px-4 py-4 ${wide ? 'sm:px-[max(1rem,calc((100%-56rem)/2))]' : ''}`}>
            {view === 'history' ? (
              <History
                current={conv.id}
                retention={info?.retention_days ?? 90}
                now={now}
                onOpen={(v) => {
                  setConv({ id: v.id, title: v.title, turns: v.turns })
                  setAbout(null)
                  setView('chat')
                }}
                onDeleted={(id) => {
                  if (conv.id === id) setConv(NEW)
                }}
              />
            ) : (
              <>
                {conv.turns.length === 0 && !live && info && !shut && <Intro info={info} ready={state === 'ready'} onPick={(q) => void send(q)} onFill={setText} />}
                {conv.turns.map((t, i) => (
                  <TurnView key={t.id} t={t} carried={readsWalletSoFar(conv.turns, i)} onEvidence={onEvidence} signedIn={signedIn} onAgain={(q) => (state === 'ready' && !running ? void send(q) : setText(q))} />
                ))}
                {live && <LiveView l={live} />}
              </>
            )}
          </div>

          <div className="flex flex-col gap-2 border-t border-line px-4 py-3">
            {state === 'loading' && <p className="text-sm text-muted">Checking what you can ask…</p>}
            {state === 'error' && (
              <div data-testid="ask-state" data-state="error" className="flex flex-col gap-2 text-sm">
                <p className="font-medium">Can’t reach the brain just now</p>
                <p className="text-muted">It may be restarting. This panel tries again by itself.</p>
                <div>
                  <button type="button" className={plain} onClick={() => void load()}>
                    Try again
                  </button>
                </div>
              </div>
            )}
            {words && info && (
              <StateBox state={state} title={words.title} text={words.text}>
                {(state === 'signed_out' || (state === 'test_closed' && !info.signed_in)) && <SignIn onSignedIn={load} />}
                {HAS_TOKEN && state === 'signed_out' && (
                  <p data-testid="ask-get-token" className="text-xs text-muted">
                    No {TOKEN} yet?{' '}
                    {tokenUrl(info) && (
                      <>
                        <a href={tokenUrl(info)!} target="_blank" rel="noreferrer">
                          Get it on pump.fun
                        </a>
                        {' · '}
                      </>
                    )}
                    <a href="#/holders/stake" onClick={(e) => (e.preventDefault(), go('#/holders/stake'))}>
                      How staking works
                    </a>
                  </p>
                )}
                {(state === 'test_closed' || state === 'closed') && info.signed_in && <WalletAddress info={info} />}
                {HAS_TOKEN && state === 'not_holder' && (
                  <div data-testid="ask-get-token" className="flex flex-wrap gap-2">
                    {tokenUrl(info) && (
                      <a href={tokenUrl(info)!} target="_blank" rel="noreferrer" className={`${primary} self-start no-underline`}>
                        Get {TOKEN} on pump.fun
                      </a>
                    )}
                    <button type="button" className={`${plain} self-start`} onClick={() => go('#/holders/stake')}>
                      How to get and stake {TOKEN}
                    </button>
                  </div>
                )}
              </StateBox>
            )}
            {refused && (
              <p role="alert" data-testid="ask-refused" className="rounded-[3px] border-l-2 bg-surface px-3 py-2 text-sm" style={{ borderColor: 'var(--st-warning)' }}>
                {refused}
              </p>
            )}
            {view === 'chat' && (state === 'ready' || running) && (
              <Composer
                box={box}
                text={text}
                setText={setText}
                max={max}
                running={running}
                about={about}
                onClearAbout={() => setAbout(null)}
                onSend={() => void send(text)}
                onStop={() => ctl.current?.abort()}
              />
            )}
            {view === 'chat' && state === 'ready' && !running && conv.turns.length === 0 && !live && <Suggested questions={withPopular(info, suggestedOf(info))} typing={text.length > 0} onPick={(q) => void send(q)} />}
            <p className="text-xs text-muted">Paper only · not advice. The brain answers from what it has read, and can be wrong.</p>
          </div>
        </div>
      )}
      {card && <Cards open={card} onOpen={setCard} onClose={() => setCard(null)} research={null} now={now} />}
    </dialog>
  )
}

function StateBox({ state, title, text, children }: { state: PanelState; title: string; text: string; children?: ReactNode }) {
  return (
    <div data-testid="ask-state" data-state={state} className="flex flex-col gap-2 text-sm">
      <p className="font-medium">{title}</p>
      <p className="text-muted">{text}</p>
      {children}
    </div>
  )
}

function Intro({ info, ready, onPick, onFill }: { info: AskInfo; ready: boolean; onPick: (q: string) => void; onFill: (q: string) => void }) {
  const c = info.capabilities
  return (
    <div data-testid="ask-intro" className="flex flex-col gap-4">
      <p className="text-sm leading-relaxed">
        Ask about coins graduating from pump.fun, why the brain ruled one out, what its research found and what System 1 is watching. It answers from what it has read, and shows you what that was.
      </p>
      {info.examples.length > 0 && (
        <div className="flex flex-col gap-2">
          <p className="text-xs text-muted">Try one</p>
          <ul data-testid="ask-examples" className="flex flex-col gap-1.5">
            {info.examples.slice(0, 6).map((q) => (
              <li key={q}>
                <button
                  type="button"
                  className="w-full cursor-pointer rounded-[3px] border border-line px-3 py-2 text-left text-sm hover:bg-surface disabled:cursor-default disabled:opacity-60"
                  onClick={() => (ready ? onPick(q) : onFill(q))}
                  disabled={!ready}
                >
                  {q}
                </button>
              </li>
            ))}
          </ul>
        </div>
      )}
      <details data-testid="ask-capabilities" className="rounded-[3px] border border-line px-3 py-2 text-sm">
        <summary className="cursor-pointer font-medium">What I can and can’t answer</summary>
        <div className="mt-2 flex flex-col gap-3">
          {c.can.length > 0 && (
            <div>
              <p className="text-xs text-muted">I can tell you</p>
              <ul className="mt-1 flex list-disc flex-col gap-0.5 pl-5">
                {c.can.map((x) => (
                  <li key={x}>{x}</li>
                ))}
              </ul>
            </div>
          )}
          {c.cannot.length > 0 && (
            <div>
              <p className="text-xs text-muted">I won’t</p>
              <ul className="mt-1 flex list-disc flex-col gap-0.5 pl-5">
                {c.cannot.map((x) => (
                  <li key={x}>{x}</li>
                ))}
              </ul>
            </div>
          )}
          <p data-testid="ask-privacy" className="text-xs text-muted">
            {PRIVACY_LINE}
          </p>
          {c.data.length > 0 && (
            <div>
              <p className="text-xs text-muted">What I read, and how fresh it is</p>
              <dl className="mt-1 flex flex-col gap-0.5">
                {c.data.map((d) => (
                  <div key={d.what} className="flex flex-wrap justify-between gap-x-3">
                    <dt>{d.what}</dt>
                    <dd className="text-muted">{d.fresh}</dd>
                  </div>
                ))}
              </dl>
            </div>
          )}
        </div>
      </details>
    </div>
  )
}

function Question({ text, about }: { text: string; about?: string | null }) {
  return (
    <div className="flex flex-col items-end gap-1">
      {about && <span className="text-xs text-muted">About the coin {shortAddress(about)}</span>}
      <p className="max-w-[85%] rounded-[4px] border border-line bg-surface px-3 py-2 text-sm whitespace-pre-wrap break-words">{text}</p>
    </div>
  )
}

function TurnView({ t, carried, onEvidence, signedIn, onAgain }: { t: Turn; carried: boolean; onEvidence: (e: Evidence) => void; signedIn: boolean; onAgain: (question: string) => void }) {
  const a = answerOf({
    turn: t.id,
    answer: t.answer ?? '',
    evidence: t.evidence,
    flagged: t.flagged,
    held_back: t.held_back,
    charts: t.charts,
    chart: t.chart,
    sources: t.sources,
    acquiring: t.acquiring,
    suggest_ballot: t.suggest_ballot,
    stake_to_fetch: t.stake_to_fetch,
  })
  return (
    <article data-testid="ask-turn" data-state={t.state} className="flex flex-col gap-2">
      <Question text={t.question} about={t.about} />
      {t.state === 'failed' ? (
        <div className="flex flex-col gap-2">
          {a.text && <AnswerView a={a} onEvidence={onEvidence} />}
          <p data-state="error" className="rounded-[3px] border-l-2 bg-surface px-3 py-2 text-sm" style={{ borderColor: 'var(--st-critical)' }}>
            {t.error || 'The brain couldn’t finish this answer.'}
          </p>
        </div>
      ) : (
        <AnswerView a={a} onEvidence={onEvidence} />
      )}
      {t.state !== 'failed' && <Acquiring t={t} onAgain={onAgain} />}
      {t.state !== 'failed' && a.stake_to_fetch && <StakeToFetch line={a.stake_to_fetch} />}
      {t.state !== 'failed' && a.suggest_ballot && <BallotOffer text={a.suggest_ballot.text} signedIn={signedIn} />}
      {signedIn && <ShareTurn t={t} carried={carried} />}
    </article>
  )
}

/** The coins the brain started collecting for this answer: still collecting, or "Data ready: ask again". */
function Acquiring({ t, onAgain }: { t: Turn; onAgain: (question: string) => void }) {
  const w = acquiringWords(acquiringOf(t.acquiring))
  if (!w) return null
  return (
    <div
      data-testid="ask-acquiring"
      data-ready={w.ready ? 'true' : 'false'}
      className="flex flex-wrap items-center gap-x-3 gap-y-2 rounded-[3px] border-l-2 bg-surface px-3 py-2 text-sm"
      style={{ borderColor: w.ready ? 'var(--st-good)' : 'var(--c-s1)' }}
    >
      <span className={w.ready ? '' : 'text-muted'}>{w.text}</span>
      {w.ready && (
        <button type="button" className={`${primary} px-2.5 py-1 text-xs`} onClick={() => onAgain(t.question)} data-testid="ask-again">
          Data ready: ask again
        </button>
      )}
    </div>
  )
}

/** Fetching a coin the brain doesn't have is for holders who stake: what to do, with the staking page's link. */
function StakeToFetch({ line }: { line: { text: string; href: string } }) {
  return (
    <p data-testid="ask-stake" className="flex flex-wrap items-center gap-x-3 gap-y-1 rounded-[3px] border-l-2 bg-surface px-3 py-2 text-sm" style={{ borderColor: 'var(--c-s1)' }}>
      <span>{line.text}</span>
      <a href={line.href} className="font-medium">
        Stake
      </a>
    </p>
  )
}

/** A research question the lookups can't answer, offered for the holders' research ballot. */
function BallotOffer({ text, signedIn }: { text: string; signedIn: boolean }) {
  const [busy, setBusy] = useState(false)
  const [result, setResult] = useState<{ ok: boolean; text: string } | null>(null)
  const post = async () => {
    setBusy(true)
    try {
      setResult(ballotWords(await communityApi.ask(text)))
    } catch (e) {
      const err = e as ApiError
      setResult({
        ok: false,
        text:
          err instanceof ApiError && err.status === 401
            ? 'Sign in with your wallet to put it on the ballot.'
            : `The ballot didn’t take it: ${err instanceof ApiError ? (err.detail ?? 'the brain refused it just now') : 'the brain didn’t answer; it may be restarting'}.`,
      })
    } finally {
      setBusy(false)
    }
  }
  return (
    <div data-testid="ask-ballot" className="flex flex-col gap-2 rounded-[3px] border border-line px-3 py-2.5 text-sm">
      <p className="text-muted">The brain’s lookups can’t answer this, but its research can. Holders vote on what it researches next:</p>
      <p className="font-medium whitespace-pre-wrap break-words">“{text}”</p>
      {result ? (
        <p role="status" data-testid="ask-ballot-result" data-ok={result.ok ? 'true' : 'false'} className="rounded-[3px] border-l-2 bg-surface px-3 py-2" style={{ borderColor: result.ok ? 'var(--st-good)' : 'var(--st-warning)' }}>
          {result.text}
        </p>
      ) : signedIn ? (
        <button type="button" className={`${plain} self-start`} disabled={busy} onClick={() => void post()} data-testid="ask-ballot-post">
          {busy ? 'Putting it on the ballot…' : 'Put this on the research ballot'}
        </button>
      ) : (
        <p className="text-xs text-muted">Sign in with your wallet to put it on the ballot.</p>
      )}
    </div>
  )
}

function LiveView({ l }: { l: Live }) {
  return (
    <article data-testid="ask-live" className="flex flex-col gap-2" aria-busy={!l.done}>
      <Question text={l.question} about={l.about} />
      <ul data-testid="ask-steps" role="status" aria-live="polite" className="flex flex-col gap-1 text-xs text-muted">
        {(l.steps.length ? l.steps : ['Thinking about where to look']).map((s, i, all) => (
          <li key={i} className="flex items-center gap-2">
            {i === all.length - 1 && !l.answer ? (
              <span aria-hidden="true" className="inline-block h-2 w-2 animate-pulse rounded-full" style={{ background: 'var(--c-s1)' }} />
            ) : (
              <span aria-hidden="true" className="inline-block h-2 w-2 rounded-full" style={{ background: 'var(--c-track)' }} />
            )}
            {s}
          </li>
        ))}
      </ul>
      {l.preview && (
        <p data-testid="ask-preview" className="text-sm leading-relaxed whitespace-pre-wrap text-muted">
          {l.preview}
        </p>
      )}
    </article>
  )
}

function Composer({
  box,
  text,
  setText,
  max,
  running,
  about,
  onClearAbout,
  onSend,
  onStop,
}: {
  box: RefObject<HTMLTextAreaElement | null>
  text: string
  setText: (s: string) => void
  max: number
  running: boolean
  about: string | null
  onClearAbout: () => void
  onSend: () => void
  onStop: () => void
}) {
  const id = useId()
  const over = text.length > max
  const onKey = (e: KeyboardEvent<HTMLTextAreaElement>) => {
    if (e.key === 'Enter' && !e.shiftKey && !e.nativeEvent.isComposing) {
      e.preventDefault()
      onSend()
    }
  }
  return (
    <form
      className="flex flex-col gap-2"
      onSubmit={(e) => {
        e.preventDefault()
        onSend()
      }}
    >
      {about && (
        <span data-testid="ask-about-chip" className="inline-flex items-center gap-1.5 self-start rounded-full border border-line px-2.5 py-0.5 text-xs">
          About the coin {shortAddress(about)}
          <button type="button" aria-label="Stop asking about this coin" className="cursor-pointer text-muted hover:text-ink" onClick={onClearAbout}>
            ×
          </button>
        </span>
      )}
      <label htmlFor={id} className="sr-only">
        Your question
      </label>
      <textarea
        id={id}
        ref={box}
        data-testid="ask-box"
        rows={3}
        maxLength={max}
        value={text}
        onChange={(e) => setText(e.target.value)}
        onKeyDown={onKey}
        disabled={running}
        placeholder="Ask about today’s graduates, a coin, the brain’s checks or research…"
        className="w-full resize-none rounded-[3px] border border-line bg-bg px-2.5 py-2 text-sm disabled:opacity-60"
      />
      <div className="flex items-center justify-between gap-3">
        <span className={`num text-xs ${over ? 'text-[var(--st-critical)]' : 'text-muted'}`} data-testid="ask-count">
          {text.length.toLocaleString('en-US')} / {max.toLocaleString('en-US')}
        </span>
        {running ? (
          <button type="button" className={plain} onClick={onStop} data-testid="ask-stop">
            Stop
          </button>
        ) : (
          <button type="submit" className={primary} disabled={!text.trim() || over} data-testid="ask-send">
            Ask
          </button>
        )}
      </div>
    </form>
  )
}

/** The signed-in wallet's address, to copy (for the owner's test list). */
function WalletAddress({ info }: { info: AskInfo }) {
  const w = useHolderWallet()
  const full = info.wallet && !info.wallet.includes('…') ? info.wallet : w.address
  const [copied, setCopied] = useState<'yes' | 'select' | null>(null)
  if (!full) return info.wallet ? <p className="num font-mono text-xs">This wallet: {info.wallet}</p> : null
  const copy = async () => {
    try {
      await navigator.clipboard.writeText(full)
      setCopied('yes')
    } catch {
      const el = document.querySelector('[data-k=ask-wallet]')
      if (el) getSelection()?.selectAllChildren(el)
      setCopied('select')
    }
    setTimeout(() => setCopied(null), 2500)
  }
  return (
    <div className="flex flex-col gap-1.5 rounded-[3px] bg-surface p-2.5">
      <p className="text-xs text-muted">This wallet</p>
      <div className="flex flex-wrap items-center gap-2">
        <code data-k="ask-wallet" className="min-w-0 font-mono text-xs break-all select-all">
          {full}
        </code>
        <button type="button" className={`${plain} px-2 py-0.5 text-xs`} onClick={() => void copy()} data-testid="ask-copy">
          {copied === 'yes' ? 'Copied' : copied === 'select' ? 'Selected: copy it' : 'Copy'}
        </button>
      </div>
    </div>
  )
}

function History({ current, retention, now, onOpen, onDeleted }: { current: number | null; retention: number; now: number; onOpen: (v: { id: number; title: string; turns: Turn[] }) => void; onDeleted: (id: number) => void }) {
  const [list, setList] = useState<ConversationSummary[] | null>(null)
  const [error, setError] = useState<string | null>(null)
  const [confirm, setConfirm] = useState<ConversationSummary | null>(null)
  const [busy, setBusy] = useState(false)
  const read = useCallback(async () => {
    try {
      setList(await askApi.conversations())
      setError(null)
    } catch (e) {
      setError(e instanceof AskError ? e.message : 'The brain didn’t answer; it may be restarting.')
    }
  }, [])
  useEffect(() => {
    const t = setTimeout(() => void read(), 0)
    return () => clearTimeout(t)
  }, [read])
  const open = async (id: number) => {
    try {
      const v = await askApi.conversation(id)
      onOpen({ id: v.id, title: v.title, turns: (v.turns ?? []).map((t) => ({ ...t, evidence: t.evidence ?? [], flagged: t.flagged ?? [] })) })
    } catch (e) {
      setError(e instanceof AskError ? e.message : 'Can’t open that conversation just now.')
    }
  }
  const remove = async () => {
    if (!confirm) return
    setBusy(true)
    try {
      await askApi.remove(confirm.id)
      onDeleted(confirm.id)
      setConfirm(null)
      await read()
    } catch (e) {
      setError(e instanceof AskError ? e.message : 'Can’t delete it just now; try again in a minute.')
      setConfirm(null)
    } finally {
      setBusy(false)
    }
  }
  return (
    <section data-testid="ask-history" aria-label="Your conversations" className="flex flex-col gap-3">
      <p className="text-xs text-muted">Your conversations, newest first. Conversations are kept for {retention} days, then deleted.</p>
      {error && (
        <p role="alert" className="text-sm" style={{ color: 'var(--st-critical)' }}>
          {error}
        </p>
      )}
      {!list && !error && <p className="text-sm text-muted">Reading your conversations…</p>}
      {list && list.length === 0 && <p className="text-sm text-muted">No conversations yet. Ask a question and it’s kept here.</p>}
      {list && list.length > 0 && (
        <ul className="flex flex-col gap-1.5">
          {list.map((c) => (
            <li key={c.id} data-conversation={c.id} className={`flex items-center gap-2 rounded-[3px] border px-3 py-2 ${c.id === current ? 'border-ink' : 'border-line'}`}>
              <button type="button" className="min-w-0 flex-1 cursor-pointer text-left" onClick={() => void open(c.id)}>
                <span className="block truncate text-sm">{c.title || 'A conversation'}</span>
                <span className="text-xs text-muted">
                  {c.turns} {c.turns === 1 ? 'question' : 'questions'} · {agoWords(c.updated_at, now)}
                </span>
              </button>
              <button type="button" className={`${plain} px-2 py-0.5 text-xs`} onClick={() => setConfirm(c)} aria-label={`Delete “${c.title || 'A conversation'}”`} data-k="ask-delete">
                Delete
              </button>
            </li>
          ))}
        </ul>
      )}
      {(list || error) && (
        <p data-testid="ask-privacy" className="text-xs text-muted">
          {PRIVACY_LINE}
        </p>
      )}
      <MyShares now={now} />
      <Modal open={!!confirm} title="Delete this conversation?" onClose={() => setConfirm(null)}>
        <p className="text-sm">“{confirm?.title || 'A conversation'}” and its answers are deleted for good. This can’t be undone.</p>
        <div className="flex flex-wrap justify-end gap-2">
          <button type="button" className={plain} onClick={() => setConfirm(null)}>
            Cancel
          </button>
          <button type="button" className={primary} disabled={busy} onClick={() => void remove()} data-k="ask-delete-confirm">
            {busy ? 'Deleting…' : 'Delete'}
          </button>
        </div>
      </Modal>
    </section>
  )
}

function agoWords(t: number, now: number): string {
  const m = Math.max(0, Math.round((now - t) / 60_000))
  if (m < 1) return 'just now'
  if (m < 60) return `${m} min ago`
  const h = Math.round(m / 60)
  if (h < 24) return `${h} h ago`
  const d = Math.round(h / 24)
  return d === 1 ? 'yesterday' : `${d} days ago`
}

// The strategy lab on paper (#/strategy): a
// staked holder writes a plain rule, the brain reads it into a typed rule and
// shows it back in words built in code, the holder confirms it, and the brain
// replays it over the graduates it recorded (each decision only from what it
// had by then), with the sample; then the holder may follow it on paper on
// new graduates, or share a run as a card. Private to the wallet until
// shared. Apart from the brain's own Lab (#/lab: models and the paper
// tournament), whose paper/backtest tags it shares. Loaded on demand (the
// wallet adapter).
import { useCallback, useEffect, useRef, useState } from 'react'
import { HAS_TOKEN, SIGN_IN, TOKEN } from '../site'
import { BasisTag, Notice, PageHeader, StatTile, Attribution } from '../../components/ui'
import { cantLoad } from '../../states'
import { WalletShell } from '../../wallet'
import { publicRpc, type Network } from '../community'
import { communityInfo } from '../landing'
import { SignIn } from '../SignIn'
import { useOnSessionChange, useRequests } from '../sessionHooks'
import { Modal } from '../Modal'
import { input, plain, primary } from '../ui'
import { Section } from '../developers/parts'
import { AskChart } from '../ask/AskChart'
import { chartsOf } from '../ask/ask'
import {
  coinName,
  dayChoices,
  heldWords,
  LabError,
  labApi,
  outcomeChart,
  quotaWords,
  resultLines,
  skippedLines,
  sol,
  standingWords,
  utc,
  whyWords,
  type LabInfo,
  type Paper,
  type Run,
  type Shared,
  type Strategy,
} from './strategy'

export default function StrategyLab() {
  const [network, setNetwork] = useState<Network>('mainnet')
  useEffect(() => {
    void communityInfo().then((c) => c && setNetwork(c.network))
  }, [])
  return (
    <WalletShell endpoint={publicRpc(network)} autoConnect>
      <Page />
    </WalletShell>
  )
}

const NOTE =
  `Write a trading rule in plain words. The brain reads it, shows it back for you to confirm, and replays it over the coins it saw graduate from pump.fun, each decision made only from what it had recorded by then. Results are on paper, with the sample size; nothing is traded and nothing here is advice. ${HAS_TOKEN ? `For wallets that stake ${TOKEN}; your` : 'Your'} rules and results are private unless you share one.`

function Page() {
  /** undefined: reading. */
  const [info, setInfo] = useState<LabInfo | undefined>(undefined)
  const [error, setError] = useState<string | null>(null)
  const reqs = useRequests()
  const load = useCallback(async () => {
    // A read from before a later one, or from before the session changed, is dropped.
    const r = reqs.start()
    try {
      const v = await labApi.info()
      if (!r.fresh()) return
      setInfo(v)
      setError(null)
    } catch (e) {
      if (!r.fresh()) return
      setError(e instanceof LabError ? e.message : (e as Error).message)
    }
  }, [reqs])
  useEffect(() => {
    const t = setTimeout(() => void load(), 0)
    return () => clearTimeout(t)
  }, [load])
  // Signed in, out or as another wallet anywhere (another tab too): the last wallet's lab goes, then it reads again
  // (the lab itself is keyed by wallet below, so its strategies and choices never carry over).
  useOnSessionChange(() => {
    setInfo(undefined)
    setError(null)
    void load()
  })
  return (
    <>
      <PageHeader title="Strategy lab" note={NOTE}>
        <BasisTag basis="paper" />
        <BasisTag basis="backtest" />
      </PageHeader>
      {error && info === undefined ? (
        <Section title="The strategy lab">
          <Notice state="error">{cantLoad('the strategy lab', error)}</Notice>
        </Section>
      ) : info === undefined ? (
        <div data-state="loading" aria-label="Loading" className="h-40 rounded-[4px] bg-surface" />
      ) : !info.on ? (
        <Section title="Closed for now">
          <Notice state="empty">The strategy lab is closed on this brain for now. The brain’s record of its checks is at <a href="#/record">Track record</a>.</Notice>
        </Section>
      ) : !info.signed_in || !info.you ? (
        <Section title={SIGN_IN.title} note={SIGN_IN.note}>
          <div data-testid="lab-signed-out" className="flex flex-col gap-3">
            <SignIn onSignedIn={load} k="lab-signin" />
            {HAS_TOKEN && (
              <p className="text-xs text-muted">
                No stake yet? <a href="#/holders/stake">How staking works</a>
              </p>
            )}
          </div>
        </Section>
      ) : !info.you.eligible ? (
        <Section title="Your wallet">
          <div data-testid="lab-standing" data-eligible="false" className="flex flex-col gap-1">
            <p className="font-medium">{standingWords(info.you).title}</p>
            <p className="text-muted">{standingWords(info.you).line}</p>
            <p>
              <a href="#/holders/stake">Stake {TOKEN}</a>
            </p>
          </div>
        </Section>
      ) : (
        <Lab key={info.wallet ?? ''} info={info} reload={load} />
      )}
    </>
  )
}

function Lab({ info, reload }: { info: LabInfo; reload: () => Promise<void> }) {
  const you = info.you!
  const [list, setList] = useState<Strategy[] | null>(null)
  const [open, setOpen] = useState<Strategy | null>(null)
  const [problem, setProblem] = useState<string | null>(null)
  const box = useRef<HTMLTextAreaElement>(null)
  const loadList = useCallback(async () => {
    try {
      setList((await labApi.strategies()) ?? [])
    } catch (e) {
      setProblem((e as Error).message)
    }
  }, [])
  useEffect(() => {
    const t = setTimeout(() => void loadList(), 0)
    return () => clearTimeout(t)
  }, [loadList])
  const select = async (id: number) => {
    setProblem(null)
    try {
      setOpen(await labApi.strategy(id))
    } catch (e) {
      setProblem((e as Error).message)
    }
  }
  const refresh = async () => {
    await Promise.all([reload(), loadList(), open ? select(open.id) : Promise.resolve()])
  }
  return (
    <>
      <Section title="Your wallet" aside={<span className="num font-mono text-xs text-muted">{`${info.wallet!.slice(0, 4)}…${info.wallet!.slice(-4)}`}</span>}>
        <div data-testid="lab-standing" data-eligible="true" className="flex flex-col gap-1">
          <p className="font-medium">{standingWords(you).title}</p>
          <p data-testid="lab-quota" className="text-muted">
            {quotaWords(you)}
          </p>
        </div>
      </Section>
      <Composer
        info={info}
        box={box}
        onRead={async (s) => {
          setOpen(s)
          await Promise.all([reload(), loadList()])
        }}
      />
      {problem && (
        <p role="alert" className="text-sm" style={{ color: 'var(--st-critical)' }}>
          {problem}
        </p>
      )}
      {open && <StrategyView key={open.id} s={open} info={info} onChange={refresh} onAgain={() => box.current?.focus()} onDeleted={async () => {
        setOpen(null)
        await Promise.all([reload(), loadList()])
      }} />}
      <Section title="Your strategies" note={`Private to this wallet. Kept ${info.retention_days ?? 90} days after you last use one.`}>
        {list === null ? (
          <div data-state="loading" aria-label="Loading" className="h-16 rounded-[4px] bg-surface" />
        ) : list.length === 0 ? (
          <Notice state="empty">None yet. Write a rule above and the brain will read it.</Notice>
        ) : (
          <ul data-testid="lab-strategies" className="flex flex-col divide-y divide-line">
            {list.map((s) => (
              <li key={s.id} data-strategy={s.id} className="flex flex-wrap items-baseline justify-between gap-x-4 gap-y-1 py-2">
                <button type="button" className="min-w-0 flex-1 cursor-pointer text-left hover:underline" onClick={() => void select(s.id)}>
                  {s.words ?? s.text}
                </button>
                <span className="flex shrink-0 gap-3 text-xs text-muted">
                  {s.refusal ? 'Couldn’t be read' : !s.confirmed ? 'Not confirmed' : s.last_run ? `${s.last_run.summary.ahead} of ${s.last_run.summary.closed} ahead, ${s.last_run.window.words}` : 'Not replayed'}
                  {s.following && <span className="text-ink">Following on paper</span>}
                </span>
              </li>
            ))}
          </ul>
        )}
      </Section>
      <Attribution sources={['solana', 'brain']} />
    </>
  )
}

function Composer({ info, box, onRead }: { info: LabInfo; box: React.RefObject<HTMLTextAreaElement | null>; onRead: (s: Strategy) => Promise<void> }) {
  const you = info.you!
  const max = info.max_chars ?? 600
  const [text, setText] = useState('')
  const [busy, setBusy] = useState(false)
  const [problem, setProblem] = useState<string | null>(null)
  const go = async () => {
    setProblem(null)
    const t = text.trim()
    if (!t) return setProblem('Write a rule first.')
    if ([...t].length > max) return setProblem(`A rule can be at most ${max} characters.`)
    setBusy(true)
    try {
      const r = await labApi.read(t)
      await onRead(r.strategy)
    } catch (e) {
      setProblem((e as Error).message)
    } finally {
      setBusy(false)
    }
  }
  return (
    <Section title="Write a rule" note="When to buy (as a coin graduates, or at the brain’s look 15 minutes, 1 hour or 6 hours later), on facts the brain records, and when to sell (a multiple of the price, a fall, a time, or the pool dying).">
      <form
        className="flex flex-col gap-2"
        onSubmit={(e) => {
          e.preventDefault()
          void go()
        }}
      >
        <label htmlFor="lab-rule" className="sr-only">
          Your rule in plain words
        </label>
        <textarea id="lab-rule" ref={box} data-testid="lab-input" className={`${input} min-h-24`} maxLength={max} placeholder="e.g. buy graduates none of whose 15-minute checks failed and whose largest holder has under 20%; sell at 2x or after 6 hours" value={text} onChange={(e) => setText(e.target.value)} disabled={busy} />
        <div className="flex flex-wrap items-center gap-2">
          <button type="submit" data-testid="lab-read" className={primary} disabled={busy || text.trim() === '' || you.reads.left <= 0}>
            {busy ? 'Reading your rule…' : 'Read my rule'}
          </button>
          <span className="text-xs text-muted">{you.reads.left > 0 ? `${you.reads.left} of ${you.reads.per_day} reads left today.` : 'No rule reads left today. They reset at 00:00 UTC.'}</span>
        </div>
      </form>
      {problem && (
        <p role="alert" data-testid="lab-problem" className="text-sm" style={{ color: 'var(--st-critical)' }}>
          {problem}
        </p>
      )}
      {(info.examples ?? []).length > 0 && (
        <div className="flex flex-col gap-1">
          <p className="text-xs text-muted">Examples:</p>
          <div className="flex flex-wrap gap-2">
            {(info.examples ?? []).map((x) => (
              <button key={x} type="button" className={`${plain} text-left text-xs`} onClick={() => setText(x)}>
                {x}
              </button>
            ))}
          </div>
        </div>
      )}
      <details className="text-xs text-muted">
        <summary className="cursor-pointer">The facts a rule can use</summary>
        <ul className="mt-2 flex list-disc flex-col gap-1 pl-5">
          {(info.facts ?? []).map((f) => (
            <li key={f.key}>
              {f.label}
              {f.unit ? ` (${f.unit})` : f.yes_no ? ' (yes or no)' : ''}: at {f.stages.map((s) => (s === 'graduation' ? 'graduation' : `the ${s} look`)).join(', ')}
            </li>
          ))}
        </ul>
      </details>
    </Section>
  )
}

function StrategyView({ s, info, onChange, onAgain, onDeleted }: { s: Strategy; info: LabInfo; onChange: () => Promise<void>; onAgain: () => void; onDeleted: () => Promise<void> }) {
  const you = info.you!
  const [days, setDays] = useState(7)
  const [busy, setBusy] = useState<string | null>(null)
  const [problem, setProblem] = useState<string | null>(null)
  const [run, setRun] = useState<Run | null>(s.runs?.[0] ?? null)
  const [ask, setAsk] = useState<'follow' | 'delete' | null>(null)
  const act = async (what: string, f: () => Promise<unknown>) => {
    setProblem(null)
    setBusy(what)
    try {
      await f()
    } catch (e) {
      setProblem((e as Error).message)
    } finally {
      setBusy(null)
    }
  }
  const following = s.paper?.following ?? s.following ?? false
  return (
    <Section title={s.refusal ? 'The brain couldn’t read this rule' : s.confirmed ? 'Your rule' : 'Is this your rule?'}>
      <div data-testid="lab-strategy" data-id={s.id} data-confirmed={s.confirmed ? 'true' : 'false'} className="flex flex-col gap-3">
        <p className="text-xs text-muted">You wrote: “{s.text}”</p>
        {s.refusal ? (
          <>
            <p data-testid="lab-refusal">{s.refusal}</p>
            <button type="button" className={`${plain} self-start`} onClick={onAgain}>
              Write it another way
            </button>
          </>
        ) : (
          <>
            <blockquote data-testid="lab-words" className="border-l-2 border-line pl-3">
              {s.words}
            </blockquote>
            {s.notes.length > 0 && (
              <div className="text-xs text-muted">
                <p>How the brain read your words:</p>
                <ul className="list-disc pl-5">
                  {s.notes.map((n) => (
                    <li key={n}>{n}</li>
                  ))}
                </ul>
              </div>
            )}
            {!s.confirmed ? (
              <div className="flex flex-wrap gap-2">
                <button type="button" data-testid="lab-confirm" className={primary} disabled={busy != null} onClick={() => void act('confirm', async () => (await labApi.confirm(s.id), await onChange()))}>
                  That’s my rule
                </button>
                <button type="button" className={plain} onClick={onAgain}>
                  Not quite: write it again
                </button>
              </div>
            ) : (
              <div className="flex flex-wrap items-center gap-2">
                <label htmlFor="lab-days" className="text-sm">
                  Replay over
                </label>
                <select id="lab-days" data-testid="lab-days" className={`${input} w-auto`} value={days} onChange={(e) => setDays(Number(e.target.value))}>
                  {dayChoices(info.max_days ?? 14).map((d) => (
                    <option key={d} value={d}>
                      {d === 1 ? 'the last day' : `the last ${d} days`}
                    </option>
                  ))}
                </select>
                <button
                  type="button"
                  data-testid="lab-run"
                  className={primary}
                  disabled={busy != null || you.runs.left <= 0}
                  onClick={() =>
                    void act('run', async () => {
                      setRun(await labApi.run(s.id, days))
                      await onChange()
                    })
                  }
                >
                  {busy === 'run' ? 'Replaying…' : 'Replay it'}
                </button>
                <button type="button" data-testid="lab-follow" className={plain} disabled={busy != null} onClick={() => (following ? void act('follow', async () => (await labApi.follow(s.id, false), await onChange())) : setAsk('follow'))}>
                  {following ? 'Stop following on paper' : 'Follow it on paper'}
                </button>
                <span className="text-xs text-muted">{you.runs.left > 0 ? `${you.runs.left} of ${you.runs.per_day} replays left today.` : 'No replays left today.'}</span>
              </div>
            )}
          </>
        )}
        {problem && (
          <p role="alert" data-testid="lab-action-problem" className="text-sm" style={{ color: 'var(--st-critical)' }}>
            {problem}
          </p>
        )}
        <button type="button" className="cursor-pointer self-start text-xs text-accent hover:underline" onClick={() => setAsk('delete')}>
          Delete this strategy
        </button>
      </div>
      {run && <Results run={run} onShared={(sh) => setRun({ ...run, share: { id: sh.share.id, url: sh.share.url, link: sh.share.link } })} />}
      {s.paper && (s.paper.following || s.paper.trades.length > 0) && <PaperTrades p={s.paper} />}
      <Modal open={ask === 'follow'} title="Follow this rule on paper?" onClose={() => setAsk(null)}>
        <p className="text-sm">
          For the next {info.follow_days ?? 14} days the brain applies this rule to every coin that graduates, as it records it, and writes down each paper trade when it is decided. Nothing is traded. You can stop it any time; up to {you.follows.max} rules at once.
        </p>
        <div className="flex justify-end gap-2">
          <button type="button" className={plain} onClick={() => setAsk(null)}>
            Cancel
          </button>
          <button
            type="button"
            data-testid="lab-follow-yes"
            className={primary}
            onClick={() => {
              setAsk(null)
              void act('follow', async () => (await labApi.follow(s.id, true), await onChange()))
            }}
          >
            Follow on paper
          </button>
        </div>
      </Modal>
      <Modal open={ask === 'delete'} title="Delete this strategy?" onClose={() => setAsk(null)}>
        <p className="text-sm">Its replays and paper trades go with it. A card you shared stays up until you take it down.</p>
        <div className="flex justify-end gap-2">
          <button type="button" className={plain} onClick={() => setAsk(null)}>
            Keep it
          </button>
          <button
            type="button"
            data-testid="lab-delete-yes"
            className={primary}
            onClick={() => {
              setAsk(null)
              void act('delete', async () => (await labApi.remove(s.id), await onDeleted()))
            }}
          >
            Delete
          </button>
        </div>
      </Modal>
    </Section>
  )
}

function Results({ run, onShared }: { run: Run; onShared: (s: Shared) => void }) {
  const s = run.summary
  const chart = chartsOf([outcomeChart(run.trades)].filter(Boolean))[0]
  const [all, setAll] = useState(false)
  const [ask, setAsk] = useState(false)
  const [problem, setProblem] = useState<string | null>(null)
  const shown = all ? run.trades : run.trades.slice(0, 20)
  const share = async () => {
    setAsk(false)
    setProblem(null)
    try {
      onShared(await labApi.share(run.id))
    } catch (e) {
      setProblem((e as Error).message)
    }
  }
  return (
    <div data-testid="lab-results" data-small={s.small_sample ? 'true' : 'false'} className="mt-2 flex flex-col gap-3 border-t border-line pt-4">
      <h3 className="text-base font-medium">
        Replayed over {run.window.words} <BasisTag basis="paper" />
      </h3>
      <div className="grid grid-cols-2 gap-2 sm:grid-cols-4">
        <StatTile label="Paper trades" value={s.trades} note={`${s.closed} closed, ${s.open} open`} />
        <StatTile label="Came out ahead" value={`${s.ahead} of ${s.closed}`} note={!s.small_sample && s.hit_rate != null ? `${Math.round(s.hit_rate * 10) / 10}%` : 'too few for a rate'} />
        <StatTile label="1 SOL a trade" value={`${sol(s.sol_back)} SOL`} note={`back for ${s.closed} SOL in`} />
        <StatTile label="Middle trade" value={`${sol(s.median)} SOL`} note={`worst ${sol(s.worst)}, best ${sol(s.best)}`} />
      </div>
      <ul data-testid="lab-result-lines" className="flex flex-col gap-1">
        {resultLines(s, run.window.words).map((l) => (
          <li key={l}>{l}</li>
        ))}
      </ul>
      {chart && <AskChart chart={chart} />}
      {s.by_reason.length > 0 && <p className="text-xs text-muted">How trades ended: {s.by_reason.map((r) => `${whyWords(r.why).toLowerCase()} ${r.n}`).join(', ')}.</p>}
      {skippedLines(run.skipped).map((l) => (
        <p key={l} className="text-xs text-muted">
          {l}
        </p>
      ))}
      {run.trades.length > 0 && (
        <div className="overflow-x-auto">
          <table data-testid="lab-trades" className="w-full text-left text-xs">
            <thead className="text-muted">
              <tr>
                <th className="py-1 pr-3 font-normal">Coin</th>
                <th className="py-1 pr-3 font-normal">Bought</th>
                <th className="py-1 pr-3 font-normal">Sold</th>
                <th className="py-1 pr-3 font-normal">Why</th>
                <th className="py-1 font-normal">1 SOL became</th>
              </tr>
            </thead>
            <tbody>
              {shown.map((t) => (
                <tr key={t.pool} data-trade={t.pool} className="border-t border-line">
                  <td className="py-1 pr-3">
                    <a href={`#/check/${t.mint}`}>{coinName(t)}</a>
                  </td>
                  <td className="num py-1 pr-3 whitespace-nowrap">{utc(t.bought_at)}</td>
                  <td className="num py-1 pr-3 whitespace-nowrap">{t.sold_at ? `${utc(t.sold_at)} (${heldWords(t.held_minutes)})` : 'Still open'}</td>
                  <td className="py-1 pr-3">{whyWords(t.open ? null : t.why)}</td>
                  <td className="num py-1">{t.open ? `${sol(t.value_now)} SOL now` : `${sol(t.sol_back)} SOL`}</td>
                </tr>
              ))}
            </tbody>
          </table>
          {run.trades.length > 20 && !all && (
            <button type="button" className={`${plain} mt-2`} onClick={() => setAll(true)}>
              All {run.trades.length} trades
            </button>
          )}
          {run.trades_total > run.trades.length && <p className="mt-1 text-xs text-muted">The newest {run.trades.length} of {run.trades_total} trades are listed; the figures count them all.</p>}
        </div>
      )}
      <ul className="flex list-disc flex-col gap-1 pl-5 text-xs text-muted">
        {run.notes.map((n) => (
          <li key={n}>{n}</li>
        ))}
        {run.capped && <li>The window had more graduates than one replay reads: the earliest were replayed.</li>}
      </ul>
      <div data-testid="lab-share" className="flex flex-wrap items-center gap-2 text-sm">
        {run.share ? (
          <>
            <span>Shared as a card:</span>
            <a href={run.share.url} target="_blank" rel="noopener" data-testid="lab-share-link">
              {run.share.link ?? run.share.url}
            </a>
          </>
        ) : (
          <button type="button" data-testid="lab-share-open" className={plain} onClick={() => setAsk(true)}>
            Share as a card
          </button>
        )}
      </div>
      {problem && (
        <p role="alert" className="text-sm" style={{ color: 'var(--st-critical)' }}>
          {problem}
        </p>
      )}
      <Modal open={ask} title="Share this replay as a card?" onClose={() => setAsk(false)}>
        <p className="text-sm">Anyone with the link sees your rule in the brain’s words and these results. Your wallet and the words you typed aren’t on it. You can take it down from Ask the Brain’s shared answers.</p>
        <div className="flex justify-end gap-2">
          <button type="button" className={plain} onClick={() => setAsk(false)}>
            Cancel
          </button>
          <button type="button" data-testid="lab-share-yes" className={primary} onClick={() => void share()}>
            Share
          </button>
        </div>
      </Modal>
    </div>
  )
}

function PaperTrades({ p }: { p: Paper }) {
  const t = p.totals
  return (
    <div data-testid="lab-paper" data-following={p.following ? 'true' : 'false'} className="mt-2 flex flex-col gap-2 border-t border-line pt-4">
      <h3 className="text-base font-medium">
        Followed on paper <BasisTag basis="paper" />
      </h3>
      <p className="text-sm text-muted">
        {p.following ? `Following since ${p.started_at ? utc(p.started_at) : '–'}, until ${p.ends_at ? utc(p.ends_at) : '–'}.` : 'Not following now.'} Each trade is written down when the brain decided it, and never changed.
      </p>
      {p.trades.length === 0 ? (
        <Notice state="empty">No paper trades yet: the rule hasn’t bought a new graduate.</Notice>
      ) : (
        <>
          <p className="text-sm">
            {t.trades} paper trade{t.trades === 1 ? '' : 's'}: {t.closed} closed ({t.ahead} ahead, {sol(t.sol_back)} SOL back for {t.sol_in} in), {t.open} open.
          </p>
          <ul className="flex flex-col divide-y divide-line text-xs">
            {p.trades.map((x) => (
              <li key={x.pool} data-paper={x.pool} className="flex flex-wrap justify-between gap-x-3 gap-y-1 py-1">
                <a href={`#/check/${x.mint}`}>{coinName(x)}</a>
                <span className="text-muted">
                  bought {utc(x.bought_at)} (written {utc(x.recorded_at)})
                </span>
                <span>{x.sold_at ? `${whyWords(x.why)}: ${sol(x.sol_back)} SOL` : 'Open'}</span>
              </li>
            ))}
          </ul>
        </>
      )}
    </div>
  )
}

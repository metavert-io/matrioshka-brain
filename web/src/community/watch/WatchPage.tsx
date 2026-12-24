// The watchlist page (#/watch): sign in with the
// wallet that stakes, see where it stands in plain words, add coins (a mint or
// a pool) and take them off, read the alerts inbox (marked read once seen
// here), and see the Telegram link (#/telegram). Only the signed-in wallet's
// own; coin names come from the brain (through its name filter) and are drawn
// as React text. Loaded on demand (the wallet adapter).
import { useCallback, useEffect, useState } from 'react'
import { HAS_TOKEN, SIGN_IN, TOKEN } from '../site'
import { Notice, PageHeader } from '../../components/ui'
import { cantLoad } from '../../states'
import { WalletShell } from '../../wallet'
import { publicRpc, type Network } from '../community'
import { communityInfo } from '../landing'
import { SignIn } from '../SignIn'
import { useOnSessionChange, useRequests } from '../sessionHooks'
import { input, plain, primary } from '../ui'
import { Section } from '../developers/parts'
import { agoShort, coinOf, keptWords, kindWords, standingWords, todayWords, WatchError, watchApi, type Inbox, type Watch } from './watch'

export default function WatchPage() {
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
  `Coins you follow, and what happens to them: the brain tells you when a pool loses most of its SOL, when SOL is pulled out of it, and when the creator, the largest holders or a split supply move tokens. Facts from Solana, never advice.${HAS_TOKEN ? ` For wallets that stake ${TOKEN}.` : ''}`

/** Tells the header's bell to read again. */
const changed = () => dispatchEvent(new Event('mb-watch-changed'))

function Page() {
  /** undefined: reading; null: signed out. */
  const [w, setW] = useState<Watch | null | undefined>(undefined)
  const [error, setError] = useState<string | null>(null)
  const reqs = useRequests()
  const load = useCallback(async () => {
    // A read from before a later one, or from before the session changed, is dropped.
    const r = reqs.start()
    try {
      const v = await watchApi.watch()
      if (!r.fresh()) return
      setW(v)
      setError(null)
    } catch (e) {
      if (!r.fresh()) return
      setError(e instanceof WatchError && e.status === 404 ? 'off' : (e as Error).message)
    }
  }, [reqs])
  // Signed in, out or as another wallet anywhere (another tab too): the last wallet's list goes, then it reads again.
  useOnSessionChange(() => {
    setW(undefined)
    setError(null)
    void load()
  })
  useEffect(() => {
    const t = setTimeout(() => void load(), 0)
    const id = setInterval(() => void load(), 60_000)
    return () => {
      clearTimeout(t)
      clearInterval(id)
    }
  }, [load])
  return (
    <>
      <PageHeader title="Watchlist" note={NOTE} />
      {error && w === undefined ? (
        error === 'off' ? (
          <Section title="Not here">
            <Notice state="empty">This brain doesn’t keep watchlists.</Notice>
          </Section>
        ) : (
          <Section title="Your watchlist">
            <Notice state="error">{cantLoad('your watchlist', error)}</Notice>
          </Section>
        )
      ) : w === undefined ? (
        <div data-state="loading" aria-label="Loading" className="h-40 rounded-[4px] bg-surface" />
      ) : w === null ? (
        <Section title={SIGN_IN.title} note={SIGN_IN.note}>
          <div data-testid="watch-signed-out" className="flex flex-col gap-3">
            <SignIn onSignedIn={load} k="watch-signin" />
            {HAS_TOKEN && (
              <p className="text-xs text-muted">
                No stake yet? <a href="#/holders/stake">How staking works</a>
              </p>
            )}
          </div>
        </Section>
      ) : (
        <SignedIn key={w.wallet} w={w} reload={load} />
      )}
    </>
  )
}

function SignedIn({ w, reload }: { w: Watch; reload: () => Promise<void> }) {
  const words = standingWords(w)
  const [coin, setCoin] = useState('')
  const [busy, setBusy] = useState(false)
  const [problem, setProblem] = useState<string | null>(null)
  const [done, setDone] = useState<string | null>(null)
  const full = w.coins.length >= w.max_coins
  const add = async () => {
    setProblem(null)
    setDone(null)
    const c = coinOf(coin)
    if (!c) return setProblem('Paste the coin’s mint address (or its PumpSwap pool): 32 to 44 letters and numbers.')
    setBusy(true)
    try {
      const r = await watchApi.add(c)
      setDone(r.added ? `Watching ${r.coin.name}.` : `${r.coin.name} is on your watchlist already.`)
      setCoin('')
      await reload()
      changed()
    } catch (e) {
      setProblem((e as Error).message)
    } finally {
      setBusy(false)
    }
  }
  const remove = async (mint: string) => {
    setProblem(null)
    try {
      await watchApi.remove(mint)
      await reload()
    } catch (e) {
      setProblem((e as Error).message)
    }
  }
  return (
    <>
      {HAS_TOKEN && <Section title="Your wallet" aside={<span className="num font-mono text-xs text-muted">{`${w.wallet.slice(0, 4)}…${w.wallet.slice(-4)}`}</span>}>
        <div data-testid="watch-standing" data-eligible={w.standing.eligible ? 'true' : 'false'} className="flex flex-col gap-1">
          <p className="font-medium">{words.title}</p>
          <p className="text-sm text-muted">{words.line}</p>
          {!w.standing.eligible && (
            <p className="text-sm">
              <a href="#/holders/stake">Stake {TOKEN}</a>
            </p>
          )}
        </div>
      </Section>}
      <Section title="Coins" note={`Up to ${w.max_coins}. A coin that graduated to PumpSwap, or a PumpSwap pool the brain knows.`}>
        <form
          className="flex flex-wrap items-center gap-2"
          onSubmit={(e) => {
            e.preventDefault()
            void add()
          }}
        >
          <label htmlFor="watch-coin" className="sr-only">
            The coin’s mint or pool
          </label>
          <input id="watch-coin" data-testid="watch-input" className={`${input} max-w-[28rem] flex-1 font-mono`} placeholder="The coin’s mint address" value={coin} onChange={(e) => setCoin(e.target.value)} disabled={!w.standing.eligible || full || busy} autoComplete="off" spellCheck={false} />
          <button type="submit" data-testid="watch-add" className={primary} disabled={!w.standing.eligible || full || busy || coin.trim() === ''}>
            {busy ? 'Adding…' : 'Watch'}
          </button>
        </form>
        {full && <p className="text-sm text-muted">Your watchlist is full: take a coin off to add another.</p>}
        {problem && (
          <p role="alert" data-testid="watch-problem" className="text-sm" style={{ color: 'var(--st-critical)' }}>
            {problem}
          </p>
        )}
        {done && (
          <p role="status" className="text-sm">
            {done}
          </p>
        )}
        {w.coins.length === 0 ? (
          <Notice state="empty">No coins yet. Paste a coin’s mint above, or send /watch &lt;mint&gt; to the Telegram bot.</Notice>
        ) : (
          <ul data-testid="watch-coins" className="flex flex-col divide-y divide-line">
            {w.coins.map((c) => (
              <li key={c.mint} data-coin={c.mint} className="flex flex-wrap items-baseline justify-between gap-x-4 gap-y-1 py-2 text-sm">
                <span className="min-w-0">
                  <a href={c.links.check} className="font-medium">
                    {c.name}
                  </a>
                  {keptWords(c) && <span className="ml-2 text-muted">{keptWords(c)}</span>}
                </span>
                <span className="flex shrink-0 gap-3 text-xs">
                  <a href={c.links.pool} target="_blank" rel="noopener noreferrer">
                    Pool on Solscan
                  </a>
                  <button type="button" className="cursor-pointer text-accent hover:underline" onClick={() => void remove(c.mint)} aria-label={`Stop watching ${c.name}`}>
                    Remove
                  </button>
                </span>
              </li>
            ))}
          </ul>
        )}
      </Section>
      <Alerts key={w.wallet} w={w} />
      <Section title="Telegram" note="Get these alerts as messages from the brain’s Telegram bot, and ask it questions.">
        <div data-testid="watch-telegram" className="flex flex-col gap-1 text-sm">
          {w.telegram.linked ? (
            <p>
              Linked{w.telegram.linked.username ? ` to @${w.telegram.linked.username}` : ''}. {w.telegram.linked.dm_paused ? 'Telegram refused the last message (was the bot blocked?): write to the bot again to get alerts there.' : 'Alerts come there too.'}
            </p>
          ) : (
            <p className="text-muted">{w.telegram.bot.on ? 'Not linked yet.' : (w.telegram.bot.why ?? 'The Telegram bot is off for now.')}</p>
          )}
          <p>
            <a href="#/telegram">{w.telegram.linked ? 'Manage the link' : 'Link Telegram'}</a>
          </p>
        </div>
      </Section>
      <p className="text-xs text-muted">{w.push}</p>
    </>
  )
}

function Alerts({ w }: { w: Watch }) {
  const [inbox, setInbox] = useState<Inbox | null>(null)
  const [more, setMore] = useState<Inbox['alerts']>([])
  const [now, setNow] = useState(() => Date.now())
  const [error, setError] = useState<string | null>(null)
  const load = useCallback(async () => {
    try {
      const v = await watchApi.inbox(30)
      setInbox(v)
      setError(null)
      setNow(Date.now())
      // Seen here: read.
      if (v && v.unread > 0 && v.latest != null) {
        await watchApi.read(v.latest).catch(() => null)
        changed()
      }
    } catch (e) {
      setError((e as Error).message)
    }
  }, [])
  useEffect(() => {
    const t = setTimeout(() => void load(), 0)
    const id = setInterval(() => void load(), 60_000)
    return () => {
      clearTimeout(t)
      clearInterval(id)
    }
  }, [load])
  const all = [...(inbox?.alerts ?? []), ...more]
  const older = async () => {
    const last = all[all.length - 1]
    if (!last) return
    try {
      const v = await watchApi.inbox(30, last.id)
      if (v) setMore((m) => [...m, ...v.alerts])
    } catch (e) {
      setError((e as Error).message)
    }
  }
  return (
    <Section title="Alerts" note={`${todayWords(w.today)}. Kept 30 days.${w.reads.paused ? ' The watch’s own reads of Solana are used up for today: alerts from the Brain Cam’s pools still come, the rest resume at 00:00 UTC.' : ''}`}>
      {error && !inbox ? (
        <Notice state="error">{cantLoad('your alerts', error)}</Notice>
      ) : !inbox ? (
        <div data-state="loading" aria-label="Loading" className="h-20 rounded-[4px] bg-surface" />
      ) : all.length === 0 ? (
        <Notice state="empty">No alerts yet. When a watched coin’s pool drains, SOL is pulled out, or its creator, largest holders or split supply move tokens, it shows here.</Notice>
      ) : (
        <>
          <ul data-testid="watch-alerts" className="flex flex-col divide-y divide-line">
            {all.map((a) => (
              <li key={a.id} data-alert={a.id} data-kind={a.kind} className="flex flex-wrap items-baseline gap-x-3 gap-y-1 py-2 text-sm">
                <span className="w-12 shrink-0 text-muted tabular-nums">{agoShort(a.at, now)}</span>
                <span className="min-w-0 flex-1">
                  <span className="mr-2 text-xs text-muted">{kindWords(a.kind)}</span>
                  {a.words}
                </span>
                <span className="flex shrink-0 gap-3 text-xs">
                  <a href={a.links.check}>Check it</a>
                  <a href={a.links.pool} target="_blank" rel="noopener noreferrer">
                    Pool on Solscan
                  </a>
                </span>
              </li>
            ))}
          </ul>
          {(more.length > 0 ? more.length % 30 === 0 : inbox.more) && (
            <button type="button" className={`${plain} self-start`} onClick={() => void older()}>
              Older alerts
            </button>
          )}
          <p className="text-xs text-muted">Facts from Solana, not advice.</p>
        </>
      )}
    </Section>
  )
}

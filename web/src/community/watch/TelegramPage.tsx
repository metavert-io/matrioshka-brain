// The Telegram link page (#/telegram): what the
// brain's bot does, and linking the signed-in wallet to a Telegram chat. A
// code made here lasts ten minutes and works once: open the bot with it, or
// send /link <code> to the bot in a private chat. While a code is shown the
// page reads again every few seconds, so it says "Linked" as soon as the bot
// has it. Unlinking asks first, in the site's own dialog. Loaded on demand.
import { useCallback, useEffect, useRef, useState } from 'react'
import { Notice, PageHeader } from '../../components/ui'
import { cantLoad } from '../../states'
import { WalletShell } from '../../wallet'
import { publicRpc, type Network } from '../community'
import { communityInfo } from '../landing'
import { Modal } from '../Modal'
import { SignIn } from '../SignIn'
import { useOnSessionChange, useRequests } from '../sessionHooks'
import { sameSession, session } from '../session'
import { plain, primary } from '../ui'
import { C, CopyButton, Section } from '../developers/parts'
import { countdown, watchApi, type LinkCode, type TelegramInfo } from './watch'

export default function TelegramPage() {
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
  'The brain’s Telegram bot runs the coin check (/check <mint>) anywhere, and in a private chat answers your questions with your wallet’s daily asks (/ask) and keeps your watchlist (/watch), sending its alerts as messages. Link your wallet here first.'

function Page() {
  const [info, setInfo] = useState<TelegramInfo | null>(null)
  const [error, setError] = useState<string | null>(null)
  const [code, setCode] = useState<LinkCode | null>(null)
  const [now, setNow] = useState(() => Date.now())
  const reqs = useRequests()
  const load = useCallback(async () => {
    // A read from before a later one, or from before the session changed, is dropped.
    const r = reqs.start()
    try {
      const v = await watchApi.telegram()
      if (!r.fresh()) return
      setInfo(v)
      setError(null)
    } catch (e) {
      if (!r.fresh()) return
      setError((e as Error).message)
    }
    setNow(Date.now())
  }, [reqs])
  // Signed in, out or as another wallet anywhere (another tab too): the last wallet's link and code go, then it
  // reads again.
  useOnSessionChange(() => {
    setCode(null)
    setInfo(null)
    setError(null)
    void load()
  })
  // Every few seconds while a code waits, else every minute.
  const waiting = code !== null && !info?.linked
  useEffect(() => {
    const t = setTimeout(() => void load(), 0)
    const id = setInterval(() => void load(), waiting ? 4000 : 60_000)
    const tick = waiting ? setInterval(() => setNow(Date.now()), 1000) : undefined
    return () => {
      clearTimeout(t)
      clearInterval(id)
      if (tick) clearInterval(tick)
    }
  }, [load, waiting])
  return (
    <>
      <PageHeader title="Telegram" note={NOTE} />
      {error && !info ? (
        <Section title="Telegram">
          <Notice state="error">{cantLoad('the Telegram link', error)}</Notice>
        </Section>
      ) : !info ? (
        <div data-state="loading" aria-label="Loading" className="h-40 rounded-[4px] bg-surface" />
      ) : (
        <>
          <Section title="The bot">
            <div data-testid="tg-bot" data-on={info.bot.on ? 'true' : 'false'} className="flex flex-col gap-1 text-sm">
              {info.bot.on ? (
                <p>
                  The bot is on{info.bot.username ? ': ' : '.'}
                  {info.bot.link && info.bot.username && (
                    <a href={info.bot.link} target="_blank" rel="noopener noreferrer">
                      @{info.bot.username}
                    </a>
                  )}
                </p>
              ) : (
                <p className="text-muted">{info.bot.why ?? 'The Telegram bot is off for now.'}</p>
              )}
              <ul className="mt-1 flex flex-col gap-0.5 text-muted">
                <li>
                  <C>/check &lt;mint&gt;</C> the brain’s checks on a coin, in a private chat or the group
                </li>
                <li>
                  <C>/ask &lt;question&gt;</C> ask the brain, with your wallet’s daily asks
                </li>
                <li>
                  <C>/watch &lt;mint&gt;</C>, <C>/unwatch</C>, <C>/watches</C> your watchlist (for wallets that stake)
                </li>
                <li>
                  <C>/link &lt;code&gt;</C>, <C>/unlink</C>, <C>/help</C>
                </li>
              </ul>
            </div>
          </Section>
          {!info.signed_in ? (
            <Section title="Sign in" note="Sign in with your wallet to link it. Signing in is a message your wallet signs: free, and not a transaction.">
              <div data-testid="tg-signed-out">
                <SignIn onSignedIn={load} k="tg-signin" />
              </div>
            </Section>
          ) : info.linked ? (
            <Linked info={info} onUnlinked={() => {
              setCode(null)
              void load()
            }} />
          ) : (
            <Link info={info} code={code} now={now} onCode={setCode} />
          )}
        </>
      )}
    </>
  )
}

function Link({ info, code, now, onCode }: { info: TelegramInfo; code: LinkCode | null; now: number; onCode: (c: LinkCode | null) => void }) {
  const [busy, setBusy] = useState(false)
  const [problem, setProblem] = useState<string | null>(null)
  const commandRef = useRef<HTMLElement>(null)
  const make = async () => {
    setProblem(null)
    setBusy(true)
    // A code made for the wallet signed in when it was asked for, never shown once another is (review F4).
    const same = sameSession(session)
    try {
      const c = await watchApi.code()
      if (same()) onCode(c)
    } catch (e) {
      setProblem((e as Error).message)
    } finally {
      setBusy(false)
    }
  }
  const left = code ? countdown(code.expires_at, now) : null
  return (
    <Section title="Link your wallet" note="Make a code, then open the bot with it (or send the command to the bot in a private chat). The code lasts ten minutes and works once.">
      <div data-testid="tg-link" className="flex flex-col gap-3 text-sm">
        {code && left !== 'expired' ? (
          <div data-testid="tg-code" className="flex flex-col gap-2">
            <p>
              Your code: <span className="num font-mono text-lg font-medium tracking-wider">{code.code}</span> <span className="text-muted">(expires in {left})</span>
            </p>
            <div className="flex flex-wrap items-center gap-2">
              {code.deep_link && (
                <a href={code.deep_link} target="_blank" rel="noopener noreferrer" className={`${primary} no-underline`}>
                  Open the bot with this code
                </a>
              )}
              <span className="text-muted">or send</span>
              <code ref={commandRef} className="num rounded-[3px] border border-line bg-bg px-2 py-1 font-mono">
                {code.command}
              </code>
              <CopyButton text={code.command} target={() => commandRef.current} testId="tg-copy" />
            </div>
            <p className="text-xs text-muted">Waiting for the bot… this page says so once it’s linked.</p>
          </div>
        ) : (
          <button type="button" data-testid="tg-make" className={`${primary} self-start`} disabled={!info.bot.on || busy} onClick={() => void make()}>
            {busy ? 'Making a code…' : code ? 'Make a new code' : 'Link Telegram'}
          </button>
        )}
        {code && left === 'expired' && <p className="text-muted">That code expired. Make a new one.</p>}
        {problem && (
          <p role="alert" className="text-sm" style={{ color: 'var(--st-critical)' }}>
            {problem}
          </p>
        )}
      </div>
    </Section>
  )
}

function Linked({ info, onUnlinked }: { info: TelegramInfo; onUnlinked: () => void }) {
  const [asking, setAsking] = useState(false)
  const [busy, setBusy] = useState(false)
  const [problem, setProblem] = useState<string | null>(null)
  const l = info.linked!
  const unlink = async () => {
    setBusy(true)
    setProblem(null)
    try {
      await watchApi.unlink()
      setAsking(false)
      onUnlinked()
    } catch (e) {
      setProblem((e as Error).message)
    } finally {
      setBusy(false)
    }
  }
  return (
    <Section title="Linked">
      <div data-testid="tg-linked" className="flex flex-col gap-2 text-sm">
        <p>
          This wallet is linked to {l.username ? <span className="font-medium">@{l.username}</span> : 'a Telegram chat'} since {new Date(l.at).toLocaleDateString('en-US', { day: 'numeric', month: 'short', year: 'numeric', timeZone: 'UTC' })}. Watchlist alerts come there, and /ask uses this wallet’s daily asks.
        </p>
        {l.dm_paused && <p style={{ color: 'var(--st-warning)' }}>Telegram refused the last message (was the bot blocked?). Write to the bot again and alerts resume.</p>}
        <button type="button" data-testid="tg-unlink" className={`${plain} self-start`} onClick={() => setAsking(true)}>
          Unlink
        </button>
      </div>
      <Modal open={asking} title="Unlink Telegram?" onClose={() => setAsking(false)}>
        <p className="text-sm">Alerts stop going to Telegram, and /ask there needs a new link. Your watchlist stays.</p>
        {problem && (
          <p role="alert" className="text-sm" style={{ color: 'var(--st-critical)' }}>
            {problem}
          </p>
        )}
        <div className="flex justify-end gap-2">
          <button type="button" className={plain} onClick={() => setAsking(false)}>
            Keep it
          </button>
          <button type="button" data-testid="tg-unlink-confirm" className={primary} disabled={busy} onClick={() => void unlink()}>
            Unlink
          </button>
        </div>
      </Modal>
    </Section>
  )
}

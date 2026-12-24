// Developer keys (#/developers/keys): sign in with the wallet (the same sign-in
// as Ask the Brain and Holders), see what the wallet's stake allows in plain
// words, make a key (its token shown once, with a copy button), see each
// key's last seven days, and revoke one with a styled confirm. The token lives
// only in this page's memory until "I've copied it": never stored. Key names
// are anyone's text, drawn as React text. Loaded on demand (the wallet adapter).
import { useCallback, useEffect, useId, useRef, useState } from 'react'
import { HAS_TOKEN, SIGN_IN, TOKEN } from '../site'
import { Notice, PageHeader } from '../../components/ui'
import { cantLoad } from '../../states'
import { WalletShell } from '../../wallet'
import { publicRpc, type Network } from '../community'
import { communityInfo } from '../landing'
import { Modal } from '../Modal'
import { SignIn } from '../SignIn'
import { useOnSessionChange, useRequests } from '../sessionHooks'
import { sameSession, session } from '../session'
import { Tag, input, plain, primary } from '../ui'
import { DayBars } from './charts'
import { useForensicsMinimum } from '../forensics/useMinimum'
import {
  DevError,
  KEY_NAME_MAX,
  MAX_KEYS,
  SITE,
  agoWords,
  cleanKeyName,
  createGate,
  dayWords,
  devApi,
  keyStatus,
  lastDays,
  plural,
  shortWallet,
  stakeWords,
  sum,
  type Created,
  type DevKey,
  type DevKeys,
} from './developers'
import { C, Code, CopyButton, Section } from './parts'
import { Reference } from './Reference'

export default function Keys() {
  const [network, setNetwork] = useState<Network>('mainnet')
  useEffect(() => {
    void communityInfo().then((c) => c && setNetwork(c.network))
  }, [])
  return (
    <WalletShell endpoint={publicRpc(network)} autoConnect>
      <KeysPage />
    </WalletShell>
  )
}

const NOTE =
  `A key tells the brain which app is calling. With one, your app gets 50 requests a second instead of 10, and its use is counted for you below. ${HAS_TOKEN ? `Keys are free, for wallets that stake ${TOKEN}, and they never unlock anything a visitor can’t read.` : 'You make them for your own apps, and for anyone you want to give one to.'}`

function KeysPage() {
  /** undefined: reading; null: signed out. */
  const [data, setData] = useState<DevKeys | null | undefined>(undefined)
  const [error, setError] = useState<DevError | null>(null)
  const [created, setCreated] = useState<Created | null>(null)
  const [now, setNow] = useState(() => Date.now())
  const reqs = useRequests()
  const load = useCallback(async () => {
    // A read from before a later one, or from before the session changed, is dropped.
    const r = reqs.start()
    try {
      const v = await devApi.keys()
      if (!r.fresh()) return
      setData(v)
      setError(null)
    } catch (e) {
      if (!r.fresh()) return
      setError(e instanceof DevError ? e : new DevError(0, null, (e as Error).message))
    }
    setNow(Date.now())
  }, [reqs])
  // Signed in, out or as another wallet anywhere (another tab too): the last wallet's keys and a key shown once go,
  // then it reads again.
  useOnSessionChange(() => {
    setCreated(null)
    setData(undefined)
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

  const min = useForensicsMinimum()
  return (
    <>
      <PageHeader title="Developer keys" note={NOTE} />
      <Section title="How keys work">
        {!HAS_TOKEN && (
          <p>
            Send a key as <C>Authorization: Bearer mbd_…</C> on <C>/api/v1</C> and <C>/mcp</C>. It works until you revoke it, and it opens what a visitor to this copy can’t ask for: new coin checks, ownership maps and Wallet Forensics.
          </p>
        )}
        {HAS_TOKEN && <p>
          Send a key as <C>Authorization: Bearer mbd_…</C> on <C>/api/v1</C> and <C>/mcp</C>. A key works while its wallet keeps the minimum staked in the {TOKEN} staking pools; when it doesn’t, or once you revoke the key, calls with it count
          as keyless: they still work, at the lower rate. Each wallet can have {MAX_KEYS} keys at once. Wallet Forensics (<C>/api/v1/wallets</C> and the MCP tool <C>wallets</C>) is currently for {TOKEN} holders: through the API it needs a working key (its wallet keeps the minimum staked) whose wallet also holds or stakes {min}. A wallet that only holds {TOKEN} can open Wallet Forensics on this site when it signs in, not through the API.
        </p>}
      </Section>
      {error && data === undefined ? (
        error.status === 404 ? (
          <Section title="Not here yet">
            <Notice state="empty">This brain doesn’t offer developer keys yet. Everything in the API still works without one.</Notice>
          </Section>
        ) : (
          <Section title="Your keys">
            <Notice state="error">{cantLoad('your keys', error.status ? `HTTP ${error.status}` : error.message)}</Notice>
          </Section>
        )
      ) : data === undefined ? (
        <div data-state="loading" aria-label="Loading" className="h-40 rounded-[4px] bg-surface" />
      ) : data === null ? (
        <SignedOut onSignedIn={load} />
      ) : (
        <SignedIn
          k={data}
          now={now}
          created={created}
          onCreated={(c) => {
            setCreated(c)
            void load()
          }}
          onDismiss={() => setCreated(null)}
          reload={load}
        />
      )}
      <Reference page="keys" title="Reference: keys and usage" />
    </>
  )
}

function SignedOut({ onSignedIn }: { onSignedIn: () => Promise<void> }) {
  return (
    <Section title={SIGN_IN.title} note={SIGN_IN.note}>
      <div data-testid="dev-signed-out" className="flex flex-col gap-3">
        <SignIn onSignedIn={onSignedIn} k="dev-signin" />
        {HAS_TOKEN && (
          <p className="text-xs text-muted">
            No stake yet? <a href="#/holders/stake">How staking works</a>
          </p>
        )}
      </div>
    </Section>
  )
}

function SignedIn({ k, now, created, onCreated, onDismiss, reload }: { k: DevKeys; now: number; created: Created | null; onCreated: (c: Created) => void; onDismiss: () => void; reload: () => Promise<void> }) {
  const words = stakeWords(k)
  const [revoking, setRevoking] = useState<DevKey | null>(null)
  return (
    <>
      {HAS_TOKEN && <Section title="Your wallet" aside={k.wallet ? <span className="num font-mono text-xs text-muted">{shortWallet(k.wallet)}</span> : undefined}>
        <div data-testid="dev-eligibility" data-eligible={k.eligible ? 'true' : 'false'} className="flex flex-col gap-1">
          <p className="font-medium">{words.title}</p>
          <p className="text-muted">{words.text}</p>
          {!k.eligible && (
            <p>
              <a href="#/holders/stake">Stake {TOKEN}</a>
            </p>
          )}
        </div>
      </Section>}
      {created && <NewToken c={created} onDismiss={onDismiss} />}
      <CreateKey k={k} onCreated={onCreated} />
      <Section title="Your keys" note={k.keys.length ? `${k.keys.length} of ${k.max_keys}. Requests are counted a day (UTC) and saved every minute.` : undefined}>
        {k.keys.length === 0 ? (
          <Notice state="empty">No keys yet. Make one above, and its use shows here.</Notice>
        ) : (
          <ul className="flex flex-col divide-y divide-line" data-testid="dev-keys">
            {k.keys.map((key) => (
              <KeyRow key={String(key.id)} k={key} eligible={k.eligible} now={now} onRevoke={() => setRevoking(key)} />
            ))}
          </ul>
        )}
      </Section>
      <Revoke k={revoking} onClose={() => setRevoking(null)} onDone={reload} />
    </>
  )
}

function CreateKey({ k, onCreated }: { k: DevKeys; onCreated: (c: Created) => void }) {
  const id = useId()
  const [name, setName] = useState('')
  const [busy, setBusy] = useState(false)
  const [problem, setProblem] = useState<string | null>(null)
  const gate = createGate(k)
  const submit = async () => {
    const clean = cleanKeyName(name)
    if (!clean) return setProblem('Give the key a name, such as the app that will use it.')
    setBusy(true)
    setProblem(null)
    // A key's one-time token belongs to the wallet signed in when it was made, never shown once another is (review F4).
    const same = sameSession(session)
    try {
      const created = await devApi.create(clean)
      if (!same()) return
      onCreated(created)
      setName('')
    } catch (e) {
      setProblem(e instanceof DevError ? e.message : 'The brain didn’t answer; it may be restarting. Try again in a minute.')
    } finally {
      setBusy(false)
    }
  }
  return (
    <Section title="Make a key">
      <form
        className="flex flex-col gap-2"
        data-testid="dev-create"
        onSubmit={(e) => {
          e.preventDefault()
          void submit()
        }}
      >
        <label htmlFor={id} className="text-muted">
          Its name (for you: the app or script that will use it)
        </label>
        <div className="flex flex-col gap-2 sm:flex-row">
          <input id={id} className={`${input} sm:max-w-sm`} value={name} maxLength={KEY_NAME_MAX} onChange={(e) => setName(e.target.value)} placeholder="my-dashboard" disabled={!gate.ok || busy} autoComplete="off" />
          <button type="submit" className={`${primary} self-start`} disabled={!gate.ok || busy || !name.trim()}>
            {busy ? 'Making it…' : 'Make a key'}
          </button>
        </div>
        {!gate.ok && gate.reason && <p className="text-xs text-muted">{gate.reason}</p>}
        {problem && (
          <p role="alert" className="text-sm" style={{ color: 'var(--st-critical)' }}>
            {problem}
          </p>
        )}
      </form>
    </Section>
  )
}

/** The token, shown once: copy it, then it's gone from the page. */
function NewToken({ c, onDismiss }: { c: Created; onDismiss: () => void }) {
  const code = useRef<HTMLElement>(null)
  const box = useRef<HTMLElement>(null)
  useEffect(() => {
    box.current?.scrollIntoView({ block: 'nearest' })
  }, [])
  return (
    <section ref={box} aria-label="Your new key" data-testid="dev-new-token" className="flex min-w-0 flex-col gap-3 rounded-[4px] border-2 border-ink bg-card p-5">
      <h2 className="text-base font-medium break-words">Your new key: {c.key.name}</h2>
      <p className="text-sm font-medium">Copy it now: you won’t see it again. The brain keeps only a hash of it, so nobody can show it to you later.</p>
      <div className="flex min-w-0 flex-wrap items-center gap-2 rounded-[3px] bg-surface p-2.5">
        <code ref={code} data-testid="dev-token" className="min-w-0 flex-1 font-mono text-sm break-all select-all">
          {c.token}
        </code>
        <CopyButton text={c.token} target={() => code.current} testId="dev-token-copy" />
      </div>
      <Code code={`export MB_DEV_KEY=<the key>\ncurl -s -H "Authorization: Bearer $MB_DEV_KEY" ${SITE}/api/v1/universe`} label="Use it" />
      <div>
        <button type="button" className={plain} onClick={onDismiss} data-testid="dev-token-done">
          I’ve copied it
        </button>
      </div>
    </section>
  )
}

function KeyRow({ k, eligible, now, onRevoke }: { k: DevKey; eligible: boolean; now: number; onRevoke: () => void }) {
  const days = lastDays(k.usage_7d, now)
  const total = sum(days)
  const st = keyStatus(k, eligible)
  return (
    <li data-key={String(k.id)} className="grid min-w-0 gap-3 py-4 first:pt-0 last:pb-0 md:grid-cols-[minmax(0,1fr)_16rem]">
      <div className="flex min-w-0 flex-col gap-1">
        <div className="flex min-w-0 flex-wrap items-center gap-2">
          <p data-k="key-name" className="min-w-0 font-medium break-words">
            {k.name}
          </p>
          <Tag strong={st.on}>{st.label}</Tag>
        </div>
        <p className="text-xs text-muted">
          <span className="font-mono">{k.prefix}…</span> · made {dayWords(k.created_at)} · last used {agoWords(k.last_used_at, now)}
        </p>
        {st.note && <p className="text-xs text-muted">{st.note}</p>}
        <div>
          <button type="button" className={`${plain} mt-1 px-2 py-0.5 text-xs`} onClick={onRevoke} aria-label={`Revoke the key “${k.name}”`} data-k="key-revoke">
            Revoke
          </button>
        </div>
      </div>
      <div className="flex min-w-0 flex-col gap-1">
        <p className="text-xs text-muted" data-k="key-total">
          {total ? `${plural(total, 'request')} in the last 7 days` : 'No requests in the last 7 days'}
        </p>
        {total > 0 && <DayBars days={days} label={`${k.name}: requests a day, the last 7 days`} />}
      </div>
    </li>
  )
}

function Revoke({ k, onClose, onDone }: { k: DevKey | null; onClose: () => void; onDone: () => Promise<void> }) {
  const [busy, setBusy] = useState(false)
  const [problem, setProblem] = useState<string | null>(null)
  const go = async () => {
    if (!k) return
    setBusy(true)
    setProblem(null)
    try {
      await devApi.revoke(k.id)
      await onDone()
      onClose()
    } catch (e) {
      setProblem(e instanceof DevError ? e.message : 'The brain didn’t answer; try again in a minute.')
    } finally {
      setBusy(false)
    }
  }
  return (
    <Modal
      open={!!k}
      title="Revoke this key?"
      onClose={() => {
        setProblem(null)
        onClose()
      }}
    >
      <p className="text-sm break-words">
        Apps using “{k?.name}” stop being recognised at once: their calls count as keyless, at 10 requests a second. This can’t be undone; you can make a new key.
      </p>
      {problem && (
        <p role="alert" className="text-sm" style={{ color: 'var(--st-critical)' }}>
          {problem}
        </p>
      )}
      <div className="flex flex-wrap justify-end gap-2">
        <button type="button" className={plain} onClick={onClose}>
          Cancel
        </button>
        <button type="button" className={primary} disabled={busy} onClick={() => void go()} data-k="key-revoke-confirm">
          {busy ? 'Revoking…' : 'Revoke'}
        </button>
      </div>
    </Modal>
  )
}

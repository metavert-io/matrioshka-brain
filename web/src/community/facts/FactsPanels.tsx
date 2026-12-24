// Trader facts on Check a coin, on the
// dark console: what happened to past graduates like this coin (with how
// many, and the matching rule in words), who created it and how the
// creator's other coins did, what selling an amount now would return (from
// the pool's live reserves), and, for a signed-in holder who stakes, their
// own trades in it set against the base rate when they bought (private).
// History and facts only; nothing here is advice. Logic and words in facts.ts.
// The holder's panels read again when anyone signs in or out (sessionHooks.ts).
import { Suspense, lazy, useCallback, useEffect, useLayoutEffect, useRef, useState, type FormEvent, type ReactNode } from 'react'
import { TOKEN } from '../site'
import { useSignedIn } from '../sessionHooks'
import { solscanLink } from '../links'
import type { CoinCheck } from '../check/check'
import {
  barWords,
  bars,
  exitPath,
  getFacts,
  isFound,
  lineWords,
  parseTokens,
  readWords,
  sentence,
  stateTone,
  tradeSol,
  widths,
  type BaseRates,
  type CreatorRecord,
  type ExitMath,
  type Got,
  type Trades,
} from './facts'

const FactsSignIn = lazy(() => import('./FactsSignIn'))

const INK2 = '#9c9c9c'
const ACCENT = '#7c9cff'
const TONE = { good: '#0aac23', warning: '#fbb315', critical: '#dc3c3d', muted: '#6f7480' } as const

type Load<T> = { state: 'loading' } | { state: 'done'; got: Got<T> }

/** GET a facts answer for `path` (again when `again` changes, and when the session does: `holder`). The setter it
 * returns is for this answer only: called after the key moved on (the session changed while a POST ran), it does
 * nothing, so a late answer can neither show the last session's data nor leave the panel loading. */
function useFacts<T>(path: string | null, again = 0, holder = false): [Load<T>, (l: Load<T>) => void] {
  const [l, set] = useState<{ key: string; load: Load<T> }>({ key: '', load: { state: 'loading' } })
  const epoch = useSignedIn().epoch
  const key = `${path}#${again}${holder ? `@${epoch}` : ''}`
  const latest = useRef(key)
  useLayoutEffect(() => {
    latest.current = key
  })
  useEffect(() => {
    if (!path) return
    let live = true
    void getFacts<T>(path).then((got) => live && set({ key, load: { state: 'done', got } }))
    return () => {
      live = false
    }
  }, [path, key])
  const load: Load<T> = l.key === key ? l.load : { state: 'loading' }
  return [
    load,
    (x) => {
      if (latest.current === key) set({ key, load: x })
    },
  ]
}

/** The time now, again every 5 seconds (for "read 4 s ago"). */
function useNow(): number {
  const [now, setNow] = useState(() => Date.now())
  useEffect(() => {
    const id = setInterval(() => setNow(Date.now()), 5000)
    return () => clearInterval(id)
  }, [])
  return now
}

/** Where a panel's facts come from, said under its heading, so the page keeps
 * what this check just read apart from what the brain recorded before. */
export const FROM_RECORDS = 'From the brain’s records'
export const FROM_POOL_NOW = 'From its pool right now'

function Panel({ title, k, children, foot, source }: { title: string; k: string; children: ReactNode; foot?: ReactNode; source?: string }) {
  return (
    <section aria-label={title} data-testid={k} className="flex flex-col gap-3 rounded-xl border border-white/10 bg-white/[0.03] p-4 sm:p-5">
      <div className="flex flex-col gap-0.5">
        <h3 className="font-medium">{title}</h3>
        {source && (
          <p className="text-xs" style={{ color: INK2 }} data-k="source">
            {source}
          </p>
        )}
      </div>
      {children}
      {foot && (
        <div className="mt-auto text-xs" style={{ color: INK2 }}>
          {foot}
        </div>
      )}
    </section>
  )
}

function Muted({ children, state }: { children: ReactNode; state?: string }) {
  return (
    <p className="text-sm" style={{ color: INK2 }} data-state={state} role={state ? 'status' : undefined}>
      {children}
    </p>
  )
}

/** What a load that isn't an answer says. */
function NotYet<T>({ load, what }: { load: Load<T>; what: string }) {
  if (load.state === 'loading')
    return (
      <Muted state="loading">
        Reading {what}…
      </Muted>
    )
  if (!load.got.ok) return <Muted state="error">{load.got.words}</Muted>
  return null
}

function Dot({ tone }: { tone: keyof typeof TONE }) {
  return <span aria-hidden="true" className="mt-1.5 inline-block size-2 shrink-0 rounded-full" style={{ background: TONE[tone] }} />
}

// ---- item 2: what usually happens to coins like this ----

function BaseRatesPanel({ coin }: { coin: string }) {
  const [load] = useFacts<BaseRates>(`/api/community/facts/base-rates/${encodeURIComponent(coin)}`)
  const b = load.state === 'done' && load.got.ok ? load.got.data : null
  return (
    <Panel
      source={FROM_RECORDS}
      title="What happened to coins like this"
      k="facts-base-rates"
      foot={isFound(b) ? `History, not a forecast: past graduates of the last ${b.lookback_days} days. Alive: 50% or more of their starting SOL kept; dying: 10% to 50%; dead: under 10%.` : null}
    >
      <NotYet load={load} what="past graduates like it" />
      {b && !isFound(b) && <Muted state="empty">{b.words}</Muted>}
      {isFound(b) && (
        <>
          <p className="text-lg leading-snug font-medium" data-k="facts-base-words">
            {b.words}
          </p>
          <ul className="flex flex-col gap-2" aria-label="At each look">
            {bars(b).map((x) => {
              const w = widths(x)
              return (
                <li key={x.label} data-look={x.label} data-pct={x.pct} className="flex flex-col gap-1">
                  <span className="flex flex-wrap justify-between gap-2 text-sm">
                    <span>At {x.label}</span>
                    <span style={{ color: INK2 }}>
                      {x.pct ? `${x.dead}% dead · ${x.alive}% alive` : `${x.dead} dead · ${x.alive} alive`} · {x.n} coin{x.n === 1 ? '' : 's'}
                      {!x.pct && ' (too few for percentages)'}
                    </span>
                  </span>
                  <span role="img" aria-label={barWords(x)} className="flex h-2.5 overflow-hidden rounded-full bg-white/10">
                    <span style={{ width: `${w.alive}%`, background: TONE.good }} />
                    <span style={{ width: `${w.dying}%`, background: TONE.warning }} />
                    <span style={{ width: `${w.dead}%`, background: TONE.critical }} />
                  </span>
                </li>
              )
            })}
          </ul>
          <details className="text-sm">
            <summary className="cursor-pointer" style={{ color: INK2 }}>
              How they were matched ({b.lookalikes} coin{b.lookalikes === 1 ? '' : 's'})
            </summary>
            <p className="mt-1" style={{ color: INK2 }}>
              {b.rule}
            </p>
          </details>
        </>
      )}
    </Panel>
  )
}

// ---- item 3: who created it ----

function CreatorPanel({ coin }: { coin: string }) {
  const [load] = useFacts<CreatorRecord>(`/api/community/facts/creator/${encodeURIComponent(coin)}`)
  const c = load.state === 'done' && load.got.ok ? load.got.data : null
  const wallet = isFound(c) ? c.links.find((l) => l.wallet)?.wallet : undefined
  return (
    <Panel title="Who created it" source={FROM_RECORDS} k="facts-creator" foot={isFound(c) ? 'What the chain shows, as the brain saw it: it sees a coin when it graduates, when someone checks it, or when its first buyers are traced, so launches that never graduated are mostly not seen.' : null}>
      <NotYet load={load} what="its creator" />
      {c && !isFound(c) && <Muted state="empty">{c.words}</Muted>}
      {isFound(c) && (
        <>
          <p className="text-sm" style={{ color: INK2 }}>
            Created by{' '}
            {wallet && solscanLink('account', wallet) ? (
              <a href={solscanLink('account', wallet)!} target="_blank" rel="noopener noreferrer" className="font-mono">
                {c.creator}
              </a>
            ) : (
              <span className="font-mono">{c.creator}</span>
            )}
            {c.creator_from && ` (${c.creator_from})`}
          </p>
          <p className="leading-snug" data-k="facts-creator-words">
            {c.words}
          </p>
          {c.coins.filter((x) => !x.this_coin).length > 0 && (
            <ul className="flex flex-col gap-1.5 text-sm" aria-label="The creator’s other coins">
              {c.coins
                .filter((x) => !x.this_coin)
                .slice(0, 8)
                .map((x) => (
                  <li key={`${x.mint}${x.coin}`} className="flex items-start gap-2">
                    <Dot tone={stateTone(x.latest_look?.state)} />
                    <span>
                      <span className="font-medium">{x.coin}</span> <span style={{ color: INK2 }}>{lineWords(x)}</span>
                    </span>
                  </li>
                ))}
            </ul>
          )}
          {c.first_buyers.map((w) => (
            <p key={w} className="text-sm" style={{ color: INK2 }}>
              {w}
            </p>
          ))}
        </>
      )}
    </Panel>
  )
}

// ---- item 5: exit math ----

type Asked = { tokens: number } | { pct: number } | null

function ExitPanel({ coin }: { coin: string }) {
  const [asked, setAsked] = useState<Asked>(null)
  const [again, setAgain] = useState(0)
  const [text, setText] = useState('')
  const [field, setField] = useState<string | null>(null)
  const [signIn, setSignIn] = useState(false)
  const [load] = useFacts<ExitMath>(exitPath(coin, asked ?? undefined), again, asked != null && 'pct' in asked)
  const now = useNow()
  const e = load.state === 'done' && load.got.ok ? load.got.data : null
  const signedOut = load.state === 'done' && !load.got.ok && load.got.code === 'signed_out'
  const submit = (ev: FormEvent) => {
    ev.preventDefault()
    const n = parseTokens(text)
    if (n == null) return setField('Type an amount of tokens, like 10M or 250,000.')
    setField(null)
    setAsked({ tokens: n })
  }
  return (
    <Panel
      source={FROM_POOL_NOW}
      title="If it were sold now"
      k="facts-exit"
      foot={
        isFound(e) ? (
          <>
            From the pool’s reserves on Solana ({readWords(e.read_at, now)}) and {e.fees_from} ({e.fees_pct}%), before network fees. Other trades move the price all the time. Facts, not advice.
          </>
        ) : null
      }
    >
      <form onSubmit={submit} className="flex flex-col gap-2" aria-label="Tokens to sell">
        <label htmlFor="facts-exit-tokens" className="text-xs uppercase" style={{ letterSpacing: '0.12em', color: INK2 }}>
          Tokens
        </label>
        <div className="flex flex-wrap gap-2">
          <input
            id="facts-exit-tokens"
            value={text}
            onChange={(ev) => {
              setText(ev.target.value)
              setField(null)
            }}
            placeholder="10M"
            inputMode="decimal"
            autoComplete="off"
            aria-invalid={field ? true : undefined}
            className="h-10 min-w-0 flex-1 rounded-lg border border-white/15 bg-white/[0.05] px-3 font-mono text-white outline-none focus:border-[#7c9cff]"
          />
          <button type="submit" className="h-10 rounded-lg px-4 text-sm font-medium" style={{ background: ACCENT, color: '#0b0d14' }}>
            Work it out
          </button>
        </div>
        <div className="flex flex-wrap items-center gap-1.5 text-xs" role="group" aria-label="A share of your own holding">
          <span style={{ color: INK2 }}>Or a share of your holding:</span>
          {[25, 50, 100].map((p) => (
            <button
              key={p}
              type="button"
              onClick={() => {
                setSignIn(false)
                setAsked({ pct: p })
              }}
              className="rounded-full border border-white/15 px-2.5 py-0.5 hover:bg-white/10"
            >
              {p}%
            </button>
          ))}
        </div>
        {field && (
          <p className="text-xs" style={{ color: '#ffb4a8' }} role="alert">
            {field}
          </p>
        )}
      </form>
      {signedOut ? (
        <div className="flex flex-col gap-2 text-sm" data-testid="facts-exit-signin">
          <p>A share of your holding reads your wallet’s balance of this coin: sign in first. It is never shown to anyone else.</p>
          {signIn ? (
            <Suspense fallback={<Muted>Loading the wallet…</Muted>}>
              <FactsSignIn onSignedIn={() => setAgain((n) => n + 1)} />
            </Suspense>
          ) : (
            <button type="button" onClick={() => setSignIn(true)} className="self-start rounded-lg bg-white/10 px-3 py-1.5 text-white hover:bg-white/15">
              Sign in
            </button>
          )}
        </div>
      ) : (
        <NotYet load={load} what="its pool" />
      )}
      {e && !isFound(e) && <Muted state="empty">{e.words}</Muted>}
      {isFound(e) && (
        <>
          <ul className="flex flex-col gap-2" aria-label="Sales">
            {e.sales.map((s) => (
              <li key={s.tokens} className="flex flex-col" data-tokens={s.tokens}>
                <span className="leading-snug">{sentence(s.words)}.</span>
                {s.what && (
                  <span className="text-xs" style={{ color: INK2 }}>
                    {s.what}
                  </span>
                )}
              </li>
            ))}
          </ul>
          {e.before_price_halves && <p className="text-sm">{sentence(e.before_price_halves.words)}.</p>}
          <p className="text-sm" style={{ color: INK2 }}>
            {e.last_hour.words}
          </p>
        </>
      )}
    </Panel>
  )
}

// ---- item 8: your trades (staked, private) ----

function TradesPanel({ coin }: { coin: string }) {
  const [again, setAgain] = useState(0)
  const [load, setLoad] = useFacts<Trades>(`/api/community/facts/me/trades?coin=${encodeURIComponent(coin)}`, again, true)
  const [signIn, setSignIn] = useState(false)
  const [busy, setBusy] = useState(false)
  const read = useCallback(async () => {
    setBusy(true)
    const got = await getFacts<Trades>('/api/community/facts/me/trades', { method: 'POST', headers: { 'content-type': 'application/json' }, body: JSON.stringify({ coin }) })
    setBusy(false)
    setLoad({ state: 'done', got })
  }, [coin, setLoad])
  const t = load.state === 'done' && load.got.ok ? load.got.data : null
  const code = load.state === 'done' && !load.got.ok ? load.got.code : null
  const tr = t && 'read' in t ? (t as Trades) : null
  const now = useNow()
  return (
    <Panel title="Your trades in it" k="facts-trades" foot={`Only you see this: your wallet’s own trades, read from Solana for holders who stake ${TOKEN}, a few times a day. Facts only, never advice.`}>
      {load.state === 'loading' && <Muted state="loading">Looking for your trades…</Muted>}
      {code === 'signed_out' && (
        <div className="flex flex-col gap-2 text-sm" data-state="signed-out">
          <p>Sign in to set your own trades in this coin against what happened to coins like it when you bought.</p>
          {signIn ? (
            <Suspense fallback={<Muted>Loading the wallet…</Muted>}>
              <FactsSignIn onSignedIn={() => setAgain((n) => n + 1)} />
            </Suspense>
          ) : (
            <button type="button" onClick={() => setSignIn(true)} className="self-start rounded-lg bg-white/10 px-3 py-1.5 text-white hover:bg-white/15">
              Sign in
            </button>
          )}
        </div>
      )}
      {code === 'needs_stake' && (
        <p className="text-sm" data-state="needs-stake">
          {load.state === 'done' && !load.got.ok && load.got.words}{' '}
          <a href="#/holders/stake">How to stake</a>
        </p>
      )}
      {load.state === 'done' && !load.got.ok && code !== 'signed_out' && code !== 'needs_stake' && <Muted state="error">{load.got.words}</Muted>}
      {tr && !tr.read && (
        <div className="flex flex-col gap-2 text-sm" data-state="not-read">
          <p style={{ color: INK2 }}>{tr.words}</p>
          <button type="button" disabled={busy || tr.reads_left <= 0} onClick={() => void read()} className="self-start rounded-lg px-3 py-1.5 font-medium disabled:opacity-60" style={{ background: ACCENT, color: '#0b0d14' }}>
            {busy ? 'Reading your wallet…' : 'Read my trades'}
          </button>
          <span className="text-xs" style={{ color: INK2 }}>
            {tr.reads_left} read{tr.reads_left === 1 ? '' : 's'} left today
          </span>
        </div>
      )}
      {tr?.read && (
        <div className="flex flex-col gap-3 text-sm" data-state={tr.coins?.length ? 'found' : 'empty'}>
          {(tr.coins ?? []).map((c) => (
            <div key={c.mint} className="flex flex-col gap-1.5">
              <p className="leading-snug">
                You bought {c.buys} time{c.buys === 1 ? '' : 's'} and sold {c.sells} time{c.sells === 1 ? '' : 's'}: {c.sol_in} SOL in, {c.sol_out} SOL out.
                {c.first_buy_minutes_after_graduation != null && ` Your first buy was ${c.first_buy_minutes_after_graduation} minutes after it graduated.`}
              </p>
              {c.base_rate_when_bought && (
                <p>
                  <span style={{ color: INK2 }}>When you bought{c.base_rate_when_bought.matched_at ? ` (matched at its ${c.base_rate_when_bought.matched_at} look)` : ''}: </span>
                  {c.base_rate_when_bought.words}
                </p>
              )}
              {c.after_the_buy && c.after_the_buy.length > 0 && (
                <ul className="flex flex-col gap-1" aria-label="What happened to it after">
                  {c.after_the_buy.map((a) => (
                    <li key={a.at} className="flex items-start gap-2">
                      <Dot tone={stateTone(a.state)} />
                      <span>
                        At {a.at}: {a.state} ({a.kept_pct}% of its starting SOL kept)
                      </span>
                    </li>
                  ))}
                </ul>
              )}
              <ul className="text-xs" style={{ color: INK2 }} aria-label="Your trades">
                {c.trades.map((x) => (
                  <li key={`${x.side}${x.at}`}>
                    {x.side === 'buy' ? 'Bought' : 'Sold'} {new Date(x.at).toISOString().slice(0, 16).replace('T', ' ')} UTC · {tradeSol(x.sol)}
                  </li>
                ))}
              </ul>
            </div>
          ))}
          {!tr.coins?.length && <p style={{ color: INK2 }}>No trades of yours in this coin in the transactions read. {tr.words}</p>}
          <p className="text-xs" style={{ color: INK2 }}>
            From your wallet’s latest {tr.transactions_read ?? 0} transactions{tr.read_at ? `, ${readWords(tr.read_at, now)}` : ''}
            {tr.capped ? '; today’s reads are used, so this is the last one.' : '.'}{' '}
            {!tr.capped && tr.reads_left > 0 && (
              <button type="button" disabled={busy} onClick={() => void read()} className="underline">
                Read again ({tr.reads_left} left)
              </button>
            )}
          </p>
        </div>
      )}
    </Panel>
  )
}

/** The trader facts under a check's answer: base rates and exit math for a coin with a PumpSwap pool, its creator for a pump.fun coin, and the signed-in holder's own trades in it. */
export function FactsPanels({ r }: { r: CoinCheck }) {
  const pool = r.kind === 'pool'
  const pump = pool || r.kind === 'curve'
  if (!pump) return null
  return (
    <div className="grid gap-5 lg:grid-cols-2" data-testid="facts">
      {pool && <BaseRatesPanel coin={r.mint} />}
      <CreatorPanel coin={r.mint} />
      {pool && <ExitPanel coin={r.mint} />}
      {pool && <TradesPanel coin={r.mint} />}
    </div>
  )
}

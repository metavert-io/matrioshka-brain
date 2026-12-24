// "Check a coin" (#/check, #/check/<mint>): anyone pastes a Solana coin's
// address and the brain checks it on chain with the rules it uses for
// graduates, live: each part lights up as it finishes (the coin, its
// holders, its pool, the rules, the brain's take). Then the answer: a
// verdict, the figures, the rules one by one, the brain's take and what it
// already knew. Plain words, paper only, never advice; nothing of the
// coin's own is loaded (its picture is drawn from its address). Under the
// figures, the coin's chart with what the brain saw pinned to it (its
// markers and the "what happened" timeline, community/chart); a coin card a
// timeline entry opens shows over the page. Logic and words in check.ts.
import { useEffect, useRef, useState, type FormEvent, type ReactNode } from 'react'
import { Attribution } from '../../components/ui'
import { AskAbout } from '../ask/AskButton'
import { Cards, type Open } from '../braincam/Cards'
import { SHELL_WORDS, TIER_COLOR, ago, clockWords, type Today } from '../braincam/mind'
import { CoinChart } from '../chart/CoinChart'
import { JupiterLink } from '../swap/JupiterLink'
import { FactsPanels } from '../facts/FactsPanels'
import { SubstancePanel } from '../substance/SubstancePanel'
import { OwnershipMap } from '../ownership/OwnershipMap'
import { RULE_OK } from '../claims'
import { CoinNarrative } from '../narratives/CoinNarrative'
import {
  STEPS,
  advance,
  errorView,
  holdersMeter,
  identicon,
  mintFrom,
  orderedRules,
  runCheck,
  shortMint,
  solPath,
  solWords,
  startSteps,
  tiles,
  verdictCounts,
  verdictTone,
  type CheckErrorBody,
  type CoinCheck as Result,
  type RuleStatus,
  type Steps,
  type Tone,
} from './check'

// The console is dark in both site themes (like the Brain Cam's frame):
// its inks and the status steps are the dark surface's.
const INK = '#efefef'
const INK2 = '#9c9c9c'
const ACCENT = '#7c9cff'
const TRACK = '#1b2a4d'
const TONE: Record<Tone, string> = { good: '#0aac23', critical: '#dc3c3d', warning: '#fbb315', accent: ACCENT }
const STATUS: Record<RuleStatus, { color: string; word: string }> = {
  pass: { color: '#0aac23', word: RULE_OK },
  fail: { color: '#dc3c3d', word: 'Failed' },
  unchecked: { color: '#6f7480', word: 'Not checked here' },
}

type Run =
  | { state: 'idle' }
  | { state: 'running'; key: string; address: string; steps: Steps }
  | { state: 'done'; key: string; result: Result }
  | { state: 'failed'; key: string; address: string; body: CheckErrorBody | null; status: number; message: string }

export default function CoinCheck({ mint }: { mint?: string }) {
  // What's typed, for the address it was typed under (a new address in the
  // URL shows in the box).
  const [typed, setTyped] = useState<{ for: string | undefined; text: string }>({ for: mint, text: mint ?? '' })
  const text = typed.for === mint ? typed.text : (mint ?? '')
  const setText = (t: string) => setTyped({ for: mint, text: t })
  const [field, setField] = useState<string | null>(null)
  const [again, setAgain] = useState(0)
  const key = mint ? `${mint}#${again}` : ''
  const [stored, setRun] = useState<Run>({ state: 'idle' })
  // No address: nothing to show; a new one: its check starting.
  const run: Run = !mint ? { state: 'idle' } : stored.state !== 'idle' && stored.key === key ? stored : { state: 'running', key, address: mint, steps: startSteps() }
  const [now, setNow] = useState(() => Date.now())
  const input = useRef<HTMLInputElement>(null)

  useEffect(() => {
    const id = setInterval(() => setNow(Date.now()), 15_000)
    return () => clearInterval(id)
  }, [])

  // A mint in the address runs a check (again when asked to).
  useEffect(() => {
    if (!mint) return
    const ctl = new AbortController()
    const k = `${mint}#${again}`
    void runCheck(
      mint,
      (step, state, words) =>
        setRun((r) => {
          const steps = r.state === 'running' && r.key === k ? r.steps : startSteps()
          return { state: 'running', key: k, address: mint, steps: advance(steps, step, state, words) }
        }),
      ctl.signal,
    ).then((o) => {
      if (ctl.signal.aborted) return
      setNow(Date.now())
      if (o.ok) {
        setRun({ state: 'done', key: k, result: o.result })
        // A pool's address stands for its coin: the shareable address is the coin's.
        if (o.result.mint !== mint) history.replaceState(null, '', `#/check/${o.result.mint}`)
      } else setRun({ state: 'failed', key: k, address: mint, body: o.body, status: o.status, message: o.message })
    })
    return () => ctl.abort()
  }, [mint, again])

  const submit = (e: FormEvent) => {
    e.preventDefault()
    const m = mintFrom(text)
    if (!m) {
      setField('That doesn’t look like a Solana address. Paste the coin’s mint address, or a pump.fun or DexScreener link.')
      input.current?.focus()
      return
    }
    setField(null)
    if (m === mint) setAgain((n) => n + 1)
    else location.hash = `#/check/${m}`
  }

  const paste = async () => {
    try {
      const t = await navigator.clipboard.readText()
      setText(t.trim())
      setField(null)
      const m = mintFrom(t)
      if (!m) setField('What you copied doesn’t hold a Solana address.')
      else if (m === mint) setAgain((n) => n + 1)
      else location.hash = `#/check/${m}`
    } catch {
      setField('Your browser didn’t let the page read what you copied. Paste it into the box instead (Ctrl+V, or ⌘V on a Mac).')
      input.current?.focus()
    }
  }

  const busy = run.state === 'running'
  // A coin's card, opened from its chart's timeline (over the page, outside the dark console).
  const [card, setCard] = useState<Open | null>(null)

  return (
    <section className="flex flex-col gap-5" aria-label="Check a coin">
      <header className="flex flex-col gap-1">
        <h1 className="text-2xl font-medium tracking-tight">Check a coin</h1>
        <p className="max-w-[80ch] text-sm text-muted">
          Paste any Solana coin’s address. The brain reads it straight from Solana and runs the same checks it runs on every coin that graduates from pump.fun: who can mint more or freeze it, how concentrated its holders are, how much is in its pool, and whether it can be sold. Paper only, and none of it is advice.
        </p>
      </header>

      {/* The site's link colour is for light pages; on the console, a lighter blue. */}
      <style>{'.coin-check a{color:#9db4ff}.coin-check a:hover{color:#c3d1ff}.coin-check a.chip{color:#fff}'}</style>
      <div
        className="coin-check relative overflow-hidden rounded-2xl border border-white/10 p-4 sm:p-6"
        style={{
          color: INK,
          background: 'radial-gradient(120% 80% at 0% 0%, rgba(56,217,200,0.10), transparent 55%), radial-gradient(90% 70% at 100% 0%, rgba(124,156,255,0.14), transparent 60%), #080b12',
        }}
      >
        <form onSubmit={submit} className="flex flex-col gap-2" aria-label="The coin to check">
          <label htmlFor="check-address" className="text-xs font-medium uppercase" style={{ letterSpacing: '0.14em', color: INK2 }}>
            Coin address
          </label>
          <div className="flex flex-col gap-2 sm:flex-row">
            <div className="relative min-w-0 flex-1">
              <input
                ref={input}
                id="check-address"
                value={text}
                onChange={(e) => {
                  setText(e.target.value)
                  setField(null)
                }}
                placeholder="Paste a mint, or a pump.fun or DexScreener link"
                autoComplete="off"
                autoCapitalize="off"
                spellCheck={false}
                aria-invalid={field ? true : undefined}
                aria-describedby="check-help"
                className="h-14 w-full rounded-xl border border-white/15 bg-white/[0.05] pr-[5.5rem] pl-4 font-mono text-[15px] text-white outline-none placeholder:font-sans placeholder:text-white/40 focus:border-[#7c9cff] focus:bg-white/[0.07]"
              />
              <button
                type="button"
                onClick={() => void paste()}
                className="absolute top-2 right-2 h-10 rounded-lg bg-white/10 px-3 text-sm text-white hover:bg-white/15"
              >
                Paste
              </button>
            </div>
            <button
              type="submit"
              disabled={busy}
              className="h-14 shrink-0 rounded-xl px-6 text-[15px] font-medium disabled:opacity-60"
              style={{ background: ACCENT, color: '#0b0d14' }}
            >
              {busy ? 'Checking…' : 'Check it'}
            </button>
          </div>
          <p id="check-help" className="text-xs" style={{ color: field ? '#ffb4a8' : INK2 }} aria-live="polite">
            {field ?? 'On pump.fun it’s the last part of the coin’s page address. A PumpSwap pool’s address works too.'}
          </p>
        </form>

        <TryOne />

        <div className="mt-6" aria-live="polite">
          {run.state === 'idle' && <Looks />}
          {run.state === 'running' && <Progress steps={run.steps} address={run.address} />}
          {run.state === 'done' && <ResultView r={run.result} now={now} onCard={(pool) => setCard({ kind: 'coin', pool })} />}
          {run.state === 'failed' && <Failure run={run} now={now} onRetry={() => setAgain((n) => n + 1)} />}
        </div>
      </div>
      <Cards open={card} onOpen={setCard} onClose={() => setCard(null)} research={null} now={now} />
    </section>
  )
}

/** A few of today's graduates to try. */
function TryOne() {
  const [today, setToday] = useState<{ data: Today | null; failed: boolean }>({ data: null, failed: false })
  useEffect(() => {
    let live = true
    fetch('/api/community/mind/today', { cache: 'no-store', credentials: 'same-origin' })
      .then((r) => (r.ok ? (r.json() as Promise<Today>) : Promise.reject(new Error(`HTTP ${r.status}`))))
      .then((d) => live && setToday({ data: d, failed: false }))
      .catch(() => live && setToday({ data: null, failed: true }))
    return () => {
      live = false
    }
  }, [])
  if (today.failed) return null
  const list = (today.data?.graduated ?? []).filter((g) => g.symbol).slice(0, 6)
  return (
    <div className="mt-4 flex flex-wrap items-center gap-2 text-sm">
      <span style={{ color: INK2 }}>Try one that graduated today:</span>
      {!today.data ? (
        <span data-state="loading" style={{ color: INK2 }}>
          finding them…
        </span>
      ) : list.length === 0 ? (
        <span data-state="empty" style={{ color: INK2 }}>
          No coin has graduated today yet.
        </span>
      ) : (
        list.map((g) => (
          <a
            key={g.pool}
            href={`#/check/${g.pool}`}
            className="chip rounded-full border border-white/15 bg-white/[0.04] px-3 py-1 no-underline hover:border-white/30 hover:bg-white/[0.08]"
          >
            ${g.symbol}
          </a>
        ))
      )}
    </div>
  )
}

/** Before a check: what it looks at. */
function Looks() {
  const items: [string, string][] = [
    ['Who can change it', 'Whether anyone can still mint more of it or freeze accounts.'],
    ['Who holds it', 'How much the 10 largest wallets own, the pool left out.'],
    ['Its pool', 'How much SOL is in its PumpSwap pool, or its bonding curve.'],
    ['Whether it sells', 'Whether its mint can block or skim a sale.'],
  ]
  return (
    <ul className="grid gap-3 sm:grid-cols-2 lg:grid-cols-4" aria-label="What the check looks at">
      {items.map(([t, d], i) => (
        <li key={t} className="rounded-xl border border-white/10 bg-white/[0.03] p-4">
          <span className="mb-2 flex size-7 items-center justify-center rounded-full text-xs font-medium" style={{ background: 'rgba(124,156,255,0.16)', color: ACCENT }}>
            {i + 1}
          </span>
          <p className="font-medium">{t}</p>
          <p className="mt-1 text-sm" style={{ color: INK2 }}>
            {d}
          </p>
        </li>
      ))}
    </ul>
  )
}

function Progress({ steps, address }: { steps: Steps; address: string }) {
  return (
    <div data-state="loading" role="status" className="rounded-xl border border-white/10 bg-white/[0.03] p-4 sm:p-5">
      <p className="mb-3 text-sm" style={{ color: INK2 }}>
        Checking <span className="font-mono text-white">{shortMint(address)}</span> on Solana…
      </p>
      <ol className="flex flex-col gap-2.5">
        {STEPS.map(({ step, label }) => {
          const s = steps[step]
          return (
            <li key={step} data-step={step} data-step-state={s.state} className="flex items-start gap-3">
              <StepDot state={s.state} />
              <span className="min-w-0">
                <span className={s.state === 'waiting' ? 'text-white/45' : 'text-white'}>{label}</span>
                {s.words && (
                  <span className="block text-sm" style={{ color: INK2 }}>
                    {s.words}
                  </span>
                )}
              </span>
            </li>
          )
        })}
      </ol>
    </div>
  )
}

function StepDot({ state }: { state: Steps['coin']['state'] }) {
  if (state === 'running')
    return <span aria-hidden="true" className="mt-1 inline-block size-4 shrink-0 animate-spin rounded-full border-2 border-white/20" style={{ borderTopColor: ACCENT }} />
  const done = state === 'done'
  const skipped = state === 'skipped'
  return (
    <span
      aria-hidden="true"
      className="mt-1 flex size-4 shrink-0 items-center justify-center rounded-full"
      style={{ background: done ? 'rgba(10,172,35,0.22)' : 'rgba(255,255,255,0.08)', color: done ? '#53c556' : INK2 }}
    >
      {done && (
        <svg viewBox="0 0 16 16" className="size-3" fill="none" stroke="currentColor" strokeWidth="2.5" strokeLinecap="round" strokeLinejoin="round">
          <path d="M3.5 8.5l3 3 6-7" />
        </svg>
      )}
      {skipped && <span className="block h-0.5 w-2 rounded bg-current" />}
    </span>
  )
}

function Identicon({ mint, size = 56 }: { mint: string; size?: number }) {
  const { cells, hue, hue2 } = identicon(mint)
  return (
    <svg viewBox="0 0 7 7" width={size} height={size} className="shrink-0 rounded-xl" aria-hidden="true">
      <rect width="7" height="7" fill={`hsl(${hue} 40% 16%)`} />
      {cells.flatMap((row, r) => row.map((on, c) => (on ? <rect key={`${r}-${c}`} x={c + 1} y={r + 1} width="1" height="1" fill={`hsl(${hue2} 72% 64%)`} /> : null)))}
    </svg>
  )
}

function Copy({ value }: { value: string }) {
  const [done, setDone] = useState<'idle' | 'copied' | 'failed'>('idle')
  return (
    <button
      type="button"
      onClick={() =>
        navigator.clipboard
          .writeText(value)
          .then(() => setDone('copied'))
          .catch(() => setDone('failed'))
          .finally(() => setTimeout(() => setDone('idle'), 2500))
      }
      className="rounded-md px-2 py-0.5 text-xs text-white/80 hover:bg-white/10"
      aria-label="Copy the coin’s address"
    >
      {done === 'copied' ? 'Copied' : done === 'failed' ? 'Select and copy it' : 'Copy'}
    </button>
  )
}

function Ext({ href, children, title, testid }: { href: string; children: ReactNode; title?: string; testid?: string }) {
  return (
    <a data-testid={testid} title={title} href={href} target="_blank" rel="noopener noreferrer" className="rounded-md border border-white/15 px-2.5 py-1 text-xs text-white no-underline hover:border-white/30 hover:bg-white/[0.06]">
      {children} <span aria-hidden="true">↗</span>
    </a>
  )
}

function ResultView({ r, now, onCard }: { r: Result; now: number; onCard: (pool: string) => void }) {
  const tone = TONE[verdictTone(r.verdict.state)]
  const meter = holdersMeter(r)
  const title = r.coin.symbol ? `$${r.coin.symbol}` : shortMint(r.mint)
  return (
    <article data-testid="check-result" aria-label={`The check of ${title}`} className="flex flex-col gap-5">
      <div className="flex flex-wrap items-start gap-4">
        <Identicon mint={r.mint} />
        <div className="flex min-w-0 flex-1 flex-col gap-1">
          <div className="flex flex-wrap items-baseline gap-x-3 gap-y-1">
            <h2 className="text-2xl font-medium tracking-tight break-all">{title}</h2>
            {r.coin.name && (
              <span className="truncate" style={{ color: INK2 }}>
                {r.coin.name}
              </span>
            )}
          </div>
          <div className="flex flex-wrap items-center gap-2 text-sm">
            <span className="font-mono" title={r.mint} style={{ color: INK2 }}>
              {shortMint(r.mint)}
            </span>
            <Copy value={r.mint} />
            <span className="hidden sm:inline" style={{ color: INK2 }} aria-hidden="true">
              ·
            </span>
            <span style={{ color: INK2 }}>{r.cached ? `Checked ${ago(r.at, now)}` : 'Checked just now'}</span>
          </div>
        </div>
        <div className="flex flex-wrap gap-2">
          <Ext href={r.links.pumpfun}>pump.fun</Ext>
          <Ext href={r.links.dexscreener}>DexScreener</Ext>
          <Ext href={r.links.solscan}>Solscan</Ext>
          <JupiterLink mint={r.mint}>
            {(href, label, title) => (
              <Ext href={href} title={title} testid="jupiter-link">
                {label}
              </Ext>
            )}
          </JupiterLink>
          <AskAbout about={r.mint} className="inline-flex items-center gap-1.5 rounded-lg border border-line px-3 py-1.5 text-sm hover:bg-card" />
        </div>
      </div>

      {r.asked && (
        <p className="text-sm" style={{ color: INK2 }}>
          You pasted its pool’s address (<span className="font-mono">{shortMint(r.asked)}</span>), so this is the pool’s coin.
        </p>
      )}

      <div
        data-testid="check-verdict"
        data-verdict={r.verdict.state}
        className="flex items-start gap-3 rounded-xl border p-4"
        style={{ borderColor: `${tone}66`, background: `${tone}14` }}
      >
        <VerdictIcon state={r.verdict.state} color={tone} />
        <div className="min-w-0">
          <p className="text-lg font-medium leading-snug sm:text-xl">{r.verdict.words}</p>
          <p className="mt-1 text-sm" style={{ color: INK2 }}>
            {verdictCounts(r)}
          </p>
        </div>
      </div>

      <CoinNarrative mint={r.mint} tone="console" fallback={(r as { tags?: unknown }).tags} substance={false} own />

      <ul className="grid gap-3 sm:grid-cols-3" aria-label="Figures">
        {tiles(r).map((t) => (
          <li key={t.label} className="rounded-xl border border-white/10 bg-white/[0.03] p-4">
            <p className="text-xs uppercase" style={{ letterSpacing: '0.12em', color: INK2 }}>
              {t.label}
            </p>
            <p className="mt-1 text-2xl font-semibold sm:text-3xl">{t.value}</p>
            {t.note && (
              <p className="mt-1 text-xs" style={{ color: INK2 }}>
                {t.note}
              </p>
            )}
          </li>
        ))}
      </ul>

      <div className="grid gap-3 md:grid-cols-2">
        {meter ? (
          <Meter
            label="Held by the 10 largest wallets"
            pct={meter.pct}
            limit={meter.limit}
            limitLabel="The brain’s limit"
            tone={meter.over ? TONE.critical : ACCENT}
            note={`The largest holds ${r.holders!.top1_pct}%. The pool and the bonding curve aren’t counted.`}
          />
        ) : (
          <div className="rounded-xl border border-white/10 bg-white/[0.03] p-4 text-sm" style={{ color: INK2 }}>
            Its holders couldn’t be read.
          </div>
        )}
        {r.kind === 'curve' && r.curve ? (
          <Meter label="Of the way to graduating" pct={r.curve.progress_pct} tone={ACCENT} note={`${solWords(r.curve.sol)} SOL in its bonding curve so far. It moves to PumpSwap when the curve sells out.`} />
        ) : (
          <MintFacts r={r} />
        )}
      </div>

      <div className="rounded-xl border border-white/10 bg-white/[0.03] p-4 sm:p-5">
        <CoinChart coin={r.mint} tone="console" onCard={onCard} />
      </div>

      <FactsPanels r={r} />

      <SubstancePanel coin={r.mint} />

      <OwnershipMap coin={r.mint} tone="console" />

      <a href={`#/forensics/coin/${r.mint}`} data-testid="check-forensics-link" className="-mt-2 self-start text-sm">
        Wallet Forensics: who bought it early, and whether any of them are joined by a paper trail →
      </a>

      <div className="grid gap-5 lg:grid-cols-[1.15fr_1fr]">
        <section aria-label="Its checks" className="rounded-xl border border-white/10 bg-white/[0.03] p-4 sm:p-5">
          <h3 className="mb-3 font-medium">Its checks</h3>
          <ul className="flex flex-col gap-3">
            {orderedRules(r.rules).map((x) => (
              <li key={x.rule} data-rule={x.rule} data-status={x.status} className="flex items-start gap-3">
                <RuleIcon status={x.status} />
                <span className="min-w-0">
                  <span className={x.status === 'unchecked' ? 'text-white/60' : 'text-white'}>{x.label}</span>
                  <span className="sr-only">: {STATUS[x.status].word}</span>
                  {(x.read || x.why) && (
                    <span className="block text-sm" style={{ color: INK2 }}>
                      {[x.read, x.why].filter(Boolean).join(' · ')}
                    </span>
                  )}
                </span>
              </li>
            ))}
          </ul>
        </section>

        <div className="flex flex-col gap-5">
          <section aria-label="The brain’s take" className="rounded-xl border border-white/10 bg-white/[0.03] p-4 sm:p-5">
            <h3 className="mb-2 font-medium">The brain’s take</h3>
            {r.take?.text ? (
              <>
                <blockquote className="border-l-2 pl-3 leading-relaxed" style={{ borderColor: ACCENT }}>
                  {r.take.text}
                </blockquote>
                <p className="mt-2 text-xs" style={{ color: INK2 }}>
                  Written by a small model from the figures above only. Not advice.
                </p>
              </>
            ) : (
              <p className="text-sm" style={{ color: INK2 }}>
                {r.take?.note ?? 'No take this time.'}
              </p>
            )}
          </section>
          {r.known && <Known r={r} now={now} />}
        </div>
      </div>

      <div className="flex flex-col gap-1 border-t border-white/10 pt-3 text-xs" style={{ color: INK2 }}>
        <div className="flex flex-wrap items-center gap-x-3 gap-y-1 [&_a]:text-[#9db4ff] [&_p]:text-[#9c9c9c]">
          {r.sol_usd?.source === 'coingecko' ? <Attribution sources={['solana', 'coingecko']} /> : <Attribution sources={['solana']} />}
          {r.sol_usd && r.sol_usd.source !== 'coingecko' && <span>SOL’s dollar price: {r.sol_usd.source === 'jupiter' ? 'Jupiter' : r.sol_usd.source}</span>}
        </div>
        <span>
          Paper only · not advice. The checks are the brain’s rules, not a promise about the coin: a coin that passes can still lose its value.
        </span>
      </div>
    </article>
  )
}

function VerdictIcon({ state, color }: { state: Result['verdict']['state']; color: string }) {
  const path =
    state === 'passes' ? (
      <path d="M5 10.5l3.2 3.2L15 6.5" />
    ) : state === 'ruled_out' ? (
      <path d="M6.5 6.5l7 7m0-7l-7 7" />
    ) : state === 'incomplete' ? (
      <path d="M10 5.5v5.5m0 3.2v.1" />
    ) : (
      <path d="M4 13.5c2.5-.2 4-1.5 5.2-3.6 1.2-2 2.8-3.6 6.3-3.9" />
    )
  return (
    <span className="flex size-9 shrink-0 items-center justify-center rounded-full" style={{ background: `${color}2e`, color }} aria-hidden="true">
      <svg viewBox="0 0 20 20" className="size-5" fill="none" stroke="currentColor" strokeWidth="2.2" strokeLinecap="round" strokeLinejoin="round">
        {path}
      </svg>
    </span>
  )
}

function RuleIcon({ status }: { status: RuleStatus }) {
  const { color } = STATUS[status]
  return (
    <span className="mt-0.5 flex size-5 shrink-0 items-center justify-center rounded-full" style={{ background: `${color}26`, color }} aria-hidden="true">
      <svg viewBox="0 0 16 16" className="size-3" fill="none" stroke="currentColor" strokeWidth="2.4" strokeLinecap="round" strokeLinejoin="round">
        {status === 'pass' ? <path d="M3.5 8.5l3 3 6-7" /> : status === 'fail' ? <path d="M4.5 4.5l7 7m0-7l-7 7" /> : <path d="M4.5 8h7" />}
      </svg>
    </span>
  )
}

/** One share against its whole: the fill in the tone, the track a darker
 * step of the same blue, the rule's limit (if any) marked on it. */
function Meter({ label, pct, limit, limitLabel, tone, note }: { label: string; pct: number; limit?: number; limitLabel?: string; tone: string; note: string }) {
  const p = Math.max(0, Math.min(100, pct))
  return (
    <figure className="m-0 rounded-xl border border-white/10 bg-white/[0.03] p-4">
      <figcaption className="flex items-baseline justify-between gap-3">
        <span className="text-sm" style={{ color: INK2 }}>
          {label}
        </span>
        <span className="text-2xl font-semibold">{Math.round(p * 10) / 10}%</span>
      </figcaption>
      <div
        role="meter"
        aria-label={label}
        aria-valuemin={0}
        aria-valuemax={100}
        aria-valuenow={p}
        aria-valuetext={`${p}%${limit != null ? `, limit ${limit}%` : ''}`}
        className="relative mt-3 h-2.5 rounded-full"
        style={{ background: TRACK }}
      >
        <div className="h-full rounded-full" style={{ width: `${p}%`, background: tone, minWidth: p > 0 ? 4 : 0 }} />
        {limit != null && (
          <span className="absolute -top-1 h-4.5 w-0.5 rounded" style={{ left: `calc(${limit}% - 1px)`, background: INK }} title={`${limitLabel}: ${limit}%`} />
        )}
      </div>
      {limit != null && (
        <div className="relative mt-1 h-4 text-[11px]" style={{ color: INK2 }}>
          <span className="absolute -translate-x-1/2 whitespace-nowrap" style={{ left: `${limit}%` }}>
            {limitLabel} {limit}%
          </span>
        </div>
      )}
      <p className="mt-2 text-xs" style={{ color: INK2 }}>
        {note}
      </p>
    </figure>
  )
}

function MintFacts({ r }: { r: Result }) {
  const yes = (b: boolean) => (b ? 'Yes' : 'No')
  const rows: [string, string][] = [
    ['Can more be minted?', yes(r.coin.mint_authority)],
    ['Can accounts be frozen?', yes(r.coin.freeze_authority)],
    ['Can its mint block a sale?', r.coin.sell_blockers == null ? 'Not read' : r.coin.sell_blockers.length ? `Yes: ${r.coin.sell_blockers.join(', ')}` : 'No'],
    ['Token program', r.coin.token_program === 'token-2022' ? 'Token-2022' : 'Token'],
  ]
  return (
    <section aria-label="Its mint" className="rounded-xl border border-white/10 bg-white/[0.03] p-4">
      <h3 className="mb-2 text-sm" style={{ color: INK2 }}>
        Its mint
      </h3>
      <dl className="grid grid-cols-[1fr_auto] gap-x-4 gap-y-1.5 text-sm">
        {rows.map(([k, v]) => (
          <div key={k} className="contents">
            <dt style={{ color: INK2 }}>{k}</dt>
            <dd className="m-0 text-right">{v}</dd>
          </div>
        ))}
      </dl>
    </section>
  )
}

/** What the brain already knew: its shell, and the pool's SOL at each look. */
function Known({ r, now }: { r: Result; now: number }) {
  const k = r.known!
  const path = solPath(k)
  return (
    <section aria-label="What the brain already knows" className="rounded-xl border border-white/10 bg-white/[0.03] p-4 sm:p-5">
      <h3 className="mb-1 font-medium">What the brain already knows</h3>
      <p className="flex items-center gap-2 text-sm" style={{ color: INK2 }}>
        <span aria-hidden="true" className="inline-block size-2 rounded-full" style={{ background: TIER_COLOR[k.tier] }} />
        {SHELL_WORDS[k.tier]}
      </p>
      {path.length >= 2 && <SolPath points={path} />}
      {k.live?.looks.length ? (
        <ul className="mt-3 flex flex-col gap-2 text-sm">
          {k.live.looks.map((l) => (
            <li key={l.stage}>
              <span style={{ color: INK2 }}>{clockWords(l.at)} · </span>
              {l.text}
            </li>
          ))}
        </ul>
      ) : (
        <p className="mt-2 text-sm" style={{ color: INK2 }}>
          It found this coin {ago(k.first_seen, now)}.
        </p>
      )}
      <a href="#/braincam" className="mt-3 inline-block text-sm text-[#9db4ff]">
        See it on the Brain Cam ›
      </a>
    </section>
  )
}

/** The pool's SOL at graduation and at each look: one line, the first and
 * latest labelled, every point named on hover and focus. */
function SolPath({ points }: { points: { label: string; at: number; sol: number }[] }) {
  const W = 320
  const H = 120
  const pad = { l: 8, r: 8, t: 22, b: 22 }
  const t0 = points[0].at
  const t1 = points[points.length - 1].at
  const max = Math.max(...points.map((p) => p.sol), 1e-9)
  const x = (t: number) => pad.l + ((t - t0) / Math.max(1, t1 - t0)) * (W - pad.l - pad.r)
  const y = (v: number) => pad.t + (1 - v / max) * (H - pad.t - pad.b)
  const d = points.map((p, i) => `${i ? 'L' : 'M'}${x(p.at).toFixed(1)},${y(p.sol).toFixed(1)}`).join('')
  const [hover, setHover] = useState<number | null>(null)
  const last = points.length - 1
  return (
    <figure className="m-0 mt-3">
      <figcaption className="text-xs" style={{ color: INK2 }}>
        SOL in its pool at each look
      </figcaption>
      <svg viewBox={`0 0 ${W} ${H}`} className="mt-1 w-full" role="img" aria-label={points.map((p) => `${p.label}: ${solWords(p.sol)} SOL`).join('; ')}>
        <line x1={pad.l} x2={W - pad.r} y1={H - pad.b} y2={H - pad.b} stroke="#474747" strokeWidth="1" />
        <path d={d} fill="none" stroke={ACCENT} strokeWidth="2" strokeLinejoin="round" strokeLinecap="round" />
        {points.map((p, i) => (
          <g key={p.label} onPointerEnter={() => setHover(i)} onPointerLeave={() => setHover(null)} onFocus={() => setHover(i)} onBlur={() => setHover(null)} tabIndex={0}>
            <circle cx={x(p.at)} cy={y(p.sol)} r="12" fill="transparent" />
            <circle cx={x(p.at)} cy={y(p.sol)} r="4" fill={ACCENT} stroke="#080b12" strokeWidth="2" />
            {(i === 0 || i === last || hover === i) && (
              <text
                x={x(p.at)}
                // Above the point, unless the line climbs from it (then below, clear of the line).
                y={i < last && points[i + 1].sol > p.sol ? y(p.sol) + 20 : y(p.sol) - 9}
                textAnchor={i === 0 ? 'start' : i === last ? 'end' : 'middle'}
                fontSize="13"
                fill={INK}
              >
                {hover === i ? `${p.label}: ` : ''}
                {solWords(p.sol)} SOL
              </text>
            )}
            <title>{`${p.label}: ${solWords(p.sol)} SOL`}</title>
          </g>
        ))}
      </svg>
    </figure>
  )
}

function Failure({ run, now, onRetry }: { run: Extract<Run, { state: 'failed' }>; now: number; onRetry: () => void }) {
  const v = errorView(run, now)
  const critical = v.tone === 'critical'
  return (
    <div
      data-state={critical ? 'error' : 'refused'}
      role="status"
      className="flex items-start gap-3 rounded-xl border p-4"
      style={{ borderColor: critical ? '#dc3c3d66' : 'rgba(255,255,255,0.12)', background: critical ? '#dc3c3d14' : 'rgba(255,255,255,0.03)' }}
    >
      <VerdictIcon state={critical ? 'ruled_out' : 'incomplete'} color={critical ? TONE.critical : INK2} />
      <div className="min-w-0">
        <p className="font-medium">{v.title}</p>
        <p className="mt-1 text-sm" style={{ color: INK2 }}>
          {v.text}
        </p>
        <p className="mt-1 font-mono text-xs break-all" style={{ color: INK2 }}>
          {run.address}
        </p>
        {v.retry && (
          <button type="button" onClick={onRetry} className="mt-3 rounded-lg bg-white/10 px-3 py-1.5 text-sm text-white hover:bg-white/15">
            Try again
          </button>
        )}
      </div>
    </div>
  )
}

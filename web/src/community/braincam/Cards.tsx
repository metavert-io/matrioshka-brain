// The Brain Cam's cards, each in the community edition's modal: a coin's card
// (where it sits and why, its pool, its chart with what the brain saw pinned
// to it, its last check rule by rule, the research and System 1's paper
// decisions on it), the memo reader (a round's question,
// who chose it, how far the research has got and its memos in full) and
// today's lists (coins found, checks run, why coins were ruled out). Plain
// words; pool sizes but no prices, and nothing that reads as advice.
import { useEffect, useState, type ReactNode } from 'react'
import { Attribution } from '../../components/ui'
import { cantLoad } from '../../states'
import { Modal } from '../Modal'
import { AskAbout } from '../ask/AskButton'
import { memoParagraphs, type Round } from '../community'
import { tabHref } from '../tabs'
import { solscanLink } from '../links'
import { CoinChart } from '../chart/CoinChart'
import { JupiterLink } from '../swap/JupiterLink'
import { SHELL_WORDS, TIER_COLOR, ageWords, ago, clockWords, coinName, latencyWords, pickedOfRound, pickedWords, poolSize, tidyNumbers, type CoinCard, type Reason, type Research, type Today, type Verdict } from './mind'
import { CardFacts } from '../facts/CardFacts'
import { NONE_FAILED_LABEL, NOT_A_RATING, RULE_OK } from '../claims'
import { CoinNarrative } from '../narratives/CoinNarrative'
import { OwnershipMap } from '../ownership/OwnershipMap'
import { Tags } from '../narratives/TagChips'

export type TodayTab = 'graduated' | 'found' | 'checked' | 'passed' | 'failed'
/** The card open over the Brain Cam. */
export type Open = { kind: 'coin'; pool: string } | { kind: 'memo'; round: number } | { kind: 'today'; tab: TodayTab }

const RULED_OUT = '#e2706c'

type Load<T> = { data: T | null; error: string | null; missing: boolean }

/** GET `url` as JSON (again every `every` ms when set); `missing` on 404. */
function useJson<T>(url: string, every = 0): Load<T> {
  const [s, set] = useState<Load<T>>({ data: null, error: null, missing: false })
  useEffect(() => {
    let live = true
    set({ data: null, error: null, missing: false })
    const get = async () => {
      try {
        const r = await fetch(url, { cache: 'no-store', credentials: 'same-origin' })
        if (!live) return
        if (r.status === 404) return set({ data: null, error: null, missing: true })
        if (!r.ok) return set((x) => ({ ...x, error: `HTTP ${r.status}` }))
        const data = (await r.json()) as T
        if (live) set({ data, error: null, missing: false })
      } catch (e) {
        if (live) set((x) => ({ ...x, error: (e as Error).message || 'network error' }))
      }
    }
    void get()
    const id = every ? setInterval(() => void get(), every) : null
    return () => {
      live = false
      if (id) clearInterval(id)
    }
  }, [url, every])
  return s
}

const num = (n: number) => n.toLocaleString('en-US')

function Waiting({ load, what, gone }: { load: Load<unknown>; what: string; gone: string }) {
  const state = load.missing ? 'empty' : load.error ? 'error' : 'loading'
  return (
    <p data-state={state} role="status" className="text-sm text-muted">
      {load.missing ? gone : load.error ? cantLoad(what, load.error) : 'Loading…'}
    </p>
  )
}

function Section({ title, children }: { title: string; children: ReactNode }) {
  return (
    <section className="flex flex-col gap-1.5" aria-label={title}>
      <h3 className="text-sm font-medium">{title}</h3>
      {children}
    </section>
  )
}

function Footer({ children, onClose }: { children?: ReactNode; onClose: () => void }) {
  return (
    <div className="flex flex-wrap items-center justify-between gap-3 border-t border-line pt-3 text-sm">
      <div className="flex flex-wrap gap-4">{children}</div>
      <button type="button" onClick={onClose} className="rounded-[3px] border border-line px-3 py-1 hover:bg-surface">
        Close
      </button>
    </div>
  )
}

/** A link-looking button. */
function Link({ onClick, children, label }: { onClick: () => void; children: ReactNode; label?: string }) {
  return (
    <button type="button" onClick={onClick} aria-label={label} className="cursor-pointer text-left text-accent underline decoration-accent/40 underline-offset-2 hover:decoration-accent">
      {children}
    </button>
  )
}

/** The open card, if any; one at a time, each in its own modal. */
export function Cards({ open, onOpen, onClose, research, now }: { open: Open | null; onOpen: (o: Open) => void; onClose: () => void; research: Research | null; now: number }) {
  if (!open) return null
  if (open.kind === 'coin') return <CoinModal key={`c${open.pool}`} pool={open.pool} onOpen={onOpen} onClose={onClose} now={now} />
  if (open.kind === 'memo') return <MemoModal key={`m${open.round}`} round={open.round} live={research?.round === open.round ? research : null} onClose={onClose} now={now} />
  return <TodayModal key="t" tab={open.tab} onOpen={onOpen} onClose={onClose} />
}

// ---- a coin ----

function CoinModal({ pool, onOpen, onClose, now }: { pool: string; onOpen: (o: Open) => void; onClose: () => void; now: number }) {
  const load = useJson<CoinCard>(`/api/community/mind/coins/${encodeURIComponent(pool)}`, 30_000)
  const c = load.data
  return (
    <Modal open wide title={c ? coinName(c.symbol, c.pool) : coinName(null, pool)} onClose={onClose}>
      <div data-testid="coin-card" className="flex flex-col gap-4">
        {!c ? <Waiting load={load} what="this coin" gone="The brain doesn’t know this coin any more." /> : <CoinBody c={c} onOpen={onOpen} now={now} />}
      </div>
      <Footer onClose={onClose}>
        <a href={`#/pool/${pool}`}>Its pool page: charts and trades</a>
        <JupiterLink mint={c?.mint} />
        <AskAbout about={pool} onOpen={onClose} />
      </Footer>
    </Modal>
  )
}

/** The brain's first checks seconds after the coin graduated, and how long each stage took. */
function VerdictSection({ v }: { v: Verdict }) {
  return (
    <Section title="Seconds after it graduated">
      <div data-testid="coin-verdict" data-pass={v.pass} className="flex flex-col gap-1.5 text-sm">
        <p style={v.pass ? undefined : { color: RULED_OUT }}>{v.words}</p>
        {v.more.map((m) => (
          <p key={m} className="text-muted">
            {m}
          </p>
        ))}
        {v.checks.length > 0 && (
          <ul className="flex flex-wrap gap-x-4 gap-y-0.5 text-xs">
            {v.checks.map((r) => (
              <li key={r.rule} data-pass={r.pass}>
                {r.pass ? '✓' : <span style={{ color: RULED_OUT }}>✗</span>} {r.label}
              </li>
            ))}
          </ul>
        )}
        <p className="text-xs text-muted">{latencyWords(v)} Facts from Solana, not advice; its 15-minute look checks it again with every rule.</p>
      </div>
    </Section>
  )
}

function CoinBody({ c, onOpen, now }: { c: CoinCard; onOpen: (o: Open) => void; now: number }) {
  const venue = c.dex === 'pumpswap' ? 'PumpSwap' : c.dex
  const facts: [string, string | null][] = [
    ['Pool size', poolSize(c.reserve_usd)?.replace(' pool', '') ?? null],
    ['Trades, last hour', c.tx_h1 == null ? null : num(c.tx_h1)],
    ['Trades, last 24 hours', c.tx_h24 == null ? null : num(c.tx_h24)],
    ['Buyers and sellers, 24 hours', c.buyers_h24 == null || c.sellers_h24 == null ? null : `${num(c.buyers_h24)} buyers · ${num(c.sellers_h24)} sellers`],
    ['Age', ageWords(c.created_at, now)],
    [c.found_at != null ? 'Found by the brain' : 'Known since', ago(c.found_at ?? c.first_seen, now)],
    ['Trades on', venue],
  ]
  return (
    <>
      <div className="flex flex-col gap-1">
        <p className="flex items-center gap-2">
          <span className="inline-block h-2.5 w-2.5 shrink-0 rounded-full" style={{ background: TIER_COLOR[c.tier] }} aria-hidden="true" />
          {SHELL_WORDS[c.tier]}
        </p>
        <p className="text-sm text-muted">
          {c.reason ? `Why: ${c.reason}. ` : ''}There since {ago(c.tier_since, now)}.
        </p>
      </div>

      <CoinNarrative mint={c.mint} fallback={c.tags} />

      <dl className="grid grid-cols-1 gap-x-6 gap-y-1.5 text-sm sm:grid-cols-2">
        {facts
          .filter(([, v]) => v)
          .map(([k, v]) => (
            <div key={k} className="flex justify-between gap-3 border-b border-line/60 py-1">
              <dt className="text-muted">{k}</dt>
              <dd className="num text-right">{v}</dd>
            </div>
          ))}
      </dl>

      {c.live && (
        <Section title="Since it graduated">
          <p className="text-sm">
            Graduated from pump.fun to PumpSwap {ago(c.live.graduated_at, now)}, with {c.live.sol_start >= 100 ? Math.round(c.live.sol_start).toLocaleString('en-US') : c.live.sol_start.toFixed(1)} SOL in its pool.{' '}
            {solscanLink('tx', c.live.signature) && (
              <a href={solscanLink('tx', c.live.signature)!} target="_blank" rel="noreferrer">
                The transaction
              </a>
            )}
          </p>
          {c.live.looks.length === 0 ? (
            <p className="text-sm text-muted">The brain looks again 15 minutes, an hour and six hours after a coin graduates.</p>
          ) : (
            <ul className="flex flex-col gap-1 text-sm">
              {c.live.looks.map((l) => (
                <li key={l.stage}>
                  <span className="text-muted">{ago(l.at, now)}:</span> {l.text}
                </li>
              ))}
            </ul>
          )}
          {c.live.takes.map((t) => (
            <p key={t.stage} className="rounded-[3px] bg-surface p-2 text-sm">
              <span className="font-medium">The brain’s take</span> <span className="text-muted">({ago(t.at, now)})</span>: {t.text}
            </p>
          ))}
          {c.live.takes.length > 0 && <p className="text-xs text-muted">Written by a small model from the figures above; shown only when every number in it is one of them. Not advice.</p>}
        </Section>
      )}

      {c.verdict && <VerdictSection v={c.verdict} />}

      <CoinChart coin={c.pool} layout="stack" />

      {c.live && <CardFacts pool={c.pool} />}

      {c.live && <OwnershipMap coin={c.mint ?? c.pool} stored compact />}

      {c.live && c.mint && (
        <a href={`#/forensics/coin/${c.mint}`} data-testid="card-forensics-link" className="text-sm">
          Wallet Forensics: its early buyers →
        </a>
      )}

      {(c.moves ?? []).length > 0 && (
        <Section title="Money moving in its pool">
          <ul className="flex flex-col gap-1 text-sm">
            {c.moves!.map((e) => (
              <li key={e.id}>
                <span className="text-muted">{ago(e.at, now)}:</span> {e.text}
              </li>
            ))}
          </ul>
        </Section>
      )}

      <Section title="Its last check">
        {!c.check ? (
          <p className="text-sm text-muted">Not checked yet: the brain checks a coin against its rules once it has the data.</p>
        ) : (
          <>
            <p className="text-sm">
              Checked {ago(c.check.at, now)}: {c.check.pass ? `no rule failed (${NOT_A_RATING}).` : 'ruled out.'}
            </p>
            <table className="w-full text-sm">
              <thead className="text-left text-xs text-muted">
                <tr>
                  <th className="py-1 pr-3 font-normal">Rule</th>
                  <th className="py-1 pr-3 font-normal">What it read</th>
                  <th className="py-1 font-normal">Result</th>
                </tr>
              </thead>
              <tbody>
                {c.check.rules.map((r, i) => (
                  <tr key={i} className="border-t border-line/60 align-top" data-pass={r.pass}>
                    <td className="py-1 pr-3">{r.label}</td>
                    <td className="num py-1 pr-3 text-muted">{r.read ?? 'not known'}</td>
                    <td className="py-1">{r.pass ? <span>✓ {RULE_OK}</span> : <span style={{ color: RULED_OUT }}>✗ {r.why}</span>}</td>
                  </tr>
                ))}
              </tbody>
            </table>
          </>
        )}
      </Section>

      {c.research.length > 0 && (
        <Section title="Research about it">
          <ul className="flex flex-col gap-1 text-sm">
            {c.research.map((r) => (
              <li key={r.round}>
                <Link onClick={() => onOpen({ kind: 'memo', round: r.round })}>
                  Round {r.round}: {r.title}
                </Link>{' '}
                <span className="text-muted">({r.state === 'running' ? 'under way' : r.state === 'done' ? 'done' : 'stopped'})</span>
              </li>
            ))}
          </ul>
        </Section>
      )}

      <Section title="System 1 on it (paper)">
        {c.system1.length === 0 ? (
          <p className="text-sm text-muted">No paper decisions on it shown yet.</p>
        ) : (
          <ul className="flex flex-col gap-1 text-sm">
            {c.system1.map((e) => (
              <li key={e.id}>
                <span className="text-muted">{ago(e.at, now)}:</span> {e.text}
              </li>
            ))}
          </ul>
        )}
        <p className="text-xs text-muted">Paper only, never real trades; shown {c.delay_min} minutes late.</p>
      </Section>
      <Attribution sources={c.live ? ['solana', 'coingecko'] : ['coingecko']} />
    </>
  )
}

// ---- a round's research ----

function MemoModal({ round, live, onClose, now }: { round: number; live: Research | null; onClose: () => void; now: number }) {
  const running = live?.state === 'running'
  const load = useJson<Round>(`/api/community/rounds/${round}`, running ? 15_000 : 0)
  const r = load.data
  const title = r?.winner?.title ?? r?.research?.item?.title ?? live?.title ?? `Round ${round}`
  const picked = pickedWords({ picked_by: live?.picked_by ?? (r ? pickedOfRound(r) : undefined) })
  const memos = r?.research?.memos ?? []
  return (
    <Modal open wide title={tidyNumbers(title)} onClose={onClose}>
      <div data-testid="memo-reader" className="flex flex-col gap-4">
        <div className="flex flex-col gap-1 text-sm">
          <p className="text-muted">
            Round {round}
            {running && live ? ` · researching for ${ago(live.started_at, now).replace(' ago', '').replace('just now', 'a moment')}${live.steps ? ` · ${live.steps} ${live.steps === 1 ? 'step' : 'steps'} so far` : ''}` : r ? ` · ${r.state === 'done' ? 'done' : r.state === 'researching' ? 'under way' : r.state.replace('_', ' ')}` : ''}
          </p>
          {picked && <p>{picked}</p>}
        </div>
        {running && live?.text && (
          <Section title="The write-up so far">
            <p className="text-sm leading-relaxed">{tidyNumbers(live.text)}</p>
          </Section>
        )}
        {!r ? (
          <Waiting load={load} what="this round" gone="The brain has no record of this round." />
        ) : memos.length === 0 ? (
          <p className="text-sm text-muted">{running ? 'No memo yet: the brain writes one as it finishes.' : 'This round left no memo.'}</p>
        ) : (
          memos.map((m) => (
            <article key={m.id} className="flex flex-col gap-2 rounded-[3px] bg-surface p-3" data-memo={m.id}>
              <h3 className="font-medium">{tidyNumbers(m.title)}</h3>
              <p className="text-xs text-muted">{m.grounded ? 'Grounded: every number in it was checked against stored data.' : 'Not fully grounded: some numbers in it couldn’t be checked against stored data.'}</p>
              {memoParagraphs(m.body).map((sec, j) => (
                <div key={j} className="flex flex-col gap-1.5 text-sm leading-relaxed">
                  {sec.heading && <h4 className="font-medium">{sec.heading}</h4>}
                  {sec.paragraphs.map((p, k) => (
                    <p key={k}>{tidyNumbers(p)}</p>
                  ))}
                </div>
              ))}
              <a href={`#/memo/${m.id}`} className="self-start text-sm">
                The full memo, with its sources
              </a>
            </article>
          ))
        )}
        <p className="text-xs text-muted">Research, not advice.</p>
      </div>
      <Footer onClose={onClose}>
        <a href={tabHref('results')}>Every round on the Holders page</a>
      </Footer>
    </Modal>
  )
}

// ---- today ----

const TODAY_TABS: { id: TodayTab; label: string }[] = [
  { id: 'graduated', label: 'Graduated' },
  { id: 'found', label: 'Found' },
  { id: 'checked', label: 'Checked' },
  { id: 'passed', label: NONE_FAILED_LABEL },
  { id: 'failed', label: 'Ruled out' },
]

function TodayModal({ tab: first, onOpen, onClose }: { tab: TodayTab; onOpen: (o: Open) => void; onClose: () => void }) {
  const [tab, setTab] = useState<TodayTab>(first)
  const load = useJson<Today>('/api/community/mind/today', 30_000)
  const t = load.data
  const lists = t && {
    graduated: (t.graduated ?? []).map((x) => ({ ...x, pass: undefined as boolean | undefined, why: null as string | null })),
    found: t.found.map((x) => ({ ...x, pass: undefined as boolean | undefined, why: null as string | null })),
    checked: t.checks,
    passed: t.checks.filter((x) => x.pass),
    failed: t.checks.filter((x) => !x.pass),
  }
  const rows = lists?.[tab] ?? []
  return (
    <Modal open wide title={t ? `Today, since ${clockWords(t.since)}` : 'Today'} onClose={onClose}>
      <div data-testid="today-list" className="flex flex-col gap-3">
        <div role="tablist" aria-label="Today’s lists" className="flex flex-wrap gap-1 text-sm">
          {TODAY_TABS.map((x) => (
            <button
              key={x.id}
              type="button"
              role="tab"
              aria-selected={tab === x.id}
              onClick={() => setTab(x.id)}
              className={`rounded-[3px] px-2.5 py-1 ${tab === x.id ? 'bg-surface font-medium text-ink' : 'text-muted hover:text-ink'}`}
            >
              {x.label}
              {lists && <span className="num ml-1.5 text-muted">{num(lists[x.id].length)}</span>}
            </button>
          ))}
        </div>
        {!t ? (
          <Waiting load={load} what="today’s lists" gone="The Brain Cam isn’t switched on for this brain." />
        ) : (
          <div role="tabpanel" className="flex flex-col gap-3">
            {tab === 'failed' && t.reasons.length > 0 && (
              <Section title="Why">
                <ReasonBars reasons={t.reasons} />
              </Section>
            )}
            {rows.length === 0 ? (
              <p data-state="empty" className="text-sm text-muted">
                {tab === 'graduated' ? 'No coin has graduated to PumpSwap yet today.' : tab === 'found' ? 'No new coins yet today.' : tab === 'passed' ? 'No coin without a failed rule yet today.' : tab === 'failed' ? 'No coin ruled out yet today.' : 'No checks yet today.'}
              </p>
            ) : (
              <ul className="flex max-h-[50vh] flex-col divide-y divide-line overflow-y-auto text-sm">
                {rows.map((x, i) => (
                  <li key={`${x.pool}${x.at}${i}`} className="flex gap-3 py-1.5">
                    <span className="num w-16 shrink-0 text-muted">{clockWords(x.at)}</span>
                    <span className="min-w-0">
                      <Link onClick={() => onOpen({ kind: 'coin', pool: x.pool })}>{coinName(x.symbol, x.pool)}</Link>
                      {x.pass === true && <span className="text-muted">: no rule failed ({NOT_A_RATING})</span>}
                      {x.pass === false && <span className="text-muted">: {x.why ?? 'ruled out'}</span>}
                      <Tags tags={x.tags} className="ml-2" />
                    </span>
                  </li>
                ))}
              </ul>
            )}
            {rows.length >= t.limit && <p className="text-xs text-muted">Showing the latest {num(t.limit)}.</p>}
            <p className="text-xs text-muted">The brain’s day starts at 00:00 UTC ({clockWords(t.since)} your time).</p>
          </div>
        )}
      </div>
      <Footer onClose={onClose} />
    </Modal>
  )
}

/** Why coins were ruled out, as bars (the most first). `dark` for the HUD. */
export function ReasonBars({ reasons, dark = false, max = 6, size }: { reasons: Reason[]; dark?: boolean; max?: number; size?: (px: number, min?: number) => string }) {
  const top = Math.max(1, ...reasons.map((r) => r.n))
  const fs = size ? { fontSize: size(15) } : undefined
  return (
    <ul className="flex flex-col gap-1.5" aria-label="Why coins were ruled out">
      {reasons.slice(0, max).map((r) => (
        <li key={`${r.rule}:${r.words}`} className="flex flex-col gap-0.5" style={fs}>
          <span className="flex justify-between gap-3">
            <span className={dark ? '' : 'text-sm'}>{r.words}</span>
            <span className={`num tabular-nums ${dark ? '' : 'text-sm text-muted'}`} style={dark ? { color: 'rgba(255,255,255,0.6)' } : undefined}>
              {num(r.n)}
            </span>
          </span>
          <span className={`relative block h-1 overflow-hidden rounded-full ${dark ? 'bg-white/10' : 'bg-line'}`}>
            <span className="absolute inset-y-0 left-0 rounded-full" style={{ width: `${(r.n / top) * 100}%`, background: RULED_OUT }} />
          </span>
        </li>
      ))}
    </ul>
  )
}

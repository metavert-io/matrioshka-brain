import { useEffect, useMemo, useState, type ReactNode } from 'react'
import { exec, v1, type EngineExec, type Execution as Exec, type Outcome, type Percentiles, type PolicyRow } from '../api'
import { Attribution, Badge, BasisTag, Meter, Notice, PageHeader, StatTile, type Health } from '../components/ui'
import { cantLoad } from '../states'
import { ago, clock, int, micros, nanos, num, pct, usd, when } from '../format'
import { usePoll } from '../hooks'
import { ProofLink } from '../components/ProofLink'

const LAMPORTS = 1e9
const sigFmt = new Intl.NumberFormat('en-US', { maximumSignificantDigits: 4 })
const solFmt = new Intl.NumberFormat('en-US', { minimumFractionDigits: 4, maximumFractionDigits: 4 })

/** SOL amounts, signed where it matters: +0.0466 SOL. */
const sol = (v: number, signed = false) => `${signed && v > 0 ? '+' : ''}${solFmt.format(v)} SOL`
/** Prices in SOL per token run to 1e-9: four significant digits. */
const px = (v: number | null | undefined) => (v == null || !isFinite(v) || v === 0 ? '–' : `${sigFmt.format(v)} SOL`)
const usToDate = (us: number) => new Date(us / 1000)

const REASONS: Record<string, string> = {
  entry: 'Entry',
  take_profit: 'Take profit',
  stop_loss: 'Stop loss',
  max_hold: 'Time limit',
  rule: 'Exit rule',
  kill: 'Kill switch',
  expired: 'Policy expired',
  removed: 'Policy removed',
  suspended: 'Policy suspended',
  written_off: 'Written off',
}

const CHECKS: Record<string, string> = {
  kill_switch: 'Kill switch on',
  fee_unknown: 'Fee rates not known yet',
  stale: 'Reading too old for the budget',
  ref_gap: 'Pool vs CoinGecko price gap',
  reserve_drop: 'Pool draining',
  invalidation: 'Invalidation rule',
  min_liquidity: 'Pool too shallow',
  max_positions: 'Policy position limit',
  max_notional: 'Policy exposure limit',
  turnover: 'Entries per hour limit',
  daily_loss: 'Policy daily loss limit',
  slippage: 'Slippage limit',
  global_positions: 'Engine position limit',
  global_exposure: 'Engine exposure limit',
  global_daily_loss: 'Engine daily loss limit',
  journal_full: 'Journal full',
}

const STATES: Record<string, Health> = { active: 'good', pending: 'warning', suspended: 'serious', expired: 'critical', removed: 'critical' }

type Pools = Map<number, { name: string; address: string }>

function usePools(): Pools {
  const u = usePoll(v1.universe, 60_000)
  return useMemo(() => {
    const m: Pools = new Map()
    for (const p of u.data?.pools ?? []) m.set(p.instrument_id, { name: p.name ?? p.address.slice(0, 6), address: p.address })
    return m
  }, [u.data])
}

function Pool({ id, pools }: { id: number | null | undefined; pools: Pools }) {
  if (id == null) return <span className="text-muted">–</span>
  const p = pools.get(id)
  if (!p) return <span className="num font-mono text-xs">#{id}</span>
  return (
    <a href={`#/pool/${p.address}`} className="whitespace-nowrap">
      {p.name}
    </a>
  )
}

/** Paper trading, live: what the engine decided, why it refused, how fast. */
export function Execution() {
  const ex = usePoll(exec.execution, 2000)
  const pol = usePoll(exec.policies, 5000)
  const pools = usePools()
  const e = ex.data
  return (
    <>
      <PageHeader title="Execution" note="Paper trading: decisions are real, fills are simulated against live pool reserves. No orders reach the chain.">
        <BasisTag basis="paper" />
        {e && <Badge health={e.engine_connected ? 'good' : 'critical'} label={e.engine_connected ? 'Engine connected' : 'Engine not connected'} />}
        {e?.engine?.kill_engaged && <Badge health="critical" label="Kill switch on" />}
      </PageHeader>

      {!e ? (
        ex.error ? (
          <section className="rounded-[4px] border border-line bg-card px-5 py-2">
            <Notice state="error">{cantLoad('paper trading', ex.error)}</Notice>
          </section>
        ) : (
          <div data-state="loading" aria-label="Loading" className="h-28 rounded-[4px] bg-surface" />
        )
      ) : (
        <>
          <Summary e={e} />
          <div className="grid gap-6 lg:grid-cols-5">
            <Latency engine={e.engine} className="lg:col-span-3" />
            <Feed engine={e.engine} className="lg:col-span-2" />
          </div>
          <Policies rows={pol.data?.policies ?? null} error={pol.error} />
          <div className="grid gap-6 lg:grid-cols-5">
            <Positions e={e} pools={pools} className="lg:col-span-3" />
            <Refusals rows={e.refusals_24h} className="lg:col-span-2" />
          </div>
          <Fills e={e} pools={pools} />
          <Closed e={e} pools={pools} />
          <div className="grid gap-6 lg:grid-cols-5">
            <JournalTail e={e} pools={pools} className="lg:col-span-3" />
            <Kill engaged={e.engine?.kill_engaged ?? false} className="lg:col-span-2" />
          </div>
        </>
      )}
    </>
  )
}

function Card({ title, note, children, className = '', sources }: { title: string; note?: ReactNode; children: ReactNode; className?: string; sources?: ('brain' | 'solana' | 'coingecko')[] }) {
  return (
    <section aria-label={title} className={`flex min-w-0 flex-col gap-3 rounded-[4px] border border-line bg-card p-5 ${className}`}>
      <div>
        <h2 className="text-base font-medium">{title}</h2>
        {note && <p className="text-sm text-muted">{note}</p>}
      </div>
      {children}
      {sources && <Attribution sources={sources} />}
    </section>
  )
}

function Summary({ e }: { e: Exec }) {
  const p = e.pnl
  const rate = (w: number, n: number) => (n ? `${Math.round((w / n) * 100)}% won` : 'no trades yet')
  return (
    <section aria-label="Paper results" className="grid gap-4 sm:grid-cols-2 lg:grid-cols-5">
      <StatTile label="P&L today, paper" value={sol(p.today_sol, true)} note={`${int(p.trades_today)} trades · ${rate(p.wins_today, p.trades_today)} · UTC day`} />
      <StatTile label="P&L all time, paper" value={sol(p.all_sol, true)} note={`${int(p.trades_all)} trades · ${rate(p.wins_all, p.trades_all)}`} />
      <StatTile label="Open positions" value={int(e.positions.length)} note={e.engine ? `${int(e.engine.policies_active)} policies active` : 'Engine not connected'} />
      <StatTile
        label="Decision p99"
        value={e.engine?.decide_ns.count ? nanos(e.engine.decide_ns.p99) : '–'}
        note="On the decision thread · target under 50 µs"
      />
      <StatTile
        label="Journal"
        value={e.engine ? `#${int(e.engine.journal_seq)}` : '–'}
        note={e.engine ? `durable through #${int(e.engine.journal_durable_seq)}` : 'Every decision written before it leaves'}
      />
    </section>
  )
}

type Stage = { label: string; about: string; p: Percentiles | undefined; fmt: (v: number) => string; target?: number }

function Latency({ engine, className }: { engine: EngineExec | null; className: string }) {
  const stages: Stage[] = [
    { label: 'Chain → receipt', about: 'Slot first seen produced to the account update arriving', p: engine?.chain_to_receipt_us, fmt: micros },
    { label: 'Receipt → decision', about: 'Update received to the decision made, across the feed ring', p: engine?.receipt_to_decision_us, fmt: micros, target: 1000 },
    { label: 'Hand-off', about: 'Feed ring to the decision thread starting, waking it if it was parked', p: engine?.wake_us, fmt: micros },
    { label: 'Decision', about: 'Features, every check and condition, once the thread has started', p: engine?.decide_ns, fmt: nanos, target: 50_000 },
    { label: 'Brain events → engine', about: 'Streamed events from the brain, over the socket', p: engine?.latency_stream_us, fmt: micros },
  ]
  return (
    <Card
      title="Latency by stage"
      note={`The last minute, on the engine's clock. Targets apply to p99.${
        engine?.warm ? (engine.warm.on ? ` Warm-keeping on: ${int(engine.warm.runs)} dry runs this minute.` : ' Warm-keeping off.') : ''
      }`}
      className={className}
      sources={['brain', 'solana']}
    >
      <div className="scroll-x overflow-x-auto">
        <table className="w-full min-w-[38rem] text-sm">
          <thead className="text-left text-xs text-muted">
            <tr>
              <th className="py-1.5 pr-3 font-medium">Stage</th>
              <th className="py-1.5 pr-3 text-right font-medium">p50</th>
              <th className="py-1.5 pr-3 text-right font-medium">p99</th>
              <th className="py-1.5 pr-3 text-right font-medium">p99.9</th>
              <th className="py-1.5 pr-3 text-right font-medium">Max</th>
              <th className="py-1.5 pr-3 text-right font-medium">Samples</th>
              <th className="py-1.5 font-medium">Target</th>
            </tr>
          </thead>
          <tbody>
            {stages.map((s) => {
              const has = s.p && s.p.count > 0
              return (
                <tr key={s.label} className="border-t border-line align-top">
                  <td className="min-w-[11rem] py-2 pr-3">
                    <div>{s.label}</div>
                    <div className="text-xs text-muted">{s.about}</div>
                  </td>
                  {(['p50', 'p99', 'p999', 'max'] as const).map((k) => (
                    <td key={k} className="num whitespace-nowrap py-2 pr-3 text-right font-mono text-xs leading-5">
                      {has ? s.fmt(s.p![k]) : '–'}
                    </td>
                  ))}
                  <td className="num py-2 pr-3 text-right font-mono text-xs leading-5">{has ? int(s.p!.count) : '0'}</td>
                  <td className="whitespace-nowrap py-2">
                    {s.target == null ? (
                      <span className="text-xs text-muted">–</span>
                    ) : !has ? (
                      <span className="text-xs text-muted">no samples</span>
                    ) : (
                      <Badge health={s.p!.p99 < s.target ? 'good' : 'critical'} label={`< ${s.fmt(s.target)}`} />
                    )}
                  </td>
                </tr>
              )
            })}
          </tbody>
        </table>
      </div>
    </Card>
  )
}

function Feed({ engine, className }: { engine: EngineExec | null; className: string }) {
  const f = engine?.feed
  const health: Health = !f ? 'critical' : f.state === 'up' ? 'good' : f.state === 'budget' ? 'warning' : f.state === 'off' ? 'serious' : 'critical'
  return (
    <Card title="The engine's Solana feed" note="Vault accounts of hot pools, at processed commitment, straight into the decision thread." className={className} sources={['solana']}>
      {!f ? (
        <Notice state="empty">No telemetry: the engine is not connected. The feed's figures appear once it connects to the brain.</Notice>
      ) : (
        <>
          <div className="flex flex-wrap items-center justify-between gap-3">
            <Badge health={health} label={f.state === 'up' ? 'Up' : f.state === 'budget' ? 'Paused for the daily budget' : f.state[0]?.toUpperCase() + f.state.slice(1)} />
            <span className="num font-mono text-xs text-muted">
              {int(f.accounts)} accounts · {int(f.events)} updates
            </span>
          </div>
          {f.detail && <p className="text-sm text-muted">{f.detail}</p>}
          <div className="flex flex-col gap-2">
            <div className="flex items-baseline justify-between gap-3">
              <span className="text-sm text-muted">Helius credits today</span>
              <span className="num font-mono text-sm">
                {num(f.credits_today)} of {num(f.daily_credits)}
              </span>
            </div>
            <Meter value={f.credits_today} max={Math.max(1, f.daily_credits)} label="The engine feed's Helius credits today" />
            <span className="text-xs text-muted">
              {f.paused_until ? `Paused until ${when(usToDate(f.paused_until))}; open positions keep their exits.` : 'Pauses at the budget until 00:00 UTC.'}
              {' '}
              {int(f.forwarded)} forwarded to the brain to record{f.forward_dropped ? `, ${int(f.forward_dropped)} dropped` : ''}.
            </span>
          </div>
        </>
      )}
    </Card>
  )
}

function Policies({ rows, error }: { rows: PolicyRow[] | null; error: string | null }) {
  return (
    <Card title="Policies" note="What the engine is allowed to trade, and in what state. Suspended policies still exit their positions.">
      {!rows ? (
        error ? (
          <Notice state="error">{cantLoad('the policies', error)}</Notice>
        ) : (
          <div data-state="loading" aria-label="Loading" className="h-16 rounded-[4px] bg-surface" />
        )
      ) : rows.length === 0 ? (
        <Notice state="empty">
          No policies loaded, so the engine makes no decisions. The owner loads one with <code className="font-mono text-xs">mb policy load policies/momentum.toml</code>; an agent
          proposes one over MCP.
        </Notice>
      ) : (
        <div className="scroll-x overflow-x-auto">
          <table className="w-full min-w-[36rem] text-sm">
            <thead className="text-left text-xs text-muted">
              <tr>
                <th className="py-1.5 pr-3 font-medium">Policy</th>
                <th className="py-1.5 pr-3 font-medium">In the engine</th>
                <th className="py-1.5 pr-3 text-right font-medium">Open</th>
                <th className="whitespace-nowrap py-1.5 pr-3 text-right font-medium">Entries, last hour</th>
                <th className="whitespace-nowrap py-1.5 pr-3 text-right font-medium">P&L today</th>
                <th className="hidden py-1.5 font-medium lg:table-cell">Enters when</th>
              </tr>
            </thead>
            <tbody>
              {rows.map((r) => {
                const st = r.engine?.state ?? 'not loaded'
                return (
                  <tr key={r.name} className="border-t border-line align-top">
                    <td className="py-2 pr-3">
                      <div className="font-medium">
                        {r.name} <span className="font-normal text-muted">v{r.version}</span>
                        {/^[0-9a-f]{64}$/i.test(r.hash) && (
                          <>
                            {' '}
                            <ProofLink record={`policy:${r.hash.toLowerCase()}`} className="font-normal" />
                          </>
                        )}
                      </div>
                      <div className="text-xs text-muted">{r.policy.description || '–'}</div>
                    </td>
                    <td className="py-2 pr-3">
                      <Badge health={STATES[st] ?? 'serious'} label={st[0].toUpperCase() + st.slice(1)} />
                      {r.engine?.reason && <div className="text-xs text-muted">{r.engine.reason}</div>}
                    </td>
                    <td className="num py-2 pr-3 text-right font-mono text-xs leading-5">{r.engine ? int(r.engine.open_positions) : '–'}</td>
                    <td className="num py-2 pr-3 text-right font-mono text-xs leading-5">{r.engine ? int(r.engine.entries_last_hour) : '–'}</td>
                    <td className="num whitespace-nowrap py-2 pr-3 text-right font-mono text-xs leading-5">{r.engine ? sol(r.engine.realized_pnl_today_sol, true) : '–'}</td>
                    <td className="hidden max-w-[28rem] py-2 font-mono text-xs leading-5 text-muted lg:table-cell">{r.policy.entry?.replace(/\s+/g, ' ').trim() ?? '–'}</td>
                  </tr>
                )
              })}
            </tbody>
          </table>
        </div>
      )}
    </Card>
  )
}

/** Wall-clock µs, refreshed every `ms`. */
function useNowUs(ms: number) {
  const [now, setNow] = useState(() => Date.now() * 1000)
  useEffect(() => {
    const id = setInterval(() => setNow(Date.now() * 1000), ms)
    return () => clearInterval(id)
  }, [ms])
  return now
}

function Positions({ e, pools, className }: { e: Exec; pools: Pools; className: string }) {
  const now = useNowUs(2000)
  return (
    <Card title="Open positions" note="Marked against the pool's live reserves by the engine; exits follow each policy's rules." className={className} sources={['solana', 'coingecko']}>
      {e.positions.length === 0 ? (
        <Notice state="empty">No open positions. One opens when a loaded policy's entry rule fires and every check passes.</Notice>
      ) : (
        <div className="scroll-x overflow-x-auto">
          <table className="w-full text-sm">
            <thead className="text-left text-xs text-muted">
              <tr>
                <th className="py-1.5 pr-3 font-medium">Pool</th>
                <th className="py-1.5 pr-3 font-medium">Policy</th>
                <th className="py-1.5 pr-3 text-right font-medium">Size</th>
                <th className="py-1.5 pr-3 text-right font-medium">Entry price</th>
                <th className="py-1.5 text-right font-medium">Held</th>
              </tr>
            </thead>
            <tbody>
              {e.positions.map(({ intent: i, fill: f }) => (
                <tr key={i.position} className="border-t border-line">
                  <td className="py-2 pr-3">
                    <Pool id={i.instrument} pools={pools} />
                  </td>
                  <td className="py-2 pr-3">{i.policy}</td>
                  <td className="num whitespace-nowrap py-2 pr-3 text-right font-mono text-xs">{sol(i.amount_in / LAMPORTS)}</td>
                  <td className="num whitespace-nowrap py-2 pr-3 text-right font-mono text-xs">{px(f.price)}</td>
                  <td className="num whitespace-nowrap py-2 text-right font-mono text-xs">{ago((now - f.filled_at) / 1e6).replace(' ago', '')}</td>
                </tr>
              ))}
            </tbody>
          </table>
        </div>
      )}
    </Card>
  )
}

function Refusals({ rows, className }: { rows: Exec['refusals_24h']; className: string }) {
  const max = Math.max(1, ...rows.map((r) => r.count))
  return (
    <Card title="Refusals, last 24 hours" note="Entries a check stopped, by check. Each one is in the journal with its reason." className={className}>
      {rows.length === 0 ? (
        <Notice state="empty">Nothing refused in the last 24 hours.</Notice>
      ) : (
        <ul className="flex flex-col gap-2.5">
          {rows.map((r) => (
            <li key={r.check} className="flex flex-col gap-1">
              <div className="flex items-baseline justify-between gap-3 text-sm">
                <span>{CHECKS[r.check] ?? r.check}</span>
                <span className="num font-mono text-xs">{int(r.count)}</span>
              </div>
              <div className="h-2 rounded-full" style={{ background: 'var(--c-track)' }}>
                <div className="h-2 rounded-full" style={{ width: `${(r.count / max) * 100}%`, background: 'var(--c-s1)' }} />
              </div>
            </li>
          ))}
        </ul>
      )}
    </Card>
  )
}

function Fills({ e, pools }: { e: Exec; pools: Pools }) {
  return (
    <Card
      title="Fills"
      note="Each fill is priced on the pool's reserves a simulated delay after the decision; slippage is against the price the decision expected (positive is worse)."
      sources={['solana', 'coingecko']}
    >
      {e.fills.length === 0 ? (
        <Notice state="empty">No fills yet. Each entry and exit the engine decides shows here with its simulated fill.</Notice>
      ) : (
        <div className="max-h-[26rem] overflow-auto">
          <table className="w-full min-w-[46rem] text-sm">
            <thead className="sticky top-0 bg-card text-left text-xs text-muted">
              <tr>
                <th className="py-1.5 pr-3 font-medium">Time</th>
                <th className="py-1.5 pr-3 font-medium">Pool</th>
                <th className="py-1.5 pr-3 font-medium">Side</th>
                <th className="py-1.5 pr-3 font-medium">Why</th>
                <th className="py-1.5 pr-3 text-right font-medium">Expected</th>
                <th className="py-1.5 pr-3 text-right font-medium">Filled</th>
                <th className="py-1.5 pr-3 text-right font-medium">Slippage</th>
                <th className="py-1.5 pr-3 text-right font-medium">Delay</th>
                <th className="py-1.5 pr-3 font-medium">Result</th>
                <th className="py-1.5 font-medium">
                  <span className="sr-only">Proof</span>
                </th>
              </tr>
            </thead>
            <tbody>
              {e.fills.map((x) => {
                const f = x.record
                const i = x.intent
                return (
                  <tr key={x.seq} className="border-t border-line">
                    <td className="num whitespace-nowrap py-1.5 pr-3 font-mono text-xs">{clock(usToDate(f.filled_at))}</td>
                    <td className="py-1.5 pr-3">
                      <Pool id={x.instrument} pools={pools} />
                    </td>
                    <td className="py-1.5 pr-3">{i ? (i.side === 'buy' ? 'Buy' : 'Sell') : '–'}</td>
                    <td className="whitespace-nowrap py-1.5 pr-3 text-muted">{i ? (REASONS[i.reason] ?? i.reason) : '–'}</td>
                    <td className="num whitespace-nowrap py-1.5 pr-3 text-right font-mono text-xs">{px(f.expected_price)}</td>
                    <td className="num whitespace-nowrap py-1.5 pr-3 text-right font-mono text-xs">{f.ok ? px(f.price) : '–'}</td>
                    <td className="num whitespace-nowrap py-1.5 pr-3 text-right font-mono text-xs">{f.slippage_bps == null ? '–' : `${f.slippage_bps.toFixed(1)} bps`}</td>
                    <td className="num whitespace-nowrap py-1.5 pr-3 text-right font-mono text-xs">{micros(f.latency_us)}</td>
                    <td className="whitespace-nowrap py-1.5 pr-3">
                      {f.ok ? <Badge health="good" label="Filled" /> : <Badge health="critical" label={f.failure.replace(/_/g, ' ')} />}
                    </td>
                    <td className="py-0">
                      <ProofLink record={`journal:${x.seq}`} />
                    </td>
                  </tr>
                )
              })}
            </tbody>
          </table>
        </div>
      )}
    </Card>
  )
}

function Closed({ e, pools }: { e: Exec; pools: Pools }) {
  return (
    <Card
      title="Closed trades"
      note="Paper P&L in SOL, after pool fees and network costs (base fee, priority fee, tip). Trades recorded before network costs were charged are marked."
      sources={['solana', 'coingecko']}
    >
      {e.outcomes.length === 0 ? (
        <Notice state="empty">No closed trades yet. A position shows here once its exit fills.</Notice>
      ) : (
        <div className="max-h-[22rem] overflow-auto">
          <table className="w-full min-w-[48rem] text-sm">
            <thead className="sticky top-0 bg-card text-left text-xs text-muted">
              <tr>
                <th className="py-1.5 pr-3 font-medium">Closed</th>
                <th className="py-1.5 pr-3 font-medium">Pool</th>
                <th className="py-1.5 pr-3 font-medium">Policy</th>
                <th className="py-1.5 pr-3 font-medium">Exit</th>
                <th className="py-1.5 pr-3 text-right font-medium">Held</th>
                <th className="py-1.5 pr-3 text-right font-medium">In</th>
                <th className="py-1.5 pr-3 text-right font-medium">Out</th>
                <th className="py-1.5 pr-3 text-right font-medium">Network</th>
                <th className="py-1.5 pr-3 text-right font-medium">P&L</th>
                <th className="py-1.5 font-medium">
                  <span className="sr-only">Proof</span>
                </th>
              </tr>
            </thead>
            <tbody>
              {e.outcomes.map((x) => {
                const o = x.record
                return (
                  <tr key={x.seq} className="border-t border-line">
                    <td className="num whitespace-nowrap py-1.5 pr-3 font-mono text-xs">{when(usToDate(o.closed_at))}</td>
                    <td className="py-1.5 pr-3">
                      <Pool id={o.instrument} pools={pools} />
                      {o.exit_instrument != null && o.exit_instrument !== o.instrument && (
                        <span className="text-muted" title="Sold in another pool of the same token">
                          {' → '}
                          <Pool id={o.exit_instrument} pools={pools} />
                        </span>
                      )}
                    </td>
                    <td className="py-1.5 pr-3">{o.policy}</td>
                    <td className="whitespace-nowrap py-1.5 pr-3 text-muted">{REASONS[o.exit_reason] ?? o.exit_reason}</td>
                    <td className="num whitespace-nowrap py-1.5 pr-3 text-right font-mono text-xs">{ago((o.closed_at - o.opened_at) / 1e6).replace(' ago', '')}</td>
                    <td className="num whitespace-nowrap py-1.5 pr-3 text-right font-mono text-xs">{sol(o.quote_in / LAMPORTS)}</td>
                    <td className="num whitespace-nowrap py-1.5 pr-3 text-right font-mono text-xs">{sol(o.quote_out / LAMPORTS)}</td>
                    <td className="num whitespace-nowrap py-1.5 pr-3 text-right font-mono text-xs text-muted">
                      {o.network_quote == null ? '—' : sol(o.network_quote / LAMPORTS)}
                    </td>
                    <td className="num whitespace-nowrap py-1.5 pr-3 text-right font-mono text-xs">
                      <PnL o={o} />
                    </td>
                    <td className="py-0">
                      <ProofLink record={`journal:${x.seq}`} />
                    </td>
                  </tr>
                )
              })}
            </tbody>
          </table>
        </div>
      )}
    </Card>
  )
}

function summary(k: string, r: Record<string, unknown>): string {
  const s = (x: unknown) => (typeof x === 'string' ? x : '')
  switch (k) {
    case 'intent':
      return `${r.side === 'buy' ? 'Buy' : 'Sell'} · ${REASONS[s(r.reason)] ?? s(r.reason)} · expects ${px(r.expected_price as number)}`
    case 'fill':
      return r.ok ? `Filled at ${px(r.price as number)} · ${(r.slippage_bps as number)?.toFixed?.(1) ?? '–'} bps` : `Failed: ${s(r.failure).replace(/_/g, ' ')}`
    case 'outcome':
      return `Closed (${REASONS[s(r.exit_reason)] ?? s(r.exit_reason)}) · ${sol((r.pnl_quote as number) / LAMPORTS, true)}`
    case 'refusal':
      return `${CHECKS[s(r.check)] ?? s(r.check)}: ${s(r.detail)}`
    case 'policy_state':
      return `${s(r.state)}${r.reason ? `: ${s(r.reason)}` : ''}`
    case 'kill':
      return `Kill switch ${r.engaged ? 'on' : 'off'}${r.flatten ? ', flattening' : ''} (by ${s(r.by)})`
    default:
      return k
  }
}

const KIND_NAMES: Record<string, string> = {
  intent: 'Intent',
  fill: 'Fill',
  outcome: 'Outcome',
  refusal: 'Refusal',
  policy_state: 'Policy',
  kill: 'Kill switch',
}

function JournalTail({ e, pools, className }: { e: Exec; pools: Pools; className: string }) {
  return (
    <Card title="Journal" note="The engine's append-only record, newest first. Written and made durable before anything leaves the engine." className={className}>
      {e.journal.length === 0 ? (
        <Notice state="empty">Nothing journaled yet. The engine writes every decision, fill and refusal here before acting on it.</Notice>
      ) : (
        <div className="max-h-[24rem] overflow-auto">
          <table className="w-full min-w-[36rem] text-sm">
            <thead className="sticky top-0 bg-card text-left text-xs text-muted">
              <tr>
                <th className="py-1.5 pr-3 text-right font-medium">#</th>
                <th className="py-1.5 pr-3 font-medium">Time</th>
                <th className="py-1.5 pr-3 font-medium">Record</th>
                <th className="py-1.5 pr-3 font-medium">Pool</th>
                <th className="py-1.5 pr-3 font-medium">What</th>
                <th className="py-1.5 font-medium">
                  <span className="sr-only">Proof</span>
                </th>
              </tr>
            </thead>
            <tbody>
              {e.journal.map((j) => (
                <tr key={j.seq} className="border-t border-line align-top">
                  <td className="num py-1.5 pr-3 text-right font-mono text-xs">{j.seq}</td>
                  <td className="num whitespace-nowrap py-1.5 pr-3 font-mono text-xs">{clock(new Date(j.at))}</td>
                  <td className="whitespace-nowrap py-1.5 pr-3">{KIND_NAMES[j.kind] ?? j.kind}</td>
                  <td className="py-1.5 pr-3">
                    <Pool id={j.instrument} pools={pools} />
                  </td>
                  <td className="min-w-[14rem] py-1.5 pr-3 text-muted">{summary(j.kind, j.record)}</td>
                  <td className="py-0">
                    <ProofLink record={`journal:${j.seq}`} />
                  </td>
                </tr>
              ))}
            </tbody>
          </table>
        </div>
      )}
    </Card>
  )
}

const TOKEN_KEY = 'mb.owner_token'

/** The kill switch: owner only, with the owner token kept for this tab. */
function Kill({ engaged, className }: { engaged: boolean; className: string }) {
  const [token, setToken] = useState(() => sessionStorage.getItem(TOKEN_KEY) ?? '')
  const [confirm, setConfirm] = useState<null | 'flatten'>(null)
  const [busy, setBusy] = useState(false)
  const [msg, setMsg] = useState<{ ok: boolean; text: string } | null>(null)
  const send = async (on: boolean, flatten: boolean) => {
    setBusy(true)
    setMsg(null)
    try {
      const r = await exec.kill(token, on, flatten)
      sessionStorage.setItem(TOKEN_KEY, token)
      setMsg({
        ok: true,
        text: `${on ? (flatten ? 'Kill switch on; closing every paper position.' : 'Kill switch on: no new entries.') : 'Kill switch off.'}${r.sent_to_engine ? '' : ' The engine is not connected; it gets this when it connects.'}`,
      })
    } catch (err) {
      setMsg({ ok: false, text: (err as Error).message })
    } finally {
      setBusy(false)
      setConfirm(null)
    }
  }
  const button = 'rounded-[3px] border px-3 py-1.5 text-sm transition-[transform,background-color] active:translate-y-px disabled:opacity-50'
  return (
    <Card
      title="Kill switch"
      note="Stops every new entry at once. Exits still run. Owner only; the engine also honours a KILL file beside its journal."
      className={className}
    >
      <Badge health={engaged ? 'critical' : 'good'} label={engaged ? 'On: no new entries' : 'Off: policies may enter'} />
      <label className="flex flex-col gap-1 text-sm">
        <span className="text-muted">Owner token</span>
        <input
          type="password"
          autoComplete="off"
          value={token}
          onChange={(ev) => setToken(ev.target.value)}
          className="rounded-[3px] border border-line bg-bg px-2.5 py-1.5 font-mono text-sm"
          placeholder="MB_OWNER_TOKEN"
        />
      </label>
      <div className="flex flex-wrap gap-2">
        {engaged ? (
          <button type="button" disabled={busy || !token} onClick={() => send(false, false)} className={`${button} border-line hover:bg-surface`}>
            Turn off
          </button>
        ) : (
          <button type="button" disabled={busy || !token} onClick={() => send(true, false)} className={`${button} border-line hover:bg-surface`}>
            Turn on
          </button>
        )}
        {confirm === 'flatten' ? (
          <>
            <button
              type="button"
              disabled={busy || !token}
              onClick={() => send(true, true)}
              className={`${button} border-transparent text-white`}
              style={{ background: 'var(--st-critical)' }}
            >
              Close every position now
            </button>
            <button type="button" onClick={() => setConfirm(null)} className={`${button} border-line hover:bg-surface`}>
              Cancel
            </button>
          </>
        ) : (
          <button type="button" disabled={busy || !token} onClick={() => setConfirm('flatten')} className={`${button} border-line hover:bg-surface`}>
            On, and flatten…
          </button>
        )}
      </div>
      {msg && (
        <p role="status" className="text-sm">
          <Badge health={msg.ok ? 'good' : 'critical'} label={msg.text} />
        </p>
      )}
    </Card>
  )
}

/** A closed trade's P&L: the currency it was judged in first, the other
 * beside it; USDC-mode trades went through a Jupiter hop (not modelled). */
function PnL({ o }: { o: Outcome }) {
  const close = o.sol_usd_close ?? null
  if (o.currency === 'usdc') {
    const u = (o.pnl_usdc ?? 0) / 1e6
    return (
      <>
        {`${u > 0 ? '+' : ''}${usd(u)}`} <span className="text-muted">({pct(o.pnl_pct)})</span>
        <div className="font-sans text-xs text-muted" title="USDC↔SOL through Jupiter: a quote, not modelled">
          {close ? `${sol(u / close, true)} · ` : ''}via Jupiter hop (not modelled)
        </div>
      </>
    )
  }
  const s = o.pnl_quote / LAMPORTS
  return (
    <>
      {sol(s, true)} <span className="text-muted">({pct(o.pnl_pct)})</span>
      {close ? <div className="font-sans text-xs text-muted">{`${s * close > 0 ? '+' : ''}${usd(s * close)}`}</div> : null}
      {o.network_quote == null && <div className="font-sans text-xs text-muted">before network costs</div>}
    </>
  )
}

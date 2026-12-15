import type { HonestReport } from '../api'
import { BASIS, both, compareRows, costRows, curve, delay, money, scenarioLines, share, sharpeTrack, solSize, usDate } from '../lab'
import { CurveChart } from './CurveChart'
import { Attribution, Badge, BasisTag, Panel, StatTile } from './ui'

const two = new Intl.NumberFormat('en-US', { minimumFractionDigits: 2, maximumFractionDigits: 3 })
const day = new Intl.DateTimeFormat('en-US', { month: 'short', day: 'numeric', timeZone: 'UTC' })

/** Both currencies, the accounting one first and the other under it. */
export function Pair({ v }: { v: [string, string] | null }) {
  if (!v) return <>–</>
  return (
    <>
      {v[0]}
      <span className="block text-xs font-normal text-muted">{v[1]}</span>
    </>
  )
}

/**
 * Honest results for one policy, tournament entrant or search candidate:
 * base beside stressed, the decay and capacity curves, break-even cost, the
 * variants tried against the deflated-Sharpe bar, the tail-loss scenario,
 * profit in SOL and USDC, every cost, and the universe-selection caveat.
 */
export function HonestResults({ report: r, title }: { report: HonestReport; title?: string }) {
  const cur = r.currency
  const basis = BASIS[r.basis].toLowerCase()
  const decay = curve(r.decay.points)
  const cap = curve(r.capacity.points)
  const d = r.variants.deflated
  const track = sharpeTrack(d)
  const t = r.tail
  const edgeFmt = (v: number) => money(v, cur, true)
  // The capacity curve's sizes are SOL per trade whatever the accounting currency.
  const sizeFmt = solSize
  const stresses = scenarioLines(r.stressed.scenario)
  const tableOf = (c: typeof decay, xLabel: string, fx: (v: number) => string) => ({
    columns: [xLabel, 'Edge per trade', 'Trades'],
    rows: c.x.map((x, i) => [fx(x), edgeFmt(c.y[i]), c.trades[i]]),
  })

  return (
    <section aria-label={title ?? `Results: ${r.subject.name}`} className="flex min-w-0 flex-col gap-4 rounded-[4px] border border-line bg-card p-5">
      <header className="flex flex-wrap items-start justify-between gap-3">
        <div className="min-w-0">
          <h3 className="text-base font-medium">
            {title ?? r.subject.name} <BasisTag basis={r.basis} />
          </h3>
          <p className="text-sm text-muted">
            Replayed from recorded data, <span data-k="window">{day.format(usDate(r.window.from))} to {day.format(usDate(r.window.to))}</span> (
            {r.window.days} days). Judged in {cur}; every figure is net of pool fees and network costs.
          </p>
        </div>
      </header>

      <div className="grid gap-3 sm:grid-cols-2 lg:grid-cols-4">
        <StatTile label={`Net P&L, base (${basis})`} value={<Pair v={both(r.base.pnl, cur)} />} note={`${r.base.summary.trades} trades · ${share(r.base.summary.win_rate)} won`} />
        <StatTile label={`Net P&L, stressed (${basis})`} value={<Pair v={both(r.stressed.pnl, cur)} />} note={`${r.stressed.summary.trades} trades · ${share(r.stressed.summary.win_rate)} won`} />
        <StatTile
          label="Break-even cost per round trip"
          value={money(r.stressed.summary.break_even_cost_per_round_trip, cur)}
          note={`Stressed; ${money(r.base.summary.break_even_cost_per_round_trip, cur)} at base. Extra cost per trade that would erase the profit.`}
        />
        <StatTile
          label="Variants tried"
          value={String(r.variants.tried)}
          note={r.variants.passes ? `Clears the deflated-Sharpe bar at ${share(r.variants.confidence)}` : `Below the deflated-Sharpe bar at ${share(r.variants.confidence)}`}
        />
      </div>

      <div className="grid gap-4 lg:grid-cols-5">
        <div className="flex min-w-0 flex-col gap-2 lg:col-span-3">
          <h4 className="text-sm font-medium">Base and stressed</h4>
          <div className="scroll-x overflow-x-auto">
            <table className="w-full text-sm">
              <thead className="text-left text-xs text-muted">
                <tr>
                  <th className="py-1.5 pr-3 font-medium" />
                  <th className="whitespace-nowrap py-1.5 pr-3 text-right font-medium">Base, {basis}</th>
                  <th className="whitespace-nowrap py-1.5 text-right font-medium">Stressed, {basis}</th>
                </tr>
              </thead>
              <tbody>
                {compareRows(r).map((row) => (
                  <tr key={row.label} className="border-t border-line">
                    <td className="py-1.5 pr-3">{row.label}</td>
                    <td className="num whitespace-nowrap py-1.5 pr-3 text-right font-mono text-xs">{row.base}</td>
                    <td className="num whitespace-nowrap py-1.5 text-right font-mono text-xs">{row.stressed}</td>
                  </tr>
                ))}
              </tbody>
            </table>
          </div>
          {stresses.length > 0 && (
            <div className="text-xs text-muted" data-k="scenario">
              Stressed, all at once:
              <ul className="list-disc pl-4">
                {stresses.map((line) => (
                  <li key={line}>{line}</li>
                ))}
              </ul>
            </div>
          )}
        </div>

        <div className="flex min-w-0 flex-col gap-4 lg:col-span-2">
          <div className="flex flex-col gap-2">
            <h4 className="text-sm font-medium">Costs, base</h4>
            <dl className="grid grid-cols-[1fr_auto] gap-x-3 gap-y-1 text-sm">
              {costRows(r.base.costs, cur).map((c) => (
                <div key={c.label} className="contents">
                  <dt className="text-muted">{c.label}</dt>
                  <dd className="num text-right font-mono text-xs leading-5">{c.value}</dd>
                </div>
              ))}
            </dl>
          </div>

          <div className="flex flex-col gap-2" aria-label="Deflated Sharpe">
            <h4 className="text-sm font-medium">Against the variants tried</h4>
            <div className="relative h-2 w-full rounded-full" style={{ background: 'var(--c-track)' }}>
              <div className="h-2 rounded-full" style={{ width: `${track.sharpe * 100}%`, background: 'var(--c-s1)' }} />
              <div className="absolute -top-1 h-4 w-0.5 rounded-full" style={{ left: `calc(${track.bar * 100}% - 1px)`, background: 'var(--p-ink)' }} title="The bar" />
            </div>
            <p className="text-xs text-muted">
              Sharpe per trade <span className="num font-mono text-ink">{two.format(d.sharpe)}</span> (the fill) against{' '}
              <span className="num font-mono text-ink">{two.format(d.bar)}</span> (the mark), what the best of {d.trials} variants with no edge would show. Chance
              it beats that: <span className="num font-mono text-ink">{share(d.dsr)}</span>; ignoring the search, {share(d.psr)}.
            </p>
            <Badge health={r.variants.passes ? 'good' : 'critical'} label={r.variants.passes ? `Passes at ${share(r.variants.confidence)}` : `Fails at ${share(r.variants.confidence)}`} />
          </div>

          <div className="flex flex-col gap-1">
            <h4 className="text-sm font-medium">If trades are lost outright</h4>
            <p className="text-xs text-muted">
              With {share(t.total_loss_rate)} of trades a total loss ({money(t.size, cur)} each: a rug, a freeze, a drained pool), the expected result is{' '}
              <span className="num font-mono text-ink">{money(t.expected_pnl_per_trade, cur, true)}</span> a trade,{' '}
              <span className="num font-mono text-ink">{money(t.expected_net_pnl, cur, true)}</span> over {t.trades}. The tail costs {money(t.expected_tail_cost, cur)}; it
              breaks even at {share(t.break_even_loss_rate)} lost.
            </p>
          </div>
        </div>
      </div>

      <div className="grid gap-4 lg:grid-cols-2">
        <Panel
          title="Edge vs entry delay"
          subtitle={`${BASIS[r.basis]}. Per trade, in ${cur}. ${r.decay.half_life_s != null ? `Halves by ${delay(r.decay.half_life_s)}` : 'Never halves here'}; ${
            r.decay.break_even_delay_s != null ? `gone by ${delay(r.decay.break_even_delay_s)}` : 'still positive at the last delay'
          }.${r.decay.edge_at_p90 != null && r.decay.p90_delay_s != null ? ` At the p90 delay (${delay(r.decay.p90_delay_s)}): ${edgeFmt(r.decay.edge_at_p90)}.` : ''}`}
          sources={['brain']}
          table={tableOf(decay, 'Delay', delay)}
        >
          <CurveChart
            x={decay.x}
            y={decay.y}
            trades={decay.trades}
            formatX={delay}
            formatY={edgeFmt}
            label="Edge per trade against entry delay"
            marker={r.decay.p90_delay_s != null ? { x: r.decay.p90_delay_s, label: 'p90 delay' } : undefined}
          />
        </Panel>
        <Panel
          title="Edge vs size"
          subtitle={`${BASIS[r.basis]}. Per trade, in ${cur}, by size per trade (SOL). ${r.capacity.best_size != null ? `Best at ${sizeFmt(r.capacity.best_size)}` : 'No best size'}; ${
            r.capacity.max_profitable_size != null ? `no edge above ${sizeFmt(r.capacity.max_profitable_size)}` : 'profitable at every size tried'
          }.`}
          sources={['brain']}
          table={tableOf(cap, 'Size', sizeFmt)}
        >
          <CurveChart x={cap.x} y={cap.y} trades={cap.trades} formatX={sizeFmt} tickX={(v) => sizeFmt(v).replace(' SOL', '')} formatY={edgeFmt} label="Edge per trade against trade size" />
        </Panel>
      </div>

      <div className="rounded-[3px] border border-line px-3 py-2 text-sm">
        <span className="font-medium">Universe: </span>
        <span className="text-muted">
          {r.universe.pools} pools, {r.universe.tokens} tokens. {r.universe.selection}. {r.universe.caveat}
        </span>
      </div>
      <Attribution sources={['coingecko', 'solana', 'brain']} />
    </section>
  )
}

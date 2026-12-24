import { useMemo, useState } from 'react'
import { traded, tradedChange, tradedPrice, v1, type BarRow, type FeatureDef, type HolderInfo, type TradeRow, type UniversePool } from '../api'
import { usePoll } from '../hooks'
import { TimeChart, type ChartSeries } from '../components/TimeChart'
import { Attribution, Legend, Notice, Panel, StatTile, type TableData } from '../components/ui'
import { cantLoad } from '../states'
import { clock, int, num, pct, price, short, usd, when } from '../format'
import { TokenIcon } from './Markets'
import { solscanLink } from '../community/links'

const RANGES = [
  { label: '6 hours', hours: 6, tf: '1m' as const, step: 60 },
  { label: '48 hours', hours: 48, tf: '5m' as const, step: 300 },
  { label: '14 days', hours: 14 * 24, tf: '1h' as const, step: 3600 },
]

const SOURCE_NAMES: Record<string, string> = {
  coingecko_rest: 'CoinGecko',
  coingecko_ws: 'CoinGecko stream',
  solana_ws: 'Solana stream',
  derived: 'Brain',
}

/** Formats a feature value by its unit. */
function featureFmt(unit: string): (v: number) => string {
  switch (unit) {
    case 'usd':
      return (v) => (Math.abs(v) < 1 ? price(v) : usd(v))
    case 'usd/min':
      return (v) => `${usd(v)}/min`
    case '1/min':
      return (v) => `${num(v)}/min`
    case 'bps':
      return (v) => `${num(v)} bps`
    case 'pct':
      return (v) => `${num(v)}%`
    case 's':
      return (v) => `${num(v)} s`
    case 'h':
      return (v) => `${num(v)} h`
    case 'log':
      return (v) => pct((Math.exp(v) - 1) * 100)
    case 'flag':
      return (v) => (v ? 'yes' : 'no')
    case 'ratio':
      return (v) => (Math.abs(v) <= 1 ? pct(v * 100) : num(v))
    case 'count':
      return (v) => int(v)
    default:
      return (v) => (Math.abs(v) < 0.01 && v !== 0 ? v.toExponential(2) : num(v))
  }
}

/** The last value of a series in each bar bucket. */
function lastPerBucket(rows: (number | null)[][], col: number, step: number): Map<number, number> {
  const out = new Map<number, number>()
  for (const r of rows) {
    const v = r[col]
    if (v == null) continue
    out.set(Math.floor((r[0] as number) / step) * step, v)
  }
  return out
}

function table(x: number[], series: ChartSeries[], fmt: (v: number) => string): TableData {
  return {
    columns: ['Time', ...series.map((s) => s.label)],
    rows: x.map((t, i) => [when(new Date(t * 1000)), ...series.map((s) => (s.values[i] == null ? '–' : fmt(s.values[i]!)))]).reverse(),
  }
}

function Evidence({ hash }: { hash: string | null }) {
  return hash ? (
    <a href={`/api/evidence/${hash}`} target="_blank" rel="noreferrer" title={`Stored response ${hash}`} className="font-mono text-xs">
      {hash.slice(0, 8)}
    </a>
  ) : (
    <span className="text-muted">–</span>
  )
}

export function Asset({ address }: { address: string }) {
  const [range, setRange] = useState(RANGES[0])
  const [feature, setFeature] = useState('flow_imbalance_5m')
  const uni = usePoll(v1.universe, 60_000)
  const pool: UniversePool | undefined = uni.data?.pools.find((p) => p.address === address)
  const since = () => Math.floor(Date.now() / 1000 - range.hours * 3600)
  const bars = usePoll(() => v1.bars(address, range.tf, since()), 60_000, [address, range])
  const series = usePoll(() => v1.featureSeries(address, since()), 60_000, [address, range])
  const now = usePoll(() => v1.features(address), 10_000, [address])
  const trades = usePoll(() => v1.trades(address, 40), 15_000, [address])
  const holders = usePoll(() => v1.holders(address), 300_000, [address])
  const registry = usePoll(v1.registry, 3_600_000)

  const defs = useMemo(() => new Map((registry.data?.features ?? []).map((f) => [f.name, f])), [registry.data])
  const token = pool ? traded(pool) : null
  const st = pool?.stats
  const side = pool?.token_side
  const step = range.step

  const chart = (() => {
    const rows: BarRow[] = bars.data?.bars[address] ?? []
    const x = rows.map((r) => r[0])
    const s = series.data
    const brain = s ? lastPerBucket(s.rows, s.columns.indexOf('price_usd'), step) : new Map<number, number>()
    // Bars and the brain's price_usd both measure the pool's base token. When
    // the traded token is the quote, the chart is labelled as the base's and
    // the brain's line (on-chain base price) is left out to keep it simple.
    const priceSeries: ChartSeries[] = [
      { label: 'CoinGecko bars, close', color: '--c-s1', values: rows.map((r) => r[4]) },
      ...(side !== 'quote' ? [{ label: 'Brain price (on-chain when known)', color: '--c-s2', values: x.map((t) => brain.get(t) ?? null) }] : []),
    ]
    const volume: ChartSeries[] = [{ label: 'Volume', color: '--c-s1', values: rows.map((r) => r[5]) }]
    return { x, priceSeries, volume }
  })()

  const feat = (() => {
    const s = series.data
    if (!s) return null
    // Nulls stay in, so the chart shows where the inputs were missing.
    const col = s.columns.indexOf(feature)
    if (!s.rows.some((r) => r[col] != null)) return { x: [], values: [] }
    return { x: s.rows.map((r) => r[0] as number), values: s.rows.map((r) => r[col]) }
  })()

  const fdef: FeatureDef | undefined = defs.get(feature)
  const ffmt = featureFmt(fdef?.unit ?? '')
  const vec = now.data?.vector
  const h: HolderInfo | null = holders.data?.pools[address]?.holders ?? null
  const tradeRows: TradeRow[] = trades.data?.trades[address] ?? []

  if ((uni.data && !pool) || (!uni.data && uni.error)) {
    return (
      <>
        <a href="#/markets" className="text-sm text-muted no-underline hover:text-ink">
          ← Markets
        </a>
        <h1 className="text-2xl font-medium tracking-tight">Pool {short(address)}</h1>
        <section className="flex flex-col gap-2 rounded-[4px] border border-line bg-card p-5">
          {uni.data ? (
            <Notice state="empty">
              The brain doesn't track this pool ({short(address)}). It follows the pools discovery finds on CoinGecko; the Markets view lists them.
            </Notice>
          ) : (
            <Notice state="error">{cantLoad('this pool', uni.error!)}</Notice>
          )}
          <a href="#/markets" className="text-sm">
            Back to markets
          </a>
        </section>
      </>
    )
  }

  return (
    <>
      <a href="#/markets" className="text-sm text-muted no-underline hover:text-ink">
        ← Markets
      </a>
      <section className="flex flex-wrap items-center justify-between gap-4">
        <div className="flex items-center gap-3">
          {token && <TokenIcon url={token.image_url} label={token.symbol ?? '?'} size="h-11 w-11" />}
          <div>
            <h1 className="text-2xl font-medium tracking-tight">
              {token?.symbol ?? '…'} <span className="text-muted">{token?.name}</span>
            </h1>
            <p className="text-sm text-muted">
              {pool?.name} · {pool?.dex} · <span className="font-mono text-xs">{short(address)}</span>
              {pool?.created_at && <> · created {when(new Date(pool.created_at))}</>}
            </p>
          </div>
        </div>
        <div className="flex items-center gap-3 text-sm">
          {pool && (
            <span className={`rounded-[3px] px-2 py-0.5 text-xs ${pool.tier === 'hot' ? 'bg-ink text-bg' : 'border border-line text-muted'}`} title={pool.tier_reason ?? undefined}>
              {pool.tier}
            </span>
          )}
          <div className="flex rounded-[3px] border border-line" role="group" aria-label="Time range">
            {RANGES.map((r) => (
              <button
                key={r.label}
                type="button"
                aria-pressed={range.label === r.label}
                onClick={() => setRange(r)}
                className={`px-3 py-1.5 transition-colors ${range.label === r.label ? 'bg-ink text-bg' : 'text-muted hover:text-ink'}`}
              >
                {r.label}
              </button>
            ))}
          </div>
        </div>
      </section>

      <section aria-label="Overview" className="flex flex-col gap-2">
      <div className="grid gap-4 sm:grid-cols-2 lg:grid-cols-5">
        <StatTile
          label="Price"
          value={price(side === 'quote' ? (pool ? tradedPrice(pool) : null) : (vec?.values.price_usd ?? st?.price_usd))}
          note={
            side === 'quote'
              ? `CoinGecko · changes are reported for ${pool?.base.symbol ?? 'the base token'} only`
              : `${pct(pool ? tradedChange(pool, 'change_h1') : null)} in 1 h · ${pct(pool ? tradedChange(pool, 'change_h24') : null)} in 24 h`
          }
        />
        <StatTile label="24 h volume" value={usd(st?.volume_h24_usd)} note={`${int(st?.buys_h24 ?? 0)} buys · ${int(st?.sells_h24 ?? 0)} sells`} />
        <StatTile label="Reserve" value={usd(st?.reserve_usd)} note={`FDV ${usd(st?.fdv_usd)}`} />
        <StatTile label="Holders" value={h?.info?.holders != null ? int(h.info.holders) : '–'} note={`Top 10 hold ${h?.info?.top10_pct != null ? `${num(h.info.top10_pct)}%` : h?.top?.top10_pct_from_list != null ? `${num(h.top.top10_pct_from_list)}%` : '–'}`} />
        <StatTile
          label="Flow, last 5 min"
          value={vec?.values.flow_imbalance_5m != null ? pct(vec.values.flow_imbalance_5m * 100) : '–'}
          note={`${vec?.values.trades_pm_5m != null ? num(vec.values.trades_pm_5m) : '–'} trades/min · ${vec?.values.unique_traders_5m != null ? int(vec.values.unique_traders_5m) : '–'} traders`}
        />
      </div>
      <Attribution sources={['coingecko', 'solana', 'brain']} />
      </section>

      <div className="grid gap-6 lg:grid-cols-2">
        <Panel
          title={side === 'quote' ? `Price of ${pool?.base.symbol ?? 'the base token'}, USD` : 'Price, USD'}
          subtitle={
            side === 'quote'
              ? `${range.tf} bars from CoinGecko for the pool's other token: this pool's bars measure ${pool?.base.symbol ?? 'the base token'}, not ${token?.symbol ?? 'this token'}`
              : `${range.tf} bars from CoinGecko, and the brain's own price at each bar's close`
          }
          sources={['coingecko', 'solana', 'brain']}
          legend={chart.priceSeries.length > 1 ? <Legend items={chart.priceSeries.map((s) => ({ label: s.label, color: s.color }))} /> : undefined}
          table={table(chart.x, chart.priceSeries, price)}
        >
          {chart.x.length ? <TimeChart x={chart.x} series={chart.priceSeries} format={price} endLabels={false} /> : <Empty loading={!bars.data} error={bars.error} />}
        </Panel>
        <Panel title="Volume, USD" subtitle={`Per ${range.tf} bar`} sources={['coingecko']} table={table(chart.x, chart.volume, usd)}>
          {chart.x.length ? <TimeChart x={chart.x} series={chart.volume} format={usd} area /> : <Empty loading={!bars.data} error={bars.error} />}
        </Panel>
      </div>

      <div className="grid gap-6 lg:grid-cols-5">
        <Panel
          className="lg:col-span-3"
          title="Feature over time"
          subtitle={fdef ? fdef.about : 'Point-in-time features, every 10 seconds'}
          sources={['brain', 'coingecko', 'solana']}
          table={feat ? table(feat.x, [{ label: feature, color: '--c-s1', values: feat.values }], ffmt) : undefined}
        >
          <label className="flex items-center gap-2 text-sm">
            <span className="text-muted">Feature</span>
            <select value={feature} onChange={(e) => setFeature(e.target.value)} className="rounded-[3px] border border-line bg-card px-2 py-1">
              {(registry.data?.features ?? []).map((f) => (
                <option key={f.name} value={f.name}>
                  {f.name}
                </option>
              ))}
            </select>
          </label>
          {feat && feat.x.length ? (
            <TimeChart x={feat.x} series={[{ label: feature, color: '--c-s1', values: feat.values }]} format={ffmt} />
          ) : (
            <Empty loading={!series.data} error={series.error} text="No values for this feature in the range (its inputs may be missing)." />
          )}
        </Panel>
        <section aria-label="Features now" className="flex min-w-0 flex-col gap-3 rounded-[4px] border border-line bg-card p-5 lg:col-span-2">
          <div>
            <h2 className="text-base font-medium">Features now</h2>
            <p className="text-sm text-muted">{vec ? `As of ${clock(new Date(vec.at / 1000))}; registry ${vec.registry.slice(0, 8)}` : 'Waiting for the next vector'}</p>
          </div>
          <div className="max-h-[22rem] overflow-y-auto">
            <table className="w-full text-sm">
              <tbody>
                {Object.entries(vec?.values ?? {}).map(([k, v]) => (
                  <tr key={k} className={`cursor-pointer border-t border-line ${k === feature ? 'bg-surface' : ''}`} onClick={() => setFeature(k)} title={defs.get(k)?.about}>
                    <td className="py-1 pr-3 font-mono text-xs">{k}</td>
                    <td className="num py-1 text-right font-mono text-xs">{v == null ? '–' : featureFmt(defs.get(k)?.unit ?? '')(v)}</td>
                  </tr>
                ))}
              </tbody>
            </table>
          </div>
          <Attribution sources={['brain', 'coingecko', 'solana']} />
        </section>
      </div>

      <div className="grid gap-6 lg:grid-cols-5">
        <section aria-label="Recent trades" className="flex min-w-0 flex-col gap-3 rounded-[4px] border border-line bg-card p-5 lg:col-span-3">
          <div>
            <h2 className="text-base font-medium">Recent trades</h2>
            <p className="text-sm text-muted">Newest first; each links to the stored response it came from.</p>
          </div>
          <div className="max-h-[28rem] overflow-auto">
            <table className="w-full text-sm">
              <thead className="sticky top-0 bg-card text-left text-xs text-muted">
                <tr>
                  <th className="py-1.5 pr-3 font-medium">Time</th>
                  <th className="py-1.5 pr-3 font-medium">Side</th>
                  <th className="py-1.5 pr-3 text-right font-medium">USD</th>
                  <th className="py-1.5 pr-3 text-right font-medium">Price</th>
                  <th className="py-1.5 pr-3 font-medium">Trader</th>
                  <th className="py-1.5 pr-3 font-medium">Source</th>
                  <th className="py-1.5 font-medium">Evidence</th>
                </tr>
              </thead>
              <tbody>
                {tradeRows.map((t) => (
                  <tr key={t.id} className="border-t border-line">
                    <td className="num whitespace-nowrap py-1.5 pr-3 font-mono text-xs">{clock(new Date(t.at * 1000))}</td>
                    <td className="py-1.5 pr-3">
                      <span className="flex items-center gap-1.5">
                        <span aria-hidden className="inline-block h-2 w-2 rounded-full" style={{ background: `var(${t.side === 'buy' ? '--c-s3' : '--c-s2'})` }} />
                        {t.side === 'buy' ? 'Buy' : 'Sell'}
                      </span>
                    </td>
                    <td className="num py-1.5 pr-3 text-right font-mono text-xs">{usd(t.volume_usd)}</td>
                    <td className="num py-1.5 pr-3 text-right font-mono text-xs">{price(t.price_usd)}</td>
                    <td className="whitespace-nowrap py-1.5 pr-3 font-mono text-xs">
                      {t.trader && solscanLink('tx', t.tx) ? (
                        <a href={solscanLink('tx', t.tx)!} target="_blank" rel="noreferrer" title={`${t.trader} · transaction ${t.tx}`}>
                          {short(t.trader)}
                        </a>
                      ) : t.trader ? (
                        short(t.trader)
                      ) : (
                        '–'
                      )}
                    </td>
                    <td className="py-1.5 pr-3 text-xs text-muted">{SOURCE_NAMES[t.source] ?? t.source}</td>
                    <td className="py-1.5">
                      <Evidence hash={t.evidence} />
                    </td>
                  </tr>
                ))}
              </tbody>
            </table>
            {trades.data && tradeRows.length === 0 && (
              <Notice state="empty" className="py-6 text-center">
                No trades stored for this pool yet. The CoinGecko trade feed adds them while the pool is hot or warm.
              </Notice>
            )}
            {!trades.data && trades.error && <Notice state="error">{cantLoad('the trades', trades.error)}</Notice>}
          </div>
          <Attribution sources={['coingecko']} />
        </section>

        <section aria-label="Top holders" className="flex min-w-0 flex-col gap-3 rounded-[4px] border border-line bg-card p-5 lg:col-span-2">
          <div>
            <h2 className="text-base font-medium">Top holders</h2>
            <p className="text-sm text-muted">
              {h?.top ? `Read ${when(new Date(h.top.at))}` : 'Not read yet'}
              {h?.info?.mint_authority != null && ` · mint authority ${h.info.mint_authority ? 'kept' : 'renounced'}`}
              {h?.info?.freeze_authority != null && ` · freeze authority ${h.info.freeze_authority ? 'kept' : 'renounced'}`}
            </p>
          </div>
          <div className="max-h-[28rem] overflow-auto">
            <table className="w-full text-sm">
              <thead className="text-left text-xs text-muted">
                <tr>
                  <th className="py-1.5 pr-3 font-medium">#</th>
                  <th className="py-1.5 pr-3 font-medium">Holder</th>
                  <th className="py-1.5 text-right font-medium">Share</th>
                </tr>
              </thead>
              <tbody>
                {(h?.top?.holders ?? []).slice(0, 20).map((x, i) => (
                  <tr key={x.address} className="border-t border-line">
                    <td className="num py-1.5 pr-3 font-mono text-xs text-muted">{i + 1}</td>
                    <td className="py-1.5 pr-3 font-mono text-xs">
                      {solscanLink('account', x.address) ? (
                        <a href={solscanLink('account', x.address)!} target="_blank" rel="noreferrer" title={x.address}>
                          {short(x.address)}
                        </a>
                      ) : (
                        short(x.address)
                      )}
                      {x.label && <span className="ml-2 font-sans text-muted">{x.label}</span>}
                    </td>
                    <td className="num py-1.5 text-right font-mono text-xs">{x.pct == null ? '–' : `${num(x.pct)}%`}</td>
                  </tr>
                ))}
              </tbody>
            </table>
            {holders.data && !h?.top && (
              <Notice state="empty" className="py-6 text-center">
                No holder list for this token yet. The brain reads one from CoinGecko when the pool is screened.
              </Notice>
            )}
            {!holders.data && holders.error && <Notice state="error">{cantLoad('the holders', holders.error)}</Notice>}
          </div>
          {h?.top?.evidence && (
            <p className="text-xs text-muted">
              Evidence <Evidence hash={h.top.evidence} />
            </p>
          )}
          <Attribution sources={['coingecko', 'solana']} />
        </section>
      </div>
    </>
  )
}

function Empty({ loading, error, text = 'No bars in this range yet. CoinGecko bars arrive while the pool is tracked; try a longer range.' }: { loading: boolean; error?: string | null; text?: string }) {
  if (loading && error)
    return (
      <Notice state="error" className="py-16">
        {cantLoad('the chart', error)}
      </Notice>
    )
  return loading ? (
    <div data-state="loading" aria-label="Loading" className="h-[200px] rounded-[4px] bg-surface" />
  ) : (
    <Notice state="empty" className="py-16 text-center">
      {text}
    </Notice>
  )
}

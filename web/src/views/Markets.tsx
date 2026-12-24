import { useMemo, useState } from 'react'
import { traded, tradedChange, tradedPrice, v1, type UniversePool } from '../api'
import { usePoll } from '../hooks'
import { Attribution, Notice, PageHeader } from '../components/ui'
import { cantLoad } from '../states'
import { int, pct, price, usd } from '../format'
import { httpsImage } from '../community/links'

const SOURCE_LABEL: Record<string, string> = {
  top_volume: 'Top volume',
  established: 'Established',
  trending_24h: 'Trending 24 h',
  trending_pumpswap: 'Trending PumpSwap',
  new: 'New',
  interest: 'Client interest',
}

type SortKey = 'tier' | 'volume' | 'reserve' | 'change_h1' | 'change_h24'

const SORTS: { key: SortKey; label: string }[] = [
  { key: 'tier', label: 'Tier' },
  { key: 'volume', label: '24 h volume' },
  { key: 'reserve', label: 'Reserve' },
  { key: 'change_h1', label: '1 h' },
  { key: 'change_h24', label: '24 h' },
]

function sortValue(p: UniversePool, k: SortKey): number {
  switch (k) {
    case 'tier':
      return (p.tier === 'hot' ? 2e15 : 1e15) + (p.volume_h24_usd ?? 0)
    case 'volume':
      return p.stats?.volume_h24_usd ?? p.volume_h24_usd ?? -1
    case 'reserve':
      return p.stats?.reserve_usd ?? -1
    case 'change_h1':
    case 'change_h24':
      return tradedChange(p, k) ?? -Infinity
  }
}

export function TokenIcon({ url, label, size = 'h-6 w-6' }: { url: string | null; label: string; size?: string }) {
  const src = httpsImage(url)
  return src ? (
    <img src={src} alt="" className={`${size} shrink-0 rounded-full bg-surface object-cover`} loading="lazy" referrerPolicy="no-referrer" />
  ) : (
    <span aria-hidden className={`${size} flex shrink-0 items-center justify-center rounded-full bg-surface text-xs text-muted`}>
      {label.slice(0, 2)}
    </span>
  )
}

export function Markets() {
  const uni = usePoll(v1.universe, 30_000)
  const [q, setQ] = useState('')
  const [sort, setSort] = useState<SortKey>('tier')
  const [tier, setTier] = useState<'all' | 'hot' | 'warm'>('all')

  const rows = useMemo(() => {
    const pools = (uni.data?.pools ?? []).filter((p) => p.tier !== 'cold')
    const needle = q.trim().toLowerCase()
    return pools
      .filter((p) => tier === 'all' || p.tier === tier)
      .filter((p) => {
        if (!needle) return true
        const t = traded(p)
        return [p.name, p.address, t.symbol, t.name, t.mint, p.dex].some((s) => s?.toLowerCase().includes(needle))
      })
      .sort((a, b) => sortValue(b, sort) - sortValue(a, sort))
  }, [uni.data, q, sort, tier])

  const counts = useMemo(() => {
    const ps = uni.data?.pools ?? []
    return { hot: ps.filter((p) => p.tier === 'hot').length, warm: ps.filter((p) => p.tier === 'warm').length }
  }, [uni.data])

  return (
    <section className="flex flex-col gap-4">
      <PageHeader
        title="Markets"
        note={
          uni.data
            ? `The pools the brain tracks: ${int(counts.hot)} hot (the fast side watches them live) and ${int(counts.warm)} warm (refreshed for research and client apps).`
            : 'The pools the brain tracks: hot ones the fast side watches live, warm ones refreshed for research and client apps.'
        }
      >
        <div className="flex w-full flex-wrap items-center gap-3 text-sm sm:w-auto">
          <label className="sr-only" htmlFor="market-search">
            Search pools
          </label>
          <input
            id="market-search"
            value={q}
            onChange={(e) => setQ(e.target.value)}
            placeholder="Search token, pool or mint"
            className="min-w-0 basis-full rounded-[3px] border border-line bg-card px-3 py-1.5 placeholder:text-muted sm:w-64 sm:basis-auto"
          />
          <div className="flex rounded-[3px] border border-line" role="group" aria-label="Tier">
            {(['all', 'hot', 'warm'] as const).map((t) => (
              <button
                key={t}
                type="button"
                aria-pressed={tier === t}
                onClick={() => setTier(t)}
                className={`px-3 py-1.5 capitalize transition-colors ${tier === t ? 'bg-ink text-bg' : 'text-muted hover:text-ink'}`}
              >
                {t}
              </button>
            ))}
          </div>
        </div>
      </PageHeader>

      <div className="scroll-x overflow-x-auto rounded-[4px] border border-line bg-card">
        <table className="w-full text-sm">
          <thead className="text-left text-xs text-muted">
            <tr>
              <th className="px-4 py-2 font-medium">Token</th>
              <th className="hidden py-2 pr-3 font-medium sm:table-cell">Pool</th>
              {SORTS.map((s) =>
                s.key === 'tier' ? (
                  <th key={s.key} className="py-2 pr-3 font-medium" aria-sort={sort === 'tier' ? 'descending' : undefined}>
                    <button type="button" onClick={() => setSort('tier')} className="hover:text-ink">
                      Tier{sort === 'tier' && ' ↓'}
                    </button>
                  </th>
                ) : null,
              )}
              <th className="py-2 pr-3 text-right font-medium">Price</th>
              {SORTS.filter((s) => s.key !== 'tier').map((s) => (
                <th key={s.key} className="py-2 pr-3 text-right font-medium" aria-sort={sort === s.key ? 'descending' : undefined}>
                  <button type="button" onClick={() => setSort(s.key)} className="hover:text-ink">
                    {s.label}
                    {sort === s.key && ' ↓'}
                  </button>
                </th>
              ))}
              <th className="hidden py-2 pr-4 font-medium lg:table-cell">Found by</th>
            </tr>
          </thead>
          <tbody>
            {rows.map((p) => {
              const t = traded(p)
              const st = p.stats
              return (
                <tr key={p.address} className="cursor-pointer border-t border-line hover:bg-surface" onClick={() => (location.hash = `#/pool/${p.address}`)}>
                  <td className="px-4 py-2">
                    <a href={`#/pool/${p.address}`} className="flex items-center gap-2 text-ink no-underline">
                      <TokenIcon url={t.image_url} label={t.symbol ?? '?'} />
                      <span className="font-medium">{t.symbol ?? '?'}</span>
                      <span className="hidden max-w-[12rem] truncate text-muted sm:inline">{t.name}</span>
                    </a>
                  </td>
                  <td className="hidden py-2 pr-3 text-muted sm:table-cell">
                    {p.name} · {p.dex}
                  </td>
                  <td className="py-2 pr-3">
                    <span className={`rounded-[3px] px-1.5 py-0.5 text-xs ${p.tier === 'hot' ? 'bg-ink text-bg' : 'border border-line text-muted'}`}>{p.tier}</span>
                  </td>
                  <td className="num py-2 pr-3 text-right font-mono text-xs">{price(tradedPrice(p))}</td>
                  <td className="num py-2 pr-3 text-right font-mono text-xs">{usd(st?.volume_h24_usd ?? p.volume_h24_usd)}</td>
                  <td className="num py-2 pr-3 text-right font-mono text-xs">{usd(st?.reserve_usd)}</td>
                  {(['change_h1', 'change_h24'] as const).map((k) => (
                    <td
                      key={k}
                      className="num py-2 pr-3 text-right font-mono text-xs"
                      title={p.token_side === 'quote' ? `CoinGecko reports changes for the base token (${p.base.symbol ?? '?'}) only` : undefined}
                    >
                      {pct(tradedChange(p, k))}
                    </td>
                  ))}
                  <td className="hidden py-2 pr-4 text-xs text-muted lg:table-cell">
                    {p.sources.map((s) => SOURCE_LABEL[s] ?? s).join(', ') || p.tier_reason}
                  </td>
                </tr>
              )
            })}
          </tbody>
        </table>
        {uni.data && rows.length === 0 && (
          <Notice state="empty" className="px-4 py-8 text-center">
            {(uni.data.pools ?? []).some((p) => p.tier !== 'cold')
              ? 'No pools match the search.'
              : "The brain isn't tracking any pools yet. Discovery fills this list from CoinGecko within a few minutes of the brain starting."}
          </Notice>
        )}
        {!uni.data && !uni.error && <div data-state="loading" aria-label="Loading" className="h-96 bg-surface" />}
        {!uni.data && uni.error && (
          <Notice state="error" className="px-4 py-8">
            {cantLoad('the pools', uni.error)}
          </Notice>
        )}
      </div>
      <Attribution sources={['coingecko']} />
    </section>
  )
}

// A narrative's coins as a treemap. On a narrative's page:
// its own window switch (24 hours, 7 days, 28 days) and size switch
// (people, volume, SOL in pools: the measures that size one coin; the size
// picked on the index carries over, graduations as people). Area: the
// coin's share; colour: how much of its graduation deposit its pool still
// had at its latest look (coins.ts: one hue, dead coins a neutral grey,
// never looked at an outline), with a legend. The largest 30 coins and one
// "other coins" block; coins in the window with nothing for the measure are
// left out and said. A tooltip on hover and keyboard focus (one tab stop,
// arrows move, Enter opens Check a coin); a click opens Check a coin; the
// numbers in a table. A skeleton the first time; a new window or size keeps
// the last one, dimmed, until it answers. Names passed the brain's name
// filter and are drawn as text. GeckoTerminal credited when volume shows,
// with its caveat.
import { useEffect, useMemo, useState, type KeyboardEvent } from 'react'
import { Attribution, Notice } from '../../components/ui'
import { cantLoad } from '../../states'
import { Key, Said, Tooltip } from '../ask/charts/common'
import { useMarks, useWidth } from '../ask/charts/hooks'
import { num } from './narratives'
import { GAP, fitLabel } from './viz'
import { COIN_BYS, byShort, forCoins, rememberBy, rememberedBy, solWords, type By } from './views'
import { KEPT_BINS, KEPT_WORDS, NOT_LOOKED, checkHref, coinTiles, coinValueWords, graduatedWords, keptFill, keptInk, loadCoins, type CoinTile, type NarrativeCoins } from './coins'
import { Loading, TreemapSkeleton } from './Skeleton'

const windowWords = (days: number) => (days === 1 ? 'the last 24 hours' : `the last ${days} days`)
const STATE_WORDS = { alive: 'alive', dying: 'dying', dead: 'dead' } as const

type Read = { key: string; data: NarrativeCoins | null; error: string | null }

export function CoinTreemap({ slug, label }: { slug: string; label: string }) {
  const [days, setDays] = useState(7)
  const [by, setByState] = useState<By>(() => forCoins(rememberedBy()))
  const setBy = (k: By) => {
    setByState(k)
    rememberBy(k)
  }
  const key = `${slug}:${days}:${by}`
  const [read, setRead] = useState<Read | null>(null)
  useEffect(() => {
    let live = true
    loadCoins(slug, days, by).then(
      (data) => live && setRead({ key, data, error: null }),
      (e: Error & { status?: number }) => live && setRead({ key, data: null, error: e.status === 404 ? 'off' : e.message }),
    )
    return () => {
      live = false
    }
  }, [slug, days, by, key])
  const busy = !read || read.key !== key
  // A brain without the coin list (404) shows nothing here.
  if (read?.error === 'off') return null
  const c = read?.data ?? null
  return (
    <section data-testid="coin-treemap" data-by={by} aria-label="Its coins by size" aria-busy={busy} className="flex flex-col gap-3 rounded-[4px] border border-line bg-card p-4 sm:p-5">
      <div className="flex flex-wrap items-start justify-between gap-x-4 gap-y-2">
        <div className="min-w-0">
          <h2 className="text-base font-medium">Its coins, {windowWords(days)}</h2>
          <p className="mt-0.5 max-w-[72ch] text-sm text-muted">
            Each block is one of {label}’s coins that started or traded in the window, sized by {by === 'people' ? 'the people taking part in it' : by === 'volume' ? 'the SOL traded in its pool' : 'the SOL still in its pool'}; its colour is how much of the SOL it graduated with its pool still had at its latest look. Activity, not price.
          </p>
        </div>
        <div className="flex flex-wrap items-center gap-2 text-xs">
          <div className="flex rounded-[3px] border border-line" role="group" aria-label="Coins' window">
            {[1, 7, 28].map((d) => (
              <button key={d} type="button" aria-pressed={days === d} onClick={() => setDays(d)} className={`px-2.5 py-1 ${days === d ? 'bg-ink text-bg' : 'text-muted hover:text-ink'}`}>
                {d === 1 ? '24 hours' : `${d} days`}
              </button>
            ))}
          </div>
          <div className="flex rounded-[3px] border border-line" role="group" aria-label="Coins sized by">
            {COIN_BYS.map((k) => (
              <button key={k} type="button" aria-pressed={by === k} data-by={k} onClick={() => setBy(k)} className={`px-2.5 py-1 ${by === k ? 'bg-ink text-bg' : 'text-muted hover:text-ink'}`}>
                {byShort(k)}
              </button>
            ))}
          </div>
        </div>
      </div>
      {read?.error ? (
        <Notice state="error">{cantLoad('its coins', read.error)}</Notice>
      ) : !c ? (
        <Loading words="Drawing its coins…" testid="coin-treemap-loading">
          <TreemapSkeleton />
        </Loading>
      ) : (
        <div className={`flex flex-col gap-3 transition-opacity ${busy ? 'opacity-60' : ''}`}>
          <CoinBlocks c={c} days={read?.data?.days ?? days} />
        </div>
      )}
    </section>
  )
}

function CoinBlocks({ c, days }: { c: NarrativeCoins; days: number }) {
  const [ref, width] = useWidth<HTMLDivElement>()
  const height = width < 640 ? Math.max(340, Math.round(width * 1.1)) : Math.round(Math.min(420, Math.max(300, width * 0.38)))
  const tiles: CoinTile[] = useMemo(() => (width ? coinTiles(c, width, height) : []), [c, width, height])
  const marks = useMarks(tiles.length)
  const active = marks.active != null ? tiles[marks.active] : null
  const by = c.by
  const volumeShown = c.credited
  const open = (t: CoinTile) => {
    const h = t.coin ? checkHref(t.coin.mint) : null
    if (h) location.hash = h
  }
  const onKey = (e: KeyboardEvent) => {
    if (e.key === 'Enter' && active) {
      e.preventDefault()
      open(active)
      return
    }
    marks.keys.onKeyDown(e)
  }
  const pct = (x: number) => `${Math.round(x * 1000) / 10}%`
  const kept = (t: CoinTile) => {
    const k = t.coin
    if (!k) return '–'
    if (k.kept_pct == null) return 'not looked at yet'
    return `${Math.round(k.kept_pct)}% of its start${k.state ? ` (${STATE_WORDS[k.state]})` : ''}`
  }
  const said = (t: CoinTile) =>
    t.coin
      ? `${t.label}: ${coinValueWords(t.value, by)}, ${pct(t.share)} of these coins, ${kept(t)}, graduated ${graduatedWords(t.coin.graduated_at)}`
      : `${t.label}: ${coinValueWords(t.value, by)} together, ${pct(t.share)}`
  if (!c.coins.length && !c.other)
    return (
      <>
        <Notice state="empty">
          No coins in this narrative had {by === 'people' ? 'people counted' : by === 'volume' ? 'volume read' : 'a pool looked at'} in {windowWords(days)}.
        </Notice>
        {by === 'volume' && c.volumeWords && (
          <p className="text-xs text-muted" data-testid="coin-volume-read">
            {c.volumeWords}
          </p>
        )}
        {c.leftOutWords && (
          <p className="text-xs text-muted" data-testid="coin-left-out">
            {c.leftOutWords}
          </p>
        )}
        <Attribution sources={volumeShown ? ['coingecko', 'solana'] : ['solana']} />
      </>
    )
  return (
    <>
      {c.byNote && <p className="text-xs text-muted">{c.byNote}</p>}
      <div ref={ref} className="relative w-full" style={{ height }}>
        {width > 0 && (
          <svg
            width={width}
            height={height}
            role="img"
            aria-label={`Treemap of its coins by ${byShort(by).toLowerCase()}, ${windowWords(days)}: ${tiles
              .slice(0, 8)
              .map((t) => `${t.label} ${pct(t.share)}`)
              .join(', ')}`}
            className="block cursor-pointer outline-none focus-visible:outline-2 focus-visible:outline-offset-2"
            {...marks.keys}
            onKeyDown={onKey}
            onPointerLeave={() => marks.set(null)}
          >
            {tiles.map((t, i) => {
              const r = t.rect
              const x = r.x + GAP / 2
              const y = r.y + GAP / 2
              const w = Math.max(0, r.w - GAP)
              const h = Math.max(0, r.h - GAP)
              const outline = t.bin == null
              const fill = outline ? 'var(--c-surface)' : keptFill(t.bin as NonNullable<typeof t.bin>)
              const ink = outline ? 'var(--color-ink)' : keptInk(t.bin as NonNullable<typeof t.bin>)
              const name = h >= 18 ? fitLabel(t.label, w - 10) : null
              const val = h >= 34 && name ? fitLabel(coinValueWords(t.value, by), w - 10) : null
              const stroke = i === marks.active ? 'var(--color-ink)' : outline ? 'var(--c-axis)' : 'none'
              return (
                <g
                  key={t.coin ? t.coin.mint : 'other'}
                  data-coin={t.coin ? t.coin.mint : undefined}
                  data-other={t.other ? t.other.coins : undefined}
                  data-kept={t.bin ?? 'none'}
                  onPointerMove={() => marks.set(i)}
                  onClick={() => open(t)}
                >
                  <rect x={x + (outline ? 0.5 : 0)} y={y + (outline ? 0.5 : 0)} width={Math.max(0, w - (outline ? 1 : 0))} height={Math.max(0, h - (outline ? 1 : 0))} rx={4} fill={fill} stroke={stroke} strokeWidth={i === marks.active ? 2 : 1} strokeDasharray={t.other && i !== marks.active ? '3 3' : undefined} />
                  {name && (
                    <text x={x + 6} y={y + 15} fontSize={12} fontWeight={600} fill={ink}>
                      {name}
                    </text>
                  )}
                  {val && (
                    <text x={x + 6} y={y + 30} fontSize={11} fill={ink} className="num">
                      {val}
                    </text>
                  )}
                </g>
              )
            })}
          </svg>
        )}
        {active && (
          <Tooltip
            x={active.rect.x + active.rect.w / 2}
            y={active.rect.y + Math.min(active.rect.h / 2, 40)}
            width={width}
            title={active.coin?.name && active.coin.symbol ? `${active.label} · ${active.coin.name}` : active.label}
            rows={
              active.coin
                ? [
                    { label: byShort(by), value: coinValueWords(active.value, by) },
                    { label: 'Share of these coins', value: pct(active.share) },
                    { label: 'Graduated', value: graduatedWords(active.coin.graduated_at) },
                    { label: 'People', value: active.coin.in_window ? num(active.coin.people) : 'started before the window' },
                    ...(volumeShown && by !== 'volume' ? [{ label: 'Volume', value: solWords(active.coin.volume) }] : []),
                    ...(by !== 'pool_sol' ? [{ label: 'In its pool', value: active.coin.pool_sol == null ? 'not looked at yet' : solWords(active.coin.pool_sol) }] : []),
                    { label: 'Of its start', value: active.coin.kept_pct == null ? '–' : `${Math.round(active.coin.kept_pct)}%${active.coin.state ? ` (${STATE_WORDS[active.coin.state]})` : ''}` },
                    { label: 'At 1 hour', value: active.coin.at_1h ? STATE_WORDS[active.coin.at_1h] : 'not looked at' },
                  ]
                : [
                    { label: byShort(by), value: coinValueWords(active.value, by) },
                    { label: 'Share of these coins', value: pct(active.share) },
                    { label: 'People', value: num(active.other?.people ?? 0) },
                    ...(volumeShown && by !== 'volume' ? [{ label: 'Volume', value: solWords(active.other?.volume ?? 0) }] : []),
                  ]
            }
          />
        )}
        {active && <Said>{said(active)}</Said>}
      </div>
      <ul data-testid="coin-legend" className="flex flex-wrap gap-x-3 gap-y-1 text-xs text-muted" aria-label="Colour: how much of the SOL it graduated with its pool still had at its latest look">
        <li className="font-medium text-ink">SOL still in its pool, of what it graduated with:</li>
        {KEPT_BINS.map((b) => (
          <li key={b} className="flex items-center gap-1.5">
            <Key color={keptFill(b)} shape="rect" />
            <span>{KEPT_WORDS[b]}</span>
          </li>
        ))}
        <li className="flex items-center gap-1.5">
          <Key color="var(--c-axis)" shape="hollow" />
          <span>{NOT_LOOKED}, or several coins</span>
        </li>
      </ul>
      {c.leftOutWords && (
        <p className="text-xs text-muted" data-testid="coin-left-out">
          {c.leftOutWords}
        </p>
      )}
      {volumeShown && (
        <p className="text-xs text-muted" data-testid="coin-volume-note">
          {c.volumeNote}
          {by === 'volume' && c.volumeMethod ? ` ${c.volumeMethod}` : ''}
          {by === 'volume' && c.volumeWords ? ` ${c.volumeWords}` : ''}
        </p>
      )}
      <details className="text-xs">
        <summary className="cursor-pointer text-muted">The numbers</summary>
        <div className="scroll-x mt-1 overflow-x-auto">
          <table className="w-full min-w-[36rem]">
            <thead className="text-left text-muted">
              <tr>
                <th className="py-0.5 pr-3 font-normal">Coin</th>
                <th className="py-0.5 pr-3 text-right font-normal">{byShort(by)}</th>
                <th className="py-0.5 pr-3 text-right font-normal">People</th>
                {volumeShown && <th className="py-0.5 pr-3 text-right font-normal">Volume</th>}
                <th className="py-0.5 pr-3 text-right font-normal">SOL in its pool</th>
                <th className="py-0.5 pr-3 text-right font-normal">Kept</th>
                <th className="py-0.5 pr-3 font-normal">Graduated</th>
                <th className="py-0.5 font-normal">At 1 h</th>
              </tr>
            </thead>
            <tbody className="num">
              {c.coins.map((k) => {
                const h = checkHref(k.mint)
                return (
                  <tr key={k.mint} className="border-t border-line" data-coin-row={k.mint}>
                    <td className="py-0.5 pr-3">{h ? <a href={h}>{k.symbol ? `$${k.symbol}` : (k.name ?? `${k.mint.slice(0, 4)}…${k.mint.slice(-4)}`)}</a> : k.mint.slice(0, 8)}</td>
                    <td className="py-0.5 pr-3 text-right">{coinValueWords(k.value, by)}</td>
                    <td className="py-0.5 pr-3 text-right">{k.in_window ? num(k.people) : '–'}</td>
                    {volumeShown && <td className="py-0.5 pr-3 text-right">{solWords(k.volume)}</td>}
                    <td className="py-0.5 pr-3 text-right">{k.pool_sol == null ? '–' : solWords(k.pool_sol)}</td>
                    <td className="py-0.5 pr-3 text-right">{k.kept_pct == null ? '–' : `${Math.round(k.kept_pct)}%`}</td>
                    <td className="py-0.5 pr-3">{graduatedWords(k.graduated_at)}</td>
                    <td className="py-0.5">{k.at_1h ? STATE_WORDS[k.at_1h] : '–'}</td>
                  </tr>
                )
              })}
              {c.other && (
                <tr className="border-t border-line text-muted">
                  <td className="py-0.5 pr-3">
                    {c.other.coins} other {c.other.coins === 1 ? 'coin' : 'coins'}
                  </td>
                  <td className="py-0.5 pr-3 text-right">{coinValueWords(c.other.value, by)}</td>
                  <td className="py-0.5 pr-3 text-right">{num(c.other.people)}</td>
                  {volumeShown && <td className="py-0.5 pr-3 text-right">{solWords(c.other.volume)}</td>}
                  <td className="py-0.5 pr-3 text-right">{solWords(c.other.pool_sol)}</td>
                  <td className="py-0.5 pr-3 text-right">–</td>
                  <td className="py-0.5 pr-3">–</td>
                  <td className="py-0.5">–</td>
                </tr>
              )}
            </tbody>
          </table>
        </div>
        <p className="mt-1 text-muted">{c.byMeans}</p>
      </details>
      <Attribution sources={volumeShown ? ['coingecko', 'solana'] : ['solana']} />
    </>
  )
}

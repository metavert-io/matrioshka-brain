// A wallet's page (#/forensics/wallet/<address>), its pictures:
//   Neighbours — the wallets it is linked to as rows (its map's table): how they are
//     linked (family icons), how strongly, how many links; "Why" opens the
//     drawer with every link's proof.
//   MoneyPaths — each link that follows money, as a path left to right.
//   CoinStrip — its early buys across the coins read: each coin's first buy
//     (filled) and first sell (hollow) by seconds after graduation; the table
//     behind "Show as table".
import { useMemo, useState, type KeyboardEvent } from 'react'
import { Said, Tooltip } from '../ask/charts/common'
import { useWidth, type TipRow } from '../ask/charts/hooks'
import { afterWords, coinHref, offsetWords, plural, short, sol, typeLabel, type Link, type Recent } from './forensics'
import { beeswarm, tickAnchor, timeScale, type Neighbour } from './graph'
import { Addr, MoneyPath } from './proof'
import { CurveBand, ShowTable } from './controls'
import { FamilyIcon, FamilyIcons, LineKey, Marks, StrengthBars } from './vocab'

export function NeighbourRows({ neighbours, active, onActive, onWhy }: { neighbours: Neighbour[]; active: string | null; onActive: (w: string | null) => void; onWhy: (w: string) => void }) {
  return (
    <ul data-testid="forensics-neighbours" className="flex flex-col" aria-label="The wallets it is linked to">
      {neighbours.map((n) => (
        <li
          key={n.wallet}
          data-neighbour={n.wallet}
          data-channel={n.ring === 'inner' ? 'ownership' : 'coordination'}
          data-tier={n.tier}
          data-active={active === n.wallet ? 'true' : undefined}
          onPointerEnter={() => onActive(n.wallet)}
          onPointerLeave={() => onActive(null)}
          className={`flex flex-wrap items-center gap-x-3 gap-y-1 border-b border-line/60 py-2 last:border-b-0 ${active === n.wallet ? 'bg-surface' : ''}`}
        >
          <span className="flex min-w-[7.5rem] items-center gap-2">
            <LineKey style={n.style} width={18} />
            <Addr a={n.wallet} />
          </span>
          <FamilyIcons families={n.families} />
          <StrengthBars strength={n.strength} word />
          <span className="text-xs text-muted">{plural(n.links.length, 'link')}</span>
          <Marks internal={n.internal} unvalidated={n.unvalidated} />
          <button type="button" onClick={() => onWhy(n.wallet)} onFocus={() => onActive(n.wallet)} onBlur={() => onActive(null)} className="ml-auto rounded-[3px] border border-line px-2 py-0.5 text-xs hover:bg-surface" aria-label={`Why: the links between it and ${short(n.wallet)}`}>
            Why
          </button>
        </li>
      ))}
    </ul>
  )
}

/** Each link that follows money, as its path. */
export function MoneyPaths({ wallet, links }: { wallet: string; links: Link[] }) {
  return (
    <ul data-testid="forensics-paths" className="flex flex-col gap-4">
      {links.map((l, i) => {
        const other = l.a === wallet ? l.b : l.a
        return (
          <li key={`${l.type}${other}${i}`} data-link={l.type} className="flex flex-col gap-1.5">
            <div className="flex flex-wrap items-center gap-x-2 gap-y-1">
              <FamilyIcon family={l.family} />
              <span className="font-medium">{typeLabel(l.type)}</span>
              <span className="text-xs text-muted">
                with <Addr a={other} />
              </span>
              <StrengthBars strength={l.strength} />
              <Marks internal={l.internal} unvalidated={l.unvalidated} />
            </div>
            <MoneyPath hops={l.path} here={[wallet, other]} />
          </li>
        )
      })}
    </ul>
  )
}

const SLOT_S = 0.4

/** Its early buys across the coins read: one dot per coin at its first buy (filled), one at its first sell (hollow),
 * by seconds after graduation; dots that would overlap stack. Tap one for the coin's page. */
export function CoinStrip({ recent, coverage }: { recent: Recent[]; coverage: string }) {
  const [box, measured] = useWidth<HTMLDivElement>()
  const [kbd, setKbd] = useState<number | null>(null)
  const [hover, setHover] = useState<number | null>(null)
  const width = Math.max(300, measured || 760)
  const dots = useMemo(() => {
    const out: { coin: Recent; t: number; side: 'buy' | 'sell'; sol: number }[] = []
    for (const c of recent) {
      if (c.firstBuy != null) out.push({ coin: c, t: c.firstBuy * SLOT_S, side: 'buy', sol: c.solIn })
      if (c.firstSell != null) out.push({ coin: c, t: c.firstSell * SLOT_S, side: 'sell', sol: c.solOut })
    }
    return out.sort((x, y) => x.t - y.t || x.coin.mint.localeCompare(y.coin.mint))
  }, [recent])
  const domain: [number, number] = [Math.min(0, ...dots.map((d) => d.t)), Math.max(60, ...dots.map((d) => d.t))]
  const scale = timeScale(domain, 14, width - 14, width < 520 ? 40 : 48)
  const maxSol = Math.max(0.000001, ...dots.map((d) => d.sol))
  const placed = useMemo(() => {
    const rs = dots.map((d) => 4 + 4 * Math.sqrt(d.sol / maxSol))
    const levels = beeswarm(
      dots.map((d, i) => ({ x: scale.x(d.t), r: rs[i] })),
      1.5,
    )
    return dots.map((d, i) => ({ ...d, x: scale.x(d.t), r: rs[i], level: levels[i] }))
  }, [dots, scale, maxSol])
  const top = Math.max(0, ...placed.map((p) => -p.level))
  const bottom = Math.max(0, ...placed.map((p) => p.level))
  const STEP = 13
  const mid = 22 + top * STEP + 9
  const curve = scale.domain[0] < 0
  const plotBottom = mid + bottom * STEP + 11
  const height = plotBottom + (curve ? 16 : 3)
  const on = kbd ?? hover
  const tipDot = on != null ? placed[on] : null
  const tipRows: TipRow[] = tipDot
    ? [
        { label: tipDot.side === 'buy' ? 'First buy' : 'First sell', value: afterWords(tipDot.t), shape: 'none' },
        { label: 'Buys · sells', value: `${tipDot.coin.buys} · ${tipDot.coin.sells}`, shape: 'none' },
        { label: 'SOL in · out', value: `${sol(tipDot.coin.solIn)} · ${sol(tipDot.coin.solOut)}`, shape: 'none' },
      ]
    : []
  const name = (c: Recent) => (c.symbol ? `$${c.symbol}` : short(c.mint))
  const onKeyDown = (e: KeyboardEvent) => {
    if (!placed.length) return
    const from = kbd ?? -1
    let to: number | null = null
    if (e.key === 'ArrowRight' || e.key === 'ArrowDown') to = Math.min(placed.length - 1, from + 1)
    else if (e.key === 'ArrowLeft' || e.key === 'ArrowUp') to = Math.max(0, from - 1)
    else if (e.key === 'Home') to = 0
    else if (e.key === 'End') to = placed.length - 1
    else if (e.key === 'Enter' && kbd != null) {
      e.preventDefault()
      location.hash = coinHref(placed[kbd].coin.mint)
      return
    } else if (e.key === 'Escape' && kbd != null) {
      e.preventDefault()
      e.stopPropagation()
      setKbd(null)
      return
    }
    if (to == null) return
    e.preventDefault()
    setKbd(to)
  }
  return (
    <div className="flex min-w-0 flex-col gap-2" data-testid="coin-strip">
      <ul className="flex flex-wrap items-center gap-x-4 gap-y-1 text-xs text-muted" aria-hidden="true">
        <li className="flex items-center gap-1.5">
          <svg width="12" height="12">
            <circle cx="6" cy="6" r="4.5" fill="var(--c-s1)" />
          </svg>
          First buy in a coin
        </li>
        <li className="flex items-center gap-1.5">
          <svg width="12" height="12">
            <circle cx="6" cy="6" r="4" fill="var(--c-surface)" stroke="var(--c-s1)" strokeWidth="1.5" />
          </svg>
          First sell
        </li>
        <li>Size: SOL</li>
      </ul>
      <div ref={box} className="relative min-w-0" onPointerLeave={() => setHover(null)}>
        <svg
          width={width}
          height={height}
          viewBox={`0 0 ${width} ${height}`}
          role="group"
          aria-roledescription="dot strip"
          aria-label={`Its first buy and first sell in each of ${plural(recent.length, 'coin')}, by seconds after graduation. Use the arrow keys to move between them and Enter to open the coin.`}
          tabIndex={0}
          onKeyDown={onKeyDown}
          onBlur={() => setKbd(null)}
          className="block max-w-full rounded-[3px] outline-none focus-visible:outline-2 focus-visible:outline-offset-2 focus-visible:outline-[var(--p-accent)]"
        >
          <CurveBand scale={scale} y0={18} y1={plotBottom} />
          <g aria-hidden="true">
            {scale.ticks.map((t) => (
              <g key={t.t}>
                <line x1={t.x} x2={t.x} y1={18} y2={plotBottom} stroke={t.t === 0 ? 'var(--c-axis)' : 'var(--c-grid)'} />
                <text x={t.x} y={12} textAnchor={tickAnchor(t.x, 0, width)} fontSize="10" fill="var(--c-text-2)">
                  {t.label}
                </text>
              </g>
            ))}
            <line x1={10} x2={width - 10} y1={mid} y2={mid} stroke="var(--c-axis)" />
          </g>
          {placed.map((p, i) => {
            const y = mid + p.level * STEP
            const isOn = on === i
            return (
              <g key={`${p.coin.mint}${p.side}`} data-dot={p.side} data-coin={p.coin.mint} className="cursor-pointer" onPointerEnter={() => setHover(i)} onClick={() => (location.hash = coinHref(p.coin.mint))}>
                <circle cx={p.x} cy={y} r={p.r + 4} fill="transparent" />
                {p.side === 'buy' ? <circle cx={p.x} cy={y} r={p.r} fill="var(--c-s1)" stroke="var(--c-surface)" strokeWidth="1.5" /> : <circle cx={p.x} cy={y} r={p.r - 0.5} fill="var(--c-surface)" stroke="var(--c-s1)" strokeWidth="1.6" />}
                {isOn && <circle cx={p.x} cy={y} r={p.r + 3} fill="none" stroke="var(--p-ink)" strokeWidth="1.8" />}
              </g>
            )
          })}
        </svg>
        {tipDot && <Tooltip x={tipDot.x} y={mid + tipDot.level * STEP} width={width} title={name(tipDot.coin)} rows={tipRows} />}
        <Said>{tipDot ? `${name(tipDot.coin)}: ${tipRows.map((r) => `${r.label} ${r.value}`).join(', ')}` : ''}</Said>
      </div>
      <p className="text-xs text-muted">{coverage}</p>
      <ShowTable>
        <div className="scroll-x overflow-x-auto">
          <table className="w-full min-w-[34rem] text-sm" data-testid="forensics-recent">
            <thead className="text-left text-xs text-muted">
              <tr>
                <th className="py-1 pr-3 font-normal">Coin</th>
                <th className="py-1 pr-3 font-normal">First buy</th>
                <th className="py-1 pr-3 text-right font-normal">Buys</th>
                <th className="py-1 pr-3 text-right font-normal">Sells</th>
                <th className="py-1 pr-3 text-right font-normal">SOL in</th>
                <th className="py-1 text-right font-normal">SOL out</th>
              </tr>
            </thead>
            <tbody>
              {recent.map((c) => (
                <tr key={c.mint} className="border-t border-line/60">
                  <td className="py-1 pr-3">
                    <a href={coinHref(c.mint)}>{name(c)}</a>
                    {c.created && <span className="text-xs text-muted"> (its creator)</span>}
                  </td>
                  <td className="py-1 pr-3 text-muted">{offsetWords(c.firstBuy)}</td>
                  <td className="num py-1 pr-3 text-right">{c.buys}</td>
                  <td className="num py-1 pr-3 text-right">{c.sells}</td>
                  <td className="num py-1 pr-3 text-right">{sol(c.solIn)}</td>
                  <td className="num py-1 text-right">{sol(c.solOut)}</td>
                </tr>
              ))}
            </tbody>
          </table>
        </div>
      </ShowTable>
    </div>
  )
}

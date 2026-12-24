// A coin's first minutes (under its map): one row per early buyer shown, the
// wallets of each group together (in the map's order), then everyone else,
// each by its first buy; x is seconds after graduation across the windows
// read (stretched near the start, where most buying happens); every swap a
// dot: a buy filled, a sell hollow, sized by its SOL. When the brain's list of
// swaps is cut (its earliest ones) and leaves out all of a wallet's, the row
// shows only when it first bought: an outlined diamond, no amount, never a
// swap. A group's rows are marked at the left in its line's colour (dotted
// when only the owner sees it). Trades are facts, so every holder sees the
// timing; which wallets are linked stays the map's (and the gate's).
// Hovering or focusing a row lights the same wallet up on
// the map, and the map's wallet lights its row up here. One tab stop: arrows
// move between rows, Enter opens the wallet's drawer. The table holds the
// same swaps.
import { useMemo, useRef, useState, type KeyboardEvent } from 'react'
import { Said, Tooltip } from '../ask/charts/common'
import { useWidth, type TipRow } from '../ask/charts/hooks'
import { afterWords, plural, short, sol, type Coin } from './forensics'
import { groupStyle, keyAct, styleStroke, tickAnchor, timeDomain, timelineMarks, timelineRows, timeScale, windowSeconds, type Cluster, type LineStyle } from './graph'
import { Addr } from './proof'
import { CurveBand, MiniTable, ShowTable } from './controls'

const ROW = 15
const TOP = 24
const ROWS_FIRST = 40

/** A first buy with none of its swaps listed: an outlined diamond (half-width `d`), the same size for every wallet. */
const diamond = (x: number, y: number, d = 3.6) => `M${x},${y - d} L${x + d},${y} L${x},${y + d} L${x - d},${y} Z`

export function Timeline({ c, clusters, fill, active, onActive, onPick }: { c: Coin; clusters: Cluster[]; fill: (w: string) => string; active: string | null; onActive: (w: string | null) => void; onPick: (w: string) => void }) {
  const [box, measured] = useWidth<HTMLDivElement>()
  const [all, setAll] = useState(false)
  const [kbd, setKbd] = useState<number | null>(null)
  const [tipRow, setTipRow] = useState<number | null>(null)
  const pointer = useRef(false)
  const rowsAll = useMemo(() => timelineRows(c.buyers, clusters), [c.buyers, clusters])
  const rows = all ? rowsAll : rowsAll.slice(0, ROWS_FIRST)
  const byWallet = useMemo(() => new Map(c.buyers.map((b) => [b.wallet, b])), [c.buyers])
  // A buyer none of whose swaps the list holds (cut at its earliest): only when it first bought, never a swap.
  const { swaps: trades, firstOnly } = useMemo(() => timelineMarks(c.buyers, c.trades), [c.trades, c.buyers])
  const shownSwaps = c.trades.length.toLocaleString('en-US')
  const pastWords = c.tradesCut ? `its swaps are past the ${shownSwaps} shown` : 'its swaps aren’t listed'
  const windows = c.coverage.windows
    .filter((w) => w.state === 'done')
    .map((w) => windowSeconds(w.from, w.to, c.graduatedAt))
    .filter((x): x is [number, number] => x !== null)
  const times = [...c.trades.map((t) => t.t), ...c.buyers.flatMap((b) => (b.firstS != null ? [b.firstS] : []))]
  const domain = timeDomain(windows, times)
  const width = Math.max(300, measured || 760)
  const narrow = width < 520
  const L = narrow ? 70 : 84
  const scale = timeScale(domain, L + 6, width - 10, narrow ? 40 : 46)
  const maxSol = Math.max(0.000001, ...c.trades.map((t) => t.sol))
  const rOf = (x: number) => 2.6 + 4.4 * Math.sqrt(Math.max(0, x) / maxSol)
  const curve = scale.domain[0] < 0
  const plotBottom = TOP + rows.length * ROW + 2
  const height = plotBottom + (curve ? 18 : 4)
  const activeRow = active ? rows.findIndex((r) => r.wallet === active) : -1
  // The rows shrank under the keyboard's place (folded back to the first rows): it lets go.
  if (kbd != null && kbd >= rows.length) setKbd(null)
  if (tipRow != null && tipRow >= rows.length) setTipRow(null)
  const move = (i: number | null) => {
    const r = i == null ? undefined : rows[i]
    setKbd(r ? i : null)
    setTipRow(r ? i : null)
    onActive(r ? r.wallet : null)
  }
  const onKeyDown = (e: KeyboardEvent) => {
    const k = keyAct(e.key, kbd, rows.length)
    if (!k) return
    e.preventDefault()
    if (k.act === 'pick') {
      const r = rows[k.at]
      if (r) onPick(r.wallet)
    } else if (k.act === 'release') {
      e.stopPropagation()
      move(null)
    } else move(k.to)
  }
  const tipFor = (i: number): { title: string; rows: TipRow[] } | null => {
    const r = rows[i]
    const b = r && byWallet.get(r.wallet)
    if (!b) return null
    const ts = trades.get(b.wallet) ?? []
    return {
      title: short(b.wallet),
      rows: [
        { label: 'First buy', value: afterWords(b.firstS), color: fill(b.wallet), shape: 'rect' },
        { label: 'Buys · sells', value: `${b.buys} · ${b.sells}`, shape: 'none' },
        { label: 'SOL in · out', value: `${sol(b.solIn)} · ${sol(b.solOut)}`, shape: 'none' },
        ...(ts.length
          ? [{ label: 'Last swap shown', value: afterWords(ts[ts.length - 1].t), shape: 'none' as const }]
          : firstOnly.has(b.wallet)
            ? [{ label: 'Its swaps', value: c.tradesCut ? `past the ${shownSwaps} shown` : 'not listed', shape: 'none' as const }]
            : []),
      ],
    }
  }
  const tip = tipRow != null ? tipFor(tipRow) : null
  // Bands: consecutive rows of one group.
  const bands: { from: number; to: number; style: LineStyle }[] = []
  rows.forEach((r, i) => {
    const g = r.cluster?.group
    if (!g) return
    const style = groupStyle(g)
    const last = bands[bands.length - 1]
    if (last && last.to === i - 1 && rows[i - 1].cluster === r.cluster) last.to = i
    else bands.push({ from: i, to: i, style })
  })
  return (
    <section aria-label="The first minutes" data-testid="forensic-timeline" className="flex min-w-0 flex-col gap-3 rounded-[4px] border border-line bg-card p-4 sm:p-5">
      <div>
        <h2 className="text-base font-medium">The first minutes</h2>
        <p className="text-xs text-muted">
          Every swap of the wallets above, by seconds after graduation (stretched near the start{curve ? '; left of 0, on the bonding curve before it' : ''}). Filled: a buy; hollow: a sell; size: SOL{firstOnly.size ? '; a diamond: only when a wallet first bought, its swaps not drawn' : ''}. Wallets of a group sit together, marked at the left.
        </p>
      </div>
      <ul className="flex flex-wrap items-center gap-x-4 gap-y-1 text-xs text-muted" aria-hidden="true">
        <li className="flex items-center gap-1.5">
          <svg width="12" height="12">
            <circle cx="6" cy="6" r="4.5" fill="var(--c-text-2)" />
          </svg>
          Buy
        </li>
        <li className="flex items-center gap-1.5">
          <svg width="12" height="12">
            <circle cx="6" cy="6" r="4" fill="var(--c-surface)" stroke="var(--c-text-2)" strokeWidth="1.5" />
          </svg>
          Sell
        </li>
        {firstOnly.size > 0 && (
          <li className="flex items-center gap-1.5" data-testid="timeline-key-first-only">
            <svg width="12" height="12">
              <path d={diamond(6, 6, 4.2)} fill="var(--c-surface)" stroke="var(--c-text-2)" strokeWidth="1.3" />
            </svg>
            First buy only, no amount ({pastWords})
          </li>
        )}
      </ul>
      <div ref={box} className="relative min-w-0" onPointerLeave={() => (setTipRow(null), onActive(null))}>
        <svg
          width={width}
          height={height}
          viewBox={`0 0 ${width} ${height}`}
          role="group"
          aria-roledescription="timeline"
          aria-label={`Swaps of ${plural(rowsAll.length, 'wallet')} in the windows read, by seconds after graduation. Use the arrow keys to move between wallets and Enter to open one.`}
          tabIndex={0}
          onKeyDown={onKeyDown}
          onPointerDown={() => (pointer.current = true)}
          onPointerUp={() => (pointer.current = false)}
          onFocus={(e) => {
            if (e.target === e.currentTarget && kbd == null && !pointer.current) move(0)
          }}
          onBlur={(e) => {
            if (e.target === e.currentTarget && kbd != null) move(null)
          }}
          className="block max-w-full rounded-[3px] outline-none focus-visible:outline-2 focus-visible:outline-offset-2 focus-visible:outline-[var(--p-accent)]"
        >
          <CurveBand scale={scale} y0={TOP - 4} y1={plotBottom} />
          <g aria-hidden="true">
            {scale.ticks.map((t) => (
              <g key={t.t}>
                <line x1={t.x} x2={t.x} y1={TOP - 6} y2={plotBottom} stroke={t.t === 0 ? 'var(--c-axis)' : 'var(--c-grid)'} strokeWidth="1" />
                <text x={t.x} y={TOP - 10} textAnchor={tickAnchor(t.x, L, width)} fontSize="10" fill="var(--c-text-2)" className="num">
                  {t.label}
                </text>
              </g>
            ))}
          </g>
          {bands.map((b) => {
            const { stroke } = styleStroke(b.style)
            const y0 = TOP + b.from * ROW + 2
            const y1 = TOP + (b.to + 1) * ROW - 2
            // Only the owner's: a dotted band, as its line is dotted.
            return b.style === 'internal' ? (
              <line key={b.from} data-band={b.style} x1="1.5" x2="1.5" y1={y0} y2={y1} stroke={stroke} strokeWidth="3" strokeDasharray="2 2.5" aria-hidden="true" />
            ) : (
              <rect key={b.from} data-band={b.style} x="0" y={y0} width="3" height={y1 - y0} rx="1.5" fill={stroke} aria-hidden="true" />
            )
          })}
          {rows.map((r, i) => {
            const y = TOP + i * ROW + ROW / 2
            const on = i === activeRow
            const ts = trades.get(r.wallet) ?? []
            const f = fill(r.wallet)
            return (
              <g
                key={r.wallet}
                data-row={r.wallet}
                data-active={on ? 'true' : undefined}
                className="cursor-pointer"
                onPointerEnter={() => (setTipRow(i), onActive(r.wallet))}
                onClick={() => {
                  setKbd(i)
                  onPick(r.wallet)
                }}
              >
                <rect x="0" y={y - ROW / 2} width={width} height={ROW} fill={on ? 'var(--p-surface)' : 'transparent'} />
                <text x="8" y={y} dy="0.35em" fontSize="10" fill={on ? 'var(--c-text)' : 'var(--c-text-2)'} fontFamily="var(--font-mono)">
                  {short(r.wallet)}
                </text>
                {ts.map((t, j) => {
                  const rr = rOf(t.sol)
                  return t.side === 'buy' ? (
                    <circle key={j} cx={scale.x(t.t)} cy={y} r={rr} fill={f} stroke="var(--c-surface)" strokeWidth="1" />
                  ) : (
                    <circle key={j} cx={scale.x(t.t)} cy={y} r={Math.max(2.2, rr - 0.6)} fill="var(--c-surface)" stroke={f} strokeWidth="1.6" />
                  )
                })}
                {firstOnly.has(r.wallet) && <path data-first-only="true" d={diamond(scale.x(firstOnly.get(r.wallet)!), y)} fill="var(--c-surface)" stroke={f} strokeWidth="1.4" />}
              </g>
            )
          })}
        </svg>
        {tip && tipRow != null && rows[tipRow] && <Tooltip x={Math.min(width - 10, scale.x(trades.get(rows[tipRow].wallet)?.[0]?.t ?? firstOnly.get(rows[tipRow].wallet) ?? 0))} y={TOP + tipRow * ROW + ROW / 2} width={width} title={tip.title} rows={tip.rows} />}
        <Said>{tip ? `${tip.title}: ${tip.rows.map((r) => `${r.label} ${r.value}`).join(', ')}` : ''}</Said>
      </div>
      {rowsAll.length > ROWS_FIRST && (
        <button type="button" onClick={() => setAll(!all)} className="self-start text-xs text-muted underline underline-offset-2 hover:text-ink" data-testid="timeline-all">
          {all ? `Show the first ${ROWS_FIRST}` : `Show all ${rowsAll.length} wallets`}
        </button>
      )}
      {c.tradesCut && (
        <p className="text-xs text-muted" data-testid="timeline-cut">
          The earliest {shownSwaps} swaps are drawn
          {firstOnly.size > 0 ? `; for ${firstOnly.size === 1 ? 'the 1 wallet' : `the ${firstOnly.size} wallets`} whose swaps all come after them, only when each first bought (a diamond, no amount)` : ''}.
        </p>
      )}
      <ShowTable testId="timeline-table">
        <MiniTable
          head={['Wallet', 'When', 'Swap', 'SOL']}
          right={[3]}
          caption={c.trades.length > 300 ? `The first 300 of ${shownSwaps} swaps` : undefined}
          rows={[
            ...c.trades.slice(0, 300).map((t) => [<Addr key="a" a={t.wallet} />, afterWords(t.t), t.side === 'buy' ? 'buy' : 'sell', sol(t.sol)]),
            ...[...firstOnly].map(([w, t]) => [<Addr key="a" a={w} />, afterWords(t), `first buy only; ${pastWords}`, '–']),
          ]}
        />
      </ShowTable>
    </section>
  )
}

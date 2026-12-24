// The coordination scanner (Wallet Forensics' landing): the groups of the
// latest run without looking a wallet up first (GET …/forensics/scan), as
// cards: a small map of the members and their links, what kind of evidence
// joins them, how strongly, how many wallets, the coins two or more of them
// bought early together, the SOL they put in, and "Open group". Filters in
// one row: channel, tier, a family (chips with counts, under every other
// filter; the one picked always stays, with 0 when nothing matches, so it can
// be seen and turned off), the smallest size, the order. Six a page, so its
// first page is the landing's gallery.
// Moving-together groups come only when the brain shows them (validated, or
// to holders labelled "Not yet validated" when the owner allows it; the owner
// sees them all, marked). Facts only: an order is never a ranking of who did
// wrong, and there is nothing to follow or copy.
import { useState } from 'react'
import { Notice } from '../../components/ui'
import { coinHref, familyChips, familyLabel, groupHref, isGroupId, plural, scanFrom, scanHref, scanOf, scanPath, settle, short, sol, SCAN_DEFAULTS, tierLabel, type Group, type Scan, type ScanChannel, type ScanFilters, type ScanSort, type Tier } from './forensics'
import { groupStyle, lineStrokes, lineWidth, pairsOfLinks, ringPlaces, segment, ROLE_FILL } from './graph'
import { roleClass } from './forensics'
import { useAnswer } from './useAnswer'
import { Segmented } from './controls'
import { ChannelLegend, FamilyIcon, LineChip, Marks, StrengthBars } from './vocab'

const SORTS: { v: ScanSort; label: string }[] = [
  { v: 'strength', label: 'Strongest evidence first' },
  { v: 'size', label: 'Most wallets first' },
  { v: 'coins', label: 'Most coins together first' },
  { v: 'recent', label: 'Most recent first' },
]
const SIZES = [2, 3, 4, 5, 8]

const select = 'rounded-[3px] border border-line bg-bg px-2 py-1 text-xs'

/** `part`: the filters, as the page's link gives them. */
export function Scanner({ part }: { part: string }) {
  const f = scanFrom(part)
  const got = useAnswer(scanPath(f), scanOf)
  // The family chips stay while the next page loads (the last answer's counts), so the row doesn't jump.
  const [last, setLast] = useState<{ got: typeof got; families: Scan['families'] }>({ got: null, families: [] })
  if (got !== last.got) setLast({ got, families: got?.kind === 'ok' ? got.v.families : last.families })
  const s = got?.kind === 'ok' ? got.v : null
  const families = familyChips(s?.families ?? last.families, f.family)
  const set = (x: Partial<ScanFilters>) => settle(scanHref({ ...f, ...x, offset: 'offset' in x ? (x.offset ?? 0) : 0 }))
  const filtered = f.channel !== SCAN_DEFAULTS.channel || f.tier !== SCAN_DEFAULTS.tier || f.family !== SCAN_DEFAULTS.family || f.minSize !== SCAN_DEFAULTS.minSize
  const unvalidated = !!s && (s.behaviour.unvalidated || s.items.some((g) => groupStyle(g) === 'unvalidated'))
  const internal = !!s && s.items.some((g) => groupStyle(g) === 'internal')
  return (
    <section aria-label="Coordination scanner" data-testid="forensics-scanner" className="flex min-w-0 flex-col gap-3 rounded-[4px] border border-line bg-card p-4 sm:p-5">
      <div>
        <h2 className="text-base font-medium">Groups the brain found</h2>
        <p className="mt-0.5 max-w-[72ch] text-sm text-muted">Wallets joined by a paper trail, and wallets moving together, across every graduate read. Filter them, then open a group to see its coins and links.</p>
      </div>
      <ChannelLegend unvalidated={unvalidated} internal={internal} />
      <div className="flex flex-col gap-2" data-testid="scan-filters">
        <div className="flex flex-wrap items-center gap-2">
          <Segmented<ScanChannel>
            label="Which links"
            testId="scan-channel"
            value={f.channel}
            onChange={(channel) => set({ channel, family: null })}
            options={[
              { v: 'all', label: 'All' },
              { v: 'ownership', label: 'Paper trail' },
              { v: 'coordination', label: 'Moving together' },
            ]}
          />
          <label className="flex items-center gap-1.5 text-xs text-muted">
            <span>Tier</span>
            <select className={select} value={f.tier ?? ''} onChange={(e) => set({ tier: (e.target.value || null) as Tier | null })} data-testid="scan-tier">
              <option value="">Any</option>
              <option value="signed">{tierLabel('signed')}</option>
              <option value="paper_trail">{tierLabel('paper_trail')}</option>
              <option value="behaviour">{tierLabel('behaviour')}</option>
            </select>
          </label>
          <label className="flex items-center gap-1.5 text-xs text-muted">
            <span>Size</span>
            <select className={select} value={f.minSize} onChange={(e) => set({ minSize: Number(e.target.value) })} data-testid="scan-size">
              {SIZES.map((n) => (
                <option key={n} value={n}>
                  {n}+ wallets
                </option>
              ))}
            </select>
          </label>
          <label className="flex items-center gap-1.5 text-xs text-muted">
            <span>Order</span>
            <select className={select} value={f.sort} onChange={(e) => set({ sort: e.target.value as ScanSort })} data-testid="scan-sort">
              {SORTS.map((o) => (
                <option key={o.v} value={o.v}>
                  {o.label}
                </option>
              ))}
            </select>
          </label>
        </div>
        {families.length > 0 && (
          <div className="flex flex-wrap gap-1.5" role="group" aria-label="Kind of evidence" data-testid="scan-families">
            {families.map((x) => {
              const on = f.family === x.family
              return (
                <button
                  key={x.family}
                  type="button"
                  aria-pressed={on}
                  data-family={x.family}
                  onClick={() => set({ family: on ? null : x.family })}
                  className={`inline-flex items-center gap-1.5 rounded-full border px-2 py-0.5 text-xs ${on ? 'border-ink text-ink' : 'border-line text-muted hover:bg-surface'}`}
                >
                  <FamilyIcon family={x.family} size={12} decorative />
                  {familyLabel(x.family)}
                  <span className="num">{x.groups}</span>
                </button>
              )
            })}
          </div>
        )}
      </div>
      {s?.behaviour.words && (
        <p data-testid="forensics-validating" className="rounded-[4px] border border-line bg-surface px-3 py-2 text-xs">
          {s.behaviour.words}
        </p>
      )}
      {!got ? (
        <div className="grid gap-3 sm:grid-cols-2 lg:grid-cols-3" data-state="loading" aria-label="Loading">
          {Array.from({ length: Math.min(6, f.limit) }, (_, i) => (
            <div key={i} className="h-56 rounded-[4px] bg-surface" />
          ))}
        </div>
      ) : got.kind === 'error' ? (
        <Notice state="error">{got.words}</Notice>
      ) : got.kind === 'none' ? (
        <Notice state="empty">{got.words}</Notice>
      ) : s && s.items.length === 0 ? (
        <div className="flex flex-col items-start gap-2" data-testid="scan-empty">
          <Notice state="empty">No group matches these filters in the latest run.</Notice>
          {filtered && (
            <button type="button" className="rounded-[3px] border border-line px-2 py-1 text-xs hover:bg-surface" onClick={() => settle(scanHref({ ...SCAN_DEFAULTS, sort: f.sort }))} data-testid="scan-clear">
              Clear filters
            </button>
          )}
        </div>
      ) : (
        s && (
          <>
            <ul className="grid gap-3 sm:grid-cols-2 lg:grid-cols-3" data-testid="scan-results" data-total={s.total}>
              {s.items.map((g) => (
                <ScanCard key={g.id} g={g} />
              ))}
            </ul>
            <Pager total={s.total} offset={f.offset} limit={f.limit} onOffset={(offset) => set({ offset })} />
            {s.notes
              .filter((n) => n !== s.behaviour.words && !/coordination, not ownership/i.test(n))
              .map((n) => (
                <p key={n} className="text-xs text-muted">
                  {n}
                </p>
              ))}
          </>
        )
      )}
    </section>
  )
}

function Pager({ total, offset, limit, onOffset }: { total: number; offset: number; limit: number; onOffset: (o: number) => void }) {
  if (total <= limit && offset === 0) return <p className="text-xs text-muted">{plural(total, 'group')}</p>
  const to = Math.min(total, offset + limit)
  return (
    <nav aria-label="Pages" className="flex flex-wrap items-center gap-3 text-xs" data-testid="scan-pager">
      <span className="text-muted">
        {offset + 1}–{to} of {total.toLocaleString('en-US')}
      </span>
      <button type="button" className="rounded-[3px] border border-line px-2 py-1 hover:bg-surface disabled:opacity-50" disabled={offset === 0} onClick={() => onOffset(Math.max(0, offset - limit))}>
        ← Previous
      </button>
      <button type="button" className="rounded-[3px] border border-line px-2 py-1 hover:bg-surface disabled:opacity-50" disabled={to >= total} onClick={() => onOffset(offset + limit)}>
        Next →
      </button>
    </nav>
  )
}

function ScanCard({ g }: { g: Group }) {
  const style = groupStyle(g)
  return (
    <li
      data-group={g.id}
      data-kind={g.kind}
      data-tier={g.tier ?? undefined}
      data-unvalidated={g.unvalidated ? 'yes' : undefined}
      data-internal={g.internal ? 'yes' : undefined}
      className={`flex min-w-0 flex-col gap-2 rounded-[4px] border p-3 ${style === 'unvalidated' ? 'border-dashed' : style === 'internal' ? 'border-dotted' : ''}`}
      style={{ borderColor: style === 'unvalidated' ? 'var(--fx-unval)' : style === 'internal' ? 'var(--fx-coord)' : 'var(--p-line)' }}
    >
      <div className="flex flex-wrap items-center justify-between gap-2">
        <LineChip style={style} />
        <Marks internal={g.internal} unvalidated={g.unvalidated} />
      </div>
      <MiniMap g={g} />
      <div className="flex flex-wrap items-center gap-x-3 gap-y-1 text-xs text-muted">
        {g.families.slice(0, 3).map((f) => (
          <span key={f} className="inline-flex items-center gap-1">
            <FamilyIcon family={f} size={13} decorative />
            {familyLabel(f)}
          </span>
        ))}
        {g.families.length > 3 && <span>+{g.families.length - 3}</span>}
        <StrengthBars strength={g.strength} word />
      </div>
      <p className="text-xs text-muted">
        {plural(g.size, 'wallet')}
        {g.coinsTogether == null ? '' : g.coinsTogether > 0 ? ` · ${plural(g.coinsTogether, 'coin')} together` : ' · no coin bought together in the windows read'}
        {g.solIn != null && g.solIn > 0 ? ` · ${sol(g.solIn)} SOL in` : ''}
      </p>
      {g.coinList.length > 0 && (
        <p className="flex flex-wrap gap-x-2 gap-y-1 text-xs">
          {g.coinList.slice(0, 5).map((c) => (
            <a key={c.mint} href={coinHref(c.mint)} className={c.symbol ? '' : 'num font-mono'}>
              {c.symbol ? `$${c.symbol}` : short(c.mint)}
            </a>
          ))}
        </p>
      )}
      {isGroupId(g.id) && (
        <a href={groupHref(g.id)} className="mt-auto text-sm" data-testid="open-group">
          Open group →
        </a>
      )}
    </li>
  )
}

/** A card's small map: the members on a ring (sized by their early SOL, coloured by role when known), their links
 * in the vocabulary. A picture only: the card's words say the same. */
export function MiniMap({ g, height = 104 }: { g: Group; height?: number }) {
  const W = 260
  const info = new Map(g.membersInfo.map((m) => [m.wallet, m]))
  const ids = (g.membersInfo.length ? g.membersInfo.map((m) => m.wallet) : g.members).slice(0, 16)
  const maxSol = Math.max(0.000001, ...g.membersInfo.map((m) => m.solIn ?? 0))
  const r = (id: string) => {
    const x = info.get(id)?.solIn
    const base = ids.length > 8 ? 4.5 : 6.5
    return x == null ? base : base + 5 * Math.sqrt(Math.max(0, x) / maxSol)
  }
  const R = ids.length <= 2 ? 0 : height / 2 - 15
  const placed = ids.length === 2 ? [{ id: ids[0], x: W / 2 - 48, y: height / 2, r: r(ids[0]) }, { id: ids[1], x: W / 2 + 48, y: height / 2, r: r(ids[1]) }] : ringPlaces(ids, W / 2, height / 2, R, r)
  const at = new Map(placed.map((p) => [p.id, p]))
  const pairs = pairsOfLinks(g.links).filter((p) => at.has(p.a) && at.has(p.b))
  return (
    <svg viewBox={`0 0 ${W} ${height}`} width="100%" height={height} aria-hidden="true" className="block" data-testid="mini-map">
      {pairs.map((p) => {
        const seg = segment(at.get(p.a)!, at.get(p.b)!)
        if (!seg) return null
        return lineStrokes(p.style, lineWidth(p.strength) * 0.8).map((s, i) => <line key={`${p.key}${i}`} {...seg} {...s} strokeLinecap={s.strokeDasharray ? 'butt' : 'round'} />)
      })}
      {placed.map((p) => {
        const role = info.get(p.id)?.role
        return <circle key={p.id} cx={p.x} cy={p.y} r={p.r} fill={role ? ROLE_FILL[roleClass(role)] : 'var(--fx-other)'} stroke="var(--c-surface)" strokeWidth="1.5" />
      })}
    </svg>
  )
}

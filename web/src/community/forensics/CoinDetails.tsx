// A coin's details, folded under its map: what was read, the first minutes on
// a timeline, its groups, who the filters left out, who holds it now (the
// ownership map), every early buyer as a table, and the answer's notes. Built
// only once opened.
import { useMemo, useState } from 'react'
import { StatTile } from '../../components/ui'
import type { DrawLink } from '../ownership/BubbleMap'
import { OwnershipMap } from '../ownership/OwnershipMap'
import { Section } from '../developers/parts'
import { afterWords, coinPath, plural, roleClass, roleLabel, rolesLeftOut, short, sol, tierLabel, typeLabel, windowLabel, type Coin } from './forensics'
import { clustersOf, lineStrokes, orderGroups, pairsOfLinks, ROLE_FILL } from './graph'
import { GroupChip, MiniTable } from './controls'
import { Behaviour, Notes } from './page'
import { Addr } from './proof'
import { Timeline } from './Timeline'
import { FamilyIcon, RoleLegend } from './vocab'

/** The ownership map's links (`ownership/1`) in the section's vocabulary: transfers, funders, fee payers and the
 * creator are a paper trail; buying together and identical balances are moving together. Certain ones thicker. */
const ownershipDrawLink: DrawLink = (p, seg, on) => {
  const coord = p.links.every((l) => l.type === 'bundle' || l.type === 'split')
  const width = (p.strength === 'certain' ? 2.2 : 1.3) + (on ? 0.8 : 0)
  return lineStrokes(coord ? 'coord' : 'paper', width).map((s, i) => <line key={i} {...seg} {...s} strokeLinecap={s.strokeDasharray ? 'butt' : 'round'} />)
}

export function CoinDetails({ c, onPick }: { c: Coin; onPick: (wallet: string) => void }) {
  const [open, setOpen] = useState(false)
  return (
    <details className="group rounded-[4px] border border-line bg-card" data-testid="coin-details" onToggle={(e) => setOpen(e.currentTarget.open)}>
      <summary className="cursor-pointer list-none px-5 py-3.5 font-medium">
        <span className="mr-2 inline-block text-muted transition-transform group-open:rotate-90" aria-hidden="true">
          ›
        </span>
        Details
        <span className="ml-2 text-sm font-normal text-muted">Timeline, groups, who holds it now, tables</span>
      </summary>
      {open && <Body c={c} onPick={onPick} />}
    </details>
  )
}

function Body({ c, onPick }: { c: Coin; onPick: (wallet: string) => void }) {
  const [active, setActive] = useState<string | null>(null)
  const groups = useMemo(() => orderGroups([...c.groups.ownership, ...c.groups.coordination]), [c])
  const clusters = useMemo(() => clustersOf(c.buyers, groups, c.edges), [c.buyers, groups, c.edges])
  const pairs = useMemo(() => pairsOfLinks(c.edges), [c.edges])
  const role = useMemo(() => new Map(c.buyers.map((b) => [b.wallet, b.role])), [c.buyers])
  const shown = c.behaviour.shown || c.groups.coordination.length > 0
  return (
    <div className="flex flex-col gap-5 border-t border-line p-3 sm:p-5">
      <div className="flex flex-col gap-1 text-xs">
        <p className="flex flex-wrap items-center gap-3">
          <span className="num font-mono break-all">{c.mint}</span>
          <a href={`#/check/${c.mint}`}>Check this coin</a>
        </p>
        <ul className="flex flex-wrap gap-x-3 gap-y-1 text-muted" data-testid="forensics-coverage" aria-label="What was read">
          {c.coverage.windows.length === 0 ? (
            <li>No window planned for this coin.</li>
          ) : (
            c.coverage.windows.map((x) => (
              <li key={x.kind} data-state={x.state}>
                {windowLabel(x)}
              </li>
            ))
          )}
        </ul>
      </div>
      {c.coverage.read && (
        <section aria-label="Its early buying" className="grid grid-cols-2 gap-3 md:grid-cols-4">
          <StatTile label="Wallets that bought early" value={(c.earlyBuying.wallets ?? 0).toLocaleString('en-US')} />
          <StatTile label="SOL they put in" value={sol(c.earlyBuying.sol ?? 0)} />
          <StatTile label="Groups with a paper trail" value={c.groups.ownership.length.toLocaleString('en-US')} />
          <StatTile label="Moving together" value={shown ? c.groups.coordination.length.toLocaleString('en-US') : '–'} note={shown ? undefined : 'being validated'} />
        </section>
      )}
      <LeftOut c={c} />
      <Behaviour words={c.behaviour.shown ? null : c.behaviour.words} />
      {c.buyers.length > 0 && (
        <>
          <RoleLegend ring={false} creator={false} />
          <Timeline c={c} clusters={clusters} fill={(w) => ROLE_FILL[roleClass(role.get(w) ?? '')]} active={active} onActive={setActive} onPick={onPick} />
        </>
      )}
      {groups.length > 0 && (
        <Section title="Groups among its early buyers" note="Groups seen across several coins. Open one for its members and the coins they bought together.">
          <ul className="flex flex-wrap gap-x-5 gap-y-2" data-testid="forensics-coin-groups">
            {groups.map((g) => (
              <li key={g.id} className="flex flex-wrap items-center gap-x-3 gap-y-1">
                <GroupChip g={g} />
                {g.earlyBuyingPct != null && (
                  <span className="text-xs text-muted">
                    {plural(g.membersHere ?? 0, 'member')}, {g.earlyBuyingPct}% of its early buying
                  </span>
                )}
              </li>
            ))}
          </ul>
        </Section>
      )}
      <Section title="Who holds it now" note="Today’s largest holders, sized by their share of the supply.">
        <OwnershipMap coin={c.mint} stored drawLink={ownershipDrawLink} />
      </Section>
      {c.buyers.length > 0 && (
        <details data-testid="forensic-map-table">
          <summary className="cursor-pointer text-sm text-muted">The map as tables</summary>
          <div className="mt-3 flex flex-col gap-4">
            <MiniTable caption="The early buyers" head={['Wallet', 'Role', 'SOL in', 'SOL out', 'First buy', 'Groups']} right={[2, 3, 5]} rows={c.buyers.map((b) => [<Addr key="a" a={b.wallet} />, `${roleLabel(b.role)}${b.leftOut ? ' (left out)' : ''}${b.creator ? ', creator' : ''}`, sol(b.solIn), sol(b.solOut), afterWords(b.firstS), String(b.groups.length)])} />
            {pairs.length > 0 && (
              <MiniTable
                caption="The links among them"
                head={['Wallets', 'Link', 'Kind', 'Strength']}
                rows={pairs.flatMap((p) =>
                  p.links.map((l, i) => [
                    <span key="w" className="num font-mono">
                      {short(p.a)} · {short(p.b)}
                    </span>,
                    <span key={`t${i}`} className="inline-flex items-center gap-1">
                      <FamilyIcon family={l.family} size={12} />
                      {typeLabel(l.type)}
                    </span>,
                    tierLabel(l.tier),
                    l.strength,
                  ]),
                )}
              />
            )}
          </div>
        </details>
      )}
      <Notes notes={c.notes} json={coinPath(c.mint)} shown={c.behaviour.words} />
    </div>
  )
}

/** Who the filters left out of the behaviour tests among its early buyers, and their share of the early SOL; a role
 * the brain tags but keeps in the tests (a trading app's common settings: its links are only capped) under its own
 * heading. */
function LeftOut({ c }: { c: Coin }) {
  const { out, kept } = rolesLeftOut(c.earlyBuying.roles)
  if (!out.length && !kept.length) return null
  const row = (r: (typeof out)[number]) => (
    <span key={r.role} data-role={r.role}>
      {roleLabel(r.role)} {r.wallets} ({r.pct}% of the early SOL)
    </span>
  )
  return (
    <div className="flex flex-col gap-1 text-xs text-muted" data-testid="forensics-coin-roles">
      {out.length > 0 && (
        <p className="flex flex-wrap gap-x-3 gap-y-1" data-testid="roles-left-out">
          <span>Left out of the behaviour tests:</span>
          {out.map(row)}
        </p>
      )}
      {kept.length > 0 && (
        <p className="flex flex-wrap gap-x-3 gap-y-1" data-testid="roles-kept">
          <span>Other roles among them:</span>
          {kept.map(row)}
        </p>
      )}
    </div>
  )
}

// A group's page (#/forensics/group/<id>, GET …/forensics/group/<id>): one
// line on what joins it, its members as a bubble map (LinkMap.tsx), the coins two or more of them bought early
// together (one row per coin, each member's first buy a dot, so how close
// together they bought shows), and its links as one-line rows whose proof
// opens in the drawer. A moving-together group is coordination, never
// ownership; one shown before it is validated says so.
import { useMemo, useState } from 'react'
import { Notice } from '../../components/ui'
import { Section } from '../developers/parts'
import { Said, Tooltip } from '../ask/charts/common'
import { useWidth, type TipRow } from '../ask/charts/hooks'
import { afterWords, coinHref, groupAnswerOf, groupHref, groupPath, plural, roleClass, roleLabel, settle, short, sol, typeLabel, walletHref, type GroupAnswer, type GroupCoin, type Link } from './forensics'
import { groupStyle, pairsOfLinks, ROLE_FILL, tickAnchor, timeScale } from './graph'
import { CopyLink } from './CopyLink'
import { LinkMap } from './LinkMap'
import { Drawer } from './Drawer'
import { Addr, LinkProof, PairProof } from './proof'
import { CurveBand, MiniTable, ShowTable } from './controls'
import { Behaviour, Frame, Notes } from './page'
import { useAnswer } from './useAnswer'
import { ErrorBadge, FamilyIcon, FamilyIcons, LineChip, Marks, StrengthBars } from './vocab'

/** A group answer lists a page of its links (20; 200 for the owner or a deep key): a full page may have more. */
const LINK_PAGES = [20, 200]
const LINKS_FIRST = 6

type Pick = { kind: 'wallet'; wallet: string } | { kind: 'pair'; key: string } | { kind: 'link'; i: number } | null

export function GroupPage({ id, view }: { id: string; view: 'money' | 'together' | null }) {
  const got = useAnswer(groupPath(id), groupAnswerOf)
  const a = got?.kind === 'ok' ? got.v : null
  const g = a?.group
  const title = g ? `${g.kind === 'ownership' ? 'Paper trail' : 'Moving together'}: ${plural(g.size, 'wallet')}` : `Group ${id.slice(0, 8)}`
  return (
    <Frame title={title} note={a?.headline || g?.words} got={got}>
      {a && <GroupBody a={a} view={view} />}
    </Frame>
  )
}

function GroupBody({ a, view }: { a: GroupAnswer; view: 'money' | 'together' | null }) {
  const g = a.group
  const [active, setActive] = useState<string | null>(null)
  const [pick, setPick] = useState<Pick>(null)
  const [allLinks, setAllLinks] = useState(false)
  const pairs = useMemo(() => pairsOfLinks(g.links), [g.links])
  const style = groupStyle(g)
  const info = useMemo(() => new Map(a.membersInfo.map((m) => [m.wallet, m])), [a.membersInfo])
  const members = useMemo(() => (a.membersInfo.length ? a.membersInfo.map((m) => m.wallet) : g.members), [a.membersInfo, g.members])
  return (
    <div className="flex flex-col gap-6" data-testid="forensics-group" data-group={g.id} data-kind={g.kind} data-unvalidated={g.unvalidated ? 'yes' : undefined} data-internal={a.internal ? 'yes' : undefined}>
      <p className="flex flex-wrap items-center gap-x-3 gap-y-1.5 text-sm" data-testid="group-summary">
        <LineChip style={style} />
        <StrengthBars strength={g.strength} word />
        <FamilyIcons families={g.families} />
        <span className="text-muted">{plural(g.size, 'wallet')}</span>
        {a.coins.length > 0 && <span className="text-muted">{plural(g.coinsTogether ?? a.coins.length, 'coin')} together</span>}
        {g.robustnessWords && <span className="text-muted">{g.robustnessWords}</span>}
        <Marks internal={g.internal} unvalidated={g.unvalidated} />
        <span className="num font-mono text-xs text-muted" title="Its id: the same members give the same id in every run">
          {g.id}
        </span>
        <CopyLink href={groupHref(g.id, view)} />
      </p>
      <Behaviour words={a.behaviour.words} />
      <Section title="Its members">
        <LinkMap view={view} onView={(v) => settle(groupHref(g.id, v))} wallets={members} links={g.links} seed={g.id} info={info} onWallet={(w) => setPick({ kind: 'wallet', wallet: w })} testId="group-map" />
        <ShowTable testId="group-members-table">
          <MiniTable
            head={['Wallet', 'Role', 'SOL in', 'Median first buy', 'Coins']}
            right={[2, 4]}
            rows={members.map((m) => {
              const x = info.get(m)
              return [<Addr key="a" a={m} />, x?.role ? roleLabel(x.role) : '–', x?.solIn != null ? sol(x.solIn) : '–', afterWords(x?.firstS ?? null), x?.coins != null ? String(x.coins) : '–']
            })}
          />
        </ShowTable>
      </Section>
      <Section title="Coins they bought together" note="Each coin two or more of them bought in its first minutes: every member’s first buy, by seconds after graduation.">
        {a.coins.length === 0 ? <Notice state="empty">No graduate read where two or more of them bought early.</Notice> : <CoinRows coins={a.coins} info={info} active={active} onActive={setActive} onPick={(w) => setPick({ kind: 'wallet', wallet: w })} />}
        {a.coverage && <p className="text-xs text-muted">{a.coverage}</p>}
      </Section>
      <Section title="The links joining them" note="One line each; open one for its evidence, what else could explain it and its error rate.">
        {g.links.length === 0 ? (
          <Notice state="empty">No link listed.</Notice>
        ) : (
          <>
            <ul className="flex flex-col" data-testid="group-links">
              {(allLinks ? g.links : g.links.slice(0, LINKS_FIRST)).map((l, i) => (
                <LinkRow key={`${l.a}${l.b}${l.type}${i}`} l={l} onWhy={() => setPick({ kind: 'link', i })} />
              ))}
            </ul>
            {g.links.length > LINKS_FIRST && (
              <button type="button" onClick={() => setAllLinks(!allLinks)} className="self-start text-xs text-muted underline underline-offset-2 hover:text-ink">
                {allLinks ? 'Show fewer' : `Show all ${g.links.length}`}
              </button>
            )}
            {LINK_PAGES.includes(g.links.length) && <p className="text-xs text-muted">The first {g.links.length} of its links, the strongest first.</p>}
          </>
        )}
      </Section>
      <Notes notes={a.notes} json={groupPath(g.id)} shown={a.behaviour.words} />
      {pick?.kind === 'link' && g.links[pick.i] && (
        <Drawer title={typeLabel(g.links[pick.i].type)} kind="link" onClose={() => setPick(null)}>
          <ul>
            <LinkProof l={g.links[pick.i]} />
          </ul>
        </Drawer>
      )}
      {pick?.kind === 'pair' &&
        (() => {
          const p = pairs.find((x) => x.key === pick.key)
          return p ? (
            <Drawer title={`${short(p.a)} and ${short(p.b)}`} kind="pair" onClose={() => setPick(null)}>
              <PairProof links={p.links} />
            </Drawer>
          ) : null
        })()}
      {pick?.kind === 'wallet' && (
        <Drawer title={`Wallet ${short(pick.wallet)}`} kind="wallet" onClose={() => setPick(null)}>
          <MemberCard wallet={pick.wallet} a={a} onPair={(key) => setPick({ kind: 'pair', key })} />
        </Drawer>
      )}
    </div>
  )
}

function LinkRow({ l, onWhy }: { l: Link; onWhy: () => void }) {
  return (
    <li data-link={l.type} data-channel={l.channel} data-unvalidated={l.unvalidated ? 'yes' : undefined} className="flex flex-wrap items-center gap-x-3 gap-y-1 border-b border-line/60 py-2 last:border-b-0">
      <span className="flex items-center gap-1.5">
        <FamilyIcon family={l.family} />
        <span className="font-medium">{typeLabel(l.type)}</span>
      </span>
      <span className="num font-mono text-xs text-muted">
        {short(l.a)} · {short(l.b)}
      </span>
      <StrengthBars strength={l.strength} />
      <ErrorBadge rate={l.errorRate} />
      <Marks internal={l.internal} unvalidated={l.unvalidated} />
      <button type="button" onClick={onWhy} className="ml-auto rounded-[3px] border border-line px-2 py-0.5 text-xs hover:bg-surface">
        Why
      </button>
    </li>
  )
}

/** One row per coin: each member's first buy as a dot on the shared time axis, and how close together they bought. */
function CoinRows({ coins, info, active, onActive, onPick }: { coins: GroupCoin[]; info: Map<string, GroupAnswer['membersInfo'][number]>; active: string | null; onActive: (w: string | null) => void; onPick: (w: string) => void }) {
  const [box, measured] = useWidth<HTMLDivElement>()
  const [tip, setTip] = useState<{ x: number; y: number; title: string; rows: TipRow[] } | null>(null)
  const width = Math.max(300, measured || 640)
  const L = width < 520 ? 76 : 96
  const ts = coins.flatMap((c) => c.members.flatMap((m) => (m.firstS != null ? [m.firstS] : [])))
  const scale = timeScale([Math.min(0, ...ts), Math.max(60, ...ts)], L + 8, width - 12, width < 520 ? 40 : 46)
  const ROWH = 30
  const TOP = 20
  const curve = scale.domain[0] < 0
  const plotBottom = TOP + coins.length * ROWH + 2
  const height = plotBottom + (curve ? 16 : 2)
  const maxSol = Math.max(0.000001, ...coins.flatMap((c) => c.members.map((m) => m.solIn)))
  return (
    <div className="flex min-w-0 flex-col gap-2" data-testid="group-coins">
      <div ref={box} className="relative min-w-0" onPointerLeave={() => (setTip(null), onActive(null))}>
        <svg width={width} height={height} viewBox={`0 0 ${width} ${height}`} role="img" aria-label={`First buys of the group's members in ${plural(coins.length, 'coin')}, by seconds after graduation.`} className="block max-w-full">
          <CurveBand scale={scale} y0={TOP - 4} y1={plotBottom} />
          {scale.ticks.map((t) => (
            <g key={t.t} aria-hidden="true">
              <line x1={t.x} x2={t.x} y1={TOP - 4} y2={plotBottom} stroke={t.t === 0 ? 'var(--c-axis)' : 'var(--c-grid)'} />
              <text x={t.x} y={TOP - 8} textAnchor={tickAnchor(t.x, L, width)} fontSize="10" fill="var(--c-text-2)">
                {t.label}
              </text>
            </g>
          ))}
          {coins.map((c, i) => {
            const y = TOP + i * ROWH + ROWH / 2
            const f = c.members.flatMap((m) => (m.firstS != null ? [m.firstS] : []))
            const spread = f.length >= 2 ? Math.max(...f) - Math.min(...f) : null
            return (
              <g key={c.mint} data-coin={c.mint}>
                <a href={coinHref(c.mint)}>
                  <text x="0" y={y - 3} fontSize="11.5" fill="var(--p-accent)">
                    {c.symbol ? `$${c.symbol}` : short(c.mint)}
                  </text>
                </a>
                {spread != null && (
                  <text x="0" y={y + 10} fontSize="9.5" fill="var(--c-text-2)">
                    {spread < 1 ? 'within a second' : `within ${spread < 90 ? `${Math.round(spread)} s` : `${Math.round(spread / 60)} min`}`}
                  </text>
                )}
                <line x1={L + 8} x2={width - 12} y1={y} y2={y} stroke="var(--c-grid)" />
                {c.members.map((m) => {
                  if (m.firstS == null) return null
                  const x = scale.x(m.firstS)
                  const rr = 3.2 + 4 * Math.sqrt(m.solIn / maxSol)
                  const role = info.get(m.wallet)?.role
                  const on = active === m.wallet
                  return (
                    <g
                      key={m.wallet}
                      data-member={m.wallet}
                      data-active={on ? 'true' : undefined}
                      className="cursor-pointer"
                      opacity={active && !on ? 0.35 : 1}
                      onPointerEnter={() => {
                        onActive(m.wallet)
                        setTip({ x, y, title: short(m.wallet), rows: [{ label: 'First buy', value: afterWords(m.firstS), shape: 'none' }, { label: 'SOL in', value: sol(m.solIn), shape: 'none' }, { label: 'Sells', value: String(m.sells), shape: 'none' }] })
                      }}
                      onClick={() => onPick(m.wallet)}
                    >
                      <circle cx={x} cy={y} r={rr + 4} fill="transparent" />
                      <circle cx={x} cy={y} r={rr} fill={role ? ROLE_FILL[roleClass(role)] : 'var(--fx-other)'} stroke="var(--c-surface)" strokeWidth="1.3" />
                      {on && <circle cx={x} cy={y} r={rr + 2.5} fill="none" stroke="var(--p-ink)" strokeWidth="1.6" />}
                    </g>
                  )
                })}
              </g>
            )
          })}
        </svg>
        {tip && <Tooltip x={tip.x} y={tip.y} width={width} title={tip.title} rows={tip.rows} />}
        <Said>{tip ? `${tip.title}: ${tip.rows.map((r) => `${r.label} ${r.value}`).join(', ')}` : ''}</Said>
      </div>
      <ShowTable testId="group-coins-table">
        <MiniTable
          head={['Coin', 'Wallet', 'First buy', 'SOL in', 'Sells']}
          right={[3, 4]}
          rows={coins.flatMap((c) => c.members.map((m) => [<a key="c" href={coinHref(c.mint)}>{c.symbol ? `$${c.symbol}` : short(c.mint)}</a>, <Addr key="w" a={m.wallet} />, afterWords(m.firstS), sol(m.solIn), String(m.sells)]))}
        />
      </ShowTable>
    </div>
  )
}

function MemberCard({ wallet, a, onPair }: { wallet: string; a: GroupAnswer; onPair: (key: string) => void }) {
  const x = a.membersInfo.find((m) => m.wallet === wallet)
  const pairs = pairsOfLinks(a.group.links).filter((p) => p.a === wallet || p.b === wallet)
  return (
    <div className="flex flex-col gap-3" data-testid="member-card" data-wallet={wallet}>
      {x && (
        <dl className="grid grid-cols-[auto_1fr] gap-x-6 gap-y-1 text-xs">
          <dt className="text-muted">Role</dt>
          <dd>{x.role ? roleLabel(x.role) : '–'}</dd>
          <dt className="text-muted">SOL in (these coins)</dt>
          <dd className="num">{x.solIn != null ? sol(x.solIn) : '–'}</dd>
          <dt className="text-muted">Median first buy</dt>
          <dd>{afterWords(x.firstS)}</dd>
          <dt className="text-muted">Coins together</dt>
          <dd className="num">{x.coins ?? '–'}</dd>
        </dl>
      )}
      {pairs.length > 0 && (
        <ul className="flex flex-col gap-1">
          {pairs.map((p) => (
            <li key={p.key}>
              <button type="button" onClick={() => onPair(p.key)} className="flex w-full flex-wrap items-center gap-2 rounded-[3px] border border-line px-2 py-1.5 text-left text-xs hover:bg-surface">
                <span className="num font-mono">{short(p.a === wallet ? p.b : p.a)}</span>
                <FamilyIcons families={p.links.map((l) => l.family)} size={12} />
                <StrengthBars strength={p.strength} />
                <span className="ml-auto text-muted">Why →</span>
              </button>
            </li>
          ))}
        </ul>
      )}
      <a href={walletHref(wallet)} className="text-sm">
        Open wallet {short(wallet)} →
      </a>
    </div>
  )
}

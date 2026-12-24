// The Stakers tab: every wallet staking in the site's pools, read from Solana
// by the brain (GET /api/community/stakers), heaviest first. A table on wide
// screens, one card per wallet on phones; the holder's own row marked; a box
// to find a wallet. Stakes and weight only: how anyone voted stays private.
import { useMemo, useState } from 'react'
import { Badge, Notice } from '../components/ui'
import { cantLoad } from '../states'
import { communityApi } from './api'
import { TOKEN, dayTime, percent, tokensFull, tokensShort, type CommunityOn } from './community'
import { useLoad } from './hooks'
import { concentrationLine, findStakers, poolWords, roundWords, whoIs, type StakerRow, type Stakers } from './stakers'
import { AddressLink, Card, ShareBar, Tag, input, plain } from './ui'

const FIRST = 50

export function StakersPanel({ c, mine }: { c: CommunityOn; mine: string | null }) {
  const s = useLoad(communityApi.stakers, 120_000)
  return (
    <Card
      title="Stakers"
      label="Every wallet staking"
      note={`Every wallet staking ${TOKEN} in the site’s pools, read from Solana. It shows stakes and voting weight; how anyone voted stays private.`}
    >
      {s.data ? (
        <Table c={c} s={s.data} mine={mine} />
      ) : s.error ? (
        <Notice state="error">{cantLoad('the stakers', s.error)}</Notice>
      ) : (
        <div data-state="loading" aria-label="Loading the stakers" className="h-48 rounded-[4px] bg-surface" />
      )}
    </Card>
  )
}

function Table({ c, s, mine }: { c: CommunityOn; s: Stakers; mine: string | null }) {
  const [q, setQ] = useState('')
  const [all, setAll] = useState(false)
  const found = useMemo(() => findStakers(s.wallets, q), [s.wallets, q])
  const shown = all || q ? found : found.slice(0, FIRST)
  const days = s.pools.map((p) => p.days)
  const me = mine ? s.wallets.findIndex((w) => w.wallet === mine) : -1
  return (
    <div className="flex flex-col gap-5" data-k="stakers">
      <dl className="grid grid-cols-2 gap-3 lg:grid-cols-4" data-k="stakers-summary">
        <Stat label="Wallets staking" value={String(s.totals.stakers)} k="count" />
        <Stat label="Staked" value={tokensShort(s.totals.staked)} sub={TOKEN} k="staked" />
        <Stat label="Unstaking" value={tokensShort(s.totals.unstaking)} sub="no longer voting" k="unstaking" />
        <Stat label="Concentration" value={s.concentration.top ? percent(s.concentration.share) : '–'} sub={s.concentration.top ? `held by the top ${s.concentration.top}` : 'no votes yet'} k="concentration" />
      </dl>
      <p className="-mt-2 text-sm" data-k="concentration-line">
        {concentrationLine(s.concentration, s.totals.counted, s.wallets[0]?.share ?? 0)}
        {me >= 0 && (
          <>
            {' '}
            <span className="text-muted">You’re number {me + 1} of {s.wallets.length}.</span>
          </>
        )}
      </p>
      <ul className="grid gap-2 text-sm sm:grid-cols-3" data-k="stakers-pools">
        {s.pools.map((p) => (
          <li key={p.days} className="flex flex-col gap-0.5 rounded-[4px] border border-line px-3 py-2" data-tier={p.days}>
            <span className="font-medium">
              {p.days}-day pool <span className="font-normal text-muted">· {p.weight}× weight</span>
            </span>
            <span className="num text-muted">
              {tokensFull(p.staked)} staked · {p.stakers} {p.stakers === 1 ? 'wallet' : 'wallets'}
              {p.unstaking > 0 && ` · ${tokensFull(p.unstaking)} unstaking`}
            </span>
          </li>
        ))}
      </ul>
      {s.stale && (
        <p>
          <Badge health="warning" label={`Solana couldn’t be read just now: this is the read from ${dayTime(Date.parse(s.at))}.`} />
        </p>
      )}
      {s.wallets.length === 0 ? (
        <Notice state="empty">Nobody is staking yet. The Stake tab opens the first stake.</Notice>
      ) : (
        <>
          <label className="flex max-w-md flex-col gap-1 text-sm">
            <span className="text-muted">Find a wallet</span>
            <input className={input} value={q} onChange={(e) => setQ(e.target.value)} placeholder="Paste an address or part of one" spellCheck={false} autoComplete="off" data-k="find" />
          </label>
          {found.length === 0 ? (
            <p className="text-sm text-muted" data-k="none-found">
              No staking wallet matches that.
            </p>
          ) : (
            <>
              <div className="hidden overflow-x-auto md:block">
                <table className="w-full min-w-[720px] text-sm" data-k="stakers-table">
                  <thead>
                    <tr className="border-b border-line text-left text-xs text-muted">
                      <th className="py-2 pr-3 font-normal">#</th>
                      <th className="py-2 pr-3 font-normal">Wallet</th>
                      {days.map((d) => (
                        <th key={d} className="py-2 pr-3 text-right font-normal">
                          {d}-day
                        </th>
                      ))}
                      <th className="py-2 pr-3 text-right font-normal">Unstaking</th>
                      <th className="py-2 pr-3 text-right font-normal">Weight</th>
                      <th className="w-48 py-2 pr-3 font-normal">Share of the vote</th>
                      {s.round && <th className="py-2 font-normal">This round</th>}
                    </tr>
                  </thead>
                  <tbody>
                    {shown.map(({ row, rank }) => (
                      <tr key={row.wallet} className={`border-b border-line last:border-0 ${row.wallet === mine ? 'bg-surface' : ''}`} data-wallet={row.wallet} data-mine={row.wallet === mine || undefined}>
                        <td className="num py-2 pr-3 text-muted">{rank}</td>
                        <td className="py-2 pr-3">
                          <Who row={row} mine={mine} c={c} />
                        </td>
                        {days.map((d) => {
                          const p = row.pools.find((x) => x.days === d)
                          return (
                            <td key={d} className="num py-2 pr-3 text-right" data-pool={d}>
                              {p && p.staked > 0 ? tokensFull(p.staked) : <span className="text-muted">–</span>}
                            </td>
                          )
                        })}
                        <td className="num py-2 pr-3 text-right" data-k="row-unstaking">
                          {row.unstaking > 0 ? tokensFull(row.unstaking) : <span className="text-muted">–</span>}
                        </td>
                        <td className="num py-2 pr-3 text-right font-medium" data-k="row-weight">
                          {row.excluded ? <span className="font-normal text-muted">none</span> : tokensFull(row.weight)}
                        </td>
                        <td className="py-2 pr-3">
                          <ShareCell row={row} />
                        </td>
                        {s.round && (
                          <td className="py-2 text-xs" data-k="row-round">
                            <RoundCell row={row} s={s} />
                          </td>
                        )}
                      </tr>
                    ))}
                  </tbody>
                </table>
              </div>
              <ol className="flex flex-col gap-2 md:hidden" data-k="stakers-cards">
                {shown.map(({ row, rank }) => (
                  <li key={row.wallet} className={`flex flex-col gap-1.5 rounded-[4px] border border-line p-3 ${row.wallet === mine ? 'bg-surface' : ''}`} data-wallet={row.wallet}>
                    <div className="flex items-center justify-between gap-3">
                      <span className="flex min-w-0 items-center gap-2">
                        <span className="num text-xs text-muted">{rank}</span>
                        <Who row={row} mine={mine} c={c} />
                      </span>
                      <span className="num text-sm font-medium">{row.excluded ? <span className="font-normal text-muted">no weight</span> : `${tokensShort(row.weight)} weight`}</span>
                    </div>
                    <ShareCell row={row} />
                    <ul className="text-xs text-muted">
                      {poolWords(row.pools).map((w) => (
                        <li key={w}>{w}</li>
                      ))}
                    </ul>
                    {s.round && (
                      <span className="text-xs">
                        <RoundCell row={row} s={s} />
                      </span>
                    )}
                  </li>
                ))}
              </ol>
              {!all && !q && found.length > FIRST && (
                <button type="button" className={`${plain} self-start`} onClick={() => setAll(true)} data-k="show-all">
                  Show all {found.length}
                </button>
              )}
            </>
          )}
        </>
      )}
      <p className="text-xs text-muted" data-k="stakers-source">
        Read from Solana at {dayTime(Date.parse(s.at))} (slot {s.slot.toLocaleString('en-US')}), at most every two minutes. Weight is each open stake times its pool’s weight, as if a round opened now
        {s.round ? '; “This round” is the snapshot taken when the current round opened.' : '.'}
      </p>
    </div>
  )
}

function Stat({ label, value, sub, k }: { label: string; value: string; sub?: string; k: string }) {
  return (
    <div className="flex flex-col gap-0.5 rounded-[4px] bg-surface p-3" data-k={`stat-${k}`}>
      <dt className="text-xs text-muted">{label}</dt>
      <dd className="num text-2xl font-semibold tracking-tight">{value}</dd>
      {sub && <dd className="text-xs text-muted">{sub}</dd>}
    </div>
  )
}

function Who({ row, mine, c }: { row: StakerRow; mine: string | null; c: CommunityOn }) {
  const who = whoIs(row, mine)
  return (
    <span className="flex min-w-0 flex-wrap items-center gap-x-2 gap-y-0.5">
      <AddressLink address={row.wallet} network={c.network} />
      {who !== row.wallet && !who.includes('…') && <Tag strong={who === 'You'}>{who}</Tag>}
    </span>
  )
}

function ShareCell({ row }: { row: StakerRow }) {
  if (row.excluded) return <span className="text-xs text-muted">Doesn’t vote</span>
  return (
    <span className="flex items-center gap-2" data-k="row-share">
      <span className="min-w-0 flex-1">
        <ShareBar value={row.share} label={`Share of the vote: ${percent(row.share)}`} tip={`${percent(row.share)} of the vote · ${tokensFull(row.weight)} weight`} />
      </span>
      <span className="num w-10 shrink-0 text-right text-xs">{percent(row.share)}</span>
    </span>
  )
}

function RoundCell({ row, s }: { row: StakerRow; s: Stakers }) {
  const w = roundWords(row, s)
  if (!w) return null
  return <span className={row.can_vote ? '' : 'text-muted'}>{w}</span>
}

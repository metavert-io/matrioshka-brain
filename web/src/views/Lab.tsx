import type { ReactNode } from 'react'
import { lab, type Entrant, type EntrantPolicy, type HopQuote, type ModelDetail, type ModelSummary, type Stage, type Standings, type Tournament, type VenueReport } from '../api'
import { HonestResults, Pair } from '../components/HonestResults'
import { Attribution, Badge, BasisTag, Notice, PageHeader, type Health, type Source } from '../components/ui'
import { ProofLink } from '../components/ProofLink'
import { cantLoad } from '../states'
import { ago, int, usd, when } from '../format'
import { usePoll } from '../hooks'
import { both, entrantHref, entrantName, passed, provenanceRows, share, shortHash, STAGE_NAMES, stageSteps, standingsOf, supportOf, venueRows, verdictOf } from '../lab'

const POLICY_STATES: Record<string, Health> = { active: 'good', pending: 'warning', suspended: 'serious', expired: 'critical', removed: 'critical' }
const cap = (s: string) => (s ? s[0].toUpperCase() + s.slice(1) : s)

function Card({ title, note, children, sources, className = '', aside }: { title: string; note?: ReactNode; children: ReactNode; sources?: Source[]; className?: string; aside?: ReactNode }) {
  return (
    <section aria-label={title} className={`flex min-w-0 flex-col gap-3 rounded-[4px] border border-line bg-card p-5 ${className}`}>
      <div className="flex flex-wrap items-start justify-between gap-3">
        <div className="min-w-0">
          <h2 className="text-base font-medium">{title}</h2>
          {note && <p className="text-sm text-muted">{note}</p>}
        </div>
        {aside}
      </div>
      {children}
      {sources && <Attribution sources={sources} />}
    </section>
  )
}

function StageChip({ stage }: { stage: Stage }) {
  return (
    <span className={`inline-block whitespace-nowrap rounded-[3px] border border-line px-1.5 py-0.5 text-xs ${stage === 'retired' ? 'text-muted' : 'text-ink'}`}>{STAGE_NAMES[stage] ?? stage}</span>
  )
}

/** Models, the paper tournament and the venue report. Paper and backtest
 * figures say which they are. */
export function Lab({ model }: { model?: string }) {
  const tour = usePoll(lab.tournament, 15_000)
  const models = usePoll(lab.models, 30_000)
  const venues = usePoll(lab.venues, 120_000)
  return (
    <>
      <PageHeader
        title="Lab"
        note="Models, the paper tournament and the venues to add next. Paper figures come from live paper trading (simulated fills, no orders reach the chain); backtest figures are replays of recorded data. Each figure says which."
      >
        <BasisTag basis="paper" />
        <BasisTag basis="backtest" />
      </PageHeader>

      <TournamentCard data={tour.data} error={tour.error} />
      <Reports entrants={tour.data?.entrants ?? null} />
      <Models list={models.data?.models ?? null} error={models.error} selected={model} />
      <Venues r={venues.data} error={venues.error} />
    </>
  )
}

// ---- tournament ----

function TournamentCard({ data, error }: { data: Tournament | null; error: string | null }) {
  const rows = data?.entrants ?? null
  const anyPassed = rows?.some((e) => passed(standingsOf(e))) ?? false
  return (
    <Card
      title="Tournament"
      note="Models in trial and rule-search candidates, each trading on paper through its own policy. Paper P&L is live and net of every cost; the stressed figure replays the same entries at the 90th-percentile landing delay."
      aside={data && <span className="num text-sm text-muted">{`${data.places_taken ?? data.entrants.length} of ${data.max_entrants} places`}</span>}
      sources={['solana', 'coingecko']}
    >
      {!rows ? (
        error ? (
          <Notice state="error">{cantLoad('the tournament', error)}</Notice>
        ) : (
          <div data-state="loading" aria-label="Loading" className="h-16 rounded-[4px] bg-surface" />
        )
      ) : rows.length === 0 ? (
        <Notice state="empty">
          No entrants yet. An imported model enters with <code className="font-mono text-xs">mb model enter</code> or an agent's <code className="font-mono text-xs">model.enter</code>;
          a rule-search candidate enters as a policy proposal. Up to six trade on paper at once.
        </Notice>
      ) : (
        <>
          <div className="scroll-x overflow-x-auto">
            <table className="w-full min-w-[64rem] text-sm">
              <thead className="text-left text-xs text-muted">
                <tr>
                  <th className="py-1.5 pr-3 font-medium">Entrant</th>
                  <th className="py-1.5 pr-3 font-medium">Policy</th>
                  <th className="py-1.5 pr-3 text-right font-medium">Trades</th>
                  <th className="py-1.5 pr-3 text-right font-medium">Days</th>
                  <th className="whitespace-nowrap py-1.5 pr-3 text-right font-medium">
                    P&L <BasisTag basis="paper" />
                  </th>
                  <th className="whitespace-nowrap py-1.5 pr-3 text-right font-medium">
                    Stressed, p90 <BasisTag basis="backtest" />
                  </th>
                  <th className="py-1.5 font-medium">Promotion</th>
                </tr>
              </thead>
              <tbody>
                {rows.map((e) => (
                  <EntrantRow key={e.subject} e={e} s={standingsOf(e)} />
                ))}
              </tbody>
            </table>
          </div>
          {!anyPassed && <p className="text-xs text-muted">The stressed replay and the promotion verdict appear after the tournament's hourly pass.</p>}
        </>
      )}
    </Card>
  )
}

function EntrantRow({ e, s }: { e: Entrant; s: Standings | null }) {
  const cur = s?.currency ?? (e.kind === 'model' ? e.currency : null) ?? 'SOL'
  const cell = 'num whitespace-nowrap py-2 pr-3 text-right font-mono text-xs leading-5'
  const href = entrantHref(e)
  const name = entrantName(e)
  const verdict = verdictOf(s)
  return (
    <tr className="border-t border-line align-top" data-entrant={e.subject}>
      <td className="min-w-[12rem] py-2 pr-3">
        {href ? (
          <a href={href} className="font-medium">
            {name}
          </a>
        ) : (
          <span className="font-medium">{name}</span>
        )}
        <div className="font-mono text-xs text-muted">
          {e.kind === 'model' ? `${shortHash(e.hash)} · θ ${e.threshold ?? '–'} · ${cur}` : `rule search${e.search_id ? ` · ${shortHash(e.search_id)}` : ''} · ${cur}`}
        </div>
      </td>
      <td className="py-2 pr-3">
        <Policies ps={e.policies} />
      </td>
      <td className={cell} data-k="trades">
        {s?.trades != null ? int(s.trades) : '–'}
      </td>
      <td className={cell} data-k="days">
        {s?.days != null ? s.days.toFixed(1) : '–'}
      </td>
      <td className={cell} data-k="pnl">
        <Pair v={both(s?.pnl, cur)} />
      </td>
      <td className={cell} data-k="stressed">
        <Pair v={both(s?.stressed_p90, cur)} />
        {s?.stressed_p90?.delay_s != null && <span className="block font-sans text-xs text-muted">at {s.stressed_p90.delay_s} s</span>}
      </td>
      <td className="py-2 text-sm" data-k="promotion">
        {typeof s?.eligible === 'boolean' ? <Badge health={s.eligible ? 'good' : 'warning'} label={s.eligible ? 'Eligible' : 'Not yet eligible'} /> : <span className="text-muted">–</span>}
        {typeof s?.eligibility === 'string' && s.eligibility && <div className="text-xs text-muted">{s.eligibility}</div>}
        {verdict && (
          <div className="mt-1" data-k="verdict">
            <Badge health={verdict.health} label={verdict.label} />
            {verdict.reason && <div className="text-xs text-muted">{verdict.reason}</div>}
          </div>
        )}
      </td>
    </tr>
  )
}

function Policies({ ps }: { ps: EntrantPolicy[] }) {
  if (ps.length === 0) return <span className="text-muted">none</span>
  return (
    <ul className="flex flex-col gap-1">
      {ps.map((p) => (
        <li key={`${p.name}-${p.version}`} className="whitespace-nowrap">
          <a href={`#/opportunities/${encodeURIComponent(p.name)}`}>{p.name}</a> <span className="text-muted">v{p.version}</span>{' '}
          <Badge health={POLICY_STATES[p.state] ?? 'serious'} label={cap(p.state)} />
        </li>
      ))}
    </ul>
  )
}

/** Each entrant's honest report, where the API carries one. */
function Reports({ entrants }: { entrants: Entrant[] | null }) {
  if (!entrants) return null
  const withReport = entrants.filter((e) => e.report)
  if (withReport.length === 0)
    return (
      <Card
        title="Honest results"
        note="For each entrant: base and stressed results, edge against delay and size, break-even cost, the variants tried against the deflated-Sharpe bar, a tail-loss scenario, profit in SOL and USDC, every cost, and how the pools were chosen."
      >
        <Notice state="empty">
          No report yet. The tournament's hourly pass writes one for each entrant; <code className="font-mono text-xs">mb report</code> computes one by hand.
        </Notice>
      </Card>
    )
  return (
    <section aria-label="Honest results" className="flex flex-col gap-4">
      <h2 className="text-lg font-medium">Honest results</h2>
      {withReport.map((e) => (
        <HonestResults key={e.subject} report={e.report!} title={entrantName(e)} />
      ))}
    </section>
  )
}

// ---- models ----

function Models({ list, error, selected }: { list: ModelSummary[] | null; error: string | null; selected?: string }) {
  const pick = list?.find((m) => selected && m.hash.startsWith(selected)) ?? list?.[0] ?? null
  return (
    <Card title="Models" note="The registry: every model imported, its stage, and where it came from. Imports are checked against this brain's features and the model's own test vectors.">
      {!list ? (
        error ? (
          <Notice state="error">{cantLoad('the models', error)}</Notice>
        ) : (
          <div data-state="loading" aria-label="Loading" className="h-16 rounded-[4px] bg-surface" />
        )
      ) : list.length === 0 ? (
        <Notice state="empty">
          No models yet. The owner trains one (<code className="font-mono text-xs">make train</code>) and stages it with <code className="font-mono text-xs">mb model stage</code>; an
          agent then imports it over MCP by its hash. With a shell, <code className="font-mono text-xs">mb model import</code> does it in one step.
        </Notice>
      ) : (
        <div className="grid gap-5 lg:grid-cols-5">
          <ul className="flex min-w-0 flex-col lg:col-span-2" aria-label="Registered models">
            {list.map((m) => {
              const on = pick?.hash === m.hash
              return (
                <li key={m.hash} className="border-t border-line first:border-t-0">
                  <a
                    href={`#/lab/${m.hash}`}
                    aria-current={on ? 'true' : undefined}
                    className={`flex items-start justify-between gap-3 px-2 py-2 no-underline ${on ? 'bg-surface' : 'hover:bg-surface'}`}
                  >
                    <span className="min-w-0">
                      <span className="block truncate font-medium text-ink">{m.name}</span>
                      <span className="block truncate font-mono text-xs text-muted">
                        {m.format} · {shortHash(m.hash, 8)} · {m.template ?? 'no template'} · {m.currency ?? '–'}
                      </span>
                    </span>
                    <StageChip stage={m.stage} />
                  </a>
                </li>
              )
            })}
          </ul>
          <div className="min-w-0 lg:col-span-3">{pick && <ModelPane hash={pick.hash} />}</div>
        </div>
      )}
    </Card>
  )
}

function ModelPane({ hash }: { hash: string }) {
  const m = usePoll(() => lab.model(hash), 30_000, [hash])
  if (m.error && !m.data) return <Notice state="error">{cantLoad('this model', m.error)}</Notice>
  if (!m.data || m.data.hash !== hash) return <div data-state="loading" aria-label="Loading" className="h-48 rounded-[4px] bg-surface" />
  return <ModelDetailView d={m.data} />
}

function ModelDetailView({ d }: { d: ModelDetail }) {
  const road = stageSteps(d.stage, d.history)
  const prov = provenanceRows(d.provenance)
  const history = [...d.history].sort((a, b) => Date.parse(b.at) - Date.parse(a.at) || b.id - a.id)
  return (
    <div className="flex flex-col gap-4" aria-label={`Model ${d.name}`}>
      <div>
        <h3 className="text-base font-medium">{d.name}</h3>
        <p className="break-all font-mono text-xs text-muted" data-k="hash">
          {d.hash}
        </p>
        {/^[0-9a-f]{64}$/i.test(d.hash) && <ProofLink record={`model:${d.hash.toLowerCase()}`} label="Proof of this model on Solana" />}
        <p className="text-sm text-muted">
          {d.format} · {d.output} · {d.inputs.length} inputs · imported by {d.imported_by} {when(new Date(d.imported_at))}
        </p>
      </div>

      <ol className="flex flex-wrap items-center gap-x-2 gap-y-1 text-sm" aria-label="Stage">
        {road.steps.map((s, i) => (
          <li key={s.stage} className="flex items-center gap-2" data-state={s.state}>
            {i > 0 && <span className="text-muted" aria-hidden="true">→</span>}
            <span
              className={`rounded-[3px] px-2 py-0.5 ${
                s.state === 'current' ? 'bg-ink text-bg' : s.state === 'done' ? 'border border-line text-ink' : 'border border-dashed border-line text-muted'
              }`}
            >
              {STAGE_NAMES[s.stage]}
            </span>
          </li>
        ))}
        {road.retired && (
          <li className="flex items-center gap-2">
            <span className="text-muted" aria-hidden="true">·</span>
            <Badge health="critical" label={`Retired by ${road.retired.author}`} />
          </li>
        )}
      </ol>

      <div className="flex flex-wrap gap-x-5 gap-y-1">
        {d.artifact.verified ? (
          <Badge health="good" label={`Artifact verified · ${d.artifact.test_vectors} test vectors pass`} />
        ) : (
          <Badge health="critical" label="Artifact doesn't verify" />
        )}
        <Badge health={d.registry.matches ? 'good' : 'critical'} label={d.registry.matches ? 'Same feature registry' : 'Another feature registry'} />
      </div>
      {!d.artifact.verified && <p className="text-xs text-muted">{d.artifact.error}</p>}

      <div className="grid gap-4 md:grid-cols-2">
        <div className="min-w-0">
          <h4 className="mb-1 text-sm font-medium">Provenance</h4>
          {prov.length === 0 ? (
            <p className="text-sm text-muted">The manifest records none.</p>
          ) : (
            <dl className="grid grid-cols-[auto_minmax(0,1fr)] gap-x-3 gap-y-1 text-sm" data-k="provenance">
              {prov.map((r) => (
                <div key={r.label} className="contents">
                  <dt className="text-muted">{r.label}</dt>
                  <dd className={`min-w-0 break-words ${r.mono ? 'font-mono text-xs leading-5' : ''}`} title={r.title}>
                    {r.value}
                  </dd>
                </div>
              ))}
            </dl>
          )}
        </div>
        <div className="flex min-w-0 flex-col gap-3">
          <div>
            <h4 className="mb-1 text-sm font-medium">Inputs</h4>
            <ul className="flex flex-wrap gap-1.5">
              {d.inputs.map((x) => (
                <li key={x} className="rounded-[3px] bg-surface px-1.5 py-0.5 font-mono text-xs">
                  {x}
                </li>
              ))}
            </ul>
          </div>
          <div>
            <h4 className="mb-1 text-sm font-medium">Policies</h4>
            <Policies ps={d.policies} />
          </div>
        </div>
      </div>

      <div>
        <h4 className="mb-1 text-sm font-medium">Stage history</h4>
        <ul className="flex flex-col text-sm" data-k="history">
          {history.map((h) => (
            <li key={h.id} className="border-t border-line py-1.5 first:border-t-0">
              <span className="font-medium">{h.from_stage ? `${STAGE_NAMES[h.from_stage]} → ${STAGE_NAMES[h.to_stage]}` : STAGE_NAMES[h.to_stage]}</span>
              <span className="text-muted">
                {' '}
                · {h.author} · {when(new Date(h.at))}
              </span>
              {h.reason && <div className="text-xs text-muted">{h.reason}</div>}
            </li>
          ))}
        </ul>
      </div>
      <p className="text-xs text-muted">
        Held-out and stressed results come from the model's honest report (above, once it is in the tournament), not the manifest.
      </p>
    </div>
  )
}

// ---- venues ----

const MINTS: Record<string, { symbol: string; decimals: number }> = {
  So11111111111111111111111111111111111111112: { symbol: 'SOL', decimals: 9 },
  EPjFWdd5AufqSSqeM2qN1xzybapC8G4wEGGkZwyTDt1v: { symbol: 'USDC', decimals: 6 },
}

function amount(raw: string, mint: string) {
  const m = MINTS[mint]
  if (!m) return `${raw} raw`
  const v = Number(raw) / 10 ** m.decimals
  return `${v.toLocaleString('en-US', { maximumFractionDigits: m.symbol === 'USDC' ? 2 : 4 })} ${m.symbol}`
}

function Hop({ q }: { q: HopQuote }) {
  return (
    <li className="text-xs text-muted">
      <span className="num font-mono text-ink">
        {amount(q.amount_in, q.mint_in)} → {amount(q.amount_out, q.mint_out)}
      </span>{' '}
      via {q.route_label || q.venue}, {ago(q.age_s)}
      {q.stale ? ' (stale)' : ''} · not modelled
    </li>
  )
}

function Venues({ r, error }: { r: VenueReport | null; error: string | null }) {
  const rows = r ? venueRows(r) : null
  return (
    <Card
      title="Venues"
      note="Which venue to add next. For tokens that pass every screen except the venue rule, the 24 h volume and depth of their qualifying pools, by DEX."
      sources={['coingecko', 'jupiter']}
    >
      {!r || !rows ? (
        error ? (
          <Notice state="error">{cantLoad('the venue report', error)}</Notice>
        ) : (
          <div data-state="loading" aria-label="Loading" className="h-24 rounded-[4px] bg-surface" />
        )
      ) : (
        <>
          <p className="text-sm text-muted">
            {int(r.tokens)} tokens and {int(r.pools)} pools known. Rules left out: {r.rules_left_out.join(', ') || 'none'} (it depends on the other venues). Modelled: the engine
            simulates the venue exactly; external: reached through another route; not supported: not traded.
          </p>
          {rows.length === 0 ? (
            <Notice state="empty">No qualifying pools yet. The report fills as discovery screens tokens from CoinGecko.</Notice>
          ) : (
            <div className="scroll-x overflow-x-auto">
              <table className="w-full text-sm">
                <thead className="text-left text-xs text-muted">
                  <tr>
                    <th className="py-1.5 pr-3 font-medium">DEX</th>
                    <th className="py-1.5 pr-3 font-medium">Support</th>
                    <th className="py-1.5 pr-3 text-right font-medium" title="Tokens with a qualifying pool here (that pool is their deepest or busiest)">
                      Tokens
                    </th>
                    <th className="py-1.5 pr-3 text-right font-medium" title="Qualifying pools, of every known pool of tracked tokens here">
                      Pools
                    </th>
                    <th className="whitespace-nowrap py-1.5 pr-3 font-medium">Volume, 24 h</th>
                    <th className="py-1.5 text-right font-medium">Depth</th>
                  </tr>
                </thead>
                <tbody>
                  {rows.map((v) => {
                    const s = supportOf(v.support)
                    return (
                      <tr key={v.dex} className="border-t border-line" data-dex={v.dex}>
                        <td className="py-2 pr-3">
                          <div className="whitespace-nowrap">{v.dex}</div>
                          {v.venue && v.venue !== v.dex && <div className="text-xs text-muted">our venue: {v.venue}</div>}
                        </td>
                        <td className="whitespace-nowrap py-2 pr-3">
                          <Badge health={s.health} label={s.label} />
                        </td>
                        <td className="num whitespace-nowrap py-2 pr-3 text-right font-mono text-xs leading-5" data-k="tokens">
                          {int(v.tokens)} <span className="text-muted">({int(v.canonical_tokens)})</span>
                        </td>
                        <td className="num whitespace-nowrap py-2 pr-3 text-right font-mono text-xs leading-5" data-k="pools">
                          {int(v.pools)} <span className="text-muted">of {int(v.pools_known)}</span>
                        </td>
                        <td className="py-2 pr-3" data-k="volume">
                          <div className="flex min-w-[9rem] items-center gap-2">
                            <span className="num w-16 shrink-0 text-right font-mono text-xs">{usd(v.volume_h24_usd)}</span>
                            <span className="h-2 flex-1 rounded-full" style={{ background: 'var(--c-track)' }} title={`${share(v.share)} of qualifying volume`}>
                              <span className="block h-2 rounded-full" style={{ width: `${v.share * 100}%`, background: 'var(--c-s1)' }} />
                            </span>
                          </div>
                        </td>
                        <td className="num whitespace-nowrap py-2 text-right font-mono text-xs leading-5" data-k="depth">
                          {usd(v.depth_usd)}
                        </td>
                      </tr>
                    )
                  })}
                </tbody>
              </table>
            </div>
          )}
          <p className="text-xs text-muted">Tokens in brackets: those whose pool here is also their deepest or busiest.</p>
          <div className="grid gap-3 sm:grid-cols-2">
            <div className="text-sm">
              <div className="font-medium">Refresh cost</div>
              <p className="text-xs text-muted" data-k="refresh">
                Keeping every pool fresh: <span className="num font-mono text-ink">{int(r.refresh_cost.credits_24h)}</span> CoinGecko credits in the last 24 h (
                {int(r.refresh_cost.calls_24h)} calls), <span className="num font-mono text-ink">{int(r.refresh_cost.credits_today)}</span> today.
              </p>
            </div>
            <div className="text-sm">
              <div className="font-medium">SOL ↔ USDC hop</div>
              {r.hop_quotes.length === 0 ? (
                <p className="text-xs text-muted">No quotes in the last day. Hop legs are not modelled.</p>
              ) : (
                <ul className="flex flex-col gap-0.5">
                  {r.hop_quotes.map((q, i) => (
                    <Hop key={i} q={q} />
                  ))}
                </ul>
              )}
            </div>
          </div>
        </>
      )}
    </Card>
  )
}

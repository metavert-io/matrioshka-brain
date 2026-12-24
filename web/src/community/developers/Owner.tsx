// The owner's pages under Inside the brain → Owner: API usage
// (#/owner/api-usage: GET /api/community/dev/usage and /dev/partners), Ask
// insights (#/owner/ask-insights: GET /api/community/ask/insights), and two
// with their own files: Shares and alerts (share/OwnerShares.tsx) and
// Narrative tags (narratives/OwnerTags.tsx). The first two take
// the owner token, kept for this tab only as the Live view keeps it, and send
// it as a Bearer header, never a cookie. Neither shows a wallet address: a
// developer key's wallet only shortened, keyless callers only counted.
// Holders' questions and coin names are drawn as React text, cleaned
// (developers.ts `untrusted`). Insights are grouped by the brain with fixed
// rules; no model reads the questions.
import { useState, type ReactNode } from 'react'
import { Attribution, Notice, PageHeader, StatTile } from '../../components/ui'
import { usePoll } from '../../hooks'
import { cantLoad } from '../../states'
import { Tag, input, primary } from '../ui'
import { RankedBars } from './charts'
import {
  ACQUISITION_NAMES,
  GAP_NAMES,
  OUTCOMES,
  OUTCOME_NAMES,
  OWNER_TOKEN_KEY,
  TOPIC_NAMES,
  agoWords,
  callerName,
  count,
  dayWords,
  ownerApi,
  plural,
  share,
  shortWallet,
  tokenRefused,
  topShares,
  windowWords,
  type AcquisitionState,
  type CallerKind,
  type Gap,
  type Insights,
  type OwnerPage,
  type Partner,
  type Topic,
  type Usage,
} from './developers'
import { Section } from './parts'
import OwnerShares from '../share/OwnerShares'
import OwnerTags from '../narratives/OwnerTags'

export default function OwnerPages({ page }: { page: OwnerPage }) {
  return page === 'api-usage' ? <ApiUsage /> : page === 'shares' ? <OwnerShares /> : page === 'tags' ? <OwnerTags /> : <AskInsights />
}

function readToken(): string {
  try {
    return sessionStorage.getItem(OWNER_TOKEN_KEY) ?? ''
  } catch {
    return ''
  }
}

/** The owner token for this tab: read, and saved when entered. */
function useOwnerToken(): [string, (t: string) => void] {
  const [token, setToken] = useState(readToken)
  const save = (t: string) => {
    try {
      sessionStorage.setItem(OWNER_TOKEN_KEY, t)
    } catch {
      // Storage off: the token lasts until the page closes.
    }
    setToken(t)
  }
  return [token, save]
}

function TokenForm({ refused, onToken, what }: { refused: boolean; onToken: (t: string) => void; what: string }) {
  const [v, setV] = useState('')
  return (
    <form
      data-testid="owner-token-form"
      className="flex flex-wrap items-end gap-2"
      onSubmit={(e) => {
        e.preventDefault()
        if (v.trim()) onToken(v.trim())
      }}
    >
      <label className="flex min-w-0 flex-1 flex-col gap-1 text-sm">
        <span className="text-muted">{refused ? 'The owner token was not accepted. Try again:' : `Enter the owner token to see ${what}. It’s kept for this tab only.`}</span>
        <input type="password" autoComplete="off" value={v} onChange={(e) => setV(e.target.value)} className={`${input} font-mono`} placeholder="MB_OWNER_TOKEN" aria-label="Owner token" />
      </label>
      <button type="submit" className={primary} disabled={!v.trim()}>
        Show
      </button>
    </form>
  )
}

const RANGES = [
  { days: 1, label: '1 day' },
  { days: 7, label: '7 days' },
  { days: 30, label: '30 days' },
  { days: 90, label: '90 days' },
] as const

function Range({ days, onDays }: { days: number; onDays: (d: number) => void }) {
  return (
    <div className="flex rounded-[3px] border border-line text-sm" role="group" aria-label="Time range">
      {RANGES.map((r) => (
        <button key={r.days} type="button" aria-pressed={days === r.days} onClick={() => onDays(r.days)} className={`px-3 py-1.5 transition-colors ${days === r.days ? 'bg-ink text-bg' : 'text-muted hover:text-ink'}`}>
          {r.label}
        </button>
      ))}
    </div>
  )
}

/** The page's frame: the token form until a token is accepted, then the body (or its loading/error state). */
function Gate<T>({ title, note, what, poll, days, onDays, children }: { title: string; note: string; what: string; poll: (token: string) => Promise<T>; days: number; onDays: (d: number) => void; children: (d: T, now: number) => ReactNode }) {
  const [token, setToken] = useOwnerToken()
  // Stamped with when it was read, for "5 min ago".
  const q = usePoll(() => (token ? poll(token).then((d) => ({ d, at: Date.now() })) : Promise.resolve(null)), 60_000, [token, days])
  const refused = !!q.error && q.error === 'the owner token was not accepted'
  return (
    <>
      <PageHeader title={title} note={note}>
        {token && !refused && <Range days={days} onDays={onDays} />}
      </PageHeader>
      {!token || refused ? (
        <Section title="Owner only">
          <TokenForm refused={refused} onToken={setToken} what={what} />
        </Section>
      ) : q.data ? (
        children(q.data.d, q.data.at)
      ) : q.error ? (
        <Section title={title}>
          <Notice state="error">{cantLoad(what, q.error)}</Notice>
        </Section>
      ) : (
        <div data-state="loading" aria-label="Loading" className="h-48 rounded-[4px] bg-surface" />
      )}
    </>
  )
}

// ---- API usage ----

const KIND_NAMES: Record<CallerKind, string> = { developer: 'Developer key', partner: 'Partner', owner: 'Owner' }

function ApiUsage() {
  const [days, setDays] = useState(7)
  return (
    <Gate
      title="API usage"
      note="Who calls this site’s API and MCP, and what they call: developer keys by name, partners, and callers without a key only counted (no address is kept). Owner only."
      what="API usage"
      days={days}
      onDays={setDays}
      poll={(t) => Promise.all([ownerApi.usage(t, days), ownerApi.partners(t).catch((e: unknown) => (tokenRefused(e) ? Promise.reject(e) : null))])}
    >
      {([u, p], now) => <UsageBody u={u} partners={p} now={now} />}
    </Gate>
  )
}

function UsageBody({ u, partners, now }: { u: Usage; partners: Partner[] | null; now: number }) {
  const t = u.totals
  const total = t.developer + t.partner + t.keyless + t.owner
  const window = windowWords(u)
  return (
    <>
      <section aria-label="Totals" className="grid grid-cols-2 gap-3 sm:gap-4 lg:grid-cols-4" data-testid="usage-totals">
        <StatTile label={`Requests, ${plural(u.days, 'day')}`} value={count(total)} note={[window, t.owner ? `${count(t.owner)} the owner’s` : null].filter(Boolean).join(' · ') || 'Every caller'} />
        <StatTile label="Developer keys" value={count(t.developer)} note={share(t.developer, total)} />
        <StatTile label="Partners" value={count(t.partner)} note={share(t.partner, total)} />
        <StatTile label="Without a key" value={count(t.keyless)} note={`${plural(t.keyless_callers, 'caller')} · ${share(t.keyless, total)}`} />
      </section>
      {total === 0 && u.by_caller.length === 0 ? (
        <Section title="Callers">
          <Notice state="empty">No calls in this window yet. Calls are counted as they come and saved every minute.</Notice>
        </Section>
      ) : (
        <>
          <Section title="By caller" note="Developer keys by their name, with their wallet shortened, partners and the owner. Callers without a key are only counted, above.">
            <div className="min-w-0 overflow-x-auto">
              <table className="w-full min-w-[36rem] text-sm" data-testid="usage-callers">
                <thead className="text-left text-xs text-muted">
                  <tr>
                    <th className="py-1.5 pr-3 font-medium">Caller</th>
                    <th className="py-1.5 pr-3 font-medium">Kind</th>
                    <th className="py-1.5 pr-3 text-right font-medium">Requests</th>
                    <th className="py-1.5 font-medium">Mostly</th>
                  </tr>
                </thead>
                <tbody>
                  {u.by_caller.map((c, i) => {
                    const name = callerName(c)
                    return (
                      <tr key={i} className="border-t border-line align-top" data-kind={c.kind}>
                        <td className="py-2 pr-3">
                          <span className="block max-w-[18rem] break-words" data-k="caller-name">
                            {name}
                          </span>
                          {c.wallet_short && <span className="num font-mono text-xs text-muted">{shortWallet(c.wallet_short)}</span>}
                        </td>
                        <td className="py-2 pr-3">
                          <span className="flex flex-wrap gap-1">
                            <Tag>{KIND_NAMES[c.kind]}</Tag>
                            {c.revoked && <Tag>Revoked</Tag>}
                          </span>
                        </td>
                        <td className="num py-2 pr-3 text-right font-mono text-xs">{count(c.requests)}</td>
                        <td className="py-2 text-xs">
                          {c.top_endpoints.length ? (
                            <ul className="flex flex-col gap-0.5">
                              {c.top_endpoints.slice(0, 3).map((e) => (
                                <li key={e.endpoint} className="flex flex-wrap gap-x-2">
                                  <span className="font-mono break-all">{e.endpoint}</span>
                                  <span className="num text-muted">{count(e.requests)}</span>
                                </li>
                              ))}
                            </ul>
                          ) : (
                            '–'
                          )}
                        </td>
                      </tr>
                    )
                  })}
                </tbody>
              </table>
            </div>
          </Section>
          <Section title="By endpoint" note="Route templates (a pool's address as {a}) and MCP tools (mcp:<tool>), most called first.">
            {u.by_endpoint.length ? (
              <RankedBars label="Requests by endpoint" rows={topShares(u.by_endpoint).map((r) => ({ name: r.endpoint, value: r.requests, of_max: r.of_max }))} />
            ) : (
              <Notice state="empty">No endpoint called in this window yet.</Notice>
            )}
          </Section>
        </>
      )}
      <Section title="Partners" note="Apps with a partner key (mb client add <name>): the existing clients, such as Murmuration.">
        {partners === null ? (
          <Notice state="error">Can’t load the partners just now. This page tries again by itself.</Notice>
        ) : partners.length === 0 ? (
          <Notice state="empty">No partner keys yet. Make one with mb client add &lt;name&gt;.</Notice>
        ) : (
          <div className="min-w-0 overflow-x-auto">
            <table className="w-full min-w-[30rem] text-sm" data-testid="usage-partners">
              <thead className="text-left text-xs text-muted">
                <tr>
                  <th className="py-1.5 pr-3 font-medium">Partner</th>
                  <th className="py-1.5 pr-3 font-medium">Made</th>
                  <th className="py-1.5 pr-3 font-medium">Last used</th>
                  <th className="py-1.5 text-right font-medium">Requests, 7 days</th>
                </tr>
              </thead>
              <tbody>
                {partners.map((p) => (
                  <tr key={p.name} className="border-t border-line">
                    <td className="py-2 pr-3 break-words">{p.name}</td>
                    <td className="py-2 pr-3 text-xs">{dayWords(p.created_at, '–')}</td>
                    <td className="py-2 pr-3 text-xs">{agoWords(p.last_used_at, now)}</td>
                    <td className="num py-2 text-right font-mono text-xs">{count(p.requests_7d)}</td>
                  </tr>
                ))}
              </tbody>
            </table>
          </div>
        )}
      </Section>
    </>
  )
}

// ---- Ask insights ----

function AskInsights() {
  const [days, setDays] = useState(7)
  return (
    <Gate
      title="Ask insights"
      note="What holders ask Ask the Brain, grouped by fixed rules (the lookups used, how they came out, a fixed list of topics): no model reads the questions. Questions show without their wallets. Owner only."
      what="the insights"
      days={days}
      onDays={setDays}
      poll={(t) => ownerApi.insights(t, days)}
    >
      {(i, now) => <InsightsBody i={i} now={now} />}
    </Gate>
  )
}

const usd = (v: number) => `$${v.toFixed(2)}`

/** A question someone asked: plain text in quotes. */
function Quote({ children }: { children: string }) {
  return (
    <li data-k="question" className="rounded-[3px] bg-surface px-2.5 py-1.5 text-sm whitespace-pre-wrap break-words">
      “{children}”
    </li>
  )
}

function InsightsBody({ i, now }: { i: Insights; now: number }) {
  if (i.asks === 0)
    return (
      <Section title="Asks">
        <Notice state="empty">No asks in this window yet. Each ask a holder makes is counted here, by what it looked up and how that came out.</Notice>
      </Section>
    )
  return (
    <>
      <section aria-label="Totals" className="grid grid-cols-2 gap-3 sm:grid-cols-3 sm:gap-4 lg:grid-cols-5" data-testid="insights-totals">
        <StatTile label={`Asks, ${plural(i.days, 'day')}`} value={count(i.asks)} note={`from ${plural(i.wallets, 'wallet')}`} />
        <StatTile label="Answered" value={count(i.answered)} note={share(i.answered, i.asks)} />
        <StatTile label="Held back" value={count(i.held)} note={share(i.held, i.asks)} />
        <StatTile label="Failed" value={count(i.failed)} note={share(i.failed, i.asks)} />
        <StatTile label="Model cost" value={usd(i.cost_usd)} note={i.asks ? `${usd(i.cost_usd / i.asks)} an ask` : undefined} />
      </section>
      <Section title="Lookups" note="Each lookup the answers made, and what it found.">
        {i.by_lookup.length ? (
          <div className="min-w-0 overflow-x-auto">
            <table className="w-full min-w-[34rem] text-sm" data-testid="insights-lookups">
              <thead className="text-left text-xs text-muted">
                <tr>
                  <th className="py-1.5 pr-3 font-medium">Lookup</th>
                  <th className="py-1.5 pr-3 text-right font-medium">Uses</th>
                  {OUTCOMES.map((o) => (
                    <th key={o} className="py-1.5 pr-3 text-right font-medium">
                      {OUTCOME_NAMES[o]}
                    </th>
                  ))}
                </tr>
              </thead>
              <tbody>
                {i.by_lookup.map((l) => (
                  <tr key={l.tool} className="border-t border-line" data-tool={l.tool}>
                    <td className="py-2 pr-3 font-mono text-xs">{l.tool}</td>
                    <td className="num py-2 pr-3 text-right font-mono text-xs">{count(l.n)}</td>
                    {OUTCOMES.map((o) => (
                      <td key={o} className={`num py-2 pr-3 text-right font-mono text-xs ${(l.outcomes[o] ?? 0) === 0 ? 'text-muted' : ''}`}>
                        {count(l.outcomes[o] ?? 0)}
                      </td>
                    ))}
                  </tr>
                ))}
              </tbody>
            </table>
          </div>
        ) : (
          <Notice state="empty">No lookups recorded in this window.</Notice>
        )}
      </Section>
      <div className="grid gap-6 lg:grid-cols-2">
        <Section title="Topics" note="By a fixed list of words; a question can fall under one topic only.">
          <ul className="flex flex-col gap-4" data-testid="insights-topics">
            {i.topics.map((t) => (
              <li key={t.topic} data-topic={t.topic} className="flex flex-col gap-1.5">
                <p className="flex items-baseline justify-between gap-3">
                  <span className="font-medium">{TOPIC_NAMES[t.topic as Topic] ?? t.topic}</span>
                  <span className="num font-mono text-xs text-muted">{plural(t.n, 'ask')}</span>
                </p>
                {t.examples.length > 0 && <ul className="flex flex-col gap-1">{t.examples.map((q, k) => <Quote key={k}>{q}</Quote>)}</ul>}
              </li>
            ))}
          </ul>
        </Section>
        <Section title="What it couldn’t answer" note="Where the brain had no data, too little, no lookup for it, or held the answer back.">
          {i.gaps.length ? (
            <ul className="flex flex-col gap-4" data-testid="insights-gaps">
              {i.gaps.map((g) => {
                const name = GAP_NAMES[g.kind as Gap]
                return (
                  <li key={g.kind} data-gap={g.kind} className="flex flex-col gap-1.5">
                    <p className="flex items-baseline justify-between gap-3">
                      <span className="font-medium">{name?.title ?? g.kind}</span>
                      <span className="num font-mono text-xs text-muted">{plural(g.n, 'ask')}</span>
                    </p>
                    {name && <p className="text-xs text-muted">{name.note}</p>}
                    {g.examples.length > 0 && <ul className="flex flex-col gap-1">{g.examples.map((q, k) => <Quote key={k}>{q}</Quote>)}</ul>}
                  </li>
                )
              })}
            </ul>
          ) : (
            <Notice state="empty">Every ask in this window found what it needed.</Notice>
          )}
        </Section>
      </div>
      <div className="grid gap-6 lg:grid-cols-2">
        <Section title="Coins asked about without data">
          {i.coins_without_data.length ? (
            <ul className="flex flex-col divide-y divide-line" data-testid="insights-coins">
              {i.coins_without_data.map((c) => (
                <li key={c.coin} className="flex items-baseline justify-between gap-3 py-1.5">
                  <span className="min-w-0">
                    <span className="block break-words" data-k="coin-symbol">
                      {c.symbol ?? 'No symbol'}
                    </span>
                    <span className="num font-mono text-xs text-muted" title={c.coin}>
                      {shortWallet(c.coin)}
                    </span>
                  </span>
                  <span className="num font-mono text-xs">{plural(c.n, 'ask')}</span>
                </li>
              ))}
            </ul>
          ) : (
            <Notice state="empty">No coin was missing data in this window.</Notice>
          )}
        </Section>
        <Section title="Data collected on demand" note="Coins the brain started collecting because a holder asked; prices come from CoinGecko through its credit governor.">
          {i.acquisitions.length ? (
            <ul className="flex flex-col divide-y divide-line" data-testid="insights-acquisitions">
              {i.acquisitions.map((a) => (
                <li key={`${a.coin}-${String(a.requested_at)}`} className="flex flex-wrap items-baseline justify-between gap-x-3 gap-y-1 py-1.5" data-state={a.state}>
                  <span className="min-w-0">
                    <span className="block break-words" data-k="coin-symbol">
                      {a.symbol ?? 'No symbol'}
                    </span>
                    <span className="num font-mono text-xs text-muted" title={a.coin}>
                      {shortWallet(a.coin)}
                    </span>
                  </span>
                  <span className="flex flex-wrap items-center gap-2 text-xs">
                    <Tag strong={a.state === 'ready'}>{ACQUISITION_NAMES[a.state as AcquisitionState] ?? a.state}</Tag>
                    <span className="text-muted">
                      asked {agoWords(a.requested_at, now)}
                      {a.ready_at ? ` · ready ${agoWords(a.ready_at, now)}` : ''}
                    </span>
                  </span>
                </li>
              ))}
            </ul>
          ) : (
            <Notice state="empty">Nothing collected on demand in this window.</Notice>
          )}
          <Attribution sources={['coingecko', 'solana']} />
        </Section>
      </div>
    </>
  )
}

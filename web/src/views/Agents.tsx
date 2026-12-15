import { useCallback, useMemo, useState, type ReactNode } from 'react'
import { agent, approvalsApi, exec, type AgendaItem, type Candidate, type Fact, type Memo, type MemoBrief, type PolicyDetail, type ProposalBrief, type Screen } from '../api'
import { Attribution, Badge, BasisTag, Notice, PageHeader, StatTile, type Health } from '../components/ui'
import { ProofLink } from '../components/ProofLink'
import { cantLoad } from '../states'
import { int, short, when } from '../format'
import { usePoll } from '../hooks'
import { citeHref, citeLabel, segments } from '../memoText'
import { actionName, asker, expiresIn, outcomeWords, splitApprovals, STATUS_HEALTH, type Approval } from '../approvals'

const t = (s: string | null | undefined) => (s ? when(new Date(s)) : '–')

/** "pool:<address>" as a link to the pool; anything else as text. */
function Subject({ s }: { s: string }) {
  const [kind, id] = s.split(/:(.*)/s)
  if (kind === 'pool' && id) return <a href={`#/pool/${id}`} className="num font-mono text-xs">pool {short(id)}</a>
  if (kind === 'policy' && id) return <a href={`#/opportunities/${encodeURIComponent(id)}`}>policy {id}</a>
  if (kind === 'token' && id) return <span className="num font-mono text-xs">token {short(id)}</span>
  return <span>{s}</span>
}

function Author({ a }: { a: string }) {
  return <span className="whitespace-nowrap">{a.startsWith('agent:') ? a.slice(6) : a}</span>
}

function Paper() {
  return (
    <span title="Simulated fills against live reserves: no real orders">
      <BasisTag basis="paper" />
    </span>
  )
}

const Header = PageHeader

function Card({ title, children, sources = ['brain'] as ('brain' | 'coingecko' | 'solana')[] }: { title: string; children: ReactNode; sources?: ('brain' | 'coingecko' | 'solana')[] }) {
  return (
    <section aria-label={title} className="flex min-w-0 flex-col gap-3 rounded-[4px] border border-line bg-card p-5">
      <h2 className="text-base font-medium">{title}</h2>
      {children}
      <Attribution sources={sources} />
    </section>
  )
}

function Table({ head, children }: { head: string[]; children: ReactNode }) {
  return (
    <div className="scroll-x overflow-x-auto">
      <table className="w-full min-w-[40rem] text-sm">
        <thead className="text-left text-xs text-muted">
          <tr>
            {head.map((h) => (
              <th key={h} className="py-1 pr-3 font-medium">
                {h}
              </th>
            ))}
          </tr>
        </thead>
        <tbody>{children}</tbody>
      </table>
    </div>
  )
}

function Empty({ children }: { children: ReactNode }) {
  return <Notice state="empty">{children}</Notice>
}

function Failed({ what, error }: { what: string; error: string }) {
  return <Notice state="error">{cantLoad(what, error)}</Notice>
}

function Loading() {
  return <Notice state="loading">Loading…</Notice>
}

function Tabs<T extends string>({ value, options, onChange, label }: { value: T; options: readonly T[]; onChange: (v: T) => void; label: string }) {
  return (
    <div className="flex rounded-[3px] border border-line text-xs" role="group" aria-label={label}>
      {options.map((o) => (
        <button
          key={o}
          type="button"
          aria-pressed={value === o}
          onClick={() => onChange(o)}
          className={`px-2.5 py-1 capitalize transition-colors ${value === o ? 'bg-ink text-bg' : 'text-muted hover:text-ink'}`}
        >
          {o}
        </button>
      ))}
    </div>
  )
}

// ---- screens and fact cards ----

const FACT_NAMES: Record<string, string> = {
  mint_authority: 'Mint authority live',
  freeze_authority: 'Freeze authority live',
  honeypot: 'Honeypot',
  gt_score: 'GeckoTerminal score',
  top10_ex_pool_pct: 'Top 10 holders (ex pool), %',
  reserve_usd: 'Reserve, USD',
  pool_age_h: 'Pool age, h',
  pumpswap: 'PumpSwap pool',
  lp_outstanding: 'LP tokens outstanding',
  canonical: "Token's main pool",
}

function factValue(f: Fact) {
  if (f.value == null) return '–'
  return Math.abs(f.value) >= 1000 ? int(f.value) : String(Math.round(f.value * 100) / 100)
}

/** The evidence refs a fact rests on, as links. */
function Refs({ refs }: { refs: unknown[] }) {
  const links = refs
    .map((r) => (r && typeof r === 'object' ? (r as Record<string, unknown>) : null))
    .filter((r): r is Record<string, unknown> => r != null)
    .map((r) => ({ href: citeHref(r), label: citeLabel(r) }))
    .filter((x) => x.href)
  if (!links.length) return <span className="text-muted">–</span>
  return (
    <>
      {links.map((l, i) => (
        <a key={i} href={l.href!} target="_blank" rel="noreferrer" title={l.label} className="mr-1 text-xs">
          [{i + 1}]
        </a>
      ))}
    </>
  )
}

export function ScreenCard({ screen }: { screen: Screen }) {
  return (
    <div className="flex flex-col gap-3">
      <p className="text-sm">
        <Badge health={screen.pass ? 'good' : 'critical'} label={screen.pass ? 'Passed the screen' : 'Failed the screen'} />{' '}
        <span className="text-muted">
          screen {screen.id}, {t(screen.at)}, rules {screen.config_hash}
        </span>
      </p>
      <div className="grid grid-cols-1 gap-2 sm:grid-cols-2 lg:grid-cols-3">
        {Object.entries(screen.facts).map(([k, f]) => (
          <div key={k} className="rounded-[3px] border border-line p-2">
            <div className="text-xs text-muted">{FACT_NAMES[k] ?? k}</div>
            <div className="flex items-baseline justify-between gap-2">
              <span className="num font-mono">{factValue(f)}</span>
              <Refs refs={f.evidence ?? []} />
            </div>
            {f.note && <div className="text-xs text-muted">{f.note}</div>}
          </div>
        ))}
      </div>
      <ul className="flex flex-col gap-1 text-sm">
        {screen.rules.map((r) => (
          <li key={r.rule} className="flex flex-wrap gap-x-2">
            <Badge health={r.pass ? 'good' : 'critical'} label={r.rule} />
            <code className="text-xs text-muted">{r.expr}</code>
            {!r.pass && <span className="text-xs">{r.reason}</span>}
          </li>
        ))}
      </ul>
    </div>
  )
}

function ScreenLoader({ id }: { id: number }) {
  const s = usePoll(() => agent.describe<Screen>('screen', id), 60_000, [id])
  if (s.error && !s.data) return <Failed what="the screen" error={s.error} />
  if (!s.data) return <Notice state="loading">Loading the screen…</Notice>
  return <ScreenCard screen={s.data} />
}

// ---- Discover ----

const HOURS = ['6', '24', '72'] as const

/** Pools the brain found and screened: what passed, what failed and why. */
export function Discover() {
  const [hours, setHours] = useState<(typeof HOURS)[number]>('24')
  const [open, setOpen] = useState<number | null>(null)
  const c = usePoll(() => agent.candidates(Number(hours)), 30_000, [hours])
  const rows = c.data ?? []
  const passed = rows.filter((r) => r.pass).length
  return (
    <>
      <Header
        title="Discover"
        note="Pools found by discovery, each screened by fixed rules over facts with evidence: authorities, holders, liquidity, age, LP burned, the token's main pool. A failed rule says why."
      >
        <Tabs value={hours} options={HOURS} onChange={setHours} label="Time range (hours)" />
      </Header>
      <div className="grid grid-cols-1 gap-4 sm:grid-cols-3">
        <StatTile label={`Screened, last ${hours} h`} value={c.data ? int(rows.length) : '–'} />
        <StatTile label="Passed" value={c.data ? int(passed) : '–'} note="added to the agenda" />
        <StatTile label="Failed" value={c.data ? int(rows.length - passed) : '–'} />
      </div>
      <Card title="Screened pools" sources={['coingecko', 'solana', 'brain']}>
        {c.error && !c.data && <Failed what="the screened pools" error={c.error} />}
        {!c.data && !c.error && <Loading />}
        {c.data && !rows.length && <Empty>Nothing screened in the last {hours} hours. Discovery screens new pools from CoinGecko as it finds them.</Empty>}
        {rows.length > 0 && (
          <Table head={['Verdict', 'Pool', 'Why', 'Screened']}>
            {rows.map((r: Candidate) => (
              <CandidateRow key={r.screen} r={r} open={open === r.screen} toggle={() => setOpen(open === r.screen ? null : r.screen)} />
            ))}
          </Table>
        )}
      </Card>
    </>
  )
}

function CandidateRow({ r, open, toggle }: { r: Candidate; open: boolean; toggle: () => void }) {
  return (
    <>
      <tr className="border-t border-line align-top">
        <td className="py-1.5 pr-3">
          <button type="button" onClick={toggle} aria-expanded={open} className="text-left">
            <Badge health={r.pass ? 'good' : 'critical'} label={r.pass ? 'Pass' : 'Fail'} />
          </button>
        </td>
        <td className="py-1.5 pr-3">
          <Subject s={`pool:${r.pool}`} />
        </td>
        <td className="py-1.5 pr-3 text-xs">
          {r.failed.length ? r.failed.map((f) => <div key={f.rule}>{f.reason || f.rule}</div>) : <span className="text-muted">every rule passed</span>}
        </td>
        <td className="whitespace-nowrap py-1.5 pr-3 text-xs text-muted">
          {t(r.at)}{' '}
          <button type="button" onClick={toggle} className="ml-1 underline">
            {open ? 'hide' : 'facts'}
          </button>
        </td>
      </tr>
      {open && (
        <tr>
          <td colSpan={4} className="pb-4">
            <ScreenLoader id={r.screen} />
          </td>
        </tr>
      )}
    </>
  )
}

// ---- Agenda ----

const STATES = ['open', 'done', 'dismissed', 'expired', 'all'] as const
const KIND_NAMES: Record<string, string> = {
  candidate: 'New candidate',
  policy_suspended: 'Policy suspended',
  policy_expiring: 'Policy expiring',
  screen_changed: 'Screen changed',
  stale_memo: 'Memo gone stale',
}
const STATE_HEALTH: Record<string, Health> = { open: 'warning', done: 'good', dismissed: 'serious', expired: 'critical' }

function Outcome({ o }: { o: Record<string, unknown> | null }) {
  if (!o) return <span className="text-muted">–</span>
  if (typeof o.memo === 'number') return <a href={`#/memo/${o.memo}`}>memo {o.memo}</a>
  if (typeof o.policy === 'string') return <a href={`#/opportunities/${encodeURIComponent(o.policy)}`}>policy {o.policy}</a>
  if (typeof o.reason === 'string') return <span>{o.reason}</span>
  return <code className="text-xs">{JSON.stringify(o)}</code>
}

/** What deserves an agent's look, who took it and what came of it. */
export function Agenda() {
  const [state, setState] = useState<(typeof STATES)[number]>('open')
  const a = usePoll(() => agent.agenda(state), 10_000, [state])
  const m = usePoll(() => agent.memos(), 30_000)
  const items = a.data ?? []
  return (
    <>
      <Header
        title="Agenda"
        note="The brain ranks what deserves a look; agents (Claude Code sessions with a key) take an item, then finish it with a memo or a policy proposal, or dismiss it with a reason. Items nobody takes expire."
      >
        <Tabs value={state} options={STATES} onChange={setState} label="Agenda state" />
      </Header>
      <Approvals />
      <Card title={`Items: ${state}`} sources={['brain', 'coingecko']}>
        {a.error && !a.data && <Failed what="the agenda" error={a.error} />}
        {!a.data && !a.error && <Loading />}
        {a.data && !items.length && (
          <Empty>
            {state === 'open' || state === 'all'
              ? `Nothing ${state === 'all' ? 'yet' : 'open'}. The brain adds items as discovery screens new pools and policies change; agents take them over MCP.`
              : `Nothing ${state} yet.`}
          </Empty>
        )}
        {items.length > 0 && (
          <Table head={['Score', 'What', 'Subject', 'Why', 'Who', 'Outcome']}>
            {items.map((i: AgendaItem) => (
              <tr key={i.id} className="border-t border-line align-top">
                <td className="num py-1.5 pr-3 font-mono text-xs">{i.score.toFixed(1)}</td>
                <td className="py-1.5 pr-3">
                  <Badge health={STATE_HEALTH[i.state] ?? 'warning'} label={KIND_NAMES[i.kind] ?? i.kind} />
                </td>
                <td className="py-1.5 pr-3">
                  <Subject s={i.subject} />
                </td>
                <td className="py-1.5 pr-3 text-xs">{i.reason}</td>
                <td className="py-1.5 pr-3 text-xs">
                  {i.state === 'open' && i.claimed_by ? (
                    <>
                      <Author a={i.claimed_by} /> <span className="text-muted">until {t(i.claimed_until)}</span>
                    </>
                  ) : i.done_by ? (
                    <>
                      <Author a={i.done_by} /> <span className="text-muted">{t(i.done_at)}</span>
                    </>
                  ) : (
                    <span className="text-muted">{i.state === 'open' ? `untaken, expires ${t(i.expires_at)}` : '–'}</span>
                  )}
                </td>
                <td className="py-1.5 pr-3 text-xs">
                  <Outcome o={i.outcome} />
                </td>
              </tr>
            ))}
          </Table>
        )}
      </Card>
      <Card title="Memos">
        <MemoList memos={m.data} error={m.error} />
      </Card>
    </>
  )
}

// ---- approvals ----

const TOKEN_KEY = 'mb.owner_token'
const btn = 'rounded-[3px] border px-3 py-1 text-sm transition-[transform,background-color] active:translate-y-px disabled:opacity-50'

/** Requests from agents that wait for the owner: a live policy, a model
 * promotion, the kill switch off, a mandate change. Approve or decline
 * inline with the owner token (kept for this tab only, as in the Live view). */
export function Approvals() {
  const [token, setToken] = useState(() => sessionStorage.getItem(TOKEN_KEY) ?? '')
  const [entered, setEntered] = useState(token)
  const [tick, setTick] = useState(0)
  // Stamped with when it was read, so expiry counts from then.
  const list = usePoll(() => (token ? approvalsApi.list(token).then((v) => ({ ...v, at: Date.now() })) : Promise.resolve(null)), 10_000, [token, tick])
  // The last decision's result, kept after its row moves to the decided list.
  const [last, setLast] = useState<{ ok: boolean; text: string } | null>(null)
  const refresh = useCallback((r: { ok: boolean; text: string }) => {
    setLast(r)
    setTick((n) => n + 1)
  }, [])
  const now = list.data?.at ?? 0
  const { pending, decided } = splitApprovals(list.data?.approvals ?? [], now)
  const save = () => {
    sessionStorage.setItem(TOKEN_KEY, entered.trim())
    setToken(entered.trim())
  }
  return (
    <section aria-label="Awaiting your approval" className="flex flex-col gap-3 rounded-[4px] border border-line bg-card p-5">
      <div className="flex flex-wrap items-baseline justify-between gap-2">
        <h2 className="text-base font-medium">Awaiting your approval{pending.length ? ` (${pending.length})` : ''}</h2>
        <p className="text-xs text-muted">Agents can ask; only you decide. Approving checks the request again now and carries it out only if every check passes.</p>
      </div>
      {!token || list.error === 'The owner token was not accepted.' ? (
        <form
          className="flex flex-wrap items-end gap-2"
          onSubmit={(e) => {
            e.preventDefault()
            save()
          }}
        >
          <label className="flex min-w-0 flex-1 flex-col gap-1 text-sm">
            <span className="text-muted">{token ? 'The owner token was not accepted. Try again:' : 'Enter the owner token to see what agents are asking for.'}</span>
            <input
              type="password"
              autoComplete="off"
              value={entered}
              onChange={(e) => setEntered(e.target.value)}
              className="w-full min-w-0 rounded-[3px] border border-line bg-bg px-2.5 py-1.5 font-mono text-sm"
              placeholder="MB_OWNER_TOKEN"
              aria-label="Owner token"
            />
          </label>
          <button type="submit" className={`${btn} border-transparent bg-ink text-bg`} disabled={!entered.trim()}>
            Show requests
          </button>
        </form>
      ) : list.error && !list.data ? (
        <Failed what="the requests" error={list.error} />
      ) : !list.data ? (
        <Loading />
      ) : (
        <>
          {last && (
            <p className="text-sm" role="status" data-k="result">
              <Badge health={last.ok ? 'good' : 'serious'} label={last.text} />
            </p>
          )}
          {!pending.length && <Empty>Nothing is waiting for you. Requests appear here when an agent asks for something only you can allow.</Empty>}
          {pending.length > 0 && (
            <ul className="flex flex-col divide-y divide-line" data-k="pending">
              {pending.map((a) => (
                <PendingRow key={a.id} a={a} now={now} token={token} onDone={refresh} />
              ))}
            </ul>
          )}
          {decided.length > 0 && (
            <details className="text-sm" data-k="decided">
              <summary className="cursor-pointer text-muted">Decided ({decided.length})</summary>
              <ul className="mt-2 flex flex-col gap-2">
                {decided.map((a) => (
                  <li key={a.id} className="flex flex-col gap-0.5" data-approval={a.id}>
                    <span className="flex flex-wrap items-center gap-x-2">
                      <Badge health={STATUS_HEALTH[a.status]} label={actionName(a.action)} />
                      <span className="text-xs text-muted">
                        asked by {asker(a.requested_by)}, {t(a.created_at)}
                        {a.decided_at ? `; decided ${t(a.decided_at)}` : ''}
                      </span>
                    </span>
                    <span className="text-xs">{a.summary}</span>
                    <span className="text-xs text-muted">{outcomeWords(a)}</span>
                  </li>
                ))}
              </ul>
            </details>
          )}
        </>
      )}
    </section>
  )
}

function PendingRow({ a, now, token, onDone }: { a: Approval; now: number; token: string; onDone: (r: { ok: boolean; text: string }) => void }) {
  const [busy, setBusy] = useState(false)
  const [declining, setDeclining] = useState(false)
  const [reason, setReason] = useState('')
  const [result, setResult] = useState<{ ok: boolean; text: string } | null>(null)
  const decide = (decision: 'approve' | 'decline') => {
    setBusy(true)
    approvalsApi
      .decide(token, a.id, decision, decision === 'decline' ? reason.trim() : undefined)
      .then((r) => ({ ok: r.status === 'approved', text: `${actionName(a.action)}: ${outcomeWords(r)}` }))
      .catch((e: Error) => ({ ok: false, text: e.message }))
      .then((r) => {
        setResult(r)
        setBusy(false)
        setDeclining(false)
        onDone(r)
      })
  }
  return (
    <li className="flex flex-col gap-2 py-3" data-approval={a.id}>
      <div className="flex flex-wrap items-start justify-between gap-3">
        <div className="flex min-w-0 flex-col gap-0.5">
          <span className="text-sm font-medium">{actionName(a.action)}</span>
          <span className="text-sm">{a.summary}</span>
          <span className="text-xs text-muted">
            Asked by {asker(a.requested_by)}, {t(a.created_at)}; expires {expiresIn(a.expires_at, now)}
          </span>
        </div>
        {!result && !declining && (
          <div className="flex shrink-0 gap-2">
            <button type="button" className={`${btn} border-transparent bg-ink text-bg`} disabled={busy} onClick={() => decide('approve')}>
              {busy ? 'Checking…' : 'Approve'}
            </button>
            <button type="button" className={`${btn} border-line hover:bg-surface`} disabled={busy} onClick={() => setDeclining(true)}>
              Decline
            </button>
          </div>
        )}
      </div>
      {declining && !result && (
        <form
          className="flex flex-wrap items-center gap-2"
          onSubmit={(e) => {
            e.preventDefault()
            decide('decline')
          }}
        >
          <input
            autoFocus
            value={reason}
            onChange={(e) => setReason(e.target.value)}
            placeholder="Why not? (optional; the agent sees it)"
            aria-label="Reason for declining"
            className="min-w-0 flex-1 rounded-[3px] border border-line bg-bg px-2.5 py-1 text-sm"
          />
          <button type="submit" className={`${btn} border-transparent bg-ink text-bg`} disabled={busy}>
            Decline
          </button>
          <button type="button" className={`${btn} border-line hover:bg-surface`} disabled={busy} onClick={() => setDeclining(false)}>
            Cancel
          </button>
        </form>
      )}
      {result && (
        <p className="text-sm" role="status">
          <Badge health={result.ok ? 'good' : 'serious'} label={result.text} />
        </p>
      )}
    </li>
  )
}

function MemoList({ memos, error }: { memos: MemoBrief[] | null; error: string | null }) {
  if (error && !memos) return <Failed what="the memos" error={error} />
  if (!memos) return <Loading />
  if (!memos.length) return <Empty>No memos yet. Agents write them over MCP after taking an agenda item; every number in one links to the data it came from.</Empty>
  return (
    <Table head={['Memo', 'Subject', 'Author', 'Read', 'Fed', 'Written']}>
      {memos.map((x) => (
        <tr key={x.id} className="border-t border-line align-top">
          <td className="py-1.5 pr-3">
            <a href={`#/memo/${x.id}`}>{x.title}</a>{' '}
            {x.grounded ? <Badge health="good" label="Grounded" /> : <Badge health="critical" label="Not grounded" />}
          </td>
          <td className="py-1.5 pr-3">
            <Subject s={x.subject} />
          </td>
          <td className="py-1.5 pr-3 text-xs">
            <Author a={x.author} />
            {x.model && <span className="text-muted"> · {x.model}</span>}
          </td>
          <td className="num py-1.5 pr-3 font-mono text-xs">{x.reads}</td>
          <td className="py-1.5 pr-3 text-xs">{x.fed_policy ? <a href={`#/opportunities/${encodeURIComponent(x.fed_policy)}`}>{x.fed_policy}</a> : '–'}</td>
          <td className="whitespace-nowrap py-1.5 pr-3 text-xs text-muted">{t(x.created_at)}</td>
        </tr>
      ))}
    </Table>
  )
}

// ---- Memo ----

/** One memo: every number links to the data it was found in. */
export function MemoView({ id }: { id: number }) {
  // Fetched once per visit (each fetch counts as a read).
  const m = usePoll(() => agent.describe<Memo>('memo', id), 3_600_000, [id])
  const memo = m.data
  if (!memo)
    return (
      <>
        <PageHeader title={`Memo ${id}`} />
        {m.error ? <Failed what={`memo ${id}`} error={m.error} /> : <Notice state="loading">Loading memo {id}…</Notice>}
      </>
    )
  const links = memo.body.links ?? []
  return (
    <>
      <Header
        title={memo.title}
        note={
          <>
            <Subject s={memo.subject} /> · by <Author a={memo.author} />
            {memo.model && ` (${memo.model})`} · {t(memo.created_at)} · read {memo.reads} times ·{' '}
            <ProofLink record={`memo:${memo.id}`} label="proof it was written then" />
            {memo.fed_policy && (
              <>
                {' '}
                · fed <a href={`#/opportunities/${encodeURIComponent(memo.fed_policy)}`}>{memo.fed_policy}</a>
              </>
            )}
          </>
        }
      >
        {memo.grounded ? (
          <Badge health="good" label={`Grounded: ${memo.numbers} numbers checked`} />
        ) : (
          <Badge health="critical" label="Not grounded" />
        )}
      </Header>
      {memo.body.sections.map((sec, si) => (
        <Card key={si} title={sec.heading}>
          <ol className="flex flex-col gap-3">
            {sec.statements.map((st, ti) => {
              const segs = segments(
                st.text,
                links.filter((l) => l.section === si && l.statement === ti),
                st.cites,
              )
              return (
                <li key={ti} className="flex flex-col gap-1">
                  <p className="max-w-[75ch]">
                    {segs.map((g, k) =>
                      g.cite ? (
                        <a
                          key={k}
                          href={citeHref(g.cite) ?? undefined}
                          target="_blank"
                          rel="noreferrer"
                          title={`Found in ${citeLabel(g.cite)}`}
                          className="num font-mono"
                        >
                          {g.text}
                          <sup className="ml-0.5 text-xs">{(g.citeIndex ?? 0) + 1}</sup>
                        </a>
                      ) : (
                        <span key={k}>{g.text}</span>
                      ),
                    )}
                  </p>
                  {st.cites.length > 0 && (
                    <p className="text-xs text-muted">
                      {st.cites.map((c, ci) => {
                        const href = citeHref(c)
                        return (
                          <span key={ci} className="mr-3">
                            {ci + 1}.{' '}
                            {href ? (
                              <a href={href} target="_blank" rel="noreferrer">
                                {citeLabel(c)}
                              </a>
                            ) : (
                              citeLabel(c)
                            )}
                          </span>
                        )
                      })}
                    </p>
                  )}
                </li>
              )
            })}
          </ol>
        </Card>
      ))}
      <Attribution sources={['coingecko', 'solana', 'brain']} />
    </>
  )
}

// ---- Opportunities ----

const POLICY_HEALTH: Record<string, Health> = { active: 'good', pending: 'warning', suspended: 'serious', expired: 'critical', removed: 'critical' }

/** Paper policies, each traced to the proposal, memo, screen and replay behind it. */
export function Opportunities({ name }: { name?: string }) {
  const pol = usePoll(exec.policies, 5000)
  const props = usePoll(agent.proposals, 15_000)
  const st = usePoll(agent.status, 15_000)
  const byName = useMemo(() => {
    const m = new Map<string, ProposalBrief>()
    for (const p of props.data ?? []) if (p.accepted && !m.has(p.policy)) m.set(p.policy, p)
    return m
  }, [props.data])
  const policies = pol.data?.policies ?? []
  const refused = (props.data ?? []).filter((p) => !p.accepted)
  const gen = st.data?.generated_policies
  return (
    <>
      <Header
        title="Opportunities"
        note="Policies the engine runs on paper. Agent-proposed ones were built from a template for one pool, checked against the owner's mandate, replayed on recorded data and given an expiry and invalidations before loading."
      >
        <Paper />
      </Header>
      <div className="grid grid-cols-1 gap-4 sm:grid-cols-3">
        <StatTile label="Agent policies active" value={gen ? `${gen.active.length} of ${gen.max}` : '–'} note="the mandate's limit" />
        <StatTile label="Proposals refused" value={int(refused.length)} note="recent" />
        <StatTile label="Memos, 7 days" value={st.data ? int(st.data.memos_7d.grounded) : '–'} note={st.data ? `${st.data.memos_7d.read} read · ${st.data.memos_7d.fed_a_policy} fed a policy` : undefined} />
      </div>
      <Card title="Policies">
        {pol.error && !pol.data && <Failed what="the policies" error={pol.error} />}
        {!pol.data && !pol.error && <Loading />}
        {pol.data && !policies.length && (
          <Empty>
            No policies loaded. Agents propose them over MCP, each checked against the mandate and replayed first; the owner loads one with{' '}
            <code className="font-mono text-xs">mb policy load</code>.
          </Empty>
        )}
        {policies.length > 0 && (
          <Table head={['Policy', 'State', 'Proposed by', 'Behind it', 'Open', 'P&L today']}>
            {policies.map((p) => {
              const pr = byName.get(p.name)
              const state = p.engine?.state ?? p.owner_state ?? 'unknown'
              const selected = name === p.name
              return (
                <tr key={p.name} className={`border-t border-line align-top ${selected ? 'bg-bg' : ''}`}>
                  <td className="py-1.5 pr-3">
                    <a href={`#/opportunities/${encodeURIComponent(p.name)}`}>{p.name}</a> <span className="text-xs text-muted">v{p.version}</span>
                  </td>
                  <td className="py-1.5 pr-3">
                    <Badge health={POLICY_HEALTH[state] ?? 'warning'} label={state} />
                    {p.engine?.reason && state !== 'active' && <div className="text-xs text-muted">{p.engine.reason}</div>}
                  </td>
                  <td className="py-1.5 pr-3 text-xs">{pr ? <Author a={pr.author} /> : <span className="text-muted">owner (hand-loaded)</span>}</td>
                  <td className="py-1.5 pr-3 text-xs">
                    {pr?.memo != null && (
                      <a href={`#/memo/${pr.memo}`} className="mr-2">
                        memo {pr.memo}
                      </a>
                    )}
                    {pr?.screen != null && <span className="text-muted">screen {pr.screen}</span>}
                    {!pr && '–'}
                  </td>
                  <td className="num py-1.5 pr-3 font-mono text-xs">{p.engine?.open_positions ?? 0}</td>
                  <td className="num py-1.5 pr-3 font-mono text-xs">{p.engine ? `${p.engine.realized_pnl_today_sol.toFixed(4)} SOL` : '–'}</td>
                </tr>
              )
            })}
          </Table>
        )}
      </Card>
      {name && <PolicyDrill name={name} />}
      <Card title="Refused proposals">
        {props.error && !props.data ? (
          <Failed what="the proposals" error={props.error} />
        ) : !props.data ? (
          <Loading />
        ) : !refused.length ? (
          <Empty>None recently. A proposal that fails a check (the mandate, the screen, the replay) shows here with the check it failed.</Empty>
        ) : (
          <Table head={['Policy', 'By', 'Failed checks', 'When']}>
            {refused.map((p) => (
              <tr key={p.id} className="border-t border-line align-top">
                <td className="py-1.5 pr-3">
                  {p.policy} <ProofLink record={`proposal:${p.id}`} />
                </td>
                <td className="py-1.5 pr-3 text-xs">
                  <Author a={p.author} />
                </td>
                <td className="py-1.5 pr-3 text-xs">
                  {(p.failed ?? []).map((c) => (
                    <div key={c.check}>
                      <strong>{c.check}</strong>: {c.detail}
                    </div>
                  ))}
                </td>
                <td className="whitespace-nowrap py-1.5 pr-3 text-xs text-muted">{t(p.created_at)}</td>
              </tr>
            ))}
          </Table>
        )}
      </Card>
    </>
  )
}

function PolicyDrill({ name }: { name: string }) {
  const d = usePoll(() => agent.describe<PolicyDetail>('policy', name), 15_000, [name])
  if (d.error && !d.data) return <Failed what={`policy ${name}`} error={d.error} />
  if (!d.data) return <Notice state="loading">Loading {name}…</Notice>
  const { proposal, memo, screen, policy } = d.data
  const sim = proposal?.sim
  return (
    <Card title={`${name}: what it rests on`} sources={['coingecko', 'solana', 'brain']}>
      {!d.data.generated && <p className="text-sm">Hand-loaded by the owner: no proposal, memo or screen behind it.</p>}
      {proposal && (
        <div className="flex flex-col gap-2">
          <p className="text-sm">
            Proposal {proposal.id} by <Author a={proposal.author} />
            {proposal.model && ` (${proposal.model})`}, {t(proposal.created_at)}
            {proposal.session && <span className="text-muted"> · session {proposal.session}</span>} ·{' '}
            <ProofLink record={`proposal:${proposal.id}`} label="proof of the proposal" />
            {/^[0-9a-f]{64}$/i.test(policy.hash) && (
              <>
                {' '}
                · <ProofLink record={`policy:${policy.hash.toLowerCase()}`} label="proof of the policy" />
              </>
            )}
          </p>
          <ul className="grid grid-cols-1 gap-1 text-sm sm:grid-cols-2">
            {proposal.checks.map((c) => (
              <li key={c.check}>
                <Badge health={c.pass ? 'good' : 'critical'} label={c.check} /> <span className="text-xs text-muted">{c.detail}</span>
              </li>
            ))}
          </ul>
          {proposal.warnings.length > 0 && (
            <ul className="text-sm">
              {proposal.warnings.map((w) => (
                <li key={w}>
                  <Badge health="warning" label="Warning" /> {w}
                </li>
              ))}
            </ul>
          )}
          <p className="text-sm">
            <strong>Replay</strong> <Paper />{' '}
            {sim?.trades != null ? (
              <>
                over the {sim.hours} h before it loaded: {sim.trades} trades, {sim.wins} wins, {sim.pnl_sol?.toFixed(4)} SOL
              </>
            ) : (
              <span className="text-muted">{sim?.skipped ?? 'not run'}</span>
            )}
          </p>
        </div>
      )}
      <div className="flex flex-col gap-1 text-sm">
        <strong>Entry</strong>
        <code className="whitespace-pre-wrap text-xs">{policy.policy.entry}</code>
      </div>
      {memo && (
        <p className="text-sm">
          <strong>Memo</strong> <a href={`#/memo/${memo.id}`}>{memo.title}</a>{' '}
          {memo.grounded && <Badge health="good" label="Grounded" />}
        </p>
      )}
      {screen && (
        <div className="flex flex-col gap-2">
          <strong className="text-sm">Screen</strong>
          <ScreenCard screen={screen} />
        </div>
      )}
    </Card>
  )
}

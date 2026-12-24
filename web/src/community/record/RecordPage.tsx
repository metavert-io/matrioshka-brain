// The public track record (#/record): the brain's
// flags on recent graduates (its verdict at graduation, its first check 15
// minutes later, its takes), each with when it was recorded, where it was
// sealed (on Solana, or not yet while anchoring is off) and what happened
// next, matches and misses alike, with totals and the base rate beside them
// (threat model TM-71). Built on the receipts; each flag links to its proof
// page. Loaded on demand.
import { useCallback, useEffect, useState } from 'react'
import { Attribution, Badge, Notice, PageHeader } from '../../components/ui'
import { cantLoad } from '../../states'
import { input, plain } from '../ui'
import { Section } from '../developers/parts'
import { anchorKeyLine, baseRateLine, grid, KINDS, kindWords, loadRecord, notCountedLine, notCountedYetWords, proofHref, RESULTS, resultHealth, resultWords, sealUrl, totalsLine, verdictWords, when, type KindTotals, type RecordFlag, type RecordQuery, type RecordView } from './record'

const NOTE =
  'The brain’s flags on the coins that graduated from pump.fun recently: its verdict seconds after graduating, its first check 15 minutes later (never its later re-checks) and its takes, each with when it was recorded, whether it is sealed on Solana, and what happened next. A flag counts only if it was sealed on Solana before its outcome could be seen. Matches and misses are counted the same way, beside how many of the same coins died anyway. A coin no check failed is not rated safe. Facts, not advice.'

const DAYS = [1, 3, 7, 14]

export default function RecordPage() {
  const [q, setQ] = useState<RecordQuery>({ days: 7, kind: 'all', result: 'all', offset: 0 })
  const [v, setV] = useState<RecordView | null>(null)
  const [more, setMore] = useState<RecordFlag[]>([])
  const [error, setError] = useState<string | null>(null)
  const [loading, setLoading] = useState(true)
  const load = useCallback(async (query: RecordQuery) => {
    setLoading(true)
    try {
      const r = await loadRecord(query)
      if (query.offset > 0) setMore((m) => [...m, ...r.flags])
      else {
        setV(r)
        setMore([])
      }
      setError(null)
    } catch (e) {
      setError((e as Error).message)
    } finally {
      setLoading(false)
    }
  }, [])
  useEffect(() => {
    const t = setTimeout(() => void load(q), 0)
    return () => clearTimeout(t)
  }, [q, load])
  const pick = (p: Partial<RecordQuery>) => setQ((x) => ({ ...x, ...p, offset: 0 }))
  const flags = v ? [...v.flags, ...more] : []
  return (
    <>
      <PageHeader title="Track record" note={NOTE} />
      {error && !v ? (
        <Section title="The record">
          <Notice state="error">{cantLoad('the record', error)}</Notice>
        </Section>
      ) : !v ? (
        <div data-state="loading" aria-label="Loading" className="h-40 rounded-[4px] bg-surface" />
      ) : (
        <>
          <Totals v={v} />
          <Section title="Flags" note={`${v.page.total.toLocaleString('en-US')} in ${v.window.words}, newest first.`}>
            <div className="flex flex-wrap items-center gap-2" role="group" aria-label="Filters">
              <label className="sr-only" htmlFor="record-days">
                Days
              </label>
              <select id="record-days" data-testid="record-days" className={`${input} w-auto`} value={q.days} onChange={(e) => pick({ days: Number(e.target.value) })}>
                {DAYS.map((d) => (
                  <option key={d} value={d}>
                    {d === 1 ? 'The last day' : `The last ${d} days`}
                  </option>
                ))}
              </select>
              <label className="sr-only" htmlFor="record-kind">
                Kind
              </label>
              <select id="record-kind" data-testid="record-kind" className={`${input} w-auto`} value={q.kind} onChange={(e) => pick({ kind: e.target.value })}>
                {KINDS.map((k) => (
                  <option key={k.key} value={k.key}>
                    {k.label}
                  </option>
                ))}
              </select>
              <label className="sr-only" htmlFor="record-result">
                Result
              </label>
              <select id="record-result" data-testid="record-result" className={`${input} w-auto`} value={q.result} onChange={(e) => pick({ result: e.target.value })}>
                {RESULTS.map((r) => (
                  <option key={r.key} value={r.key}>
                    {r.label}
                  </option>
                ))}
              </select>
              {loading && <span className="text-xs text-muted">Reading…</span>}
            </div>
            {flags.length === 0 ? (
              <Notice state="empty">No flags here. The brain flags each coin that graduates from pump.fun: as it graduates and 15 minutes later.</Notice>
            ) : (
              <ul data-testid="record-flags" className="flex flex-col divide-y divide-line">
                {flags.map((f) => (
                  <Flag key={f.record} f={f} />
                ))}
              </ul>
            )}
            {flags.length < v.page.total && (
              <button type="button" className={`${plain} self-start`} disabled={loading} onClick={() => setQ((x) => ({ ...x, offset: flags.length }))}>
                Older flags
              </button>
            )}
          </Section>
          <Section title="How it’s counted">
            <dl data-testid="record-definitions" className="flex flex-col gap-2">
              {Object.entries(v.definitions).map(([k, d]) => (
                <div key={k}>
                  <dt className="text-xs font-medium tracking-wide text-muted uppercase">{k.replace(/_/g, ' ')}</dt>
                  <dd>{d}</dd>
                </div>
              ))}
            </dl>
            <p className="text-xs text-muted">
              Each flag’s proof page shows what was recorded and, once sealed, checks it against Solana in your browser. <a href="#/proofs">All proofs</a>
            </p>
          </Section>
          <Attribution sources={['solana', 'brain']} />
        </>
      )}
    </>
  )
}

function Totals({ v }: { v: RecordView }) {
  const t = v.totals
  return (
    <Section title={`The record, ${v.window.words}`} note={v.anchoring.words}>
      {v.counting && (
        <p data-testid="record-counting" className="text-sm font-medium">
          {v.counting.words}
        </p>
      )}
      <p data-testid="record-totals" className="text-base font-medium">
        {totalsLine(t)}
      </p>
      {notCountedLine(t) && (
        <p data-testid="record-not-counted" className="text-sm">
          {notCountedLine(t)}
        </p>
      )}
      {baseRateLine(t) && (
        <p data-testid="record-base-rate" className="text-sm">
          {baseRateLine(t)}
        </p>
      )}
      <p data-testid="record-summary" className="text-xs text-muted">
        {t.flags.toLocaleString('en-US')} flags on {t.coins.toLocaleString('en-US')} coins; {notCountedYetWords(t, v.settle_hours)}; {t.takes} takes, which call nothing. Sealed on Solana: {t.sealed.sealed} of {t.flags}.
      </p>
      {anchorKeyLine(v) && (
        <p data-testid="record-anchor-key" className="break-all text-xs text-muted">
          {anchorKeyLine(v)}
        </p>
      )}
      {v.capped && <p className="text-xs text-muted">This window had more graduates than one answer reads: the newest 5,000 are counted. Pick fewer days for all of them.</p>}
      <div className="grid gap-4 sm:grid-cols-2">
        <Grid title="Verdicts at graduation" k={t.verdict} testid="record-grid-verdict" />
        <Grid title="First checks, 15 minutes after graduating" k={t.check} testid="record-grid-check" />
      </div>
    </Section>
  )
}

function Grid({ title, k, testid }: { title: string; k: KindTotals; testid: string }) {
  return (
    <table data-testid={testid} className="w-full text-left text-sm">
      <caption className="pb-1 text-left text-xs text-muted">
        {title}: {k.counted} counted of {k.flags}
      </caption>
      <thead className="text-xs text-muted">
        <tr>
          <th className="py-1 font-normal">The brain said</th>
          <th className="py-1 font-normal">Then died within a day</th>
          <th className="py-1 font-normal">Lived the day</th>
        </tr>
      </thead>
      <tbody>
        {grid(k).map((r) => (
          <tr key={r.row} className="border-t border-line">
            <td className="py-1">{r.row}</td>
            <td className="num py-1" data-hit={r.hit === 'died' ? 'true' : 'false'}>
              {r.died} {r.hit === 'died' ? '(matched)' : '(didn’t match)'}
            </td>
            <td className="num py-1" data-hit={r.hit === 'lived' ? 'true' : 'false'}>
              {r.lived} {r.hit === 'lived' ? '(matched)' : '(didn’t match)'}
            </td>
          </tr>
        ))}
      </tbody>
    </table>
  )
}

function Flag({ f }: { f: RecordFlag }) {
  const proof = proofHref(f.record)
  const seal = sealUrl(f)
  return (
    <li data-record={f.record} data-result={f.result} data-sealed={f.sealed} data-seal-check={f.seal_check} className="flex flex-col gap-1 py-3 text-sm">
      <div className="flex flex-wrap items-baseline justify-between gap-x-3 gap-y-1">
        <span className="min-w-0">
          <a href={`#/check/${f.coin.mint}`} className="font-medium">
            {f.coin.name}
          </a>
          <span className="ml-2 text-xs text-muted">
            {kindWords(f.kind)}
            {f.verdict ? `: ${verdictWords(f.verdict)}` : ''} · {when(f.at)}
          </span>
        </span>
        <Badge health={resultHealth(f.result)} label={resultWords(f)} />
      </div>
      {f.reasons.length > 0 && <p className="text-muted">Why: {f.reasons.join('; ')}</p>}
      {f.words && <p className="text-muted">“{f.words}”</p>}
      <p>{f.outcome.line}</p>
      <p className="text-xs text-muted">
        {f.receipt}
        {f.kind !== 'take' && f.seal_words ? ` · ${f.seal_words}` : ''}
        {!f.counted && f.kind !== 'take' && ['open', 'hit', 'miss', 'unknown'].includes(f.result) ? ' · not counted yet' : ''}
        {proof && (
          <>
            {' · '}
            <a href={proof}>Proof</a>
          </>
        )}
        {seal && (
          <>
            {' · '}
            <a href={seal} target="_blank" rel="noopener noreferrer">
              Sealing transaction
            </a>
          </>
        )}
      </p>
    </li>
  )
}

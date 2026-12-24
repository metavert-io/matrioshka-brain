// The Brain Cam's "Culture radar": what
// the brain reads outside Pump, which sources' signals came before a
// narrative's rise on Pump (the latest daily run: came first of judged, the
// usual lead), the research memo with its ballot suggestion, and the newest
// clusters of coins with the phenomenon behind each and which came first.
// Facts and history only. Hidden when the brain has no radar (404) or can't
// be reached. Every word from the brain is drawn as React text.
import { useEffect, useState } from 'react'
import { ApiError, communityApi } from '../api'
import { ballotWords } from '../ask/ask'
import { useAskInfo } from '../ask/useAskInfo'
import { tagHref } from '../narratives/tags'
import { cultureOf, firstWords, leadWords, listWords, memoParagraphs, sourcesLine, type Culture } from './culture'

const EVERY_MS = 10 * 60_000

export function CultureRadar() {
  const [c, setC] = useState<Culture | null>(null)
  useEffect(() => {
    let live = true
    const read = () =>
      fetch('/api/community/culture', { credentials: 'same-origin' })
        .then((r) => (r.ok ? r.json() : null))
        .then(
          (v: unknown) => live && setC(cultureOf(v)),
          () => {
            // Unreachable: the card stays as it was (or out).
          },
        )
    void read()
    const t = setInterval(() => void read(), EVERY_MS)
    return () => {
      live = false
      clearInterval(t)
    }
  }, [])
  if (!c) return null
  const s = sourcesLine(c.sources)
  const rows = c.leads?.rows.filter((r) => r.tries > 0 || r.waiting > 0) ?? []
  return (
    <section data-testid="braincam-culture" aria-label="Culture radar" className="rounded-xl border border-line bg-card p-4 text-sm">
      <h2 className="mb-1 font-medium">Culture radar</h2>
      <p className="text-muted">
        What’s trending outside Pump, linked to Pump’s narratives, and which outside signals came before a narrative took off on Pump.
      </p>
      <p data-testid="culture-sources" className="mt-1 text-xs text-muted">
        {s.reading.length > 0 ? `Reading ${listWords(s.reading)}.` : 'No source is being read right now.'}
        {s.notYet.length > 0 && ` Not connected yet: ${listWords(s.notYet)}.`}
        {s.off.length > 0 && ` Turned off: ${listWords(s.off)}.`}
      </p>

      {c.emerging.length > 0 && (
        <div className="mt-3">
          <h3 className="mb-1 text-xs text-muted">New narratives and where they came from</h3>
          <ul data-testid="culture-emerging" className="flex flex-col divide-y divide-line">
            {c.emerging.map((x) => (
              <li key={x.tag.slug} data-tag={x.tag.slug} className="flex flex-col gap-0.5 py-1.5">
                <a href={tagHref(x.tag.slug)} className="inline-flex items-center gap-1.5 self-start font-medium no-underline hover:underline">
                  <span aria-hidden="true" className="inline-block h-2 w-2 shrink-0 rounded-full" style={{ background: x.tag.color ?? 'var(--color-muted)' }} />
                  {x.tag.label}
                </a>
                {x.phenomenon && <span>{x.phenomenon}</span>}
                {x.order && <span className="text-muted">{x.order}</span>}
              </li>
            ))}
          </ul>
        </div>
      )}

      <div className="mt-3">
        <h3 className="mb-1 text-xs text-muted">Which signals came first</h3>
        {!c.leads || rows.length === 0 ? (
          <p data-testid="culture-leads-empty" data-state="empty" className="text-muted">
            Nothing judged yet: the radar needs a few days of trends and coins to compare. Each day it counts how often each source showed a narrative before people took part in it on Pump.
          </p>
        ) : (
          <>
            <table data-testid="culture-leads" className="w-full">
              <thead className="text-left text-xs text-muted">
                <tr>
                  <th className="py-1 pr-3 font-normal">Source</th>
                  <th className="py-1 pr-3 text-right font-normal">Came first</th>
                  <th className="py-1 text-right font-normal">Usually ahead by</th>
                </tr>
              </thead>
              <tbody className="num">
                {rows.map((r) => (
                  <tr key={r.source} data-source={r.source} className="border-t border-line/60">
                    <td className="py-1 pr-3">{r.label}</td>
                    <td className="py-1 pr-3 text-right">{firstWords(r, c.leads!.minTries)}</td>
                    <td className="py-1 text-right">{leadWords(r, c.leads!.minRateTries)}</td>
                  </tr>
                ))}
              </tbody>
            </table>
            <p className="mt-1 text-xs text-muted">
              Over the last {c.leads.windowDays} days: a source came first when a narrative it showed reached {c.leads.rise} people taking part on Pump (distinct creators plus organic buyers) within {c.leads.leadWindowH} hours. Times are when the radar first saw each signal. Counts start at {c.leads.minTries} signals judged; the usual lead only from {c.leads.minRateTries}.
            </p>
          </>
        )}
      </div>

      {c.memo && (
        <details data-testid="culture-memo" className="mt-3">
          <summary className="cursor-pointer text-accent">Read the memo: {c.memo.title}</summary>
          <div className="mt-2 flex flex-col gap-2">
            {memoParagraphs(c.memo.text).map((p, i) => (
              <p key={i} className="whitespace-pre-wrap break-words">
                {p.join('\n')}
              </p>
            ))}
          </div>
        </details>
      )}
      {c.memo?.ballot && <BallotOffer text={c.memo.ballot} />}
      <p className="mt-3 text-xs text-muted">Past results, not a forecast and not advice. Sources: Google Trends, Wikipedia, Bluesky, GDELT, Polymarket, Kalshi, CoinGecko.</p>
    </section>
  )
}

/** The memo's ballot suggestion: a signed-in holder puts it on the research ballot in one click. */
function BallotOffer({ text }: { text: string }) {
  const info = useAskInfo()
  const [busy, setBusy] = useState(false)
  const [result, setResult] = useState<{ ok: boolean; text: string } | null>(null)
  const signedOut = info?.signed_in === false
  const post = async () => {
    setBusy(true)
    try {
      setResult(ballotWords(await communityApi.ask(text)))
    } catch (e) {
      setResult({
        ok: false,
        text:
          e instanceof ApiError && e.status === 401
            ? 'Sign in with your wallet to put it on the ballot.'
            : `The ballot didn’t take it: ${e instanceof ApiError ? (e.detail ?? 'the brain refused it just now') : 'the brain didn’t answer; it may be restarting'}.`,
      })
    } finally {
      setBusy(false)
    }
  }
  return (
    <div data-testid="culture-ballot" className="mt-3 flex flex-col gap-2 rounded-[3px] border border-line px-3 py-2.5">
      <p className="text-muted">Suggested for the research ballot (holders vote on what the brain researches next):</p>
      <p className="font-medium whitespace-pre-wrap break-words">“{text}”</p>
      {result ? (
        <p role="status" data-testid="culture-ballot-result" data-ok={result.ok ? 'true' : 'false'} className="rounded-[3px] border-l-2 bg-surface px-3 py-2" style={{ borderColor: result.ok ? 'var(--st-good)' : 'var(--st-warning)' }}>
          {result.text}
        </p>
      ) : signedOut ? (
        <p className="text-xs text-muted">Sign in with your wallet to put it on the ballot.</p>
      ) : (
        <button type="button" data-testid="culture-ballot-post" className="self-start rounded-lg border border-line px-3 py-1.5 hover:bg-surface disabled:opacity-60" disabled={busy} onClick={() => void post()}>
          {busy ? 'Putting it on the ballot…' : 'Put this on the research ballot'}
        </button>
      )}
    </div>
  )
}

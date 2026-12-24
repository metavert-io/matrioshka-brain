// A narrative's "Who's moving it" (breadth), on its
// page under who took part: how many entities made half of its early buying
// (and the largest ones' shares, by this week's pseudonymous labels, never a
// wallet), its early holders' cohorts against the window before (what
// moved), coordinated buying, how often the largest early buyer was linked
// to the coin's creator, and where its early buyers went next week (and
// where this week's came from). Facts and aggregates only; hidden when the
// breadth read answers 404. Every chart has its numbers in a table.
import { Attribution } from '../../components/ui'
import { Chip } from '../narratives/TagChips'
import { Bars, type Bar } from './Bars'
import type { TagRef } from '../narratives/tags'
import { CLASS_WORDS, HOW_WORDS, breadthFill, fewer, movingWords, pct, spanWords, type BreadthOne } from './breadth'

const num = (x: number) => x.toLocaleString('en-US')
const windowWords = (days: number) => (days === 1 ? 'last 24 hours' : `last ${days} days`)
const beforeWords = (days: number) => (days === 1 ? 'the 24 hours before' : `the ${days} days before`)
const cap = (s: string) => s.charAt(0).toUpperCase() + s.slice(1)

function Fact({ label, value, note }: { label: string; value: string; note?: string }) {
  return (
    <div className="flex flex-col gap-0.5 rounded-[3px] border border-line p-3">
      <span className="text-xs text-muted">{label}</span>
      <span className="num text-xl font-medium">{value}</span>
      {note && <span className="text-xs text-muted">{note}</span>}
    </div>
  )
}

export function BreadthPanel({ b }: { b: BreadthOne }) {
  const known = b.class === 'broad' || b.class === 'some' || b.class === 'few'
  const largest: Bar[] = b.largest.map((e, i) => ({
    key: `${i}`,
    label: e.label,
    text: e.label,
    value: e.buys,
    valueText: `${num(e.buys)} ${e.buys === 1 ? 'coin' : 'coins'} · ${pct(e.share)}`,
    tip: [
      { label: 'Coins it bought into early', value: num(e.buys) },
      { label: 'Share of the early buying', value: pct(e.share) },
    ],
  }))
  const cohorts: Bar[] = b.cohorts.by.map((c) => ({
    key: c.key,
    label: cap(c.words),
    text: c.words,
    value: c.share ?? 0,
    before: b.cohorts.beforeCoins > 0 ? c.before : null,
    valueText: `${pct(c.share)}${movingWords(c) ? ` ${movingWords(c).split(' (')[0]}` : ''}`,
    tip: [
      { label: `Share, ${windowWords(b.days)}`, value: pct(c.share) },
      ...(c.before != null ? [{ label: `Share, ${beforeWords(b.days)}`, value: pct(c.before) }] : []),
      ...(c.moving ? [{ label: 'Moved', value: movingWords(c) }] : []),
      { label: 'Entities', value: num(c.entities) },
      ...(c.key === 'flipper' || c.key === 'holder' ? [{ label: 'Known for', value: `${pct(c.known)} of holdings` }] : []),
    ],
  }))
  const went: Bar[] = b.rotation.went.map((f) => ({ key: f.tag.slug, label: <a href={`#/narratives/${f.tag.slug}`}>{f.tag.label}</a>, text: f.tag.label, value: f.entities, valueText: num(f.entities), tip: [{ label: 'Entities that went there', value: num(f.entities) }] }))
  const came: Bar[] = b.rotation.came.map((f) => ({ key: f.tag.slug, label: <a href={`#/narratives/${f.tag.slug}`}>{f.tag.label}</a>, text: f.tag.label, value: f.entities, valueText: num(f.entities), tip: [{ label: 'Entities that came from there', value: num(f.entities) }] }))
  const r = b.rotation
  const hows = Object.entries(b.how).filter(([, n]) => n > 0)
  return (
    <section aria-label="Who's moving it" data-testid="narrative-breadth" className="flex flex-col gap-4 rounded-[4px] border border-line bg-card p-4 sm:p-5">
      <div className="flex flex-wrap items-baseline justify-between gap-2">
        <h2 className="text-base font-medium">Who’s moving it, {windowWords(b.days)}</h2>
        <span className="inline-flex items-center gap-1.5 text-xs" data-breadth={b.class}>
          <svg width="10" height="10" aria-hidden="true">
            <rect x="0.5" y="0.5" width="9" height="9" rx="2" fill={breadthFill(b.class)} stroke="var(--c-axis)" strokeWidth={known ? 0 : 1} />
          </svg>
          {CLASS_WORDS[b.class]}
        </span>
      </div>
      <p className="text-sm" data-testid="breadth-words">
        {b.words}
      </p>
      {known && (
        <div className="grid grid-cols-2 gap-2 sm:grid-cols-4">
          <Fact label="Entities making half" value={b.nakamoto != null ? num(b.nakamoto) : '–'} note={`of ${num(b.entities)} entities, ${num(b.buys)} early buys`} />
          <Fact label="Largest entity" value={pct(b.top1)} note={`largest five: ${pct(b.top5)}`} />
          <Fact label="Effective buyers" value={b.effective != null ? String(b.effective) : '–'} note="1 ÷ the sum of shares squared" />
          <Fact label="People as entities" value={num(b.people.entities)} note={`${num(b.people.wallets)} by wallet`} />
        </div>
      )}
      <p className="text-xs text-muted">{b.coverage.words}</p>

      {largest.length > 0 && known && (
        <div className="flex flex-col gap-1.5">
          <h3 className="text-sm font-medium">Its largest entities</h3>
          <Bars bars={largest} label="Largest entities by early buying" testid="breadth-largest" />
          <p className="text-xs text-muted">Pseudonyms that change every week: never a wallet, and never someone to follow.</p>
        </div>
      )}

      {b.cohorts.coins > 0 && (
        <div className="flex flex-col gap-1.5" data-testid="breadth-cohorts">
          <h3 className="text-sm font-medium">Its early holders, by what they did</h3>
          <p className="text-sm">{b.cohorts.words}</p>
          <Bars bars={cohorts} label="Share of the early holdings by cohort" max={100} testid="breadth-cohort-bars" beforeWords={beforeWords(b.days)} />
          <details className="text-xs">
            <summary className="cursor-pointer text-muted">The numbers, and how they’re counted</summary>
            <div className="scroll-x mt-1 overflow-x-auto">
              <table className="w-full min-w-[30rem]">
                <thead className="text-left text-muted">
                  <tr>
                    <th className="py-0.5 pr-3 font-normal">Cohort</th>
                    <th className="py-0.5 pr-3 text-right font-normal">Share</th>
                    <th className="py-0.5 pr-3 text-right font-normal">{beforeWords(b.days).replace(/^the /, 'The ')}</th>
                    <th className="py-0.5 pr-3 text-right font-normal">Entities</th>
                    <th className="py-0.5 font-normal">Moved</th>
                  </tr>
                </thead>
                <tbody className="num">
                  {b.cohorts.by.map((c) => (
                    <tr key={c.key} className="border-t border-line">
                      <td className="py-0.5 pr-3">{cap(c.words)}</td>
                      <td className="py-0.5 pr-3 text-right">{pct(c.share)}</td>
                      <td className="py-0.5 pr-3 text-right">{b.cohorts.beforeCoins > 0 ? pct(c.before) : '–'}</td>
                      <td className="py-0.5 pr-3 text-right">{num(c.entities)}</td>
                      <td className="py-0.5">{movingWords(c) || '–'}</td>
                    </tr>
                  ))}
                </tbody>
              </table>
            </div>
            <p className="mt-1 text-muted">
              {b.cohorts.about} {b.cohorts.coins} coins with early maps in this window, {b.cohorts.beforeCoins} in the window before.
            </p>
          </details>
        </div>
      )}

      <div className="flex flex-col gap-1" data-testid="breadth-coordinated">
        <h3 className="text-sm font-medium">Coordinated buying</h3>
        {b.coordinated.length ? (
          <ul className="flex flex-col gap-1.5">
            {b.coordinated.map((c, i) => (
              <li key={i} className="rounded-[3px] border-l-2 bg-surface px-3 py-2 text-sm" style={{ borderColor: 'var(--c-s1)' }}>
                <span>{c.words}</span>{' '}
                <span className="text-xs text-muted">
                  ({c.label} this week; {spanWords(c.spanS)} from first to last)
                </span>
                {c.symbols.length > 0 && <span className="mt-1 block text-xs text-muted">Coins: {c.symbols.map((s) => `$${s}`).join(', ')}</span>}
              </li>
            ))}
          </ul>
        ) : (
          <p className="text-sm text-muted">None in this window.</p>
        )}
        <p className="text-xs text-muted">{b.coordinatedRule}</p>
      </div>

      {b.selfDealing.words && (
        <div className="flex flex-col gap-1" data-testid="breadth-self">
          <h3 className="text-sm font-medium">Creator-linked buying</h3>
          <p className="text-sm">{b.selfDealing.words}</p>
          {hows.length > 0 && <p className="text-xs text-muted">How they were linked: {hows.map(([k, n]) => `${HOW_WORDS[k] ?? k} (${n})`).join('; ')}.</p>}
          <p className="text-xs text-muted">{b.selfAbout}</p>
        </div>
      )}

      <div className="flex flex-col gap-1.5" data-testid="breadth-rotation">
        <h3 className="text-sm font-medium">Where its early buyers went next</h3>
        {r.lastWeek != null ? (
          <p className="text-sm">
            Of {num(r.lastWeek)} entities early in it 14 to 7 days ago, {fewer(r.stayed, r.flowMin)} were early in it again in the last 7 days, {fewer(r.elsewhere, r.flowMin)} in other narratives and {fewer(r.notSeen, r.flowMin)} in none.
          </p>
        ) : (
          <p className="text-sm text-muted">Fewer than {r.flowMin} entities were early in it 14 to 7 days ago, so where they went isn’t shown.</p>
        )}
        {went.length > 0 && <Bars bars={went} label="Where its early buyers went" testid="breadth-went" />}
        {came.length > 0 && (
          <>
            <p className="text-xs text-muted">Its early buyers of the last 7 days came from:</p>
            <Bars bars={came} label="Where its early buyers came from" testid="breadth-came" />
          </>
        )}
        {(went.length > 0 || came.length > 0) && (
          <p className="flex flex-wrap items-center gap-1 text-xs text-muted">
            Flows of {r.flowMin} entities or more only, so none singles out a few.
          </p>
        )}
      </div>

      <details className="text-xs">
        <summary className="cursor-pointer text-muted">How breadth is counted</summary>
        <p className="mt-1 text-muted">{b.about}</p>
      </details>
      <Attribution sources={['solana']} />
    </section>
  )
}

/** The week's coordinated-buying alerts on the index. */
export function CampaignAlerts({ alerts, now }: { alerts: { id: number; at: number; words: string; tag: TagRef; page: string }[]; now: number }) {
  if (!alerts.length) return null
  const ago = (t: number) => {
    const h = Math.max(0, Math.round((now - t) / 3_600_000))
    return h < 1 ? 'just now' : h < 48 ? `${h} h ago` : `${Math.round(h / 24)} days ago`
  }
  return (
    <section data-testid="campaign-alerts" aria-label="Coordinated buying" className="flex flex-col gap-1.5">
      <h2 className="text-sm font-medium">Coordinated buying this week</h2>
      <ul className="flex flex-col gap-1.5">
        {alerts.map((a) => (
          <li key={a.id} className="flex flex-wrap items-baseline gap-x-2 gap-y-1 rounded-[3px] border-l-2 bg-card px-3 py-2 text-sm" style={{ borderColor: a.tag.color ?? 'var(--color-accent)' }}>
            <Chip t={a.tag} />
            <a href={a.page} className="min-w-0 flex-1 no-underline hover:underline" style={{ color: 'var(--color-ink)' }}>
              {a.words}
            </a>
            <span className="text-xs text-muted tabular-nums">{ago(a.at)}</span>
          </li>
        ))}
      </ul>
      <p className="text-xs text-muted">One entity (wallets linked on chain) buying early into many of a narrative’s coins within minutes, timed by its buys on chain. Facts from Solana; never who, and not advice.</p>
    </section>
  )
}


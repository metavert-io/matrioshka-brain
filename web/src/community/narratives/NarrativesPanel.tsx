// The Brain Cam's Narratives panel (item 18): this week's narratives ranked
// by the people who took part (distinct creators plus organic first-hour
// buyers, never launches), each with its stage, and the emerging trends the
// brain alerted on in the last two days. Every row opens the narrative's
// page. Read every minute; while it loads, or if the brain has no
// narratives (404) or can't answer, the panel stays out of the way (the
// Brain Cam says when the brain is unreachable).
import { useEffect, useState } from 'react'
import { tagHref } from './tags'
import { agoWords, narrativesApi, num, STAGE_WORDS, type Alerts, type Ranking } from './narratives'
import { Chip, Tags } from './TagChips'

const EVERY_MS = 60_000
const SHOWN = 6

export function NarrativesPanel({ now }: { now: number }) {
  const [r, setR] = useState<Ranking | null>(null)
  const [alerts, setAlerts] = useState<Alerts | null>(null)
  useEffect(() => {
    let live = true
    const read = () => {
      narrativesApi.ranking(7).then(
        (v) => live && setR(v),
        () => {
          // No narratives on this brain, or unreachable: nothing to show.
        },
      )
      void narrativesApi.alerts(48).then((v) => live && setAlerts(v))
    }
    read()
    const id = setInterval(read, EVERY_MS)
    return () => {
      live = false
      clearInterval(id)
    }
  }, [])
  if (!r) return null
  const list = r.narratives.slice(0, SHOWN)
  const top = Math.max(1, ...list.map((n) => n.participation))
  const fresh = (alerts?.alerts ?? []).slice(0, 2)
  return (
    <section data-testid="braincam-narratives" aria-label="Narratives" className="rounded-xl border border-line bg-card p-4">
      <div className="mb-1 flex flex-wrap items-baseline justify-between gap-2">
        <h2 className="text-sm font-medium">Narratives this week</h2>
        <a href="#/narratives" className="text-sm">
          All narratives ›
        </a>
      </div>
      <p className="mb-2 text-xs text-muted">Ranked by people, not launches: distinct creators plus organic buyers in each coin’s first hour. Facts from Solana, not advice.</p>
      {fresh.length > 0 && (
        <ul className="mb-2 flex flex-col gap-1.5" aria-label="Emerging trends">
          {fresh.map((a) => (
            <li key={a.id} data-alert={a.id} className="flex flex-wrap items-baseline gap-x-2 gap-y-1 rounded-[3px] border-l-2 bg-surface px-2.5 py-1.5 text-sm" style={{ borderColor: a.tag.color ?? 'var(--color-accent)' }}>
              <span className="text-xs font-medium tracking-wide uppercase" style={{ color: 'var(--st-good-text)' }}>
                Emerging
              </span>
              <Chip t={a.tag} />
              {/* On a phone the words take their own line (label, chip and time above). */}
              <a href={a.page} className="order-last min-w-0 basis-full no-underline hover:underline sm:order-none sm:flex-1 sm:basis-0" style={{ color: 'var(--color-ink)' }}>
                {a.words}
              </a>
              <span className="ml-auto text-xs text-muted tabular-nums sm:ml-0">{agoWords(a.at, now)}</span>
            </li>
          ))}
        </ul>
      )}
      {list.length === 0 ? (
        <p data-state="empty" className="text-sm text-muted">
          No narratives with real buyers yet this week. The brain reads what each graduate is about and counts the people who take part.
        </p>
      ) : (
        <ol className="flex flex-col divide-y divide-line">
          {list.map((n) => (
            <li key={n.tag.slug} data-narrative={n.tag.slug} className="flex items-center gap-3 py-1.5 text-sm">
              <span className="w-28 shrink-0 sm:w-40">
                <Tags tags={[n.tag]} label={false} />
              </span>
              <a href={tagHref(n.tag.slug)} className="flex min-w-0 flex-1 items-center gap-3 no-underline hover:underline" style={{ color: 'var(--color-ink)' }} aria-label={`${n.tag.label}: ${num(n.participation)} people this week${n.stage?.stage ? `, ${STAGE_WORDS[n.stage.stage].toLowerCase()}` : ''}`}>
                <span className="relative hidden h-1.5 flex-1 overflow-hidden rounded-full bg-surface sm:block" aria-hidden="true">
                  <span className="absolute inset-y-0 left-0 rounded-full" style={{ width: `${(n.participation / top) * 100}%`, background: n.tag.color ?? 'var(--color-accent)', opacity: 0.75 }} />
                </span>
                <span className="num w-24 shrink-0 text-right tabular-nums">{num(n.participation)} people</span>
                <span className="w-20 shrink-0 text-right text-xs text-muted">{n.stage?.stage ? STAGE_WORDS[n.stage.stage] : ''}</span>
              </a>
            </li>
          ))}
        </ol>
      )}
    </section>
  )
}

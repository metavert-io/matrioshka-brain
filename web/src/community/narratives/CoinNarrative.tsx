// What a coin is about, where a coin is shown (the Brain Cam's coin card,
// Check a coin): the brain's one-line summary of what the coin says it is
// about (labelled so: the coin's own claims, never the site's view; for a
// coin Ask fetched, shown only on its own page, `own`), its narrative tags (each opens
// the narrative), whether it claims to be software, and its substance class
// once its check is done (a pill beside the tags, the check's first sentence
// and its repository; `substance={false}` where the full substance panel is
// shown, as on Check a coin). Reads /api/community/narratives/coins/<mint>
// (and /substance); nothing is drawn until the brain has read the coin (a
// 404 hides it).
import { useEffect, useState } from 'react'
import { narrativesApi, SUBSTANCE_WORDS, type CoinNarrative as Reading, type CoinSubstance } from './narratives'
import { Tags } from './TagChips'

const CONFIDENCE: Record<string, string> = { low: 'a rough read', medium: 'a fair read', high: 'a clear read' }

export function CoinNarrative({ mint, tone = 'page', className = '', fallback, substance = true, own = false }: { mint: string | null | undefined; tone?: 'page' | 'console'; className?: string; fallback?: unknown; substance?: boolean; own?: boolean }) {
  const [read, setRead] = useState<{ mint: string; n: Reading | null } | null>(null)
  const [subRead, setSub] = useState<{ mint: string; s: CoinSubstance | null } | null>(null)
  useEffect(() => {
    let live = true
    if (!mint) return
    void narrativesApi.coin(mint).then((n) => live && setRead({ mint, n }))
    if (substance) void narrativesApi.coinSubstance(mint).then((s) => live && setSub({ mint, s }))
    return () => {
      live = false
    }
  }, [mint, substance])
  // Another coin's answers are never shown for this one.
  const n = read && read.mint === mint ? read.n : null
  const sub = substance && subRead && subRead.mint === mint ? subRead.s : null
  // Not read yet (or unreachable): the tags the item came with, if any.
  if (!n) return fallback ? <Tags tags={fallback} className={className} /> : null
  const about = n.about && (own || n.source !== 'ask') ? n.about : null
  const muted = tone === 'console' ? { color: '#9c9c9c' } : undefined
  const box = tone === 'console' ? 'rounded-xl border border-white/10 bg-white/[0.03] p-4' : 'flex flex-col gap-1.5'
  return (
    <section data-testid="coin-narrative" aria-label="What the coin says it’s about" className={`${box} ${className}`}>
      <div className="flex flex-col gap-1.5">
        <div className="flex flex-wrap items-center gap-x-2 gap-y-1">
          <h3 className={tone === 'console' ? 'font-medium' : 'text-xs font-medium tracking-wide text-muted uppercase'}>What the coin says it’s about</h3>
          <Tags tags={n.tags} />
          {sub?.class && (
            <span data-substance={sub.class} title="What backs it: from its own links and the code they point to" className={`rounded-full border px-2 py-0.5 text-xs ${tone === 'console' ? 'border-white/15' : 'border-line text-muted'}`}>
              {SUBSTANCE_WORDS[sub.class]}
            </span>
          )}
        </div>
        {about && (
          <p className="text-sm" data-k="coin-about">
            {about}
          </p>
        )}
        <p className={`text-xs ${tone === 'console' ? '' : 'text-muted'}`} style={muted}>
          {[
            'Summed up by the brain from the coin’s own name, ticker, description and picture',
            n.confidence ? CONFIDENCE[n.confidence] : null,
            n.claims_software ? 'it says it is software' : null,
          ]
            .filter(Boolean)
            .join('; ')}
          .{sub?.class && sub.words && <span data-k="coin-substance-words"> {sub.words}</span>}
          {sub?.repo && (
            <>
              {' '}
              <a href={sub.repo.url} target="_blank" rel="noopener noreferrer">
                The repository
              </a>
            </>
          )}
        </p>
      </div>
    </section>
  )
}

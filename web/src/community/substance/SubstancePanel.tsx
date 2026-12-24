// "Is there code behind it?" on Check a coin, on the dark console: the brain's
// class for the coin on a four-step
// scale (pure narrative → claims software, no code counted → links a repo
// with code → its project names this coin), its words, the repo's facts
// (when it was made
// against the coin, commits, accounts, outside help, whether the project
// names this coin), pump.fun's fee sharing to a GitHub account, the small
// model's reading, and the evidence. Hidden when the brain doesn't know
// the coin. Facts only: a coin that uses a project's name isn't the
// project's, and nothing here is advice. Logic and words in substance.ts.
import { useEffect, useState } from 'react'
import {
  CLASSES,
  CLASS_SHORT,
  configLink,
  dateWords,
  evidenceLinks,
  feeLine,
  getSubstance,
  githubLink,
  lead,
  modelLine,
  repoLines,
  sourceWords,
  step,
  type Got,
  type Substance,
} from './substance'

const INK2 = '#9c9c9c'
const ACCENT = '#7c9cff'

type Load = { state: 'loading' } | { state: 'done'; got: Got<Substance> }

function useSubstance(coin: string): Load {
  const [l, set] = useState<{ key: string; load: Load }>({ key: '', load: { state: 'loading' } })
  useEffect(() => {
    let live = true
    void getSubstance(coin).then((got) => live && set({ key: coin, load: { state: 'done', got } }))
    return () => {
      live = false
    }
  }, [coin])
  return l.key === coin ? l.load : { state: 'loading' }
}

/** The four classes as steps, the coin's filled. */
function Scale({ at }: { at: number }) {
  return (
    <ol className="grid grid-cols-4 gap-1" aria-label="From pure narrative to its project naming this coin">
      {CLASSES.map((c, i) => (
        <li key={c} data-class={c} aria-current={i === at ? 'step' : undefined} className="flex flex-col gap-1">
          <span className="h-1.5 rounded-full" style={{ background: i === at ? ACCENT : i < at ? `${ACCENT}55` : 'rgba(255,255,255,0.1)' }} />
          <span className="text-[11px] leading-tight" style={{ color: i === at ? '#efefef' : INK2 }}>
            {CLASS_SHORT[c]}
          </span>
        </li>
      ))}
    </ol>
  )
}

export function SubstancePanel({ coin }: { coin: string }) {
  const load = useSubstance(coin)
  if (load.state === 'loading') return null
  const got = load.got
  if (!got.ok && got.hidden) return null
  const s = got.ok ? got.data : null
  const repoUrl = s?.repo ? githubLink(s.repo.url) : null
  const fees = s?.fee_sharing?.shares.map(feeLine).filter((x): x is string => !!x) ?? []
  const cfg = s?.fee_sharing ? configLink(s.fee_sharing) : null
  const model = modelLine(s?.model ?? null)
  const ev = s ? evidenceLinks(s.evidence) : []
  return (
    <section aria-label="Is there code behind it?" data-testid="substance" className="flex flex-col gap-3 rounded-xl border border-white/10 bg-white/[0.03] p-4 sm:p-5">
      <h3 className="font-medium">Is there code behind it?</h3>
      {!got.ok && (
        <p className="text-sm" style={{ color: INK2 }} data-state="error" role="status">
          {got.words}
        </p>
      )}
      {s && !s.class && (
        <p className="text-sm" style={{ color: INK2 }} data-state="pending" role="status">
          {s.words}
        </p>
      )}
      {s && s.class && (
        <>
          <Scale at={step(s.class)} />
          <p className="text-lg leading-snug font-medium" data-k="substance-label" data-class={s.class}>
            {s.label}
          </p>
          <p className="text-sm" style={{ color: INK2 }}>
            {s.about}
          </p>
          <p className="leading-snug" data-k="substance-words" title={s.words}>
            {lead(s.words, s.label)}
          </p>
          {s.repo && (
            <div className="flex flex-col gap-1.5 text-sm" data-k="substance-repo">
              <p>
                {repoUrl ? (
                  <a href={repoUrl} target="_blank" rel="noopener noreferrer" className="font-mono">
                    github.com/{s.repo.full_name}
                  </a>
                ) : (
                  <span className="font-mono">{s.repo.full_name}</span>
                )}
                <span style={{ color: INK2 }}> · found in {s.repo.found_in}</span>
              </p>
              <ul className="flex flex-col gap-1" aria-label="The repo’s facts" style={{ color: INK2 }}>
                {repoLines(s.repo).map((l) => (
                  <li key={l}>{l}</li>
                ))}
              </ul>
            </div>
          )}
          {fees.length > 0 && (
            <div className="flex flex-col gap-1 text-sm" data-k="substance-fees">
              {fees.map((f) => (
                <p key={f}>{f}</p>
              ))}
              <p style={{ color: INK2 }}>
                {s.fee_sharing?.locked ? 'The coin’s creator can no longer change these shares. ' : ''}
                Fees claimed are per GitHub account, never per coin, so they don’t show who made a coin.{' '}
                {cfg && (
                  <a href={cfg} target="_blank" rel="noopener noreferrer">
                    Its fee sharing on Solscan
                  </a>
                )}
              </p>
            </div>
          )}
          {model && (
            <p className="text-sm" data-k="substance-model" style={{ color: INK2 }}>
              {model}
              {s.model?.what_it_is && <span className="block text-white/80">“{s.model.what_it_is}”</span>}
            </p>
          )}
          {ev.length > 0 && (
            <details className="text-sm">
              <summary className="cursor-pointer" style={{ color: INK2 }}>
                What it rests on ({ev.length} read{ev.length === 1 ? '' : 's'})
              </summary>
              <ul className="mt-1 flex flex-col gap-1" aria-label="Evidence">
                {ev.map((e, i) => (
                  <li key={`${e.label}${i}`} className="flex flex-wrap gap-x-2">
                    <span>{e.label}</span>
                    {e.page && (
                      <a href={e.page} target="_blank" rel="noopener noreferrer">
                        page
                      </a>
                    )}
                    {e.stored && (
                      <a href={e.stored} target="_blank" rel="noopener noreferrer">
                        stored copy
                      </a>
                    )}
                  </li>
                ))}
              </ul>
            </details>
          )}
          <p className="mt-auto text-xs" style={{ color: INK2 }} data-k="substance-foot">
            {sourceWords(s.sources)}
            {s.checked_at ? `, checked ${dateWords(s.checked_at)}` : ''}. Facts only: stars count for little, and a coin that uses a project’s name isn’t the project’s.
          </p>
        </>
      )}
    </section>
  )
}

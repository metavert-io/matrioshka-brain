// "Ask, share, reach" in the Ask panel and on the share page: while a
// pump.fun bounty is live, the share flow says what counts (with a link to the
// bounty on pump.fun and the same-wallet rule), the holder's shares list shows
// each share's progress ("7 of 10 people have opened this") and, once the
// Brain confirmed it, what to do on pump.fun; the share page reports once
// that it was shown to a person (`useGo.ts`). Nothing shows while no bounty
// is live.
import { useEffect } from 'react'
import { WALLET_WORDS, confirmed, hintWords, needsWords, progressWords, ruleWords, type Bounty } from './go'
import { refreshMine, useLive, useMine } from './useGo'

function BountyLink({ b }: { b: Bounty }) {
  return (
    <a href={b.link} target="_blank" rel="noopener noreferrer" data-k="go-bounty-link">
      {b.title ? `the bounty “${b.title}”` : 'the bounty'} on pump.fun
    </a>
  )
}

// ---- the share flow ----

/** Under a finished answer's Share button: what sharing it can do while a bounty is live. */
export function GoHint() {
  const l = useLive()
  const b = l?.on ? l.bounties[0] : null
  if (!b) return null
  return (
    <p data-testid="go-hint" className="text-xs text-muted">
      {hintWords(b)} See <BountyLink b={b} />.
    </p>
  )
}

/** After sharing: the rule, the same wallet, what the wallet needs. */
export function GoShared() {
  const l = useLive()
  useEffect(() => refreshMine(), [])
  const b = l?.on ? l.bounties[0] : null
  if (!b) return null
  const need = needsWords(b.needs)
  return (
    <p data-testid="go-shared" className="rounded-[3px] border-l-2 bg-surface px-3 py-2 text-xs" style={{ borderColor: 'var(--c-s1)' }}>
      {ruleWords(b)} {WALLET_WORDS}
      {need && ` ${need}`} See <BountyLink b={b} />. Its progress shows under History.
    </p>
  )
}

// ---- the holder's shares ----

/** Above the holder's shares: what counts (while a bounty is live). */
export function GoSharesNote({ refresh = 0 }: { refresh?: number }) {
  const m = useMine(refresh)
  const b = m?.on ? m.bounties[0] : null
  if (!b) return null
  return (
    <p data-testid="go-shares-note" className="text-xs text-muted">
      {ruleWords(b)} {WALLET_WORDS} See <BountyLink b={b} />.
    </p>
  )
}

/** One share's progress toward each bounty it counts for (it sits inside the share's own link, so it carries no
 * link itself: the note above the list links the bounty). */
export function GoProgress({ id }: { id: string }) {
  const m = useMine()
  const s = m?.shares.find((x) => x.id === id)
  if (!m || !s || s.reach.length === 0) return null
  return (
    <span data-testid="go-progress" className="flex flex-col gap-0.5">
      {s.reach.map((r) => {
        const b = m.bounties.find((x) => x.task_id === r.task_id) ?? null
        const done = confirmed(r)
        return (
          <span key={r.task_id} data-state={r.state} className={`block text-xs ${done ? 'font-medium' : 'text-muted'}`} style={done ? { color: 'var(--st-good)' } : undefined}>
            {progressWords(r, b)}
          </span>
        )
      })}
    </span>
  )
}

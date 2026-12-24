// The owner's view of "Ask, share, reach" on the Shares and alerts page:
// whether anything can be sent (the key, the switch, today's calls), each
// pump.fun bounty with its counts, and the latest confirmations with their
// failures (a failed one can be tried again). Bounties are added, paused and
// removed with `mb go …`. Everything here is the brain's words or someone
// else's text, drawn as React text; wallets come shortened.
import { useCallback, useEffect, useState } from 'react'
import { Notice } from '../../components/ui'
import { Section } from '../developers/parts'
import { agoShort } from '../share/share'
import { plain } from '../ui'
import { GoError, attestationWords, ownerGo, ownerState, tokens, utcWords, type Owner } from './go'

export default function OwnerGo({ token }: { token: string }) {
  const [v, setV] = useState<Owner | null>(null)
  const [error, setError] = useState<string | null>(null)
  const [done, setDone] = useState<string | null>(null)
  const [now, setNow] = useState(() => Date.now())
  const load = useCallback(async () => {
    try {
      setV(await ownerGo.view(token))
      setNow(Date.now())
      setError(null)
    } catch (e) {
      // A brain without the feature: nothing to show.
      if (e instanceof GoError && e.status === 404) return setV(null)
      setError(e instanceof GoError ? e.message : 'The brain didn’t answer; it may be restarting.')
    }
  }, [token])
  useEffect(() => {
    const t = setTimeout(() => void load(), 0)
    return () => clearTimeout(t)
  }, [load])
  const retry = async (id: number) => {
    try {
      await ownerGo.retry(token, id)
      setDone('It will be sent again within a minute.')
      await load()
    } catch (e) {
      setDone(e instanceof GoError ? e.message : 'The brain didn’t answer; try again in a minute.')
    }
  }
  if (error)
    return (
      <Section title="pump.fun bounties">
        <Notice state="error">{error}</Notice>
      </Section>
    )
  if (!v) return null
  const failed = v.attestations.filter((a) => a.state === 'failed')
  return (
    <Section
      title="pump.fun bounties"
      note="When enough people open a holder’s shared answer, the Brain confirms the sharer’s wallet to pump.fun’s bounty. Add, pause or remove a bounty with mb go add|pause|resume|rm."
    >
      <p data-testid="owner-go-state" data-key={v.key ? 'yes' : 'no'} className={v.key && v.on ? '' : 'font-medium'}>
        {ownerState(v)}
      </p>
      {done && (
        <p role="status" data-testid="owner-go-done" className="text-sm">
          {done}
        </p>
      )}
      {v.bounties.length === 0 ? (
        <Notice state="empty">No bounties yet. Add one with mb go add &lt;taskId&gt; --visitors 10.</Notice>
      ) : (
        <ul data-testid="owner-go-bounties" className="flex flex-col divide-y divide-line">
          {v.bounties.map((b) => (
            <li key={b.task_id} data-bounty={b.task_id} data-live={b.live ? 'yes' : 'no'} className="flex flex-col gap-1 py-2">
              <div className="flex flex-wrap items-baseline gap-x-3">
                <span className="font-medium">{b.title ?? 'A bounty'}</span>
                <span className="font-mono text-xs text-muted">{b.task_id}</span>
                <span className="text-xs">{b.state === 'live' ? (b.live ? 'live' : `not live (pump.fun: ${b.check.state}${b.check.status ? `, HTTP ${b.check.status}` : ''})`) : b.state}</span>
                <a href={b.link} target="_blank" rel="noopener noreferrer" className="text-xs">
                  On pump.fun
                </a>
              </div>
              <p className="text-xs text-muted">
                {tokens(b.visitors)} people a share · {b.needs.kind === 'stake' ? `${tokens(b.needs.tokens)} staked` : `${tokens(b.needs.tokens)} held or staked`} · shares made since {utcWords(b.since)}
              </p>
              <p className="text-xs tabular-nums" data-k="owner-go-counts">
                {b.counts.shares_opened} shares opened, {b.counts.reached} reached the count · {b.counts.verified} confirmed, {b.counts.pending} sending, {b.counts.waiting} waiting, {b.counts.failed} failed, {b.counts.cancelled} cancelled
              </p>
            </li>
          ))}
        </ul>
      )}
      {failed.length > 0 && (
        <p data-testid="owner-go-failures" className="font-medium" style={{ color: 'var(--st-critical)' }}>
          {failed.length} {failed.length === 1 ? 'confirmation' : 'confirmations'} failed.
        </p>
      )}
      {v.attestations.length > 0 && (
        <ul data-testid="owner-go-attestations" className="flex flex-col divide-y divide-line">
          {v.attestations.slice(0, 50).map((a) => (
            <li key={a.id} data-attestation={a.id} data-state={a.state} className="flex flex-wrap items-baseline gap-x-3 py-1.5 text-xs">
              <span className="w-20 shrink-0 text-muted tabular-nums">{agoShort(a.created_at, now)}</span>
              <span className="num font-mono">{a.wallet}</span>
              {a.share && (
                <a href={`/s/${a.share}`} target="_blank" rel="noopener">
                  the share
                </a>
              )}
              <span className="min-w-0 flex-1" style={a.state === 'failed' ? { color: 'var(--st-critical)' } : undefined}>
                {attestationWords(a)}
              </span>
              {a.state === 'failed' && (
                <button type="button" className={`${plain} px-2 py-0.5 text-xs`} onClick={() => void retry(a.id)} data-k="owner-go-retry">
                  Try again
                </button>
              )}
            </li>
          ))}
        </ul>
      )}
    </Section>
  )
}

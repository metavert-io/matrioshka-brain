// Staking: one card per pool (7, 30 and 90 days), the holder's stakes in it
// read from Solana, and stake / start the countdown / withdraw. Each action
// says in plain words what its transaction does before the wallet is asked;
// the transaction is built (with Streamflow's SDK) only when the holder
// presses Sign, so its blockhash is fresh.
import { useRef, useState, type ReactNode } from 'react'
import { Badge, Notice } from '../components/ui'
import { waitForSignature, type ChainPool } from './chain'
import {
  dayTime,
  TOKEN,
  apiStakeLine,
  explainRequest,
  explainStake,
  explainUnstake,
  myPoolStake,
  parseAmount,
  poolShare,
  shareText,
  chainRpc,
  rawToText,
  rawToTokens,
  stakeLine,
  tierName,
  tierWeight,
  times,
  tokensFull,
  type CommunityOn,
  type Explained,
  type Me,
  type StakeLine,
} from './community'
import type { Holder, HolderWallet } from './hooks'
import type { StakePlan } from './staking'
import { AddressLink, Card, NetworkChip, Tag, input, plain, primary } from './ui'
import { ConnectWallet } from './Connect'

type Step =
  | { kind: 'idle' }
  | { kind: 'confirm'; plan: StakePlan; ex: Explained; busy: null | 'building' | 'signing' }
  | { kind: 'sent'; ex: Explained; signature: string; status: 'confirming' | 'confirmed' | 'failed' | 'unknown' }

const when = (sec: number) => dayTime(sec * 1000)

export function StakePanel({ c, w, me, holder, onChanged }: { c: CommunityOn; w: HolderWallet; me: Me | null | undefined; holder: Holder; onChanged: () => Promise<void> }) {
  const [step, setStep] = useState<Step>({ kind: 'idle' })
  const [amounts, setAmounts] = useState<Record<number, string>>({})
  const [errs, setErrs] = useState<Record<number, string | null>>({})
  const [err, setErr] = useState<string | null>(null)
  const dialog = useRef<HTMLDivElement>(null)
  const chain = holder.data
  // With no round open, every open stake counts from the next snapshot.
  const snapAt = c.round ? (c.round.snapshot?.at ?? c.round.opens_at) : null
  const snapSec = snapAt ? Date.parse(snapAt) / 1000 : null
  const decimals = chain?.decimals ?? 6

  const open = (plan: StakePlan, ex: Explained) => {
    setErr(null)
    setStep({ kind: 'confirm', plan, ex, busy: null })
    requestAnimationFrame(() => dialog.current?.scrollIntoView({ block: 'nearest', behavior: 'smooth' }))
  }

  const askStake = (p: ChainPool) => {
    const a = parseAmount(amounts[p.days] ?? '', decimals)
    if (!a.ok) return setErrs({ ...errs, [p.days]: a.error })
    if (chain && a.raw > chain.balanceRaw) return setErrs({ ...errs, [p.days]: `Your wallet has ${tokensFull(rawToTokens(chain.balanceRaw, decimals))} ${TOKEN}.` })
    if (p.freeNonce == null) return setErrs({ ...errs, [p.days]: 'This page manages up to 30 stakes per pool; withdraw an old one first.' })
    setErrs({ ...errs, [p.days]: null })
    const amount = tokensFull(rawToTokens(a.raw, decimals))
    open(
      { kind: 'stake', pool: p.address, days: p.days, nonce: p.freeNonce, amountRaw: a.raw, duration: Math.max(1, p.pool?.minDuration ?? 1) },
      explainStake({ amount, days: p.days, weight: tierWeight(c, p.days), pool: p.address, snapshot: !!c.round?.snapshot }),
    )
  }

  const sign = async (s: Extract<Step, { kind: 'confirm' }>) => {
    if (!w.address) return setErr('Connect your wallet first.')
    setErr(null)
    setStep({ ...s, busy: 'building' })
    let bytes: Uint8Array
    try {
      const { buildStakingTx } = await import('./staking')
      const built = await buildStakingTx(s.plan, { rpc: chainRpc(), network: c.network, program: c.program, mint: c.mint, wallet: w.address })
      bytes = built.tx.serialize()
    } catch (e) {
      setStep({ ...s, busy: null })
      return setErr(`Couldn't prepare the transaction: ${(e as Error).message}`)
    }
    setStep({ ...s, busy: 'signing' })
    let signature: string
    try {
      signature = await w.signAndSend(bytes)
    } catch (e) {
      setStep({ ...s, busy: null })
      return setErr(`Your wallet didn't send it: ${(e as Error).message || 'refused'}.`)
    }
    setStep({ kind: 'sent', ex: s.ex, signature, status: 'confirming' })
    if (s.plan.kind === 'stake') setAmounts({ ...amounts, [s.plan.days]: '' })
    const status = await waitForSignature(chainRpc(), signature)
    setStep({ kind: 'sent', ex: s.ex, signature, status })
    await Promise.all([holder.reload(), onChanged()])
  }

  const connected = !!w.address
  return (
    <Card
      title="Stake to vote"
      label="Staking"
      note={`Stake ${TOKEN} in one of three pools on Streamflow's staking program. A stake votes until you start unstaking; then the pool's countdown runs, the stake stops voting, and when the countdown ends you withdraw. Your wallet signs every step; this site never holds the tokens you stake.`}
      aside={<NetworkChip network={c.network} />}
    >
      {!connected && (
        <div className="flex flex-col gap-2 rounded-[3px] bg-surface px-3 py-3" data-k="stake-connect">
          <p className="text-sm">Connect a wallet to stake or manage your stakes.</p>
          <ConnectWallet w={w} />
        </div>
      )}
      {connected && holder.error && (
        <Notice state="error">Can't read your stakes from Solana: {holder.error} Staking is paused until it can.</Notice>
      )}
      {connected && chain && (
        <p className="num text-sm" data-k="balance">
          <span className="text-muted">In your wallet: </span>
          <span className="font-medium">
            {tokensFull(rawToTokens(chain.balanceRaw, decimals))} {TOKEN}
          </span>
          <span className="text-muted"> · read from Solana at slot {new Intl.NumberFormat('en-US').format(chain.slot)}</span>
        </p>
      )}

      <div className="grid gap-4 md:grid-cols-3" data-k="tiers">
        {c.pools.map((pool) => {
          const cp = chain?.pools.find((p) => p.address === pool.address) ?? null
          const weight = tierWeight(c, pool.days)
          const fromApi = !cp && me ? me.stakes.filter((s) => s.pool_days === pool.days) : []
          const blocked = !connected || !cp || !!cp.problem || step.kind === 'confirm'
          // The pool's total as this page just read it from Solana, else the
          // brain's (read every minute). Streamflow's total leaves out stakes
          // whose countdown has started.
          const total = cp?.pool ? rawToTokens(cp.pool.totalStake, decimals) : pool.total_staked
          // Whose stakes we know: the connected wallet's (from Solana) or the
          // signed-in wallet's (from the brain).
          const known = !!cp || !!me
          const mine = myPoolStake(cp ? cp.entries.map((e) => ({ amount: rawToTokens(e.amount, decimals), unstaking: e.unstakeTs > 0 })) : fromApi.map((s) => ({ amount: s.amount, unstaking: s.unstaking })))
          const share = known ? poolShare(mine.staked, total) : null
          return (
            <section key={pool.address} aria-label={`${tierName(pool.days)} pool`} data-tier={pool.days} className="flex min-w-0 flex-col gap-3 rounded-[4px] border border-line p-4">
              <div className="flex items-start justify-between gap-3">
                <div className="min-w-0">
                  <h3 className="font-medium">{pool.days}-day pool</h3>
                  <p className="text-xs text-muted">Unstaking takes {pool.days} days</p>
                </div>
                <div className="flex flex-col items-end">
                  <span className="text-2xl font-semibold tracking-tight" data-k="tier-weight">
                    {times(weight)}
                  </span>
                  <span className="text-xs text-muted">weight</span>
                </div>
              </div>
              <dl className="grid grid-cols-[auto_minmax(0,1fr)] items-baseline gap-x-3 gap-y-1 text-sm" data-k="pool-stats">
                {known && (
                  <>
                    <dt className="text-muted">Your stake</dt>
                    <dd className="num text-right font-medium" data-k="mine">
                      {mine.staked > 0 ? (
                        <>
                          {tokensFull(mine.staked)} <span className="font-normal text-muted">{TOKEN}</span>
                        </>
                      ) : (
                        <span className="font-normal text-muted">None</span>
                      )}
                    </dd>
                  </>
                )}
                <dt className="text-muted">Whole pool</dt>
                <dd className="num text-right" data-k="pool-total">
                  {total == null ? (
                    <span className="text-muted">Unavailable just now</span>
                  ) : (
                    <>
                      {tokensFull(total)} <span className="text-muted">{TOKEN}</span>
                    </>
                  )}
                </dd>
                {share != null && (
                  <>
                    <dt className="text-muted">Your share</dt>
                    <dd className="text-right" data-k="share">
                      <span className="num font-medium">{shareText(share)}</span> <span className="text-muted">of the pool</span>
                    </dd>
                  </>
                )}
              </dl>
              {share != null && (
                <div className="h-1.5 overflow-hidden rounded-full bg-surface" aria-hidden="true" data-k="share-bar">
                  <div className="h-full rounded-full bg-accent" style={{ width: `${Math.max(share * 100, 1)}%` }} />
                </div>
              )}
              {known && mine.unstaking > 0 && (
                <p className="text-xs text-muted" data-k="unstaking-note">
                  Plus {tokensFull(mine.unstaking)} {TOKEN} of yours unstaking: no longer voting, so not in the pool’s total.
                </p>
              )}
              <div className="flex flex-wrap items-center gap-x-2 gap-y-1 text-xs text-muted">
                Pool <AddressLink address={pool.address} network={c.network} />
                {cp && (cp.problem ? <Badge health="critical" label={cp.problem} /> : <span data-k="verified" className="inline-flex items-center gap-1"><Badge health="good" label={`Checked on Solana: holds ${TOKEN}, ${pool.days}-day countdown`} /></span>)}
              </div>

              {(cp?.entries.length ?? 0) + fromApi.length > 0 && (
                <ul className="flex flex-col border-t border-line" data-k="my-stakes">
                  {cp?.entries.map((e) => {
                    const line = stakeLine(e, cp.pool?.unstakePeriod ?? pool.days * 86_400, Date.now() / 1000, snapSec, when)
                    const amount = tokensFull(rawToTokens(e.amount, decimals))
                    return (
                      <StakeRow key={e.address} amount={amount} line={line} weight={weight}>
                        {(line.state === 'counting' || line.state === 'next_round') && (
                          <button
                            type="button"
                            className={`${plain} text-xs`}
                            disabled={blocked}
                            onClick={() => open({ kind: 'request', pool: pool.address, days: pool.days, nonce: e.nonce }, explainRequest({ amount, days: pool.days, unlock: dayTime(Date.now() + pool.days * 86_400_000) }))}
                          >
                            Start unstaking
                          </button>
                        )}
                        {line.state === 'unlocked' && (
                          <button type="button" className={`${primary} text-xs`} disabled={blocked} onClick={() => open({ kind: 'unstake', pool: pool.address, days: pool.days, nonce: e.nonce }, explainUnstake({ amount, days: pool.days }))}>
                            Withdraw
                          </button>
                        )}
                      </StakeRow>
                    )
                  })}
                  {fromApi.map((s, i) => (
                    <StakeRow key={i} amount={tokensFull(s.amount)} line={apiStakeLine(s, Date.now(), when)} weight={weight} />
                  ))}
                </ul>
              )}
              {fromApi.length > 0 && <p className="text-xs text-muted">Connect your wallet to unstake or withdraw these.</p>}

              <div className="mt-auto flex flex-col gap-1.5 border-t border-line pt-3">
                <label className="text-xs text-muted" htmlFor={`stake-${pool.days}`}>
                  Amount to stake
                </label>
                <div className="flex gap-2">
                  <div className="relative min-w-0 flex-1">
                    <input
                      id={`stake-${pool.days}`}
                      inputMode="decimal"
                      autoComplete="off"
                      placeholder="0"
                      value={amounts[pool.days] ?? ''}
                      onChange={(e) => setAmounts({ ...amounts, [pool.days]: e.target.value })}
                      disabled={blocked}
                      className={`${input} num pr-12 font-mono`}
                      aria-label={`Amount to stake in the ${tierName(pool.days)} pool`}
                    />
                    <button
                      type="button"
                      className="absolute top-1/2 right-1.5 -translate-y-1/2 rounded-[2px] px-1.5 py-0.5 text-xs text-muted hover:text-ink disabled:opacity-50"
                      disabled={blocked || !chain}
                      onClick={() => chain && setAmounts({ ...amounts, [pool.days]: rawToText(chain.balanceRaw, decimals) })}
                    >
                      Max
                    </button>
                  </div>
                  <button type="button" className={primary} disabled={blocked} onClick={() => cp && askStake(cp)}>
                    Stake…
                  </button>
                </div>
                {errs[pool.days] && <p className="text-xs" role="alert"><Badge health="warning" label={errs[pool.days]!} /></p>}
              </div>
            </section>
          )
        })}
      </div>

      {step.kind === 'confirm' && (
        <div ref={dialog} role="dialog" aria-label={step.ex.title} className="flex flex-col gap-3 rounded-[4px] border-2 border-ink p-4 sm:p-5" data-k="confirm">
          <div className="flex flex-wrap items-center justify-between gap-2">
            <h3 className="text-lg font-medium">{step.ex.title}</h3>
            <NetworkChip network={c.network} />
          </div>
          <p className="text-sm text-muted">What this transaction does, before your wallet asks you to approve it:</p>
          <ul className="flex list-disc flex-col gap-1.5 pl-5 text-sm leading-relaxed">
            {step.ex.lines.map((l) => (
              <li key={l}>{l}</li>
            ))}
          </ul>
          <div className="flex flex-wrap items-center gap-2">
            <button type="button" className={primary} disabled={step.busy != null} onClick={() => void sign(step)}>
              {step.busy === 'building' ? 'Preparing…' : step.busy === 'signing' ? `Waiting for ${w.name ?? 'your wallet'}…` : `Sign with ${w.name ?? 'your wallet'}`}
            </button>
            <button type="button" className={plain} disabled={step.busy != null} onClick={() => setStep({ kind: 'idle' })}>
              Cancel
            </button>
          </div>
        </div>
      )}
      {step.kind === 'sent' && (
        <div role="status" className="flex flex-wrap items-center gap-2 text-sm" data-k="stake-result" data-status={step.status}>
          <Badge
            health={step.status === 'confirmed' ? 'good' : step.status === 'failed' ? 'critical' : 'serious'}
            label={
              step.status === 'confirming'
                ? `${step.ex.title}: sent; waiting for Solana to confirm…`
                : step.status === 'confirmed'
                  ? `${step.ex.title}: confirmed.`
                  : step.status === 'failed'
                    ? `${step.ex.title}: Solana refused it. Nothing changed.`
                    : `${step.ex.title}: sent, but not confirmed yet. Check it on Explorer.`
            }
          />
          <AddressLink address={step.signature} network={c.network} kind="tx" />
        </div>
      )}
      {err && (
        <p role="alert">
          <Badge health="critical" label={err} />
        </p>
      )}

      <div className="flex flex-col gap-1 border-t border-line pt-3 text-xs text-muted">
        <p>
          Weights: {c.pools.map((p) => `${p.days} days ${times(tierWeight(c, p.days))}`).join(', ')}. A stake locks about 0.0017 SOL of rent until you withdraw. Nothing pays stakers.
        </p>
        <p>
          You can also use{' '}
          <a href="https://app.streamflow.finance/" target="_blank" rel="noreferrer">
            Streamflow's own app
          </a>
          . We haven't checked it with this token, so it may not list these pools.
        </p>
        <p data-attribution="solana">Stakes read from Solana {c.network} (Streamflow's staking program) through its public RPC.</p>
      </div>
    </Card>
  )
}

function StakeRow({ amount, line, weight, children }: { amount: string; line: StakeLine; weight: number; children?: ReactNode }) {
  return (
    <li className="flex items-center justify-between gap-3 border-b border-line py-2 last:border-b-0" data-stake={line.state}>
      <div className="flex min-w-0 flex-col">
        <span className="num text-sm font-medium">
          {amount} <span className="font-normal text-muted">{TOKEN}</span>
        </span>
        <span className="text-xs text-muted">
          {line.label}
          {line.state === 'counting' && ` · ${times(weight)}`}
        </span>
      </div>
      {children ?? (line.state === 'countdown' ? <Tag>Unstaking</Tag> : null)}
    </li>
  )
}

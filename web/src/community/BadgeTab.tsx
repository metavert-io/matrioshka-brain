// The Founder Badge tab: the badge, its price and what claiming does, the
// claim (the brain builds and co-signs the transaction, this page checks it,
// the holder's wallet signs and sends it), and the founders so far.
import { useRef, useState } from 'react'
import { Badge as Pill, Notice } from '../components/ui'
import { cantLoad } from '../states'
import { ApiError, communityApi } from './api'
import { BADGE_IMAGE, allHeld, checkClaimTx, claimGate, claimSteps, myFounder, supplyWords, type BadgeInfo, type BadgeOn } from './badge'
import { waitForSignature } from './chain'
import { TOKEN, chainRpc, dayTime, short, tokensFull, type CommunityOn, type Me } from './community'
import type { HolderWallet } from './hooks'
import { SITE } from './site'
import { AddressLink, Card, Tag, plain, primary } from './ui'

type Step =
  | { kind: 'idle' }
  | { kind: 'confirm' }
  | { kind: 'busy'; what: 'building' | 'signing' | 'confirming' | 'recording' }
  | { kind: 'done'; n: number | null; signature: string }

const b64 = (s: string) => Uint8Array.from(atob(s), (ch) => ch.charCodeAt(0))
const wait = (ms: number) => new Promise((r) => setTimeout(r, ms))

export function BadgePanel({ c, w, me, info, reload }: { c: CommunityOn; w: HolderWallet; me: Me | null | undefined; info: { data: BadgeInfo | null; error: string | null }; reload: () => Promise<void> }) {
  const b = info.data
  return (
    <Card title="Founder Badge" label="The Founder Badge" note="A badge for the holders who back the brain early. It sits in your wallet, can’t be transferred or sold, and does nothing else.">
      {b ? (
        b.enabled ? (
          <Open c={c} w={w} me={me} b={b} reload={reload} />
        ) : (
          <div className="grid items-center gap-6 sm:grid-cols-[minmax(0,200px)_minmax(0,1fr)]">
            <BadgeArt />
            <Notice state="empty">Claims open soon.</Notice>
          </div>
        )
      ) : info.error ? (
        <Notice state="error">{cantLoad('the Founder Badge', info.error)}</Notice>
      ) : (
        <div data-state="loading" aria-label="Loading the Founder Badge" className="h-56 rounded-[4px] bg-surface" />
      )}
    </Card>
  )
}

function BadgeArt({ size = 'max-w-[220px]' }: { size?: string }) {
  return <img src={BADGE_IMAGE} alt={`The ${SITE.badge?.name ?? 'Founder Badge'}`} className={`aspect-square w-full ${size} justify-self-center`} data-k="badge-art" />
}

function Open({ c, w, me, b, reload }: { c: CommunityOn; w: HolderWallet; me: Me | null | undefined; b: BadgeOn; reload: () => Promise<void> }) {
  const [step, setStep] = useState<Step>({ kind: 'idle' })
  const [err, setErr] = useState<string | null>(null)
  const box = useRef<HTMLDivElement>(null)
  const mine = myFounder(b, me?.wallet)
  const gate = claimGate(b, me)

  const claim = async () => {
    if (!me) return
    if (!w.address) return setErr('Connect your wallet first.')
    if (w.address !== me.wallet) return setErr(`Your wallet is ${short(w.address)}, but you’re signed in as ${short(me.wallet)}. Sign out and in again with this wallet.`)
    setErr(null)
    setStep({ kind: 'busy', what: 'building' })
    let bytes: Uint8Array
    try {
      const got = await communityApi.badgeClaim()
      bytes = b64(got.tx)
    } catch (e) {
      setStep({ kind: 'confirm' })
      return setErr(e instanceof ApiError && e.detail ? e.detail : `Couldn’t prepare the claim: ${(e as Error).message}`)
    }
    const problem = checkClaimTx(bytes, { wallet: me.wallet, mint: c.mint, badgeMint: b.mint, treasury: b.treasury, priceRaw: b.price_raw, decimals: b.decimals })
    if (problem) {
      setStep({ kind: 'confirm' })
      return setErr(`This page didn’t pass the claim to your wallet: ${problem}`)
    }
    setStep({ kind: 'busy', what: 'signing' })
    let signature: string
    try {
      signature = await w.signAndSend(bytes)
    } catch (e) {
      setStep({ kind: 'confirm' })
      return setErr(`Your wallet didn’t send it: ${(e as Error).message || 'refused'}.`)
    }
    setStep({ kind: 'busy', what: 'confirming' })
    const status = await waitForSignature(chainRpc(), signature)
    if (status === 'failed') {
      setStep({ kind: 'confirm' })
      return setErr('The claim failed on Solana, so nothing was paid and no badge was made.')
    }
    setStep({ kind: 'busy', what: 'recording' })
    let n: number | null = null
    for (let i = 0; i < 10 && n == null; i++) {
      const r = await communityApi.badgeSent(signature).catch(() => null)
      if (r?.state === 'recorded') n = r.n
      else if (r?.state === 'failed') break
      else await wait(3000)
    }
    setStep({ kind: 'done', n, signature })
    await reload()
  }

  return (
    <div className="flex flex-col gap-6" data-k="badge">
      <div className="grid items-start gap-6 sm:grid-cols-[minmax(0,220px)_minmax(0,1fr)]">
        <BadgeArt />
        <div className="flex min-w-0 flex-col gap-4">
          <dl className="grid grid-cols-[auto_minmax(0,1fr)] gap-x-4 gap-y-1.5 text-sm">
            <dt className="text-muted">Price</dt>
            <dd className="num font-medium" data-k="badge-price">
              {tokensFull(b.price)} {TOKEN}, to the site’s treasury
            </dd>
            <dt className="text-muted">Treasury</dt>
            <dd>
              <AddressLink address={b.treasury} network={c.network} />
            </dd>
            <dt className="text-muted">Supply</dt>
            <dd className="num" data-k="badge-supply">
              {supplyWords(b)}
            </dd>
            <dt className="text-muted">Founders</dt>
            <dd className="num" data-k="badge-count">
              {b.count}
            </dd>
            <dt className="text-muted">Badge token</dt>
            <dd>
              <AddressLink address={b.mint} network={c.network} />
            </dd>
          </dl>

          {mine ? (
            <div className="flex flex-col gap-1 rounded-[4px] border-2 border-ink p-4" data-k="badge-mine">
              <span className="text-lg font-semibold">You’re Founder #{mine.n}</span>
              <span className="text-sm text-muted">
                Claimed {dayTime(Date.parse(mine.at))} · <AddressLink address={mine.signature} network={c.network} kind="tx" />
              </span>
            </div>
          ) : step.kind === 'done' ? (
            <div className="flex flex-col gap-1 rounded-[4px] border-2 border-ink p-4" data-k="badge-done">
              <span className="text-lg font-semibold">{step.n ? `You’re Founder #${step.n}` : 'Your badge is on its way'}</span>
              <span className="text-sm text-muted">
                {step.n ? 'It’s in your wallet now.' : 'Solana has the claim; this page will list you once the brain has read it.'} <AddressLink address={step.signature} network={c.network} kind="tx" />
              </span>
            </div>
          ) : !gate.ok ? (
            <p className="text-sm" data-k="badge-gate">
              {gate.kind === 'signin' ? (
                <span className="text-muted">{gate.reason} The sign-in is at the top of this page.</span>
              ) : gate.kind === 'soldout' ? (
                <span className="font-medium">{gate.reason}</span>
              ) : (
                <Pill health="warning" label={gate.reason} />
              )}
            </p>
          ) : step.kind === 'idle' ? (
            <div className="flex flex-col gap-2">
              {allHeld(b) && (
                <p className="text-sm text-muted" data-k="badge-held">
                  The last badges are being claimed right now. A claim that isn’t sent frees its badge within 5 minutes.
                </p>
              )}
              <button
                type="button"
                className={`${primary} self-start`}
                onClick={() => {
                  setErr(null)
                  setStep({ kind: 'confirm' })
                  requestAnimationFrame(() => box.current?.scrollIntoView({ block: 'nearest', behavior: 'smooth' }))
                }}
                data-k="badge-claim"
              >
                Claim the Founder Badge
              </button>
            </div>
          ) : (
            <div ref={box} role="dialog" aria-label="Claim the Founder Badge" className="flex flex-col gap-3 rounded-[4px] border-2 border-ink p-4" data-k="badge-confirm">
              <h3 className="font-medium">Claim the Founder Badge</h3>
              <ol className="flex list-decimal flex-col gap-1.5 pl-5 text-sm">
                {claimSteps(b).map((s) => (
                  <li key={s}>{s}</li>
                ))}
              </ol>
              <div className="flex flex-wrap items-center gap-3">
                <button type="button" className={primary} disabled={step.kind === 'busy'} onClick={() => void claim()} data-k="badge-sign">
                  {step.kind === 'busy'
                    ? { building: 'Preparing…', signing: `Waiting for ${w.name ?? 'your wallet'}…`, confirming: 'Confirming on Solana…', recording: 'Recording your badge…' }[step.what]
                    : `Claim with ${w.name ?? 'your wallet'}`}
                </button>
                <button type="button" className={plain} disabled={step.kind === 'busy'} onClick={() => setStep({ kind: 'idle' })}>
                  Cancel
                </button>
              </div>
            </div>
          )}
          {err && (
            <p role="alert">
              <Pill health="critical" label={err} />
            </p>
          )}
          <p className="text-xs text-muted" data-k="badge-disclosure">
            The badge is cosmetic: it gives no votes, rewards, rights or access. It can’t be transferred or sold, and there are no refunds. The {TOKEN} paid for it goes to the site’s treasury.
          </p>
        </div>
      </div>

      <section aria-label="Founders" className="flex flex-col gap-2 border-t border-line pt-4">
        <h3 className="text-sm font-medium">Founders</h3>
        {b.founders.length === 0 ? (
          <p className="text-sm text-muted" data-k="founders-none">
            No founders yet. The first claim is Founder #1.
          </p>
        ) : (
          <ol className="grid gap-x-6 gap-y-1.5 text-sm sm:grid-cols-2 lg:grid-cols-3" data-k="founders">
            {b.founders.map((f) => (
              <li key={f.wallet} className={`flex items-center gap-2 rounded-[3px] px-1.5 py-0.5 ${f.wallet === me?.wallet ? 'bg-surface' : ''}`} data-n={f.n}>
                <span className="num w-10 shrink-0 text-muted">#{f.n}</span>
                <AddressLink address={f.wallet} network={c.network} />
                {f.wallet === me?.wallet && <Tag strong>You</Tag>}
                <span className="ml-auto text-xs text-muted">{dayTime(Date.parse(f.at))}</span>
              </li>
            ))}
          </ol>
        )}
      </section>
    </div>
  )
}

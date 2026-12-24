// The Holders view's top for a signed-out visitor: on the Vote tab the
// landing (who it's for, the contract address, "Connect wallet" through the
// clickwrap, a quiet way to look around first, how it works); on the other
// tabs a one-line strip to sign in. The words are in holders.ts.
import { useEffect, useRef, useState } from 'react'
import { Badge, Notice } from '../components/ui'
import { plainError } from '../states'
import { short, type CommunityOn } from './community'
import { ConnectWallet } from './Connect'
import { LANDING, contractAddress, howItWorks } from './holders'
import type { HolderWallet, Session } from './hooks'
import { HAS_BADGE } from './site'
import { plain, primary } from './ui'

/** A connect started from a sign-in button goes on to sign in once the wallet is connected. */
function useSignAfterConnect(w: HolderWallet, s: Session) {
  const signAfter = useRef(false)
  useEffect(() => {
    if (!signAfter.current || !w.address || s.me !== null || s.busy) return
    signAfter.current = false
    void s.signIn()
  }, [w.address, s])
  return () => (signAfter.current = true)
}

export function Landing({ c, w, s }: { c: CommunityOn; w: HolderWallet; s: Session }) {
  const signAfter = useSignAfterConnect(w, s)
  const problem = s.problem ?? w.error
  return (
    <section aria-label={LANDING.eyebrow} data-k="landing" className="flex min-w-0 flex-col gap-6 rounded-[4px] border border-line bg-card p-5 sm:p-8">
      <div className="flex max-w-[72ch] flex-col gap-3">
        <p className="text-xs font-medium tracking-widest text-muted uppercase">{LANDING.eyebrow}</p>
        <h2 className="text-2xl font-semibold tracking-tight sm:text-3xl">{LANDING.headline}</h2>
        {LANDING.lines.map((l, i) => (
          <p key={i} className={`text-base leading-relaxed ${i ? 'text-muted' : ''}`} data-k="landing-line">
            {l}
          </p>
        ))}
      </div>

      <div className="flex flex-col gap-3">
        <div className="flex flex-wrap items-center gap-x-5 gap-y-3">
          {w.address ? (
            <button type="button" className={primary} disabled={s.busy} onClick={() => void s.signIn()}>
              {s.busy ? `Waiting for ${w.name ?? 'the wallet'}…` : 'Sign in'}
            </button>
          ) : (
            <ConnectWallet w={w} strong label={LANDING.connect} onConnect={signAfter} />
          )}
          <a href="#/" className="text-sm text-muted underline-offset-2 hover:text-ink" data-k="look-around">
            {LANDING.lookAround}
          </a>
        </div>
        {w.address && (
          <div className="flex flex-wrap items-center gap-3 text-sm">
            <Badge health="good" label={`${w.name}: ${short(w.address)}`} />
            <button type="button" className={`${plain} text-xs`} onClick={w.disconnect}>
              Disconnect
            </button>
          </div>
        )}
        <p className="text-xs text-muted">Signing in is a short message your wallet signs to prove it's yours: not a transaction, and free. The session lasts 7 days.</p>
        {s.error && <Notice state="error">Can't check your session: {plainError(s.error)}.</Notice>}
        {problem && (
          <p role="alert">
            <Badge health="critical" label={problem} />
          </p>
        )}
      </div>

      <ContractAddress c={c} />

      <div className="flex flex-col gap-3 border-t border-line pt-5">
        <h3 className="text-sm font-medium">How it works</h3>
        <ol className="grid gap-4 sm:grid-cols-3" data-k="how">
          {howItWorks(c).map((x, i) => (
            <li key={x.step} className="flex min-w-0 flex-col gap-1.5">
              <span className="flex items-center gap-2">
                <span className="num flex h-6 w-6 shrink-0 items-center justify-center rounded-full bg-surface text-xs font-medium">{i + 1}</span>
                <span className="font-medium" data-k="step">
                  {x.step}
                </span>
              </span>
              <span className="text-sm text-muted">{x.text}</span>
            </li>
          ))}
        </ol>
      </div>
    </section>
  )
}

/** The contract address in full, with a copy button and its Solscan page. */
export function ContractAddress({ c }: { c: Pick<CommunityOn, 'mint' | 'network'> }) {
  const a = contractAddress(c)
  const [copied, setCopied] = useState<'yes' | 'select' | null>(null)
  const copy = async () => {
    try {
      await navigator.clipboard.writeText(a.mint)
      setCopied('yes')
    } catch {
      // No clipboard here: select the address so the holder can copy it.
      const el = document.querySelector('[data-k=mint]')
      if (el) getSelection()?.selectAllChildren(el)
      setCopied('select')
    }
    setTimeout(() => setCopied(null), 2500)
  }
  return (
    <div className="flex min-w-0 flex-col gap-2 rounded-[4px] bg-surface p-4" data-k="contract" role="group" aria-label={a.label}>
      <p className="text-sm font-medium">{a.label}</p>
      <div className="flex min-w-0 flex-wrap items-center gap-x-3 gap-y-2">
        <code className="min-w-0 font-mono text-sm break-all select-all" data-k="mint">
          {a.mint}
        </code>
        <div className="flex items-center gap-3">
          <button type="button" className={`${plain} text-xs`} onClick={() => void copy()} data-k="copy">
            {copied === 'yes' ? 'Copied' : copied === 'select' ? 'Selected: copy it' : 'Copy'}
          </button>
          <a href={a.solscan} target="_blank" rel="noreferrer" className="text-sm" data-k="solscan">
            Solscan
          </a>
        </div>
      </div>
      <p className="text-xs text-muted" data-k="contract-warning">
        {a.warning}
      </p>
    </div>
  )
}

/** Signed out, on any tab but Vote: one line to sign in. */
export function SignInStrip({ w, s }: { w: HolderWallet; s: Session }) {
  const signAfter = useSignAfterConnect(w, s)
  const problem = s.problem ?? w.error
  return (
    <section aria-label="Sign in" className="flex flex-col gap-2 rounded-[4px] border border-line bg-card px-4 py-3" data-k="signin-strip">
      <div className="flex flex-wrap items-center justify-between gap-3">
        <p className="text-sm">
          <span className="font-medium">Sign in with your wallet</span> <span className="text-muted">{HAS_BADGE ? 'to vote, stake or claim the Founder Badge.' : 'to vote or stake.'} It’s a message your wallet signs: free, and not a transaction.</span>
        </p>
        {w.address ? (
          <button type="button" className={primary} disabled={s.busy} onClick={() => void s.signIn()} data-k="strip-signin">
            {s.busy ? `Waiting for ${w.name ?? 'the wallet'}…` : `Sign in as ${short(w.address)}`}
          </button>
        ) : (
          <ConnectWallet w={w} strong label={LANDING.connect} onConnect={signAfter} />
        )}
      </div>
      {s.error && <Notice state="error">Can't check your session: {plainError(s.error)}.</Notice>}
      {problem && (
        <p role="alert">
          <Badge health="critical" label={problem} />
        </p>
      )}
    </section>
  )
}

// Wallet Forensics' gate (the section is currently for
// MATRIOSHKA holders). Shown first on every #/forensics page to anyone who may
// not open it: a warm, plain note (never an error), what the section offers,
// and what to do next, as the holder films and Ask the Brain do: sign in
// (signed out); for a wallet below the minimum, check again (after staking
// more), use another wallet (signs out, then signs in with the one picked),
// or get and stake MATRIOSHKA; try again when the wallet couldn't be read.
// Words in forensics.ts (gateWords). "Use another wallet" signs out the way
// the header's chip does, everywhere at once (sessionHooks.ts
// signOutEverywhere); the page asks the brain again whenever the visitor
// signs in or out anywhere (ForensicsView's useAccess), and this gate stays
// on screen while it does, so the wallet picker stays open.
import { lazy, Suspense, useState } from 'react'
import { TOKEN } from '../site'
import { PageHeader } from '../../components/ui'
import { SIGN_OUT_FAILED, signOutEverywhere, useOnSessionChange } from '../sessionHooks'
import { plain, primary } from '../ui'
import { gateWords, type Access } from './forensics'

const ForensicsSignIn = lazy(() => import('./ForensicsSignIn'))

/** `checking`: the brain is being asked again (after a sign-in or sign-out anywhere, or "Check again"); `access` is
 * then the last answer, which may be another wallet's, so the gate shows none of it and offers nothing until the
 * new answer comes (review F2). */
export function HolderGate({ access, checking = false, onAgain }: { access: Access; checking?: boolean; onAgain: () => void }) {
  const g = gateWords(access)
  /** "Use another wallet": signed out, choosing the wallet to sign in with. */
  const [switching, setSwitching] = useState(false)
  const [busy, setBusy] = useState(false)
  const [problem, setProblem] = useState<string | null>(null)
  // Signed in or out anywhere (here, the header's chip, another tab): an earlier failure no longer applies (review
  // F1), and once a wallet is signed in the picker's job is done.
  useOnSessionChange((x) => {
    setProblem(null)
    if (x.wallet) setSwitching(false)
  })
  const again = () => {
    setProblem(null)
    onAgain()
  }
  const another = async () => {
    setBusy(true)
    setProblem(null)
    try {
      await signOutEverywhere()
      setSwitching(true)
    } catch {
      setProblem(SIGN_OUT_FAILED)
    } finally {
      setBusy(false)
    }
  }
  return (
    <>
      <PageHeader title={g.title} />
      <section aria-label="Wallet Forensics is for holders" data-testid="forensics-gate" data-action={checking ? 'checking' : switching ? 'switching' : g.action} className="flex min-w-0 flex-col gap-3 rounded-[4px] border border-line bg-card p-5 text-sm leading-relaxed">
        <p className="text-base" data-testid="forensics-gate-thanks">
          {g.thanks}
        </p>
        {g.yours && !switching && !checking && (
          <p className="text-muted" data-testid="forensics-gate-yours">
            {g.yours}
          </p>
        )}
        <p className="text-muted">{g.offers}</p>
        {checking && (
          <p role="status" className="text-muted" data-testid="forensics-gate-checking">
            Checking your wallet…
          </p>
        )}
        {!checking && g.action === 'sign_in' && !switching && (
          <>
            <Suspense fallback={<p className="text-muted">Loading…</p>}>
              <ForensicsSignIn onSignedIn={onAgain} />
            </Suspense>
            <p data-testid="forensics-gate-get" className="text-xs text-muted">
              No {TOKEN} yet?{' '}
              {g.tokenUrl && (
                <>
                  <a href={g.tokenUrl} target="_blank" rel="noreferrer">
                    Get it on pump.fun
                  </a>
                  {' · '}
                </>
              )}
              <a href="#/holders/stake">How staking works</a>
            </p>
          </>
        )}
        {!checking && switching && (
          <div className="flex flex-col gap-2" data-testid="forensics-gate-switch">
            <p>You’re signed out. Connect the wallet you’d like to use, and sign in with it.</p>
            <Suspense fallback={<p className="text-muted">Loading…</p>}>
              <ForensicsSignIn
                fresh
                onSignedIn={() => {
                  setSwitching(false)
                  onAgain()
                }}
              />
            </Suspense>
          </div>
        )}
        {!checking && g.action === 'get_token' && !switching && (
          <>
            <div className="flex flex-wrap gap-2">
              <button type="button" className={plain} onClick={again}>
                Check again
              </button>
              <button type="button" className={plain} disabled={busy} onClick={() => void another()}>
                Use another wallet
              </button>
            </div>
            {problem && (
              <p role="alert" data-testid="forensics-gate-problem" className="text-xs text-muted">
                {problem}
              </p>
            )}
            <div data-testid="forensics-gate-get" className="flex flex-wrap gap-2">
              {g.tokenUrl && (
                <a href={g.tokenUrl} target="_blank" rel="noreferrer" className={`${primary} self-start no-underline hover:no-underline`} style={{ color: 'var(--p-bg)' }}>
                  Get {TOKEN} on pump.fun
                </a>
              )}
              <a href="#/holders/stake" className={`${plain} self-start no-underline`}>
                How to get and stake {TOKEN}
              </a>
            </div>
          </>
        )}
        {!checking && g.action === 'retry' && (
          <div>
            <button type="button" className={plain} onClick={again}>
              Try again
            </button>
          </div>
        )}
      </section>
    </>
  )
}

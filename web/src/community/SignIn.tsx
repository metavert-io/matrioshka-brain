// Sign in with the wallet (connect first, with the clickwrap): the Ask the
// Brain panel's and the Developer keys page's. Inside a WalletShell. After a
// connect started here, it goes straight on to signing; the brain sets the
// session cookie, and `onSignedIn` reads again.
import { useCallback, useEffect, useRef, useState } from 'react'
import { communityApi } from './api'
import { ConnectWallet } from './Connect'
import { useHolderWallet } from './hooks'
import { OwnerOnly } from './OwnCopy'
import { HAS_TOKEN } from './site'
import { signIn } from './siws'
import { primary } from './ui'

const shortAddress = (a: string) => (a.length > 12 ? `${a.slice(0, 4)}…${a.slice(-4)}` : a)

/** The wallet sign-in; on a copy with no token, who may use this part. */
export function SignIn(p: { onSignedIn: () => Promise<void> | void; k?: string; label?: string }) {
  return HAS_TOKEN ? <WalletSignIn {...p} /> : <OwnerOnly k={p.k} />
}

function WalletSignIn({ onSignedIn, k = 'ask-signin', label = 'Connect wallet to sign in' }: { onSignedIn: () => Promise<void> | void; k?: string; label?: string }) {
  const w = useHolderWallet()
  const [busy, setBusy] = useState(false)
  const [problem, setProblem] = useState<string | null>(null)
  const after = useRef(false)
  const go = useCallback(async () => {
    setProblem(null)
    if (!w.address) return setProblem('Connect your wallet first.')
    if (!w.signMessage) return setProblem(`${w.name ?? 'This wallet'} can’t sign messages, so it can’t sign in. Phantom, Backpack and Solflare can.`)
    setBusy(true)
    try {
      await signIn(w.address, { nonce: communityApi.nonce, login: communityApi.login, signMessage: w.signMessage, hostname: location.hostname })
      await onSignedIn()
    } catch (e) {
      const err = e as Error & { detail?: string | null; status?: number }
      setProblem(err.detail ?? (err.status ? `The brain didn’t accept the sign-in (HTTP ${err.status}).` : err.message))
    } finally {
      setBusy(false)
    }
  }, [w.address, w.signMessage, w.name, onSignedIn])
  useEffect(() => {
    if (!after.current || !w.address || busy) return
    after.current = false
    void go()
  }, [w.address, busy, go])
  const shown = problem ?? w.error
  return (
    <div className="flex flex-col gap-2" data-k={k}>
      {w.address ? (
        <button type="button" className={`${primary} self-start`} disabled={busy} onClick={() => void go()}>
          {busy ? `Waiting for ${w.name ?? 'the wallet'}…` : `Sign in as ${shortAddress(w.address)}`}
        </button>
      ) : (
        <ConnectWallet w={w} strong label={label} onConnect={() => (after.current = true)} />
      )}
      {shown && (
        <p role="alert" className="text-sm" style={{ color: 'var(--st-critical)' }}>
          {shown}
        </p>
      )}
    </div>
  )
}

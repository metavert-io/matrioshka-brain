// The shared session (session.ts) for components, and the one way to sign
// out. Light on purpose: the header uses it on every page, so it carries no
// wallet adapter (Wallet Standard only, as the wallet chip always did).
import { useEffect, useRef, useState, useSyncExternalStore } from 'react'
import { getWallets } from '@wallet-standard/app'
import { ApiError, communityApi } from './api.ts'
import { connectTabs, requests, session, watchFetch, withTimeout, type Session, type SessionState } from './session.ts'

/** Who is signed in, following every change. */
export function useSignedIn(): SessionState {
  return useSyncExternalStore(session.subscribe, session.now, session.now)
}

/** Calls `f` each time the session changes after the first read (never on mount): a surface drops what belonged to
 * the last wallet and reads again. A change from one wallet to another comes here too. */
export function useOnSessionChange(f: (s: SessionState) => void) {
  const ref = useRef(f)
  useEffect(() => {
    ref.current = f
  })
  useEffect(() => {
    let epoch = session.now().epoch
    return session.subscribe(() => {
      const s = session.now()
      if (s.epoch === epoch) return
      epoch = s.epoch
      ref.current(s)
    })
  }, [])
}

/** A surface's own reads, sequenced against each other and the session (session.ts `requests`). */
export function useRequests() {
  const [r] = useState(() => requests(session))
  return r
}

/** Reads GET /api/community/me with a ticket, so the answer is noted in the shared session (unless a newer read or a
 * change of session came first). */
export async function readMe() {
  const ticket = session.ticket()
  const me = await communityApi.me()
  session.read(me?.wallet ?? null, ticket)
  return me
}

const AGAIN_MS = 60_000
/** A read that hasn't answered by then counts as failed (and is tried again), so a stalled request never leaves the
 * session unread (review F5). */
const READ_TIMEOUT_MS = 15_000
/** A failed read is tried again after 2, 4, 8… seconds, at most a minute apart. */
export const retryMs = (failures: number) => Math.min(60_000, 2000 * 2 ** Math.max(0, failures - 1))

/** While community voting is on (App.tsx): reads the session on load (again, backing off, until a read answers) and
 * when the tab comes back (at most once a minute after an answer), notes every holder route's 401, and listens to
 * the other tabs. */
export function useSessionWatch(on: boolean) {
  useEffect(() => {
    if (!on) return
    watchFetch(window)
    const stopTabs = connectTabs(window)
    const offOut = session.onSignedOutElsewhere((w) => forgetWallets(w))
    let answered = 0
    let failures = 0
    let busy = false
    let retry: ReturnType<typeof setTimeout> | undefined
    // Set by the cleanup: a read still under way then neither schedules another nor reads again (review F6).
    let stopped = false
    const read = () => {
      if (stopped || busy || document.hidden || (answered && Date.now() - answered < AGAIN_MS)) return
      busy = true
      clearTimeout(retry)
      withTimeout(readMe(), READ_TIMEOUT_MS).then(
        () => {
          answered = Date.now()
          failures = 0
        },
        () => {
          // Unreachable: what's known stays, and it tries again soon.
          failures++
          if (!stopped) retry = setTimeout(read, retryMs(failures))
        },
      ).finally(() => (busy = false))
    }
    read()
    addEventListener('focus', read)
    document.addEventListener('visibilitychange', read)
    return () => {
      stopped = true
      clearTimeout(retry)
      stopTabs()
      offOut()
      removeEventListener('focus', read)
      document.removeEventListener('visibilitychange', read)
    }
  }, [on])
}

type StdWallet = { name: string; chains: readonly string[]; accounts: readonly { address: string }[]; features: Record<string, unknown> }
type Disconnect = { disconnect: () => Promise<void> }

/** Disconnects the holder's wallet that signed out (only an account of that address: never another wallet the page
 * holds) and, if it was the one chosen last, forgets it (the wallet adapter's `walletName`), so no page reconnects it
 * on its own. Never in the owner's Live view, whose wallet signs the mandate. Returns the wallets disconnected. */
export function forgetWallets(
  holder: string | null,
  wallets: readonly StdWallet[] = getWallets().get(),
  storage: Pick<Storage, 'getItem' | 'removeItem'> | null = globalThis.localStorage ?? null,
  hash: string = globalThis.location?.hash ?? '',
): string[] {
  if (!holder || /^#\/live(?:\/|$)/.test(hash)) return []
  let chosen: string | null = null
  try {
    chosen = JSON.parse(storage?.getItem('walletName') ?? 'null') as string | null
  } catch {
    chosen = null
  }
  const gone: string[] = []
  for (const w of wallets) {
    if (!w.chains.some((c) => c.startsWith('solana:')) || !w.accounts.some((a) => a.address === holder)) continue
    gone.push(w.name)
    const d = w.features['standard:disconnect'] as Disconnect | undefined
    void d?.disconnect().catch(() => {})
  }
  if (chosen && gone.includes(chosen)) {
    try {
      storage?.removeItem('walletName')
    } catch {
      // Storage off: nothing remembered.
    }
  }
  return gone
}

export const SIGN_OUT_FAILED = 'Couldn’t sign out. Try again.'

type SignOutDeps = { logout: () => Promise<unknown>; forget: (holder: string | null) => unknown; s: Session }

/** Signs out everywhere, once the brain has ended the session (its logout answered, or a 401 says it already had):
 * this page's wallet disconnects (through the page's own adapter first, when it has one), and every surface and tab
 * follows at once. If the brain couldn't be told, nothing changes and it throws SIGN_OUT_FAILED: the session is
 * still good, so the page must not say otherwise. */
export async function signOutEverywhere(disconnectHere?: () => void, d: SignOutDeps = { logout: communityApi.logout, forget: forgetWallets, s: session }) {
  // Who was signed in, noted first: a 401 from the logout has already signed the session out (watchFetch) by the
  // time it is caught here (review F3).
  const holder = d.s.now().wallet
  try {
    await d.logout()
  } catch (e) {
    if (!(e instanceof ApiError && e.status === 401)) throw new Error(SIGN_OUT_FAILED)
  }
  disconnectHere?.()
  d.forget(holder)
  d.s.signedOut()
}

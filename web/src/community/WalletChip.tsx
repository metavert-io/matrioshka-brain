// The header's wallet chip (community edition). It follows the site's shared
// session (session.ts), not whether some wallet happens to be connected:
// signed in, the signed-in wallet's MATRIOSHKA and SOL (read again every
// minute and when the tab comes back or gets the focus), and a small menu
// with who is signed in, a link to stake, and Sign out (everywhere: Holders,
// Ask, the bell and the other tabs follow at once; if the brain can't be
// told, the menu says so and nothing changes). Signed out, "Sign in", to the
// Holders page; "Checking…" until the site knows which.
import { useEffect, useId, useRef, useState } from 'react'
import { balanceWords, readBalances, type Balances } from './balances'
import { short, tokensShort } from './community'
import { communityInfo } from './landing'
import { SIGN_OUT_FAILED, signOutEverywhere, useOnSessionChange, useSignedIn } from './sessionHooks'
import { tabHref } from './tabs'

const pill = 'rounded-full border border-line px-3 py-1 whitespace-nowrap text-ink no-underline hover:bg-surface'

/** The balances of `account` while it is set, in words; each answer and each failure counts only for its own wallet. */
function useBalances(account: string | null): string {
  const [b, setB] = useState<Balances | null>(null)
  const [failedFor, setFailedFor] = useState<string | null>(null)
  useEffect(() => {
    if (!account) return
    let live = true
    const read = async () => {
      if (document.hidden) return
      const info = await communityInfo()
      if (!info || !live) return
      try {
        const v = await readBalances(account, { mint: info.mint, tokenProgram: info.token_program })
        if (live) {
          setB(v)
          setFailedFor(null)
        }
      } catch {
        if (live) setFailedFor(account)
      }
    }
    const again = () => void read()
    again()
    const id = setInterval(again, 60_000)
    addEventListener('focus', again)
    document.addEventListener('visibilitychange', again)
    return () => {
      live = false
      clearInterval(id)
      removeEventListener('focus', again)
      document.removeEventListener('visibilitychange', again)
    }
  }, [account])
  return b && b.address === account ? balanceWords(b, tokensShort) : failedFor === account ? 'balance unavailable' : 'reading…'
}

export function WalletChip() {
  const s = useSignedIn()
  const account = s.status === 'in' ? s.wallet : null
  const shown = useBalances(account)
  const [open, setOpen] = useState(false)
  const [busy, setBusy] = useState(false)
  const [problem, setProblem] = useState<string | null>(null)
  const box = useRef<HTMLDivElement>(null)
  const button = useRef<HTMLButtonElement>(null)
  const id = useId()
  // Any change of session (here, another tab, the brain) closes the menu and clears what it said.
  useOnSessionChange(() => {
    setOpen(false)
    setProblem(null)
  })
  useEffect(() => {
    if (!open) return
    const away = (e: PointerEvent) => {
      if (!box.current?.contains(e.target as Node)) setOpen(false)
    }
    const page = () => setOpen(false)
    document.addEventListener('pointerdown', away)
    addEventListener('hashchange', page)
    return () => {
      document.removeEventListener('pointerdown', away)
      removeEventListener('hashchange', page)
    }
  }, [open])
  if (s.status === 'unknown')
    return (
      <span data-testid="wallet-chip" data-state="checking" className={`${pill} text-muted`} style={{ color: 'var(--p-muted)' }}>
        Checking…
      </span>
    )
  if (!account)
    return (
      <a href={tabHref('stake')} data-testid="wallet-chip" className={pill}>
        Sign in
      </a>
    )
  const signOut = async () => {
    setBusy(true)
    setProblem(null)
    try {
      await signOutEverywhere()
      setOpen(false)
    } catch {
      setProblem(SIGN_OUT_FAILED)
    } finally {
      setBusy(false)
    }
  }
  return (
    <div
      ref={box}
      className="relative"
      onKeyDown={(e) => {
        if (e.key === 'Escape' && open) {
          e.stopPropagation()
          setOpen(false)
          button.current?.focus()
        }
      }}
    >
      <button
        ref={button}
        type="button"
        data-testid="wallet-chip"
        aria-expanded={open}
        aria-controls={id}
        title={`Your wallet ${short(account)}`}
        onClick={() => {
          setProblem(null)
          setOpen(!open)
        }}
        className={`num cursor-pointer ${pill}`}
      >
        {shown}
      </button>
      {open && (
        <div id={id} role="group" aria-label="Your wallet" data-testid="wallet-menu" className="absolute top-full right-0 z-40 mt-2 flex w-60 flex-col gap-1 rounded-[4px] border border-line bg-card py-2 text-sm shadow-xl">
          <p className="px-3 pb-1 text-xs text-muted">
            Signed in as <span className="num font-mono text-ink">{short(account)}</span>
          </p>
          <a href={tabHref('stake')} className="block px-3 py-1.5 no-underline hover:bg-surface" onClick={() => setOpen(false)}>
            Your stake
          </a>
          <button type="button" disabled={busy} onClick={() => void signOut()} className="cursor-pointer px-3 py-1.5 text-left text-ink hover:bg-surface disabled:opacity-60">
            {busy ? 'Signing out…' : 'Sign out'}
          </button>
          {problem && (
            <p role="alert" className="px-3 pt-1 text-xs" style={{ color: 'var(--st-critical)' }}>
              {problem}
            </p>
          )}
        </div>
      )}
    </div>
  )
}

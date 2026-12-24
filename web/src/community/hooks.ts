// The Community view's state: polled loads with a reload, a ticking clock,
// the holder's wallet (signing messages too), the session (the site's shared
// one, sessionHooks.ts), and the holder's stakes read from Solana.
import { useCallback, useEffect, useRef, useState } from 'react'
import { useWallet } from '@solana/wallet-adapter-react'
import { useOwnerWallet, type OwnerWallet } from '../ownerWallet'
import { communityApi } from './api'
import { readHolder, type HolderChain } from './chain'
import { chainRpc, type CommunityOn, type Me } from './community'
import { signIn } from './siws'
import { goHolders } from './landing'
import { meFor } from './session'
import { SIGN_OUT_FAILED, readMe, signOutEverywhere, useOnSessionChange, useSignedIn } from './sessionHooks'

/** Calls `fn` now and every `ms`; `reload()` asks again at once (and resolves once answered). */
export function useLoad<T>(fn: () => Promise<T>, ms: number, deps: unknown[] = []) {
  const [data, setData] = useState<T | undefined>(undefined)
  const [error, setError] = useState<string | null>(null)
  const fnRef = useRef(fn)
  useEffect(() => {
    fnRef.current = fn
  })
  const seq = useRef(0)
  const reload = useCallback(async () => {
    const n = ++seq.current
    try {
      const d = await fnRef.current()
      if (n === seq.current) {
        setData(d)
        setError(null)
      }
    } catch (e) {
      if (n === seq.current) setError((e as Error).message)
    }
  }, [])
  useEffect(() => {
    const s = seq
    const first = setTimeout(() => void reload(), 0)
    const id = setInterval(() => void reload(), ms)
    return () => {
      clearTimeout(first)
      clearInterval(id)
      s.current++
    }
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [reload, ms, ...deps])
  return { data, error, reload }
}

/** The time now, updated every `ms`. */
export function useNow(ms = 1000): number {
  const [now, setNow] = useState(() => Date.now())
  useEffect(() => {
    const id = setInterval(() => setNow(Date.now()), ms)
    return () => clearInterval(id)
  }, [ms])
  return now
}

export type HolderWallet = OwnerWallet & { signMessage: ((m: Uint8Array) => Promise<Uint8Array>) | null }

/** The holder's wallet: the owner wallet's connect and send, plus signMessage for signing in. */
export function useHolderWallet(): HolderWallet {
  const owner = useOwnerWallet()
  const w = useWallet()
  return { ...owner, signMessage: w.signMessage ?? null }
}

export type Session = {
  /** undefined while loading; null when signed out. */
  me: Me | null | undefined
  error: string | null
  busy: boolean
  problem: string | null
  signIn: () => Promise<void>
  signOut: () => Promise<void>
  reload: () => Promise<void>
}

/** The Holders page's session: its reads of GET /me go into the site's shared session (sessionHooks.ts), and it
 * follows that session, so a sign-out anywhere (the header's chip, another tab, the brain refusing a holder route)
 * shows here at once, and one here shows everywhere. Another wallet signed in elsewhere: nothing of the last one
 * shows while the page reads again (meFor). */
export function useSession(wallet: HolderWallet): Session {
  const me = useLoad(readMe, 30_000)
  const shared = useSignedIn()
  const [busy, setBusy] = useState(false)
  const [problem, setProblem] = useState<string | null>(null)
  useOnSessionChange(() => {
    setProblem(null)
    void me.reload()
  })
  return {
    me: meFor(shared, me.data),
    error: me.error,
    busy,
    problem,
    reload: me.reload,
    signIn: async () => {
      setProblem(null)
      if (!wallet.address) return setProblem('Connect your wallet first.')
      if (!wallet.signMessage) return setProblem(`${wallet.name ?? 'This wallet'} can't sign messages, so it can't sign in. Phantom, Backpack and Solflare can.`)
      setBusy(true)
      try {
        await signIn(wallet.address, { nonce: communityApi.nonce, login: communityApi.login, signMessage: wallet.signMessage, hostname: location.hostname })
        await me.reload()
        goHolders()
      } catch (e) {
        const err = e as Error & { detail?: string | null; status?: number }
        setProblem(err.detail ?? (err.status ? `The brain didn't accept the sign-in (HTTP ${err.status}).` : err.message))
      } finally {
        setBusy(false)
      }
    },
    // Signing out disconnects the wallet too, so it isn't reconnected on
    // the next visit (the page reconnects the last wallet on load), and
    // signs out every other part of the site and every other tab.
    signOut: async () => {
      setProblem(null)
      try {
        await signOutEverywhere(wallet.address ? wallet.disconnect : undefined)
      } catch {
        // The brain wasn't told: still signed in, and said so.
        setProblem(SIGN_OUT_FAILED)
        return
      }
      await me.reload()
    },
  }
}

export type Holder = { data: HolderChain | null; error: string | null; loading: boolean; reload: () => Promise<void> }

/** The connected wallet's pools, balance and stakes, read from Solana. */
export function useHolderChain(c: CommunityOn, wallet: string | null): Holder {
  const key = `${c.network}|${c.mint}|${c.pools.map((p) => p.address).join(',')}|${wallet ?? ''}`
  const [got, setGot] = useState<{ key: string; data: HolderChain | null; error: string | null } | null>(null)
  const read = useCallback(
    () => readHolder(chainRpc(), { program: c.program, mint: c.mint, wallet: wallet!, pools: c.pools.map((p) => ({ days: p.days, address: p.address })) }),
    // eslint-disable-next-line react-hooks/exhaustive-deps
    [key],
  )
  useEffect(() => {
    if (!wallet) return
    let live = true
    read()
      .then((data) => live && setGot({ key, data, error: null }))
      .catch((e: Error) => live && setGot({ key, data: null, error: e.message }))
    return () => {
      live = false
    }
  }, [read, key, wallet])
  const reload = useCallback(async () => {
    if (!wallet) return
    try {
      setGot({ key, data: await read(), error: null })
    } catch (e) {
      setGot((g) => ({ key, data: g?.key === key ? g.data : null, error: (e as Error).message }))
    }
  }, [read, key, wallet])
  const mine = wallet && got?.key === key ? got : null
  return { data: mine?.data ?? null, error: mine?.error ?? null, loading: !!wallet && !mine, reload }
}

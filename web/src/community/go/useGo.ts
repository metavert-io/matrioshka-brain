// "Ask, share, reach": the hooks. The live bounties and the signed-in
// wallet's progress, each read once for every component that asks (and again
// when stale or asked to), and the share page's report that it was opened.
import { useEffect, useState, useSyncExternalStore } from 'react'
import { DWELL_MS, live, mine, report, reportedKey, shouldReport, type Live, type Mine } from './go'

// ---- shared reads (one request for every component that asks) ----

type Cache<T> = { at: number; value: T | null; pending: Promise<T> | null; subs: Set<() => void> }

function cache<T>(): Cache<T> {
  return { at: 0, value: null, pending: null, subs: new Set() }
}

const liveCache = cache<Live>()
const mineCache = cache<Mine>()

function read<T>(c: Cache<T>, load: () => Promise<T>, maxAge: number, force = false) {
  if (c.pending || (!force && c.value && Date.now() - c.at < maxAge)) return
  c.pending = load().then((v) => {
    c.value = v
    c.at = Date.now()
    c.pending = null
    c.subs.forEach((f) => f())
    return v
  })
}

function useCached<T>(c: Cache<T>, load: () => Promise<T>, maxAge: number, key = 0): T | null {
  const value = useSyncExternalStore(
    (f) => {
      c.subs.add(f)
      return () => c.subs.delete(f)
    },
    () => c.value,
    () => null,
  )
  useEffect(() => {
    read(c, load, maxAge, key > 0)
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [key])
  return value
}

/** The live bounties (read at most every minute). */
export const useLive = () => useCached(liveCache, live, 60_000)

/** The signed-in wallet's progress; `key` changes read it again. */
export const useMine = (key = 0) => useCached(mineCache, mine, 15_000, key)

/** Asks for the wallet's progress again (after a share is made or deleted). */
export function refreshMine() {
  read(mineCache, mine, 0, true)
}

/** The share page's report that it was opened: once per share per tab, after the answer was on screen for a moment
 * while the tab was visible; a link preview never runs this. */
export function useShareReport(id: string, kind: string | undefined, shown: boolean) {
  const [visible, setVisible] = useState(() => typeof document === 'undefined' || document.visibilityState === 'visible')
  useEffect(() => {
    const on = () => setVisible(document.visibilityState === 'visible')
    document.addEventListener('visibilitychange', on)
    return () => document.removeEventListener('visibilitychange', on)
  }, [])
  useEffect(() => {
    if (!shown) return
    let reported = false
    try {
      reported = sessionStorage.getItem(reportedKey(id)) === '1'
    } catch {
      // Storage off: the brain still counts each person once.
    }
    if (!shouldReport({ id, kind, visible, reported })) return
    const t = setTimeout(() => {
      if (document.visibilityState !== 'visible') return
      try {
        sessionStorage.setItem(reportedKey(id), '1')
      } catch {
        // as above
      }
      void report(id)
    }, DWELL_MS)
    return () => clearTimeout(t)
  }, [id, kind, shown, visible])
}

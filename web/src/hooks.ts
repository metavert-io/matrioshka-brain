import { useEffect, useState } from 'react'

/** Calls `fn` now and every `ms`, again whenever `deps` change; stops
 * polling once `until` says an answer is final. */
export function usePoll<T>(fn: () => Promise<T>, ms: number, deps: unknown[] = [], until?: (d: T) => boolean) {
  const [data, setData] = useState<T | null>(null)
  const [error, setError] = useState<string | null>(null)
  useEffect(() => {
    let live = true
    const tick = () =>
      fn()
        .then((d) => {
          if (!live) return
          setData(d)
          setError(null)
          if (until?.(d)) clearInterval(id)
        })
        .catch((e: Error) => live && setError(e.message))
    const id = setInterval(tick, ms)
    tick()
    return () => {
      live = false
      clearInterval(id)
    }
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, deps)
  return { data, error }
}

// A coin's markers for Ask's price charts (GET /api/community/chart/{pool}/events,
// read once a minute at most per coin however many charts show it).
import { useEffect, useState } from 'react'
import { eventsOf, type Events } from './chart'

const TTL_MS = 60_000
const cache = new Map<string, { at: number; p: Promise<Events | null> }>()

function load(pool: string): Promise<Events | null> {
  const hit = cache.get(pool)
  if (hit && Date.now() - hit.at < TTL_MS) return hit.p
  const p = fetch(`/api/community/chart/${encodeURIComponent(pool)}/events`, { credentials: 'same-origin' })
    .then((r) => (r.ok ? r.json() : null))
    .then((v: unknown) => eventsOf(v))
    .catch(() => null)
  cache.set(pool, { at: Date.now(), p })
  return p
}

/** The markers of `pool` (null while loading, when it has none, or when they can't be read: the chart stands alone). */
export function useCoinEvents(pool: string | null): Events | null {
  const [s, set] = useState<{ pool: string | null; ev: Events | null }>({ pool: null, ev: null })
  useEffect(() => {
    if (!pool) return
    let live = true
    void load(pool).then((ev) => live && set({ pool, ev: ev?.followed ? ev : null }))
    return () => {
      live = false
    }
  }, [pool])
  return pool && s.pool === pool ? s.ev : null
}

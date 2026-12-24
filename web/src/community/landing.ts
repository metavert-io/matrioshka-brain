// The Brain Cam (#/braincam) is the landing view when the brain has community
// voting on: a visit to the bare address (no #) opens it; "#/" stays the
// System view (the nav's "Inside the brain › Overview"). One probe of GET
// /api/community per page load decides it, and whether the nav shows Brain Cam
// and Holders (hidden only when the brain says it's off); the same answer
// gives the wallet chip the token's mint.
import { useEffect, useState } from 'react'
import type { Route } from '../route'
import type { CommunityOn } from './community'

export type CommunityState = 'unknown' | 'on' | 'off' | 'error'

type Probe = { state: CommunityState; info: CommunityOn | null }

let probe: Promise<Probe> | null = null
function ask(): Promise<Probe> {
  probe ??= fetch('/api/community', { credentials: 'same-origin' })
    .then(async (r): Promise<Probe> => {
      if (r.status === 404) return { state: 'off', info: null }
      if (!r.ok) return { state: 'error', info: null }
      const v = (await r.json().catch(() => null)) as CommunityOn | { enabled?: false } | null
      return v?.enabled ? { state: 'on', info: v as CommunityOn } : { state: 'off', info: null }
    })
    .catch((): Probe => ({ state: 'error', info: null }))
  return probe
}

/** The community edition's settings (the mint, the network), once the probe
 * has answered; null while it is off or unreachable. */
export const communityInfo = (): Promise<CommunityOn | null> => ask().then((p) => p.info)

/** The route to show: the bare address opens the Brain Cam while community
 * voting is on (or not yet known), else whatever the hash says. */
export function useLanding(route: Route): { route: Route; community: CommunityState } {
  const [state, setState] = useState<CommunityState>('unknown')
  useEffect(() => {
    let live = true
    void ask().then((p) => live && setState(p.state))
    return () => {
      live = false
    }
  }, [])
  const bare = location.hash === '' || location.hash === '#'
  if (bare && route.view === 'system' && (state === 'on' || state === 'unknown')) return { route: { view: 'braincam', stream: false, broadcast: false }, community: state }
  return { route, community: state }
}

/** After a sign-in: the holder's page from the top, on the tab they were on
 * (#/community/… becomes #/holders/…; from the bare address or another view,
 * the Vote tab). */
export function goHolders() {
  const m = /^#\/(?:holders|community)(\/.*)?$/.exec(location.hash)
  const want = `#/holders${m?.[1] ?? ''}`
  if (location.hash !== want) location.hash = want
  else window.scrollTo(0, 0)
}

// The Community view, loaded on demand (it carries the wallet adapter, and
// Streamflow's SDK loads later still, when a holder builds a transaction).
import { Suspense, lazy } from 'react'
import { NoHolders } from './OwnCopy'
import { HAS_TOKEN } from './site'

const Community = lazy(() => import('../views/Community').then((m) => ({ default: m.Community })))

export function CommunityRoute() {
  if (!HAS_TOKEN) return <NoHolders />
  return (
    <Suspense fallback={<p className="text-sm text-muted">Loading…</p>}>
      <Community />
    </Suspense>
  )
}

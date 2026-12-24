// The footer's on-chain credit. Upstream credits Helius for Solana data; this
// edition usually runs without a Helius key (its stakes come from Solana's
// public RPC), so Helius is credited only while the brain's own Solana feeds
// run, and the public RPC while community voting is on.
import type { Status } from '../api.ts'
import type { CommunityState } from './landing.ts'

/** Whether the brain reads Solana itself (it has a Solana RPC key). */
export function hasSolanaFeeds(s: Pick<Status, 'feeds'> | null | undefined): boolean {
  const f = s?.feeds?.solana_rpc
  return !!f && !(f.state === 'idle' && /needs a Solana RPC key/i.test(f.detail ?? ''))
}

/** The sentence after the market-data credit (with its leading space), or '' while the status is unknown. */
export function onChainCredit(s: Pick<Status, 'feeds'> | null | undefined, community: CommunityState): string {
  if (!s) return ''
  if (hasSolanaFeeds(s)) return ' On-chain data from Solana mainnet via Helius.'
  return community === 'on' ? ' Stakes read from Solana through its public RPC.' : ''
}

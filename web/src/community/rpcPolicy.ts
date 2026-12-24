// Which Solana RPCs this browser may ask, under the brain's
// Content-Security-Policy (web/security-headers.json, `connect-src`): this
// site, Solana's public RPCs (https and wss, mainnet-beta and devnet) and an
// RPC on this computer (127.0.0.1 or localhost, for a local test chain).
// Nothing else, so a page can't send what it holds (the owner's token among
// it) anywhere else. The Proofs page uses it: an RPC the visitor gives
// outside these is never asked; it says why and points at the verifiers
// that can ask any RPC. No React here, so `npm test` runs it.

/** The public RPCs' origins, as `connect-src` lists them (rpcPolicy.test.ts keeps the two in step). */
export const PUBLIC_RPC_ORIGINS = [
  'https://api.mainnet-beta.solana.com',
  'https://api.devnet.solana.com',
  'wss://api.mainnet-beta.solana.com',
  'wss://api.devnet.solana.com',
] as const

/** Hosts on this computer the policy lets through, on any port. */
export const LOCAL_HOSTS = ['127.0.0.1', 'localhost'] as const

/** Whether `origin` is this computer (the page itself served locally). */
export function isLocal(origin: string): boolean {
  try {
    return (LOCAL_HOSTS as readonly string[]).includes(new URL(origin).hostname)
  } catch {
    return false
  }
}

/** Whether the policy lets the browser ask `url` (`here`: this site's origin). A chain on this computer only when the
 * page is served from this computer too: the brain leaves the local sources out of the policy it sends for any other
 * address (community/web.rs; threat model TM-18). */
export function rpcAllowed(url: string, here: string): boolean {
  let u: URL
  try {
    u = new URL(url)
  } catch {
    return false
  }
  if (u.username || u.password) return false
  if (u.origin === here) return true
  if ((PUBLIC_RPC_ORIGINS as readonly string[]).includes(u.origin)) return true
  return isLocal(here) && (u.protocol === 'http:' || u.protocol === 'https:') && (LOCAL_HOSTS as readonly string[]).includes(u.hostname)
}

/** What the Proofs page says for an RPC outside the policy, instead of trying it. */
export const RPC_NOT_ALLOWED =
  'Your browser can only check against Solana’s public RPCs (api.mainnet-beta.solana.com, api.devnet.solana.com) or one on this computer (127.0.0.1 or localhost). To check against any other RPC, use `mb verify <record> --rpc <url>` or `scripts/verify_anchor.py <record> --rpc <url>`.'

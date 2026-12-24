// Links and images built from outside data (CoinGecko, the chain): only
// what has the right shape becomes a link or an image, and every segment
// is encoded, so a value can never point a link somewhere else.

/** Solana's base58 alphabet. */
const BASE58 = /^[1-9A-HJ-NP-Za-km-z]+$/

/** A Solana address: base58, 32 to 44 characters. */
export const isAddress = (s: unknown): s is string => typeof s === 'string' && s.length >= 32 && s.length <= 44 && BASE58.test(s)

/** A transaction signature: base58, 64 to 88 characters. */
export const isSignature = (s: unknown): s is string => typeof s === 'string' && s.length >= 64 && s.length <= 88 && BASE58.test(s)

/** Solscan's page for an account, token or transaction, or null when the id
 * isn't one (show it as plain text then). */
export function solscanLink(kind: 'account' | 'token' | 'tx', id: unknown, devnet = false): string | null {
  if (!(kind === 'tx' ? isSignature(id) : isAddress(id))) return null
  return `https://solscan.io/${kind}/${encodeURIComponent(String(id))}${devnet ? '?cluster=devnet' : ''}`
}

/** A stored answer's hash: 64 hex characters. */
export const isEvidenceHash = (s: unknown): s is string => typeof s === 'string' && /^[0-9a-f]{64}$/i.test(s)

/** The brain's stored copy of what it read (GET /api/evidence/<hash>: the exact bytes it received), or null when the
 * hash isn't one. */
export function evidenceLink(hash: unknown): string | null {
  return isEvidenceHash(hash) ? `/api/evidence/${hash.toLowerCase()}` : null
}

/** The image hosts coin pictures may come from: CoinGecko's own CDNs, as the Content-Security-Policy's `img-src` lists
 * them (web/security-headers.json; links.test.ts keeps the two in step). A coin's image elsewhere is never loaded, so a
 * creator's host never sees who looks at it (threat model TM-18, SEC-G8). */
export const IMAGE_HOSTS = ['coin-images.coingecko.com', 'assets.coingecko.com'] as const

/** A coin's image address, only when it is https on one of [`IMAGE_HOSTS`] (anything else is dropped: the page shows
 * the coin's letters instead). */
export function httpsImage(url: unknown): string | null {
  if (typeof url !== 'string' || url.length > 2048) return null
  try {
    const u = new URL(url)
    const ok = u.protocol === 'https:' && !u.username && !u.password && u.port === '' && (IMAGE_HOSTS as readonly string[]).includes(u.hostname)
    return ok ? u.href : null
  } catch {
    return null
  }
}

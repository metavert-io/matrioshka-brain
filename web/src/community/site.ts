// How this brain is set up: what the brain's `/site.js` said before the app
// loaded (crates/service/src/community/site.rs). Three ways:
//  - `own`: someone's own copy, with no community token. No wallet sign-in,
//    nothing to hold, stake or vote on; its owner uses everything.
//  - `community`: holders of a token sign in with their wallet.
//  - `community_badge`: the same, with a Founder Badge.
// Every page asks here for the token's name and the site's address; none
// writes its own.

export type Setup = 'own' | 'community' | 'community_badge'
export type SiteToken = { symbol: string; name: string; mint: string; network: string }
export type SiteBadge = { name: string; symbol: string; image: string; price: number; supply: number }
/** A key this copy starts without, and what setting it turns on. */
export type MissingKey = { key: string; what: string }
export type Site = {
  setup: Setup
  /** The main address: `https://` and the name, no slash at the end. */
  origin: string
  /** Every name the site answers to, the main one first. */
  names: string[]
  /** An own copy that is open to this browser, with no login. */
  open: boolean
  token: SiteToken | null
  badge: SiteBadge | null
  missing: MissingKey[]
}

const rec = (v: unknown): Record<string, unknown> | null => (v && typeof v === 'object' && !Array.isArray(v) ? (v as Record<string, unknown>) : null)
const str = (v: unknown, or = '') => (typeof v === 'string' && v ? v : or)
const num = (v: unknown) => (typeof v === 'number' && Number.isFinite(v) ? v : 0)

/** The site as the brain described it. With no description (tests, the
 * page's own dev server without a brain) it is a community with a badge,
 * at `here`. */
export function readSite(v: unknown, here: string): Site {
  const o = rec(v)
  if (!o) {
    return {
      setup: 'community_badge',
      origin: here,
      names: [host(here)],
      open: false,
      token: { symbol: 'MATRIOSHKA', name: 'Matrioshka', mint: '', network: 'mainnet' },
      badge: { name: 'Founder Badge', symbol: 'FOUNDER', image: '/badges/founder.png', price: 0, supply: 0 },
      missing: [],
    }
  }
  const t = rec(o.token)
  const b = t ? rec(o.badge) : null
  const origin = /^https?:\/\/[^/\s]+$/.test(str(o.origin)) ? str(o.origin) : here
  return {
    setup: !t ? 'own' : b ? 'community_badge' : 'community',
    origin,
    names: Array.isArray(o.names) && o.names.length ? o.names.filter((n): n is string => typeof n === 'string') : [host(origin)],
    open: !t && o.open === true,
    token: t && { symbol: str(t.symbol, 'TOKEN'), name: str(t.name, str(t.symbol, 'the token')), mint: str(t.mint), network: str(t.network, 'mainnet') },
    badge: b && { name: str(b.name, 'Founder Badge'), symbol: str(b.symbol), image: str(b.image), price: num(b.price), supply: num(b.supply) },
    missing: (Array.isArray(o.missing) ? o.missing : []).map(rec).filter((m) => m !== null && typeof m.key === 'string').map((m) => ({ key: str(m!.key), what: str(m!.what) })),
  }
}

const host = (origin: string) => origin.replace(/^https?:\/\//, '')

const w = globalThis as { __MB_SITE__?: unknown; location?: { origin?: string } }
const here = w.location?.origin && w.location.origin !== 'null' ? w.location.origin : 'http://localhost'

export const SITE: Site = readSite(w.__MB_SITE__, here)
/** Whether there is a community token: sign-in, stakes, votes, holders. */
export const HAS_TOKEN = SITE.token !== null
/** Whether there is a Founder Badge to show. */
export const HAS_BADGE = SITE.badge !== null
/** The token's symbol, as every text writes it. */
export const TOKEN = SITE.token?.symbol ?? 'TOKEN'
/** The main address and its name, for links and examples people copy. */
export const ORIGIN = SITE.origin
export const HOST = host(SITE.origin)

/** Above a sign-in: what to sign in with. An own copy has no wallet
 * sign-in; whoever isn't its owner only reads. */
export const SIGN_IN = HAS_TOKEN
  ? { title: 'Sign in', note: `Sign in with the wallet that stakes your ${TOKEN}. Signing in is a message your wallet signs: free, and not a transaction.` }
  : { title: 'For this copy’s owner', note: 'This is someone’s own copy of the brain: anyone can read it, and this part is its owner’s.' }

/** Where the owner's token is kept in this tab (the Live page asks for it). */
const OWNER_TOKEN_KEY = 'mb.owner_token'
export function ownerTokenHere(): string | null {
  try {
    return globalThis.sessionStorage?.getItem(OWNER_TOKEN_KEY) || null
  } catch {
    return null
  }
}

type FetchHost = { fetch: typeof fetch; location: { origin: string } }

/** On an own copy opened away from its own computer, the owner's token typed
 * in this tab stands in for the wallet session a community's pages use: it
 * goes with this site's own `/api/` requests that name no other key, and
 * nowhere else. Nothing to do where the copy is open, or on a community. */
export function sendOwnerToken(host: FetchHost, site: Pick<Site, 'token' | 'open'> = SITE, token: () => string | null = ownerTokenHere) {
  if (site.token || site.open) return
  const orig = host.fetch
  host.fetch = ((input: RequestInfo | URL, init?: RequestInit) => {
    const t = token()
    if (!t || (typeof Request !== 'undefined' && input instanceof Request)) return orig.call(host, input, init)
    let u: URL
    try {
      u = new URL(String(input), host.location.origin)
    } catch {
      return orig.call(host, input, init)
    }
    const h = new Headers(init?.headers)
    if (u.origin !== host.location.origin || !u.pathname.startsWith('/api/') || h.has('authorization')) return orig.call(host, input, init)
    h.set('authorization', `Bearer ${t}`)
    return orig.call(host, input, { ...init, headers: h })
  }) as typeof fetch
}

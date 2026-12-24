// "Open on Jupiter" (decision D): a plain link to
// Jupiter's swap page for a coin, https://jup.ag/swap/SOL-<mint>, on coin
// cards, Check a coin and Ask answers about a coin. The site's settings
// (GET /api/community/swap, `mb-swap/1`) say whether the links show and the
// referral (null by default: no referral fee; jup.ag's `referrer` and
// `feeBps` when the deployment sets one, and then every link says what the
// site earns: threat model TM-54). The link is built here from checked
// parts only: the base is fixed, the mint must be an address, and the
// referral account must be one too. Never wording that recommends trading:
// the link only opens Jupiter's page. No React here, so `npm test` runs it.
import { isAddress } from '../links.ts'

export const JUPITER_BASE = 'https://jup.ag/swap/SOL-'

export type Swap = { on: boolean; referral: { account: string; fee_bps: number } | null }

/** What the page shows before the settings arrive: no link (so links the owner turned off never flash). */
export const SWAP_UNKNOWN: Swap = { on: false, referral: null }

/** The settings from GET /api/community/swap, checked: anything malformed shows no link. */
export function swapOf(v: unknown): Swap {
  if (!v || typeof v !== 'object') return SWAP_UNKNOWN
  const o = v as Record<string, unknown>
  if (o.format !== 'mb-swap/1' || o.on !== true) return SWAP_UNKNOWN
  const r = o.referral as Record<string, unknown> | null | undefined
  if (r == null) return { on: true, referral: null }
  const fee = r.fee_bps
  if (!isAddress(r.account) || typeof fee !== 'number' || !Number.isInteger(fee) || fee < 0 || fee > 255) return SWAP_UNKNOWN
  return { on: true, referral: { account: r.account, fee_bps: fee } }
}

/** The link for a coin, or null (links off, or not a mint address). */
export function jupiterUrl(mint: unknown, s: Swap): string | null {
  if (!s.on || !isAddress(mint)) return null
  const base = `${JUPITER_BASE}${encodeURIComponent(mint)}`
  if (!s.referral) return base
  return `${base}?referrer=${encodeURIComponent(s.referral.account)}&feeBps=${s.referral.fee_bps}`
}

/** What the link says, and its tooltip. */
export const JUPITER_LABEL = 'Open on Jupiter'
export const JUPITER_TITLE = 'Opens this coin on Jupiter’s swap page. A link only: the brain trades on paper, and none of this is advice.'

/** "0.5%" for 50 basis points. */
const pctOf = (bps: number) => `${Number((bps / 100).toFixed(2))}%`

/** What the site earns through the link, when the deployment set a referral (TM-54). */
export function earnsWords(s: Swap): string | null {
  return s.referral ? `The site earns ${pctOf(s.referral.fee_bps)} on swaps through this link.` : null
}

/** The link's words: with a referral, what the site earns, in the words themselves (not only the tooltip). */
export function jupiterLabel(s: Swap): string {
  return s.referral ? `${JUPITER_LABEL} (the site earns ${pctOf(s.referral.fee_bps)})` : JUPITER_LABEL
}

/** The link's tooltip: never "a link only" when the site earns from it. */
export function jupiterTitle(s: Swap): string {
  const e = earnsWords(s)
  return e ? `Opens this coin on Jupiter’s swap page. ${e} The brain trades on paper, and none of this is advice.` : JUPITER_TITLE
}

let loading: Promise<Swap> | null = null

/** The settings, read once a page load (a failed read shows no links). */
export function loadSwap(fetcher: typeof fetch = fetch): Promise<Swap> {
  loading ??= fetcher('/api/community/swap')
    .then((r) => (r.ok ? r.json() : null))
    .then(swapOf)
    .catch(() => SWAP_UNKNOWN)
  return loading
}

/** Tests: forget the settings read. */
export function forgetSwap() {
  loading = null
}

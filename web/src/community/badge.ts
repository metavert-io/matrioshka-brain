// The Founder Badge: a Token-2022 badge that can't be transferred, claimed
// for a fixed number of MATRIOSHKA sent to the site's treasury
// (GET /api/community/badge, POST /badge/claim, POST /badge/sent).
//
// A claim is one transaction the brain builds and signs as the badge's mint
// authority; the holder's wallet signs it too and sends it. Before the
// wallet sees it, checkClaimTx makes sure it does exactly that and nothing
// else: the price, from this wallet's own token account to the treasury's,
// the wallet's badge account opened, one badge minted into it (compute-
// budget instructions allowed), the wallet paying the fee. When the badge
// account exists already (anyone can open anyone's), the claim first closes
// it, which the chain refuses unless it is empty, its rent back to the wallet.
import { VersionedTransaction } from '@solana/web3.js'
import { ATA_PROGRAM, TOKEN_2022, ataAddress } from './chain.ts'
import { TOKEN, tokensFull, type Me } from './community.ts'
import { SITE } from './site.ts'

export type Founder = { n: number; wallet: string; at: string; signature: string }
export type BadgeOn = {
  enabled: true
  name: string
  symbol: string
  mint: string
  /** Whole tokens. */
  price: number
  /** null while MATRIOSHKA's mint can't be read. */
  price_raw: string | null
  decimals: number | null
  treasury: string
  image: string
  count: number
  /** How many badges there will ever be. */
  supply: number
  /** Recorded so far (the founders). */
  claimed: number
  /** Claims signed for other wallets that may still land (they hold their places for 5 minutes). */
  held: number
  /** supply − claimed − held. */
  left: number
  founders: Founder[]
}
export type BadgeInfo = BadgeOn | { enabled: false }
export type Claim = { tx: string; last_valid_block_height: number; summary: string }
export type Sent = { state: 'recorded'; n: number } | { state: 'pending' } | { state: 'failed' }

/** The badge on the page: 440 px (twice its largest size there), 34 KB; the
 * token's metadata keeps the 1024 px PNG (/badges/founder.png). */
export const BADGE_IMAGE = !SITE.badge || SITE.badge.image === '/badges/founder.png' ? '/badges/founder-440.webp' : SITE.badge.image
const COMPUTE_BUDGET = 'ComputeBudget111111111111111111111111111111'

/** The wallet's founder entry, if it has claimed. */
export const myFounder = (b: BadgeOn, wallet: string | null | undefined) => (wallet ? (b.founders.find((f) => f.wallet === wallet) ?? null) : null)

export type ClaimGate = { ok: true } | { ok: false; reason: string; kind: 'soldout' | 'signin' | 'short' | 'unknown' }

/** All the badges are claimed. */
export const soldOut = (b: BadgeOn) => b.claimed >= b.supply

/** Every place is taken but some only by claims that may not be sent: the
 * brain decides (a wallet's own unsent claim doesn't stand in its way). */
export const allHeld = (b: BadgeOn) => !soldOut(b) && b.left <= 0

/** "100 in all · 37 left", or "All 100 claimed". */
export function supplyWords(b: BadgeOn): string {
  if (soldOut(b)) return `All ${tokensFull(b.supply)} claimed`
  return `${tokensFull(b.supply)} in all · ${tokensFull(Math.max(0, b.supply - b.claimed))} left`
}

/** Whether this holder can claim now, and if not, why in plain words. */
export function claimGate(b: BadgeOn, me: Me | null | undefined): ClaimGate {
  if (soldOut(b)) return { ok: false, kind: 'soldout', reason: `All ${tokensFull(b.supply)} Founder Badges have been claimed.` }
  if (!me) return { ok: false, kind: 'signin', reason: 'Sign in with your wallet to claim.' }
  if (b.price_raw == null || b.decimals == null) return { ok: false, kind: 'unknown', reason: 'The badge can’t be claimed just now; try again in a minute.' }
  if (me.holding == null) return { ok: false, kind: 'unknown', reason: 'Your balance can’t be read just now; try again in a minute.' }
  if (me.holding < b.price)
    return { ok: false, kind: 'short', reason: `The badge takes ${tokensFull(b.price)} ${TOKEN} from your wallet (staked tokens don’t count); your wallet holds ${tokensFull(me.holding)}.` }
  return { ok: true }
}

/** What claiming does, step by step, for the confirm box. */
export function claimSteps(b: BadgeOn): string[] {
  return [
    `You send ${tokensFull(b.price)} ${TOKEN} from your wallet to the site’s treasury.`,
    `In the same transaction you receive one Founder Badge, one of ${tokensFull(b.supply)} that will ever exist. Either both happen or neither does.`,
    'You pay the network fee and about 0.002 SOL to open the badge’s account in your wallet.',
    'The badge can’t be transferred or sold, and it gives no votes, rewards or rights. There are no refunds.',
  ]
}

const u64 = (d: Uint8Array, o: number) => new DataView(d.buffer, d.byteOffset, d.byteLength).getBigUint64(o, true)

/** null when the transaction is exactly a claim for this wallet, else what's wrong. */
export function checkClaimTx(bytes: Uint8Array, want: { wallet: string; mint: string; badgeMint: string; treasury: string; priceRaw: string | null; decimals: number | null }): string | null {
  if (want.priceRaw == null || want.decimals == null) return 'The badge’s price can’t be read just now.'
  let tx: VersionedTransaction
  try {
    tx = VersionedTransaction.deserialize(bytes)
  } catch {
    return 'The claim isn’t a transaction this page can read.'
  }
  const m = tx.message
  const keys = m.staticAccountKeys.map((k) => k.toBase58())
  if (m.addressTableLookups.length) return 'The claim uses lookup tables, which a claim never needs.'
  if (keys[0] !== want.wallet) return 'The claim isn’t paid for by your wallet.'
  const mine = ataAddress(want.wallet, want.mint)
  const theirs = ataAddress(want.treasury, want.mint)
  const badgeAcct = ataAddress(want.wallet, want.badgeMint)
  let transfers = 0
  let closes = 0
  let opens = 0
  let mints = 0
  for (const ix of m.compiledInstructions) {
    const program = keys[ix.programIdIndex]
    const acc = ix.accountKeyIndexes.map((i) => keys[i])
    const d = ix.data
    if (program === COMPUTE_BUDGET) continue
    if (program === TOKEN_2022 && d[0] === 12 && d.length === 10) {
      // TransferChecked: source, mint, destination, owner; amount, decimals.
      if (acc[0] !== mine || acc[1] !== want.mint || acc[2] !== theirs || acc[3] !== want.wallet) return 'The claim’s payment doesn’t go from your account to the treasury’s.'
      if (u64(d, 1).toString() !== want.priceRaw || d[9] !== want.decimals) return 'The claim’s payment isn’t the badge’s price.'
      transfers++
    } else if (program === TOKEN_2022 && d.length === 1 && d[0] === 9) {
      // CloseAccount: account, destination, owner. Only the empty badge account, before it is opened again.
      if (acc[0] !== badgeAcct || acc[1] !== want.wallet || acc[2] !== want.wallet || opens) return 'The claim closes an account that isn’t your empty badge account.'
      closes++
    } else if (program === ATA_PROGRAM && (d.length === 0 || (d.length === 1 && d[0] === 0))) {
      // Create: payer, account, owner, mint, system, token program.
      if (acc[0] !== want.wallet || acc[1] !== badgeAcct || acc[2] !== want.wallet || acc[3] !== want.badgeMint || acc[5] !== TOKEN_2022) return 'The claim opens an account that isn’t your badge account.'
      opens++
    } else if (program === TOKEN_2022 && d[0] === 14 && d.length === 10) {
      // MintToChecked: mint, account, authority; amount, decimals.
      if (acc[0] !== want.badgeMint || acc[1] !== badgeAcct) return 'The claim mints something other than your badge.'
      if (u64(d, 1) !== 1n || d[9] !== 0) return 'The claim mints more than one badge.'
      mints++
    } else {
      return 'The claim does something a claim shouldn’t.'
    }
  }
  if (transfers !== 1 || opens !== 1 || mints !== 1 || closes > 1) return 'The claim is missing a step.'
  // The brain has signed as the mint authority; only the wallet's own signature is missing.
  const signed = tx.signatures.filter((s) => s.some((x) => x !== 0)).length
  if (signed !== tx.signatures.length - 1 || tx.signatures[0].some((x) => x !== 0)) return 'The claim isn’t signed as it should be.'
  return null
}

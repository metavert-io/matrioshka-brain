// Fixtures for the Stakers and Founder Badge tabs (unit tests and Playwright):
// a stakers read as GET /api/community/stakers gives it, the badge's info,
// and real claim transactions built the way the brain builds them, signed by
// a test-only badge key (seed of 32 nines; it controls nothing anywhere).
import { ComputeBudgetProgram, Keypair, PublicKey, SystemProgram, TransactionInstruction, TransactionMessage, VersionedTransaction } from '@solana/web3.js'
import { Buffer } from 'buffer'
import { ATA_PROGRAM, TOKEN_2022, ataAddress } from './chain.ts'
import type { BadgeInfo, BadgeOn, Founder } from './badge.ts'
import { MINT, POOL7, POOL30, POOL90, TREASURY } from './fixtures.ts'
import type { StakerRow, Stakers } from './stakers.ts'

export const BADGE_KEY = Keypair.fromSeed(new Uint8Array(32).fill(9))
export const BADGE_MINT = Keypair.fromSeed(new Uint8Array(32).fill(8)).publicKey.toBase58()
export const PRICE = 100_000
export const PRICE_RAW = '100000000000'
const BLOCKHASH = 'EkSnNWid2cvwEVnVx9aBqawnmiCNiDgp3gUdkDPTKN1N'

/** Other stakers, by rank: keys from fixed seeds, nobody's wallets. */
export const OTHERS = [11, 12, 13, 14, 15, 16].map((n) => Keypair.fromSeed(new Uint8Array(32).fill(n)).publicKey.toBase58())

const row = (wallet: string, pools: { days: number; staked: number; unstaking?: number }[], weight: number, share: number, extra: Partial<StakerRow> = {}): StakerRow => ({
  wallet,
  pools: pools.map((p) => ({ days: p.days, staked: p.staked, unstaking: p.unstaking ?? 0 })),
  staked: pools.reduce((a, p) => a + p.staked, 0),
  unstaking: pools.reduce((a, p) => a + (p.unstaking ?? 0), 0),
  next_unlock: null,
  weight,
  share,
  excluded: null,
  round_weight: weight,
  can_vote: weight >= 100_000,
  ...extra,
})

/** Seven wallets staking: `me` third, the treasury (no weight) last, one unstaking. */
export function stakers(now: number, me: string, round = true): Stakers {
  const total = 2_000_000 + 900_000 + 450_000 + 300_000 + 150_000 + 40_000
  const s = (w: number) => w / total
  const wallets: StakerRow[] = [
    row(OTHERS[0], [{ days: 90, staked: 1_000_000 }], 2_000_000, s(2_000_000)),
    row(OTHERS[1], [{ days: 30, staked: 600_000 }], 900_000, s(900_000)),
    row(me, [{ days: 7, staked: 150_000 }, { days: 30, staked: 200_000 }], 450_000, s(450_000)),
    row(OTHERS[2], [{ days: 7, staked: 300_000, unstaking: 50_000 }], 300_000, s(300_000)),
    row(OTHERS[3], [{ days: 90, staked: 75_000 }], 150_000, s(150_000), { round_weight: null, can_vote: false }),
    row(OTHERS[4], [{ days: 7, staked: 40_000 }], 40_000, s(40_000)),
    row(TREASURY, [{ days: 7, staked: 500 }], 0, 0, { excluded: 'treasury', round_weight: null, can_vote: false }),
  ]
  if (!round) for (const w of wallets) Object.assign(w, { round_weight: null, can_vote: null })
  return {
    format: 'mb-community-stakers/1',
    at: new Date(now - 30_000).toISOString(),
    slot: 389_300_000,
    stale: false,
    pools: [
      { days: 7, address: POOL7, weight: 1, staked: 490_500, unstaking: 50_000, stakers: 4 },
      { days: 30, address: POOL30, weight: 1.5, staked: 800_000, unstaking: 0, stakers: 2 },
      { days: 90, address: POOL90, weight: 2, staked: 1_075_000, unstaking: 0, stakers: 2 },
    ],
    totals: { stakers: 7, counted: 6, staked: 2_365_500, unstaking: 50_000, weight: total },
    concentration: { top: 5, share: (total - 40_000) / total },
    round: round ? { id: 4, snapshot_at: new Date(now - 3_600_000).toISOString(), min_stake: 100_000 } : null,
    wallets,
  }
}

export function stakersEmpty(now: number): Stakers {
  return {
    format: 'mb-community-stakers/1',
    at: new Date(now).toISOString(),
    slot: 389_300_000,
    stale: false,
    pools: [
      { days: 7, address: POOL7, weight: 1, staked: 0, unstaking: 0, stakers: 0 },
      { days: 30, address: POOL30, weight: 1.5, staked: 0, unstaking: 0, stakers: 0 },
      { days: 90, address: POOL90, weight: 2, staked: 0, unstaking: 0, stakers: 0 },
    ],
    totals: { stakers: 0, counted: 0, staked: 0, unstaking: 0, weight: 0 },
    concentration: { top: 0, share: 0 },
    round: null,
    wallets: [],
  }
}

/** Many small stakers, to show the first 50 and "Show all". */
export function stakersMany(now: number, n: number): Stakers {
  const base = stakersEmpty(now)
  const wallets = Array.from({ length: n }, (_, i) => {
    const kp = Keypair.fromSeed(new Uint8Array(32).fill(i + 20)).publicKey.toBase58()
    return row(kp, [{ days: 7, staked: 200_000 - i * 1000 }], 200_000 - i * 1000, 1 / n)
  })
  const total = wallets.reduce((a, w) => a + w.weight, 0)
  return { ...base, wallets, totals: { stakers: n, counted: n, staked: total, unstaking: 0, weight: total }, concentration: { top: 5, share: 0.1 } }
}

export function founders(now: number, wallets: string[]): Founder[] {
  return wallets.map((wallet, i) => ({ n: i + 1, wallet, at: new Date(now - (wallets.length - i) * 3_600_000).toISOString(), signature: `${'5'.repeat(20)}${i}${'K'.repeat(66)}` }))
}

export function badge(now: number, founderWallets: string[] = OTHERS.slice(0, 2), o: { supply?: number; held?: number } = {}): BadgeOn {
  const f = founders(now, founderWallets)
  const supply = o.supply ?? 100
  const held = o.held ?? 0
  return {
    enabled: true,
    name: 'Matrioshka Founder Badge',
    symbol: 'FOUNDER',
    mint: BADGE_MINT,
    price: PRICE,
    price_raw: PRICE_RAW,
    decimals: 6,
    treasury: TREASURY,
    image: '/badges/founder.png',
    count: f.length,
    supply,
    claimed: f.length,
    held,
    left: Math.max(0, supply - f.length - held),
    founders: f,
  }
}

export const badgeOff: BadgeInfo = { enabled: false }

type ClaimOpts = {
  amountRaw?: bigint
  to?: string
  badges?: bigint
  idempotent?: boolean
  skipOpen?: boolean
  /** Close the badge account first (it exists already), as the brain does; `closeWhat` closes another account instead. */
  closeFirst?: boolean
  closeWhat?: string
  closeTo?: string
  extra?: TransactionInstruction
  computeBudget?: boolean
  payer?: string
  signedByBadge?: boolean
  signedByWallet?: Keypair
}

const u64le = (n: bigint) => {
  const b = new Uint8Array(8)
  new DataView(b.buffer).setBigUint64(0, n, true)
  return b
}

/** A claim as the brain builds it (price → treasury, badge account opened,
 * one badge minted), co-signed by the badge key; options break one part. */
export function claimTx(wallet: string, o: ClaimOpts = {}): Uint8Array {
  const w = new PublicKey(wallet)
  const badgeMint = new PublicKey(BADGE_MINT)
  const token = new PublicKey(TOKEN_2022)
  const ixs: TransactionInstruction[] = []
  if (o.computeBudget) ixs.push(ComputeBudgetProgram.setComputeUnitLimit({ units: 120_000 }))
  ixs.push(
    new TransactionInstruction({
      programId: token,
      keys: [
        { pubkey: new PublicKey(ataAddress(wallet, MINT)), isSigner: false, isWritable: true },
        { pubkey: new PublicKey(MINT), isSigner: false, isWritable: false },
        { pubkey: new PublicKey(ataAddress(o.to ?? TREASURY, MINT)), isSigner: false, isWritable: true },
        { pubkey: w, isSigner: true, isWritable: false },
      ],
      data: Buffer.from([12, ...u64le(o.amountRaw ?? BigInt(PRICE_RAW)), 6]),
    }),
  )
  const badgeAcct = new PublicKey(ataAddress(wallet, BADGE_MINT))
  if (o.closeFirst)
    ixs.push(
      new TransactionInstruction({
        programId: token,
        keys: [
          { pubkey: o.closeWhat ? new PublicKey(o.closeWhat) : badgeAcct, isSigner: false, isWritable: true },
          { pubkey: o.closeTo ? new PublicKey(o.closeTo) : w, isSigner: false, isWritable: true },
          { pubkey: w, isSigner: true, isWritable: false },
        ],
        data: Buffer.from([9]),
      }),
    )
  if (!o.skipOpen)
    ixs.push(
      new TransactionInstruction({
        programId: new PublicKey(ATA_PROGRAM),
        keys: [
          { pubkey: o.payer ? new PublicKey(o.payer) : w, isSigner: true, isWritable: true },
          { pubkey: badgeAcct, isSigner: false, isWritable: true },
          { pubkey: w, isSigner: false, isWritable: false },
          { pubkey: badgeMint, isSigner: false, isWritable: false },
          { pubkey: SystemProgram.programId, isSigner: false, isWritable: false },
          { pubkey: token, isSigner: false, isWritable: false },
        ],
        data: Buffer.from(o.idempotent ? [1] : []),
      }),
    )
  ixs.push(
    new TransactionInstruction({
      programId: token,
      keys: [
        { pubkey: badgeMint, isSigner: false, isWritable: true },
        { pubkey: badgeAcct, isSigner: false, isWritable: true },
        { pubkey: BADGE_KEY.publicKey, isSigner: true, isWritable: false },
      ],
      data: Buffer.from([14, ...u64le(o.badges ?? 1n), 0]),
    }),
  )
  if (o.extra) ixs.push(o.extra)
  const msg = new TransactionMessage({ payerKey: o.payer ? new PublicKey(o.payer) : w, recentBlockhash: BLOCKHASH, instructions: ixs }).compileToV0Message()
  const tx = new VersionedTransaction(msg)
  const signers = [...(o.signedByBadge === false ? [] : [BADGE_KEY]), ...(o.signedByWallet ? [o.signedByWallet] : [])]
  if (signers.length) tx.sign(signers)
  return tx.serialize()
}

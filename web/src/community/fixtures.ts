// Fixtures for the Community view: the API's answers in each state, and the
// Solana accounts (encoded byte for byte, as Streamflow's program writes
// them) that the end-to-end checks serve from a mocked RPC. Times are
// relative to `now` (ms) so countdowns read naturally.
import { PublicKey } from '@solana/web3.js'
import { ENTRY_DISCRIMINATOR, ENTRY_SIZE, POOL_DISCRIMINATOR, POOL_SIZE, STAKE_PROGRAM, TOKEN_2022, ataAddress, stakeEntryAddress } from './chain.ts'
import { fallbackRules, type Candidate, type CommunityOff, type CommunityOn, type Me, type Nonce, type Round, type Settings, type VisionLink } from './community.ts'
import { TERMS_LINE } from './terms.ts'

/** The real MATRIOSHKA mint (Token-2022, 6 decimals). */
export const MINT = '9HPjA1uhgKdtGet6DRQaKX7LRNGRKpTEH7M9bcNEpump'
export const POOL7 = '2RJD1KnDRGEkvuFfAGrJ7PD28LRE9LRDjZznDywagzmr'
export const POOL30 = '2VDW9dFE1ZXz4zWAbaBDQFynNVdRpQ73HyfSHMzBSL6Z'
export const POOL90 = '2Z8oHviEbrqDD5kg2sW8h8kYceqdVTnrrPL6Lk2nBfRG'
export const TREASURY = '3EKkiwNLWqoUbzFkPrmKbtUB4EweE6f4STzevYUmezeL'
const CREATOR = '2d46SEBFCA8SMB1BUAq3z1XJrp3qAXUgQnzkQ85Nvzjy'
const STAKE_MINTS: Record<number, string> = { 7: '2gyPaXeFnTRfVGFguU9yGtJ56yG2qbAVyCfQTW7ygL4g', 30: '2ktgiq7GNkitdMWCLmUtZm4qM8UEWerKXcL4WtAaRfPP', 90: '2poys8aGy427mSkhn4oordqbbHgSBiY961ziaGDBAzi6' }
const VAULTS: Record<number, string> = { 7: '2tjH1S3HZMKLuY1DDN8j9WcMqStdrnDxeRfNdeFmvL2o', 30: '36VASLSKLFD2KokjXG7V28veZvXEsyHRKefLonPaAKzv', 90: '3AQTaduKvYWFTu1ExZSQK1hQp5jSZ2yEt4KzsASAufKd' }
export const POOLS = [
  { days: 7, address: POOL7 },
  { days: 30, address: POOL30 },
  { days: 90, address: POOL90 },
]
export const DOMAIN = 'pump-matrioshka.metavert.io'
/** The rule the brain adds about its treasury. */
export const TREASURY_RULE = "The site's treasury wallet never votes, and its stakes never count."

export const settings: Settings = {
  round_hours: 6,
  min_stake: 100_000,
  tier_weights: { '7': 1, '30': 1.5, '90': 2 },
  quorum_share: 0.05,
  question_max_chars: 280,
  questions_per_round: 1,
  min_hold_to_watch: 100_000,
}

const iso = (ms: number) => new Date(ms).toISOString()
const HOUR = 3_600_000
const DAY = 24 * HOUR

/** The current round opened 2 h 47 min ago and closes in 3 h 12 min 45 s. */
export function roundTimes(now: number) {
  const closes = now + 3 * HOUR + 12 * 60_000 + 45_000
  return { opens: closes - 6 * HOUR, closes }
}

export const candidates: Candidate[] = [
  {
    id: 1,
    kind: 'agenda',
    title: 'Is buy flow on BONK / SOL turning before its price does?',
    detail: 'Net buyers rose 38% in the last hour while the price held flat. The brain wants to know whether flow leads price in this pool.',
    subject: 'BonkPoo1111111111111111111111111111111111111',
    submitted_by: null,
    votes: { weight: 2_150_000, voters: 9 },
  },
  {
    id: 2,
    kind: 'question',
    title: 'Do tokens that reach PumpSwap with more than 500 holders keep their price better through the first day?',
    detail: null,
    subject: null,
    submitted_by: '7xKp…3fQa',
    votes: { weight: 1_320_000, voters: 11 },
  },
  {
    id: 3,
    kind: 'agenda',
    title: 'Why did WIF / SOL lose half its pool depth overnight?',
    detail: 'Reserves fell from $4.1M to $2.0M between 02:00 and 06:00 UTC with no matching price move.',
    subject: 'WifPoo11111111111111111111111111111111111111',
    submitted_by: null,
    votes: { weight: 640_000, voters: 4 },
  },
  {
    id: 4,
    kind: 'question',
    title: 'How often do the large sells on JUP / SOL come from the same few wallets?',
    detail: null,
    subject: null,
    submitted_by: 'Bq9d…L2mc',
    votes: { weight: 310_000, voters: 2 },
  },
  {
    id: 5,
    kind: 'agenda',
    title: 'Is the POPCAT / SOL spread wider around the US market open?',
    detail: 'Quoted depth within 1% drops by a third from 13:30 to 14:30 UTC on most weekdays this month.',
    subject: 'PopPoo11111111111111111111111111111111111111',
    submitted_by: null,
    votes: { weight: 0, voters: 0 },
  },
]

export function community(now: number): CommunityOn {
  const { opens, closes } = roundTimes(now)
  const cast = candidates.reduce((a, c) => a + c.votes.weight, 0)
  return {
    format: 'mb-community/1',
    enabled: true,
    network: 'mainnet',
    mint: MINT,
    program: STAKE_PROGRAM,
    token_program: TOKEN_2022,
    treasury: { address: TREASURY, holding: 20_000_000 },
    // The brain names the reason by a code: treasury, or operator (MB_COMMUNITY_EXCLUDE).
    excluded: [{ wallet: TREASURY, reason: 'treasury' }],
    pools: [
      { days: 7, address: POOL7, weight: 1, total_staked: 5_200_000 },
      { days: 30, address: POOL30, weight: 1.5, total_staked: 4_900_000 },
      { days: 90, address: POOL90, weight: 2, total_staked: 5_100_000 },
    ],
    round: { id: 412, opens_at: iso(opens), closes_at: iso(closes), snapshot: { slot: 389_214_567, at: iso(opens + 4_000), total_weight: 18_420_000, stakers: 64 } },
    candidates,
    quorum: { share: 0.05, needed: 921_000, current: cast, met: cast >= 921_000 },
    settings,
    rules: [...fallbackRules(settings), TREASURY_RULE],
    notice: 'Weights come from stakes in Streamflow pools on Solana mainnet. Read the rules and disclosures on the About tab before you stake.',
  }
}

/** The real contract address on mainnet, exactly as the landing must show it
 * (the pump.fun mint; `community()` serves it). */
export const MAINNET_CA = '9HPjA1uhgKdtGet6DRQaKX7LRNGRKpTEH7M9bcNEpump'

/** A devnet brain counting its own test mint (the e2e run's): the landing shows that one, not the mainnet CA. */
export const DEVNET_MINT = '5UxsNCSeu45kNwcCVM7yvmqMRpLU5Kt4vsNpPgLq5fCa'
export function communityDevnet(now: number): CommunityOn {
  return { ...community(now), network: 'devnet', mint: DEVNET_MINT }
}

/** A round that has just opened on a brain with nothing on its agenda yet. */
export function communityEmpty(now: number): CommunityOn {
  const c = community(now)
  const r = c.round!
  return {
    ...c,
    pools: c.pools.map((p) => ({ ...p, total_staked: 0 })),
    round: { ...r, snapshot: { ...r.snapshot!, total_weight: 0, stakers: 0 } },
    candidates: [],
    quorum: { share: 0.05, needed: 0, current: 0, met: false },
  }
}

export const communityOff: CommunityOff = { format: 'mb-community/1', enabled: false }

/** A setting changed by the owner, applying from the next round (the brain
 * names it in full). */
export function communityPending(now: number): CommunityOn {
  const c = community(now)
  return { ...c, settings: { ...c.settings, changes: [{ key: 'community.quorum_share', value: 0.08, from_round: 413 }] } }
}

/** No round open: the brain has just started (the first snapshot comes
 * within a minute), as GET /api/community answers then. */
export function communityNoRound(now: number): CommunityOn {
  const c = community(now)
  return { ...c, round: null, candidates: [], quorum: { share: 0.05, needed: null, current: 0, met: false }, next_round_at: null, problem: null }
}

/** No round open because the snapshot keeps failing. */
export function communitySnapshotFailing(now: number): CommunityOn {
  return {
    ...communityNoRound(now),
    problem: "The brain couldn't read the stakes from Solana, so the next round hasn't opened yet. It tries again every minute.",
    problem_detail: 'getProgramAccounts: HTTP 429 (after 6 attempts)',
  }
}

// ---- the holder ----

/** Staked in all three pools: 250,000 (30 days) and 500,000 (90 days)
 * voting, 100,000 in a 7-day countdown, 50,000 unlocked. */
export function meStaked(wallet: string, now: number): Me {
  return {
    wallet,
    holding: 420_000,
    stakes: [
      { pool_days: 30, amount: 250_000, unstaking: false, unlock_at: null, counts_this_round: true, counts_next_round: true },
      { pool_days: 90, amount: 500_000, unstaking: false, unlock_at: null, counts_this_round: true, counts_next_round: true },
      { pool_days: 7, amount: 100_000, unstaking: true, unlock_at: iso(now + 4 * DAY), counts_this_round: false, counts_next_round: false },
      { pool_days: 7, amount: 50_000, unstaking: true, unlock_at: iso(now - DAY), counts_this_round: false, counts_next_round: false },
    ],
    weight_this_round: 1_375_000,
    weight_next_round: 1_375_000,
    can_vote: true,
    can_submit: true,
    can_watch: true,
    vote: null,
    question: null,
  }
}

/** Staked after this round opened: votes from the next round. */
export function meCantVote(wallet: string): Me {
  return {
    wallet,
    holding: 60_000,
    stakes: [{ pool_days: 7, amount: 150_000, unstaking: false, unlock_at: null, counts_this_round: false, counts_next_round: true }],
    weight_this_round: 0,
    weight_next_round: 150_000,
    can_vote: false,
    can_submit: false,
    can_watch: true,
    vote: null,
    question: null,
  }
}

/** The treasury's own wallet, signed in: it holds and stakes, but never votes. */
export function meTreasury(now: number): Me {
  const m = meStaked(TREASURY, now)
  return {
    ...m,
    holding: 20_000_000,
    stakes: m.stakes.map((s) => ({ ...s, counts_this_round: false, counts_next_round: false })),
    weight_this_round: 0,
    weight_next_round: 0,
    can_vote: false,
    can_submit: false,
  }
}

/** Holds a little, stakes nothing. */
export function meSmall(wallet: string): Me {
  return {
    wallet,
    holding: 20_000,
    stakes: [],
    weight_this_round: 0,
    weight_next_round: 0,
    can_vote: false,
    can_submit: false,
    can_watch: false,
    vote: null,
    question: null,
  }
}

/** The exact message the brain builds (the contract's form). */
export function nonce(wallet: string, now: number, domain = DOMAIN, n = 'n0nce7Qx9KpL2mZ4'): Nonce {
  const issued = iso(now)
  const expires = iso(now + 10 * 60_000)
  return {
    nonce: n,
    expires_at: expires,
    message: `${domain} wants you to sign in with your Solana account:\n${wallet}\n\nSign in to vote on Matrioshka's research agenda. This is not a transaction and costs nothing. ${TERMS_LINE}\n\nURI: https://${domain}\nNonce: ${n}\nIssued At: ${issued}\nExpiration Time: ${expires}`,
  }
}

export function visionLink(now: number): VisionLink {
  return { url: '/api/community/vision/file?t=fixture-token', expires_at: iso(now + 15 * 60_000) }
}

/** The brain's answer with several films (the first also at the top level). */
export function visionFilms(now: number, launchAvailable = true): VisionLink {
  const t = 'fixture-token'
  return {
    url: `/api/community/vision/file?t=${t}`,
    expires_at: iso(now + 15 * 60_000),
    available: true,
    films: [
      { id: 'launch', title: 'Matrioshka-brain: the launch film', note: 'How the two-speed brain for Solana\'s long tail began.', url: `/api/community/vision/file?film=launch&t=${t}`, available: launchAvailable, poster: launchAvailable ? `/api/community/vision/file?film=launch&kind=poster&t=${t}` : null },
      { id: 'foresight', title: 'What if the brain could predict the future?', note: 'Matrioshka-brain × Predicant. A holder preview: please don\'t share it yet.', url: `/api/community/vision/file?film=foresight&t=${t}`, available: true, poster: `/api/community/vision/file?film=foresight&kind=poster&t=${t}` },
    ],
  }
}

// ---- past rounds ----

const MEMO_410 = `SOL / USDC depth within 1% of the price fell by a median of 22% in the 20 minutes before each of the 14 liquidation cascades over $5M this month, against 3% in matched quiet windows.

The thinning starts on the ask side first. It is a pattern in recorded pool reserves, not a forecast, and the sample is one month of one pool.`

/** The brain stores a memo as sections of statements (each number cited). */
const MEMO_410_BODY = {
  sections: MEMO_410.split(/\n\s*\n/).map((p, i) => ({ heading: i === 0 ? 'What the reserves show' : 'Limits', statements: [{ text: p, cites: [] }] })),
  links: [],
}

const MEMO_409 = `Of 212 pools that reached PumpSwap in the past week, 61 kept more than half their opening liquidity after seven days. Pools whose top ten holders owned under 30% of supply kept it more than twice as often.

The brain measured this on paper from recorded reserves and holder lists; it made no trades.`

export function rounds(now: number): Round[] {
  const { opens } = roundTimes(now)
  const r = (k: number) => ({ opens_at: iso(opens - k * 6 * HOUR), closes_at: iso(opens - (k - 1) * 6 * HOUR) })
  return [
    {
      id: 411,
      ...r(1),
      state: 'researching',
      winner: { id: 31, candidate_id: 31, kind: 'question', title: 'Which new PumpSwap pools keep more than half their liquidity after a week?', detail: null, submitted_by: '9fRt…2mQx', weight: 1_910_000 },
      weights: [
        { candidate_id: 31, title: 'Which new PumpSwap pools keep more than half their liquidity after a week?', kind: 'question', weight: 1_910_000, voters: 14 },
        { candidate_id: 32, title: 'Is MEW / SOL volume mostly one market maker?', kind: 'agenda', weight: 720_000, voters: 5 },
      ],
      quorum: { share: 0.05, needed: 905_000, current: 2_630_000, met: true },
      research: { state: 'running', conversation_id: 88, memos: [], detail: null },
    },
    {
      id: 410,
      ...r(2),
      state: 'done',
      winner: { id: 27, candidate_id: 27, kind: 'agenda', title: 'Does SOL / USDC depth thin out before large liquidations?', weight: 2_480_000 },
      weights: [
        { candidate_id: 27, title: 'Does SOL / USDC depth thin out before large liquidations?', kind: 'agenda', weight: 2_480_000, voters: 17 },
        { candidate_id: 28, title: 'How fast do copy-traders follow the top PumpSwap wallets?', kind: 'question', weight: 1_150_000, voters: 8 },
        { candidate_id: 29, title: 'Is RAY / SOL fee income rising with volume?', kind: 'agenda', weight: 300_000, voters: 3 },
      ],
      quorum: { share: 0.05, needed: 890_000, current: 3_930_000, met: true },
      research: { state: 'done', conversation_id: 81, memos: [{ id: 52, title: 'SOL / USDC depth thins about 20 minutes before large liquidations', grounded: true, body: MEMO_410_BODY }], detail: null },
    },
    {
      id: 409,
      ...r(3),
      state: 'no_quorum',
      // Below quorum nothing wins; the research is the brain's own top item.
      winner: null,
      weights: [{ candidate_id: 25, title: 'Are weekend volumes on BONK / SOL thinner?', kind: 'question', weight: 410_000, voters: 3 }],
      quorum: { share: 0.05, needed: 880_000, current: 410_000, met: false },
      research: {
        state: 'done',
        kind: 'brain_top',
        item: { id: 24, kind: 'candidate', subject: 'market', title: 'How much opening liquidity do new PumpSwap pools keep after a week?', detail: 'passed screening' },
        conversation_id: 77,
        memos: [{ id: 49, title: 'Most new PumpSwap pools lose over half their liquidity within a week', grounded: true, body: MEMO_409 }],
        detail: null,
      },
    },
    {
      id: 408,
      ...r(4),
      state: 'deferred',
      winner: { id: 21, candidate_id: 21, kind: 'question', title: 'Do JTO / SOL whales sell into strength?', weight: 1_020_000 },
      weights: [{ candidate_id: 21, title: 'Do JTO / SOL whales sell into strength?', kind: 'question', weight: 1_020_000, voters: 6 }],
      quorum: { share: 0.05, needed: 870_000, current: 1_020_000, met: true },
      research: { state: 'deferred', conversation_id: null, memos: [], detail: 'Waiting for the daily research budget to reset at 00:00 UTC; the brain retries for 24 hours.' },
    },
  ]
}

// ---- Solana accounts, as Streamflow's program lays them out ----

const put = (b: Uint8Array, at: number, k: string) => b.set(new PublicKey(k).toBytes(), at)

export function encodePool(p: { mint: string; days: number; totalStakeRaw: bigint; minDuration?: number; stakeMint: string; vault: string }): Uint8Array {
  const b = new Uint8Array(POOL_SIZE)
  const v = new DataView(b.buffer)
  b.set(POOL_DISCRIMINATOR, 0)
  b[8] = 254 // bump
  b[9] = p.days === 7 ? 0 : p.days === 30 ? 1 : 2 // nonce
  put(b, 10, p.mint)
  put(b, 42, CREATOR)
  put(b, 74, CREATOR)
  v.setBigUint64(106, 1_000_000_000n, true) // min_weight
  v.setBigUint64(114, 1_000_000_000n, true) // max_weight: 1x
  v.setBigUint64(122, BigInt(p.minDuration ?? 1), true)
  v.setBigUint64(130, BigInt(p.minDuration ?? 1), true)
  b[138] = 0 // permissionless
  put(b, 139, p.vault)
  put(b, 171, p.stakeMint)
  v.setBigUint64(203, p.totalStakeRaw, true)
  b[227] = 1 // freeze_stake_mint
  v.setBigUint64(228, BigInt(p.days * 86_400), true)
  return b
}

export function encodeEntry(e: { pool: string; authority: string; nonce: number; amountRaw: bigint; createdTs: number; unstakeTs?: number; closedTs?: number }): Uint8Array {
  const b = new Uint8Array(ENTRY_SIZE)
  const v = new DataView(b.buffer)
  b.set(ENTRY_DISCRIMINATOR, 0)
  v.setUint32(8, e.nonce, true)
  put(b, 12, e.pool)
  put(b, 44, e.authority)
  put(b, 76, e.authority)
  v.setBigUint64(108, e.amountRaw, true)
  v.setBigUint64(116, 1n, true) // duration
  v.setBigUint64(140, BigInt(e.createdTs), true)
  v.setBigUint64(148, BigInt(e.closedTs ?? 0), true)
  v.setBigUint64(172, BigInt(e.unstakeTs ?? 0), true)
  return b
}

/** A Token-2022 mint: no authorities, 6 decimals, initialized. */
export function encodeMint(supplyRaw: bigint, decimals = 6): Uint8Array {
  const b = new Uint8Array(82)
  new DataView(b.buffer).setBigUint64(36, supplyRaw, true)
  b[44] = decimals
  b[45] = 1
  return b
}

export function encodeTokenAccount(mint: string, owner: string, amountRaw: bigint): Uint8Array {
  const b = new Uint8Array(165)
  put(b, 0, mint)
  put(b, 32, owner)
  new DataView(b.buffer).setBigUint64(64, amountRaw, true)
  b[108] = 1 // initialized
  return b
}

export type ChainAccount = { owner: string; data: Uint8Array }
const M = 1_000_000n

/** The chain as the signed-in holder sees it (agrees with meStaked). */
export type PoolOnChain = { days: number; address: string; mint?: string; daysOnChain?: number }

export function chain(wallet: string, now: number, pools: PoolOnChain[] = POOLS): Map<string, ChainAccount> {
  const sec = Math.floor(now / 1000)
  const m = new Map<string, ChainAccount>()
  const totals: Record<number, bigint> = { 7: 5_200_000n * M, 30: 4_900_000n * M, 90: 5_100_000n * M }
  for (const d of pools)
    m.set(d.address, { owner: STAKE_PROGRAM, data: encodePool({ mint: d.mint ?? MINT, days: d.daysOnChain ?? d.days, totalStakeRaw: totals[d.days] ?? 0n, stakeMint: STAKE_MINTS[d.days], vault: VAULTS[d.days] }) })
  m.set(MINT, { owner: TOKEN_2022, data: encodeMint(973_539_896_099_560n) })
  m.set(ataAddress(wallet, MINT), { owner: TOKEN_2022, data: encodeTokenAccount(MINT, wallet, 420_000n * M) })
  const entry = (pool: string, nonce: number, amount: bigint, createdTs: number, unstakeTs = 0) =>
    m.set(stakeEntryAddress(pool, wallet, nonce), { owner: STAKE_PROGRAM, data: encodeEntry({ pool, authority: wallet, nonce, amountRaw: amount * M, createdTs, unstakeTs }) })
  entry(POOL30, 0, 250_000n, sec - 3 * 86_400)
  entry(POOL90, 0, 500_000n, sec - 10 * 86_400)
  entry(POOL7, 0, 100_000n, sec - 20 * 86_400, sec - 3 * 86_400)
  entry(POOL7, 1, 50_000n, sec - 30 * 86_400, sec - 8 * 86_400)
  return m
}

export const toBase64 = (b: Uint8Array) => btoa(String.fromCharCode(...b))

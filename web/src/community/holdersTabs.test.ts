// node --test src/community/holdersTabs.test.ts
// The Holders tabs' addresses, the Stakers tab's shaping, and the Founder
// Badge: who can claim, what the confirm box says, and the check every claim
// transaction passes before the wallet sees it (real transactions, built the
// way the brain builds them).
import { test } from 'node:test'
import assert from 'node:assert/strict'
import { Keypair, PublicKey, SystemProgram } from '@solana/web3.js'
import { allHeld, checkClaimTx, claimGate, claimSteps, myFounder, soldOut, supplyWords } from './badge.ts'
import type { Me } from './community.ts'
import { ataAddress } from './chain.ts'
import { MINT, TREASURY, community } from './fixtures.ts'
import * as hf from './holdersFixtures.ts'
import { concentrationLine, findStakers, poolWords, roundWords, whoIs } from './stakers.ts'
import { ROADMAP_FOOT, ROADMAP_INTRO, badgeLine, roadmap } from './roadmap.ts'
import { parseTab, tabHref } from './tabs.ts'

const NOW = Date.UTC(2026, 11, 16, 14, 0, 0)
const HOLDER = Keypair.fromSeed(new Uint8Array(32).fill(5))
const WALLET = HOLDER.publicKey.toBase58()

test('tabs: each tab has its address; #/community is an alias; anything else is Vote', () => {
  assert.deepEqual(parseTab(''), { tab: 'vote', section: null })
  assert.deepEqual(parseTab('#/holders'), { tab: 'vote', section: null })
  assert.deepEqual(parseTab('#/holders/'), { tab: 'vote', section: null })
  for (const t of ['vote', 'stake', 'stakers', 'badge', 'results', 'roadmap', 'about'] as const) assert.deepEqual(parseTab(`#/holders/${t}`), { tab: t, section: null })
  assert.deepEqual(parseTab('#/community/stakers'), { tab: 'stakers', section: null })
  assert.deepEqual(parseTab('#/holders/about/disclosures'), { tab: 'about', section: 'disclosures' })
  assert.deepEqual(parseTab('#/holders/nope'), { tab: 'vote', section: null })
  // A section only inside a real tab, and only plain words.
  assert.deepEqual(parseTab('#/holders/nope/disclosures'), { tab: 'vote', section: null })
  assert.deepEqual(parseTab('#/holders/about/"]<x>'), { tab: 'about', section: null })
  assert.deepEqual(parseTab('#/live'), { tab: 'vote', section: null })
  assert.equal(tabHref('badge'), '#/holders/badge')
  assert.equal(tabHref('about', 'disclosures'), '#/holders/about/disclosures')
})

test('stakers: finding a wallet keeps its place; spaces and case ignored', () => {
  const s = hf.stakers(NOW, WALLET)
  assert.equal(findStakers(s.wallets, '').length, 7)
  const hit = findStakers(s.wallets, ` ${WALLET.slice(3, 12).toLowerCase()} `)
  assert.ok(hit.some((h) => h.row.wallet === WALLET && h.rank === 3))
  assert.deepEqual(findStakers(s.wallets, 'zzzzzzzzzzzzzzzz'), [])
})

test('stakers: the concentration line in plain words', () => {
  assert.equal(concentrationLine({ top: 0, share: 0 }, 0, 0), 'No stake counts toward the vote yet.')
  assert.equal(concentrationLine({ top: 1, share: 1 }, 1, 1), 'One wallet holds the whole vote.')
  assert.equal(concentrationLine({ top: 3, share: 1 }, 3, 0.62), '3 wallets share the vote; the heaviest holds 62%.')
  assert.equal(concentrationLine({ top: 5, share: 0.987 }, 6, 0.52), 'The top 5 wallets hold 99% of the vote.')
})

test('stakers: a wallet’s pools, who it is, and this round', () => {
  const s = hf.stakers(NOW, WALLET)
  assert.deepEqual(poolWords(s.wallets[3].pools), ['300,000 in the 7-day pool', '50,000 unstaking from the 7-day pool'])
  assert.equal(whoIs(s.wallets[2], WALLET), 'You')
  assert.equal(whoIs(s.wallets[6], WALLET), 'Site treasury')
  assert.equal(whoIs({ ...s.wallets[0], excluded: 'operator' }, null), 'Operator')
  assert.match(whoIs(s.wallets[0], WALLET), /…/)
  assert.equal(roundWords(s.wallets[0], s), 'Voting this round')
  assert.equal(roundWords(s.wallets[4], s), 'From the next round')
  assert.equal(roundWords(s.wallets[5], s), 'Under the 100,000 minimum this round')
  assert.equal(roundWords(s.wallets[6], s), 'Not counted')
  const none = hf.stakers(NOW, WALLET, false)
  assert.equal(roundWords(none.wallets[0], none), null)
})

const me = (holding: number | null, wallet = WALLET) => ({ wallet, holding }) as unknown as Me

test('badge: who can claim, in plain words; the founder entry', () => {
  const b = hf.badge(NOW, [hf.OTHERS[0], WALLET])
  assert.deepEqual(claimGate(b, null), { ok: false, kind: 'signin', reason: 'Sign in with your wallet to claim.' })
  assert.equal(claimGate(b, me(null)).ok, false)
  const short = claimGate(b, me(99_999))
  assert.ok(!short.ok && short.kind === 'short' && /100,000 MATRIOSHKA/.test(short.reason) && /staked tokens don’t count/.test(short.reason) && /99,999/.test(short.reason))
  assert.deepEqual(claimGate(b, me(100_000)), { ok: true })
  assert.equal(myFounder(b, WALLET)?.n, 2)
  assert.equal(myFounder(b, hf.OTHERS[3]), null)
  assert.equal(myFounder(b, null), null)
  const steps = claimSteps(b).join(' ')
  for (const must of [/100,000 MATRIOSHKA/, /treasury/, /Either both happen or neither does/, /can’t be transferred or sold/, /no votes, rewards or rights/, /no refunds/]) assert.match(steps, must)
})

test('badge: the supply, places held, and sold out', () => {
  const b = hf.badge(NOW, [hf.OTHERS[0], WALLET])
  assert.equal(supplyWords(b), '100 in all · 98 left')
  assert.ok(!soldOut(b) && !allHeld(b))
  assert.match(claimSteps(b).join(' '), /one of 100 that will ever exist/)
  // Every place taken, one only by a claim that may not be sent: still
  // claimable here (the brain decides; it may be this wallet's own claim).
  const held = hf.badge(NOW, hf.OTHERS.slice(0, 3), { supply: 4, held: 1 })
  assert.equal(held.left, 0)
  assert.ok(allHeld(held) && !soldOut(held))
  assert.equal(supplyWords(held), '4 in all · 1 left')
  assert.deepEqual(claimGate(held, me(100_000)), { ok: true })
  // Sold out: said first, signed in or not, whatever the balance.
  const gone = hf.badge(NOW, hf.OTHERS.slice(0, 3), { supply: 3 })
  assert.ok(soldOut(gone) && !allHeld(gone))
  assert.equal(supplyWords(gone), 'All 3 claimed')
  const out = { ok: false, kind: 'soldout', reason: 'All 3 Founder Badges have been claimed.' }
  assert.deepEqual(claimGate(gone, null), out)
  assert.deepEqual(claimGate(gone, me(5_000_000)), out)
  assert.deepEqual(claimGate(gone, me(1)), out)
})

const want = { wallet: WALLET, mint: MINT, badgeMint: hf.BADGE_MINT, treasury: TREASURY, priceRaw: hf.PRICE_RAW, decimals: 6 }

test('a claim built as the brain builds it passes the check (with or without a compute budget)', () => {
  assert.equal(checkClaimTx(hf.claimTx(WALLET), want), null)
  assert.equal(checkClaimTx(hf.claimTx(WALLET, { computeBudget: true }), want), null)
  // The badge account exists already: closed first (empty, rent back to the wallet), then opened again.
  assert.equal(checkClaimTx(hf.claimTx(WALLET, { computeBudget: true, closeFirst: true }), want), null)
})

test('a claim that does anything else never reaches the wallet', () => {
  const other = Keypair.fromSeed(new Uint8Array(32).fill(3)).publicKey.toBase58()
  const cases: [string, Uint8Array, RegExp][] = [
    ['not a transaction', new Uint8Array([1, 2, 3]), /isn’t a transaction this page can read/],
    ['a different price', hf.claimTx(WALLET, { amountRaw: 100_000_000_001n }), /isn’t the badge’s price/],
    ['paid to someone else', hf.claimTx(WALLET, { to: other }), /doesn’t go from your account to the treasury’s/],
    ['two badges', hf.claimTx(WALLET, { badges: 2n }), /more than one badge/],
    ['an idempotent open', hf.claimTx(WALLET, { idempotent: true }), /does something a claim shouldn’t/],
    ['no account opened', hf.claimTx(WALLET, { skipOpen: true }), /missing a step/],
    ['an extra transfer of SOL', hf.claimTx(WALLET, { extra: SystemProgram.transfer({ fromPubkey: new PublicKey(WALLET), toPubkey: new PublicKey(other), lamports: 1 }) }), /does something a claim shouldn’t/],
    ['someone else pays the fee', hf.claimTx(WALLET, { payer: other }), /isn’t paid for by your wallet/],
    ['not signed by the badge key', hf.claimTx(WALLET, { signedByBadge: false }), /isn’t signed as it should be/],
    ['already signed as the wallet', hf.claimTx(WALLET, { signedByWallet: HOLDER }), /isn’t signed as it should be/],
    ['closes the MATRIOSHKA account', hf.claimTx(WALLET, { closeFirst: true, closeWhat: ataAddress(WALLET, MINT) }), /isn’t your empty badge account/],
    ['the badge account’s rent to someone else', hf.claimTx(WALLET, { closeFirst: true, closeTo: other }), /isn’t your empty badge account/],
  ]
  for (const [what, bytes, msg] of cases) assert.match(checkClaimTx(bytes, want) ?? 'passed', msg, what)
  // The claim of another wallet is not this wallet's.
  assert.match(checkClaimTx(hf.claimTx(other), want) ?? 'passed', /isn’t paid for by your wallet/)
  // The price unreadable (the brain couldn't read MATRIOSHKA's mint): nothing to check against.
  assert.match(checkClaimTx(hf.claimTx(WALLET), { ...want, priceRaw: null, decimals: null }) ?? 'passed', /price can’t be read/)
  assert.deepEqual(claimGate({ ...hf.badge(NOW), price_raw: null, decimals: null }, me(500_000)), { ok: false, kind: 'unknown', reason: 'The badge can’t be claimed just now; try again in a minute.' })
  // Another price than the badge's info says.
  assert.match(checkClaimTx(hf.claimTx(WALLET), { ...want, priceRaw: '1' }) ?? 'passed', /isn’t the badge’s price/)
})

test('roadmap: live, building, waiting on data; the badge line counts what’s left', () => {
  const c = community(NOW)
  const stages = roadmap(c, hf.badge(NOW))
  assert.deepEqual(
    stages.map((s) => [s.id, s.items.map((i) => i.id)]),
    [
      ['live', ['brain-cam', 'vote', 'stake', 'stakers', 'badge']],
      ['building', ['graduation', 'answerable', 'call-it', 'share', 'alerts', 'profile', 'treasury']],
      ['data', ['holders-liquidity']],
    ],
  )
  const [cam, ...live] = stages[0].items
  assert.deepEqual(cam.link, { href: '#/braincam', label: 'Open the Brain Cam →' })
  assert.equal(live[0].text, 'Stake, then vote on what the brain looks into next. A new round every 6 hours.')
  assert.equal(live[1].text, 'Lock MATRIOSHKA in a 7-, 30- or 90-day pool. Longer locks count more in the vote: 1×, 1.5× or 2×.')
  assert.ok(live.every((i) => i.tab === i.id))
  assert.equal(roadmap({ ...c, settings: { ...c.settings, round_hours: 1 } }, null)[0].items[1].text, 'Stake, then vote on what the brain looks into next. A new round every hour.')
  assert.equal(badgeLine(hf.badge(NOW)), 'A brain badge for early holders. Only 100 will ever exist: 98 left.')
  assert.equal(badgeLine(hf.badge(NOW, hf.OTHERS.slice(0, 3), { supply: 3 })), 'A brain badge for early holders. All 3 have been claimed.')
  assert.equal(badgeLine(hf.badgeOff), 'A brain badge for early holders. Only a limited number will ever exist.')
  assert.equal(badgeLine(null), 'A brain badge for early holders. Only a limited number will ever exist.')
})

test('roadmap: plain words for traders, no lab jargon, no promises of money', () => {
  const words = [ROADMAP_INTRO, ROADMAP_FOOT, ...roadmap(community(NOW), hf.badge(NOW)).flatMap((s) => [s.title, s.tag, ...s.items.flatMap((i) => [i.title, i.text, ...(i.points ?? [])])])].join(' ')
  for (const jargon of [/\bmemo/i, /reserve/i, /depth/i, /soulbound/i, /agenda/i, /evidence/i, /snapshot/i, /\bcredits?\b/i, /on-chain/i, /quorum/i]) assert.doesNotMatch(words, jargon)
  for (const promise of [/profit/i, /\bearn/i, /\breward/i, /airdrop/i, /guarantee/i, /moon/i, /price/i]) assert.doesNotMatch(words, promise)
  assert.match(ROADMAP_FOOT, /Nothing here pays holders, and nothing here is advice/)
})

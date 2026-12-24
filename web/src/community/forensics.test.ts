// Wallet Forensics (forensics/forensics.ts): the section's routes, reading the
// brain's answers (its own, dumped by the Rust tests: forensicsFixtures.ts),
// what a visitor sees before behaviour is validated, the words, and where
// Ask's evidence leads.
import { test } from 'node:test'
import assert from 'node:assert/strict'
import {
  ACCESS,
  GATE_OFFERS,
  accessOf,
  minimumWords,
  ownerToken,
  coinOf,
  evidenceLinks,
  gateWords,
  getAnswer,
  hopWords,
  linkOf,
  methodsOf,
  offsetWords,
  pageOf,
  pairOf,
  pairPath,
  roleLabel,
  sol,
  sortedLinks,
  typeLabel,
  typeRateWords,
  walletOf,
  walletPath,
  windowLabel,
} from './forensics/forensics.ts'
import * as fx from './forensics/forensicsFixtures.ts'
import * as ax from './forensics/accessFixtures.ts'
import { evidenceTarget } from './ask/ask.ts'

const INTENT = /insider|scam|fraud|smart money|certain|\brug/i

test('the section’s pages come from the hash: a wallet, a coin, else the landing', () => {
  assert.deepEqual(pageOf(['wallet', fx.X]), { page: 'wallet', address: fx.X, view: null })
  assert.deepEqual(pageOf(['coin', fx.COIN_READ]), { page: 'coin', mint: fx.COIN_READ, view: null, past: false })
  assert.deepEqual(pageOf(['wallet', 'not-an-address']), { page: 'home' })
  assert.deepEqual(pageOf([]), { page: 'home' })
  assert.equal(walletPath(fx.X), `/api/community/forensics/wallet/${fx.X}`)
  assert.equal(pairPath(fx.A, fx.B), `/api/community/forensics/wallet/${fx.A}/together/${fx.B}`)
})

test('a visitor sees paper trails only, and the words that behaviour is being validated', () => {
  const w = walletOf(fx.walletVisitor)!
  assert.ok(w)
  assert.equal(w.behaviour.shown, false)
  assert.match(w.behaviour.words ?? '', /being validated/)
  assert.equal(w.links.length, 0)
  assert.equal(w.groups.length, 0)
  assert.equal(w.activity.coins, 10)
  assert.equal(w.activity.recent.length, 10)
  assert.ok(w.notes.some((n) => /coordination, not ownership/.test(n)))
  assert.doesNotMatch(JSON.stringify(fx.walletVisitor), INTENT)
})

test('a paper trail reads with its evidence, error rate and what else could explain it', () => {
  const w = walletOf(fx.walletPaperTrail)!
  const l = w.links.find((x) => x.type === 'funded')!
  assert.equal(l.channel, 'ownership')
  assert.equal(l.strength, 'strong')
  assert.equal(l.errorRate.words, 'not yet measured')
  assert.equal(l.errorRate.value, null)
  assert.match(l.alternative, /first SOL/)
  assert.equal(typeLabel(l.type), 'Sent its first SOL')
  const g = w.groups[0]
  assert.equal(g.kind, 'ownership')
  assert.ok(g.members.includes(fx.A) && g.members.includes(fx.B))
  assert.equal(g.id.length, 16)
})

test('once validated and public, moving together shows with its statistic, never as ownership', () => {
  const w = walletOf(fx.walletPublic)!
  assert.equal(w.behaviour.shown, true)
  const co = w.links.find((x) => x.type === 'co_entry')!
  assert.equal(co.channel, 'coordination')
  assert.equal(co.claim, 'coordination, not ownership')
  assert.equal(co.internal, false)
  assert.equal(co.coinsCount, 10)
  assert.ok(co.errorRate.value != null && co.errorRate.value < 0.1)
  // Paper trails first, then by strength.
  assert.deepEqual(
    sortedLinks(w.links).map((l) => l.channel),
    [...w.links].map((l) => l.channel).sort((a, b) => (a === b ? 0 : a === 'ownership' ? -1 : 1)),
  )
  assert.equal(w.groups[0].kind, 'coordination')
  assert.deepEqual(w.groups[0].families, ['overlap', 'playbook', 'settings', 'timing'])
  // Its transactions open on Solscan; its stored answers on the brain.
  const ev = evidenceLinks(co)
  assert.ok(ev.some((e) => e.href.startsWith('https://solscan.io/tx/')))
  assert.ok(ev.some((e) => e.href.startsWith('/api/evidence/')))
  // The owner's view marks it internal.
  const o = walletOf(fx.walletOwner)!
  assert.ok(o.links.some((l) => l.type === 'co_entry' && l.internal))
})

test('links keep the brain’s order within a channel and strength (the model’s ranking)', () => {
  const w = walletOf(fx.walletPublic)!
  const base = w.links.find((x) => x.channel === 'coordination')!
  const own = w.links.find((x) => x.channel === 'ownership') ?? { ...base, channel: 'ownership' as const, type: 'funded' }
  const mk = (type: string, strength: 'strong' | 'moderate' | 'weak', b: string) => ({ ...base, type, strength, b })
  // As the brain sent them: strong ones in the model's order (same_settings
  // ranked above co_entry), a moderate one, then a paper trail.
  const sent = [mk('same_settings', 'strong', 'B1'), mk('co_entry', 'strong', 'B2'), mk('co_exit', 'moderate', 'B3'), mk('co_entry', 'strong', 'B4'), { ...own, strength: 'weak' as const, b: 'B5' }]
  assert.deepEqual(
    sortedLinks(sent).map((l) => l.b),
    ['B5', 'B1', 'B2', 'B4', 'B3'],
  )
})

test('a coin says which windows were read, its early buyers’ roles and groups', () => {
  const c = coinOf(fx.coinVisitor)!
  assert.equal(c.coverage.read, true)
  assert.equal(windowLabel(c.coverage.windows[0]).startsWith('Pool’s first minutes: read'), true)
  assert.ok(c.earlyBuying.roles.some((r) => r.role === 'sniper'))
  assert.equal(c.groups.ownership[0].membersHere, 2)
  assert.ok((c.groups.ownership[0].earlyBuyingPct ?? 0) > 0)
  assert.equal(c.groups.coordination.length, 0)
  assert.equal(c.behaviour.shown, false)
  const m = coinOf(fx.coinMissing)!
  assert.equal(m.coverage.read, false)
  assert.equal(windowLabel(m.coverage.windows[0]), 'Pool’s first minutes: missing (never read)')
  assert.match(m.headline, /missing/)
  const p = coinOf(fx.coinPublic)!
  assert.equal(p.groups.coordination.length, 1)
  // F19: a coin whose tape is gone is expired, never zero buyers.
  const x = coinOf(fx.coinExpired)!
  assert.equal(x.coverage.read, false)
  assert.equal(x.coverage.expired, true)
  assert.equal(x.earlyBuying.wallets, null)
  assert.equal(windowLabel(x.coverage.windows[0]), 'Pool’s first minutes: expired (older than the tape keeps)')
})

test('F14: two wallets in one group with no direct link read as joined, with the group', () => {
  const p = pairOf(fx.pairGroup)!
  assert.equal(p.verdict, 'paper_trail')
  assert.equal(p.links.length, 0)
  assert.equal(p.groups.length, 1)
  assert.match(p.headline, /through its other members/)
})

test('the methods, the pair and the words', () => {
  const m = methodsOf(fx.methodsVisitor)!
  assert.equal(m.methods.length, 14)
  assert.ok(m.types.length >= 18)
  assert.equal(m.validated, false)
  assert.equal(m.summary?.coordinationGroups, null, 'no behavioural counts before it is public')
  assert.ok(m.summary!.roles.some((r) => r.role === 'sniper'))
  assert.ok(m.types.every((t) => typeRateWords(t) === 'not yet measured'))
  // F13: each type's rate at the strengths it can take, never only "strong".
  const ss = m.types.find((t) => t.type === 'same_settings')!
  assert.deepEqual(ss.strengths, ['moderate', 'weak'])
  const measured = { ...ss, errorRate: { moderate: { value: 0.07, words: '7.0% wrong in validation (200 pairs)' }, weak: { value: null, words: 'not yet measured' } } }
  assert.equal(typeRateWords(measured), 'moderate: 7.0% wrong in validation (200 pairs); weak: not yet measured')
  const mp = methodsOf(fx.methodsPublic)!
  assert.equal(mp.validated, true)
  assert.ok((mp.summary?.coordinationGroups ?? 0) >= 1)
  const p = pairOf(fx.pairPublic)!
  assert.equal(p.verdict, 'coordination')
  assert.equal(pairOf(fx.pairPaperTrail)!.verdict, 'paper_trail')
  assert.equal(roleLabel('every_launch'), 'Buys most launches')
  assert.equal(sol(0.0004), '<0.001')
  assert.equal(sol(12.3456), '12.346')
  assert.equal(offsetWords(0), 'in its first second')
  assert.equal(offsetWords(150), '60 s after')
  assert.equal(offsetWords(-25), 'on its curve, 10 s before')
  // Anything else reads as nothing.
  assert.equal(walletOf({ format: 'ownership/1' }), null)
  assert.equal(coinOf(fx.walletVisitor), null)
})

test('fetching: an answer, a refusal in plain words, the brain unreachable', async () => {
  const ok = (body: unknown, status = 200) => (async () => new Response(JSON.stringify(body), { status })) as unknown as typeof fetch
  const got = await getAnswer('/x', walletOf, ok(fx.walletVisitor))
  assert.equal(got.kind, 'ok')
  const bad = await getAnswer('/x', walletOf, ok({ error: 'That isn’t a Solana address.', code: 'bad_request' }, 400))
  assert.deepEqual(bad, { kind: 'error', words: 'That isn’t a Solana address.', code: 'bad_request' })
  const none = await getAnswer('/x', walletOf, ok({ error: 'Wallet Forensics is off on this brain.', code: 'off' }, 404))
  assert.equal(none.kind, 'none')
  const down = await getAnswer('/x', walletOf, (async () => {
    throw new Error('offline')
  }) as unknown as typeof fetch)
  assert.equal(down.kind, 'error')
})

test('Ask’s Wallet Forensics evidence opens the section’s pages', () => {
  const e = (kind: string, ref: string) => ({ id: 'e1', kind, ref, label: 'x', sources: ['solana'] }) as unknown as Parameters<typeof evidenceTarget>[0]
  assert.deepEqual(evidenceTarget(e('forensics_wallet', fx.X)), { href: `#/forensics/wallet/${fx.X}` })
  assert.deepEqual(evidenceTarget(e('forensics_coin', fx.COIN_READ)), { href: `#/forensics/coin/${fx.COIN_READ}` })
  assert.deepEqual(evidenceTarget(e('forensics_coin', 'nope')), { href: '#/forensics' })
})

test('the non-atomic link types (items 4–8) have plain labels, never ownership words', () => {
  const kinds = ['co_excite', 'rare_overlap', 'same_playbook', 'exit_level', 'split_buy', 'same_lifecycle', 'same_rhythm']
  for (const k of kinds) {
    const label = typeLabel(k)
    assert.notEqual(label, k.replace(/_/g, ' '), k)
    assert.doesNotMatch(label, /owner|insider|scam|same person/i, k)
  }
})

test('hidden ownership: the signed tier first, money paths with their hops, new types named', () => {
  const base = (type: string, tier: string, extra: Record<string, unknown> = {}) => ({
    a: fx.A, b: fx.B, type, channel: 'ownership', family: 'x', strength: 'moderate', method: 'm',
    via: null, coins: [], coins_count: 0, txs: [], evidence: [], words: 'w', about: '', alternative: 'alt',
    claim: 'a paper trail between them', error_rate: { value: null, words: 'not yet measured' },
    internal: false, tier, ...extra,
  })
  const strong = linkOf({ ...base('funded', 'paper_trail'), strength: 'strong' })!
  const signed = linkOf(base('co_signed', 'signed'))!
  const path = linkOf(
    base('funded_via', 'paper_trail', {
      path: [
        { from: fx.A, to: fx.B, tx: 'sig1', at: 1, amount: '3817961494', mint: SOL_MINT, decimals: 9, symbol: 'SOL' },
        { from: 'not an address', to: fx.B, tx: 'sig2', at: 2, amount: '1' },
      ],
    }),
  )!
  // Ranked above a stronger paper trail.
  assert.deepEqual(
    sortedLinks([strong, path, signed]).map((l) => l.type),
    ['co_signed', 'funded', 'funded_via'],
  )
  assert.equal(path.path.length, 1, 'a hop without addresses is dropped')
  assert.match(hopWords(path.path[0]), /→ .*3\.818 SOL$/)
  assert.equal(linkOf(base('same_tx', 'nonsense'))!.tier, 'paper_trail')
  for (const t of ['co_signed', 'consolidated', 'funded_via', 'funded_back', 'common_sweep', 'same_deposit']) {
    assert.ok(!typeLabel(t).includes('_'), t)
    assert.doesNotMatch(typeLabel(t), INTENT)
  }
})

const SOL_MINT = 'So11111111111111111111111111111111111111111'

test('a money path’s hops say their unit: SOL only for SOL, a coin in its own units, no amount when unknown (review F2)', () => {
  const hop = (amount: string, extra: Record<string, unknown> = {}) => ({ from: fx.A, to: fx.B, tx: 'sig', at: 1, amount, ...extra })
  const l = linkOf({
    a: fx.A, b: fx.B, type: 'consolidated', channel: 'ownership', family: 'consolidated', strength: 'strong', method: 'co_signed',
    via: null, coins: [], coins_count: 0, txs: [], evidence: [], words: 'w', about: '', alternative: 'alt',
    claim: 'a paper trail between them', error_rate: { value: null, words: 'not yet measured' }, internal: false, tier: 'signed',
    path: [
      hop('3817961494', { mint: SOL_MINT, decimals: 9, symbol: 'SOL' }),
      hop('3500000000000', { mint: fx.COIN_READ, decimals: 6, symbol: 'TEST' }),
      hop('3500000000000', { mint: fx.COIN_READ, decimals: 6, symbol: null }),
      hop('3500000000000', { mint: fx.COIN_READ, decimals: null, symbol: 'TEST' }),
      hop('5000000'),
    ],
  })!
  assert.equal(l.path.length, 5)
  assert.match(hopWords(l.path[0]), /→ .*, 3\.818 SOL$/)
  assert.match(hopWords(l.path[1]), /→ .*, 3,500,000 TEST$/)
  assert.match(hopWords(l.path[2]), /→ .*, 3,500,000 of the coin$/)
  // Units unknown: who paid whom, no amount.
  for (const h of l.path.slice(3)) {
    assert.match(hopWords(h), /^\S+ → \S+$/)
  }
  for (const h of l.path.slice(1)) assert.doesNotMatch(hopWords(h), /SOL/)
})

test('a money path’s hops beyond what the asker may see keep who paid whom without their transaction (review F6)', () => {
  const l = linkOf({
    a: fx.A, b: fx.B, type: 'common_sweep', channel: 'ownership', family: 'transfer', strength: 'strong', method: 'money_paths',
    via: fx.X, coins: [], coins_count: 0, txs: ['sig1'], evidence: [], words: 'w', about: '', alternative: 'alt',
    claim: 'a paper trail between them', error_rate: { value: null, words: 'not yet measured' }, internal: false, tier: 'paper_trail',
    path: [
      { from: fx.A, to: fx.X, tx: 'sig1', at: 1, amount: '1000000000', mint: SOL_MINT, decimals: 9, symbol: 'SOL' },
      { from: fx.B, to: fx.X, tx: null, at: 2, amount: '1000000000', mint: SOL_MINT, decimals: 9, symbol: 'SOL' },
    ],
  })!
  assert.equal(l.path.length, 2)
  assert.equal(l.path[1].tx, null)
  assert.match(hopWords(l.path[1]), /1 SOL$/)
})

test('for now the section is for holders: the gate reads the brain’s answer and says so warmly', () => {
  const holder = accessOf(ax.accessHolder)!
  assert.equal(holder.open, true)
  const out = accessOf(ax.accessSignedOut)!
  assert.deepEqual([out.open, out.signedIn, out.minHold, out.code], [false, false, 200000, 'signed_out'])
  let g = gateWords(out)
  assert.equal(g.title, 'Wallet Forensics is currently for MATRIOSHKA holders')
  assert.equal(g.thanks, 'Thanks for your interest! For now, this section is open to wallets holding or staking at least 200,000 MATRIOSHKA.')
  assert.equal(g.yours, null)
  assert.equal(g.action, 'sign_in')
  assert.equal(g.tokenUrl, `https://pump.fun/coin/${ax.MINT}`)
  assert.equal(g.offers, GATE_OFFERS)
  // Signed in below the minimum: the wallet's own count, and how to get more.
  g = gateWords(accessOf(ax.accessBelow)!)
  assert.equal(g.yours, `Your wallet ${ax.SIGNED.slice(0, 4)}…${ax.SIGNED.slice(-4)} has 150,000 MATRIOSHKA held or staked.`)
  assert.equal(g.action, 'get_token')
  // The wallet couldn't be read: try again, never a number.
  g = gateWords(accessOf(ax.accessUnread)!)
  assert.equal(g.action, 'retry')
  assert.match(g.yours!, /couldn’t read/)
  // Never error words, never a promise either way.
  for (const a of [ax.accessSignedOut, ax.accessBelow, ax.accessUnread]) {
    const w = Object.values(gateWords(accessOf(a)!)).join(' ')
    assert.doesNotMatch(w, /denied|forbidden|not allowed|exclusive|only ever|will open|soon/i)
  }
  // Anything else isn't read as an answer.
  assert.equal(accessOf({ open: 'yes' }), null)
  assert.equal(accessOf(null), null)
  // No minimum given: no number made up.
  assert.match(gateWords({ ...out, minHold: null }).thanks, /holding or staking the minimum holding the site sets\.$/)
})

test('pages that describe the section say the brain’s minimum, never one of their own (review F7)', () => {
  assert.equal(minimumWords(250000), 'at least 250,000 MATRIOSHKA')
  assert.equal(minimumWords(null), 'the minimum holding the site sets')
  assert.equal(minimumWords(0), 'the minimum holding the site sets')
})

test('the section’s requests carry the tab’s owner token when it has one, as Live does (review F5)', async () => {
  const seen: (string | null)[] = []
  const f = (async (_: string, init?: RequestInit) => {
    seen.push(new Headers(init?.headers).get('authorization'))
    return new Response(JSON.stringify(ax.accessHolder), { status: 200 })
  }) as unknown as typeof fetch
  await getAnswer(ACCESS, accessOf, f, 'owner-token')
  await getAnswer(ACCESS, accessOf, f, null)
  assert.deepEqual(seen, ['Bearer owner-token', null])
  // Outside a browser there is no tab, so no token.
  assert.equal(ownerToken(), null)
})

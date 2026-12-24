// The community edition's header: the nav as data (navModel.ts) and the
// footer's links for developers, the landing view, and the wallet chip's pure
// pieces (balances.ts).
import { test } from 'node:test'
import assert from 'node:assert/strict'
import { footerLinks, isLink, isMenu, menuOf, navModel, type FooterGroup, type NavEntry } from './navModel.ts'
import { balanceWords, chosenWallet, connectedAccount, readBalances } from './balances.ts'
import { ataAddress, TOKEN_2022 } from './chain.ts'
import { tokensShort } from './community.ts'

const labels = (n: NavEntry[]) => n.map((e) => e.label)
const current = (n: NavEntry[]) =>
  n.flatMap((e) => (isMenu(e) ? e.items.filter(isLink) : [e])).filter((l) => l.on).map((l) => l.label)

test('seven entries: Brain Cam, Holders, Check a coin, Narratives, Wallet Forensics and two menus; Proofs inside the brain; the owner’s pages under their own heading; Developers in the footer', () => {
  const n = navModel({ view: 'braincam', stream: false, broadcast: false }, 'on')
  // Developers left the top menu for the footer (a simpler menu, room for
  // Wallet Forensics).
  assert.deepEqual(labels(n), ['Brain Cam', 'Holders', 'Check a coin', 'Narratives', 'Wallet Forensics', 'Markets', 'Inside the brain'])
  // Wallet Forensics is its own section, a link, not in a menu.
  const wf = n.find((e) => e.label === 'Wallet Forensics')!
  assert.ok(!isMenu(wf) && wf.href === '#/forensics')
  assert.deepEqual(current(navModel({ view: 'forensics', parts: ['wallet', '4owyTjiWF9vpjn6pbF5F3pMrigkiYVVfT8BPwGSJoAt5'] }, 'on')), ['Wallet Forensics'])
  // Narratives is its own entry, a link, not in a menu.
  const narr = n.find((e) => e.label === 'Narratives')!
  assert.ok(!isMenu(narr) && narr.href === '#/narratives')
  const brain = n.find((e) => e.label === 'Inside the brain')!
  assert.ok(isMenu(brain))
  assert.deepEqual(
    brain.items.map((i) => (isLink(i) ? `${i.label} ${i.href}` : `— ${i.heading}`)),
    ['Overview #/', 'Agenda #/agenda', 'Opportunities #/opportunities', 'Lab #/lab', 'Paper trades #/execution', 'Proofs #/proofs', 'Track record #/record', '— Owner', 'Live #/live', 'API usage #/owner/api-usage', 'Ask insights #/owner/ask-insights', 'Shares and alerts #/owner/shares', 'Narrative tags #/owner/tags'],
  )
  assert.equal(menuOf(n, 'Version Notes'), null, 'in the footer now')
  assert.equal(menuOf(n, 'Developer keys'), null)
  assert.equal(menuOf(n, 'Whitepaper'), null)
  assert.equal(menuOf(n, 'Ask insights'), 'Inside the brain')
  const markets = n.find((e) => e.label === 'Markets')!
  assert.ok(isMenu(markets))
  assert.deepEqual(markets.items.map((i) => (isLink(i) ? i.href : '')), ['#/markets', '#/discover', '#/watch', '#/telegram', '#/strategy'])
  assert.equal(menuOf(n, 'Narratives'), null, 'no longer under Markets')
  assert.equal(menuOf(n, 'Watchlist'), 'Markets')
  assert.equal(menuOf(n, 'Strategy lab'), 'Markets')
  assert.equal(menuOf(n, 'Track record'), 'Inside the brain')
  assert.equal(menuOf(n, 'Telegram bot'), 'Markets')
  // Every view the app shows is reachable; the owner's Chat (taken over by Ask the Brain) is no longer listed.
  assert.equal(menuOf(n, 'Proofs'), 'Inside the brain')
  assert.equal(menuOf(n, 'New coins'), 'Markets')
  assert.equal(menuOf(n, 'Chat'), null)
})

const groups = (g: FooterGroup[]) => g.map((x) => [`${x.label} ${x.href}`, ...x.links.map((l) => `${l.label} ${l.href}`)])
const marked = (g: FooterGroup[]) => g.flatMap((x) => [x, ...x.links]).filter((l) => l.on).map((l) => l.label)

test('the footer’s links for developers: Developers and its pages, then Proof of Foresight and its parts, at the same addresses as before', () => {
  const f = footerLinks({ view: 'braincam', stream: false, broadcast: false })
  assert.deepEqual(groups(f), [
    [
      'Developers #/developers',
      'Data API #/developers/api',
      'Live stream #/developers/stream',
      'Community API #/developers/community',
      'MCP for agents #/developers/mcp',
      'Ownership map #/developers/ownership',
      'Verifying proofs #/developers/proofs',
      'Example code #/developers/examples',
      'Developer keys #/developers/keys',
      'Version Notes #/developers/versions',
    ],
    ['Proof of Foresight #/developers/pof', 'Whitepaper #/developers/pof/whitepaper', 'Developer’s Guide #/developers/pof/guide', 'Specification #/developers/pof/spec'],
  ])
  assert.deepEqual(marked(f), [])
  // The page being read is marked: the overview by the group's own link.
  assert.deepEqual(marked(footerLinks({ view: 'developers', page: 'overview' })), ['Developers'])
  assert.deepEqual(marked(footerLinks({ view: 'developers', page: 'keys' })), ['Developer keys'])
  assert.deepEqual(marked(footerLinks({ view: 'pof', doc: 'intro', page: null, section: null })), ['Proof of Foresight'])
  assert.deepEqual(marked(footerLinks({ view: 'pof', doc: 'spec', page: 'x', section: null })), ['Specification'])
  // The brain's Overview (#/) is never one of them.
  assert.deepEqual(marked(footerLinks({ view: 'system' })), [])
})

test('the current page is marked, and so is the menu holding it', () => {
  assert.deepEqual(current(navModel({ view: 'braincam', stream: true, broadcast: false }, 'on')), ['Brain Cam'])
  assert.deepEqual(current(navModel({ view: 'community' }, 'on')), ['Holders'])
  assert.deepEqual(current(navModel({ view: 'check', mint: 'x' }, 'on')), ['Check a coin'])
  // A narrative's page marks Narratives (a link of its own), and no menu.
  const nv = navModel({ view: 'narratives', slug: 'ai' }, 'on')
  assert.deepEqual(current(nv), ['Narratives'])
  assert.deepEqual(nv.filter((e) => isMenu(e) && e.on), [])
  // So does Culture vs Pump (#/narratives/culture, Culture vs Pump).
  assert.deepEqual(current(navModel({ view: 'narratives', slug: 'culture' }, 'on')), ['Narratives'])
  assert.deepEqual(current(navModel({ view: 'asset', address: 'x' }, 'on')), ['Pools'])
  assert.deepEqual(current(navModel({ view: 'memo', id: 3 }, 'on')), ['Agenda'])
  const n = navModel({ view: 'system' }, 'on')
  assert.deepEqual(current(n), ['Overview'])
  assert.deepEqual(n.filter((e) => isMenu(e) && e.on).map((e) => e.label), ['Inside the brain'])
  assert.deepEqual(n.filter((e) => isMenu(e) && e.on && e.label === 'Markets'), [])
  // A Developers page marks nothing in the top menu (its footer link marks it), not the brain's Overview.
  const d = navModel({ view: 'developers', page: 'overview' }, 'on')
  assert.deepEqual(current(d), [])
  assert.deepEqual(d.filter((e) => isMenu(e) && e.on), [])
  const o = navModel({ view: 'owner', page: 'ask-insights' }, 'on')
  assert.deepEqual(current(o), ['Ask insights'])
  assert.deepEqual(o.filter((e) => isMenu(e) && e.on).map((e) => e.label), ['Inside the brain'])
})

test('with community voting off, no Brain Cam, Holders, coin check, Narratives or Wallet Forensics', () => {
  assert.deepEqual(labels(navModel({ view: 'system' }, 'off')), ['Markets', 'Inside the brain'])
  // Not yet known: shown (the usual case).
  assert.deepEqual(labels(navModel({ view: 'system' }, 'unknown')).slice(0, 5), ['Brain Cam', 'Holders', 'Check a coin', 'Narratives', 'Wallet Forensics'])
})

const WALLET = '4owyTjiWF9vpjn6pbF5F3pMrigkiYVVfT8BPwGSJoAt5'
const MINT = 'So11111111111111111111111111111111111111112'

test('the connected wallet: the one chosen last, else any Solana wallet with an account', () => {
  const w = (name: string, accounts: string[], chains = ['solana:mainnet']) => ({ name, chains, accounts: accounts.map((address) => ({ address })) })
  assert.equal(connectedAccount([w('Phantom', ['A']), w('Backpack', ['B'])], 'Backpack'), 'B')
  assert.equal(connectedAccount([w('Phantom', ['A']), w('Backpack', [])], 'Backpack'), 'A')
  assert.equal(connectedAccount([w('Phantom', [])], 'Phantom'), null)
  assert.equal(connectedAccount([w('Other', ['E'], ['ethereum:1'])], null), null)
  assert.equal(chosenWallet({ getItem: () => '"Phantom"' }), 'Phantom')
  assert.equal(chosenWallet({ getItem: () => null }), null)
  assert.equal(chosenWallet({ getItem: () => 'not json' }), null)
  assert.equal(chosenWallet(null), null)
})

test('the balances: one read of the wallet, its token account and the mint, in words', async () => {
  const mint = new Uint8Array(82)
  mint[44] = 6
  const acct = new Uint8Array(165)
  new DataView(acct.buffer).setBigUint64(64, 12_345_678_000_000n, true)
  const b64 = (b: Uint8Array) => btoa(String.fromCharCode(...b))
  let asked: unknown = null
  const f = (async (_url: string, init: RequestInit) => {
    asked = JSON.parse(String(init.body))
    const value = [{ lamports: 420_000_000, data: ['', 'base64'], owner: '11111111111111111111111111111111' }, { lamports: 1, data: [b64(acct), 'base64'], owner: TOKEN_2022 }, { lamports: 1, data: [b64(mint), 'base64'], owner: TOKEN_2022 }]
    return new Response(JSON.stringify({ jsonrpc: '2.0', id: 1, result: { context: { slot: 1 }, value } }), { status: 200 })
  }) as typeof fetch
  const b = await readBalances(WALLET, { mint: MINT, tokenProgram: TOKEN_2022 }, 'http://relay', f)
  assert.deepEqual((asked as { method: string; params: unknown[] }).method, 'getMultipleAccounts')
  assert.deepEqual((asked as { params: string[][] }).params[0], [WALLET, ataAddress(WALLET, MINT, TOKEN_2022), MINT])
  assert.equal(b.tokens, 12_345_678)
  assert.equal(b.sol, 0.42)
  assert.equal(balanceWords(b, tokensShort), `${tokensShort(12_345_678)} MATRIOSHKA · 0.420 SOL`)
  // No token account yet: none.
  const none = (async () => new Response(JSON.stringify({ result: { context: { slot: 1 }, value: [{ lamports: 2_500_000_000, data: ['', 'base64'], owner: 'x' }, null, null] } }))) as unknown as typeof fetch
  const z = await readBalances(WALLET, { mint: MINT, tokenProgram: TOKEN_2022 }, 'http://relay', none)
  assert.deepEqual([z.tokens, z.sol], [0, 2.5])
  assert.equal(balanceWords({ tokens: 0, sol: 2.5 }, tokensShort), '0 MATRIOSHKA · 2.50 SOL')
  assert.equal(balanceWords({ tokens: 0, sol: 0 }, tokensShort), '0 MATRIOSHKA · 0 SOL')
})

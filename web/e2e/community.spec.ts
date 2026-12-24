// The Community view at 390 px and at desktop width (see playwright.config.ts),
// against a mocked brain (the community endpoints keep state: sign-in, votes,
// questions), a mocked Solana RPC serving Streamflow accounts encoded byte for
// byte (src/community/fixtures.ts), and a mocked Wallet Standard wallet that
// signs messages for real (ed25519, in the test process) and records the
// transactions it is asked to sign and send (it sends nothing anywhere).
// COMMUNITY_SHOTS=<dir> keeps the last test's full-page screenshots there.
import { expect, test, type Page, type Route } from '@playwright/test'
import { readFileSync } from 'node:fs'
import { VersionedTransaction } from '@solana/web3.js'
import bs58 from 'bs58'
import { ed25519 } from '@noble/curves/ed25519.js'
import { checkAfterEach, fromAnotherTab, mockApi, noOverflow } from './mockApi.ts'
import * as cf from '../src/community/fixtures.ts'
import * as hf from '../src/community/holdersFixtures.ts'
import type { BadgeInfo, BadgeOn } from '../src/community/badge.ts'
import type { Stakers } from '../src/community/stakers.ts'
import { ATA_PROGRAM, STAKE_PROGRAM, TOKEN_2022, ataAddress, stakeEntryAddress } from '../src/community/chain.ts'
import { DISCLOSURES, TREASURY_SENTENCES, solscan, type Community, type Me, type QuestionAnswer, type Round, type VisionLink } from '../src/community/community.ts'
import { DISCRIMINATORS } from '../src/community/staking.ts'
import { PRIVACY_URL, TERMS_LINE, TERMS_URL, agreementKey } from '../src/community/terms.ts'
import * as af from '../src/community/ask/askFixtures.ts'
import * as wf from '../src/community/watch/watchFixtures.ts'

checkAfterEach()

/** The mocked wallet's key: seed of 32 fives. */
const SECRET = new Uint8Array(32).fill(5)
const PUBKEY = ed25519.getPublicKey(SECRET)
const WALLET = bs58.encode(PUBKEY)
const SIGNATURE = bs58.encode(new Uint8Array(64).fill(7))
const RPC = '**/api/community/rpc'
const FILM = readFileSync(new URL('./fixtures/vision.mp4', import.meta.url))
const POSTER = readFileSync(new URL('./fixtures/poster.jpg', import.meta.url))

type State = {
  community: Community
  me: Me | null
  /** Who the brain signs in after a good signature. */
  loginAs: (wallet: string) => Me
  rounds: Round[]
  vision: VisionLink | null
  /** Issues each /vision/link answer in turn (short-lived links). */
  visionNext?: () => VisionLink
  /** Film tokens the brain refuses (expired), or every token. */
  filmDenied?: Set<string> | 'all'
  film404?: boolean
  ask?: QuestionAnswer
  chain: Map<string, cf.ChainAccount>
  posts: { path: string; body: Record<string, unknown>; type: string | undefined }[]
  signed: string[]
  /** The sign-in the brain issued last: its nonce and exact message. */
  issued?: { nonce: string; message: string }
  rpc: string[]
  /** Whether this browser agreed to the Terms already (the clickwrap skipped); default yes. */
  agreed?: boolean
}

function state(over: Partial<State> = {}): State {
  const now = Date.now()
  return {
    community: cf.community(now),
    me: null,
    loginAs: (w) => cf.meStaked(w, now),
    rounds: cf.rounds(now),
    vision: cf.visionLink(now),
    chain: cf.chain(WALLET, now),
    posts: [],
    signed: [],
    rpc: [],
    ...over,
  }
}

/** A Wallet Standard wallet in the page: connects as WALLET, signs messages
 * through the test process, records what it is asked to sign and send. */
async function mockWallet(page: Page, st: State) {
  await page.exposeFunction('__signMessage', (bytes: number[]) => {
    const m = Uint8Array.from(bytes)
    st.signed.push(new TextDecoder().decode(m))
    return Array.from(ed25519.sign(m, SECRET))
  })
  await page.addInitScript((owner: { bytes: number[]; address: string }) => {
    const w = window as unknown as { __walletSent: number[][]; __walletReject: boolean; __signMessage: (b: number[]) => Promise<number[]> }
    w.__walletSent = []
    w.__walletReject = false
    const account = {
      address: owner.address,
      publicKey: Uint8Array.from(owner.bytes),
      chains: ['solana:mainnet', 'solana:devnet'],
      features: ['solana:signAndSendTransaction', 'solana:signTransaction', 'solana:signMessage'],
    }
    let accounts: (typeof account)[] = []
    const listeners: ((p: unknown) => void)[] = []
    const wallet = {
      version: '1.0.0',
      name: 'Test Wallet',
      icon: 'data:image/svg+xml;base64,PHN2ZyB4bWxucz0iaHR0cDovL3d3dy53My5vcmcvMjAwMC9zdmciIHZpZXdCb3g9IjAgMCAxIDEiLz4=',
      chains: ['solana:mainnet', 'solana:devnet'],
      get accounts() {
        return accounts
      },
      features: {
        'standard:connect': {
          version: '1.0.0',
          // A silent connect (the page reconnecting on load) works only for
          // a site the holder approved before, as in real wallets.
          connect: async (input?: { silent?: boolean }) => {
            if (input?.silent && localStorage.getItem('__testWalletApproved') !== '1') throw new Error('not approved for this site')
            localStorage.setItem('__testWalletApproved', '1')
            accounts = [account]
            for (const l of listeners) l({ accounts })
            return { accounts }
          },
        },
        'standard:disconnect': {
          version: '1.0.0',
          disconnect: async () => {
            accounts = []
            for (const l of listeners) l({ accounts })
          },
        },
        'standard:events': {
          version: '1.0.0',
          on: (_e: string, l: (p: unknown) => void) => {
            listeners.push(l)
            return () => listeners.splice(listeners.indexOf(l), 1)
          },
        },
        'solana:signMessage': {
          version: '1.0.0',
          signMessage: async (...inputs: { message: Uint8Array }[]) =>
            Promise.all(inputs.map(async (i) => ({ signedMessage: i.message, signature: Uint8Array.from(await w.__signMessage(Array.from(i.message))) }))),
        },
        'solana:signAndSendTransaction': {
          version: '1.0.0',
          supportedTransactionVersions: ['legacy', 0],
          signAndSendTransaction: async (...inputs: { transaction: Uint8Array }[]) => {
            if (w.__walletReject) throw new Error('User rejected the request.')
            for (const i of inputs) w.__walletSent.push(Array.from(i.transaction))
            return inputs.map(() => ({ signature: new Uint8Array(64).fill(7) }))
          },
        },
        'solana:signTransaction': {
          version: '1.0.0',
          supportedTransactionVersions: ['legacy', 0],
          signTransaction: async (...inputs: { transaction: Uint8Array }[]) => inputs.map((i) => ({ signedTransaction: i.transaction })),
        },
      },
    }
    const callback = ({ register }: { register: (w: unknown) => void }) => register(wallet)
    window.dispatchEvent(new CustomEvent('wallet-standard:register-wallet', { detail: callback }))
    window.addEventListener('wallet-standard:app-ready', (e) => callback((e as CustomEvent).detail))
  }, { bytes: Array.from(PUBKEY), address: WALLET })
}

const json = (route: Route, body: unknown, status = 200) => route.fulfill({ status, contentType: 'application/json', body: JSON.stringify(body) })

/** The brain (every endpoint, the community ones with state) and Solana's RPC. */
async function mock(page: Page, st: State) {
  await mockApi(page, 'normal')
  if (st.agreed !== false) await page.addInitScript((k) => localStorage.setItem(k, '2026-12-16T00:00:00.000Z'), agreementKey())
  await page.route('**/api/community**', async (route) => {
    const req = route.request()
    const url = new URL(req.url())
    const p = url.pathname.replace('/api/community', '') || '/'
    const body = req.method() === 'POST' ? (req.postDataJSON() as Record<string, unknown>) : {}
    if (req.method() === 'POST') st.posts.push({ path: p, body, type: req.headers()['content-type'] })
    const c = st.community
    switch (`${req.method()} ${p}`) {
      case 'GET /':
        return json(route, c)
      case 'GET /me':
        return st.me ? json(route, st.me) : json(route, { error: 'not signed in' }, 401)
      case 'GET /nonce': {
        const n = cf.nonce(url.searchParams.get('wallet') ?? '', Date.now())
        st.issued = { nonce: n.nonce, message: n.message }
        return json(route, n)
      }
      case 'POST /login': {
        // The signature must be over exactly the message issued, by the wallet named.
        const i = st.issued
        const ok = !!i && body.nonce === i.nonce && ed25519.verify(bs58.decode(String(body.signature)), new TextEncoder().encode(i.message), bs58.decode(String(body.wallet)))
        if (!ok) return json(route, { error: 'The signature does not match.' }, 401)
        st.me = st.loginAs(String(body.wallet))
        return json(route, { wallet: body.wallet })
      }
      case 'POST /logout':
        st.me = null
        return json(route, { ok: true })
      case 'POST /vote': {
        if (!st.me || c.enabled !== true) return json(route, { error: 'sign in' }, 401)
        const id = Number(body.candidate_id)
        const w = st.me.weight_this_round
        const prev = st.me.vote?.candidate_id
        c.candidates = c.candidates.map((x) =>
          x.id === prev ? { ...x, votes: { weight: x.votes.weight - w, voters: x.votes.voters - 1 } } : x.id === id ? { ...x, votes: { weight: x.votes.weight + w, voters: x.votes.voters + 1 } } : x,
        )
        st.me = { ...st.me, vote: { candidate_id: id } }
        return json(route, { ok: true })
      }
      case 'POST /questions': {
        const a = st.ask ?? { refused: 'not set' }
        if ('candidate' in a && c.enabled === true) {
          c.candidates = [...c.candidates, a.candidate]
          if (st.me) st.me = { ...st.me, question: { id: a.candidate.id, state: 'candidate' }, can_submit: false }
        } else if ('refused' in a && st.me) {
          // A refusal leaves the round's question unused, as the brain says.
          st.me = { ...st.me, question: { id: 99, state: 'refused' } }
        }
        return json(route, a)
      }
      case 'GET /rounds':
        return json(route, { rounds: st.rounds })
      case 'GET /vision/link':
        if (st.visionNext) return json(route, st.visionNext())
        return st.vision ? json(route, st.vision) : json(route, { error: 'no film' }, 404)
      case 'GET /vision/file':
        if (st.film404) return json(route, { error: 'no film' }, 404)
        if (st.filmDenied === 'all' || st.filmDenied?.has(url.searchParams.get('t') ?? '')) return json(route, { error: 'this link has expired' }, 403)
        if (url.searchParams.get('kind') === 'poster') return route.fulfill({ status: 200, contentType: 'image/jpeg', headers: { 'cache-control': 'private, no-store' }, body: POSTER })
        {
          // Ranges, as the brain serves them, so the player can seek.
          const m = /bytes=(\d+)-(\d*)/.exec(req.headers()['range'] ?? '')
          if (!m) return route.fulfill({ status: 200, contentType: 'video/mp4', headers: { 'cache-control': 'private, no-store', 'accept-ranges': 'bytes' }, body: FILM })
          const start = Number(m[1])
          const end = m[2] ? Math.min(Number(m[2]), FILM.length - 1) : FILM.length - 1
          return route.fulfill({
            status: 206,
            contentType: 'video/mp4',
            headers: { 'cache-control': 'private, no-store', 'accept-ranges': 'bytes', 'content-range': `bytes ${start}-${end}/${FILM.length}` },
            body: FILM.subarray(start, end + 1),
          })
        }
      default:
        return json(route, { error: `not mocked: ${p}` }, 404)
    }
  })
  await page.route(RPC, async (route) => {
    const r = route.request().postDataJSON() as { id: number; method: string; params: unknown[] }
    st.rpc.push(r.method)
    const acct = (k: string) => {
      const a = st.chain.get(k)
      return a ? { data: [cf.toBase64(a.data), 'base64'], owner: a.owner, lamports: 1_000_000, executable: false, rentEpoch: 0, space: a.data.length } : null
    }
    const ctx = { slot: 389_300_000 }
    const result: Record<string, () => unknown> = {
      getMultipleAccounts: () => ({ context: ctx, value: (r.params[0] as string[]).map(acct) }),
      getAccountInfo: () => ({ context: ctx, value: acct(r.params[0] as string) }),
      getLatestBlockhash: () => ({ context: ctx, value: { blockhash: 'EkSnNWid2cvwEVnVx9aBqawnmiCNiDgp3gUdkDPTKN1N', lastValidBlockHeight: 400_000_000 } }),
      getSignatureStatuses: () => ({ context: ctx, value: [{ slot: 389_300_001, confirmations: 1, err: null, confirmationStatus: 'confirmed' }] }),
    }
    const f = result[r.method]
    return json(route, f ? { jsonrpc: '2.0', id: r.id, result: f() } : { jsonrpc: '2.0', id: r.id, error: { code: -32601, message: `not mocked: ${r.method}` } })
  })
}

const sent = (page: Page) => page.evaluate(() => (window as unknown as { __walletSent: number[][] }).__walletSent)

/** The one instruction of `tx` run by `program`, as addresses and bytes. */
function ixOf(bytes: number[], program: string) {
  const tx = VersionedTransaction.deserialize(Uint8Array.from(bytes))
  const keys = tx.message.staticAccountKeys.map((k) => k.toBase58())
  const ix = tx.message.compiledInstructions.find((i) => keys[i.programIdIndex] === program)!
  return { tx, keys, accounts: ix.accountKeyIndexes.map((i) => keys[i]), data: Buffer.from(ix.data) }
}

/** Connects from the Staking panel (the Terms already agreed in this browser: one wallet, so straight to it). */
async function connect(page: Page) {
  await page.getByRole('region', { name: 'Staking' }).getByRole('button', { name: 'Connect wallet' }).click()
  await expect(page.getByRole('region', { name: 'Staking' }).locator('[data-k=balance]')).toContainText('420,000 MATRIOSHKA')
}

const tier = (page: Page, days: number) => page.locator(`section[data-tier="${days}"]`)

/** A full-page screenshot: in COMMUNITY_SHOTS when set, else the test's output folder. */
async function shot(page: Page, name: string, fullPage = true) {
  const dir = process.env.COMMUNITY_SHOTS ?? test.info().outputPath()
  await page.screenshot({ path: `${dir}/community-${name}-${test.info().project.name}.png`, fullPage })
}

/** Upstream's nav, in its order and with its names (web/src/App.tsx on main). */
test('the bare address opens the Brain Cam, Holders, Check a coin and Narratives next; two menus hold the rest; #/community is an alias; #/ is still System; off, it says so', async ({ page }) => {
  const st = state()
  await mock(page, st)
  await page.goto('/')
  await expect(page.getByRole('heading', { level: 1, name: 'Brain Cam' })).toBeVisible()
  const nav = page.getByRole('navigation', { name: 'Views' })
  // Seven entries: five links and two menus. Narratives is its own link, and
  // so is Wallet Forensics;
  // Developers is in the footer (12-21; e2e/developers.spec.ts).
  await expect(nav.locator(':scope > a, :scope > div > button')).toHaveText(['Brain Cam', 'Holders', 'Check a coin', 'Narratives', 'Wallet Forensics', 'Markets', 'Inside the brain'])
  await expect(nav.getByRole('link', { name: 'Wallet Forensics', exact: true })).toHaveAttribute('href', '#/forensics')
  await expect(nav.getByRole('link', { name: 'Narratives', exact: true })).toHaveAttribute('href', '#/narratives')
  await expect(nav.getByRole('link', { name: 'Brain Cam', exact: true })).toHaveAttribute('aria-current', 'page')
  await expect(nav.getByRole('link', { name: 'Community', exact: true })).toHaveCount(0)
  // The menus hold every other view, under plain names; one open at a time.
  const markets = nav.getByRole('button', { name: 'Markets', exact: true })
  const brain = nav.getByRole('button', { name: 'Inside the brain', exact: true })
  await markets.click()
  await expect(markets).toHaveAttribute('aria-expanded', 'true')
  const mlist = nav.getByRole('list', { name: 'Markets' })
  await expect(mlist.getByRole('link')).toHaveText(['Pools', 'New coins', 'Watchlist', 'Telegram bot', 'Strategy lab'])
  expect(await mlist.getByRole('link').evaluateAll((as) => as.map((a) => a.getAttribute('href')))).toEqual(['#/markets', '#/discover', '#/watch', '#/telegram', '#/strategy'])
  await brain.click()
  await expect(mlist).toHaveCount(0)
  const blist = nav.getByRole('list', { name: 'Inside the brain' })
  await expect(blist.getByRole('link')).toHaveText(['Overview', 'Agenda', 'Opportunities', 'Lab', 'Paper trades', 'Proofs', 'Track record', 'Live', 'API usage', 'Ask insights', 'Shares and alerts', 'Narrative tags'])
  expect(await blist.getByRole('link').evaluateAll((as) => as.map((a) => a.getAttribute('href')))).toEqual(['#/', '#/agenda', '#/opportunities', '#/lab', '#/execution', '#/proofs', '#/record', '#/live', '#/owner/api-usage', '#/owner/ask-insights', '#/owner/shares', '#/owner/tags'])
  await expect(blist).toContainText('Owner')
  const box = (await blist.boundingBox())!
  expect(box.x + box.width, 'the menu stays inside the window').toBeLessThanOrEqual(page.viewportSize()!.width)
  await noOverflow(page)
  // A pick goes there and closes the menu, which then marks the page as its own.
  await blist.getByRole('link', { name: 'Overview' }).click()
  await expect(page.getByRole('heading', { level: 1, name: 'System' })).toBeVisible()
  await expect(blist).toHaveCount(0)
  await expect(brain).toHaveAttribute('data-current', 'true')
  await expect(markets).not.toHaveAttribute('data-current', 'true')
  // Escape closes a menu, back to its button; so does a click elsewhere.
  await markets.click()
  await page.keyboard.press('Escape')
  await expect(mlist).toHaveCount(0)
  await expect(markets).toBeFocused()
  await markets.click()
  await page.locator('main').click({ position: { x: 4, y: 4 } })
  await expect(mlist).toHaveCount(0)
  // From the keyboard: Down opens it at its first link, then moves on.
  await markets.focus()
  await page.keyboard.press('ArrowDown')
  await expect(mlist.getByRole('link', { name: 'Pools' })).toBeFocused()
  await page.keyboard.press('ArrowDown')
  await expect(mlist.getByRole('link', { name: 'New coins' })).toBeFocused()
  await page.keyboard.press('Enter')
  await expect(page.getByRole('heading', { level: 1, name: 'Discover' })).toBeVisible()
  // The status links to the overview.
  await expect(page.getByRole('banner').getByRole('link', { name: /^Live · / })).toHaveAttribute('href', '#/')
  // Narratives, one tap from anywhere: the link marks itself, no menu does.
  await nav.getByRole('link', { name: 'Narratives', exact: true }).click()
  await expect(page.getByRole('heading', { level: 1, name: 'Narratives' })).toBeVisible()
  await expect(nav.getByRole('link', { name: 'Narratives', exact: true })).toHaveAttribute('aria-current', 'page')
  await expect(markets).not.toHaveAttribute('data-current', 'true')
  await noOverflow(page)
  // Holders, and its old address.
  await nav.getByRole('link', { name: 'Holders', exact: true }).click()
  await expect(page).toHaveURL(/#\/holders$/)
  await expect(page.getByRole('heading', { level: 1, name: 'Holders' })).toBeVisible()
  await page.goto('/#/community')
  await expect(page.getByRole('heading', { level: 1, name: 'Holders' })).toBeVisible()
  await expect(nav.getByRole('link', { name: 'Holders', exact: true })).toHaveAttribute('aria-current', 'page')

  st.community = cf.communityOff
  await page.goto('/')
  await expect(page.getByRole('heading', { level: 1, name: 'System' })).toBeVisible()
  await expect(nav.getByRole('link', { name: 'Holders', exact: true })).toHaveCount(0)
  // Off: no Brain Cam or Holders, and no wallet chip; the footer still leads to Developers.
  await expect(nav.locator(':scope > a, :scope > div > button')).toHaveText(['Markets', 'Inside the brain'])
  await expect(page.locator('footer').getByRole('link', { name: 'Developers', exact: true })).toHaveAttribute('href', '#/developers')
  await expect(page.getByTestId('wallet-chip')).toHaveCount(0)
  await page.goto('/#/holders')
  await expect(page.locator('[data-state=empty]')).toContainText("This brain doesn't run community voting")
  await noOverflow(page)
  // A brain without the community endpoint at all: the System view, as before.
  await page.route('**/api/community', (r) => json(r, { error: 'not found' }, 404))
  await page.goto('/')
  await expect(page.getByRole('heading', { level: 1, name: 'System' })).toBeVisible()
})

/** Signs in from the Holders landing (the Terms agreed before: straight to the wallet, then the signature). */
async function signInOnHolders(page: Page) {
  await page.getByRole('region', { name: 'For MATRIOSHKA holders' }).getByRole('button', { name: 'Connect wallet' }).click()
  await expect(page.getByRole('region', { name: 'Your wallet' }).locator('[data-k=signed-in]')).toBeVisible()
}

/** What signed-in holders see elsewhere, following the mocked session: Ask's state and the bell's inbox. */
async function holderSurfaces(page: Page, st: State) {
  await page.route('**/api/community/ask', (r) => json(r, st.me ? af.ready(Date.now()) : af.signedOut(Date.now())))
  await page.route('**/api/community/watch/inbox**', (r) => (st.me ? json(r, wf.inbox(Date.now())) : json(r, { error: 'Sign in with your wallet first.', code: 'signed_out' }, 401)))
}

/** A mark in the page that a reload would wipe. */
const mark = (page: Page) => page.evaluate(() => ((window as unknown as { __kept: number }).__kept = 1))
const kept = (page: Page) => page.evaluate(() => (window as unknown as { __kept?: number }).__kept === 1)

test('the wallet chip follows the session: Sign in until signed in (connecting alone isn’t), then the wallet’s MATRIOSHKA and SOL on every page and after a reload; its menu signs out', async ({ page }) => {
  const st = state()
  await mockWallet(page, st)
  await mock(page, st)
  await page.goto('/#/braincam')
  const chip = page.getByTestId('wallet-chip')
  await expect(chip).toHaveText('Sign in')
  expect(st.rpc, 'signed out, nothing read').toEqual([])
  await chip.click()
  await expect(page).toHaveURL(/#\/holders\/stake$/)
  // Connected to stake, not signed in: still "Sign in".
  await connect(page)
  await expect(chip).toHaveText('Sign in')
  await page.locator('[data-k=strip-signin]').click()
  // The wallet account itself isn't in the mocked chain: 0 SOL.
  await expect(chip).toHaveText('420,000 MATRIOSHKA · 0 SOL')
  await expect(chip).toHaveAttribute('title', /^Your wallet \S+…\S+$/)
  await page.goto('/#/markets')
  await expect(chip).toHaveText('420,000 MATRIOSHKA · 0 SOL')
  // Found again after a reload (the session), without a prompt.
  await page.reload()
  await expect(chip).toHaveText('420,000 MATRIOSHKA · 0 SOL')
  expect(st.signed, 'one signature: the sign-in; the chip asks for none').toHaveLength(1)
  await noOverflow(page)
  // Its menu: who, a way to the stake, sign out.
  await chip.click()
  const menu = page.getByTestId('wallet-menu')
  await expect(menu).toContainText(`Signed in as ${WALLET.slice(0, 4)}…${WALLET.slice(-4)}`)
  await expect(menu.getByRole('link', { name: 'Your stake' })).toHaveAttribute('href', '#/holders/stake')
  await page.keyboard.press('Escape')
  await expect(menu).toHaveCount(0)
  await expect(chip).toBeFocused()
  await chip.click()
  await menu.getByRole('button', { name: 'Sign out' }).click()
  await expect(chip).toHaveText('Sign in')
  expect(st.posts.map((p) => p.path)).toEqual(['/login', '/logout'])
  await page.reload()
  await expect(chip).toHaveText('Sign in')
})

test('signing out on the Holders page signs out everywhere at once: the header’s chip, the bell and Ask, without a reload', async ({ page }) => {
  const st = state()
  await mockWallet(page, st)
  await mock(page, st)
  await holderSurfaces(page, st)
  await page.goto('/#/holders')
  await mark(page)
  await signInOnHolders(page)
  const chip = page.getByTestId('wallet-chip')
  // Signing in shows everywhere at once too.
  await expect(chip).toHaveText('420,000 MATRIOSHKA · 0 SOL')
  await expect(page.getByTestId('watch-bell')).toBeVisible()
  await page.getByTestId('ask-button').click()
  const ask = page.getByTestId('ask-panel')
  await expect(ask.getByTestId('ask-box')).toBeVisible({ timeout: 20_000 })
  await ask.getByRole('button', { name: /^Close/ }).click()
  await expect(ask).toBeHidden()

  await page.getByRole('region', { name: 'Your wallet' }).getByRole('button', { name: 'Sign out' }).click()
  await expect(page.getByRole('region', { name: 'For MATRIOSHKA holders' })).toBeVisible()
  await expect(chip).toHaveText('Sign in')
  await expect(page.getByTestId('watch-bell')).toHaveCount(0)
  await page.getByTestId('ask-button').click()
  await expect(ask.getByTestId('ask-state')).toHaveAttribute('data-state', 'signed_out')
  await expect(ask.getByTestId('ask-box')).toHaveCount(0)
  expect(await kept(page), 'no reload').toBe(true)
  expect(st.posts.map((p) => p.path)).toEqual(['/login', '/logout'])
})

test('signing out from the header’s chip: the Holders page follows at once, and the wallet disconnects', async ({ page }) => {
  const st = state()
  await mockWallet(page, st)
  await mock(page, st)
  await page.goto('/#/holders')
  await mark(page)
  await signInOnHolders(page)
  const chip = page.getByTestId('wallet-chip')
  await expect(chip).toHaveText('420,000 MATRIOSHKA · 0 SOL')
  await expect(page.locator('[data-k=session-chip]')).toBeVisible()
  await chip.click()
  await page.getByTestId('wallet-menu').getByRole('button', { name: 'Sign out' }).click()
  const landing = page.getByRole('region', { name: 'For MATRIOSHKA holders' })
  await expect(landing).toBeVisible()
  await expect(page.getByRole('region', { name: 'Your wallet' })).toHaveCount(0)
  await expect(page.locator('[data-k=session-chip]')).toHaveCount(0)
  await expect(landing.getByRole('button', { name: 'Connect wallet' }), 'the wallet disconnected too').toBeVisible()
  await expect(chip).toHaveText('Sign in')
  expect(await kept(page), 'no reload').toBe(true)
  expect(st.posts.map((p) => p.path)).toEqual(['/login', '/logout'])
  // And it isn't reconnected on the next visit.
  await page.reload()
  await expect(landing.getByRole('button', { name: 'Connect wallet' })).toBeVisible()
})

test('two tabs: signing in or out in one shows in the other at once, without a reload', async ({ context }) => {
  const st = state()
  const one = await context.newPage()
  const two = await context.newPage()
  for (const p of [one, two]) {
    await mockWallet(p, st)
    await mock(p, st)
    await holderSurfaces(p, st)
  }
  await one.goto('/#/holders')
  await two.goto('/#/holders')
  await mark(two)
  const chipTwo = two.getByTestId('wallet-chip')
  await expect(chipTwo).toHaveText('Sign in')
  await signInOnHolders(one)
  await expect(chipTwo).toHaveText('420,000 MATRIOSHKA · 0 SOL')
  await expect(two.getByRole('region', { name: 'Your wallet' }).locator('[data-k=signed-in]')).toBeVisible()
  await expect(two.getByTestId('watch-bell')).toBeVisible()
  // Out in the first tab: the second follows, its Holders page and its header.
  await one.getByRole('region', { name: 'Your wallet' }).getByRole('button', { name: 'Sign out' }).click()
  await expect(chipTwo).toHaveText('Sign in')
  await expect(two.getByRole('region', { name: 'For MATRIOSHKA holders' })).toBeVisible()
  await expect(two.getByTestId('watch-bell')).toHaveCount(0)
  expect(await kept(two), 'no reload').toBe(true)
})

test('a session the brain ended (a holder route answers 401): the chip and the Holders page notice at once', async ({ page }) => {
  const st = state({ me: cf.meStaked(WALLET, Date.now()) })
  await mock(page, st)
  await page.goto('/#/holders')
  const chip = page.getByTestId('wallet-chip')
  await expect(chip).toHaveText('420,000 MATRIOSHKA · 0 SOL')
  await expect(page.getByRole('region', { name: 'Your wallet' }).locator('[data-k=signed-in]')).toBeVisible()
  // Expired on the brain; the next holder request (a vote) is refused.
  st.me = null
  await page.getByRole('region', { name: 'Candidates', exact: true }).getByRole('button', { name: /^Vote for: Do tokens that reach PumpSwap/ }).click()
  await expect(chip).toHaveText('Sign in')
  await expect(page.getByRole('region', { name: 'For MATRIOSHKA holders' })).toBeVisible()
  await expect(page.getByRole('region', { name: 'Your wallet' })).toHaveCount(0)
})

const OTHER = '9xQeWvG816bUx9EPjHmaT23yvVM2ZWbrrpZb9PusVFin'
const short4 = (w: string) => `${w.slice(0, 4)}…${w.slice(-4)}`

test('a sign-out the brain didn’t get (its logout failed): still signed in everywhere, and said so in the chip and on Holders (review F1)', async ({ page }) => {
  const st = state()
  await mockWallet(page, st)
  await mock(page, st)
  let fail = true
  await page.route('**/api/community/logout', (r) => (fail ? json(r, { error: 'unavailable' }, 500) : r.fallback()))
  await page.goto('/#/holders')
  await signInOnHolders(page)
  const chip = page.getByTestId('wallet-chip')
  await expect(chip).toHaveText('420,000 MATRIOSHKA · 0 SOL')
  await chip.click()
  const menu = page.getByTestId('wallet-menu')
  await menu.getByRole('button', { name: 'Sign out' }).click()
  await expect(menu.getByRole('alert')).toHaveText('Couldn’t sign out. Try again.')
  await expect(chip).toHaveText('420,000 MATRIOSHKA · 0 SOL')
  const you = page.getByRole('region', { name: 'Your wallet' })
  await expect(you.locator('[data-k=signed-in]')).toBeVisible()
  await expect(you.getByRole('button', { name: /^Disconnect/ }), 'the wallet stays connected').toBeVisible()
  await page.keyboard.press('Escape')
  // From the Holders page: the same, said in its own panel.
  await you.getByRole('button', { name: 'Sign out' }).click()
  await expect(you.getByRole('alert')).toContainText('Couldn’t sign out. Try again.')
  await expect(chip).toHaveText('420,000 MATRIOSHKA · 0 SOL')
  // Once the brain answers, it signs out.
  fail = false
  await you.getByRole('button', { name: 'Sign out' }).click()
  await expect(page.getByRole('region', { name: 'For MATRIOSHKA holders' })).toBeVisible()
  await expect(chip).toHaveText('Sign in')
})

test('the first session read failing: the chip says Checking…, not Sign in, and reads again by itself (review F6)', async ({ page }) => {
  const st = state({ me: cf.meStaked(WALLET, Date.now()) })
  await mock(page, st)
  let fails = 2
  await page.route('**/api/community/me', (r) => (fails-- > 0 ? json(r, { error: 'busy' }, 503) : r.fallback()))
  await page.goto('/#/markets')
  const chip = page.getByTestId('wallet-chip')
  await expect(chip).toHaveText('Checking…')
  await expect(chip).toHaveText('420,000 MATRIOSHKA · 0 SOL', { timeout: 15_000 })
  expect(fails, 'two failures, then the answer').toBeLessThan(0)
})

test('the chip’s menu closes on any change of session and doesn’t come back by itself; a balance failure stays with its wallet (review F13, F8)', async ({ page }) => {
  const st = state({ me: cf.meStaked(WALLET, Date.now()) })
  await mock(page, st)
  let hold: (() => void) | null = null
  // This wallet's balance can't be read; the other wallet's read hangs.
  await page.route(RPC, async (route) => {
    const r = route.request().postDataJSON() as { id: number; params: string[][] }
    if (r.params[0][0] === OTHER) {
      await new Promise<void>((done) => (hold = done))
      return json(route, { jsonrpc: '2.0', id: r.id, error: { code: -32000, message: 'late' } })
    }
    return json(route, { jsonrpc: '2.0', id: r.id, error: { code: -32000, message: 'unavailable' } })
  })
  await page.goto('/#/markets')
  const chip = page.getByTestId('wallet-chip')
  await expect(chip).toHaveText('balance unavailable')
  await chip.click()
  const menu = page.getByTestId('wallet-menu')
  await expect(menu).toBeVisible()
  await fromAnotherTab(page, { kind: 'out', by: 'server' })
  await expect(chip).toHaveText('Sign in')
  await expect(menu).toHaveCount(0)
  await fromAnotherTab(page, { kind: 'in', wallet: OTHER })
  // The new wallet's read is still out: "reading…", never the last wallet's failure; the menu stays shut.
  await expect(chip).toHaveText('reading…')
  await expect(chip).toHaveAttribute('aria-expanded', 'false')
  await expect(menu).toHaveCount(0)
  ;(hold as (() => void) | null)?.()
})

test('another wallet signed in elsewhere: the Holders page shows that wallet, never the last one’s weight or vote (review F4, F5)', async ({ page }) => {
  const st = state({ me: cf.meStaked(WALLET, Date.now()) })
  await mock(page, st)
  await page.goto('/#/holders')
  const you = page.getByRole('region', { name: 'Your wallet' })
  await expect(you.locator('[data-k=signed-in]')).toContainText(`Signed in as ${short4(WALLET)}`)
  await mark(page)
  // Another tab signs in as another wallet (the brain now answers for it).
  st.me = { ...cf.meStaked(OTHER, Date.now()), weight_this_round: 0, weight_next_round: 0, stakes: [] }
  await fromAnotherTab(page, { kind: 'in', wallet: OTHER })
  await expect(you.locator('[data-k=signed-in]')).toContainText(`Signed in as ${short4(OTHER)}`)
  await expect(you.locator('[data-k=weight-this]')).toContainText('0')
  await expect(page.getByTestId('wallet-chip')).toHaveAttribute('title', `Your wallet ${short4(OTHER)}`)
  expect(await kept(page), 'no reload').toBe(true)
})

test('the footer links the Terms of Service and the Privacy Policy on every page while community voting is on', async ({ page }) => {
  const st = state()
  await mock(page, st)
  for (const [hash, h1] of [
    ['#/holders', 'Holders'],
    ['#/', 'System'],
    ['#/markets', 'Markets'],
  ]) {
    await page.goto(`/${hash}`)
    await expect(page.getByRole('heading', { level: 1, name: h1 })).toBeVisible()
    const legal = page.locator('footer').getByRole('navigation', { name: 'Legal' })
    await expect(legal.getByRole('link', { name: 'Terms of Service' })).toHaveAttribute('href', 'https://metavert.io/terms-of-service')
    await expect(legal.getByRole('link', { name: 'Privacy Policy' })).toHaveAttribute('href', 'https://metavert.io/privacy-policy')
    await expect(legal.getByRole('link', { name: 'Terms of Service' })).toHaveAttribute('target', '_blank')
    await noOverflow(page)
  }
  // Off: upstream's footer, no legal links.
  st.community = cf.communityOff
  await page.reload()
  await expect(page.getByRole('heading', { level: 1, name: 'Markets' })).toBeVisible()
  await expect(page.getByRole('navigation', { name: 'Views' }).getByRole('link', { name: 'Holders', exact: true })).toHaveCount(0)
  await expect(page.locator('footer [data-k=legal]')).toHaveCount(0)
})

test('signed out: the round, the candidates, then the rules and disclosures on About; nothing is read from Solana', async ({ page }) => {
  const st = state()
  await mock(page, st)
  await page.goto('/#/community')
  const round = page.getByRole('region', { name: 'This round', exact: true })
  await expect(round).toContainText('Round 412')
  await expect(round.locator('[data-k=countdown]')).toHaveText(/^03:1\d:\d\d$/)
  await expect(round.locator('[data-k=snapshot]')).toContainText('389,214,567')
  await expect(round.locator('[data-k=snapshot]')).toContainText('18.42M')
  await expect(round.locator('[data-k=quorum]')).toContainText('Met: the winner will be researched')
  await expect(round.locator('[data-k=quorum]')).toContainText("4.42M of 921,000 weight needed (5% of the snapshot's 18.42M total weight)")

  const cands = page.getByRole('region', { name: 'Candidates', exact: true })
  const rows = cands.locator('li[data-candidate]')
  await expect(rows).toHaveCount(5)
  await expect(rows.first()).toContainText('Leading')
  await expect(rows.first().locator('[data-k=weight]')).toHaveText('2.15M · 49% · 9 voters')
  await expect(rows.nth(1)).toContainText('Holder question · 7xKp…3fQa')
  await expect(cands.getByRole('meter').first()).toHaveAttribute('aria-valuenow', '49')
  await expect(cands.locator('[data-k=vote-gate]')).toHaveText('Sign in with your wallet to vote.')
  await expect(cands.getByRole('button', { name: /^Vote for/ })).toHaveCount(5)
  for (const b of await cands.getByRole('button', { name: /^Vote for/ }).all()) await expect(b).toBeDisabled()

  // The landing takes the place of the wallet panel; no question box or film until signed in.
  await expect(page.getByRole('region', { name: 'For MATRIOSHKA holders' })).toBeVisible()
  await expect(page.locator('[data-k=how] li')).toHaveCount(3)
  await expect(page.getByRole('region', { name: 'Your wallet' })).toHaveCount(0)
  await expect(page.getByRole('region', { name: 'Ask a question' })).toHaveCount(0)
  await expect(page.getByRole('region', { name: 'Holder preview' })).toHaveCount(0)
  await expect(page.getByRole('region', { name: 'The rules' })).toHaveCount(0)

  await page.getByRole('navigation', { name: 'Holders sections' }).getByRole('link', { name: 'About' }).click()
  await expect(page).toHaveURL(/#\/holders\/about$/)
  await expect(page.locator('[data-k=film-locked]')).toBeVisible()
  const rules = page.getByRole('region', { name: 'The rules' }).locator('[data-k=rules] li')
  await expect(rules).toHaveCount(8)
  await expect(rules.last()).toContainText(cf.TREASURY_RULE)
  const disc = page.getByRole('region', { name: 'Disclosures' })
  for (const d of DISCLOSURES) await expect(disc.getByText(d, { exact: true })).toBeVisible()
  await expect(disc.locator('[data-k=addresses]')).toContainText('Token-2022')
  await expect(disc.getByRole('link', { name: 'STAK…N2GH' })).toHaveAttribute('href', `https://explorer.solana.com/address/${STAKE_PROGRAM}`)
  expect(st.rpc, 'a visitor without a wallet causes no Solana requests').toEqual([])
  await noOverflow(page)
})

test('the treasury disclosure: address on Solscan, its holding, what it never does', async ({ page }) => {
  const st = state()
  await mock(page, st)
  await page.goto('/#/holders/about/disclosures')
  const t = page.getByRole('region', { name: "The site's treasury" })
  await t.scrollIntoViewIfNeeded()
  await expect(t.getByRole('link', { name: '3EKk…ezeL on Solscan' })).toHaveAttribute('href', solscan(cf.TREASURY, 'mainnet'))
  await expect(t.locator('[data-k=treasury-holding]')).toHaveText('Holds 20,000,000 MATRIOSHKA')
  for (const s of TREASURY_SENTENCES) await expect(t.getByText(s, { exact: true })).toBeVisible()
  await noOverflow(page)
  await t.screenshot({ path: test.info().outputPath('treasury.png') })

  // The holding unreadable, and the older shape (an address alone).
  st.community = { ...cf.community(Date.now()), treasury: { address: cf.TREASURY, holding: null } }
  await page.reload()
  await expect(page.locator('[data-k=treasury-holding]')).toHaveText('Holds unavailable')
  st.community = { ...cf.community(Date.now()), treasury: cf.TREASURY }
  await page.reload()
  await expect(page.locator('[data-k=treasury-holding]')).toHaveText('Holds unavailable')
  await expect(page.locator('[data-k=treasury-link]')).toBeVisible()
  await noOverflow(page)
})

test('sign in: Connect wallet, then the wallet signs the brain’s exact message (with the Terms line); to #/holders, signed in; sign out', async ({ page }) => {
  const st = state()
  await mockWallet(page, st)
  await mock(page, st)
  await page.goto('/#/community')
  const landing = page.getByRole('region', { name: 'For MATRIOSHKA holders' })
  await expect(landing).toContainText('not a transaction, and free')
  // Agreed before in this browser: straight to the one wallet, then the sign-in at once.
  await landing.getByRole('button', { name: 'Connect wallet' }).click()
  const you = page.getByRole('region', { name: 'Your wallet' })
  await expect(you.locator('[data-k=signed-in]')).toContainText(`Signed in as ${WALLET.slice(0, 4)}…${WALLET.slice(-4)}`)
  await expect(page).toHaveURL(/#\/holders$/)
  await expect(landing).toHaveCount(0)
  // The wallet signed exactly the brain's message, Terms line included; the login carried a signature that verified (or the mock refuses it).
  expect(st.issued?.message).toContain(`${WALLET}\n`)
  expect(st.issued?.message).toContain(`costs nothing. ${TERMS_LINE}\n\nURI: `)
  expect(st.signed).toEqual([st.issued?.message])
  expect(st.posts.map((p) => p.path)).toEqual(['/login'])
  expect(st.posts[0].type).toContain('application/json')
  expect(Object.keys(st.posts[0].body).sort()).toEqual(['nonce', 'signature', 'wallet'])
  await expect(you.locator('[data-k=weight-this]')).toContainText('1.38M')
  await expect(you.locator('[data-k=weight-next]')).toContainText('1.38M')
  await expect(you.locator('[data-k=holding]')).toHaveText('420,000 MATRIOSHKA')
  await expect(you.locator('[data-k=staked]')).toHaveText('900,000 MATRIOSHKA')
  await noOverflow(page)
  await you.getByRole('button', { name: 'Sign out' }).click()
  await expect(landing).toBeVisible()
  await expect(you).toHaveCount(0)
  expect(st.posts.map((p) => p.path)).toEqual(['/login', '/logout'])
})

test('a sign-in message without the Terms line is never signed', async ({ page }) => {
  const st = state()
  await mockWallet(page, st)
  await mock(page, st)
  await page.route('**/api/community/nonce**', async (route) => {
    const n = cf.nonce(new URL(route.request().url()).searchParams.get('wallet') ?? '', Date.now())
    st.issued = { nonce: n.nonce, message: n.message.replace(` ${TERMS_LINE}`, '') }
    return json(route, { ...n, message: st.issued.message })
  })
  await page.goto('/#/holders')
  const landing = page.getByRole('region', { name: 'For MATRIOSHKA holders' })
  await landing.getByRole('button', { name: 'Connect wallet' }).click()
  await expect(landing.getByRole('alert')).toContainText('doesn’t include the Terms of Service line')
  expect(st.signed).toEqual([])
  expect(st.posts).toEqual([])
  await expect(landing.getByRole('button', { name: 'Sign in' })).toBeVisible()
})

test('the landing: who it is for, the contract address exactly as the brain gives it, how it works; nothing about price', async ({ page }) => {
  const st = state({ agreed: false })
  await mock(page, st)
  await page.context().grantPermissions(['clipboard-read', 'clipboard-write'])
  await page.goto('/#/holders')
  const landing = page.getByRole('region', { name: 'For MATRIOSHKA holders' })
  await expect(landing.getByRole('heading', { name: 'Choose what the brain researches next' })).toBeVisible()
  await expect(landing.locator('[data-k=landing-line]')).toHaveText([
    'Holders stake MATRIOSHKA to vote on what Matrioshka-brain researches next, ask it questions, and read the memos it writes.',
    'Every number in those memos is backed by evidence the brain has stored.',
  ])
  await expect(landing.getByRole('button', { name: 'Connect wallet' })).toBeVisible()
  // The contract address: the real CA, in full, as the API gives it.
  const ca = landing.getByRole('group', { name: 'The MATRIOSHKA token this site works with' })
  await expect(ca.locator('[data-k=mint]')).toHaveText(cf.MAINNET_CA)
  expect(st.community.enabled && st.community.mint).toBe(cf.MAINNET_CA)
  expect(await ca.locator('[data-k=mint]').evaluate((e) => getComputedStyle(e).fontFamily)).toMatch(/mono/i)
  await expect(ca.getByRole('link', { name: 'Solscan' })).toHaveAttribute('href', `https://solscan.io/token/${cf.MAINNET_CA}`)
  await expect(ca.locator('[data-k=contract-warning]')).toHaveText('Check the address: tokens with the same name at other addresses don’t count here.')
  await shot(page, 'landing', false)
  await ca.getByRole('button', { name: 'Copy' }).click()
  await expect(ca.getByRole('button', { name: 'Copied' })).toBeVisible()
  expect(await page.evaluate(() => navigator.clipboard.readText())).toBe(cf.MAINNET_CA)
  // How it works: three steps.
  await expect(landing.locator('[data-k=how] li')).toHaveCount(3)
  await expect(landing.locator('[data-k=how] [data-k=step]')).toHaveText(['Stake', 'Vote', 'Research memo'])
  await expect(landing).not.toContainText(/price|\bbuy\b|\$/i)
  await noOverflow(page)
  // A quiet way to look around without connecting.
  await landing.getByRole('link', { name: 'Look around the brain first' }).click()
  await expect(page.getByRole('heading', { level: 1, name: 'System' })).toBeVisible()
  expect(st.rpc, 'looking around reads nothing from Solana').toEqual([])

  // Whatever mint the brain counts: a devnet brain's own.
  st.community = cf.communityDevnet(Date.now())
  await page.goto('/#/holders')
  await expect(page.locator('[data-k=mint]')).toHaveText(cf.DEVNET_MINT)
  await expect(page.locator('[data-k=solscan]')).toHaveAttribute('href', `https://solscan.io/token/${cf.DEVNET_MINT}?cluster=devnet`)
})

test('the clickwrap: Connect wallet asks first; Cancel stops; Agree and connect goes on, and is remembered', async ({ page }) => {
  const st = state({ agreed: false })
  await mockWallet(page, st)
  await mock(page, st)
  await page.goto('/#/holders')
  const landing = page.getByRole('region', { name: 'For MATRIOSHKA holders' })
  await landing.getByRole('button', { name: 'Connect wallet' }).click()
  const modal = page.getByRole('dialog', { name: 'Before you connect' })
  await expect(modal).toBeVisible()
  await expect(modal.locator('[data-k=clickwrap]')).toHaveText("By connecting your wallet, you agree to Metavert's Terms of Service.")
  const terms = modal.getByRole('link', { name: 'Terms of Service' })
  await expect(terms).toHaveAttribute('href', TERMS_URL)
  await expect(terms).toHaveAttribute('target', '_blank')
  await expect(modal.getByRole('link', { name: 'Privacy Policy' })).toHaveAttribute('href', PRIVACY_URL)
  await expect(modal.getByRole('button')).toHaveText(['Cancel', 'Agree and connect'])
  await expect(modal.getByRole('checkbox')).toHaveCount(0)
  await noOverflow(page)
  await shot(page, 'clickwrap', false)

  // Cancel: nothing connects, nothing is remembered.
  await modal.getByRole('button', { name: 'Cancel' }).click()
  await expect(modal).toBeHidden()
  await expect(landing.getByRole('button', { name: 'Connect wallet' })).toBeVisible()
  expect(await page.evaluate((k) => localStorage.getItem(k), agreementKey())).toBeNull()
  expect(st.signed).toEqual([])
  // Escape closes it too.
  await landing.getByRole('button', { name: 'Connect wallet' }).click()
  await expect(modal).toBeVisible()
  await page.keyboard.press('Escape')
  await expect(modal).toBeHidden()
  expect(st.signed).toEqual([])

  // Agree: remembered for this terms URL, then the wallet, then the sign-in.
  await landing.getByRole('button', { name: 'Connect wallet' }).click()
  await modal.getByRole('button', { name: 'Agree and connect' }).click()
  await expect(page.getByRole('region', { name: 'Your wallet' }).locator('[data-k=signed-in]')).toBeVisible()
  expect(await page.evaluate((k) => localStorage.getItem(k), agreementKey(TERMS_URL))).toMatch(/^\d{4}-\d\d-\d\dT/)
  expect(st.signed).toHaveLength(1)
  expect(st.signed[0]).toContain(TERMS_LINE)
  await expect(page).toHaveURL(/#\/holders$/)

  // Signed out and back: no modal this time, and the signed line is still there.
  await page.getByRole('region', { name: 'Your wallet' }).getByRole('button', { name: 'Sign out' }).click()
  await expect(landing).toBeVisible()
  await expect(landing.getByRole('button', { name: 'Connect wallet' }), 'signing out disconnects the wallet too').toBeVisible()
  await page.reload()
  await landing.getByRole('button', { name: 'Connect wallet' }).click()
  await expect(page.getByRole('region', { name: 'Your wallet' }).locator('[data-k=signed-in]')).toBeVisible()
  await expect(modal).toHaveCount(0)
  expect(st.signed).toHaveLength(2)
  expect(st.signed[1]).toContain(TERMS_LINE)
})

test('vote, then move the vote; the weights follow', async ({ page }) => {
  const st = state({ me: cf.meStaked(WALLET, Date.now()) })
  await mock(page, st)
  await page.goto('/#/community')
  const cands = page.getByRole('region', { name: 'Candidates', exact: true })
  await cands.getByRole('button', { name: /^Vote for: Do tokens that reach PumpSwap/ }).click()
  const second = cands.locator('li[data-candidate="2"]')
  await expect(second.locator('[data-k=my-vote]')).toHaveText('Your vote')
  await expect(second.locator('[data-k=weight]')).toHaveText('2.7M · 47% · 12 voters')
  await expect(cands.getByRole('button', { name: /^Move my vote to/ })).toHaveCount(4)
  await expect(page.getByRole('region', { name: 'Your wallet' }).locator('[data-k=vote]')).toContainText('Do tokens that reach PumpSwap')
  await cands.getByRole('button', { name: /^Move my vote to: Why did WIF/ }).click()
  await expect(cands.locator('li[data-candidate="3"] [data-k=my-vote]')).toBeVisible()
  await expect(second.locator('[data-k=weight]')).toHaveText('1.32M · 23% · 11 voters')
  expect(st.posts.map((p) => [p.path, p.body.candidate_id])).toEqual([
    ['/vote', 2],
    ['/vote', 3],
  ])
  await noOverflow(page)
})

test('who can’t vote: a stake made after the snapshot; the treasury wallet', async ({ page }) => {
  const st = state({ me: cf.meCantVote(WALLET) })
  await mock(page, st)
  await page.goto('/#/community')
  const cands = page.getByRole('region', { name: 'Candidates', exact: true })
  await expect(cands.locator('[data-k=vote-gate]')).toContainText('Your stake counts from round 413')
  for (const b of await cands.getByRole('button', { name: /^Vote for/ }).all()) await expect(b).toBeDisabled()
  const you = page.getByRole('region', { name: 'Your wallet' })
  await expect(you.locator('[data-k=weight-this]')).toContainText('0')
  await expect(you.locator('[data-k=weight-next]')).toContainText('150,000')
  await expect(you).toContainText('A stake made since this round opened counts from the next one.')
  await expect(page.getByRole('region', { name: 'Ask a question' }).getByRole('textbox')).toBeDisabled()

  st.me = cf.meTreasury(Date.now())
  await page.reload()
  await expect(cands.locator('[data-k=cant-vote]')).toHaveCount(5)
  await expect(cands.locator('[data-k=cant-vote]').first()).toHaveText("This wallet can't vote")
  await expect(cands.getByRole('button', { name: /^Vote for/ })).toHaveCount(0)
  await expect(cands.locator('[data-k=vote-gate]')).toHaveText("This wallet can't vote (the site’s treasury).")
  await noOverflow(page)
})

test('ask a question: checked here first, then by the brain', async ({ page }) => {
  const st = state({ me: cf.meStaked(WALLET, Date.now()) })
  await mock(page, st)
  await page.goto('/#/community')
  const ask = page.getByRole('region', { name: 'Ask a question' })
  const box = ask.getByRole('textbox', { name: 'Your question' })
  await box.fill('Is the volume on https://example.com real?')
  await ask.getByRole('button', { name: 'Submit question' }).click()
  await expect(ask.locator('[data-k=ask-result]')).toContainText('Links aren’t allowed in questions.')
  expect(st.posts).toEqual([])

  st.ask = { refused: 'it asks for a price prediction, not research.' }
  await box.fill('Will BONK double this week?')
  await expect(ask.locator('[data-k=chars]')).toHaveText('27 / 280')
  await ask.getByRole('button', { name: 'Submit question' }).click()
  await expect(ask.locator('[data-k=ask-result]')).toHaveText('Not added: it asks for a price prediction, not research.')

  const text = 'Do PumpSwap pools with deeper books keep their volume longer?'
  st.ask = { candidate: { id: 6, kind: 'question', title: text, detail: null, subject: null, submitted_by: '8SFq…WKwe', votes: { weight: 0, voters: 0 } } }
  await box.fill(text)
  await ask.getByRole('button', { name: 'Submit question' }).click()
  await expect(ask.locator('[data-k=ask-result]')).toHaveText('Added to this round’s candidates.')
  await expect(page.locator('li[data-candidate="6"]')).toContainText(text)
  expect(st.posts.map((p) => p.body)).toEqual([{ text: 'Will BONK double this week?' }, { text }])
  await noOverflow(page)
})

test('stake: explained before signing; the SDK’s transaction, Token-2022, goes to the wallet', async ({ page }) => {
  const st = state({ me: cf.meStaked(WALLET, Date.now()) })
  await mockWallet(page, st)
  await mock(page, st)
  await page.goto('/#/holders/stake')
  await connect(page)
  const t30 = tier(page, 30)
  await expect(t30.locator('[data-k=verified]')).toContainText('Checked on Solana: holds MATRIOSHKA, 30-day countdown')
  await expect(t30.locator('[data-k=my-stakes] li')).toHaveCount(1)
  await expect(t30.locator('[data-k=my-stakes] li').first()).toContainText('250,000 MATRIOSHKA')
  await expect(t30.locator('[data-k=my-stakes] li').first()).toContainText('Voting now · 1.5×')
  await expect(t30.locator('[data-k=tier-weight]')).toHaveText('1.5×')

  await t30.getByRole('textbox').fill('1,000')
  await t30.getByRole('button', { name: 'Stake…' }).click()
  const dialog = page.getByRole('dialog', { name: 'Stake 1,000 MATRIOSHKA in the 30-day pool' })
  await expect(dialog).toContainText('This site never holds them.')
  await expect(dialog).toContainText('Votes with 1.5× weight from the next round')
  await expect(dialog).toContainText('a 30-day countdown runs, the stake stops voting')
  await expect(dialog).toContainText('Nothing pays stakers: there are no rewards.')
  await expect(dialog.locator('[data-network=mainnet]')).toBeVisible()
  expect(await sent(page), 'nothing is signed before the holder presses Sign').toHaveLength(0)
  await noOverflow(page)
  await dialog.getByRole('button', { name: 'Sign with Test Wallet' }).click()

  const result = page.locator('[data-k=stake-result]')
  await expect(result).toHaveAttribute('data-status', 'confirmed')
  await expect(result).toContainText('Stake 1,000 MATRIOSHKA in the 30-day pool: confirmed.')
  await expect(result.getByRole('link')).toHaveAttribute('href', `https://explorer.solana.com/tx/${SIGNATURE}`)
  const txs = await sent(page)
  expect(txs).toHaveLength(1)
  const { tx, accounts, data } = ixOf(txs[0], STAKE_PROGRAM)
  expect(tx.message.staticAccountKeys[0].toBase58(), 'the holder pays').toBe(WALLET)
  expect(tx.message.header.numRequiredSignatures).toBe(1)
  expect([...data.subarray(0, 8)]).toEqual([...DISCRIMINATORS.stake])
  expect(data.readUInt32LE(8), 'the first free nonce in that pool').toBe(1)
  expect(data.readBigUInt64LE(12)).toBe(1_000_000_000n)
  expect(data.readBigUInt64LE(20), "the pool's 1 s term: the lock is the countdown").toBe(1n)
  expect(accounts[0]).toBe(cf.POOL30)
  expect(accounts[1]).toBe(stakeEntryAddress(cf.POOL30, WALLET, 1))
  expect(accounts[2]).toBe(ataAddress(WALLET, cf.MINT))
  expect(accounts[7]).toBe(cf.MINT)
  expect(accounts[10]).toBe(TOKEN_2022)
  expect(st.rpc).toContain('getLatestBlockhash')
  expect(st.rpc).toContain('getSignatureStatuses')
  expect(st.rpc.filter((m) => m === 'getMultipleAccounts').length, 'the stakes are read again after it lands').toBeGreaterThanOrEqual(2)
  await expect(page.getByRole('dialog')).toHaveCount(0)
  await noOverflow(page)
})

test('each pool: your stake, the whole pool and your share, from Solana once connected; unstaking stakes apart', async ({ page }) => {
  const now = Date.now()
  // The brain's totals are a minute old: the 90-day pool's still says 0.
  const community = cf.community(now)
  community.pools = community.pools.map((p) => (p.days === 90 ? { ...p, total_staked: 0 } : p))
  const st = state({ me: null, community })
  await mockWallet(page, st)
  await mock(page, st)
  await page.goto('/#/holders/stake')
  const stats = (days: number) => tier(page, days).locator('[data-k=pool-stats]')

  // Signed out: only the pool's total, as the brain has it.
  await expect(tier(page, 30).getByRole('heading', { name: '30-day pool' })).toBeVisible()
  await expect(tier(page, 30)).toContainText('Unstaking takes 30 days')
  await expect(stats(30).locator('[data-k=pool-total]')).toHaveText('4,900,000 MATRIOSHKA')
  await expect(stats(30).locator('[data-k=mine]')).toHaveCount(0)
  await expect(stats(30).locator('[data-k=share]')).toHaveCount(0)

  // Connected: the wallet's stakes and every total read from Solana.
  await connect(page)
  await expect(stats(30).locator('[data-k=mine]')).toHaveText('250,000 MATRIOSHKA')
  await expect(stats(30).locator('[data-k=pool-total]')).toHaveText('4,900,000 MATRIOSHKA')
  await expect(stats(30).locator('[data-k=share]')).toHaveText('5.1% of the pool')
  await expect(stats(90).locator('[data-k=mine]')).toHaveText('500,000 MATRIOSHKA')
  await expect(stats(90).locator('[data-k=pool-total]'), "Solana's total, not the brain's stale one").toHaveText('5,100,000 MATRIOSHKA')
  await expect(stats(90).locator('[data-k=share]')).toHaveText('9.8% of the pool')
  await expect(tier(page, 90).locator('[data-k=share-bar] > div')).toHaveAttribute('style', /width: 9\.8\d*%/)
  // The 7-day stakes are all unstaking: none in the pool's total, said so.
  await expect(stats(7).locator('[data-k=mine]')).toHaveText('None')
  await expect(stats(7).locator('[data-k=share]')).toHaveCount(0)
  await expect(tier(page, 7).locator('[data-k=unstaking-note]')).toHaveText('Plus 150,000 MATRIOSHKA of yours unstaking: no longer voting, so not in the pool’s total.')
  await expect(tier(page, 30).locator('[data-k=unstaking-note]')).toHaveCount(0)
  await noOverflow(page)
  const dir = process.env.COMMUNITY_SHOTS ?? test.info().outputPath()
  await page.getByRole('region', { name: 'Staking' }).screenshot({ path: `${dir}/community-pool-cards-${test.info().project.name}.png` })
})

test('signed in without the wallet connected: your stake and share from the brain', async ({ page }) => {
  const st = state({ me: cf.meStaked(WALLET, Date.now()) })
  await mock(page, st)
  await page.goto('/#/holders/stake')
  const t90 = tier(page, 90)
  await expect(t90.locator('[data-k=mine]')).toHaveText('500,000 MATRIOSHKA')
  await expect(t90.locator('[data-k=pool-total]')).toHaveText('5,100,000 MATRIOSHKA')
  await expect(t90.locator('[data-k=share]')).toHaveText('9.8% of the pool')
  await expect(t90.locator('[data-k=my-stakes] li').first()).toContainText('Voting now')
  await expect(t90).toContainText('Connect your wallet to unstake or withdraw these.')
  await expect(tier(page, 7).locator('[data-k=unstaking-note]')).toContainText('Plus 150,000 MATRIOSHKA of yours unstaking')
})

test('the wallet reconnects by itself after a reload; after Disconnect it stays disconnected', async ({ page }) => {
  const st = state({ me: cf.meStaked(WALLET, Date.now()) })
  await mockWallet(page, st)
  await mock(page, st)
  await page.goto('/#/holders/stake')
  const staking = page.getByRole('region', { name: 'Staking' })
  await connect(page)

  await page.reload()
  await expect(staking.locator('[data-k=balance]'), 'connected again without a click').toContainText('420,000 MATRIOSHKA')
  await expect(staking.getByRole('button', { name: 'Connect wallet' })).toHaveCount(0)
  await expect(tier(page, 30).getByRole('button', { name: 'Stake…' })).toBeEnabled()
  expect(st.signed, 'reconnecting asks for no signature').toHaveLength(0)

  // Disconnect from the Vote tab's wallet panel, then back to Stake.
  await page.getByRole('navigation', { name: 'Holders sections' }).getByRole('link', { name: /^Vote/ }).click()
  await page.getByRole('region', { name: 'Your wallet' }).getByRole('button', { name: /^Disconnect/ }).click()
  await page.getByRole('navigation', { name: 'Holders sections' }).getByRole('link', { name: 'Stake', exact: true }).click()
  await expect(staking.getByRole('button', { name: 'Connect wallet' })).toBeVisible()
  await page.reload()
  await expect(staking).toBeVisible()
  await expect(staking.getByRole('button', { name: 'Connect wallet' }), 'a wallet the holder disconnected stays disconnected').toBeVisible()
  await expect(staking.locator('[data-k=balance]')).toHaveCount(0)
})

test('start the countdown, then withdraw an unlocked stake', async ({ page }) => {
  const st = state({ me: cf.meStaked(WALLET, Date.now()) })
  await mockWallet(page, st)
  await mock(page, st)
  await page.goto('/#/holders/stake')
  await connect(page)

  await tier(page, 30).getByRole('button', { name: 'Start unstaking' }).click()
  const req = page.getByRole('dialog', { name: 'Start the 30-day countdown' })
  await expect(req).toContainText('Starts unstaking your 250,000 MATRIOSHKA in the 30-day pool. No tokens move now.')
  await expect(req).toContainText('The stake stops voting from the next round. The countdown can’t be stopped')
  await expect(req).toContainText(/You can withdraw from about .+, 30 days from now\./)
  await req.getByRole('button', { name: 'Sign with Test Wallet' }).click()
  await expect(page.locator('[data-k=stake-result]')).toHaveAttribute('data-status', 'confirmed')
  const r = ixOf((await sent(page))[0], STAKE_PROGRAM)
  expect([...r.data]).toEqual([...DISCRIMINATORS.request_unstake])
  expect(r.accounts).toEqual([cf.POOL30, stakeEntryAddress(cf.POOL30, WALLET, 0), WALLET])

  const t7 = tier(page, 7)
  const rows = t7.locator('[data-k=my-stakes] li')
  await expect(rows).toHaveCount(2)
  await expect(rows.nth(0)).toHaveAttribute('data-stake', 'countdown')
  await expect(rows.nth(0)).toContainText(/Unstaking: unlocks .+ \(in 3 d 2\d h\); no longer voting/)
  await expect(rows.nth(1)).toHaveAttribute('data-stake', 'unlocked')
  await rows.nth(1).getByRole('button', { name: 'Withdraw' }).click()
  const un = page.getByRole('dialog', { name: 'Withdraw 50,000 MATRIOSHKA' })
  await expect(un).toContainText('Returns 50,000 MATRIOSHKA from the 7-day pool to your wallet.')
  await un.getByRole('button', { name: 'Sign with Test Wallet' }).click()
  await expect(page.locator('[data-k=stake-result]')).toContainText('Withdraw 50,000 MATRIOSHKA: confirmed.')
  const txs = await sent(page)
  expect(txs).toHaveLength(2)
  const ata = ixOf(txs[1], ATA_PROGRAM)
  expect([...ata.data]).toEqual([1])
  const u = ixOf(txs[1], STAKE_PROGRAM)
  expect([...u.data]).toEqual([...DISCRIMINATORS.unstake, 1, 1])
  expect(u.accounts[1]).toBe(stakeEntryAddress(cf.POOL7, WALLET, 1))
  expect(u.accounts[4]).toBe(ataAddress(WALLET, cf.MINT))
  expect(u.accounts[9]).toBe(TOKEN_2022)
  await noOverflow(page)
})

test('refusals: more than the wallet holds, a wallet that says no, a pool that isn’t ours', async ({ page }) => {
  const now = Date.now()
  const st = state({ me: cf.meStaked(WALLET, now), chain: cf.chain(WALLET, now, [...cf.POOLS.slice(0, 2), { days: 90, address: cf.POOL90, mint: cf.TREASURY }]) })
  await mockWallet(page, st)
  await mock(page, st)
  await page.goto('/#/holders/stake')
  await connect(page)
  const t7 = tier(page, 7)
  await t7.getByRole('textbox').fill('500000')
  await t7.getByRole('button', { name: 'Stake…' }).click()
  await expect(t7.getByRole('alert')).toContainText('Your wallet has 420,000 MATRIOSHKA.')
  await t7.getByRole('button', { name: 'Max' }).click()
  await expect(t7.getByRole('textbox')).toHaveValue('420000')
  await t7.getByRole('button', { name: 'Stake…' }).click()
  await page.evaluate(() => ((window as unknown as { __walletReject: boolean }).__walletReject = true))
  const dialog = page.getByRole('dialog', { name: 'Stake 420,000 MATRIOSHKA in the 7-day pool' })
  await dialog.getByRole('button', { name: 'Sign with Test Wallet' }).click()
  await expect(page.getByRole('region', { name: 'Staking' }).getByRole('alert').last()).toContainText("Your wallet didn't send it: User rejected the request.")
  await expect(dialog).toBeVisible()
  await dialog.getByRole('button', { name: 'Cancel' }).click()
  await expect(page.getByRole('dialog')).toHaveCount(0)

  const t90 = tier(page, 90)
  await expect(t90).toContainText('This pool holds a different token.')
  await expect(t90.getByRole('button', { name: 'Stake…' })).toBeDisabled()
  expect(await sent(page)).toHaveLength(0)
  await noOverflow(page)
})

/** The top of the About tab, in order: the films, how it works (with what holders can do), the rules. */
const ABOUT_TOP = ['Holder preview', 'How it works', 'The rules']
async function topOrder(page: Page) {
  return page.locator('main section[aria-label]').evaluateAll((els) => els.slice(0, 3).map((e) => e.getAttribute('aria-label')))
}

test('About opens with the films: plays for holders; says what is missing otherwise; coming soon before an upload', async ({ page }) => {
  const st = state({ me: cf.meStaked(WALLET, Date.now()) })
  await mock(page, st)
  await page.goto('/#/holders/about')
  const film = page.locator('video[data-k=film]')
  await expect(film).toHaveAttribute('src', '/api/community/vision/file?t=fixture-token')
  await expect.poll(() => film.evaluate((v: HTMLVideoElement) => v.readyState), { message: 'the film loads' }).toBeGreaterThanOrEqual(1)
  await expect(film).toHaveAttribute('controlslist', 'nodownload')
  expect(await topOrder(page)).toEqual(ABOUT_TOP)
  // Full width: as wide as the page's content.
  const [fw, mw] = await page.evaluate(() => [document.querySelector('section[aria-label="Holder preview"]')!.getBoundingClientRect().width, document.querySelector('main')!.getBoundingClientRect().width])
  expect(fw).toBeGreaterThan(mw - 60)
  const can = page.getByRole('region', { name: 'How it works' })
  await expect(can.locator('[data-k=holders-can] li')).toHaveText([
    'Stake MATRIOSHKA in a 7-, 30- or 90-day pool to get voting weight (1×, 1.5× or 2×).',
    'Vote on what the brain researches each round.',
    'Ask the brain one research question per round.',
    'Read the memos it writes from the winners.',
    'Watch holder previews, with at least 100,000 MATRIOSHKA held or staked.',
  ])
  await expect(can.locator('[data-k=nothing-pays]')).toHaveText('Nothing pays stakers, and the brain never trades.')
  await noOverflow(page)

  // No film uploaded: a 404, or the brain's own answer before an upload (a good link, nothing to play).
  st.vision = null
  await page.reload()
  await expect(page.getByRole('region', { name: 'Holder preview' }).locator('[data-state=empty]')).toHaveText("The holders' preview film is coming soon.")
  await expect(page.locator('video')).toHaveCount(0)
  expect(await topOrder(page)).toEqual(ABOUT_TOP)
  st.vision = { ...cf.visionLink(Date.now()), available: false }
  await page.reload()
  await expect(page.getByRole('region', { name: 'Holder preview' }).locator('[data-state=empty]')).toHaveText("The holders' preview film is coming soon.")
  await expect(page.locator('video')).toHaveCount(0)
  await noOverflow(page)

  // Not eligible: what's needed, in one line; no player.
  st.vision = cf.visionLink(Date.now())
  st.me = cf.meSmall(WALLET)
  await page.reload()
  await expect(page.locator('[data-k=film-locked]')).toHaveText('The preview needs at least 100,000 MATRIOSHKA held or staked; this wallet has 20,000.')
  await expect(page.locator('video')).toHaveCount(0)
  expect(await topOrder(page)).toEqual(ABOUT_TOP)
  await noOverflow(page)
})

test('two films side by side, launch on the left, each titled with its title card; one not uploaded yet is left out', async ({ page }) => {
  const st = state({ me: cf.meStaked(WALLET, Date.now()), vision: cf.visionFilms(Date.now()) })
  await mock(page, st)
  await page.goto('/#/holders/about')
  const panel = page.getByRole('region', { name: 'Holder preview' })
  const films = panel.locator('video[data-k=film]')
  await expect(films).toHaveCount(2)
  await expect(films.nth(0)).toHaveAttribute('src', '/api/community/vision/file?film=launch&t=fixture-token')
  await expect(films.nth(1)).toHaveAttribute('src', '/api/community/vision/file?film=foresight&t=fixture-token')
  await expect(films.nth(0)).toHaveAttribute('poster', '/api/community/vision/file?film=launch&kind=poster&t=fixture-token')
  await expect(films.nth(1)).toHaveAttribute('poster', '/api/community/vision/file?film=foresight&kind=poster&t=fixture-token')
  await expect(panel.locator('figcaption')).toHaveText(['Matrioshka-brain: the launch film', 'What if the brain could predict the future?'])
  await expect(films.nth(1)).toHaveAttribute('aria-label', 'What if the brain could predict the future?')
  await expect(panel.locator('figure[data-film=foresight]')).toContainText('A holder preview: please don\'t share it yet. The link renews itself while you watch.')
  for (const i of [0, 1]) await expect.poll(() => films.nth(i).evaluate((v: HTMLVideoElement) => v.readyState)).toBeGreaterThanOrEqual(1)
  // The title cards load (the poster shows until a film is played).
  const card = await page.evaluate(async (u) => (await fetch(u)).headers.get('content-type'), '/api/community/vision/file?film=launch&kind=poster&t=fixture-token')
  expect(card).toBe('image/jpeg')

  // Side by side on a wide screen, each half the panel; stacked on a phone.
  const [l, r] = [await films.nth(0).boundingBox(), await films.nth(1).boundingBox()]
  const box = (await panel.locator('[data-k=films]').boundingBox())!
  if (test.info().project.name === 'desktop') {
    expect(Math.abs(l!.y - r!.y)).toBeLessThan(2)
    expect(r!.x).toBeGreaterThan(l!.x + l!.width)
    expect(l!.width).toBeLessThan(box.width / 2)
    expect(l!.height).toBeLessThan(400)
  } else {
    expect(r!.y).toBeGreaterThan(l!.y + l!.height)
    expect(Math.abs(l!.x - r!.x)).toBeLessThan(2)
  }
  expect(await topOrder(page)).toEqual(ABOUT_TOP)
  await noOverflow(page)

  st.vision = cf.visionFilms(Date.now(), false)
  await page.reload()
  await expect(films).toHaveCount(1)
  await expect(films.nth(0)).toHaveAttribute('src', '/api/community/vision/file?film=foresight&t=fixture-token')
  await expect(panel.locator('figcaption')).toHaveCount(0)
})

// A film without a title card plays without a poster.
test('a film with no title card has no poster', async ({ page }) => {
  const st = state({ me: cf.meStaked(WALLET, Date.now()) })
  await mock(page, st)
  await page.goto('/#/holders/about')
  const film = page.locator('video[data-k=film]')
  await expect(film).toHaveAttribute('src', '/api/community/vision/file?t=fixture-token')
  await expect(film).not.toHaveAttribute('poster', /.*/)
})

test('the film link renews at every expiry and playback resumes; a fresh link that fails is retried once', async ({ page }) => {
  let n = 0
  const issued: string[] = []
  const denied = new Set<string>()
  const st = state({ me: cf.meStaked(WALLET, Date.now()), filmDenied: denied })
  // Links that last two seconds, each with its own token.
  st.visionNext = () => {
    const t = `t${++n}`
    issued.push(t)
    return { url: `/api/community/vision/file?t=${t}`, expires_at: new Date(Date.now() + 2_000).toISOString() }
  }
  await mock(page, st)
  await page.goto('/#/community/about')
  const film = page.locator('video[data-k=film]')
  await expect(film).toHaveAttribute('src', '/api/community/vision/file?t=t1')
  await expect.poll(() => film.evaluate((v: HTMLVideoElement) => v.readyState)).toBeGreaterThanOrEqual(1)

  // Each expiry: the brain refuses the old token, the player errors, a new
  // link is fetched and playback resumes at the same point. Twice: the
  // second expiry must renew too.
  for (const [old, next] of [
    ['t1', 't2'],
    ['t2', 't3'],
  ]) {
    await film.evaluate((v: HTMLVideoElement) => (v.currentTime = 0.5))
    denied.add(old)
    await page.waitForTimeout(2_100)
    await film.evaluate((v: HTMLVideoElement) => v.dispatchEvent(new Event('error')))
    await expect(film).toHaveAttribute('src', `/api/community/vision/file?t=${next}`)
    await expect.poll(() => film.evaluate((v: HTMLVideoElement) => v.readyState)).toBeGreaterThanOrEqual(1)
    await expect.poll(() => film.evaluate((v: HTMLVideoElement) => v.currentTime), { message: 'resumes where it was' }).toBeCloseTo(0.5, 1)
  }
  await expect(page.getByRole('region', { name: 'Holder preview' }).locator('[data-state=error]')).toHaveCount(0)
  expect(issued).toEqual(['t1', 't2', 't3'])

  // A link that is still fresh but won't play: one renewal, then it says so.
  st.visionNext = () => {
    const t = `t${++n}`
    issued.push(t)
    return { url: `/api/community/vision/file?t=${t}`, expires_at: new Date(Date.now() + 15 * 60_000).toISOString() }
  }
  await page.reload()
  await expect(film).toHaveAttribute('src', '/api/community/vision/file?t=t4')
  await expect.poll(() => film.evaluate((v: HTMLVideoElement) => v.readyState)).toBeGreaterThanOrEqual(1)
  st.filmDenied = 'all'
  await film.evaluate((v: HTMLVideoElement) => v.dispatchEvent(new Event('error')))
  await expect(page.getByRole('region', { name: 'Holder preview' }).locator('[data-state=error]')).toHaveText('The film couldn’t play in this browser. Try reloading the page.')
  expect(issued).toEqual(['t1', 't2', 't3', 't4', 't5'])
})

test('past rounds with their memos on Results; a setting changing from a later round on About', async ({ page }) => {
  const st = state({ community: cf.communityPending(Date.now()) })
  await mock(page, st)
  await page.goto('/#/holders/results')
  const past = page.getByRole('region', { name: 'Past rounds' })
  const rounds = past.locator('li[data-round]')
  await expect(rounds).toHaveCount(4)
  await expect(rounds.nth(0)).toContainText('Researching')
  await expect(rounds.nth(0)).toContainText('The brain is researching the winning question now.')
  await expect(rounds.nth(1)).toContainText('2.48M of 3.93M weight (63%) · 28 voters')
  await expect(rounds.nth(2)).toContainText('No quorum')
  // Nothing won below quorum (winner null): the brain's own pick is named from the research.
  await expect(rounds.nth(2).locator('[data-k=winner]')).toContainText('The brain’s own pick')
  await expect(rounds.nth(2).locator('[data-k=winner]')).toContainText('How much opening liquidity do new PumpSwap pools keep after a week?')
  await expect(rounds.nth(2)).toContainText('so the brain researched its own top agenda item instead')
  await expect(rounds.nth(3)).toContainText('Deferred')
  const memo = rounds.nth(1).locator('details[data-memo="52"]')
  await memo.locator('summary').click()
  // The brain's memo body: sections of statements, each heading shown.
  await expect(memo).toContainText('fell by a median of 22%')
  await expect(memo.getByRole('heading', { name: 'What the reserves show' })).toBeVisible()
  await rounds.nth(2).locator('details[data-memo="49"] summary').click()
  await expect(rounds.nth(2).locator('details[data-memo="49"]')).toContainText('61 kept more than half')
  await expect(memo.getByRole('link', { name: 'The full memo, with its sources' })).toHaveAttribute('href', '#/memo/52')
  await page.getByRole('navigation', { name: 'Holders sections' }).getByRole('link', { name: 'About' }).click()
  await expect(page.locator('[data-setting=quorum_share]')).toContainText("then 8% of the snapshot's weight from round 413")
  await noOverflow(page)
})

test('screenshots: each tab signed in, with stakes, the wallet connected and a vote cast', async ({ page }) => {
  const now = Date.now()
  const st = state({ me: { ...cf.meStaked(WALLET, now), vote: { candidate_id: 2 } } })
  await mockWallet(page, st)
  await mock(page, st)
  await mockHolders(page, { stakers: hf.stakers(now, WALLET), badge: hf.badge(now) })
  const tabs = page.getByRole('navigation', { name: 'Holders sections' })
  await page.goto('/#/holders/stake')
  await connect(page)
  await noOverflow(page)
  await shot(page, 'tab-stake')
  await tabs.getByRole('link', { name: /^Vote/ }).click()
  await expect(page.locator('li[data-candidate="2"] [data-k=my-vote]')).toBeVisible()
  await noOverflow(page)
  await shot(page, 'signed-in')
  await tabs.getByRole('link', { name: 'Stakers' }).click()
  await expect(page.locator('[data-k=stakers]')).toBeVisible()
  await noOverflow(page)
  await shot(page, 'tab-stakers')
  await tabs.getByRole('link', { name: 'Founder Badge' }).click()
  await expect(page.locator('[data-k=badge-art]')).toBeVisible()
  await expect.poll(() => page.locator('[data-k=badge-art]').evaluate((i: HTMLImageElement) => i.naturalWidth)).toBeGreaterThan(0)
  await noOverflow(page)
  await shot(page, 'tab-badge')
  await tabs.getByRole('link', { name: 'Results' }).click()
  await page.locator('details[data-memo="52"] summary').click()
  await noOverflow(page)
  await shot(page, 'tab-results')
  await tabs.getByRole('link', { name: 'Roadmap' }).click()
  await expect(page.getByRole('region', { name: 'Roadmap' })).toBeVisible()
  await noOverflow(page)
  await shot(page, 'tab-roadmap')
  await tabs.getByRole('link', { name: 'About' }).click()
  await expect.poll(() => page.locator('video[data-k=film]').evaluate((v: HTMLVideoElement) => v.readyState)).toBeGreaterThanOrEqual(1)
  await noOverflow(page)
  await shot(page, 'tab-about')
})

test('Roadmap: a link anyone can open signed out; live, building, waiting on data; the badges left; each live item opens its tab; the link copies', async ({ page, context }) => {
  const now = Date.now()
  const st = state()
  await mockWallet(page, st)
  await mock(page, st)
  await context.grantPermissions(['clipboard-read', 'clipboard-write'])
  const h = await mockHolders(page, { stakers: hf.stakers(now, WALLET), badge: hf.badge(now) })
  await page.goto('/#/holders/roadmap')
  const panel = page.getByRole('region', { name: 'Roadmap' })
  await expect(holderTabs(page).locator('[aria-current=page]')).toHaveAttribute('data-tab', 'roadmap')
  // Signed out: no sign-in line, no landing; the roadmap first.
  await expect(page.locator('[data-k=signin-strip]')).toHaveCount(0)
  await expect(page.getByRole('region', { name: 'For MATRIOSHKA holders' })).toHaveCount(0)
  await expect(panel.locator('[data-k=roadmap-intro]')).toHaveText('Matrioshka-brain is an AI that watches Pump.fun and PumpSwap coins all day and writes up what it finds. Holders vote on what it digs into next.')
  await expect(panel.locator('section[data-stage] h3')).toHaveText(['Live now5', 'Building now7', 'Waiting on data1'])
  await expect(panel.locator('[data-stage=live] [data-item] > div > span:first-child')).toHaveText(['Brain Cam: watch it think', 'Vote', 'Stake', 'Stakers', 'Founder Badge'])
  await expect(panel.locator('[data-item=badge]')).toContainText('Only 100 will ever exist: 98 left.')
  await expect(panel.locator('[data-item=brain-cam]')).toContainText('Brain Cam: watch it think')
  await expect(panel.locator('[data-item=brain-cam] li')).toHaveCount(6)
  await expect(panel.locator('[data-item=holders-liquidity]')).toContainText('In about two weeks the question comes back to the vote')
  await expect(panel.locator('[data-k=roadmap-foot]')).toHaveText('Plans can change. Nothing here pays holders, and nothing here is advice.')
  await noOverflow(page)
  await shot(page, 'roadmap')

  await panel.locator('[data-k=roadmap-copy]').click()
  await expect(panel.locator('[data-k=roadmap-copy]')).toHaveText('Link copied')
  expect(await page.evaluate(() => navigator.clipboard.readText())).toMatch(/\/#\/holders\/roadmap$/)

  await panel.locator('[data-item=badge]').getByRole('link', { name: 'Open Founder Badge →' }).click()
  await expect(page).toHaveURL(/#\/holders\/badge$/)
  await expect(page.getByRole('region', { name: 'The Founder Badge' })).toBeVisible()
  await page.goBack()
  await panel.locator('[data-item=stakers]').getByRole('link', { name: 'Open Stakers →' }).click()
  await expect(page).toHaveURL(/#\/holders\/stakers$/)
  await page.goBack()
  await panel.locator('[data-item=brain-cam]').getByRole('link', { name: 'Open the Brain Cam →' }).click()
  await expect(page).toHaveURL(/#\/braincam$/)

  // Sold out, then the badge off: the line follows.
  h.badge = hf.badge(now, hf.OTHERS.slice(0, 3), { supply: 3 })
  await page.goto('/#/holders/roadmap')
  await page.reload()
  await expect(panel.locator('[data-item=badge]')).toContainText('All 3 have been claimed.')
  h.badge = hf.badgeOff
  await page.reload()
  await expect(panel.locator('[data-item=badge]')).toContainText('Only a limited number will ever exist.')
})

test('no round open: a plain notice; staking, the rules and the disclosures still work', async ({ page }) => {
  const now = Date.now()
  const st = state({ community: cf.communityNoRound(now), me: { ...cf.meStaked(WALLET, now), weight_this_round: 0, can_vote: false, can_submit: false }, rounds: [] })
  await mockWallet(page, st)
  await mock(page, st)
  await page.goto('/#/community')
  const tabs = page.getByRole('navigation', { name: 'Holders sections' })
  await expect(tabs.getByRole('link', { name: /^Vote/ })).toHaveText('Vote')
  const round = page.getByRole('region', { name: 'This round', exact: true })
  await expect(round.getByRole('heading', { name: 'No round open' })).toBeVisible()
  await expect(round.locator('[data-state=empty]')).toHaveText('No round is open right now. The next one opens within a minute, as soon as the brain has taken its snapshot of the stakes.')
  const cands = page.getByRole('region', { name: 'Candidates', exact: true })
  await expect(cands.locator('[data-state=empty]')).toContainText('No round is open, so there are no candidates yet.')
  await expect(cands.locator('[data-k=vote-gate]')).toHaveText('No round is open right now, so there is nothing to vote on yet.')
  const ask = page.getByRole('region', { name: 'Ask a question' })
  await expect(ask.getByRole('textbox')).toBeDisabled()
  await expect(ask).toContainText('No round is open right now. Questions open with the next round.')
  await tabs.getByRole('link', { name: 'Results' }).click()
  await expect(page.getByRole('region', { name: 'Past rounds' }).locator('[data-state=empty]')).toHaveText('No round has closed yet. Results appear here as rounds close.')
  await tabs.getByRole('link', { name: 'About' }).click()
  await expect(page.getByRole('region', { name: 'The rules' }).locator('[data-k=rules] li')).toHaveCount(8)
  const disc = page.getByRole('region', { name: 'Disclosures' })
  for (const d of DISCLOSURES) await expect(disc.getByText(d, { exact: true })).toBeVisible()
  await expect(page.locator('video[data-k=film]')).toBeVisible()
  await tabs.getByRole('link', { name: 'Stake', exact: true }).click()

  // Staking needs no round.
  await connect(page)
  const t30 = tier(page, 30)
  await t30.getByRole('textbox').fill('1,000')
  await t30.getByRole('button', { name: 'Stake…' }).click()
  const dialog = page.getByRole('dialog', { name: 'Stake 1,000 MATRIOSHKA in the 30-day pool' })
  await expect(dialog).toContainText('Votes with 1.5× weight from the next snapshot.')
  await dialog.getByRole('button', { name: 'Sign with Test Wallet' }).click()
  await expect(page.locator('[data-k=stake-result]')).toHaveAttribute('data-status', 'confirmed')
  expect(await sent(page)).toHaveLength(1)
  await noOverflow(page)

  // A failing snapshot: the brain's problem in plain words, the detail apart.
  const failing = cf.communitySnapshotFailing(Date.now())
  st.community = failing
  await page.goto('/#/holders/vote')
  await page.reload()
  await expect(round.locator('[data-state=error]')).toHaveText(failing.problem!)
  await expect(round.locator('[data-k=problem-detail]')).toHaveText('Detail: getProgramAccounts: HTTP 429 (after 6 attempts)')
  await noOverflow(page)
})

type Holders = {
  stakers: Stakers | 'down'
  badge: BadgeInfo
  /** What POST /badge/claim answers: a transaction, or the brain's refusal. */
  claim?: () => Uint8Array | { status: number; error: string }
  /** What POST /badge/sent answers. */
  sent?: (signature: string) => { state: 'recorded'; n: number } | { state: 'pending' } | { state: 'failed' }
  requests: { path: string; body: unknown }[]
}

/** The Stakers and Founder Badge endpoints, over the rest of the mock. */
async function mockHolders(page: Page, h: Partial<Holders> & Pick<Holders, 'stakers' | 'badge'>): Promise<Holders> {
  const st: Holders = { requests: [], ...h }
  await page.route('**/api/community/{stakers,badge,badge/**}', async (route) => {
    const req = route.request()
    const p = new URL(req.url()).pathname.replace('/api/community', '')
    const body = req.method() === 'POST' ? req.postDataJSON() : null
    st.requests.push({ path: `${req.method()} ${p}`, body })
    if (p === '/stakers') return st.stakers === 'down' ? json(route, { error: 'Can’t read the stakes from Solana just now; try again in a minute.' }, 503) : json(route, st.stakers)
    if (p === '/badge') return json(route, st.badge)
    if (p === '/badge/claim') {
      const c = st.claim?.() ?? { status: 404, error: 'no claims' }
      if (c instanceof Uint8Array) return json(route, { tx: cf.toBase64(c), last_valid_block_height: 400_000_000, summary: 'Send 100,000 MATRIOSHKA to the treasury; receive the Founder Badge.' })
      return json(route, { error: c.error }, c.status)
    }
    if (p === '/badge/sent') return json(route, st.sent?.(String((body as { signature: string }).signature)) ?? { state: 'pending' })
    return route.fallback()
  })
  return st
}

const holderTabs = (page: Page) => page.getByRole('navigation', { name: 'Holders sections' })

test('the tabs: one address each, the open one marked, the round’s time left; signed out, a sign-in line on the others', async ({ page }) => {
  const now = Date.now()
  const st = state()
  await mockWallet(page, st)
  await mock(page, st)
  await mockHolders(page, { stakers: hf.stakers(now, WALLET), badge: hf.badge(now) })
  await page.goto('/#/holders')
  const tabs = holderTabs(page)
  await expect(tabs.getByRole('link')).toHaveText([/^Vote3 h 1\d min left$/, 'Stake', 'Stakers', 'Founder Badge', 'Results', 'Roadmap', 'About'])
  expect(await tabs.getByRole('link').evaluateAll((as) => as.map((a) => a.getAttribute('href')))).toEqual(['vote', 'stake', 'stakers', 'badge', 'results', 'roadmap', 'about'].map((t) => `#/holders/${t}`))
  await expect(tabs.locator('[aria-current=page]')).toHaveAttribute('data-tab', 'vote')
  // Signed out, Vote opens with the landing; the other tabs with one line to sign in.
  await expect(page.getByRole('region', { name: 'For MATRIOSHKA holders' })).toBeVisible()
  await expect(page.locator('[data-k=signin-strip]')).toHaveCount(0)
  for (const [name, id, region] of [
    ['Stake', 'stake', 'Staking'],
    ['Stakers', 'stakers', 'Every wallet staking'],
    ['Founder Badge', 'badge', 'The Founder Badge'],
    ['Results', 'results', 'Past rounds'],
  ] as const) {
    await tabs.getByRole('link', { name, exact: true }).click()
    await expect(page).toHaveURL(new RegExp(`#/holders/${id}$`))
    await expect(tabs.locator('[aria-current=page]')).toHaveAttribute('data-tab', id)
    await expect(page.getByRole('region', { name: region })).toBeVisible()
    await expect(page.getByRole('region', { name: 'For MATRIOSHKA holders' })).toHaveCount(0)
    await expect(page.locator('[data-k=signin-strip]')).toBeVisible()
    await noOverflow(page)
  }
  // A deep link to a section scrolls to it.
  await page.goto('/#/holders/about/disclosures')
  await expect(page.getByRole('region', { name: 'Disclosures' })).toBeInViewport()
  // Sign in from a tab's strip: still on that tab, signed in.
  await page.goto('/#/community/badge')
  await page.locator('[data-k=signin-strip]').getByRole('button', { name: 'Connect wallet' }).click()
  await expect(page.locator('[data-k=session-chip]')).toContainText(`Signed in as ${WALLET.slice(0, 4)}…${WALLET.slice(-4)}`)
  await expect(page).toHaveURL(/#\/holders\/badge$/)
  await expect(page.locator('[data-k=signin-strip]')).toHaveCount(0)
  await expect(page.locator('[data-k=badge-claim]')).toBeVisible()
  // The tab bar scrolls sideways on a phone rather than wrapping.
  const [sw, cw] = await tabs.evaluate((n) => [n.scrollWidth, n.clientWidth])
  if (test.info().project.name !== 'desktop') expect(sw).toBeGreaterThanOrEqual(cw)
  const tops = await tabs.getByRole('link').evaluateAll((as) => new Set(as.map((a) => Math.round(a.getBoundingClientRect().top))).size)
  expect(tops, 'the tabs stay on one line').toBe(1)
  await noOverflow(page)
})

test('Stakers: every staking wallet, heaviest first, you marked; the treasury without weight; find a wallet', async ({ page }) => {
  const now = Date.now()
  const st = state({ me: cf.meStaked(WALLET, now) })
  await mock(page, st)
  const h = await mockHolders(page, { stakers: hf.stakers(now, WALLET), badge: hf.badgeOff })
  await page.goto('/#/holders/stakers')
  const panel = page.getByRole('region', { name: 'Every wallet staking' })
  await expect(panel).toContainText('how anyone voted stays private')
  await expect(panel.locator('[data-k=stat-count] dd').first()).toHaveText('7')
  await expect(panel.locator('[data-k=stat-staked] dd').first()).toHaveText('2.37M')
  await expect(panel.locator('[data-k=stat-unstaking] dd').first()).toHaveText('50,000')
  await expect(panel.locator('[data-k=stat-concentration] dd').first()).toHaveText('99%')
  await expect(panel.locator('[data-k=concentration-line]')).toHaveText('The top 5 wallets hold 99% of the vote. You’re number 3 of 7.')
  await expect(panel.locator('[data-k=stakers-pools] li')).toHaveText([/^7-day pool · 1× weight490,500 staked · 4 wallets · 50,000 unstaking$/, /^30-day pool · 1\.5× weight800,000 staked · 2 wallets$/, /^90-day pool · 2× weight1,075,000 staked · 2 wallets$/])
  const desktop = test.info().project.name === 'desktop'
  const rows = desktop ? panel.locator('[data-k=stakers-table] tbody tr') : panel.locator('[data-k=stakers-cards] > li')
  await expect(desktop ? panel.locator('[data-k=stakers-cards]') : panel.locator('[data-k=stakers-table]')).toBeHidden()
  await expect(rows).toHaveCount(7)
  expect(await rows.evaluateAll((rs) => rs.map((r) => r.getAttribute('data-wallet')))).toEqual(hf.stakers(now, WALLET).wallets.map((w) => w.wallet))
  const mine = rows.nth(2)
  await expect(mine).toContainText('You')
  await expect(rows.nth(6)).toContainText('Site treasury')
  await expect(rows.nth(6)).toContainText(desktop ? 'none' : 'no weight')
  await expect(rows.nth(6)).toContainText('Doesn’t vote')
  await expect(rows.nth(4)).toContainText('From the next round')
  await expect(rows.nth(5)).toContainText('Under the 100,000 minimum this round')
  if (desktop) {
    await expect(mine.locator('[data-pool="7"]')).toHaveText('150,000')
    await expect(mine.locator('[data-pool="30"]')).toHaveText('200,000')
    await expect(mine.locator('[data-pool="90"]')).toHaveText('–')
    await expect(mine.locator('[data-k=row-weight]')).toHaveText('450,000')
    await expect(rows.nth(3).locator('[data-k=row-unstaking]')).toHaveText('50,000')
  } else {
    await expect(mine).toContainText('150,000 in the 7-day pool')
    await expect(mine).toContainText('200,000 in the 30-day pool')
    await expect(rows.nth(3)).toContainText('50,000 unstaking from the 7-day pool')
  }
  await expect(rows.first().getByRole('meter')).toHaveAttribute('aria-valuenow', /^5[0-9]$/)
  await noOverflow(page)
  await shot(page, 'stakers', false)

  // Find a wallet: part of an address, any case; its place kept.
  await panel.locator('[data-k=find]').fill(hf.OTHERS[2].slice(5, 14).toLowerCase())
  await expect(rows).toHaveCount(1)
  await expect(rows.first()).toContainText('4')
  await panel.locator('[data-k=find]').fill('zzzzzzzzzzzz')
  await expect(panel.locator('[data-k=none-found]')).toBeVisible()
  expect(h.requests.filter((r) => r.path === 'GET /stakers')).toHaveLength(1)
})

test('Stakers: nobody yet; a stale read; Solana unreadable; past 50, Show all', async ({ page }) => {
  const now = Date.now()
  const st = state()
  await mock(page, st)
  const h = await mockHolders(page, { stakers: hf.stakersEmpty(now), badge: hf.badgeOff })
  await page.goto('/#/holders/stakers')
  const panel = page.getByRole('region', { name: 'Every wallet staking' })
  await expect(panel.locator('[data-state=empty]')).toHaveText('Nobody is staking yet. The Stake tab opens the first stake.')
  await expect(panel.locator('[data-k=concentration-line]')).toHaveText('No stake counts toward the vote yet.')
  await noOverflow(page)

  h.stakers = { ...hf.stakers(now, WALLET, false), stale: true }
  await page.reload()
  await expect(panel).toContainText('Solana couldn’t be read just now: this is the read from')
  await expect(panel.locator('th', { hasText: 'This round' })).toHaveCount(0)

  h.stakers = 'down'
  await page.reload()
  await expect(panel.locator('[data-state=error]')).toBeVisible()

  h.stakers = hf.stakersMany(now, 60)
  await page.reload()
  const desktop = test.info().project.name === 'desktop'
  const rows = desktop ? panel.locator('[data-k=stakers-table] tbody tr') : panel.locator('[data-k=stakers-cards] > li')
  await expect(rows).toHaveCount(50)
  await panel.locator('[data-k=show-all]').click()
  await expect(rows).toHaveCount(60)
  await noOverflow(page)
})

test('Founder Badge: explained first; the brain’s claim checked, then signed and sent by the wallet; you’re Founder #3', async ({ page }) => {
  const now = Date.now()
  const st = state({ me: cf.meStaked(WALLET, now) })
  await mockWallet(page, st)
  await mock(page, st)
  const h = await mockHolders(page, { stakers: hf.stakersEmpty(now), badge: hf.badge(now) })
  h.claim = () => hf.claimTx(WALLET)
  h.sent = (sig) => {
    const b = h.badge as BadgeOn
    h.badge = { ...b, count: 3, claimed: 3, left: 97, founders: [...b.founders, { n: 3, wallet: WALLET, at: new Date().toISOString(), signature: sig }] }
    return { state: 'recorded', n: 3 }
  }
  await page.goto('/#/holders/badge')
  const panel = page.getByRole('region', { name: 'The Founder Badge' })
  await expect(panel.locator('[data-k=badge-price]')).toHaveText('100,000 MATRIOSHKA, to the site’s treasury')
  await expect(panel.locator('[data-k=badge-supply]')).toHaveText('100 in all · 98 left')
  await expect(panel.locator('[data-k=badge-count]')).toHaveText('2')
  await expect(panel.locator('[data-k=founders] li')).toHaveCount(2)
  await expect(panel.locator('[data-k=badge-disclosure]')).toContainText('can’t be transferred or sold')
  await expect.poll(() => panel.locator('[data-k=badge-art]').evaluate((i: HTMLImageElement) => i.naturalWidth)).toBe(440)
  // The wallet connects first (the claim must come from the signed-in wallet).
  await page.getByRole('navigation', { name: 'Holders sections' }).getByRole('link', { name: 'Stake', exact: true }).click()
  await connect(page)
  await page.getByRole('navigation', { name: 'Holders sections' }).getByRole('link', { name: 'Founder Badge' }).click()

  await panel.locator('[data-k=badge-claim]').click()
  const box = panel.getByRole('dialog', { name: 'Claim the Founder Badge' })
  await expect(box.locator('li')).toHaveText([
    'You send 100,000 MATRIOSHKA from your wallet to the site’s treasury.',
    'In the same transaction you receive one Founder Badge, one of 100 that will ever exist. Either both happen or neither does.',
    'You pay the network fee and about 0.002 SOL to open the badge’s account in your wallet.',
    'The badge can’t be transferred or sold, and it gives no votes, rewards or rights. There are no refunds.',
  ])
  expect(await sent(page), 'nothing is asked of the wallet before Claim').toHaveLength(0)
  await noOverflow(page)
  await shot(page, 'badge-confirm', false)
  await box.getByRole('button', { name: 'Claim with Test Wallet' }).click()

  await expect(panel.locator('[data-k=badge-mine]')).toContainText('You’re Founder #3')
  await expect(panel.locator('[data-k=founders] li[data-n="3"]')).toContainText('You')
  await expect(panel.locator('[data-k=badge-supply]')).toHaveText('100 in all · 97 left')
  await expect(page.getByRole('navigation', { name: 'Holders sections' }).getByRole('link', { name: /Founder Badge/ })).toHaveText('Founder Badge#3')
  const txs = await sent(page)
  expect(txs).toHaveLength(1)
  const t = ixOf(txs[0], TOKEN_2022)
  expect(t.keys[0], 'the holder pays the fee').toBe(WALLET)
  expect(t.accounts.slice(0, 4)).toEqual([ataAddress(WALLET, cf.MINT), cf.MINT, ataAddress(cf.TREASURY, cf.MINT), WALLET])
  expect(t.data.readBigUInt64LE(1)).toBe(100_000_000_000n)
  expect(t.tx.signatures.filter((x) => x.some((b) => b !== 0)), 'the brain’s signature as the badge’s mint authority').toHaveLength(1)
  expect(h.requests.map((r) => r.path).filter((p) => p.startsWith('POST'))).toEqual(['POST /badge/claim', 'POST /badge/sent'])
  expect(h.requests.find((r) => r.path === 'POST /badge/sent')?.body).toEqual({ signature: SIGNATURE })
  expect(st.rpc).toContain('getSignatureStatuses')
  await noOverflow(page)
  await shot(page, 'badge-founder', false)
})

test('Founder Badge refusals: a claim that isn’t what it says never reaches the wallet; the brain’s no; too few tokens; the last places held; sold out; off', async ({ page }) => {
  const now = Date.now()
  const other = hf.OTHERS[5]
  const st = state({ me: cf.meStaked(WALLET, now) })
  await mockWallet(page, st)
  await mock(page, st)
  const h = await mockHolders(page, { stakers: hf.stakersEmpty(now), badge: hf.badge(now) })
  h.claim = () => hf.claimTx(WALLET, { to: other })
  await page.goto('/#/holders/stake')
  await connect(page)
  await holderTabs(page).getByRole('link', { name: 'Founder Badge' }).click()
  const panel = page.getByRole('region', { name: 'The Founder Badge' })
  await panel.locator('[data-k=badge-claim]').click()
  await panel.getByRole('button', { name: 'Claim with Test Wallet' }).click()
  await expect(panel.getByRole('alert')).toContainText('This page didn’t pass the claim to your wallet: The claim’s payment doesn’t go from your account to the treasury’s.')
  expect(await sent(page)).toHaveLength(0)

  h.claim = () => ({ status: 409, error: 'This wallet already has a Founder Badge.' })
  await panel.getByRole('button', { name: 'Claim with Test Wallet' }).click()
  await expect(panel.getByRole('alert')).toContainText('This wallet already has a Founder Badge.')

  // The wallet says no: nothing recorded.
  h.claim = () => hf.claimTx(WALLET)
  await page.evaluate(() => ((window as unknown as { __walletReject: boolean }).__walletReject = true))
  await panel.getByRole('button', { name: 'Claim with Test Wallet' }).click()
  await expect(panel.getByRole('alert')).toContainText('Your wallet didn’t send it: User rejected the request.')
  expect(h.requests.filter((r) => r.path === 'POST /badge/sent')).toHaveLength(0)
  await noOverflow(page)

  // Too few tokens in the wallet (staked ones don't count): no button.
  st.me = cf.meSmall(WALLET)
  await page.reload()
  await expect(panel.locator('[data-k=badge-gate]')).toContainText('The badge takes 100,000 MATRIOSHKA from your wallet (staked tokens don’t count); your wallet holds 20,000.')
  await expect(panel.locator('[data-k=badge-claim]')).toHaveCount(0)

  // Already a founder.
  st.me = cf.meStaked(WALLET, now)
  h.badge = hf.badge(now, [hf.OTHERS[0], WALLET])
  await page.reload()
  await expect(panel.locator('[data-k=badge-mine]')).toContainText('You’re Founder #2')
  await expect(panel.locator('[data-k=badge-claim]')).toHaveCount(0)

  // Every place taken, one by a claim that may not be sent: said, and the
  // button stays (the brain decides; the place may be this wallet's own).
  h.badge = hf.badge(now, hf.OTHERS.slice(0, 3), { supply: 4, held: 1 })
  await page.reload()
  await expect(panel.locator('[data-k=badge-supply]')).toHaveText('4 in all · 1 left')
  await expect(panel.locator('[data-k=badge-held]')).toHaveText('The last badges are being claimed right now. A claim that isn’t sent frees its badge within 5 minutes.')
  await expect(panel.locator('[data-k=badge-claim]')).toBeVisible()
  h.claim = () => ({ status: 409, error: 'The last Founder Badges are being claimed right now. A claim that isn’t sent frees its badge within 5 minutes; try again then.' })
  await panel.locator('[data-k=badge-claim]').click()
  await panel.getByRole('button', { name: 'Claim with Test Wallet' }).click()
  await expect(panel.getByRole('alert')).toContainText('The last Founder Badges are being claimed right now.')
  expect(await sent(page)).toHaveLength(0)

  // Sold out: no button, said plainly.
  h.badge = hf.badge(now, hf.OTHERS.slice(0, 3), { supply: 3 })
  await page.reload()
  await expect(panel.locator('[data-k=badge-supply]')).toHaveText('All 3 claimed')
  await expect(panel.locator('[data-k=badge-gate]')).toHaveText('All 3 Founder Badges have been claimed.')
  await expect(panel.locator('[data-k=badge-claim]')).toHaveCount(0)
  await expect(panel.locator('[data-k=badge-held]')).toHaveCount(0)
  await noOverflow(page)
  await shot(page, 'badge-sold-out', false)

  // Signed out: the strip, and why (sold out says so before anything else).
  st.me = null
  await page.reload()
  await expect(panel.locator('[data-k=badge-gate]')).toHaveText('All 3 Founder Badges have been claimed.')
  h.badge = hf.badge(now)
  await page.reload()
  await expect(page.locator('[data-k=signin-strip]')).toBeVisible()
  await expect(panel.locator('[data-k=badge-gate]')).toHaveText('Sign in with your wallet to claim. The sign-in is at the top of this page.')

  // Off (no mint configured): the art and "claims open soon".
  h.badge = hf.badgeOff
  await page.reload()
  await expect(panel.locator('[data-state=empty]')).toHaveText('Claims open soon.')
  await expect(panel.locator('[data-k=badge-art]')).toBeVisible()
  await noOverflow(page)
})

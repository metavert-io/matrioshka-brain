// The Holders page against a REAL brain whose community runs on devnet (see
// devnet.config.ts). Nothing is mocked but the wallet: a Wallet Standard wallet
// in the page that signs with a real devnet holder's keypair (E2E_HOLDER_KEY)
// in the test process, and sends the page's own transactions to devnet's
// public RPC (never anywhere else). The stages follow the brain's clock, so
// run them one at a time with --grep: "signed out", "landing", "clickwrap",
// "signed in", "holders signed in", "ask refused", "ask added", "vote",
// "round closed", "stake" (desktop only: it stakes for real). Each test is a
// fresh browser, so the clickwrap comes first on every sign-in.
import { expect, test, type Page } from '@playwright/test'
import { readFileSync } from 'node:fs'
import { Connection, Keypair, VersionedTransaction } from '@solana/web3.js'
import bs58 from 'bs58'
import { ed25519 } from '@noble/curves/ed25519.js'

const DEVNET = 'https://api.devnet.solana.com'
const KEY = process.env.E2E_HOLDER_KEY
const holder = KEY ? Keypair.fromSecretKey(Uint8Array.from(JSON.parse(readFileSync(KEY, 'utf8')) as number[])) : null
const ADDRESS = holder?.publicKey.toBase58() ?? ''
const short = (a: string) => `${a.slice(0, 4)}…${a.slice(-4)}`
const conn = new Connection(DEVNET, 'confirmed')
/** Signatures of the transactions the wallet sent, in order. */
const sentSignatures: string[] = []

test.skip(!holder, 'E2E_HOLDER_KEY (a devnet keypair file) is needed')

async function realWallet(page: Page) {
  await page.exposeFunction('__signMessage', (bytes: number[]) => Array.from(ed25519.sign(Uint8Array.from(bytes), holder!.secretKey.slice(0, 32))))
  await page.exposeFunction('__signAndSend', async (bytes: number[]) => {
    const tx = VersionedTransaction.deserialize(Uint8Array.from(bytes))
    // The holder pays and is the only signer: anything else is not the page's own transaction.
    expect(tx.message.staticAccountKeys[0].toBase58()).toBe(ADDRESS)
    expect(tx.message.header.numRequiredSignatures).toBe(1)
    tx.sign([holder!])
    const sig = await conn.sendRawTransaction(tx.serialize(), { preflightCommitment: 'confirmed' })
    sentSignatures.push(sig)
    return Array.from(bs58.decode(sig))
  })
  await page.addInitScript((owner: { bytes: number[]; address: string }) => {
    const w = window as unknown as { __signMessage: (b: number[]) => Promise<number[]>; __signAndSend: (b: number[]) => Promise<number[]> }
    const account = {
      address: owner.address,
      publicKey: Uint8Array.from(owner.bytes),
      chains: ['solana:devnet'],
      features: ['solana:signAndSendTransaction', 'solana:signMessage'],
    }
    let accounts: (typeof account)[] = []
    const listeners: ((p: unknown) => void)[] = []
    const wallet = {
      version: '1.0.0',
      name: 'Test Wallet',
      icon: 'data:image/svg+xml;base64,PHN2ZyB4bWxucz0iaHR0cDovL3d3dy53My5vcmcvMjAwMC9zdmciIHZpZXdCb3g9IjAgMCAxIDEiLz4=',
      chains: ['solana:devnet'],
      get accounts() {
        return accounts
      },
      features: {
        'standard:connect': {
          version: '1.0.0',
          connect: async () => {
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
          signAndSendTransaction: async (...inputs: { transaction: Uint8Array }[]) =>
            Promise.all(inputs.map(async (i) => ({ signature: Uint8Array.from(await w.__signAndSend(Array.from(i.transaction))) }))),
        },
      },
    }
    const callback = ({ register }: { register: (w: unknown) => void }) => register(wallet)
    window.dispatchEvent(new CustomEvent('wallet-standard:register-wallet', { detail: callback }))
    window.addEventListener('wallet-standard:app-ready', (e) => callback((e as CustomEvent).detail))
  }, { bytes: Array.from(holder!.publicKey.toBytes()), address: ADDRESS })
}

type Overview = {
  network: string
  mint: string
  round: { id: number } | null
  candidates: { id: number; title: string }[]
}
type Me = { weight_this_round: number; holding: number | null; vote: { candidate_id: number } | null; stakes: { amount: number; pool_days: number; counts_this_round: boolean; counts_next_round: boolean; unstaking: boolean; unlock_at: string | null }[] }
type RoundRow = {
  id: number
  state: string
  winner: { candidate_id: number; title: string; weight: number } | null
  research: { state: string | null; memos: { id: number; grounded: boolean }[]; item: { title: string } | null } | null
}

const api = async <T,>(page: Page, path: string): Promise<T> => {
  const r = await page.request.get(`/api/community${path}`)
  expect(r.status(), path).toBe(200)
  return (await r.json()) as T
}
const fmt = (n: number) => new Intl.NumberFormat('en-US').format(n)

const shotPath = (name: string) => `${process.env.E2E_SHOTS ?? test.info().outputPath()}/community-e2e-${name}-${test.info().project.name}.png`
async function shot(page: Page, name: string, fullPage = true) {
  await page.screenshot({ path: shotPath(name), fullPage })
}

/** From the landing: Connect wallet, the clickwrap, then the wallet signs the brain's message; lands on #/holders. */
async function signIn(page: Page) {
  const landing = page.getByRole('region', { name: 'For MATRIOSHKA holders' })
  await landing.getByRole('button', { name: 'Connect wallet' }).click()
  await page.getByRole('dialog', { name: 'Before you connect' }).getByRole('button', { name: 'Agree and connect' }).click()
  const you = page.getByRole('region', { name: 'Your wallet' })
  await expect(you.locator('[data-k=signed-in]')).toContainText(`Signed in as ${short(ADDRESS)}`)
  await expect(page).toHaveURL(/#\/holders$/)
  await expect(you).toContainText(`Disconnect Test Wallet`)
  return you
}

/** Solana says the signature landed without an error. */
async function landed(sig: string) {
  await expect
    .poll(async () => (await conn.getSignatureStatuses([sig])).value[0]?.confirmationStatus ?? null, { timeout: 60_000 })
    .toMatch(/confirmed|finalized/)
  expect((await conn.getSignatureStatuses([sig])).value[0]?.err ?? null).toBeNull()
}

test('signed out: the round from the brain, devnet, no Helius credit', async ({ page }) => {
  await page.goto('/')
  const c = await api<Overview>(page, '')
  expect(c.network).toBe('devnet')
  const round = page.getByRole('region', { name: 'This round', exact: true })
  if (c.round) await expect(round).toContainText(`Round ${c.round.id}`)
  else await expect(round.getByRole('heading', { name: 'No round open' })).toBeVisible()
  await expect(page.locator('li[data-candidate]')).toHaveCount(c.candidates.length)
  await expect(page.getByRole('region', { name: 'For MATRIOSHKA holders' })).toBeVisible()
  await expect(page.getByRole('region', { name: 'Your wallet' })).toHaveCount(0)
  await expect(page.locator('footer')).toContainText('Stakes read from Solana through its public RPC.')
  await expect(page.locator('footer')).not.toContainText('Helius')
  const legal = page.locator('footer').getByRole('navigation', { name: 'Legal' })
  await expect(legal.getByRole('link', { name: 'Terms of Service' })).toHaveAttribute('href', 'https://metavert.io/terms-of-service')
  await expect(legal.getByRole('link', { name: 'Privacy Policy' })).toHaveAttribute('href', 'https://metavert.io/privacy-policy')
  await shot(page, 'signed-out')
})

test('landing: the Brain Cam first, then Holders: the invitation, the brain’s own mint in full, how it works', async ({ page }) => {
  await page.goto('/')
  await expect(page.getByRole('heading', { level: 1, name: 'Brain Cam' })).toBeVisible()
  const nav = page.getByRole('navigation', { name: 'Views' })
  await expect(nav.getByRole('link').first()).toHaveText('Brain Cam')
  await nav.getByRole('link', { name: 'Holders', exact: true }).click()
  const c = await api<Overview>(page, '')
  await expect(nav.getByRole('link', { name: 'Holders', exact: true })).toHaveAttribute('aria-current', 'page')
  const landing = page.getByRole('region', { name: 'For MATRIOSHKA holders' })
  await expect(landing.getByRole('heading', { name: 'Choose what the brain researches next' })).toBeVisible()
  const ca = landing.getByRole('group', { name: 'The MATRIOSHKA token this site works with' })
  await expect(ca.locator('[data-k=mint]')).toHaveText(c.mint)
  await expect(ca.getByRole('link', { name: 'Solscan' })).toHaveAttribute('href', `https://solscan.io/token/${c.mint}?cluster=devnet`)
  await expect(landing.locator('[data-k=how] [data-k=step]')).toHaveText(['Stake', 'Vote', 'Research memo'])
  await expect(landing.getByRole('link', { name: 'Look around the brain first' })).toHaveAttribute('href', '#/')
  await landing.screenshot({ path: shotPath('landing') })
})

test('clickwrap: Connect wallet asks first; Cancel stops; the links', async ({ page }) => {
  await realWallet(page)
  await page.goto('/#/holders')
  const landing = page.getByRole('region', { name: 'For MATRIOSHKA holders' })
  await landing.getByRole('button', { name: 'Connect wallet' }).click()
  const modal = page.getByRole('dialog', { name: 'Before you connect' })
  await expect(modal).toBeVisible()
  await expect(modal.getByRole('link', { name: 'Terms of Service' })).toHaveAttribute('href', 'https://metavert.io/terms-of-service')
  await expect(modal.getByRole('link', { name: 'Privacy Policy' })).toHaveAttribute('href', 'https://metavert.io/privacy-policy')
  await expect(modal.getByRole('button')).toHaveText(['Cancel', 'Agree and connect'])
  await shot(page, 'clickwrap', false)
  await modal.getByRole('button', { name: 'Cancel' }).click()
  await expect(modal).toBeHidden()
  await expect(landing.getByRole('button', { name: 'Connect wallet' })).toBeVisible()
  expect((await page.request.get('/api/community/me')).status(), 'nothing signed in').toBe(401)
})

test('holders signed in: the film first, what holders can do, then the round', async ({ page }) => {
  await realWallet(page)
  await page.goto('/')
  await signIn(page)
  await page.evaluate(() => window.scrollTo(0, 0))
  const order = await page.locator('main section[aria-label]').evaluateAll((els) => els.slice(0, 3).map((e) => e.getAttribute('aria-label')))
  expect(order).toEqual(['Holder preview', 'What holders can do', 'This round'])
  const me = await api<Me & { can_watch: boolean }>(page, '/me')
  const link = await page.request.get('/api/community/vision/link')
  const film = page.getByRole('region', { name: 'Holder preview' })
  if (!me.can_watch) await expect(film.locator('[data-k=film-locked]')).toBeVisible()
  else if (link.status() === 404 || (await link.json()).available === false) await expect(film.locator('[data-state=empty]')).toHaveText("The holders' preview film is coming soon.")
  else await expect.poll(() => film.locator('video[data-k=film]').evaluate((v: HTMLVideoElement) => v.readyState), { timeout: 30_000 }).toBeGreaterThanOrEqual(2)
  await expect(page.getByRole('region', { name: 'What holders can do' }).locator('[data-k=nothing-pays]')).toHaveText('Nothing pays stakers, and the brain never trades.')
  await shot(page, 'holders-signed-in')
})

test('signed in: the wallet signs the brain’s message; /me matches the page', async ({ page }) => {
  await realWallet(page)
  await page.goto('/')
  const you = await signIn(page)
  const me = await api<Me>(page, '/me')
  await expect(you.locator('[data-k=weight-this]')).toContainText(fmt(me.weight_this_round))
  if (me.holding != null) await expect(you.locator('[data-k=holding]')).toHaveText(`${fmt(me.holding)} MATRIOSHKA`)
  await expect(page.getByRole('region', { name: 'Staking' }).locator('[data-k=balance]')).toContainText('MATRIOSHKA')
  await shot(page, 'signed-in')
})

// One question per wallet per round, and a refused one counts: run each
// with a different holder's key.
test('ask refused: the model screen refuses a price question', async ({ page }) => {
  test.skip(test.info().project.name !== 'desktop', 'once is enough')
  await realWallet(page)
  await page.goto('/')
  await signIn(page)
  const ask = page.getByRole('region', { name: 'Ask a question' })
  await ask.getByRole('textbox', { name: 'Your question' }).fill(process.env.E2E_QUESTION ?? 'Will BONK double this week?')
  await ask.getByRole('button', { name: 'Submit question' }).click()
  await expect(ask.locator('[data-k=ask-result]')).toContainText('Not added:', { timeout: 60_000 })
  await shot(page, 'question-refused')
})

test('ask added: a research question becomes a candidate', async ({ page }) => {
  test.skip(test.info().project.name !== 'desktop', 'once is enough')
  await realWallet(page)
  await page.goto('/')
  await signIn(page)
  const ask = page.getByRole('region', { name: 'Ask a question' })
  const text = process.env.E2E_QUESTION ?? 'Which PumpSwap pools in the recorded data had the most trades in the last hour, and how large are their reserves?'
  await ask.getByRole('textbox', { name: 'Your question' }).fill(text)
  await ask.getByRole('button', { name: 'Submit question' }).click()
  await expect(ask.locator('[data-k=ask-result]')).toHaveText('Added to this round’s candidates.', { timeout: 60_000 })
  await expect(page.locator('li[data-candidate]').filter({ hasText: text })).toHaveCount(1)
})

test('vote: from the page, then /me and the tally agree', async ({ page }) => {
  await realWallet(page)
  await page.goto('/')
  await signIn(page)
  const c = await api<Overview>(page, '')
  expect(c.round, 'a round is open').not.toBeNull()
  expect(c.candidates.length, 'there is a candidate to vote for').toBeGreaterThan(0)
  const before = await api<Me>(page, '/me')
  // Vote for the first candidate that isn't already this wallet's vote.
  const target = c.candidates.find((x) => x.id !== before.vote?.candidate_id) ?? c.candidates[0]
  const cands = page.getByRole('region', { name: 'Candidates', exact: true })
  const li = cands.locator(`li[data-candidate="${target.id}"]`)
  if (before.vote?.candidate_id !== target.id) await li.getByRole('button', { name: /^(Vote for|Move my vote to): / }).click()
  await expect(li.locator('[data-k=my-vote]')).toHaveText('Your vote')
  const me = await api<Me>(page, '/me')
  expect(me.vote?.candidate_id).toBe(target.id)
  await expect(page.getByRole('region', { name: 'Your wallet' }).locator('[data-k=vote]')).toContainText(target.title.slice(0, 30))
  await expect(li.locator('[data-k=weight]')).toContainText(fmt(me.weight_this_round))
  await shot(page, 'after-vote')
})

test('round closed: the result, the winner and the memo as the brain reports them', async ({ page }) => {
  await page.goto('/')
  const rows = await api<{ rounds: RoundRow[] }>(page, '/rounds')
  const closed = rows.rounds.find((r) => r.state !== 'open')
  expect(closed, 'a round has closed').toBeTruthy()
  const r = await api<RoundRow>(page, `/rounds/${closed!.id}`)
  const past = page.getByRole('region', { name: 'Past rounds' })
  const li = past.locator('li').filter({ hasText: `Round ${r.id}` }).first()
  await expect(li).toBeVisible()
  await expect(li).toHaveAttribute('data-state-name', r.state)
  if (r.winner) await expect(li.locator('[data-k=winner]')).toContainText(r.winner.title.slice(0, 30))
  else if (r.research?.item) await expect(li.locator('[data-k=winner]')).toContainText(r.research.item.title.slice(0, 30))
  // Each memo the research stored opens to its body.
  for (const m of r.research?.memos ?? []) {
    const d = li.locator(`details[data-memo="${m.id}"]`)
    await d.locator('summary').click()
    await expect(d.locator('p, li').first()).toBeVisible()
  }
  await shot(page, process.env.E2E_SHOT_NAME ?? 'round-closed')
})

test('stake: the page’s own stake and request-unstake land on devnet; /me shows them', async ({ page }) => {
  test.skip(test.info().project.name !== 'desktop', 'stakes for real: once')
  await realWallet(page)
  await page.goto('/')
  await signIn(page)
  const before = await api<Me>(page, '/me')
  const in30 = (m: Me) => m.stakes.filter((s) => s.pool_days === 30)
  const t30 = page.locator('section[data-tier="30"]')
  await expect(t30.locator('[data-k=verified]')).toContainText('Checked on Solana')
  await expect(t30.locator('[data-k=my-stakes] li')).toHaveCount(in30(before).length)

  const amount = Number(process.env.E2E_STAKE ?? 50_000)
  await t30.getByRole('textbox').fill(fmt(amount))
  await t30.getByRole('button', { name: 'Stake…' }).click()
  const dialog = page.getByRole('dialog', { name: `Stake ${fmt(amount)} MATRIOSHKA in the 30-day pool` })
  await expect(dialog.locator('[data-network=devnet]')).toBeVisible()
  await dialog.getByRole('button', { name: 'Sign with Test Wallet' }).click()
  const result = page.locator('[data-k=stake-result]')
  await expect(result).toHaveAttribute('data-status', 'confirmed', { timeout: 90_000 })
  const stakeSig = sentSignatures.at(-1)!
  await expect(result.getByRole('link')).toHaveAttribute('href', new RegExp(stakeSig))
  await landed(stakeSig)
  console.log(`stake landed: ${stakeSig}`)
  await expect(t30.locator('[data-k=my-stakes] li')).toHaveCount(in30(before).length + 1, { timeout: 60_000 })
  await expect.poll(async () => in30(await api<Me>(page, '/me')).length, { timeout: 60_000 }).toBe(in30(before).length + 1)
  const fresh = in30(await api<Me>(page, '/me')).find((s) => s.amount === amount && !s.unstaking)
  expect(fresh, '/me shows the new stake').toBeTruthy()

  // Start the countdown on it (the only 30-day stake when none was there before).
  const row = t30.locator('[data-k=my-stakes] li').filter({ hasText: `${fmt(amount)} MATRIOSHKA` }).first()
  const startBtn = (await row.getByRole('button', { name: 'Start unstaking' }).count()) ? row.getByRole('button', { name: 'Start unstaking' }) : t30.getByRole('button', { name: 'Start unstaking' })
  await startBtn.click()
  const req = page.getByRole('dialog', { name: 'Start the 30-day countdown' })
  await expect(req).toContainText(`Starts unstaking your ${fmt(amount)} MATRIOSHKA in the 30-day pool. No tokens move now.`)
  await req.getByRole('button', { name: 'Sign with Test Wallet' }).click()
  await expect(result).toHaveAttribute('data-status', 'confirmed', { timeout: 90_000 })
  const unstakeSig = sentSignatures.at(-1)!
  expect(unstakeSig).not.toBe(stakeSig)
  await landed(unstakeSig)
  console.log(`request-unstake landed: ${unstakeSig}`)
  await expect
    .poll(async () => in30(await api<Me>(page, '/me')).some((s) => s.amount === amount && s.unstaking && !s.counts_this_round && !s.counts_next_round && !!s.unlock_at), { timeout: 60_000 })
    .toBe(true)
  await expect(t30.locator('[data-k=my-stakes] li[data-stake=countdown]')).toHaveCount(1, { timeout: 60_000 })
  await shot(page, 'after-stake')
})

// The Live view at 390 px and at desktop width (see playwright.config.ts):
// the mandate, shadow mode and the calibration ledger render from mocked API
// routes, and the wallet flow calls the right endpoints with a mocked Wallet
// Standard wallet (it signs nothing real and sends nothing anywhere).
import { expect, test, type Page, type Request } from '@playwright/test'
import { Keypair, PublicKey, SystemProgram, TransactionMessage, VersionedTransaction } from '@solana/web3.js'
import bs58 from 'bs58'
import * as fx from '../src/liveFixtures.ts'
import type { MandateView, SentResponse, TxResponse } from '../src/live.ts'

/** The mocked wallet's key: 32 bytes of 11. */
const OWNER_BYTES = new Array(32).fill(11)
const OWNER = new PublicKey(Uint8Array.from(OWNER_BYTES)).toBase58()
/** What the mocked wallet returns as the signature: 64 bytes of 7. */
const SIGNATURE = bs58.encode(new Uint8Array(64).fill(7))

/** An unsigned legacy transfer, paid by the owner (the API's shape). */
function unsignedTx(): string {
  const msg = new TransactionMessage({
    payerKey: new PublicKey(OWNER),
    recentBlockhash: 'EkSnNWid2cvwEVnVx9aBqawnmiCNiDgp3gUdkDPTKN1N',
    instructions: [SystemProgram.transfer({ fromPubkey: new PublicKey(OWNER), toPubkey: Keypair.generate().publicKey, lamports: 1 })],
  }).compileToLegacyMessage()
  return Buffer.from(new VersionedTransaction(msg).serialize()).toString('base64')
}

const built = (action: TxResponse['action'], lines: string[]): TxResponse => ({
  action,
  network: 'devnet',
  tx: unsignedTx(),
  bytes: 300,
  message: 'digest',
  summary: action === 'create' ? 'Create the Swig wallet and give the brain its limits' : 'Change the brain’s limits',
  lines,
  swig: { config: fx.CONFIG, wallet: fx.WALLET },
  last_valid_block_height: 1,
})

/** A Wallet Standard wallet in the page: connects as OWNER, and its
 * signAndSendTransaction records the bytes it was given. */
async function mockWallet(page: Page) {
  await page.addInitScript((owner: { bytes: number[]; address: string }) => {
    const w = window as unknown as { __walletSent: number[][] }
    w.__walletSent = []
    const account = {
      address: owner.address,
      publicKey: Uint8Array.from(owner.bytes),
      chains: ['solana:devnet', 'solana:mainnet'],
      features: ['solana:signAndSendTransaction', 'solana:signTransaction'],
    }
    let accounts: (typeof account)[] = []
    const listeners: ((p: unknown) => void)[] = []
    const wallet = {
      version: '1.0.0',
      name: 'Test Wallet',
      icon: 'data:image/svg+xml;base64,PHN2ZyB4bWxucz0iaHR0cDovL3d3dy53My5vcmcvMjAwMC9zdmciIHZpZXdCb3g9IjAgMCAxIDEiLz4=',
      chains: ['solana:devnet', 'solana:mainnet'],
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
        'solana:signAndSendTransaction': {
          version: '1.0.0',
          supportedTransactionVersions: ['legacy', 0],
          signAndSendTransaction: async (...inputs: { transaction: Uint8Array; chain: string }[]) => {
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
  }, { bytes: OWNER_BYTES, address: OWNER })
}

const afterChecks: (() => void)[] = []
test.afterEach(() => {
  for (const c of afterChecks.splice(0)) c()
})

type Mocks = { mandate: MandateView; tx?: TxResponse; sent?: SentResponse; shadow?: unknown; calibration?: unknown }

/** Serves the API from fixtures; returns the POSTs it received. */
async function mock(page: Page, m: Mocks) {
  const errors: string[] = []
  page.on('pageerror', (e) => errors.push(e.message))
  afterChecks.push(() => expect(errors, 'no uncaught errors in the page').toEqual([]))
  const posts: { path: string; body: Record<string, unknown>; auth: string | null }[] = []
  const json = (body: unknown) => ({ status: 200, contentType: 'application/json', body: JSON.stringify(body) })
  await page.route('**/api/**', (route) => {
    const req: Request = route.request()
    const path = new URL(req.url()).pathname
    if (req.method() === 'POST') posts.push({ path, body: req.postDataJSON(), auth: req.headers()['authorization'] ?? null })
    if (path === '/api/status')
      return route.fulfill(
        json({
          now: Date.now() * 1000,
          contract: 5,
          recorder: { events: 0, last_seq: 0 },
          engine: { connected: true, stats: { live: { state: 'ok', detail: '', in_flight: 0, unresolved: 0, sent: 3, landed: 2, failed: 1, not_landed: 0, unknown: 0, mismatches: [], reconciled_at: 0 } } },
        }),
      )
    if (path === '/api/mandate') return route.fulfill(json(m.mandate))
    if (path === '/api/mandate/tx' && m.tx) return route.fulfill(json(m.tx))
    if (path === '/api/mandate/sent' && m.sent) return route.fulfill(json(m.sent))
    if (path === '/api/shadow') return route.fulfill(json(m.shadow ?? fx.shadow))
    if (path === '/api/calibration') return route.fulfill(json(m.calibration ?? fx.calibration))
    if (path === '/api/calibration/gates') return route.fulfill(json(fx.gates))
    if (path === '/api/v1/universe') return route.fulfill(json({ pools: [{ instrument_id: 7, name: 'BONK / SOL', address: 'BonkPoo1111111111111111111111111111111111111' }] }))
    return route.fulfill({ status: 404, contentType: 'application/json', body: '{"error":"not mocked"}' })
  })
  return posts
}

async function noOverflow(page: Page) {
  const { sw, iw } = await page.evaluate(() => ({ sw: document.documentElement.scrollWidth, iw: innerWidth }))
  expect(sw, 'the page never scrolls sideways').toBeLessThanOrEqual(iw)
}

test('the panels render, labelled, without overflow', async ({ page }) => {
  await mock(page, { mandate: fx.mandateLive })
  await page.goto('/#/live')
  await expect(page.getByRole('heading', { name: 'Live', level: 1 })).toBeVisible()
  await expect(page.getByRole('link', { name: 'Live' })).toHaveAttribute('aria-current', 'page')

  // The mandate: the network in large type, the keys, the limits and what's left.
  const mandate = page.getByRole('region', { name: 'Mandate' })
  await expect(mandate.locator('[data-network=devnet]').first()).toContainText('DEVNET')
  await expect(mandate.getByText(fx.SESSION)).toBeVisible()
  await expect(mandate.getByText(fx.WALLET)).toBeVisible()
  await expect(mandate.locator('[data-k=balance]')).toContainText('0.3125 SOL')
  await expect(mandate.locator('[data-k=balance] [data-basis=live]')).toBeVisible()
  await expect(mandate.getByText('Role 3: the signer has the same limits')).toBeVisible()
  const sol = mandate.locator('tr[data-limit=sol]')
  await expect(sol.locator('[data-k=per]')).toContainText('0.5 SOL')
  await expect(sol.locator('[data-k=left]')).toHaveText('0.38 SOL')
  await expect(mandate.locator(`tr[data-limit="${fx.CAL}"] [data-k=left]`)).toHaveText('400 CAL')
  await expect(mandate.locator('[data-k=executor]')).toContainText('Live executor running')
  await expect(mandate.getByRole('tab')).toHaveText(['Change limits', 'Fund', 'Withdraw', 'Revoke'])

  // Shadow mode: labelled as mainnet simulations of paper decisions.
  const shadow = page.getByRole('region', { name: 'Shadow mode' })
  await expect(shadow.getByText('no money moved')).toBeVisible()
  await expect(shadow.locator('[data-basis=simulation]')).toBeVisible()
  await expect(shadow.locator('[data-k=success]')).toHaveText('57.1%')
  const agreement = shadow.locator('[data-k=agreement] tbody tr')
  await expect(agreement.first()).toContainText('-50 bps')
  await expect(agreement.first()).toContainText('+100 bps')
  await expect(shadow.locator('[data-k=failures] li').first()).toContainText('ExceededSlippage')
  await expect(shadow.locator('[data-k=failures] [data-k=count]').first()).toHaveText('2')
  await expect(shadow.locator('[data-k=skipped] li')).toHaveCount(2)
  await expect(shadow.locator('[data-k=recent] tbody tr')).toHaveCount(3)

  // The gates: read-only, no button that starts anything.
  const gates = page.getByRole('region', { name: 'Calibration gates' })
  await expect(gates.locator('[data-gate=live]')).toContainText('Live trading: passes')
  await expect(gates.locator('[data-gate=shadow]')).toContainText('Shadow mode agrees: not yet')
  await expect(gates.locator('[data-gate=shadow]')).toContainText('need 20 and 90%')
  await expect(gates.getByRole('button')).toHaveCount(0)

  // The calibration ledger: live beside paper, every live figure marked live.
  const ledger = page.getByRole('region', { name: 'Calibration ledger' })
  await expect(ledger.locator('[data-basis=live]').first()).toBeVisible()
  await expect(ledger.locator('[data-k=calibration-tiles] [data-basis=live]')).toHaveCount(4)
  await expect(ledger.locator('[data-k=calibration-tiles]')).toContainText('3 of 4')
  const rows = ledger.locator('tr[data-pair]')
  await expect(rows).toHaveCount(fx.calibration.pairs.length)
  await expect(rows.nth(0)).toContainText('BONK / SOL')
  await expect(rows.nth(0).locator('[data-k=landing]')).toHaveText('620 ms / 800 ms')
  await expect(rows.nth(0).locator('[data-k=network]')).toHaveText('0.000012 SOL / 0.000015 SOL')
  await expect(rows.nth(0).locator('[data-k=shortfall]')).toHaveText('-0.00005 SOL')
  await expect(rows.nth(1)).toContainText('#12')
  await expect(rows.nth(3).locator('[data-k=entry]')).toHaveText('Not landed / Filled')
  await expect(ledger.locator('[data-k=fit]')).toContainText('1,200 ms')
  await expect(ledger.locator('[data-k=fit]')).toContainText('pessimistic default')

  await noOverflow(page)
  await page.screenshot({ path: test.info().outputPath('live.png'), fullPage: true })
})

test('create: the wallet signs and sends, then the brain confirms', async ({ page }) => {
  await mockWallet(page)
  const tx = built('create', ['Creates a Swig wallet (9xQe…VFin) on DEVNET that your wallet owns.', 'At most 0.5 SOL out per day.'])
  const posts = await mock(page, {
    mandate: fx.mandateEmpty,
    tx,
    sent: { signature: SIGNATURE, status: 'landed', error: null, action: 'create', summary: 'Create', mandate_written: true, signer_reloaded: true, note: null, view: fx.mandateLive },
  })
  await page.goto('/#/live')
  const mandate = page.getByRole('region', { name: 'Mandate' })
  await expect(mandate.getByText('No Swig wallet yet')).toBeVisible()
  await expect(mandate.getByRole('button', { name: 'Review' })).toBeDisabled()

  await mandate.getByRole('button', { name: 'Connect Test Wallet' }).click()
  await expect(mandate.locator('[data-k=connected]')).toContainText(`Test Wallet: ${OWNER.slice(0, 4)}…${OWNER.slice(-4)}`)
  await mandate.getByPlaceholder('MB_OWNER_TOKEN').fill('owner-token')
  // The defaults: 0.5 SOL a day and USDC.
  await expect(mandate.getByLabel('SOL out per window')).toHaveValue('0.5')
  await expect(mandate.getByLabel('Token 1 name')).toHaveValue('USDC')
  await mandate.getByRole('button', { name: 'Review' }).click()

  // The styled confirmation says what it does; nothing is signed yet.
  const confirm = mandate.getByRole('dialog', { name: 'Create the Swig wallet and give the brain its limits' })
  await expect(confirm).toContainText('At most 0.5 SOL out per day.')
  await expect(confirm.locator('[data-network=devnet]')).toBeVisible()
  expect(await page.evaluate(() => (window as unknown as { __walletSent: number[][] }).__walletSent.length)).toBe(0)
  await confirm.getByRole('button', { name: 'Sign with Test Wallet' }).click()

  await expect(mandate.locator('[data-k=result]')).toHaveAttribute('data-status', 'landed')
  await expect(mandate.locator('[data-k=result]')).toContainText('Done. The signer has the new mandate.')
  // The view refreshed from the answer: the limits are there.
  await expect(mandate.locator('tr[data-limit=sol] [data-k=left]')).toHaveText('0.38 SOL')

  // The calls: build (owner token, the wallet's address, the limits), then sent.
  expect(posts.map((p) => p.path)).toEqual(['/api/mandate/tx', '/api/mandate/sent'])
  expect(posts[0].auth).toBe('Bearer owner-token')
  expect(posts[0].body).toEqual({
    action: 'create',
    owner: OWNER,
    limits: { sol_per_window: 0.5, window_hours: 24, tokens: [{ mint: fx.USDC, amount: 75, symbol: 'USDC' }] },
  })
  expect(posts[1].body).toEqual({ signature: SIGNATURE })
  // The wallet got exactly the API's transaction.
  const sent = await page.evaluate(() => (window as unknown as { __walletSent: number[][] }).__walletSent)
  expect(sent).toHaveLength(1)
  expect(Buffer.from(sent[0]).toString('base64')).toBe(tx.tx)
  await noOverflow(page)
})

test('after an action the panel keeps polling the mandate', async ({ page }) => {
  await page.clock.install()
  await mockWallet(page)
  const m: Mocks = {
    mandate: fx.mandateEmpty,
    tx: built('create', ['Creates a Swig wallet (9xQe…VFin) on DEVNET that your wallet owns.']),
    sent: { signature: SIGNATURE, status: 'landed', error: null, action: 'create', summary: 'Create', mandate_written: true, signer_reloaded: true, note: null, view: fx.mandateLive },
  }
  await mock(page, m)
  await page.goto('/#/live')
  const mandate = page.getByRole('region', { name: 'Mandate' })
  await mandate.getByRole('button', { name: 'Connect Test Wallet' }).click()
  await mandate.getByPlaceholder('MB_OWNER_TOKEN').fill('owner-token')
  await mandate.getByRole('button', { name: 'Review' }).click()
  await mandate.getByRole('dialog').getByRole('button', { name: 'Sign with Test Wallet' }).click()
  // The action's answer is shown at once.
  await expect(mandate.locator('[data-k=result]')).toHaveAttribute('data-status', 'landed')
  await expect(mandate.locator('[data-k=balance]')).toContainText('0.3125 SOL')

  // The wallet changes on chain afterwards (the signer spends, someone
  // funds it): the next 10 s poll shows it.
  const live = fx.mandateLive as Extract<MandateView, { configured: true }>
  m.mandate = { ...live, swig: { ...live.swig!, balance_lamports: 500_000_000 } }
  await page.clock.runFor(10_500)
  await expect(mandate.locator('[data-k=balance]')).toContainText('0.5 SOL')
})

test('change limits with the per-mint list, then cancel', async ({ page }) => {
  await mockWallet(page)
  const posts = await mock(page, { mandate: fx.mandateLive, tx: built('update', ['Replaces the brain’s limits:', 'NEW: at most 500 out per day.']) })
  await page.goto('/#/live')
  const mandate = page.getByRole('region', { name: 'Mandate' })
  await mandate.getByRole('button', { name: 'Connect Test Wallet' }).click()
  await mandate.getByPlaceholder('MB_OWNER_TOKEN').fill('owner-token')
  // The form starts from the chain: USDC and CAL.
  await expect(mandate.getByLabel('Token 2 name')).toHaveValue('CAL')
  await expect(mandate.getByLabel('Token 2 amount')).toHaveValue('1000')
  await mandate.getByRole('button', { name: 'Add token' }).click()
  const mint = Keypair.generate().publicKey.toBase58()
  await mandate.getByLabel('Token 3 mint').fill(mint)
  await mandate.getByLabel('Token 3 name').fill('NEW')
  await mandate.getByLabel('Token 3 amount').fill('500')
  await mandate.getByLabel('Token 1 amount').fill('-1')
  await mandate.getByRole('button', { name: 'Review' }).click()
  await expect(mandate.getByRole('alert')).toContainText('must be positive')
  expect(posts).toHaveLength(0)
  await mandate.getByRole('button', { name: 'Remove token 1' }).click()
  await mandate.getByRole('button', { name: 'Review' }).click()
  const confirm = mandate.getByRole('dialog')
  await expect(confirm).toContainText('NEW: at most 500 out per day.')
  expect(posts[0].body).toEqual({
    action: 'update',
    owner: OWNER,
    limits: {
      sol_per_window: 0.5,
      window_hours: 24,
      tokens: [
        { mint: fx.CAL, amount: 1000, symbol: 'CAL' },
        { mint, amount: 500, symbol: 'NEW' },
      ],
    },
  })
  await confirm.getByRole('button', { name: 'Cancel' }).click()
  await expect(mandate.getByRole('dialog')).toHaveCount(0)
  expect(posts.map((p) => p.path)).toEqual(['/api/mandate/tx'])

  // Fund and revoke build the right requests.
  await mandate.getByRole('tab', { name: 'Fund' }).click()
  await mandate.getByLabel('Amount in SOL').fill('0.3')
  await mandate.getByRole('button', { name: 'Review' }).click()
  await expect(mandate.getByRole('dialog')).toBeVisible()
  expect(posts[1].body).toEqual({ action: 'fund', owner: OWNER, lamports: 300_000_000 })
  await mandate.getByRole('button', { name: 'Cancel' }).click()
  await mandate.getByRole('tab', { name: 'Revoke' }).click()
  await mandate.getByRole('button', { name: 'Review' }).click()
  expect(posts[2].body).toEqual({ action: 'revoke', owner: OWNER })
  await noOverflow(page)
})

test('mainnet is marked; no wallet installed; the mandate off; shadow off', async ({ page }) => {
  const main = { ...fx.mandateLive, network: { name: 'mainnet', label: 'MAINNET', public_rpc: 'https://api.mainnet-beta.solana.com', chain: 'solana:mainnet' } } as MandateView
  await mock(page, { mandate: main, shadow: fx.shadowEmpty, calibration: fx.calibrationEmpty })
  await page.goto('/#/live')
  const mandate = page.getByRole('region', { name: 'Mandate' })
  await expect(mandate.locator('[data-network=mainnet]')).toContainText('MAINNET')
  await expect(mandate.locator('[data-network=mainnet]')).toContainText('real money')
  await expect(mandate.getByText('No wallet found in this browser')).toBeVisible()
  for (const w of ['Phantom', 'Backpack', 'Solflare']) await expect(mandate.getByRole('link', { name: w })).toBeVisible()
  const shadow = page.getByRole('region', { name: 'Shadow mode' })
  await expect(shadow.getByText('Off: MB_SHADOW_PAYER not set')).toBeVisible()
  await expect(shadow.getByText('No simulated failures.')).toBeVisible()
  await expect(page.getByRole('region', { name: 'Calibration ledger' }).getByText('No calibration trades yet.')).toBeVisible()
  await noOverflow(page)

  await page.unrouteAll()
  await mock(page, { mandate: fx.mandateOff })
  await page.reload()
  await expect(page.getByRole('region', { name: 'Mandate' })).toContainText('Off: no RPC for devnet')
  await noOverflow(page)
})

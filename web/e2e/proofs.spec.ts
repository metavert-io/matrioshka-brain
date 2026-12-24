// The Proofs view at 390 px and at desktop width (see playwright.config.ts):
// the recent batches, looking a record up, "Verify on Solana" computed in
// the browser against a mocked public RPC (never the real one), a tampered
// record, a failing transaction, a batch not landed yet, a record not in a
// batch yet, and the proof links from the other views.
import { expect, test, type Page, type Route } from '@playwright/test'
import { checkAfterEach, markRelayMocked, mockApi, noOverflow, type Overrides, expectCurrent } from './mockApi.ts'
import * as pf from '../src/proofsFixtures.ts'
import { memoText } from '../src/proofs.ts'

checkAfterEach()

type Rpc = { bodies: unknown[] }

/** Mocks Solana's public RPCs and this site's relay (mainnet's default:
 * the public RPC refuses web pages); every other Solana host is refused,
 * so a test can never reach a real one. `answer` is the getTransaction
 * result (null: not found), or 'down' to fail the request. */
async function mockRpc(page: Page, answer: unknown | 'down'): Promise<Rpc> {
  const rpc: Rpc = { bodies: [] }
  await page.route(/solana\.com/, (route) => route.abort())
  markRelayMocked(page)
  await page.route('**/api/community/rpc', async (route: Route) => {
    rpc.bodies.push(route.request().postDataJSON())
    if (answer === 'down') return route.abort()
    return route.fulfill({ status: 200, contentType: 'application/json', body: JSON.stringify({ jsonrpc: '2.0', id: 1, result: answer }) })
  })
  await page.route(/^https:\/\/api\.(mainnet-beta|devnet)\.solana\.com\/?$/, async (route: Route) => {
    if (route.request().method() === 'OPTIONS') return route.fulfill({ status: 204, headers: { 'access-control-allow-origin': '*', 'access-control-allow-headers': 'content-type' } })
    rpc.bodies.push(route.request().postDataJSON())
    if (answer === 'down') return route.abort()
    return route.fulfill({
      status: 200,
      contentType: 'application/json',
      headers: { 'access-control-allow-origin': '*' },
      body: JSON.stringify({ jsonrpc: '2.0', id: 1, result: answer }),
    })
  })
  return rpc
}

async function open(page: Page, hash: string, overrides: Overrides = {}) {
  await mockApi(page, 'normal', overrides)
  await page.goto(`/${hash}`)
  await expect(page.getByRole('heading', { level: 1, name: 'Proofs' })).toBeVisible()
}

const checks = (page: Page) => page.getByRole('region', { name: 'Verify on Solana' })
const checkState = (page: Page, id: string) => checks(page).locator(`[data-check=${id}]`)

test('recent batches, the anchor key and what is waiting', async ({ page }) => {
  await mockRpc(page, null)
  await open(page, '#/proofs')
  const batches = page.getByRole('region', { name: 'Recent batches', exact: true })
  await expect(batches.locator('tbody tr')).toHaveCount(3)
  const nine = batches.locator('tr[data-batch="9"]')
  await expect(nine).toContainText('journal records 100–104')
  await expect(nine).toContainText('On Solana')
  await expect(nine.getByRole('link', { name: 'View transaction' })).toHaveAttribute('href', `https://explorer.solana.com/tx/${pf.SIGNATURE}`)
  const eleven = batches.locator('tr[data-batch="11"]')
  await expect(eleven).toContainText('Waiting to land')
  await expect(eleven).toContainText('memo 12')
  await expect(eleven).toContainText('not yet')
  await expect(batches.locator('[data-k=anchor-key]')).toHaveText(pf.ANCHOR_KEY)
  // PoF Phase 0: the key is pinned, and every batch's leaves are a link away.
  await expect(batches.locator('[data-k=anchor-key-pinned]')).toContainText('anchoring refuses any other key')
  await expect(nine.locator('[data-k=leaves]')).toHaveAttribute('href', '/api/anchors/9/leaves')
  await expect(eleven.locator('[data-k=leaves]')).toHaveAttribute('href', '/api/anchors/11/leaves')
  await expect(batches).toContainText('37 records')
  await expect(batches).toContainText('Solana mainnet')
  await expect(batches).toContainText('0.0412 SOL left for fees')
  await noOverflow(page)
})

test('look a record up, then verify it on Solana from the browser', async ({ page }) => {
  const rpc = await mockRpc(page, pf.getTransaction(pf.proof.memo))
  await open(page, '#/proofs')
  await page.getByRole('textbox', { name: 'Record' }).fill('102')
  await page.getByRole('button', { name: 'Look up' }).click()
  await expect(page).toHaveURL(/#\/proofs\/journal:102$/)
  const card = page.getByRole('region', { name: 'Proof of journal record 102' })
  await expect(card.locator('[data-k=leaf]')).toHaveText(pf.proof.leaf)
  await expect(card.locator('[data-k=root]')).toHaveText(pf.proof.root)
  await expect(card.locator('[data-k=path] li')).toHaveCount(3)
  await expect(card.locator('[data-k=memo]')).toHaveText(pf.proof.memo)
  await expect(card.locator('[data-k=current]')).toContainText('is the same as what was committed')
  await expect(card.getByText('Batch 9: record 3 of 5')).toBeVisible()
  // The record's bytes, readable.
  await card.getByText(/What was committed \(8 bytes\)/).click()
  await expect(card.locator('[data-k=content]')).toHaveText('record 2')
  // The anchor key, compared with the one the brain publishes.
  await expect(card.locator('[data-k=proof-key]')).toHaveText(pf.ANCHOR_KEY)
  await expect(card.locator('[data-k=key-note]')).toHaveAttribute('data-key-match', 'yes')
  // Before asking Solana, no slot or time is shown as fact.
  await expect(card.getByText('Sent to Solana (verify to read when)')).toBeVisible()
  await expect(card.locator('[data-k=chain-landing]')).toContainText('read from Solana when you verify')
  // The offline checks have run by themselves; nothing has asked Solana yet.
  for (const id of ['read', 'leaf', 'path', 'memo']) await expect(checkState(page, id)).toHaveAttribute('data-state-check', 'pass')
  await expect(checkState(page, 'landed')).toHaveAttribute('data-state-check', 'not_run')
  expect(rpc.bodies).toEqual([])

  const button = checks(page).getByRole('button', { name: 'Verify on Solana' })
  const box = await button.boundingBox()
  expect(box!.height, 'a touch-sized button').toBeGreaterThanOrEqual(44)
  await expect(checks(page)).toContainText('through this site’s relay (Solana’s public RPC refuses web pages)')
  await button.click()
  await expect(checks(page).locator('[data-verify]')).toHaveAttribute('data-verify', 'verified')
  await expect(checks(page).locator('[data-verify]')).toContainText('Verified on Solana')
  for (const id of ['landed', 'signer', 'chain_memo', 'landing']) await expect(checkState(page, id)).toHaveAttribute('data-state-check', 'pass')
  // The slot and time are Solana's.
  await expect(card.locator('[data-k=chain-landing]')).toContainText('slot 389,120,455')
  await expect(card.locator('[data-k=chain-landing]')).toContainText('as Solana reports it')
  await expect(card.getByText(/^On Solana since /)).toBeVisible()
  expect(rpc.bodies).toEqual([
    {
      jsonrpc: '2.0',
      id: 1,
      method: 'getTransaction',
      params: [pf.SIGNATURE, { encoding: 'json', maxSupportedTransactionVersion: 1, commitment: 'confirmed' }],
    },
  ])
  await noOverflow(page)
})

test('an anchor sent as a version-1 transaction verifies too', async ({ page }) => {
  // A node refuses a version-1 transaction to a request asking for less
  // (SIMD-0385); the page asks for version 1, so it gets the transaction.
  const rpc = await mockRpc(page, pf.getTransaction(pf.proof.memo, { version: 1 }))
  await open(page, '#/proofs/journal:102')
  await checks(page).getByRole('button', { name: 'Verify on Solana' }).click()
  await expect(checks(page).locator('[data-verify]')).toHaveAttribute('data-verify', 'verified')
  for (const id of ['landed', 'signer', 'chain_memo', 'landing']) await expect(checkState(page, id)).toHaveAttribute('data-state-check', 'pass')
  expect((rpc.bodies[0] as { params: [string, { maxSupportedTransactionVersion: number }] }).params[1].maxSupportedTransactionVersion).toBe(1)
})

test('a tampered record is not verified, and Solana is never asked', async ({ page }) => {
  const rpc = await mockRpc(page, pf.getTransaction(pf.proof.memo))
  await open(page, '#/proofs/journal:102', { '/api/proofs/journal:102': { ...pf.views['journal:102'], proof: pf.tampered, current_matches: false } })
  const v = checks(page).locator('[data-verify]')
  await expect(v).toHaveAttribute('data-verify', 'not_verified')
  await expect(v).toHaveAttribute('data-code', 'leaf')
  await expect(v).toContainText('Not verified: the record differs from what was committed.')
  await expect(checkState(page, 'read')).toHaveAttribute('data-state-check', 'pass')
  await expect(checkState(page, 'leaf')).toHaveAttribute('data-state-check', 'fail')
  await expect(checkState(page, 'path')).toHaveAttribute('data-state-check', 'not_run')
  await expect(page.locator('[data-k=current]')).toContainText('differs from what was committed')
  await expect(checks(page).getByRole('button', { name: 'Verify on Solana' })).toHaveCount(0)
  expect(rpc.bodies).toEqual([])
  await noOverflow(page)
})

test('a transaction that does not carry the batch note is not verified', async ({ page }) => {
  await mockRpc(page, pf.getTransaction(memoText(new Uint8Array(32), 9, 5)))
  await open(page, '#/proofs/journal:102')
  await checks(page).getByRole('button', { name: 'Verify on Solana' }).click()
  const v = checks(page).locator('[data-verify]')
  await expect(v).toHaveAttribute('data-code', 'chain_memo')
  await expect(v).toContainText("Not verified: the transaction on Solana doesn't carry this batch's note.")
  await expect(checkState(page, 'landed')).toHaveAttribute('data-state-check', 'pass')
  await expect(checkState(page, 'signer')).toHaveAttribute('data-state-check', 'pass')
  await expect(checkState(page, 'chain_memo')).toHaveAttribute('data-state-check', 'fail')
})

test('a transaction at another slot than the proof says is not verified', async ({ page }) => {
  await mockRpc(page, pf.getTransaction(pf.proof.memo, { slot: pf.proof.landing!.slot + 40 }))
  await open(page, '#/proofs/journal:102')
  await checks(page).getByRole('button', { name: 'Verify on Solana' }).click()
  const v = checks(page).locator('[data-verify]')
  await expect(v).toHaveAttribute('data-code', 'landing')
  await expect(v).toContainText('Not verified: the slot or time the proof gives is not the one Solana reports.')
  await expect(checkState(page, 'chain_memo')).toHaveAttribute('data-state-check', 'pass')
  await expect(checkState(page, 'landing')).toHaveAttribute('data-state-check', 'fail')
  // What Solana said is what is shown.
  await expect(page.locator('[data-k=chain-landing]')).toContainText(`slot 389,120,495`)
})

test('a record changed since it was committed is not verified, as mb verify says', async ({ page }) => {
  await mockRpc(page, pf.getTransaction(pf.proof.memo))
  await open(page, '#/proofs/journal:102', { '/api/proofs/journal:102': { ...pf.views['journal:102'], current_matches: false } })
  await checks(page).getByRole('button', { name: 'Verify on Solana' }).click()
  const v = checks(page).locator('[data-verify]')
  await expect(v).toHaveAttribute('data-verify', 'not_verified')
  await expect(v).toHaveAttribute('data-code', 'changed')
  await expect(v).toContainText('Not verified: the record has changed since it was committed.')
  await expect(checks(page).getByText('Verified on Solana')).toHaveCount(0)
})

test('a key other than the one the brain publishes is pointed out', async ({ page }) => {
  await mockRpc(page, null)
  await open(page, '#/proofs/journal:102', { '/api/anchors': { ...pf.anchors(Date.now()), anchor_key: 'NewKey1111111111111111111111111111111111111' } })
  const note = page.locator('[data-k=key-note]')
  await expect(note).toHaveAttribute('data-key-match', 'no')
  await expect(note).toContainText('not the key this brain publishes now')
})

test('a record in a batch given up: said so, nothing to check on Solana, no polling', async ({ page }) => {
  const rpc = await mockRpc(page, null)
  const asked: Record<string, number> = {}
  page.on('request', (r) => {
    const m = /\/api\/proofs\/(.+)$/.exec(new URL(r.url()).pathname)
    if (m) asked[m[1]] = (asked[m[1]] ?? 0) + 1
  })
  await page.clock.install()
  await open(page, '#/proofs/memo:14')
  const card = page.getByRole('region', { name: 'Proof of memo 14' })
  await expect(card.getByText('Given up before it landed', { exact: true })).toBeVisible()
  await expect(card.locator('[data-k=given-up]')).toContainText('not on Solana')
  for (const id of ['read', 'leaf', 'path', 'memo']) await expect(checkState(page, id)).toHaveAttribute('data-state-check', 'pass')
  await expect(checks(page).locator('[data-k=failed-note]')).toContainText('nothing on Solana to check')
  await expect(checks(page)).not.toContainText('run once the batch lands')
  await expect(checks(page).getByRole('button')).toHaveCount(0)
  await expect(card).not.toContainText('checks again by itself')
  await noOverflow(page)
  // The page doesn't keep asking (a pending one is asked every 30 s).
  const before = asked['memo:14']
  expect(before).toBeGreaterThan(0)
  await page.clock.runFor(95_000)
  expect(asked['memo:14']).toBe(before)
  await page.getByRole('textbox', { name: 'Record' }).fill('memo:12')
  await page.getByRole('button', { name: 'Look up' }).click()
  await expect(page.getByRole('region', { name: 'Proof of memo 12' })).toBeVisible()
  const pending = asked['memo:12']
  await page.clock.runFor(65_000)
  await expect.poll(() => asked['memo:12']).toBeGreaterThan(pending)
  expect(rpc.bodies).toEqual([])
})

test('another signer, and an RPC that is down, are said plainly', async ({ page }) => {
  await mockRpc(page, pf.getTransaction(pf.proof.memo, { signer: 'Someone1111111111111111111111111111111111111' }))
  await open(page, '#/proofs/journal:102')
  await checks(page).getByRole('button', { name: 'Verify on Solana' }).click()
  await expect(checks(page).locator('[data-verify]')).toHaveAttribute('data-code', 'signer')
  await expect(checks(page).locator('[data-verify]')).toContainText("wasn't signed by this brain's anchor key")

  await page.unrouteAll({ behavior: 'ignoreErrors' })
  await mockApi(page, 'normal')
  await mockRpc(page, 'down')
  await page.reload()
  await checks(page).getByRole('button', { name: 'Verify on Solana' }).click()
  await expect(checks(page).locator('[data-verify]')).toHaveAttribute('data-verify', 'unreachable')
  await expect(checks(page).locator('[data-verify]')).toContainText(/Couldn't check on Solana: .+ didn't answer/)
})

test('a batch not landed yet: the offline checks pass, the rest waits', async ({ page }) => {
  const rpc = await mockRpc(page, null)
  await open(page, '#/proofs/memo:12')
  const card = page.getByRole('region', { name: 'Proof of memo 12' })
  await expect(card.getByText('Waiting to land on Solana')).toBeVisible()
  await expect(card).toContainText('Not on Solana yet')
  for (const id of ['read', 'leaf', 'path', 'memo']) await expect(checkState(page, id)).toHaveAttribute('data-state-check', 'pass')
  await expect(checkState(page, 'landed')).toHaveAttribute('data-state-check', 'not_run')
  await expect(checks(page)).toContainText('The checks that need Solana run once the batch lands.')
  await expect(checks(page).getByRole('button')).toHaveCount(0)
  await expect(checks(page).locator('[data-verify]')).toHaveCount(0)
  expect(rpc.bodies).toEqual([])
  await noOverflow(page)
})

test('a record not in a batch yet, one the brain lacks, and a bad name', async ({ page }) => {
  await mockRpc(page, null)
  await open(page, '#/proofs/memo:13')
  await expect(page.locator('[data-state=empty]')).toContainText('Not in a batch yet')
  await expect(page.locator('[data-state=empty]')).toContainText('It goes into the next batch.')
  await page.getByRole('textbox', { name: 'Record' }).fill('journal:999')
  await page.getByRole('button', { name: 'Look up' }).click()
  await expect(page.locator('[data-state=empty]')).toContainText('The brain has no journal record 999')
  await page.getByRole('textbox', { name: 'Record' }).fill('model:abc')
  await page.getByRole('button', { name: 'Look up' }).click()
  await expect(page.getByRole('alert')).toContainText('A model is named by its 64-character hash.')
  await expect(page).toHaveURL(/#\/proofs\/journal:999$/)
  await noOverflow(page)
})

test('records in the other views link to their proofs', async ({ page }) => {
  await mockRpc(page, null)
  await mockApi(page, 'normal')
  await page.goto('/#/execution')
  const journal = page.getByRole('region', { name: 'Journal', exact: true })
  const link = journal.locator('a[data-proof^="journal:"]').first()
  await expect(link).toBeVisible()
  const record = await link.getAttribute('data-proof')
  await expect(page.getByRole('region', { name: 'Fills', exact: true }).locator('a[data-proof^="journal:"]').first()).toBeVisible()
  await expect(page.getByRole('region', { name: 'Closed trades', exact: true }).locator('a[data-proof^="journal:"]').first()).toBeVisible()
  await expect(page.getByRole('region', { name: 'Policies', exact: true }).locator('a[data-proof^="policy:"]').first()).toBeVisible()
  await link.click()
  await expect(page).toHaveURL(new RegExp(`#/proofs/${record}$`))
  await expect(page.getByRole('heading', { level: 1, name: 'Proofs' })).toBeVisible()
  await expectCurrent(page, 'Proofs')

  await page.goto('/#/memo/17')
  await expect(page.locator('a[data-proof="memo:17"]')).toBeVisible()
  await page.goto('/#/opportunities/bonk-breakout-a1')
  await expect(page.locator('a[data-proof^="proposal:"]').first()).toBeVisible()
  await page.goto('/#/lab')
  await expect(page.locator('a[data-proof^="model:"]')).toBeVisible()
})

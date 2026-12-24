// The pages under the brain's security headers: `vite preview` sends
// web/security-headers.json, the same file the brain sends with every answer
// (community/web.rs), so the built app runs here under the real
// Content-Security-Policy. No page may trip it: the Brain Cam (its 3D scene),
// the full-screen stream OBS loads directly and the broadcast view, Holders,
// Markets and a pool, Ask's panel, the Developers pages (Proof of Foresight's
// docs among them), a coin check, Proofs
// (and its verifier asking Solana where the policy lets it: the public RPCs
// and a local test chain; an RPC the visitor gives outside those is never
// asked, and the page says to use `mb verify` or verify_anchor.py) and the
// owner's Live page. connect-src allows nothing wider (review F11).
import { expect, test, type Page, type Route } from '@playwright/test'
import { checkAfterEach, mockApi } from './mockApi.ts'
import { BONK_POOL } from '../src/viewFixtures.ts'
import { GRAD_MINT } from '../src/community/check/checkFixtures.ts'
import { signedOut } from '../src/community/ask/askFixtures.ts'
import * as pf from '../src/proofsFixtures.ts'

checkAfterEach()

/** Every CSP violation the page reports, from the event and the console. */
async function watch(page: Page) {
  const seen: string[] = []
  page.on('console', (m) => {
    if (/content security policy/i.test(m.text())) seen.push(m.text())
  })
  await page.exposeFunction('__cspViolation', (s: string) => seen.push(s))
  await page.addInitScript(() => {
    document.addEventListener('securitypolicyviolation', (e) => {
      ;(window as unknown as { __cspViolation: (s: string) => void }).__cspViolation(`${e.effectiveDirective} ${e.blockedURI} ${e.sourceFile}:${e.lineNumber}`)
    })
  })
  return seen
}

const PAGES: { hash: string; ready: (p: Page) => Promise<void> }[] = [
  { hash: '#/braincam', ready: (p) => expect(p.getByTestId('braincam-scene')).toHaveAttribute('data-backend', /^(webgpu|webgl)$/, { timeout: 20_000 }) },
  { hash: '#/braincam/stream', ready: (p) => expect(p.getByTestId('braincam-scene')).toHaveAttribute('data-backend', /^(webgpu|webgl)$/, { timeout: 20_000 }) },
  { hash: '#/braincam/stream?broadcast=1', ready: (p) => expect(p.getByTestId('braincam-scene')).toHaveAttribute('data-backend', /^(webgpu|webgl)$/, { timeout: 20_000 }) },
  { hash: '#/holders', ready: (p) => expect(p.getByRole('heading', { level: 1, name: 'Holders' })).toBeVisible() },
  { hash: '#/markets', ready: (p) => expect(p.getByRole('heading', { level: 1, name: 'Markets' })).toBeVisible() },
  { hash: `#/pool/${BONK_POOL}`, ready: (p) => expect(p.getByRole('heading', { level: 1, name: /BONK/ })).toBeVisible() },
  { hash: '#/developers', ready: (p) => expect(p.getByRole('heading', { level: 1 }).first()).toBeVisible() },
  { hash: '#/developers/api', ready: (p) => expect(p.getByRole('heading', { level: 1 }).first()).toBeVisible() },
  { hash: '#/developers/keys', ready: (p) => expect(p.getByRole('heading', { level: 1 }).first()).toBeVisible() },
  // Proof of Foresight: the introduction, the chapters with the paper's diagrams, the guide's chart, a guide page with code
  // tabs, the spec and the pump.fun profile.
  { hash: '#/developers/pof', ready: (p) => expect(p.getByRole('heading', { level: 1, name: 'Proof of Foresight' })).toBeVisible() },
  { hash: '#/developers/pof/whitepaper/protocol', ready: (p) => expect(p.locator('[data-figure="memo-chain"] svg')).toBeVisible() },
  { hash: '#/developers/pof/whitepaper/counting', ready: (p) => expect(p.locator('[data-figure="ladder"] svg')).toBeVisible() },
  { hash: '#/developers/pof/whitepaper/references', ready: (p) => expect(p.getByRole('heading', { level: 1, name: 'References' })).toBeVisible() },
  { hash: '#/developers/pof/guide/scoring', ready: (p) => expect(p.getByTestId('pof-brier')).toBeVisible() },
  { hash: '#/developers/pof/guide/producing', ready: (p) => expect(p.getByTestId('pof-code-tabs').first()).toBeVisible() },
  { hash: '#/developers/pof/spec/9-verification', ready: (p) => expect(p.getByRole('heading', { level: 1, name: '9. Verification' })).toBeVisible() },
  { hash: '#/developers/pof/spec/profile-pumpfun', ready: (p) => expect(p.locator('#h-3-outcome-pumpswap-reserve-twab-below-1')).toBeAttached() },
  { hash: `#/check/${GRAD_MINT}`, ready: (p) => expect(p.getByRole('heading', { level: 1, name: 'Check a coin' })).toBeVisible() },
  { hash: '#/proofs', ready: (p) => expect(p.getByRole('heading', { level: 1, name: 'Proofs' })).toBeVisible() },
  { hash: '#/live', ready: (p) => expect(p.getByRole('heading', { level: 1, name: 'Live' })).toBeVisible() },
]

test('the security headers are sent with the page', async ({ page }) => {
  await mockApi(page, 'normal')
  const r = await page.goto('/#/holders')
  const h = r!.headers()
  expect(h['content-security-policy']).toContain("script-src 'self';")
  expect(h['content-security-policy']).not.toMatch(/script-src[^;]*unsafe/)
  expect(h['content-security-policy']).toContain("frame-ancestors 'none'")
  expect(h['content-security-policy']).toContain(
    "connect-src 'self' https://api.mainnet-beta.solana.com https://api.devnet.solana.com wss://api.mainnet-beta.solana.com wss://api.devnet.solana.com http://127.0.0.1:* http://localhost:*;",
  )
  expect(h['x-frame-options']).toBe('DENY')
  expect(h['x-content-type-options']).toBe('nosniff')
  expect(h['referrer-policy']).toBe('strict-origin-when-cross-origin')
  expect(h['strict-transport-security']).toBe('max-age=31536000')
})

for (const { hash, ready } of PAGES) {
  test(`no CSP violation on ${hash}`, async ({ page }) => {
    test.setTimeout(60_000)
    const seen = await watch(page)
    await mockApi(page, 'normal')
    await page.goto(`/${hash}`)
    await ready(page)
    // Let images, fonts and late loads land.
    await page.waitForLoadState('networkidle')
    await page.waitForTimeout(1500)
    expect(seen).toEqual([])
  })
}

test('no CSP violation in Ask the Brain', async ({ page }) => {
  test.setTimeout(60_000)
  const seen = await watch(page)
  await mockApi(page, 'normal', { '/api/community/ask': signedOut(Date.now()) })
  await page.goto('/#/braincam')
  await page.getByTestId('ask-button').click()
  await expect(page.getByTestId('ask-panel')).toBeVisible({ timeout: 20_000 })
  await expect(page.getByTestId('ask-panel').getByRole('heading', { name: 'Ask the Brain' })).toBeVisible()
  await page.waitForTimeout(1500)
  expect(seen).toEqual([])
})

// The Proofs verifier asks Solana from the browser: a localnet proof asks a
// local validator (http://127.0.0.1:8899) and "Use another Solana RPC" takes
// a public RPC; an RPC outside the policy is never asked: the page says the
// browser can't and names the verifiers that can (review F11). The RPCs are
// mocked here.
test('no CSP violation when Proofs verifies on a local chain or another RPC', async ({ page }) => {
  test.setTimeout(60_000)
  const seen = await watch(page)
  const asked: string[] = []
  const answer = async (route: Route) => {
    if (route.request().method() === 'OPTIONS') return route.fulfill({ status: 204, headers: { 'access-control-allow-origin': '*', 'access-control-allow-headers': 'content-type' } })
    asked.push(route.request().url())
    return route.fulfill({
      status: 200,
      contentType: 'application/json',
      headers: { 'access-control-allow-origin': '*' },
      body: JSON.stringify({ jsonrpc: '2.0', id: 1, result: pf.getTransaction(pf.proof.memo) }),
    })
  }
  await page.route(/^http:\/\/127\.0\.0\.1:8899\/?$/, answer)
  await page.route(/^https:\/\/api\.devnet\.solana\.com\/?$/, answer)
  await page.route(/^https:\/\/rpc\.example\.org\/?$/, answer)
  const view = pf.views['journal:102']
  await mockApi(page, 'normal', { '/api/proofs/journal:102': { ...view, proof: { ...pf.proof, network: 'localnet' } } })
  await page.goto('/#/proofs/journal:102')
  const checks = page.getByRole('region', { name: 'Verify on Solana' })
  await expect(checks).toContainText('Asks 127.0.0.1:8899')
  await checks.getByRole('button', { name: 'Verify on Solana' }).click()
  await expect(checks.locator('[data-verify]')).toHaveAttribute('data-verify', 'verified')
  await checks.getByText('Use another Solana RPC').click()
  await checks.getByRole('textbox').fill('https://api.devnet.solana.com')
  await checks.getByRole('button', { name: 'Check again' }).click()
  await expect.poll(() => asked.length).toBe(2)
  await expect(checks.locator('[data-verify]')).toHaveAttribute('data-verify', 'verified')
  // Outside the policy: never asked, and said plainly (not "unreachable").
  await checks.getByRole('textbox').fill('https://rpc.example.org')
  await expect(checks.locator('[data-k="rpc-not-allowed"]')).toContainText('Your browser can only check against Solana’s public RPCs')
  await expect(checks.locator('[data-k="rpc-not-allowed"]')).toContainText('mb verify')
  await expect(checks.locator('[data-k="rpc-not-allowed"]')).toContainText('scripts/verify_anchor.py')
  await expect(checks.getByRole('button', { name: 'Check again' })).toBeDisabled()
  await expect(checks.locator('[data-verify="unreachable"]')).toHaveCount(0)
  await page.waitForTimeout(500)
  expect(asked).toHaveLength(2)
  expect(asked[0]).toMatch(/^http:\/\/127\.0\.0\.1:8899/)
  expect(asked[1]).toMatch(/^https:\/\/api\.devnet\.solana\.com/)
  expect(seen).toEqual([])
})

// The policy itself stops a request to any other host: a page can't send
// what it holds anywhere else (review F11).
test('the policy refuses a connection to any other host', async ({ page }) => {
  const seen = await watch(page)
  await mockApi(page, 'normal')
  await page.goto('/#/holders')
  await expect(page.getByRole('heading', { level: 1, name: 'Holders' })).toBeVisible()
  const refused = await page.evaluate(() =>
    fetch('https://elsewhere.example/collect', { method: 'POST', body: 'x' }).then(
      () => false,
      () => true,
    ),
  )
  expect(refused).toBe(true)
  await expect.poll(() => seen.some((s) => s.startsWith('connect-src https://elsewhere.example'))).toBe(true)
})

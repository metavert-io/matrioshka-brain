// Wallet Forensics' validation report on the tools page (#/forensics/tools): after a
// measured pass (when, on what, each behavioural link type's measured
// precision and recall, the families' independence, the model, failure
// examples without wallets, the report's Markdown and JSON), after a pass
// over too little tape ("not enough yet"), and before any pass. Built on the
// brain's own answers (validationFixtures.ts). The section is for holders
// for now: the visitor here is one (accessFixtures.ts). No sideways
// scrolling at either size. FORENSICS_SHOTS=<dir> keeps screenshots.
import { expect, test, type Page } from '@playwright/test'
import { checkAfterEach, mockApi, noOverflow } from './mockApi.ts'
import * as fx from '../src/community/forensics/forensicsFixtures.ts'
import * as vx from '../src/community/forensics/validationFixtures.ts'
import * as ax from '../src/community/forensics/accessFixtures.ts'

checkAfterEach()

async function serve(page: Page, methods: unknown) {
  await page.route('**/api/community/forensics**', (route) => {
    const p = new URL(route.request().url()).pathname
    if (p === '/api/community/forensics/access') return route.fulfill({ status: 200, contentType: 'application/json', body: JSON.stringify(ax.accessHolder) })
    if (p === '/api/community/forensics') return route.fulfill({ status: 200, contentType: 'application/json', body: JSON.stringify(methods) })
    if (p === '/api/community/forensics/scan') return route.fulfill({ status: 200, contentType: 'application/json', body: JSON.stringify(fx.scanVisitor) })
    return route.fulfill({ status: 400, contentType: 'application/json', body: JSON.stringify({ error: 'That isn’t a Solana address.', code: 'bad_request' }) })
  })
}

async function shot(page: Page, name: string) {
  const dir = process.env.FORENSICS_SHOTS
  if (!dir) return
  await page.screenshot({ path: `${dir}/validation-${name}-${test.info().project.name}.png`, fullPage: true })
}

test('a measured validation report: rates, families, model and failures, without wallets', async ({ page }) => {
  await mockApi(page, 'normal')
  await serve(page, vx.methodsMeasured)
  await page.goto('/#/forensics/tools')
  const v = page.getByTestId('forensics-validation')
  await expect(v).toHaveAttribute('data-state', 'measured')
  const section = page.getByRole('region', { name: 'How well it works: the validation report' })
  await expect(section).toContainText('Measured 20')
  await expect(section).toContainText('every funding-derived input hidden')
  const strong = page.getByTestId('validation-cells').locator('[data-cell="co_entry/strong"]')
  await expect(strong).toContainText('above')
  await expect(page.getByTestId('validation-cells').locator('tr', { hasText: 'too few to measure' }).first()).toBeVisible()
  await expect(page.getByTestId('validation-families').locator('[data-verdict="independent"]')).toContainText('close to independent')
  await section.getByText(/What it got wrong/).click()
  await expect(page.getByTestId('validation-failures')).toContainText('flagged with no paper trail')
  await expect(page.getByTestId('validation-failures')).not.toContainText('co_entry/')
  await expect(section).not.toContainText('OPX')
  await expect(section.getByRole('link', { name: 'The full report (Markdown)' })).toHaveAttribute('href', '/api/community/forensics/validation.md')
  await expect(page.getByTestId('forensics-methods')).toContainText('Error rate: measured 20')
  await noOverflow(page)
  await shot(page, 'measured')
})

test('what it got wrong shows the missed pairs even with no flagged ones', async ({ page }) => {
  const m = structuredClone(vx.methodsMeasured) as unknown as { validation: { failures: { flagged_without_paper_trail: object; missed: object[] } } }
  m.validation.failures.flagged_without_paper_trail = {}
  m.validation.failures.missed = [
    { route: 'co_signed', stratum: 1, coins_both_entered: 7 },
    { route: 'funding', stratum: 0, coins_both_entered: 3 },
  ]
  await mockApi(page, 'normal')
  await serve(page, m)
  await page.goto('/#/forensics/tools')
  const section = page.getByRole('region', { name: 'How well it works: the validation report' })
  await section.getByText(/What it got wrong \(2 examples/).click()
  await expect(page.getByTestId('validation-failures').locator('li')).toHaveCount(2)
  await expect(page.getByTestId('validation-failures')).toContainText('missed: a pair joined by a co-signed paper trail')
})

test('too little tape: not enough yet, with the reasons', async ({ page }) => {
  await mockApi(page, 'normal')
  await serve(page, vx.methodsNotEnough)
  await page.goto('/#/forensics/tools')
  const v = page.getByTestId('forensics-validation')
  await expect(v).toHaveAttribute('data-state', 'not_enough')
  await expect(v).toContainText('Not enough yet')
  await expect(v.locator('li').first()).toBeVisible()
  await expect(page.getByTestId('forensics-methods')).toContainText('Error rate: not yet measured')
  await noOverflow(page)
  await shot(page, 'not-enough')
})

test('before any pass: the page says so', async ({ page }) => {
  await mockApi(page, 'normal')
  await serve(page, fx.methodsVisitor)
  await page.goto('/#/forensics/tools')
  await expect(page.getByTestId('forensics-validation')).toHaveAttribute('data-state', 'none')
  await expect(page.getByTestId('forensics-validation')).toContainText('No validation pass has run yet')
  // The scanner above it reads the brain's own answer.
  await expect(page.getByTestId('scan-results').locator(':scope > li')).toHaveCount(3)
})

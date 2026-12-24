// "Is there code behind it?" on Check a coin: the class on its four-step
// scale, the brain's words, the repo's
// facts, the fee sharing to a GitHub account and what it means, the small
// model's reading, the evidence; a copycat said plainly as only using the
// project's name; a coin not checked yet; the panel hidden for a coin the
// brain doesn't know; trouble in words. Answers from the brain's own tests
// (substanceFixtures.ts: the real three.ws case). Nothing fetched from
// outside this site; no advice or accusation anywhere.
// SUBSTANCE_SHOTS=<dir> keeps screenshots at both sizes.
import { expect, test, type Locator, type Page } from '@playwright/test'
import { checkAfterEach, mockApi, noOverflow, status } from './mockApi.ts'
import { GRAD_MINT } from '../src/community/check/checkFixtures.ts'
import { substancePath } from '../src/community/substance/substance.ts'
import { copycat, developer, fork, pending, pure } from '../src/community/substance/substanceFixtures.ts'

checkAfterEach()

const WORDS = /\b(scam(mer)?|fake|rug(ged)?|buy now|sell now|you should|safe to|behind this coin|made this coin)\b/i
const PATH = substancePath(GRAD_MINT)

async function shot(page: Page, el: Locator, name: string) {
  const dir = process.env.SUBSTANCE_SHOTS
  if (!dir) return
  await el.scrollIntoViewIfNeeded()
  await el.screenshot({ path: `${dir}/substance-${name}-${test.info().project.name}.png` })
}

/** Requests that leave this site. */
function outside(page: Page): string[] {
  const out: string[] = []
  page.on('request', (q) => {
    const u = new URL(q.url())
    if (u.hostname !== '127.0.0.1' && u.protocol !== 'data:') out.push(q.url())
  })
  return out
}

test('the project’s own coin: its project names it (never who is behind it), with the repo, the fees and the evidence', async ({ page }) => {
  const away = outside(page)
  await mockApi(page, 'normal', { [PATH]: developer })
  await page.goto(`/#/check/${GRAD_MINT}`)
  const s = page.getByTestId('substance')
  await expect(s).toBeVisible()
  await expect(s.getByRole('heading', { name: 'Is there code behind it?' })).toBeVisible()
  await expect(s.locator('[data-k=substance-label]')).toHaveText('Its project names this coin')
  const scale = s.getByRole('list', { name: 'From pure narrative to its project naming this coin' })
  await expect(scale.locator('li')).toHaveCount(4)
  await expect(scale.locator('[aria-current=step]')).toHaveAttribute('data-class', 'developer')
  await expect(s.locator('[data-k=substance-words]')).toHaveText('example-dev/three.ws names this coin\'s mint in its README.')
  const repo = s.locator('[data-k=substance-repo]')
  await expect(repo.getByRole('link', { name: 'github.com/example-dev/three.ws' })).toHaveAttribute('href', 'https://github.com/example-dev/three.ws')
  await expect(repo.getByRole('link', { name: 'github.com/example-dev/three.ws' })).toHaveAttribute('rel', 'noopener noreferrer')
  const facts = repo.getByRole('list', { name: 'The repo’s facts' }).locator('li')
  await expect(facts.first()).toHaveText('Made 8 Jan 2026, 110 days before the coin.')
  await expect(repo).toContainText('100+ commits on 4 days dated before the coin; 3 weeks with commits (dates their authors set, so they count for little).')
  await expect(repo).toContainText('Names this coin’s mint in its README and the project’s site.')
  await expect(repo).toContainText('(stars count for little)')
  const fees = s.locator('[data-k=substance-fees]')
  await expect(fees).toContainText('100% of its creator fees go to GitHub account example-dev on pump.fun, which has claimed 4,745.5 SOL in fees in all, from every coin that pays it.')
  await expect(fees).toContainText('Fees claimed are per GitHub account, never per coin, so they don’t show who made a coin.')
  await expect(fees).toContainText('The coin’s creator can no longer change these shares.')
  await expect(fees.getByRole('link', { name: 'Its fee sharing on Solscan' })).toHaveAttribute('href', 'https://solscan.io/account/9wgvwps9qK5jNniC5RJdrYCfaV3CLKTnxYVqBjXwegEV')
  await expect(s.locator('[data-k=substance-model]')).toContainText('A small model read its README and files: the code is what the coin claims (high confidence).')
  await s.getByText(/What it rests on \(\d+ reads\)/).click()
  const ev = s.getByRole('list', { name: 'Evidence' }).locator('li')
  await expect(ev.first()).toContainText('pump.fun fee sharing on Solana')
  await expect(ev.first().getByRole('link', { name: 'stored copy' })).toHaveAttribute('href', /^\/api\/evidence\/[0-9a-f]{64}$/)
  await expect(s.locator('[data-k=substance-foot]')).toContainText('From GitHub and Solana, checked')
  await shot(page, s, 'developer')
  await expect(s).not.toContainText(WORDS)
  expect(away, 'nothing fetched from outside this site').toEqual([])
  await noOverflow(page)
})

test('a copycat with the project’s name links a repo with code, and its project doesn’t name it', async ({ page }) => {
  await mockApi(page, 'normal', { [PATH]: copycat })
  await page.goto(`/#/check/${GRAD_MINT}`)
  const s = page.getByTestId('substance')
  await expect(s.locator('[data-k=substance-label]')).toHaveText('Links a repo with code')
  await expect(s.locator('[data-k=substance-words]')).toHaveText('example-dev/three.ws has source code.')
  await expect(s).toContainText('nothing from the project names this coin: it may only use the project\'s name.')
  await expect(s.locator('[data-k=substance-repo]')).toContainText('Names the coin’s ticker, not its mint (other coins can share a ticker).')
  await expect(s.locator('[data-k=substance-fees]')).toContainText('The brain has seen 2 coins paying it.')
  await expect(s.locator('[data-k=substance-words]')).toHaveAttribute('title', /may only use the project's name/)
  await shot(page, s, 'copycat')
  await expect(s).not.toContainText(WORDS)
  await noOverflow(page)
})

test('a fork, a pure narrative and a coin not checked yet are each said plainly', async ({ page }) => {
  await mockApi(page, 'normal', { [PATH]: fork })
  await page.goto(`/#/check/${GRAD_MINT}`)
  const s = page.getByTestId('substance')
  await expect(s.locator('[data-k=substance-label]')).toHaveText('Claims software, no code counted')
  await expect(s.locator('[data-k=substance-repo]')).toContainText('A fork of example-dev/three.ws.')
  await expect(s.getByRole('list', { name: 'From pure narrative to its project naming this coin' }).locator('[aria-current=step]')).toHaveAttribute('data-class', 'claims_no_code')

  await mockApi(page, 'normal', { [PATH]: pure })
  await page.reload()
  await expect(s.locator('[data-k=substance-label]')).toHaveText('Pure narrative')
  await expect(s.locator('[data-k=substance-repo]')).toHaveCount(0)
  await expect(s.locator('[data-k=substance-foot]')).toContainText('From the coin’s own words')
  await shot(page, s, 'pure')

  await mockApi(page, 'normal', { [PATH]: pending(GRAD_MINT) })
  await page.reload()
  await expect(s.locator('[data-state=pending]')).toHaveText('Not checked yet: the brain checks coins with real trading once it has read what they’re about, newest first.')
  await expect(s.getByRole('list', { name: 'From pure narrative to its project naming this coin' })).toHaveCount(0)
  await noOverflow(page)
})

test('a coin the brain doesn’t know shows no panel; trouble is said in words', async ({ page }) => {
  await mockApi(page, 'normal', { [PATH]: status(404, { error: 'The brain hasn’t read this coin.', code: 'not_found' }) })
  await page.goto(`/#/check/${GRAD_MINT}`)
  await expect(page.getByTestId('facts')).toBeVisible()
  await expect(page.getByTestId('substance')).toHaveCount(0)

  await mockApi(page, 'normal', { [PATH]: status(500, { error: 'Something went wrong inside the brain.', code: 'internal' }) })
  await page.reload()
  const s = page.getByTestId('substance')
  await expect(s.locator('[data-state=error]')).toHaveText('Something went wrong inside the brain.')
  await noOverflow(page)
})

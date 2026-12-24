// The Brain Cam's culture radar: the
// sources it reads and those not connected yet, the newest narratives with
// the phenomenon behind each and which came first, which sources' signals
// came first (numbers only from five judged), the memo, and its ballot
// suggestion put on the ballot in one click (a refusal and signed out in
// words); nothing before a run but the sources and a note; hidden when the
// brain has no radar; words from outside drawn as text; no sideways scroll.
import { expect, test, type Page } from '@playwright/test'
import { checkAfterEach, mockApi, noOverflow } from './mockApi.ts'
import { BALLOT, INJECTION, culture, cultureEmpty } from '../src/community/culture/cultureFixtures.ts'
import * as ax from '../src/community/ask/askFixtures.ts'

checkAfterEach()

/** Ballot posts answered `ok` or refused; what was sent. */
async function ballot(page: Page, answer: unknown) {
  const sent: unknown[] = []
  await page.route('**/api/community/questions', async (r) => {
    sent.push(r.request().postDataJSON())
    await r.fulfill({ status: 200, contentType: 'application/json', body: JSON.stringify(answer) })
  })
  return sent
}

test('the radar: sources, new narratives, which signals came first, the memo and its ballot suggestion', async ({ page }) => {
  const now = Date.now()
  await mockApi(page, 'normal', { '/api/community/culture': culture(now), '/api/community/ask': ax.ready(now) })
  const sent = await ballot(page, { candidate: { id: 41 } })
  await page.goto('/#/braincam')
  const card = page.getByTestId('braincam-culture')
  await expect(card).toBeVisible({ timeout: 20_000 })
  await expect(card.getByTestId('culture-sources')).toHaveText(
    'Reading Google Trends, Wikipedia, Bluesky, News (GDELT), Polymarket, Kalshi and CoinGecko. Not connected yet: YouTube, Reddit and Twitch.',
  )
  // New narratives: the phenomenon when there is one, the order of events.
  const em = card.getByTestId('culture-emerging')
  await expect(em.locator('[data-tag]')).toHaveCount(2)
  const av = em.locator('[data-tag="avengers-doomsday"]')
  await expect(av.getByRole('link', { name: 'Avengers Doomsday' })).toHaveAttribute('href', '#/narratives/avengers-doomsday')
  await expect(av).toContainText('The release of the film Avengers: Doomsday, with its reviews trending on Bluesky.')
  await expect(av).toContainText('Culture first, as the radar saw it: it first saw Wikipedia show')
  await expect(em.locator('[data-tag="hat-cat"]')).toContainText('Pump first, as the radar saw it: the first coin with real trading came on Dec 10')
  // Which signals came first: numbers from five judged, else "too few".
  const t = card.getByTestId('culture-leads')
  await expect(t.locator('[data-source="google_trends"]')).toHaveText(/Google Trends\s*5 of 6\s*–/)
  await expect(t.locator('[data-source="wikipedia"]')).toHaveText(/Wikipedia\s*too few yet \(2\)\s*–/)
  await expect(t.locator('[data-source="bluesky"]')).toHaveText(/Bluesky\s*too few yet \(1\)\s*–/)
  await expect(card).toContainText('reached 20 people taking part on Pump (distinct creators plus organic buyers) within 72 hours')
  // The memo opens in place.
  const memo = card.getByTestId('culture-memo')
  await expect(memo).not.toHaveAttribute('open', '')
  await memo.locator('summary').click()
  await expect(memo).toContainText('Google Trends: came first 5 of 6 times; Pump rose first once; too few signals for a rate (from 20).')
  await expect(memo).not.toContainText('(83%)')
  await expect(memo).toContainText('not a forecast and not advice')
  await expect(card).toContainText('Past results, not a forecast and not advice.')
  // The ballot suggestion, in one click.
  const offer = card.getByTestId('culture-ballot')
  await expect(offer).toContainText(`“${BALLOT}”`)
  await offer.getByRole('button', { name: 'Put this on the research ballot' }).click()
  await expect(offer.getByTestId('culture-ballot-result')).toHaveAttribute('data-ok', 'true')
  await expect(offer.getByTestId('culture-ballot-result')).toHaveText('It’s on the research ballot. Holders can vote for it on the Holders page until the round closes.')
  expect(sent).toEqual([{ text: BALLOT }])
  await noOverflow(page)
})

test('a refused suggestion and a signed-out visitor are told in words', async ({ page }) => {
  const now = Date.now()
  await mockApi(page, 'normal', { '/api/community/culture': culture(now), '/api/community/ask': ax.ready(now) })
  await ballot(page, { refused: 'Questions can’t contain links.' })
  await page.goto('/#/braincam')
  const offer = page.getByTestId('culture-ballot')
  await offer.getByRole('button', { name: 'Put this on the research ballot' }).click()
  await expect(offer.getByTestId('culture-ballot-result')).toHaveAttribute('data-ok', 'false')
  await expect(offer.getByTestId('culture-ballot-result')).toHaveText('The ballot didn’t take it: Questions can’t contain links.')

  await page.unrouteAll({ behavior: 'ignoreErrors' })
  await mockApi(page, 'normal', { '/api/community/culture': culture(now), '/api/community/ask': ax.signedOut(now) })
  await page.reload()
  const out = page.getByTestId('culture-ballot')
  await expect(out).toContainText('Sign in with your wallet to put it on the ballot.')
  await expect(out.getByRole('button')).toHaveCount(0)
})

test('before the first run only the sources and a note; hidden without a radar', async ({ page }) => {
  const now = Date.now()
  await mockApi(page, 'normal', { '/api/community/culture': cultureEmpty(now) })
  await page.goto('/#/braincam')
  const card = page.getByTestId('braincam-culture')
  await expect(card).toBeVisible({ timeout: 20_000 })
  await expect(card.getByTestId('culture-leads-empty')).toContainText('Nothing judged yet')
  await expect(card.getByTestId('culture-emerging')).toHaveCount(0)
  await expect(card.getByTestId('culture-memo')).toHaveCount(0)
  await expect(card.getByTestId('culture-ballot')).toHaveCount(0)

  // No radar on this brain (404, as mockApi answers anything unmocked).
  await page.unrouteAll({ behavior: 'ignoreErrors' })
  await mockApi(page, 'normal')
  await page.reload()
  await expect(page.getByTestId('braincam')).toBeVisible({ timeout: 20_000 })
  await expect(page.getByRole('heading', { level: 1, name: 'Brain Cam' })).toBeVisible()
  await expect(page.getByTestId('braincam-culture')).toHaveCount(0)
})

test('words from outside are drawn as text', async ({ page }) => {
  const now = Date.now()
  const v = culture(now)
  v.emerging[0].tag.label = 'Hat <b>Cat</b>'
  v.emerging[0].phenomenon = { words: INJECTION, at: now }
  v.memo.title = INJECTION
  await mockApi(page, 'normal', { '/api/community/culture': v })
  await page.goto('/#/braincam')
  const card = page.getByTestId('braincam-culture')
  await expect(card).toContainText(INJECTION)
  await expect(card).toContainText('Hat <b>Cat</b>')
  await expect(card.locator('img')).toHaveCount(0)
  await expect(card.locator('b')).toHaveCount(0)
})

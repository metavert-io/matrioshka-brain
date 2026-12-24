// More ways to size the narratives, at both sizes, light
// and dark: the index's size switch (people, volume, SOL in pools,
// graduations) scoping the treemap and the leaderboard, the treemap's colour
// switch (SOL per person, one hue), the bots caveat and GeckoTerminal's
// credit wherever volume shows; a narrative's coin treemap (its own window
// and size, the deposit kept as its colour, the rest in one block, the ones
// left out said, a tooltip, Check a coin, the numbers, a skeleton while it
// loads); an older brain without the new measures. VIEWS_SHOTS=<dir> keeps
// screenshots.
import { expect, test, type Page } from '@playwright/test'
import { checkAfterEach, mockApi, noOverflow } from './mockApi.ts'
import { POPE_MINT } from '../src/community/narratives/narrativesFixtures.ts'
import * as vz from '../src/community/narratives/vizFixtures.ts'
import { measuredMovement } from '../src/community/narratives/viewsFixtures.ts'

checkAfterEach()

const MONEY = /\$\d|\bUSD\b|\bprofit|\bwhale/i
const phone = () => test.info().project.name === 'phone'

async function shot(page: Page, name: string, fullPage = true) {
  const dir = process.env.VIEWS_SHOTS
  if (!dir) return
  await page.screenshot({ path: `${dir}/views-${name}-${test.info().project.name}.png`, fullPage })
}

for (const scheme of ['light', 'dark'] as const) {
  test(`the index sized by volume, SOL in pools or graduations (${scheme}): the treemap and the leaderboard follow`, async ({ page }) => {
    await page.emulateMedia({ colorScheme: scheme })
    await mockApi(page, 'normal')
    await page.goto('/#/narratives')
    const size = page.getByRole('group', { name: 'Size by' })
    await expect(size.getByRole('button')).toHaveText(['People taking part', 'Volume', 'SOL in pools', 'Graduations'])
    await expect(size.getByRole('button', { name: 'People taking part' })).toHaveAttribute('aria-pressed', 'true')
    const tm = page.getByTestId('narrative-treemap')
    await expect(tm).toHaveAttribute('data-by', 'people')
    // Volume shows in the tooltip (and the table) even by people: credited to CoinGecko.
    await expect(tm.locator('[data-attribution]')).toHaveAttribute('data-attribution', 'coingecko solana')

    // By volume: the treemap re-sized, its caveat and method, the board by volume.
    const byVolume = page.waitForResponse(/\/api\/community\/narratives\?days=7&by=volume$/)
    await size.getByRole('button', { name: 'Volume' }).click()
    await byVolume
    await expect(tm).toHaveAttribute('data-by', 'volume')
    await expect(tm).toContainText('share of the volume (SOL traded) on Pump')
    await expect(tm.getByTestId('treemap-volume-note')).toContainText('Volume counts every trade, bots and wash trading included.')
    await expect(tm.getByTestId('treemap-volume-note')).toContainText('whole UTC days before today')
    await expect(tm.getByTestId('treemap-unsplit')).toHaveCount(0)
    if (!phone()) {
      // Volume adds up: a big narrative splits into its cultural ones and the rest, as by graduations.
      await expect(tm.locator('[data-group=people]')).toBeVisible()
      await expect(tm.locator('[data-tile=pope-leo]')).toBeVisible()
      await expect(tm.locator('[data-tile=people][data-rest]')).toBeVisible()
    }
    await tm.locator('[data-tile=internet] rect').first().hover({ force: true })
    const tip = tm.getByTestId('ask-chart-tip')
    await expect(tip).toContainText('Volume')
    await expect(tip).toContainText('8,000 SOL')
    await expect(tip).toContainText('SOL per person')
    await expect(tip).toContainText('19.5 SOL per person, 3.2× Pump’s')
    await page.mouse.move(0, 0)
    // Internet culture trades over three times Pump's SOL per person: said as a fact.
    await expect(tm.getByTestId('treemap-per-person')).toContainText('Memes & internet culture: Much SOL per person: 19.5 SOL traded per person taking part, 3.2 times')
    // The board follows: by volume, AI first, its SOL per person, credited.
    const board = page.getByRole('region', { name: 'Narratives by volume' })
    await expect(board).toHaveAttribute('data-by', 'volume')
    const rows = board.getByRole('list', { name: 'Ranked' }).locator('li[data-narrative]')
    await expect(rows.first()).toHaveAttribute('data-narrative', 'ai')
    await expect(rows.first().locator('[data-value=volume]')).toContainText('9,800 SOL traded')
    await expect(rows.first().locator('[data-per-person]')).toHaveCount(0)
    await expect(board.locator('li[data-narrative=ai]')).toContainText('9.9 SOL per person')
    await expect(board.locator('li[data-narrative=moo-deng]')).toContainText('only traded this window')
    await expect(page.getByTestId('board-sort').getByRole('button').first()).toHaveText('Volume')
    await expect(board.getByTestId('board-volume-note')).toContainText('bots and wash trading included')
    await expect(board.locator('[data-attribution]')).toHaveAttribute('data-attribution', 'coingecko solana')
    expect(await board.innerText()).not.toMatch(MONEY)
    await shot(page, `index-volume-${scheme}`)

    // Colour by SOL per person: one hue, its own legend; Internet culture at the darkest step.
    await tm.getByRole('group', { name: 'Colour' }).getByRole('button', { name: 'SOL per person' }).click()
    const legend = tm.getByTestId('treemap-legend')
    await expect(legend).toHaveAttribute('data-colour', 'per_person')
    await expect(legend).toContainText('SOL traded per person against Pump overall’s (6.01 SOL)')
    await expect(legend).toContainText('Three times or more')
    await expect(legend).toContainText('Not known')
    const net = tm.locator('[data-tile=internet]').first()
    await expect(net).toHaveAttribute('data-pbin', '4')
    const fill = await net.locator('rect').evaluate((el) => getComputedStyle(el).fill)
    expect(fill).toBe(scheme === 'dark' ? 'rgb(182, 213, 248)' : 'rgb(15, 74, 150)')
    await expect(tm.getByTestId('treemap-volume-note')).toBeVisible()
    // Its people don't split: each big narrative one block, said.
    await expect(tm.locator('[data-group]')).toHaveCount(0)
    await expect(tm.locator('[data-rest]')).toHaveCount(0)
    await expect(tm.getByTestId('treemap-unsplit')).toContainText('Coloured by SOL per person, big narratives aren’t split')
    await shot(page, `index-per-person-${scheme}`, false)
    await tm.getByRole('group', { name: 'Colour' }).getByRole('button', { name: 'Share moved' }).click()

    // SOL in pools.
    await size.getByRole('button', { name: 'SOL in pools' }).click()
    await expect(tm).toHaveAttribute('data-by', 'pool_sol')
    await expect(tm).toContainText('share of the SOL still in pools')
    await tm.getByText('The numbers').click()
    await expect(tm.locator('thead')).toContainText('SOL in pools')
    // Moo Deng only traded: no SOL in pools of its own, so not here; by volume it was.
    await expect(tm.locator('tbody')).not.toContainText('Moo Deng')
    await expect(tm.locator('thead')).toContainText('SOL per person')
    await expect(page.getByRole('region', { name: 'Narratives by SOL in pools' }).getByRole('list', { name: 'Ranked' }).locator('li[data-narrative]').first()).toHaveAttribute('data-narrative', 'people')
    await noOverflow(page)

    // The size carries to a narrative's page, for its coins.
    await page.goto('/#/narratives/pope-leo')
    await expect(page.getByTestId('coin-treemap')).toHaveAttribute('data-by', 'pool_sol')
  })

  test(`a narrative's coins as a treemap (${scheme}): sized, coloured by the deposit kept, the rest in one block`, async ({ page }) => {
    await page.emulateMedia({ colorScheme: scheme })
    await mockApi(page, 'normal')
    // The first read waits a moment: a skeleton where the coins go.
    let release: () => void = () => {}
    const held = new Promise<void>((r) => (release = r))
    await page.route(/\/api\/community\/narratives\/tags\/pope-leo\/coins/, async (route) => {
      await held
      await route.fallback()
    })
    await page.goto('/#/narratives/pope-leo')
    await expect(page.getByTestId('coin-treemap-loading').getByRole('status')).toHaveText('Drawing its coins…')
    await shot(page, `coins-loading-${scheme}`, false)
    release()
    const ct = page.getByTestId('coin-treemap')
    await expect(ct.locator('[data-coin]').first()).toBeVisible()
    // It sits under who took part, above how its coins held up.
    const order = await page.locator('main section[aria-label]').evaluateAll((els) => els.map((e) => e.getAttribute('aria-label')))
    expect(order.indexOf('Who took part')).toBeLessThan(order.indexOf('Its coins by size'))
    expect(order.indexOf('Its coins by size')).toBeLessThan(order.indexOf('Survival'))
    // By people (the default): the coin that only traded in the window is left out, said.
    await expect(ct).toHaveAttribute('data-by', 'people')
    await expect(ct.getByTestId('coin-left-out')).toContainText('1 coin started before the window and only traded in it')
    // By volume: 30 coins and one block for the other 9.
    await ct.getByRole('group', { name: 'Coins sized by' }).getByRole('button', { name: 'Volume' }).click()
    await expect(ct).toHaveAttribute('data-by', 'volume')
    await expect(ct.locator('[data-coin]')).toHaveCount(30)
    await expect(ct.locator('[data-other]')).toHaveAttribute('data-other', '9')
    await expect(ct.getByTestId('coin-volume-note')).toContainText('bots and wash trading included')
    await expect(ct.locator('[data-attribution]')).toHaveAttribute('data-attribution', 'coingecko solana')
    // The colour: LEO's pool has more than it graduated with, HABEMUS is dead (neutral), SMOKE never looked at.
    await expect(ct.locator(`[data-coin="${POPE_MINT}"]`)).toHaveAttribute('data-kept', '4')
    const dead = ct.locator('g[data-kept=dead]')
    await expect(dead).toHaveCount(1)
    const deadFill = await dead.locator('rect').evaluate((el) => getComputedStyle(el).fill)
    expect(deadFill).toBe(scheme === 'dark' ? 'rgb(58, 58, 58)' : 'rgb(227, 227, 227)')
    await expect(ct.getByTestId('coin-legend')).toContainText('More than it graduated with')
    await expect(ct.getByTestId('coin-legend')).toContainText('Dead (under a tenth)')
    await expect(ct.getByTestId('coin-legend')).toContainText('Not looked at yet')
    // The tooltip: what it is, when it graduated, its people, volume and pool.
    await ct.locator(`[data-coin="${POPE_MINT}"] rect`).hover({ force: true })
    const tip = ct.getByTestId('ask-chart-tip')
    await expect(tip).toContainText('$LEO')
    await expect(tip).toContainText('1,400 SOL')
    await expect(tip).toContainText('Graduated')
    await expect(tip).toContainText('In its pool')
    await expect(tip).toContainText('92 SOL')
    await expect(tip).toContainText('108% (alive)')
    await expect(tip).toContainText('At 1 hour')
    expect(await tip.innerText()).not.toMatch(MONEY)
    await shot(page, `coins-volume-${scheme}`, false)
    // The numbers: every coin listed, and the rest.
    await ct.getByText('The numbers').click()
    await expect(ct.locator('tbody tr')).toHaveCount(31)
    await expect(ct.locator(`tr[data-coin-row="${POPE_MINT}"]`)).toContainText('108%')
    // Another window: the last coins stay, dimmed, until the new ones answer.
    const day = page.waitForResponse(/\/coins\?days=1&by=volume/)
    await ct.getByRole('group', { name: "Coins' window" }).getByRole('button', { name: '24 hours' }).click()
    await day
    await expect(ct.getByRole('heading', { level: 2 })).toHaveText('Its coins, the last 24 hours')
    // A click opens Check a coin.
    await ct.locator(`[data-coin="${POPE_MINT}"] rect`).click({ force: true })
    await expect(page).toHaveURL(new RegExp(`#/check/${POPE_MINT}$`))
    await page.goBack()
    await expect(page.getByTestId('coin-treemap')).toBeVisible()
    await noOverflow(page)
  })
}

test('a brain without the new measures: people and graduations alone; without the coin list, no coins treemap', async ({ page }) => {
  await mockApi(page, 'normal')
  const now = Date.now()
  await page.route(/\/api\/community\/narratives\/movement/, (route) => route.fulfill({ json: vz.movement(now) }))
  await page.route(/\/api\/community\/narratives\/tags\/[a-z-]+\/coins/, (route) => route.fulfill({ status: 404, json: { error: 'not here', code: 'not_found' } }))
  await page.goto('/#/narratives')
  const size = page.getByRole('group', { name: 'Size by' })
  await expect(size.getByRole('button')).toHaveText(['People taking part', 'Graduations'])
  const tm = page.getByTestId('narrative-treemap')
  // No SOL per person without volume (the Colour switch may still offer Breadth, breadth, when its read answers).
  await expect(tm.locator('[data-colour-mode=per_person]')).toHaveCount(0)
  await expect(tm.locator('[data-attribution]')).toHaveAttribute('data-attribution', 'solana')
  await page.goto('/#/narratives/pope-leo')
  await expect(page.getByRole('region', { name: 'Who took part' })).toBeVisible()
  await expect(page.getByTestId('coin-treemap')).toHaveCount(0)
})

test('volume read for part of the window: the treemap by survival until it compares, and says how much is read', async ({ page }) => {
  await mockApi(page, 'normal')
  const now = Date.now()
  await page.route(/\/api\/community\/narratives\/movement/, (route) => route.fulfill({ json: measuredMovement(now, 7, { volumeReads: 'part' }) }))
  await page.goto('/#/narratives')
  await page.getByRole('group', { name: 'Size by' }).getByRole('button', { name: 'Volume' }).click()
  const tm = page.getByTestId('narrative-treemap')
  await expect(tm.getByTestId('treemap-legend')).toHaveAttribute('data-colour', 'survival')
  await expect(tm.getByTestId('treemap-colour-note')).toContainText('until the brain’s volume reads cover the 7 days before')
  await expect(tm.getByTestId('treemap-colour-note')).toContainText('Volume is read for 2 of these 7 days so far')
  // The board's places wait too, saying what volume waits for (review F5).
  await expect(page.getByTestId('board-waiting')).toContainText('places moved by volume')
  await expect(page.getByTestId('board-waiting')).toContainText('show once the brain’s volume reads cover the 7 days before')
  const badge = page.getByRole('list', { name: 'Ranked' }).locator('li[data-narrative=ai] [data-rank-change]')
  await expect(badge).toHaveAttribute('title', 'Places moved by volume show once the brain’s volume reads cover the 7 days before')
  // Coloured by SOL per person, the numbers still follow whether volume compares: how coins survived, not a move
  // the brain can't say yet, and the wait said (review F10).
  await tm.getByRole('group', { name: 'Colour' }).getByRole('button', { name: 'SOL per person' }).click()
  await expect(tm.getByTestId('treemap-wait-note')).toContainText('shows once the brain’s volume reads cover the 7 days before')
  await expect(tm.getByTestId('treemap-wait-note')).toContainText('Volume is read for 2 of these 7 days so far')
  await tm.getByText('The numbers', { exact: true }).click()
  await expect(tm.locator('thead')).toContainText('Alive at 1 h')
  await expect(tm.locator('thead')).not.toContainText('Moved')
})

test('a narrative whose coins had no volume read: the coins treemap says why (review F12)', async ({ page }) => {
  await mockApi(page, 'normal')
  const words = "Volume isn't read for these 24 hours yet. The brain hasn't read pools' volume yet."
  await page.route(/\/api\/community\/narratives\/tags\/pope-leo\/coins/, (route) =>
    route.fulfill({ json: { format: 'mb-narrative-coins/1', days: 7, by: 'volume', coins: [], other: null, in_window: 3, left_out: 3, left_out_words: '3 of its 3 coins in this window are left out by volume: 3 coins had no volume read.', volume_words: words, sources: ['solana'] } }),
  )
  await page.goto('/#/narratives/pope-leo')
  const ct = page.getByTestId('coin-treemap')
  await ct.getByRole('group', { name: 'Coins sized by' }).getByRole('button', { name: 'Volume' }).click()
  await expect(ct.getByTestId('coin-volume-read')).toHaveText(words)
  await expect(ct.getByTestId('coin-left-out')).toContainText('3 coins had no volume read')
})

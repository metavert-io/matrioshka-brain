// Ask the Brain (beta): the spark button in the header and on the Brain Cam
// page (never in the stream or the broadcast), the panel sliding in from the
// right (the whole screen on a phone), every state said in words (signed out,
// not a holder, the wallet's asks used, the site's, the brain done for the
// day, closed, a closed test, the brain unreachable), an ask streaming its
// lookups and a draft before the checked answer replaces it (references,
// numbers it couldn't match marked, a chart, what it read), a refusal and a
// failure, history (open, delete with the styled confirm), and asking about a
// coin from its card or its check. ASK_SHOTS=<dir> keeps a screenshot of each
// state.
import { expect, test, type Page } from '@playwright/test'
import { checkAfterEach, mockApi, noOverflow } from './mockApi.ts'
import * as fx from '../src/community/ask/askFixtures.ts'
import { coins } from '../src/community/braincam/mindFixtures.ts'
import { GRAD_MINT } from '../src/community/check/checkFixtures.ts'

checkAfterEach()

const INFO = '/api/community/ask'
const COIN = coins()[0]

async function shot(page: Page, name: string) {
  const dir = process.env.ASK_SHOTS
  if (!dir) return
  await page.screenshot({ path: `${dir}/ask-${name}-${test.info().project.name}.png` })
}

const panel = (page: Page) => page.getByTestId('ask-panel')
/** The first open loads the panel's code while the Brain Cam's 3D scene starts on the same thread: give it time. */
const FIRST_OPEN = { timeout: 20_000 }

/** The ask's stream, fed by the test: window.__askPush(text), window.__askEnd(); the bodies asked are kept. */
async function controlledStream(page: Page) {
  await page.addInitScript(() => {
    const w = window as unknown as { __askPush: (s: string) => void; __askEnd: () => void; __askBodies: unknown[] }
    const real = window.fetch.bind(window)
    w.__askBodies = []
    window.fetch = async (input: RequestInfo | URL, init?: RequestInit) => {
      const url = typeof input === 'string' ? input : input instanceof URL ? input.href : input.url
      if (url.endsWith('/api/community/ask/ask') && init?.method === 'POST') {
        w.__askBodies.push(JSON.parse(String(init.body)))
        const enc = new TextEncoder()
        let ctl: ReadableStreamDefaultController<Uint8Array> | null = null
        const stream = new ReadableStream<Uint8Array>({
          start(c) {
            ctl = c
          },
        })
        w.__askPush = (s: string) => ctl?.enqueue(enc.encode(s))
        w.__askEnd = () => ctl?.close()
        init.signal?.addEventListener('abort', () => {
          try {
            ctl?.error(new DOMException('The ask was stopped.', 'AbortError'))
          } catch {
            // already closed
          }
        })
        return new Response(stream, { status: 200, headers: { 'content-type': 'text/event-stream' } })
      }
      return real(input, init)
    }
  })
}

const push = (page: Page, s: string) => page.evaluate((x) => (window as unknown as { __askPush: (s: string) => void }).__askPush(x), s)
const end = (page: Page) => page.evaluate(() => (window as unknown as { __askEnd: () => void }).__askEnd())
const bodies = (page: Page) => page.evaluate(() => (window as unknown as { __askBodies: Record<string, unknown>[] }).__askBodies)

/** The streamed body split into its events. */
const events = (body: string) => body.split('\n\n').filter(Boolean).map((e) => `${e}\n\n`)

test('signed out: the button opens the panel, which says how to sign in and what it can answer', async ({ page }) => {
  const now = Date.now()
  await mockApi(page, 'normal', { [INFO]: fx.signedOut(now) })
  await page.goto('/#/braincam')
  const button = page.getByTestId('ask-button')
  await expect(button).toBeVisible()
  await expect(page.getByTestId('ask-button-page')).toBeVisible()
  await button.click()
  const p = panel(page)
  await expect(p).toBeVisible(FIRST_OPEN)
  await expect(p.getByRole('heading', { name: 'Ask the Brain' })).toBeVisible()
  await expect(p).toContainText('beta')
  await expect(p.getByTestId('ask-quota')).toHaveText('Today, site-wide: 312 of 400 asks left')
  await expect(p.getByTestId('ask-state')).toHaveAttribute('data-state', 'signed_out')
  await expect(p.getByTestId('ask-state')).toContainText('Sign in to ask')
  // What it takes, kindly, and where to get the coin: the button stays for the curious.
  await expect(p.getByTestId('ask-state')).toContainText('at least 100,000 MATRIOSHKA gets at least one ask a day')
  await expect(p.getByTestId('ask-get-token').getByRole('link', { name: 'Get it on pump.fun' })).toHaveAttribute('href', 'https://pump.fun/coin/9HPjA1uhgKdtGet6DRQaKX7LRNGRKpTEH7M9bcNEpump')
  await expect(p.getByTestId('ask-get-token').getByRole('link', { name: 'How staking works' })).toHaveAttribute('href', '#/holders/stake')
  await expect(p.getByTestId('ask-state')).toContainText('not a transaction')
  await expect(p.getByRole('button', { name: 'Connect wallet to sign in' })).toBeVisible()
  // The examples are there, but asking needs a sign-in.
  await expect(p.getByTestId('ask-examples').getByRole('button')).toHaveCount(4)
  await expect(p.getByTestId('ask-examples').getByRole('button').first()).toBeDisabled()
  await expect(p.getByTestId('ask-box')).toHaveCount(0)
  // What it can and can't answer.
  await p.getByText('What I can and can’t answer').click()
  const caps = p.getByTestId('ask-capabilities')
  await expect(caps).toContainText('Why the brain ruled a coin out, rule by rule')
  await expect(caps).toContainText('Say whether a coin will go up or down')
  await expect(caps).toContainText('ran out at 00:40 UTC')
  // Its size: a side panel on a desktop, the whole screen on a phone.
  const box = (await p.boundingBox())!
  const vw = page.viewportSize()!.width
  if (test.info().project.name === 'phone') expect(Math.round(box.width)).toBe(vw)
  else {
    expect(Math.round(box.width)).toBe(480)
    expect(Math.round(box.x + box.width)).toBe(vw)
  }
  await noOverflow(page)
  await shot(page, 'signed-out')
  // Connecting starts with the terms, in a dialog over the panel.
  await p.getByRole('button', { name: 'Connect wallet to sign in' }).click()
  await expect(page.getByRole('dialog', { name: 'Before you connect' })).toBeVisible()
  await page.getByRole('dialog', { name: 'Before you connect' }).getByRole('button', { name: 'Cancel' }).click()
  await expect(p).toBeVisible()
  // Escape closes it, and the focus goes back to the button.
  await page.keyboard.press('Escape')
  await expect(p).toBeHidden()
  await expect(button).toBeFocused()
})

test('an ask streams its lookups and a draft, then the checked answer replaces it', async ({ page }) => {
  const now = Date.now()
  await controlledStream(page)
  await mockApi(page, 'normal', { [INFO]: fx.ready(now), '/api/community/ask/conversations': { conversations: fx.conversations(now) } })
  await page.goto('/#/braincam')
  await page.getByTestId('ask-button').click()
  const p = panel(page)
  await expect(p.getByTestId('ask-quota')).toHaveText('Today, site-wide: 312 of 400 asks left · Your wallet: 4 of 5 (you hold 1.23% of MATRIOSHKA)', FIRST_OPEN)
  const input = p.getByTestId('ask-box')
  await expect(input).toBeFocused()
  await expect(p.getByTestId('ask-count')).toHaveText('0 / 1,000')
  await expect(input).toHaveAttribute('maxlength', '1000')
  await input.fill('Which of today’s graduates kept the most of their pool?')
  await expect(p.getByTestId('ask-count')).toHaveText('55 / 1,000')
  await input.press('Enter')
  const a = fx.answer(41)
  a.evidence = [a.evidence[0], { id: 'e2', kind: 'coin', ref: COIN.pool, label: `$${COIN.symbol}` }]
  const ev = events(fx.streamed(now, a))
  // start, two lookups and the draft
  for (const e of ev.slice(0, 5)) await push(page, e)
  const liveTurn = p.getByTestId('ask-live')
  await expect(liveTurn).toContainText('Which of today’s graduates kept the most of their pool?')
  await expect(p.getByTestId('ask-steps')).toContainText('Reading today’s graduates')
  await expect(p.getByTestId('ask-steps')).toContainText('Reading $DUCKCLUB’s card')
  await expect(p.getByTestId('ask-preview')).toHaveText('Two of today’s graduates kept most of their pool…')
  await expect(p.getByTestId('ask-stop')).toBeVisible()
  await expect(input).toBeDisabled()
  // History waits while it answers (opening another conversation would mix the two).
  await expect(p.getByRole('button', { name: 'History' })).toBeDisabled()
  await shot(page, 'streaming')
  // the checked answer, then done
  for (const e of ev.slice(5)) await push(page, e)
  await end(page)
  const turn = p.getByTestId('ask-turn')
  await expect(turn).toHaveCount(1)
  await expect(p.getByTestId('ask-live')).toHaveCount(0)
  const answer = turn.getByTestId('ask-answer')
  await expect(answer).toContainText('Two of today’s graduates kept most of their pool')
  await expect(answer.locator('ul.list-disc > li')).toHaveCount(2)
  await expect(answer.locator('strong')).toHaveText(['$DUCKCLUB', '$OTTER'])
  // References: numbered buttons, the chips of what it read.
  await expect(answer.locator('[data-cite=e1]')).toHaveCount(2)
  await expect(answer.locator('[data-cite=e2]')).toHaveText('2')
  await expect(answer.getByRole('list', { name: 'What it read' }).getByRole('button')).toHaveCount(2)
  // The number it couldn't match is marked, and said.
  await expect(answer.locator('[data-flag=number]')).toHaveText('4,000 (not matched to what the brain read)')
  await expect(answer.getByTestId('ask-flags')).toContainText('couldn’t be matched to what the brain read')
  // Its own page linked; nothing else.
  await expect(answer.getByRole('link', { name: 'the Brain Cam' })).toHaveAttribute('href', '#/braincam')
  await expect(answer.locator('a:not([href^="#/"])')).toHaveCount(0)
  await expect(answer.locator('img')).toHaveCount(0)
  // The chart, with its numbers as a table.
  const chart = answer.getByTestId('ask-chart')
  await expect(chart).toHaveAttribute('data-chart', 'bar')
  await expect(chart).toContainText('SOL in the pool after an hour')
  await expect(chart.getByRole('img')).toHaveAttribute('aria-label', /\$DUCKCLUB 190, \$OTTER 80, \$FROG 31/)
  // The quota came back with the answer.
  await expect(p.getByTestId('ask-quota')).toHaveText('Today, site-wide: 311 of 400 asks left · Your wallet: 3 of 5 (you hold 1.23% of MATRIOSHKA)')
  expect((await bodies(page))[0]).toEqual({ text: 'Which of today’s graduates kept the most of their pool?' })
  await noOverflow(page)
  await shot(page, 'answer')
  await page.emulateMedia({ colorScheme: 'dark' })
  await shot(page, 'answer-dark')
  await page.emulateMedia({ colorScheme: 'light' })

  // A follow-up carries the conversation; Stop ends it.
  await input.fill('And the one that lost the most?')
  await p.getByTestId('ask-send').click()
  await push(page, ev[0])
  await expect(p.getByTestId('ask-live')).toBeVisible()
  await p.getByTestId('ask-stop').click()
  await expect(p.getByTestId('ask-turn').nth(1)).toHaveAttribute('data-state', 'failed')
  await expect(p.getByTestId('ask-turn').nth(1)).toContainText('You stopped this answer.')
  expect((await bodies(page))[1]).toEqual({ text: 'And the one that lost the most?', conversation: 12 })

  // A coin chip opens its Brain Cam card over the panel; "Ask about this coin" makes it the subject.
  await turn.getByRole('list', { name: 'What it read' }).getByRole('button').filter({ hasText: COIN.symbol }).click()
  const card = page.getByTestId('coin-card')
  await expect(card).toBeVisible()
  await page.getByTestId('ask-about').click()
  await expect(card).toHaveCount(0)
  await expect(p.getByTestId('ask-about-chip')).toContainText(`About the coin ${COIN.pool.slice(0, 4)}…${COIN.pool.slice(-4)}`)
  // A new subject starts a new conversation.
  await expect(p.getByTestId('ask-turn')).toHaveCount(0)
  await expect(p.getByTestId('ask-intro')).toBeVisible()
})

test('a refusal puts the question back; a failure part way is said in words', async ({ page }) => {
  const now = Date.now()
  await mockApi(page, 'normal', { [INFO]: fx.ready(now) })
  let n = 0
  await page.route('**/api/community/ask/ask', async (route) => {
    n++
    if (n === 1) return route.fulfill({ status: 403, contentType: 'application/json', body: JSON.stringify({ code: 'wallet_limit', error: 'This wallet has used its 5 asks for today. More at midnight UTC.' }) })
    return route.fulfill({ status: 200, contentType: 'text/event-stream', body: fx.streamedError(now) })
  })
  await page.goto('/#/ask')
  const p = panel(page)
  await expect(p.getByTestId('ask-box')).toBeVisible(FIRST_OPEN)
  await p.getByTestId('ask-box').fill('What is System 1 watching?')
  await p.getByTestId('ask-send').click()
  await expect(p.getByTestId('ask-refused')).toHaveText('This wallet has used its 5 asks for today. More at midnight UTC.')
  await expect(p.getByTestId('ask-box')).toHaveValue('What is System 1 watching?')
  await expect(p.getByTestId('ask-turn')).toHaveCount(0)
  await p.getByTestId('ask-send').click()
  const t = p.getByTestId('ask-turn')
  await expect(t).toHaveAttribute('data-state', 'failed')
  await expect(t).toContainText('The model stopped responding part way. This ask wasn’t counted.')
  await expect(p.getByTestId('ask-refused')).toHaveCount(0)
  await shot(page, 'failed')
})

test('history: open a conversation to carry on, delete one with the styled confirm', async ({ page }) => {
  const now = Date.now()
  const deleted: number[] = []
  await mockApi(page, 'normal', {
    [INFO]: fx.ready(now),
    '/api/community/ask/conversations/12': fx.conversation12(now),
  })
  await page.route('**/api/community/ask/conversations', (route) =>
    route.fulfill({ status: 200, contentType: 'application/json', body: JSON.stringify({ conversations: fx.conversations(now).filter((c) => !deleted.includes(c.id)) }) }),
  )
  await page.route('**/api/community/ask/conversations/*/delete', async (route) => {
    deleted.push(Number(new URL(route.request().url()).pathname.split('/')[5]))
    await route.fulfill({ status: 200, contentType: 'application/json', body: JSON.stringify({ deleted: true }) })
  })
  await page.goto('/#/ask')
  const p = panel(page)
  await expect(p.getByRole('button', { name: 'History' })).toBeVisible(FIRST_OPEN)
  await p.getByRole('button', { name: 'History' }).click()
  const h = p.getByTestId('ask-history')
  await expect(h).toContainText('Conversations are kept for 90 days')
  await expect(h.locator('[data-conversation]')).toHaveCount(2)
  await expect(h.locator('[data-conversation="12"]')).toContainText('2 questions · 20 min ago')
  await shot(page, 'history')
  // Delete one: the confirm is the site's own dialog, never the browser's.
  await h.locator('[data-conversation="9"]').getByRole('button', { name: /Delete/ }).click()
  const confirm = page.getByRole('dialog', { name: 'Delete this conversation?' })
  await expect(confirm).toBeVisible()
  await expect(confirm).toContainText('deleted for good')
  await shot(page, 'delete-confirm')
  await confirm.getByRole('button', { name: 'Delete' }).click()
  await expect(confirm).toBeHidden()
  await expect(h.locator('[data-conversation]')).toHaveCount(1)
  expect(deleted).toEqual([9])
  // Open the other to carry on.
  await h.locator('[data-conversation="12"]').getByRole('button').first().click()
  await expect(p.getByTestId('ask-history')).toHaveCount(0)
  await expect(p.getByTestId('ask-turn')).toHaveCount(1)
  await expect(p.getByTestId('ask-turn')).toContainText('Which of today’s graduates kept the most of their pool?')
  await expect(p.getByTestId('ask-turn').getByTestId('ask-answer')).toContainText('$DUCKCLUB')
  await expect(p.getByTestId('ask-box')).toBeVisible()
})

const STATES: { name: string; info: (now: number) => unknown; state: string; words: RegExp; button: boolean }[] = [
  { name: 'not-holder', info: fx.notHolder, state: 'not_holder', words: /at least 100,000 MATRIOSHKA held or staked in this wallet; it has 1,200/, button: true },
  { name: 'wallet-used', info: fx.walletUsed, state: 'wallet_used', words: /Your wallet gets 5 asks a day, from its share of MATRIOSHKA\. More (at .+ your time \(00:00 UTC\)|in \d+ minutes|in a minute)/, button: true },
  { name: 'site-used', info: fx.siteUsed, state: 'site_used', words: /Every holder shares one daily count/, button: true },
  { name: 'budget-used', info: fx.budgetUsed, state: 'budget_used', words: /answered all it can across the site today/, button: true },
  { name: 'closed', info: fx.closed, state: 'closed', words: /switched off for the moment/, button: false },
  { name: 'test-closed', info: fx.testClosed, state: 'test_closed', words: /isn’t on the test list yet/, button: false },
]

for (const s of STATES) {
  test(`the ${s.name} state says why it can't take a question`, async ({ page }) => {
    const now = Date.now()
    await mockApi(page, 'normal', { [INFO]: s.info(now) })
    await page.goto('/#/braincam')
    await expect(page.getByRole('heading', { level: 1, name: 'Brain Cam' })).toBeVisible()
    await expect(page.getByTestId('ask-button')).toHaveCount(s.button ? 1 : 0)
    await page.goto('/#/ask')
    const p = panel(page)
    await expect(p).toBeVisible(FIRST_OPEN)
    await expect(p.getByTestId('ask-state')).toHaveAttribute('data-state', s.state)
    await expect(p.getByTestId('ask-state')).toContainText(s.words)
    await expect(p.getByTestId('ask-box')).toHaveCount(0)
    await expect(p).not.toContainText(/\$\d|USD|dollar|budget/)
    if (s.state === 'closed' || s.state === 'test_closed') {
      await expect(p.getByTestId('ask-quota')).toHaveCount(0)
      await expect(p.locator('[data-k=ask-wallet]')).toHaveText(fx.WALLET)
      await expect(p.getByTestId('ask-copy')).toBeVisible()
    }
    if (s.state === 'not_holder') {
      await expect(p.getByRole('button', { name: 'How to get and stake MATRIOSHKA' })).toBeVisible()
      await expect(p.getByTestId('ask-state')).toContainText('You need MATRIOSHKA to ask')
      await expect(p.getByRole('link', { name: 'Get MATRIOSHKA on pump.fun' })).toHaveAttribute('href', /^https:\/\/pump\.fun\/coin\/9HPjA1/)
    }
    await noOverflow(page)
    await shot(page, s.name)
    // Closing #/ask leaves the Brain Cam where it was.
    await p.getByRole('button', { name: 'Close Ask the Brain' }).click()
    await expect(p).toBeHidden()
    await expect(page).toHaveURL(/#\/braincam$/)
  })
}

test('a tester sees the button in a closed test; the brain unreachable is said, with a retry', async ({ page }) => {
  const now = Date.now()
  let fail = true
  await mockApi(page, 'normal')
  await page.route(`**${INFO}`, (route) =>
    fail ? route.fulfill({ status: 502, contentType: 'text/html', body: '<html>502</html>' }) : route.fulfill({ status: 200, contentType: 'application/json', body: JSON.stringify(fx.tester(now)) }),
  )
  await page.goto('/#/braincam')
  await expect(page.getByRole('heading', { level: 1, name: 'Brain Cam' })).toBeVisible()
  await expect(page.getByTestId('ask-button')).toHaveCount(0)
  await page.goto('/#/ask')
  const p = panel(page)
  await expect(p.getByTestId('ask-state')).toHaveAttribute('data-state', 'error', FIRST_OPEN)
  await expect(p.getByTestId('ask-state')).toContainText('Can’t reach the brain just now')
  await shot(page, 'error')
  fail = false
  const retry = p.getByRole('button', { name: 'Try again' })
  await expect(retry).toBeVisible()
  // The panel also tries again by itself (a focus, the minute's re-read): under load one of those can land first and
  // take the button away mid-click. Either way it ends ready.
  await retry.click({ timeout: 5_000 }).catch(() => undefined)
  await expect(p.getByTestId('ask-quota')).toHaveText('Today, site-wide: 312 of 400 asks left · Your wallet: 18 of 20 (on the test list)')
  await expect(p.getByTestId('ask-box')).toBeVisible()
  await page.keyboard.press('Escape')
  await expect(page.getByTestId('ask-button')).toBeVisible()
})

test('never in the stream or the broadcast view', async ({ page }) => {
  const now = Date.now()
  await mockApi(page, 'normal', { [INFO]: fx.ready(now) })
  await page.goto('/#/braincam')
  await expect(page.getByTestId('ask-button')).toBeVisible()
  for (const hash of ['#/braincam/stream', '#/braincam/stream?broadcast=1']) {
    await page.goto(`/${hash}`)
    await page.reload()
    await expect(page.getByTestId('braincam')).toBeVisible()
    await expect(page.getByTestId('ask-button')).toHaveCount(0)
    await expect(page.getByTestId('ask-button-page')).toHaveCount(0)
    await expect(page.getByTestId('ask-panel')).toHaveCount(0)
    await expect(page.getByText('Ask the Brain')).toHaveCount(0)
  }
})

test('from a coin’s check: "Ask about this coin" asks with it as the subject', async ({ page }) => {
  const now = Date.now()
  await mockApi(page, 'normal', { [INFO]: fx.ready(now) })
  const asked: unknown[] = []
  await page.route('**/api/community/ask/ask', async (route) => {
    asked.push(route.request().postDataJSON())
    await route.fulfill({ status: 200, contentType: 'text/event-stream', body: fx.streamed(now) })
  })
  await page.goto(`/#/check/${GRAD_MINT}`)
  await expect(page.getByTestId('check-result')).toBeVisible()
  await page.getByTestId('check-result').getByTestId('ask-about').click()
  const p = panel(page)
  await expect(p.getByTestId('ask-about-chip')).toContainText('About the coin 9HXP…qfXk', FIRST_OPEN)
  await p.getByTestId('ask-box').fill('Is its pool holding up?')
  await p.getByTestId('ask-send').click()
  await expect(p.getByTestId('ask-turn')).toContainText('About the coin 9HXP…qfXk')
  await expect(p.getByTestId('ask-turn').getByTestId('ask-answer')).toBeVisible()
  expect(asked).toEqual([{ text: 'Is its pool holding up?', about: GRAD_MINT }])
  // Taking the subject off asks about nothing in particular.
  await p.getByRole('button', { name: 'Stop asking about this coin' }).click()
  await expect(p.getByTestId('ask-about-chip')).toHaveCount(0)
  await shot(page, 'about-coin')
})

test('a link in an answer goes to that page and closes the panel', async ({ page }) => {
  const now = Date.now()
  await controlledStream(page)
  await mockApi(page, 'normal', { [INFO]: fx.ready(now) })
  await page.goto('/#/check')
  await page.getByTestId('ask-button').click()
  const p = panel(page)
  await expect(p.getByTestId('ask-box')).toBeVisible(FIRST_OPEN)
  await p.getByTestId('ask-box').fill('Which of today’s graduates kept the most of their pool?')
  await p.getByTestId('ask-box').press('Enter')
  for (const e of events(fx.streamed(now))) await push(page, e)
  await end(page)
  const link = p.getByTestId('ask-answer').getByRole('link', { name: 'the Brain Cam' })
  await expect(link).toBeVisible()
  await link.click()
  await expect(page).toHaveURL(/#\/braincam$/)
  await expect(p).toBeHidden()
})

test('the panel expands to the full width and back, and remembers it', async ({ page }, info) => {
  const now = Date.now()
  await mockApi(page, 'normal', { [INFO]: fx.signedOut(now) })
  await page.goto('/#/check')
  await page.getByTestId('ask-button').click()
  const p = panel(page)
  await expect(p).toBeVisible(FIRST_OPEN)
  const toggle = p.locator('[data-k=ask-wide-toggle]')
  if (info.project.name === 'phone') {
    // On a phone the panel is already the whole width: no toggle.
    await expect(toggle).toBeHidden()
    return
  }
  const vw = page.viewportSize()!.width
  const width = async () => (await p.boundingBox())!.width
  expect(await width()).toBeLessThan(vw * 0.6)
  await expect(toggle).toHaveText('Expand')
  await toggle.click()
  await expect(p).toHaveAttribute('data-wide', 'true')
  await expect(toggle).toHaveAttribute('aria-pressed', 'true')
  await expect(toggle).toHaveText('Side panel')
  await expect.poll(width).toBeGreaterThan(vw - 4)
  await noOverflow(page)
  // Remembered: open again after a reload and it is still full width.
  await page.reload()
  await page.getByTestId('ask-button').click()
  await expect(panel(page)).toHaveAttribute('data-wide', 'true', FIRST_OPEN)
  // And back to the side.
  await panel(page).locator('[data-k=ask-wide-toggle]').click()
  await expect(panel(page)).toHaveAttribute('data-wide', 'false')
  await expect.poll(async () => (await panel(page).boundingBox())!.width).toBeLessThan(vw * 0.6)
})

// The Chat view at 390 px and at desktop width (see playwright.config.ts):
// the owner token, the conversation list with today's spend against the cap,
// a stored conversation with its tool calls inline and expandable, and a new
// turn streamed from a mocked Server-Sent Events reply (no brain, no model);
// a turn's error or early stop kept below the reloaded history, and a new
// conversation selected even when its first turn fails or is stopped.
import { expect, test, type Page } from '@playwright/test'
import type { ChatEvent, Scope } from '../src/chat.ts'
import * as fx from '../src/chatFixtures.ts'
import { expectCurrent } from './mockApi.ts'

const TOKEN = 'owner-token-for-the-e2e'

type Post = { path: string; body: unknown; auth: string | null }

/** What a turn's POST answers: a stream of events, an HTTP error, or a
 * stream that waits until the test lets it go (for Stop). */
type Turn = ChatEvent[] | { status: number; error: string } | 'hang'

/** Serves the chat API. Conversations created here get ids 8, 9, …; each
 * conversation's turns answer in order from `turns` (conversation 8 streams
 * `fx.turnEvents` by default). */
async function mock(page: Page, opts: { refuse?: boolean; turns?: Record<number, Turn[]> } = {}) {
  const errors: string[] = []
  page.on('pageerror', (e) => errors.push(e.message))
  const posts: Post[] = []
  const turns: Record<number, Turn[]> = { 8: [fx.turnEvents], ...opts.turns }
  const created = new Map<number, Scope>()
  let nextId = 8
  const hanging: (() => void)[] = []
  const json = (body: unknown, status = 200) => ({ status, contentType: 'application/json', body: JSON.stringify(body) })
  await page.route('**/api/**', async (route) => {
    const req = route.request()
    const path = new URL(req.url()).pathname
    const auth = req.headers()['authorization'] ?? null
    if (req.method() === 'POST') posts.push({ path, body: req.postDataJSON(), auth })
    if (path === '/api/status') return route.fulfill(json({ now: Date.now() * 1000, contract: 5, recorder: { events: 0, last_seq: 0 }, engine: { connected: true } }))
    if (path.startsWith('/api/chat') && (opts.refuse || auth !== `Bearer ${TOKEN}`)) return route.fulfill(json({ error: 'owner token required' }, 403))
    if (path === '/api/chat') return route.fulfill(json(fx.overview))
    if (path === '/api/chat/conversations/7') return route.fulfill(json(fx.conversation7))
    if (path === '/api/chat/conversations/8') return route.fulfill(json(fx.conversation8))
    if (path === '/api/chat/conversations' && req.method() === 'POST') {
      const id = nextId++
      const scope = (req.postDataJSON() as { scope: Scope }).scope
      created.set(id, scope)
      return route.fulfill(json({ conversation: id === 8 ? fx.conversation8.conversation : { ...fx.conversation8.conversation, id, title: '', scope } }))
    }
    const view = /^\/api\/chat\/conversations\/(\d+)$/.exec(path)
    if (view && created.has(Number(view[1]))) {
      const id = Number(view[1])
      return route.fulfill(json({ ...fx.conversation8, conversation: { ...fx.conversation8.conversation, id, title: '', scope: created.get(id) }, messages: [] }))
    }
    const msg = /^\/api\/chat\/conversations\/(\d+)\/messages$/.exec(path)
    if (msg) {
      const turn = turns[Number(msg[1])]?.shift()
      if (!turn) return route.fulfill(json({ error: 'no turn mocked' }, 500))
      if (turn === 'hang') {
        await new Promise<void>((r) => hanging.push(r))
        // The page closed the stream (Stop); answering may fail now.
        return route.fulfill({ status: 200, contentType: 'text/event-stream', body: '' }).catch(() => {})
      }
      if (!Array.isArray(turn)) return route.fulfill(json({ error: turn.error }, turn.status))
      return route.fulfill({ status: 200, contentType: 'text/event-stream', body: fx.sseBody(turn) })
    }
    return route.fulfill(json({ error: 'not mocked' }, 404))
  })
  return { posts, errors, release: () => hanging.splice(0).forEach((r) => r()) }
}

async function noOverflow(page: Page) {
  const { sw, iw } = await page.evaluate(() => ({ sw: document.documentElement.scrollWidth, iw: innerWidth }))
  expect(sw, 'the page never scrolls sideways').toBeLessThanOrEqual(iw)
}

const withToken = (page: Page) => page.addInitScript((t) => sessionStorage.setItem('mb.owner_token', t), TOKEN)

test('the owner token opens the chat; a refused token says so', async ({ page }) => {
  const { errors } = await mock(page)
  await page.goto('/#/chat')
  await expect(page.getByRole('heading', { name: 'Chat', level: 1 })).toBeVisible()
  // No longer in the menu (Ask the Brain took its place), but the page still opens.
  await expectCurrent(page, null)
  const form = page.getByRole('region', { name: 'Owner token' })
  await form.getByLabel('Owner token').fill('wrong')
  await form.getByRole('button', { name: 'Open the chat' }).click()
  await expect(form.getByText('The owner token was not accepted.')).toBeVisible()
  await form.getByLabel('Owner token').fill(TOKEN)
  await form.getByRole('button', { name: 'Open the chat' }).click()
  await expect(page.getByRole('region', { name: 'Conversations' })).toBeVisible()
  await expect(page.locator('[data-k=spend]')).toContainText('$0.42 of $5.00')
  await noOverflow(page)
  expect(errors).toEqual([])
})

test('a stored conversation shows each tool call inline, expandable', async ({ page }) => {
  await withToken(page)
  const { errors } = await mock(page)
  await page.goto('/#/chat')
  const list = page.getByRole('region', { name: 'Conversations' })
  await expect(list.locator('[data-k=conversations] li')).toHaveCount(2)
  await list.getByRole('button', { name: /Which pools are hot\?/ }).click()
  const conv = page.getByRole('region', { name: 'Conversation' })
  await expect(conv.getByRole('heading', { name: 'Which pools are hot?' })).toBeVisible()
  await expect(conv.locator('[data-k=user]')).toHaveText('Which pools are hot?')
  await expect(conv.locator('[data-k=thinking]')).toContainText('The agenda lists hot pools.')
  await expect(conv.locator('[data-k=assistant]').last()).toHaveText('Two items are open; BONK / SOL leads.')
  const tool = conv.locator('[data-k=tool]')
  await expect(tool).toHaveCount(1)
  await expect(tool).toHaveAttribute('data-state', 'ok')
  await expect(tool.locator('[data-k=args]')).toHaveText('agenda limit=5')
  await expect(tool.locator('[data-k=summary]')).toHaveText('2 agenda')
  await expect(tool.locator('[data-k=result]')).toBeHidden()
  await tool.locator('summary').click()
  await expect(tool.locator('[data-k=result]')).toBeVisible()
  await expect(tool.locator('[data-k=result]')).toContainText(fx.POOL)
  await expect(conv.locator('[data-k=links]')).toContainText('agenda item 3')
  await expect(conv.locator('[data-k=scope]')).toContainText('looks things up only')
  await noOverflow(page)
  expect(errors).toEqual([])
})

test('a new turn streams, with the refused write shown as a tool error', async ({ page }) => {
  await withToken(page)
  const { posts, errors } = await mock(page)
  await page.goto('/#/chat')
  const list = page.getByRole('region', { name: 'Conversations' })
  await expect(list.getByRole('radio', { name: 'Read' })).toHaveAttribute('aria-checked', 'true')
  const conv = page.getByRole('region', { name: 'Conversation' })
  await expect(conv.getByRole('heading', { name: 'New conversation' })).toBeVisible()
  await conv.getByLabel('Message').fill('File a memo on the quiet day')
  await conv.getByLabel('Message').press('Enter')
  await expect(conv.locator('[data-k=assistant]').last()).toHaveText('This conversation can only read. Start one with the memo scope to write memos.')
  const tool = conv.locator('[data-k=tool]')
  await expect(tool).toHaveAttribute('data-state', 'refused')
  await expect(tool.locator('[data-k=summary]')).toHaveText('memo.submit needs the memo scope; this caller has read')
  await expect(tool.locator('[data-k=args]')).toContainText('memo.submit')
  await expect(conv.getByRole('heading', { name: 'File a memo on the quiet day' })).toBeVisible()
  expect(posts.map((p) => p.path)).toEqual(['/api/chat/conversations', '/api/chat/conversations/8/messages'])
  expect(posts[0].body).toEqual({ scope: 'read' })
  expect(posts[1].body).toEqual({ text: 'File a memo on the quiet day' })
  expect(posts.every((p) => p.auth === `Bearer ${TOKEN}`)).toBe(true)
  await noOverflow(page)
  expect(errors).toEqual([])
})

const done = (stop_reason: string): ChatEvent => ({
  type: 'done',
  stop_reason,
  usage: { calls: 16, tool_calls: 2, input_tokens: 1000, output_tokens: 50, cache_write_tokens: 0, cache_read_tokens: 0, cost_usd: 0.01 },
  spend: { today_usd: 0.43, cap_usd: 5 },
})

// Review 20261208-114631, F10: the turn's error or note is never stored, so
// it stays shown below the reloaded history until the next message.
test('a turn that ends at its limit keeps its note after the history reloads, until the next message', async ({ page }) => {
  await withToken(page)
  const { errors } = await mock(page, {
    turns: { 7: [[{ type: 'text', text: 'Looking.' }, done('call_limit')], [{ type: 'text', text: 'Fine.' }, done('end_turn')]] },
  })
  await page.goto('/#/chat')
  await page.getByRole('region', { name: 'Conversations' }).getByRole('button', { name: /Which pools are hot\?/ }).click()
  const conv = page.getByRole('region', { name: 'Conversation' })
  await expect(conv.locator('[data-k=assistant]').last()).toHaveText('Two items are open; BONK / SOL leads.')
  await conv.getByLabel('Message').fill('And now?')
  await conv.getByLabel('Message').press('Enter')
  // The stored history (conversation 7 as fixed) has come back without "Looking."; the note stays.
  await expect(conv.locator('[data-k=working]')).toHaveCount(0)
  await expect(conv.locator('[data-k=user]')).toHaveCount(1)
  await expect(conv.locator('[data-k=assistant]').last()).toHaveText('Two items are open; BONK / SOL leads.')
  await expect(conv.locator('[data-k=note]')).toHaveText("This reply stopped: it made too many attempts that couldn't run.")
  // The next message clears it.
  await conv.getByLabel('Message').fill('Try again')
  await conv.getByLabel('Message').press('Enter')
  await expect(conv.locator('[data-k=working]')).toHaveCount(0)
  await expect(conv.locator('[data-k=note]')).toHaveCount(0)
  expect(errors).toEqual([])
})

test("a new conversation's first turn that fails keeps its error after it is selected", async ({ page }) => {
  await withToken(page)
  const { errors } = await mock(page, { turns: { 8: [[{ type: 'text', text: 'Let me' }, { type: 'error', message: 'The model is overloaded; try again shortly.', spend: null }]] } })
  await page.goto('/#/chat')
  const conv = page.getByRole('region', { name: 'Conversation' })
  await conv.getByLabel('Message').fill('File a memo on the quiet day')
  await conv.getByLabel('Message').press('Enter')
  // Selected and reloaded (the stored title), with the error still shown.
  await expect(conv.getByRole('heading', { name: 'File a memo on the quiet day' })).toBeVisible()
  await expect(conv.locator('[data-k=working]')).toHaveCount(0)
  await expect(conv.locator('[data-k=note]')).toHaveText('The model is overloaded; try again shortly.')
  expect(errors).toEqual([])
})

// Review 20261208-114631, F13: a first turn that fails or is stopped still
// selects the conversation it created, so "New conversation" or another
// scope really starts a new one.
test('after a failed first turn, another scope starts a new conversation', async ({ page }) => {
  await withToken(page)
  const { posts, errors } = await mock(page, {
    turns: { 8: [{ status: 409, error: 'This conversation already has a reply in progress.' }], 9: [[{ type: 'text', text: 'Noted.' }, done('end_turn')]] },
  })
  await page.goto('/#/chat')
  const list = page.getByRole('region', { name: 'Conversations' })
  const conv = page.getByRole('region', { name: 'Conversation' })
  await conv.getByLabel('Message').fill('File a memo on the quiet day')
  await conv.getByLabel('Message').press('Enter')
  await expect(conv.getByRole('heading', { name: 'File a memo on the quiet day' })).toBeVisible()
  await expect(conv.locator('[data-k=note]')).toHaveText('This conversation already has a reply in progress.')
  await list.getByRole('radio', { name: 'Memo' }).click()
  await expect(conv.getByRole('heading', { name: 'New conversation' })).toBeVisible()
  await expect(conv.locator('[data-k=scope]')).toContainText('also claims agenda items')
  await conv.getByLabel('Message').fill('Write the memo')
  await conv.getByLabel('Message').press('Enter')
  await expect(conv.locator('[data-k=working]')).toHaveCount(0)
  expect(posts.map((p) => [p.path, p.body])).toEqual([
    ['/api/chat/conversations', { scope: 'read' }],
    ['/api/chat/conversations/8/messages', { text: 'File a memo on the quiet day' }],
    ['/api/chat/conversations', { scope: 'memo' }],
    ['/api/chat/conversations/9/messages', { text: 'Write the memo' }],
  ])
  expect(errors).toEqual([])
})

test('after a stopped first turn, New conversation starts a new one', async ({ page }) => {
  await withToken(page)
  const { posts, errors, release } = await mock(page, { turns: { 8: ['hang'], 9: [[{ type: 'text', text: 'Hello.' }, done('end_turn')]] } })
  await page.goto('/#/chat')
  const list = page.getByRole('region', { name: 'Conversations' })
  const conv = page.getByRole('region', { name: 'Conversation' })
  await conv.getByLabel('Message').fill('File a memo on the quiet day')
  await conv.getByLabel('Message').press('Enter')
  await expect(conv.locator('[data-k=working]')).toBeVisible()
  await conv.getByRole('button', { name: 'Stop' }).click()
  release()
  await expect(conv.getByRole('heading', { name: 'File a memo on the quiet day' })).toBeVisible()
  await expect(conv.locator('[data-k=note]')).toHaveText('Stopped.')
  await list.getByRole('button', { name: 'New conversation' }).click()
  await expect(conv.getByRole('heading', { name: 'New conversation' })).toBeVisible()
  await expect(conv.locator('[data-k=note]')).toHaveCount(0)
  await conv.getByLabel('Message').fill('Hello')
  await conv.getByLabel('Message').press('Enter')
  await expect(conv.locator('[data-k=working]')).toHaveCount(0)
  expect(posts.map((p) => p.path)).toEqual(['/api/chat/conversations', '/api/chat/conversations/8/messages', '/api/chat/conversations', '/api/chat/conversations/9/messages'])
  expect(errors).toEqual([])
})

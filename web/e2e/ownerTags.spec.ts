// The owner's tag page (#/owner/tags): the tags
// under their big narratives, the model's merge proposal accepted through a
// styled dialog (never a browser one), a rename, a merge, a retire, a
// refusal shown in the dialog, merged and retired tags on request, a tag the
// model made waiting for review until the owner shows it (TM-68), the owner
// token as a Bearer header and never a cookie; the token form when it's
// missing or refused; no sideways scroll at either size.
import { expect, test } from '@playwright/test'
import { checkAfterEach, mockApi, noOverflow } from './mockApi.ts'
import { ownerTags, ownerTagsAfterMerge, ownerTagsAfterShow } from '../src/community/narratives/tagsFixtures.ts'

checkAfterEach()

type Asked = { method: string; path: string; body: unknown; auth: string | null; cookie: string | null }

async function serve(page: import('@playwright/test').Page, opts: { refuse?: boolean } = {}) {
  const asked: Asked[] = []
  let merged = false
  let shown = false
  await page.route('**/api/community/owner/tags**', async (r) => {
    const req = r.request()
    const path = new URL(req.url()).pathname
    const body = req.postData() ? JSON.parse(req.postData() ?? '{}') : null
    asked.push({ method: req.method(), path, body, auth: req.headers().authorization ?? null, cookie: req.headers().cookie ?? null })
    if (opts.refuse) return r.fulfill({ status: 403, contentType: 'application/json', body: JSON.stringify({ error: 'Only the brain’s owner can do this.', code: 'owner' }) })
    if (req.method() === 'GET') return r.fulfill({ status: 200, contentType: 'application/json', body: JSON.stringify(merged ? ownerTagsAfterMerge : shown ? ownerTagsAfterShow : ownerTags) })
    if (path.endsWith('/proposals/7/accept')) merged = true
    if (path.endsWith('/moo-deng/accept')) shown = true
    if (path.endsWith('/hat-cat') && (body as { label?: string })?.label === 'Scam cat') {
      return r.fulfill({ status: 409, contentType: 'application/json', body: JSON.stringify({ error: 'a tag names a theme; "scam" isn’t used', code: 'refused' }) })
    }
    return r.fulfill({ status: 200, contentType: 'application/json', body: JSON.stringify({ tag: { slug: 'x', label: 'x', parent: null, color: null }, status: 'active' }) })
  })
  return asked
}

test('tags by big narrative; a proposal accepted, a rename, a merge and a retire, each through a styled dialog', async ({ page }) => {
  await mockApi(page, 'normal')
  const asked = await serve(page)
  await page.goto('/#/owner/tags')
  const o = page.getByTestId('owner-tags')
  await expect(o.locator('[data-big="people"] [data-tag]')).toHaveCount(2)
  await expect(o.locator('[data-big="animals"] [data-tag]')).toHaveCount(1)
  await expect(o.locator('[data-tag="pope-leo"]')).toContainText('Also: Leo XIV')
  await expect(o.getByTestId('tags-proposals')).toContainText('Leo the pope into Pope Leo')
  await noOverflow(page)

  // Merged and retired ones on request.
  await o.locator('[data-k="tags-all"]').check()
  await expect(o.locator('[data-tag="cat-in-a-hat"]')).toContainText('merged into hat-cat')
  await expect(o.locator('[data-tag="old-meme"] [data-k="tag-restore"]')).toBeVisible()
  await o.locator('[data-k="tags-all"]').uncheck()

  // Accept the model's proposal.
  await o.locator('[data-proposal="7"] [data-k="proposal-accept"]').click()
  const dialog = page.getByRole('dialog')
  await expect(dialog).toContainText('Merge Leo the pope into Pope Leo?')
  await dialog.locator('[data-k="tags-confirm"]').click()
  await expect(o.getByTestId('tags-done')).toHaveText('Leo the pope is merged into Pope Leo.')
  await expect(o.locator('[data-big="people"] [data-tag]')).toHaveCount(1)
  await expect(o.getByTestId('tags-proposals')).toHaveCount(0)

  // Rename Hat Cat: the address stays.
  await o.getByRole('button', { name: 'Edit Hat Cat' }).click()
  await dialog.getByLabel('Label').fill('Hat Cat meme')
  await dialog.getByLabel('Other names').fill('Cat in a hat, hat cat')
  await dialog.locator('[data-k="tags-confirm"]').click()
  await expect(o.getByTestId('tags-done')).toHaveText('Hat Cat meme is saved.')

  // A label the brain refuses: its words, in the dialog.
  await o.getByRole('button', { name: 'Edit Hat Cat' }).click()
  await dialog.getByLabel('Label').fill('Scam cat')
  await dialog.locator('[data-k="tags-confirm"]').click()
  await expect(dialog.getByTestId('tags-fail')).toContainText('a tag names a theme')
  // Too long: said before sending, Save off.
  await dialog.getByLabel('Label').fill('x'.repeat(30))
  await expect(dialog.getByText('A label has at most 24 characters.')).toBeVisible()
  await expect(dialog.locator('[data-k="tags-confirm"]')).toBeDisabled()
  await dialog.getByRole('button', { name: 'Cancel' }).click()

  // Merge Pope Leo into Hat Cat (the only other active one), then retire.
  await o.getByRole('button', { name: 'Merge Pope Leo' }).click()
  await expect(dialog).toContainText('Its 12 coins and its names move to Hat Cat')
  await dialog.locator('[data-k="tags-confirm"]').click()
  await expect(o.getByTestId('tags-done')).toHaveText('Pope Leo is merged into Hat Cat.')
  await o.getByRole('button', { name: 'Retire Hat Cat' }).click()
  await expect(dialog).toContainText('You can restore it later')
  await dialog.locator('[data-k="tags-confirm"]').click()
  await expect(o.getByTestId('tags-done')).toHaveText('Hat Cat is retired.')

  // Add a tag under a big narrative.
  await o.locator('[data-k="tags-add"]').click()
  await dialog.getByLabel('Label').fill('Moo Deng')
  await dialog.getByLabel('Big narrative', { exact: true }).selectOption('animals')
  await dialog.locator('[data-k="tags-confirm"]').click()
  await expect(o.getByTestId('tags-done')).toHaveText('Moo Deng is added.')

  const posts = asked.filter((a) => a.method === 'POST')
  expect(posts.map((a) => a.path)).toEqual([
    '/api/community/owner/tags/proposals/7/accept',
    '/api/community/owner/tags/hat-cat',
    '/api/community/owner/tags/hat-cat',
    '/api/community/owner/tags/pope-leo/merge',
    '/api/community/owner/tags/hat-cat/retire',
    '/api/community/owner/tags',
  ])
  expect(posts[1].body).toEqual({ label: 'Hat Cat meme', aliases: ['Cat in a hat', 'hat cat'] })
  expect(posts[3].body).toEqual({ into: 'hat-cat' })
  expect(posts[5].body).toEqual({ label: 'Moo Deng', description: '', parent: 'animals' })
  for (const a of asked) {
    expect(a.auth).toMatch(/^Bearer /)
    expect(a.cookie).toBeNull()
  }
})

test('a tag the model made waits for review, apart from the shown ones, until the owner shows it', async ({ page }) => {
  await mockApi(page, 'normal')
  const asked = await serve(page)
  await page.goto('/#/owner/tags')
  const o = page.getByTestId('owner-tags')
  const waiting = o.getByTestId('tags-pending')
  await expect(waiting.locator('[data-tag]')).toHaveCount(1)
  await expect(waiting.locator('[data-tag="moo-deng"]')).toContainText('The baby pygmy hippo at a zoo in Thailand.')
  await expect(waiting.locator('[data-tag="moo-deng"] [data-k="pending-facts"]')).toContainText('Under Animals · 1 coin · 1 creator with real buyers')
  await expect(o).toContainText('until coins from 2 different creators with real buyers carry it')
  // Not under its big narrative while it waits.
  await expect(o.locator('[data-big="animals"] [data-tag="moo-deng"]')).toHaveCount(0)
  await noOverflow(page)
  // Shown through a styled dialog.
  await o.getByRole('button', { name: 'Show Moo Deng' }).click()
  const dialog = page.getByRole('dialog')
  await expect(dialog).toContainText('Show Moo Deng?')
  await expect(dialog).toContainText('edit them first if they say more than the theme')
  await dialog.locator('[data-k="tags-confirm"]').click()
  await expect(o.getByTestId('tags-done')).toHaveText('Moo Deng is shown.')
  await expect(o.getByTestId('tags-pending')).toHaveCount(0)
  await expect(o.locator('[data-big="animals"] [data-tag="moo-deng"]')).toBeVisible()
  const posts = asked.filter((a) => a.method === 'POST')
  expect(posts.map((a) => a.path)).toEqual(['/api/community/owner/tags/moo-deng/accept'])
  expect(posts[0].auth).toMatch(/^Bearer /)
  expect(posts[0].cookie).toBeNull()
})

test('a refused token shows the token form again', async ({ page }) => {
  await mockApi(page, 'normal')
  await serve(page, { refuse: true })
  await page.goto('/#/owner/tags')
  const form = page.getByTestId('owner-token-form')
  await expect(form).toContainText('The owner token was not accepted')
  await noOverflow(page)
})

test('the menu leads to it, under Owner in Inside the brain', async ({ page }) => {
  await mockApi(page, 'normal')
  await serve(page)
  await page.goto('/#/markets')
  const nav = page.getByRole('navigation', { name: 'Views' })
  await nav.getByRole('button', { name: 'Inside the brain', exact: true }).click()
  await nav.getByRole('list', { name: 'Inside the brain' }).getByRole('link', { name: 'Narrative tags' }).click()
  await expect(page.getByRole('heading', { level: 1, name: 'Narrative tags' })).toBeVisible()
})

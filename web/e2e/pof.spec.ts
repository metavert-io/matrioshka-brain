// Proof of Foresight under Developers (#/developers/pof…): the footer's
// group, the introduction (draft 2's claims, what a record proves and what
// it can't), a whitepaper chapter (its pages, "On this page", headings that
// link to themselves, previous / next, links into the specification, the
// paper's figures), the Draft 2 note on the whitepaper's and the
// specification's first pages, a guide page (code in tabs with a copy button)
// and the guide's chart, the specification as bundled with the pump.fun
// profile as its own page, the phone's drawer, and the repository shown as
// opening to the public later while it is private. Desktop and phone
// (playwright.config.ts), light and dark. POFDOCS_SHOTS=<dir> keeps a
// full-page screenshot of each page.
import { expect, test, type Page } from '@playwright/test'
import { checkAfterEach, mockApi, noOverflow } from './mockApi.ts'

checkAfterEach()

const SCHEMES = ['light', 'dark'] as const
type Scheme = (typeof SCHEMES)[number]

async function shot(page: Page, name: string, scheme: Scheme) {
  const dir = process.env.POFDOCS_SHOTS
  if (!dir) return
  await page.evaluate(() => scrollTo(0, 0))
  await page.screenshot({ path: `${dir}/${name}-${scheme}-${test.info().project.name}.png`, fullPage: true })
}

const phone = () => test.info().project.name === 'phone'
/** The whitepaper as a PDF (web/public/developers/pof/). */
const PDF = '/developers/pof/proof-of-foresight-v1.0.pdf'
const nav = (page: Page) => page.getByRole('navigation', { name: 'Views' })
const h1 = (page: Page, name: string | RegExp) => page.getByRole('heading', { level: 1, name })
/** Nothing in the page became markup it shouldn't have. */
const noInjection = async (page: Page) => {
  await expect(page.locator('main script')).toHaveCount(0)
  await expect(page.locator('main img[src="x"]')).toHaveCount(0)
  await expect(page.locator('main iframe')).toHaveCount(0)
}
/** Every page: the four parts as tabs (the current one marked), pof/1 draft 2 (the whitepaper's pages: its version
 * 1.0 and its PDF), and the licences and Terms at the end. */
async function frame(page: Page, current: string) {
  const tabs = page.getByRole('navigation', { name: 'Proof of Foresight' })
  await expect(tabs.getByRole('link')).toHaveText(['Introduction', 'Whitepaper', 'Developer’s Guide', 'Specification'])
  await expect(tabs.locator('[aria-current=page]')).toHaveText(current)
  const paper = current === 'Whitepaper'
  await expect(page.getByText(paper ? 'Version 1.0' : 'pof/1 draft 2', { exact: true }).filter({ visible: true })).toHaveCount(1)
  if (paper) await expect(page.getByText('pof/1 draft 2', { exact: true }).filter({ visible: true })).toHaveCount(0)
  const footer = page.getByTestId('pof-footer')
  if (paper) await expect(footer.getByTestId('pof-pdf-footer')).toHaveAttribute('href', PDF)
  else await expect(footer.getByTestId('pof-pdf-footer')).toHaveCount(0)
  await expect(footer).toContainText('pof/1 draft 2 (pof/1-draft2): wire formats may change before pof/1 is final')
  await expect(footer).toContainText('(the repository opens to the public later)')
  await expect(footer).toContainText('CC BY 4.0')
  await expect(footer).toContainText('Apache-2.0')
  await expect(footer.getByRole('link', { name: 'Terms of Service' })).toHaveAttribute('href', 'https://metavert.io/terms-of-service')
  await expect(page.getByRole('navigation', { name: 'Breadcrumb' }).getByRole('link', { name: 'Developers' })).toHaveAttribute('href', '#/developers')
}

test('the footer’s Proof of Foresight group: the introduction, then the other three parts, on desktop and phone', async ({ page }) => {
  await mockApi(page, 'normal')
  await page.goto('/#/markets')
  await expect(nav(page).getByRole('button', { name: 'Developers', exact: true }), 'no longer a top menu').toHaveCount(0)
  const foot = page.locator('footer').getByRole('navigation', { name: 'For developers' })
  await expect(foot.getByRole('link', { name: 'Proof of Foresight', exact: true })).toHaveAttribute('href', '#/developers/pof')
  const list = foot.getByRole('list', { name: 'Proof of Foresight' })
  expect(await list.getByRole('link').evaluateAll((as) => as.map((a) => `${a.textContent} ${a.getAttribute('href')}`))).toEqual([
    'Whitepaper #/developers/pof/whitepaper',
    'Developer’s Guide #/developers/pof/guide',
    'Specification #/developers/pof/spec',
  ])
  await noOverflow(page)
  await list.getByRole('link', { name: 'Whitepaper' }).click()
  await expect(h1(page, 'Abstract')).toBeVisible()
  await expect(list.getByRole('link', { name: 'Whitepaper' })).toHaveAttribute('aria-current', 'page')
  await foot.getByRole('link', { name: 'Proof of Foresight', exact: true }).click()
  await expect(h1(page, 'Proof of Foresight')).toBeVisible()
  await expect(foot.getByRole('link', { name: 'Proof of Foresight', exact: true })).toHaveAttribute('aria-current', 'page')
  // The Developers overview points at it too.
  await page.goto('/#/developers')
  await expect(page.getByTestId('dev-pof').getByRole('link')).toHaveText(['Introduction', 'Whitepaper', 'Developer’s Guide', 'Specification'])
  await page.getByTestId('dev-pof').getByRole('link', { name: 'Specification' }).click()
  await expect(h1(page, 'Proof of Foresight: protocol pof/1')).toBeVisible()
})

for (const scheme of SCHEMES) {
  test.describe(scheme, () => {
    test.use({ colorScheme: scheme })

    test('the introduction: what it is, how it works, what it proves and can’t, who it’s for, what it costs, where it stands, how the Brain will use it', async ({ page }) => {
      await mockApi(page, 'normal')
      await page.goto('/#/developers/pof')
      await expect(h1(page, 'Proof of Foresight')).toBeVisible()
      await frame(page, 'Introduction')
      await expect(page.getByRole('region', { name: 'How it works' }).getByRole('listitem')).toHaveCount(6)
      await expect(page.getByRole('region', { name: 'How it works' })).toContainText('A ladder beside every score')
      await expect(page.getByRole('region', { name: 'How it works' })).toContainText('Complete, qualified or failed')
      // What a record proves, and what it can't: draft 2's narrower claims.
      await expect(page.getByTestId('pof-proves').getByRole('listitem')).toHaveCount(5)
      await expect(page.getByTestId('pof-cannot').getByRole('listitem')).toHaveCount(5)
      await expect(page.getByTestId('pof-cannot')).toContainText('that every forecast the producer made was logged')
      await expect(page.getByTestId('pof-cannot')).toContainText('that the producer runs no other logs, keys or models')
      await expect(page.getByRole('region', { name: 'Who it’s for' }).getByRole('listitem')).toHaveCount(3)
      const costs = page.getByRole('region', { name: 'What it costs' })
      await expect(costs).toContainText('5,060 lamports')
      await expect(costs).toContainText('0.0073 SOL')
      await expect(costs).toContainText('no token')
      const stands = page.getByRole('region', { name: 'Where it stands' })
      await expect(stands).toContainText('pof/1 draft 2')
      await expect(stands).toContainText('Python, Rust and TypeScript, version 0.2.0')
      await expect(stands).toContainText('87 cases')
      await expect(stands).toContainText('opens to the public later')
      await expect(stands).toContainText('sealed on Solana mainnet under mb-anchor/1 since 21 December 2026')
      await expect(stands).toContainText('its pof/1 log is being built')
      const brain = page.getByRole('region', { name: 'How the Brain will use it' })
      await expect(brain).toContainText('reserve_below')
      await expect(brain).toContainText('No wallet address')
      await expect(brain.locator('[data-figure="brain-status"]')).toContainText('The Brain’s pof/1 log is being built.')
      await expect(brain.locator('[data-figure="brain-status"]').getByRole('link', { name: 'Proofs' })).toHaveAttribute('href', '#/proofs')
      await expect(page.getByRole('region', { name: 'Read more' })).toContainText('Version 1.0, also as a PDF.')
      await expect(brain.getByRole('link', { name: 'The first implementation' })).toHaveAttribute('href', '#/developers/pof/whitepaper/first-implementation')
      await expect(page.locator('[data-figure="overview"] svg')).toBeVisible()
      // The repository is private: named, not linked, and said to open later.
      await expect(page.locator('[data-figure="repo-status"]')).toContainText('opens to the public later')
      await expect(page.locator('main a[href*="github.com/metavert-io/proof-of-foresight"]')).toHaveCount(0)
      // Draft 1's claims are gone; no hype or money promises.
      await expect(page.locator('main')).not.toContainText(/every forecast (is|was) (recorded|logged)|erasure|salted|dead\b|it will die/i)
      await expect(page.locator('main')).not.toContainText(/revolutionary|guarantee|profit|to the moon|get rich|zenodo/i)
      await expect(page.locator('main')).not.toContainText(/the log is live|log is live/i)
      await page.getByRole('link', { name: 'Read the whitepaper' }).click()
      await expect(h1(page, 'Abstract')).toBeVisible()
      await page.goBack()
      await expect(h1(page, 'Proof of Foresight')).toBeVisible()
      await noInjection(page)
      await noOverflow(page)
      await shot(page, 'intro', scheme)
    })

    test('a whitepaper chapter: its pages, “On this page”, self-linking headings, figures, previous and next, links into the spec', async ({ page }) => {
      await mockApi(page, 'normal')
      await page.goto('/#/developers/pof/whitepaper/protocol')
      await expect(h1(page, 'Protocol')).toBeVisible()
      await frame(page, 'Whitepaper')
      await expect(page.getByText('Chapter 5 of 19.')).toBeVisible()
      // The Draft 2 note is on the first page only.
      await expect(page.getByTestId('pof-draft-note')).toHaveCount(0)
      const body = page.getByTestId('pof-body')
      for (const f of ['overview', 'memo-chain']) await expect(body.locator(`[data-figure="${f}"] svg`)).toBeVisible()
      await expect(body.getByRole('table').first()).toBeVisible()
      await expect(body.getByRole('table').last()).toContainText('Qualified')
      // A heading links to itself.
      await expect(body.getByRole('link', { name: 'Link to “Entries and the log”' })).toHaveAttribute('href', '#/developers/pof/whitepaper/protocol/entries-and-the-log')
      if (!phone()) {
        const pages = page.getByRole('navigation', { name: 'Whitepaper pages' })
        await expect(pages.getByRole('listitem').getByRole('link')).toHaveCount(19)
        await expect(pages.locator('[aria-current=page]')).toHaveText('Protocol')
        // Under the pages, the PDF.
        await expect(pages.getByTestId('pof-pdf-side')).toHaveText('Download PDF (version 1.0)')
        await expect(pages.getByTestId('pof-pdf-side')).toHaveAttribute('href', PDF)
        const outline = page.getByTestId('pof-outline')
        await expect(outline.getByRole('link', { name: 'Anchoring on Solana' })).toBeVisible()
        await outline.getByRole('link', { name: 'Anchoring on Solana' }).click()
        await expect(page).toHaveURL(/#\/developers\/pof\/whitepaper\/protocol\/anchoring-on-solana$/)
        await expect(page.locator('#h-anchoring-on-solana')).toBeInViewport()
        await expect(outline.getByRole('link', { name: 'Anchoring on Solana' })).toHaveAttribute('aria-current', 'location')
      } else {
        // On a phone: the pages in a drawer, and "On this page" folded above the text.
        await expect(page.getByRole('navigation', { name: 'Whitepaper pages' })).toBeHidden()
        const folded = page.getByTestId('pof-outline-folded')
        await folded.locator('summary').click()
        await folded.getByRole('link', { name: 'Anchoring on Solana' }).click()
        await expect(page.locator('#h-anchoring-on-solana')).toBeInViewport()
      }
      // Into the specification, at the section named.
      await body.getByRole('link', { name: 'SPEC 9.4' }).first().click()
      await expect(page).toHaveURL(/#\/developers\/pof\/spec\/9-verification\/9-4-assurance-states$/)
      await expect(h1(page, '9. Verification')).toBeVisible()
      await expect(page.locator('#h-9-4-assurance-states')).toBeInViewport()
      await page.goBack()
      await expect(h1(page, 'Protocol')).toBeVisible()
      const pn = page.getByTestId('pof-prevnext')
      await expect(pn.getByRole('link', { name: /Previous.*Threat model/ })).toHaveAttribute('href', '#/developers/pof/whitepaper/threat-model')
      await pn.getByRole('link', { name: /Next.*Counting, outcomes and coverage/ }).click()
      await expect(h1(page, 'Counting, outcomes and coverage')).toBeVisible()
      for (const f of ['timeline', 'reserve', 'ladder', 'scoring']) await expect(page.locator(`[data-figure="${f}"] svg`)).toBeVisible()
      // The profile is linked from the chapter, at its outcome section.
      await expect(page.getByTestId('pof-body').getByRole('link', { name: 'profile, section 3' })).toHaveAttribute(
        'href',
        '#/developers/pof/spec/profile-pumpfun/3-outcome-pumpswap-reserve-twab-below-1',
      )
      await noInjection(page)
      await noOverflow(page)
      await shot(page, 'whitepaper-counting', scheme)
      await page.goto('/#/developers/pof/whitepaper/protocol')
      await expect(h1(page, 'Protocol')).toBeVisible()
      await shot(page, 'whitepaper-protocol', scheme)
    })

    test('the whitepaper’s first page: version 1.0 (no draft note), the PDF, the Zenodo DOIs, “Cite this”, the abstract; the disclosure as decided', async ({ page }) => {
      await mockApi(page, 'normal')
      await page.goto('/#/developers/pof/whitepaper')
      await expect(h1(page, 'Abstract')).toBeVisible()
      await frame(page, 'Whitepaper')
      // The paper is version 1.0: no draft note on its landing (the specification keeps its own).
      await expect(page.getByTestId('pof-draft-note')).toHaveCount(0)
      const note = page.getByTestId('pof-paper-note')
      await expect(note).toContainText('Version 1.0 · 21 December 2026')
      await expect(note).toContainText('It describes protocol pof/1 draft 2; where they differ, the specification governs.')
      await expect(note).not.toContainText(/\bdraft note\b|Draft 2 of/)
      // The PDF: a download from this site, served as a PDF.
      const pdf = note.getByRole('link', { name: 'Download PDF' })
      await expect(pdf).toHaveAttribute('href', PDF)
      await expect(pdf).toHaveAttribute('download', 'proof-of-foresight-v1.0.pdf')
      const [download] = await Promise.all([page.waitForEvent('download'), pdf.click()])
      expect(download.suggestedFilename()).toBe('proof-of-foresight-v1.0.pdf')
      const res = await page.request.get(PDF)
      expect(res.status()).toBe(200)
      expect(res.headers()['content-type']).toMatch(/^application\/pdf/)
      expect((await res.body()).subarray(0, 5).toString('latin1')).toBe('%PDF-')
      // The DOIs (Zenodo): all versions first, then this version, each linked to doi.org.
      const doi = page.getByTestId('pof-doi')
      await expect(doi.getByRole('link', { name: '10.5281/zenodo.25524315' })).toHaveAttribute('href', 'https://doi.org/10.5281/zenodo.25524315')
      await expect(doi.getByRole('link', { name: '10.5281/zenodo.25524316' })).toHaveAttribute('href', 'https://doi.org/10.5281/zenodo.25524316')
      // Cite this: version 1.0's own DOI, and BibTeX with a copy button.
      const cite = page.getByRole('region', { name: 'Cite this' })
      await expect(cite.getByTestId('pof-cite-text')).toHaveText(
        'Radoff, J. (2026). Proof of Foresight: A Transparency-Log Protocol for Population-Auditable Forecast Track Records (Version 1.0). Zenodo. https://doi.org/10.5281/zenodo.25524316',
      )
      await expect(cite.getByTestId('pof-cite-bibtex')).toContainText('@misc{radoff2026foresight,')
      await expect(cite.getByTestId('pof-cite-bibtex').getByRole('button', { name: 'Copy' })).toBeVisible()
      // The long DOIs and the citation never push the first page sideways, and nothing in them runs.
      await noOverflow(page)
      await noInjection(page)
      if (!phone()) await expect(page.getByTestId('pof-pdf-side')).toHaveAttribute('href', PDF)
      const body = page.getByTestId('pof-body')
      await expect(body).toContainText('Version 1.0, 21 December 2026')
      await expect(body).toContainText('Population-Auditable Forecast Track Records')
      await expect(body).toContainText('coverage ladder')
      await expect(body).toContainText('assurance state')
      await expect(body).toContainText('selection is made visible, not impossible')
      await expect(body.locator('[data-figure="overview"] svg')).toBeVisible()
      await page.goto('/#/developers/pof/whitepaper/disclosure')
      await expect(h1(page, 'Disclosure and availability')).toBeVisible()
      await expect(page.getByTestId('pof-body')).toContainText('Competing interests')
      await expect(page.getByTestId('pof-body')).toContainText('The author and the service do not trade coins the producer forecasts.')
      await expect(page.getByTestId('pof-body')).toContainText('The author reviewed and takes responsibility for all content.')
      await expect(page.getByTestId('pof-body')).not.toContainText(/placeholder|trading statement|for the author|suggested text/i)
      await expect(page.getByTestId('pof-body')).toContainText('This paper is archived on Zenodo: DOI 10.5281/zenodo.25524316 for this version, 10.5281/zenodo.25524315 for all versions.')
      await page.goto('/#/developers/pof/whitepaper/results')
      await expect(page.getByTestId('pof-body')).toContainText('Results are pending')
      await page.goto('/#/developers/pof/whitepaper/first-implementation')
      await expect(page.locator('[data-figure="rules"] svg')).toBeVisible()
      await expect(page.locator('[data-figure="brain-status"]')).toContainText('sealed on Solana mainnet under its first scheme')
      await expect(page.getByTestId('pof-paper-note')).toHaveCount(0)
      await expect(page.getByRole('region', { name: 'Cite this' })).toHaveCount(0)
      await shot(page, 'whitepaper-first-implementation', scheme)
      await noInjection(page)
      await noOverflow(page)
      await page.goto('/#/developers/pof/whitepaper')
      await expect(h1(page, 'Abstract')).toBeVisible()
      await shot(page, 'whitepaper-abstract', scheme)
    })

    test('a deep link opens at its heading; the guide’s scoring page has the chart, which answers the pointer and has a table view', async ({ page }) => {
      await mockApi(page, 'normal')
      await page.goto('/#/developers/pof/whitepaper/protocol/pins-rotation-and-compromise')
      await expect(h1(page, 'Protocol')).toBeVisible()
      await expect(page.locator('#h-pins-rotation-and-compromise')).toBeInViewport()
      await page.goto('/#/developers/pof/guide/scoring')
      await expect(h1(page, 'Scoring')).toBeVisible()
      const chart = page.getByTestId('pof-brier')
      await chart.scrollIntoViewIfNeeded()
      await expect(chart).toBeVisible()
      const b = (await chart.boundingBox())!
      // The plot's middle (its left margin is 40 of the view box's 340 units, its right 14): a base rate of 50%.
      await page.mouse.move(b.x + b.width * (183 / 340), b.y + b.height * 0.4)
      await expect(page.getByTestId('pof-brier-tip')).toContainText('0.2500 at a base rate of 50%')
      await page.mouse.move(0, 0)
      await expect(page.getByTestId('pof-brier-tip')).toHaveCount(0)
      // The keyboard moves the crosshair too.
      await chart.focus()
      await page.keyboard.press('ArrowRight')
      await expect(page.getByTestId('pof-brier-tip')).toContainText('85%')
      const table = page.locator('[data-figure="brier"] details')
      await table.locator('summary').click()
      await expect(table.locator('tbody tr')).toHaveCount(11)
      await expect(table.locator('tbody tr').nth(8)).toContainText('0.16')
      await expect(page.locator('[data-figure="brier"] figcaption')).toContainText('Where the event is common')
      await noOverflow(page)
      await shot(page, 'guide-scoring', scheme)
    })

    test('a guide page: code in Rust, Python and TypeScript as tabs, with a copy button', async ({ page, context, browserName }) => {
      if (browserName === 'chromium') await context.grantPermissions(['clipboard-read', 'clipboard-write'])
      await mockApi(page, 'normal')
      await page.goto('/#/developers/pof/guide/producing')
      await expect(h1(page, 'Producing a log')).toBeVisible()
      await frame(page, 'Developer’s Guide')
      const tabsets = page.getByTestId('pof-code-tabs')
      await expect(tabsets).toHaveCount(2)
      const first = tabsets.first()
      await expect(first.getByRole('tab')).toHaveText(['TypeScript', 'Python', 'Rust'])
      await expect(first.getByRole('tabpanel')).toContainText('export function canonical')
      await first.getByRole('tab', { name: 'Python' }).click()
      await expect(first.getByRole('tab', { name: 'Python' })).toHaveAttribute('aria-selected', 'true')
      await expect(first.getByRole('tabpanel')).toContainText('def canonical(v) -> str:')
      // Arrow keys move between tabs.
      await page.keyboard.press('ArrowRight')
      await expect(first.getByRole('tab', { name: 'Rust' })).toBeFocused()
      await expect(first.getByRole('tabpanel')).toContainText('fn canonical(v: &Value) -> String')
      await first.getByRole('button', { name: 'Copy' }).click()
      await expect(first.getByRole('button', { name: /Copied|Selected: copy it/ })).toBeVisible()
      if (browserName === 'chromium' && !phone()) expect(await page.evaluate(() => navigator.clipboard.readText())).toContain('fn canonical(v: &Value) -> String')
      // A single code block keeps the Developers pages' copy button.
      await expect(page.getByTestId('pof-body').locator('figure').filter({ hasText: '"kind": "log"' }).getByRole('button', { name: 'Copy' })).toBeVisible()
      await noInjection(page)
      await noOverflow(page)
      await page.evaluate(() => scrollTo(0, 0))
      await shot(page, 'guide-producing', scheme)
      await page.goto('/#/developers/pof/guide/quickstart')
      await expect(h1(page, 'Quickstart')).toBeVisible()
      await expect(page.locator('[data-figure="brain-status"]')).toBeVisible()
      await expect(page.getByTestId('pof-body')).toContainText('dig +short TXT _pof.matrioshka.metavert.io')
      await noOverflow(page)
      await shot(page, 'guide-quickstart', scheme)
    })

    test('the specification: SPEC.md draft 2 as bundled, page by page, read-only, with the Draft 2 note and the pump.fun profile as its own page', async ({ page }) => {
      await mockApi(page, 'normal')
      await page.goto('/#/developers/pof/spec')
      await expect(h1(page, 'Proof of Foresight: protocol pof/1')).toBeVisible()
      await frame(page, 'Specification')
      await expect(page.getByText(/SPEC\.md at commit 262da5d|SPEC\.md at commit [0-9a-f]{7}/)).toBeVisible()
      const note = page.getByTestId('pof-draft-note')
      await expect(note).toBeVisible()
      await expect(note).toContainText('Draft 2 of pof/1')
      await expect(note).toContainText('pof/1-draft2')
      await expect(note).toContainText('wire formats may change before pof/1 is final')
      await expect(page.getByTestId('pof-body')).toContainText('Proof of Foresight (PoF) is a protocol for forecast track records that a stranger can check.')
      // Draft 2's changelog is on the first page.
      await expect(page.locator('#h-changes-in-draft-2')).toBeVisible()
      if (!phone()) {
        const pages = page.getByRole('navigation', { name: 'Specification pages' })
        await expect(pages.getByRole('link')).toHaveCount(19)
        await expect(pages.getByRole('link').last()).toHaveText('Profile: pof-pumpfun/1')
      }
      await noOverflow(page)
      await shot(page, 'spec-introduction', scheme)
      await page.goto('/#/developers/pof/spec/9-verification')
      await expect(h1(page, '9. Verification')).toBeVisible()
      await expect(page.getByTestId('pof-draft-note')).toHaveCount(0)
      const codes = page.getByTestId('pof-body').getByRole('table').filter({ hasText: 'pin_mismatch' })
      await expect(codes).toContainText('pin_mismatch')
      await expect(codes).toContainText('history_horizon')
      // Nothing on the page can be edited.
      await expect(page.getByTestId('pof-body').locator('input, textarea, [contenteditable=true]')).toHaveCount(0)
      await noInjection(page)
      await noOverflow(page)
      await shot(page, 'spec-verification', scheme)
      // The profile: its own page after the appendices, with its own source.
      await page.goto('/#/developers/pof/spec/profile-pumpfun')
      await expect(h1(page, 'Proof of Foresight profile pof-pumpfun/1: pump.fun graduations and PumpSwap reserves')).toBeVisible()
      await expect(page.getByText(/profiles\/pumpfun\.md at commit [0-9a-f]{7}/)).toBeVisible()
      const body = page.getByTestId('pof-body')
      await expect(body).toContainText('pumpswap.reserve-twab-below/1')
      await expect(body.getByRole('table').first()).toBeVisible()
      await expect(page.locator('#h-3-outcome-pumpswap-reserve-twab-below-1')).toBeAttached()
      const pn = page.getByTestId('pof-prevnext')
      await expect(pn.getByRole('link', { name: /Previous.*Appendix B/ })).toHaveAttribute('href', '#/developers/pof/spec/appendix-b-references')
      await expect(pn.getByRole('link', { name: /Next/ })).toHaveCount(0)
      await noInjection(page)
      await noOverflow(page)
      await shot(page, 'spec-profile', scheme)
    })
  })
}

test('the film: shown on the introduction once it is uploaded, playing from this site; nothing before Play; hidden when there is none', async ({ page }) => {
  const film = { id: 'pof', title: 'Proof of Foresight: a new protocol', note: 'What it is and how it works.', available: true, url: '/api/community/films/pof', poster: null }
  await mockApi(page, 'normal', { '/api/community/films': { films: [film] } })
  const asked: string[] = []
  page.on('request', (r) => {
    if (new URL(r.url()).pathname === '/api/community/films/pof') asked.push(r.url())
  })
  await page.goto('/#/developers/pof')
  const sec = page.getByRole('region', { name: 'The film' })
  await expect(sec.getByRole('heading', { name: 'Proof of Foresight: a new protocol' })).toBeVisible()
  const video = sec.getByTestId('pof-film-video')
  await expect(video).toHaveAttribute('src', '/api/community/films/pof')
  await expect(video).toHaveAttribute('preload', 'none')
  await expect(sec).toContainText('What it is and how it works.')
  await noOverflow(page)
  expect(asked, 'nothing loads before Play').toEqual([])
  // Not uploaded: no panel at all.
  await page.unrouteAll({ behavior: 'ignoreErrors' })
  await mockApi(page, 'normal', { '/api/community/films': { films: [{ ...film, available: false }] } })
  await page.reload()
  await expect(h1(page, 'Proof of Foresight')).toBeVisible()
  await expect(page.getByTestId('pof-film')).toHaveCount(0)
})

test('on a phone or tablet the pages open in a drawer: Escape or the close button shuts it, a page picked opens', async ({ page }) => {
  test.skip(!phone(), 'the drawer is for narrow screens')
  await mockApi(page, 'normal')
  await page.goto('/#/developers/pof/guide/anchoring')
  await expect(h1(page, 'Anchoring')).toBeVisible()
  const open = page.getByTestId('pof-drawer-open')
  await expect(open).toContainText('Developer’s Guide: 3 of 9')
  await open.click()
  const drawer = page.getByRole('dialog', { name: 'Developer’s Guide pages' })
  await expect(drawer).toBeVisible()
  await expect(drawer.getByRole('link')).toHaveCount(9)
  await expect(drawer.locator('[aria-current=page]')).toBeFocused()
  await page.keyboard.press('Escape')
  await expect(drawer).toBeHidden()
  await expect(open).toBeFocused()
  await open.click()
  await page.getByRole('dialog').getByRole('button', { name: 'Close' }).click()
  await expect(page.getByRole('dialog')).toBeHidden()
  await open.click()
  await page.getByRole('dialog').getByRole('link', { name: 'FAQ' }).click()
  await expect(page.getByRole('dialog')).toBeHidden()
  await expect(h1(page, 'FAQ')).toBeVisible()
  await expect(page).toHaveURL(/#\/developers\/pof\/guide\/faq$/)
  // The page scrolls again once the drawer is shut.
  expect(await page.evaluate(() => document.body.style.overflow)).toBe('')
  await open.click()
  await expect(page.getByRole('dialog')).toBeVisible()
  await shot(page, 'drawer', 'light')
})

test('a code-tab group starts on its first language on every page; a chosen tab doesn’t carry over', async ({ page }) => {
  await mockApi(page, 'normal')
  await page.goto('/#/developers/pof/guide/producing')
  await expect(h1(page, 'Producing a log')).toBeVisible()
  const first = page.getByTestId('pof-code-tabs').first()
  await first.getByRole('tab', { name: 'Rust' }).click()
  await expect(first.getByRole('tab', { name: 'Rust' })).toHaveAttribute('aria-selected', 'true')
  // On to the next page in the same view (no reload): its groups start fresh.
  await page.getByTestId('pof-prevnext').getByRole('link', { name: /Next.*Anchoring/ }).click()
  await expect(h1(page, 'Anchoring')).toBeVisible()
  const groups = page.getByTestId('pof-code-tabs')
  await expect(groups.first()).toBeVisible()
  for (const g of await groups.all()) {
    await expect(g.getByRole('tab').first()).toHaveAttribute('aria-selected', 'true')
    await expect(g.getByRole('tabpanel')).not.toBeEmpty()
  }
  await page.goBack()
  await expect(h1(page, 'Producing a log')).toBeVisible()
  await expect(page.getByTestId('pof-code-tabs').first().getByRole('tab').first()).toHaveAttribute('aria-selected', 'true')
})

test('a link to the heading already in the address still scrolls to it: “On this page” and the heading’s own link', async ({ page }) => {
  await mockApi(page, 'normal')
  await page.goto('/#/developers/pof/whitepaper/protocol/anchoring-on-solana')
  await expect(page.locator('#h-anchoring-on-solana')).toBeInViewport()
  await page.evaluate(() => scrollTo(0, 0))
  await expect(page.locator('#h-anchoring-on-solana')).not.toBeInViewport()
  if (!phone()) {
    await page.getByTestId('pof-outline').getByRole('link', { name: 'Anchoring on Solana' }).click()
  } else {
    const folded = page.getByTestId('pof-outline-folded')
    await folded.locator('summary').click()
    await folded.getByRole('link', { name: 'Anchoring on Solana' }).click()
  }
  await expect(page.locator('#h-anchoring-on-solana')).toBeInViewport()
  await expect(page).toHaveURL(/#\/developers\/pof\/whitepaper\/protocol\/anchoring-on-solana$/)
  // The heading's own link, once the reader has scrolled on past it.
  await page.evaluate(() => scrollBy(0, 1600))
  await expect(page.locator('#h-anchoring-on-solana')).not.toBeInViewport()
  await page.evaluate(() => document.querySelector<HTMLElement>('#h-anchoring-on-solana a[aria-label]')?.click())
  await expect(page.locator('#h-anchoring-on-solana')).toBeInViewport()
})

test('the drawer closes when the window widens past the drawer’s width, and the page scrolls again', async ({ page }) => {
  test.skip(!phone(), 'the drawer is for narrow screens')
  await mockApi(page, 'normal')
  await page.goto('/#/developers/pof/guide/anchoring')
  await page.getByTestId('pof-drawer-open').click()
  await expect(page.getByRole('dialog', { name: 'Developer’s Guide pages' })).toBeVisible()
  expect(await page.evaluate(() => document.body.style.overflow)).toBe('hidden')
  await page.setViewportSize({ width: 1360, height: 900 })
  await expect(page.getByRole('dialog')).toHaveCount(0)
  // The scroll comes back in the drawer's effect cleanup, which can run just after the drawer leaves the page.
  await expect.poll(() => page.evaluate(() => document.body.style.overflow)).toBe('')
  await expect(page.getByRole('navigation', { name: 'Developer’s Guide pages' })).toBeVisible()
})

test('an unknown page opens its part’s first page; an unknown part, the introduction', async ({ page }) => {
  await mockApi(page, 'normal')
  await page.goto('/#/developers/pof/guide/nope')
  await expect(h1(page, 'Quickstart')).toBeVisible()
  await page.goto('/#/developers/pof/<img src=x onerror=alert(1)>')
  await expect(h1(page, 'Proof of Foresight')).toBeVisible()
  await noInjection(page)
})

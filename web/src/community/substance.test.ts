// The substance check (substance/substance.ts): reading the brain's answers
// and refusals, the repo's facts and the fee sharing in words, links only
// from values with the right shape, the per-class rows. Built on the real
// answers the brain gave in its own tests (substanceFixtures.ts).
import { test } from 'node:test'
import assert from 'node:assert/strict'
import {
  CLASSES,
  CLASS_LABEL,
  aliveWords,
  classRows,
  dateWords,
  evidenceLinks,
  feeLine,
  getClasses,
  getSubstance,
  githubLink,
  isClass,
  lead,
  modelLine,
  repoLines,
  sourceWords,
  step,
  substancePath,
} from './substance/substance.ts'
import { copycat, developer, fork, pending, pure, tagAi } from './substance/substanceFixtures.ts'

const fake = (status: number, body: unknown, json = true) =>
  (async () => new Response(json ? JSON.stringify(body) : String(body), { status, headers: { 'content-type': json ? 'application/json' : 'text/html' } })) as unknown as typeof fetch

test('an answer, a coin the brain doesn’t know, and trouble are each read', async () => {
  const a = await getSubstance('x', fake(200, developer))
  assert.ok(a.ok && a.data.class === 'developer')
  const p = await getSubstance('x', fake(200, pending('M1')))
  assert.ok(p.ok && p.data.class === null)
  const unknown = await getSubstance('x', fake(404, { error: 'The brain hasn’t read this coin.', code: 'not_found' }))
  assert.ok(!unknown.ok && unknown.hidden)
  const own = await getSubstance('x', fake(422, { error: 'MATRIOSHKA', code: 'own_coin' }))
  assert.ok(!own.ok && own.hidden)
  const bad = await getSubstance('x', fake(502, '<html>502</html>', false))
  assert.ok(!bad.ok && !bad.hidden && bad.words.includes('HTTP 502'))
  const wrong = await getSubstance('x', fake(200, { format: 'something/1' }))
  assert.ok(!wrong.ok, 'another format is no answer')
  const away = await getSubstance('x', (async () => {
    throw new TypeError('Failed to fetch')
  }) as unknown as typeof fetch)
  assert.ok(!away.ok && away.status === 0)
  assert.equal(substancePath('a/b'), '/api/community/narratives/coins/a%2Fb/substance')
  const c = await getClasses('ai', 30, fake(200, tagAi))
  assert.ok(c.ok && c.data.slug === 'ai')
})

test('class labels say what was checked, never who is behind a coin (TM-76)', () => {
  for (const c of CLASSES) assert.ok(!/developer|backed|behind|official|team/i.test(CLASS_LABEL[c]), CLASS_LABEL[c])
  assert.equal(CLASS_LABEL.developer, 'Its project names this coin')
  assert.equal(CLASS_LABEL.code, 'Links a repo with code')
})

test('the classes run from least to most substance', () => {
  assert.deepEqual(CLASSES, ['pure', 'claims_no_code', 'code', 'developer'])
  assert.equal(step('pure'), 0)
  assert.equal(step('developer'), 3)
  assert.ok(isClass('code') && !isClass('scam') && !isClass(null))
})

test('the project’s own coin: its repo’s facts in plain words', () => {
  const r = developer.repo!
  const lines = repoLines(r)
  assert.equal(lines[0], 'Made 8 Jan 2026, 110 days before the coin.')
  assert.equal(lines[1], '100+ commits on 4 days dated before the coin; 3 weeks with commits (dates their authors set, so they count for little).')
  // SEC-G1: unsigned commits name no account; the owner's is GitHub's own fact.
  assert.equal(lines[2], 'No verified commits; example-dev since 2016.')
  assert.equal(repoLines({ ...r, contributors: 2 })[2], '2 accounts with verified commits; example-dev since 2016.')
  // A repo GitHub made days before the coin, or a README aimed at AI readers, is said plainly.
  const fresh = repoLines({ ...r, copy: ['new'], aimed_at_ai: true })
  assert.ok(fresh.includes('GitHub made the repo less than a week before the coin, too recently for its code to count.'))
  assert.ok(fresh.includes('Its README or file names hold text aimed at AI readers, so its code isn’t counted.'))
  assert.equal(lines[3], 'From others before the coin: 0 issues, 0 pull requests.')
  assert.ok(lines.includes('Names this coin’s mint in its README and the project’s site.'))
  assert.ok(lines.includes('Activity: some history GitHub dated before the coin.'))
  assert.ok(lines.some((l) => l.endsWith('(stars count for little).')))
  assert.equal(
    feeLine(developer.fee_sharing!.shares[0]),
    '100% of its creator fees go to GitHub account example-dev on pump.fun, which has claimed 4,745.5 SOL in fees in all, from every coin that pays it.',
  )
  assert.equal(modelLine(developer.model), 'A small model read its README and files: the code is what the coin claims (high confidence).')
  assert.equal(sourceWords(developer.sources), 'From GitHub and Solana')
})

test('a copycat: the ticker said, the mint not, the fees seen paying the same account', () => {
  const lines = repoLines(copycat.repo!)
  assert.ok(lines.includes('Names the coin’s ticker, not its mint (other coins can share a ticker).'))
  assert.equal(
    feeLine(copycat.fee_sharing!.shares[0]),
    '100% of its creator fees go to GitHub account example-dev on pump.fun, which has claimed 4,745.5 SOL in fees in all, from every coin that pays it. The brain has seen 2 coins paying it.',
  )
  assert.ok(copycat.words.includes('may only use the project'))
})

test('a fork and a pure narrative', () => {
  assert.ok(repoLines(fork.repo!).includes('A fork of example-dev/three.ws.'))
  assert.equal(fork.class, 'claims_no_code')
  assert.equal(pure.repo, null)
  assert.equal(sourceWords(pure.sources), 'From the coin’s own words')
  assert.equal(feeLine({ account: 'x', url: null, share_pct: 50, github: null }), null)
  assert.equal(modelLine(null), null)
})

test('links come only from values with the right shape', () => {
  assert.equal(githubLink('https://github.com/example-dev/three.ws'), 'https://github.com/example-dev/three.ws')
  assert.equal(githubLink('https://github.com/example-dev'), 'https://github.com/example-dev')
  for (const bad of ['http://github.com/a/b', 'https://github.com.evil.io/a/b', 'javascript:alert(1)', 'https://gist.github.com/a', 5, null])
    assert.equal(githubLink(bad), null, String(bad))
  const ev = evidenceLinks(developer.evidence)
  const repo = ev.find((e) => e.label === 'The repo')!
  assert.equal(repo.page, 'https://github.com/example-dev/three.ws')
  assert.ok(repo.stored?.startsWith('/api/evidence/'))
  const fees = ev.find((e) => e.label === 'pump.fun fee sharing on Solana')!
  assert.equal(fees.page, 'https://solscan.io/account/9wgvwps9qK5jNniC5RJdrYCfaV3CLKTnxYVqBjXwegEV')
  const site = ev.find((e) => e.label === 'The coin’s website' || e.label === "The coin's website")!
  assert.equal(site.page, null, 'a coin’s own website is never made a link')
  assert.deepEqual(evidenceLinks([{ kind: 'x', label: 'x', url: 'https://evil.example', evidence: 'nothex' }]), [{ label: 'x', page: null, stored: null }])
})

test('per-class rows and survival in words', () => {
  const rows = classRows(tagAi)
  assert.deepEqual(
    rows.map((r) => [r.class, r.coins]),
    [
      ['pure', 1],
      ['claims_no_code', 0],
      ['code', 1],
      ['developer', 1],
    ],
  )
  assert.equal(aliveWords(rows[0], '1h'), '1 of 1 alive at 1 hour')
  assert.equal(aliveWords(rows[1], '1h'), null)
  assert.equal(classRows({ ...tagAi, classes: [] }).length, 4)
  assert.equal(dateWords(Date.UTC(2026, 0, 8, 20, 46)), '8 Jan 2026')
})

test('no word of advice or accusation anywhere in the panel’s words', () => {
  const all = [developer, copycat, fork, pure]
    .flatMap((s) => [s.words, s.about ?? '', ...(s.repo ? repoLines(s.repo) : []), ...(s.fee_sharing?.shares.map(feeLine) ?? []), modelLine(s.model) ?? ''])
    .join(' ')
  assert.doesNotMatch(all, /\b(scam|fake|rug|buy|sell|should|safe|behind this coin|made this coin)\b/i)
})

test('the panel leads with the words’ first sentence', () => {
  assert.equal(lead(developer.words, developer.label), 'example-dev/three.ws names this coin\'s mint in its README.')
  assert.equal(lead(copycat.words, copycat.label), 'example-dev/three.ws has source code.')
  assert.equal(lead(fork.words, fork.label), 'example-fork/three.ws is a fork of example-dev/three.ws, made 235 days before the brain saw it trading.')
  assert.equal(lead('One sentence', null), 'One sentence')
  assert.equal(lead(pure.words, pure.label), 'It doesn\'t claim to be software, and its own words link no GitHub repo.')
  assert.equal(githubLink('https://github.com/example-dev/three.ws/blob/main/README.md'), 'https://github.com/example-dev/three.ws/blob/main/README.md')
  assert.equal(githubLink('https://github.com/a/b/settings'), null)
  assert.equal(githubLink('https://github.com/a/b?tab=x'), null)
})

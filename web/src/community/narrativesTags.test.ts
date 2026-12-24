// Narrative tags' pure pieces (community/narratives/tags.ts): the tag shape
// every surface reads, the owner's page read defensively and grouped, the
// form checks.
import { test } from 'node:test'
import assert from 'node:assert/strict'
import { colorOk, descriptionProblem, groups, labelProblem, mergeTargets, ownerTagsOf, parseAliases, pendingTags, tagHref, tagRefOf, tagRefsOf } from './narratives/tags.ts'
import { ownerTags } from './narratives/tagsFixtures.ts'

test('a tag reads as {slug, label, parent, color}; anything else is dropped', () => {
  assert.deepEqual(tagRefOf({ slug: 'pope-leo', label: 'Pope Leo', parent: 'people', color: '#EC4899', extra: 1 }), { slug: 'pope-leo', label: 'Pope Leo', parent: 'people', color: '#ec4899' })
  assert.equal(tagRefOf({ slug: 'Not A Slug', label: 'x' }), null)
  assert.equal(tagRefOf({ slug: 'x', label: '' }), null)
  assert.equal(tagRefOf(null), null)
  // Invisible and direction characters out; a bad colour or parent is none.
  assert.deepEqual(tagRefOf({ slug: 'x', label: 'Hat‮ Cat', parent: '<b>', color: 'red' }), { slug: 'x', label: 'Hat Cat', parent: null, color: null })
  // The big narrative first, at most two.
  const refs = tagRefsOf([
    { slug: 'pope-leo', label: 'Pope Leo', parent: 'people', color: '#ec4899' },
    { slug: 'people', label: 'Celebrities & people', parent: null, color: '#ec4899' },
    { slug: 'third', label: 'Third', parent: 'people', color: null },
  ])
  assert.deepEqual(
    refs.map((r) => r.slug),
    ['people', 'pope-leo'],
  )
  assert.deepEqual(tagRefsOf('nope'), [])
  assert.equal(tagHref('pope-leo'), '#/narratives/pope-leo')
})

test('the owner’s tags read defensively and group under their big narratives', () => {
  const d = ownerTagsOf(ownerTags)
  assert.equal(d.tags.length, 8)
  assert.equal(d.public_creators, 2)
  // The model's new tag waits for review: listed on its own, not under its
  // big narrative.
  assert.deepEqual(
    pendingTags(d.tags).map((t) => [t.slug, t.creators]),
    [['moo-deng', 1]],
  )
  assert.equal(d.proposals.length, 1)
  assert.equal(d.proposals[0].from_label, 'Leo the pope')
  assert.equal(d.history[0].action, 'merged')
  const active = groups(d.tags, false)
  assert.deepEqual(
    active.map((g) => [g.big.slug, g.tags.map((t) => t.slug)]),
    [
      ['people', ['pope-leo', 'leo-the-pope']],
      ['animals', ['hat-cat']],
    ],
  )
  const all = groups(d.tags, true)
  assert.deepEqual(
    all[1].tags.map((t) => [t.slug, t.status]),
    [
      ['hat-cat', 'active'],
      ['old-meme', 'retired'],
      ['cat-in-a-hat', 'merged'],
    ],
  )
  assert.deepEqual(
    mergeTargets(d.tags, 'leo-the-pope').map((t) => t.slug),
    ['hat-cat', 'pope-leo'],
  )
  assert.deepEqual(ownerTagsOf(null), { tags: [], proposals: [], history: [], public_creators: 0 })
  assert.deepEqual(ownerTagsOf({ tags: [{ slug: 'x' }], proposals: [{ id: 'x' }], history: [{}] }), { tags: [], proposals: [], history: [], public_creators: 0 })
})

test('the forms check lengths, colours and aliases before sending', () => {
  assert.equal(labelProblem('Pope Leo'), null)
  assert.match(labelProblem('  ') ?? '', /empty/)
  assert.match(labelProblem('x'.repeat(25)) ?? '', /24/)
  assert.equal(descriptionProblem('ok'), null)
  assert.match(descriptionProblem('y'.repeat(141)) ?? '', /140/)
  assert.ok(colorOk('#8b5cf6'))
  assert.ok(!colorOk('violet'))
  assert.deepEqual(parseAliases(' Leo XIV, , leo xiv, Pope Leo '), ['Leo XIV', 'Pope Leo'])
})

// What GET /api/community/owner/tags answers (`mb-tags-owner/1`), for the
// unit tests and Playwright: two big narratives with cultural tags (one
// merged, one retired, one the model made that waits for review), an open
// merge proposal, a little history.
export const ownerTags = {
  format: 'mb-tags-owner/1',
  tags: [
    { slug: 'people', label: 'Celebrities & people', parent: null, color: '#ec4899', kind: 'big', description: 'Coins about famous or viral people.', aliases: [], status: 'active', merged_into: null, proposed_by: 'seed', created_at: 1766000000000, coins_7d: 31, coins: 120 },
    { slug: 'animals', label: 'Animals', parent: null, color: '#f59e0b', kind: 'big', description: 'Coins about animals.', aliases: [], status: 'active', merged_into: null, proposed_by: 'seed', created_at: 1766000000000, coins_7d: 44, coins: 210 },
    { slug: 'pope-leo', label: 'Pope Leo', parent: 'people', color: '#ec4899', kind: 'culture', description: 'The new pope, Leo XIV, and the memes about him.', aliases: ['Leo XIV'], status: 'active', merged_into: null, proposed_by: 'model', created_at: 1766200000000, coins_7d: 9, coins: 12 },
    { slug: 'leo-the-pope', label: 'Leo the pope', parent: 'people', color: '#ec4899', kind: 'culture', description: '', aliases: [], status: 'active', merged_into: null, proposed_by: 'model', created_at: 1766210000000, coins_7d: 2, coins: 2 },
    { slug: 'hat-cat', label: 'Hat Cat', parent: 'animals', color: '#f59e0b', kind: 'culture', description: 'A cat in a hat.', aliases: [], status: 'active', merged_into: null, proposed_by: 'model', created_at: 1766100000000, coins_7d: 5, coins: 30 },
    { slug: 'cat-in-a-hat', label: 'Cat in a hat', parent: 'animals', color: '#f59e0b', kind: 'culture', description: '', aliases: [], status: 'merged', merged_into: 'hat-cat', proposed_by: 'model', created_at: 1766110000000, coins_7d: 0, coins: 0 },
    { slug: 'old-meme', label: 'Old meme', parent: 'animals', color: '#f59e0b', kind: 'culture', description: '', aliases: [], status: 'retired', merged_into: null, proposed_by: 'model', created_at: 1765000000000, coins_7d: 0, coins: 4 },
    { slug: 'moo-deng', label: 'Moo Deng', parent: 'animals', color: '#f59e0b', kind: 'culture', description: 'The baby pygmy hippo at a zoo in Thailand.', aliases: [], status: 'pending', merged_into: null, proposed_by: 'model', created_at: 1766240000000, coins_7d: 1, coins: 1, creators: 1 },
  ],
  public_creators: 2,
  proposals: [{ id: 7, from: 'leo-the-pope', from_label: 'Leo the pope', into: 'pope-leo', into_label: 'Pope Leo', why: 'Both name the new pope.', proposed_at: 1766220000000 }],
  history: [
    { at: 1766230000000, slug: 'cat-in-a-hat', action: 'merged', detail: { into: 'hat-cat' }, by: 'owner' },
    { at: 1766210000000, slug: 'leo-the-pope', action: 'created', detail: { label: 'Leo the pope' }, by: 'model' },
  ],
}

/** The same with Moo Deng shown. */
export const ownerTagsAfterShow = {
  ...ownerTags,
  tags: ownerTags.tags.map((t) => (t.slug === 'moo-deng' ? { ...t, status: 'active' } : t)),
}

/** The same with the proposal accepted (leo-the-pope merged into pope-leo). */
export const ownerTagsAfterMerge = {
  ...ownerTags,
  tags: ownerTags.tags.map((t) => (t.slug === 'leo-the-pope' ? { ...t, status: 'merged', merged_into: 'pope-leo' } : t.slug === 'pope-leo' ? { ...t, aliases: ['Leo XIV', 'Leo the pope'], coins_7d: 11 } : t)),
  proposals: [],
}

// Proof of Foresight's four parts and their addresses (#/developers/pof[/<part>[/<page>[/<heading>]]]): the
// little the app's router (route.ts) and menu (navModel.ts) need, apart from the docs model (pof.ts), so the main
// bundle carries none of the docs.

export const POF_DOCS = [
  { id: 'intro', label: 'Introduction', title: 'Proof of Foresight' },
  { id: 'whitepaper', label: 'Whitepaper', title: 'Whitepaper' },
  { id: 'guide', label: 'Developer’s Guide', title: 'Developer’s Guide' },
  { id: 'spec', label: 'Specification', title: 'Specification' },
] as const
export type PofDoc = (typeof POF_DOCS)[number]['id']
export type PofRoute = { view: 'pof'; doc: PofDoc; page: string | null; section: string | null }

// A heading's id is at most 80 characters (slugify), plus a suffix (`-2`, `-3`…) when a page repeats a heading.
const ID = /^[a-z0-9][a-z0-9-]{0,89}$/
const idOrNull = (s: string | undefined) => {
  if (!s) return null
  let v = s
  try {
    v = decodeURIComponent(s)
  } catch {
    return null
  }
  return ID.test(v) ? v : null
}

/** The route a hash names, from the parts after `#/developers/pof/`. Anything unknown is the introduction. */
export function pofRoute(parts: string[]): PofRoute {
  const d = parts[0]
  if (d === 'whitepaper' || d === 'guide' || d === 'spec') return { view: 'pof', doc: d, page: idOrNull(parts[1]), section: idOrNull(parts[2]) }
  return { view: 'pof', doc: 'intro', page: null, section: null }
}

/** The address of a part, a page in it, and a heading on that page. */
export function pofHref(doc: PofDoc, page?: string | null, section?: string | null): string {
  if (doc === 'intro') return '#/developers/pof'
  return `#/developers/pof/${doc}${page ? `/${page}${section ? `/${section}` : ''}` : ''}`
}


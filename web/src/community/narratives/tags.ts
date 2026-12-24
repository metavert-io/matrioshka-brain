// Narrative tags: the pure pieces (no React, so `npm test` runs them).
//
// The tag JSON shape every surface uses (the narratives core):
// `{slug, label, parent, color}`; an item carries 1–2, its big narrative
// first, then its cultural tag. `tagRefsOf` reads them defensively for any
// view (the the surfaces stream's cards, pages and Ask answers).
//
// The owner's tag page (#/owner/tags) reads GET /api/community/owner/tags
// (`mb-tags-owner/1`) and changes tags with the owner token as a Bearer
// header (never a cookie) and JSON bodies: create, edit (a rename keeps the
// slug), merge, retire, restore, show a tag the model made (it waits for
// review: hidden on the site until the owner shows it or coins from
// `public_creators` creators with real buyers carry it), and the model's
// merge proposals (accept, dismiss). Labels and descriptions are someone
// else's words (the model's, the owner's): cleaned for showing, drawn as
// React text.
import { untrusted } from '../developers/developers.ts'

/** A tag as every item carries it. */
export type TagRef = { slug: string; label: string; parent: string | null; color: string | null }

const SLUG = /^[a-z0-9]+(-[a-z0-9]+)*$/
const COLOR = /^#[0-9a-f]{6}$/i

/** One tag from JSON, or null when it isn't one. */
export function tagRefOf(v: unknown): TagRef | null {
  if (!v || typeof v !== 'object') return null
  const o = v as Record<string, unknown>
  if (typeof o.slug !== 'string' || !SLUG.test(o.slug) || o.slug.length > 40) return null
  const label = untrusted(o.label, 24)
  if (!label) return null
  return {
    slug: o.slug,
    label,
    parent: typeof o.parent === 'string' && SLUG.test(o.parent) ? o.parent : null,
    color: typeof o.color === 'string' && COLOR.test(o.color) ? o.color.toLowerCase() : null,
  }
}

/** An item's tags (at most 2: the big narrative first, then its cultural tag). */
export function tagRefsOf(v: unknown): TagRef[] {
  if (!Array.isArray(v)) return []
  const out = v.map(tagRefOf).filter((t): t is TagRef => t !== null)
  out.sort((a, b) => Number(a.parent !== null) - Number(b.parent !== null))
  return out.slice(0, 2)
}

/** Where a tag's page is. */
export const tagHref = (slug: string) => `#/narratives/${encodeURIComponent(slug)}`

// ---- the owner's page ----

export type TagStatus = 'active' | 'pending' | 'merged' | 'retired'

export type OwnerTag = TagRef & {
  kind: 'big' | 'culture'
  description: string
  aliases: string[]
  status: TagStatus
  merged_into: string | null
  proposed_by: 'seed' | 'model' | 'owner'
  created_at: number
  coins_7d: number
  coins: number
  /** Distinct creators with real buyers whose coins carry it. */
  creators: number
}

export type Proposal = { id: number; from: string; from_label: string; into: string; into_label: string; why: string; proposed_at: number }
export type HistoryRow = { at: number; slug: string; action: string; by: string }
/** `public_creators`: how many creators' coins show a tag the model made
 * without the owner (0: only the owner shows them). */
export type OwnerTags = { tags: OwnerTag[]; proposals: Proposal[]; history: HistoryRow[]; public_creators: number }

const n0 = (v: unknown) => (typeof v === 'number' && Number.isFinite(v) && v >= 0 ? Math.round(v) : 0)
const ms = (v: unknown) => (typeof v === 'number' && Number.isFinite(v) ? v : 0)

/** The owner's tags, read defensively. */
export function ownerTagsOf(v: unknown): OwnerTags {
  const o = (v && typeof v === 'object' ? v : {}) as Record<string, unknown>
  const tags: OwnerTag[] = []
  for (const x of Array.isArray(o.tags) ? o.tags : []) {
    const t = tagRefOf(x)
    if (!t) continue
    const r = x as Record<string, unknown>
    const kind = r.kind === 'big' ? 'big' : 'culture'
    const status: TagStatus = r.status === 'merged' || r.status === 'retired' || r.status === 'pending' ? r.status : 'active'
    tags.push({
      ...t,
      kind,
      description: untrusted(r.description, 140),
      aliases: (Array.isArray(r.aliases) ? r.aliases : []).map((a) => untrusted(a, 24)).filter(Boolean),
      status,
      merged_into: typeof r.merged_into === 'string' && SLUG.test(r.merged_into) ? r.merged_into : null,
      proposed_by: r.proposed_by === 'seed' || r.proposed_by === 'owner' ? r.proposed_by : 'model',
      created_at: ms(r.created_at),
      coins_7d: n0(r.coins_7d),
      coins: n0(r.coins),
      creators: n0(r.creators),
    })
  }
  const proposals: Proposal[] = []
  for (const x of Array.isArray(o.proposals) ? o.proposals : []) {
    const p = (x ?? {}) as Record<string, unknown>
    if (typeof p.id !== 'number' || typeof p.from !== 'string' || typeof p.into !== 'string') continue
    proposals.push({ id: p.id, from: p.from, into: p.into, from_label: untrusted(p.from_label, 24) || p.from, into_label: untrusted(p.into_label, 24) || p.into, why: untrusted(p.why, 140), proposed_at: ms(p.proposed_at) })
  }
  const history: HistoryRow[] = []
  for (const x of Array.isArray(o.history) ? o.history : []) {
    const h = (x ?? {}) as Record<string, unknown>
    if (typeof h.slug !== 'string' || typeof h.action !== 'string') continue
    history.push({ at: ms(h.at), slug: untrusted(h.slug, 40), action: untrusted(h.action, 24), by: untrusted(h.by, 24) })
  }
  return { tags, proposals, history, public_creators: n0(o.public_creators) }
}

/** The cultural tags the model made that wait for the owner, newest first. */
export const pendingTags = (tags: OwnerTag[]) => tags.filter((t) => t.kind === 'culture' && t.status === 'pending').sort((a, b) => b.created_at - a.created_at)

/** Big narratives in their order, each with its tags (active first, then by
 * coins this week); `all` keeps merged and retired ones. Tags waiting for
 * review are listed on their own ([`pendingTags`]). */
export function groups(tags: OwnerTag[], all: boolean): { big: OwnerTag; tags: OwnerTag[] }[] {
  const rank = (t: OwnerTag) => (t.status === 'active' ? 0 : t.status === 'retired' ? 1 : 2)
  return tags
    .filter((t) => t.kind === 'big')
    .map((big) => ({
      big,
      tags: tags
        .filter((t) => t.kind === 'culture' && t.parent === big.slug && t.status !== 'pending' && (all || t.status === 'active'))
        .sort((a, b) => rank(a) - rank(b) || b.coins_7d - a.coins_7d || a.label.localeCompare(b.label)),
    }))
}

/** The tags a cultural tag can be merged into: the other active cultural tags. */
export const mergeTargets = (tags: OwnerTag[], from: string) => tags.filter((t) => t.kind === 'culture' && t.status === 'active' && t.slug !== from).sort((a, b) => a.label.localeCompare(b.label))

/** What a label or description can't be, said before sending (the brain
 * checks everything again: the name filter, accusing words, web addresses). */
export function labelProblem(label: string): string | null {
  const l = label.trim()
  if (!l) return 'A label can’t be empty.'
  if (Array.from(l).length > 24) return 'A label has at most 24 characters.'
  return null
}

export function descriptionProblem(d: string): string | null {
  return Array.from(d.trim()).length > 140 ? 'A description has at most 140 characters.' : null
}

export const colorOk = (c: string) => COLOR.test(c.trim())

/** "Leo XIV, Pope Leo ," → ["Leo XIV", "Pope Leo"] (each once). */
export function parseAliases(s: string): string[] {
  const out: string[] = []
  for (const a of s.split(',').map((x) => x.trim()).filter(Boolean)) if (!out.some((o) => o.toLowerCase() === a.toLowerCase())) out.push(a)
  return out
}

/** What an action did, in words. */
export const ACTION_WORDS: Record<string, string> = {
  created: 'added',
  edited: 'edited',
  merged: 'merged',
  absorbed: 'took in a merged tag',
  retired: 'retired',
  restored: 'restored',
  merge_dismissed: 'merge dismissed',
  accepted: 'shown by the owner',
  shown: 'shown: enough creators’ coins carry it',
}

// ---- the owner's API ----

export class TagsError extends Error {
  status: number
  constructor(status: number, message: string) {
    super(message)
    this.status = status
  }
}

/** Whether an error means the owner token was refused. */
export const refused = (e: unknown) => e instanceof TagsError && (e.status === 401 || e.status === 403)

async function call<T>(token: string, method: 'GET' | 'POST', path: string, body?: unknown): Promise<T> {
  let r: Response
  try {
    r = await fetch(`/api/community/owner/tags${path}`, {
      method,
      credentials: 'omit',
      headers: { authorization: `Bearer ${token}`, ...(method === 'POST' ? { 'content-type': 'application/json' } : {}) },
      body: method === 'POST' ? JSON.stringify(body ?? {}) : undefined,
    })
  } catch {
    throw new TagsError(0, 'The brain didn’t answer; it may be restarting.')
  }
  const v = (await r.json().catch(() => null)) as (T & { error?: unknown }) | null
  if (!r.ok) {
    const words = v && typeof v.error === 'string' ? untrusted(v.error, 200) : `HTTP ${r.status}`
    throw new TagsError(r.status, r.status === 401 || r.status === 403 ? 'The owner token was not accepted.' : words)
  }
  return v as T
}

const seg = (s: string) => encodeURIComponent(s)

export const tagsApi = {
  list: (token: string) => call<unknown>(token, 'GET', '').then(ownerTagsOf),
  create: (token: string, b: { label: string; description: string; parent?: string; color?: string }) => call<unknown>(token, 'POST', '', b),
  edit: (token: string, slug: string, b: { label?: string; description?: string; aliases?: string[]; parent?: string; color?: string }) => call<unknown>(token, 'POST', `/${seg(slug)}`, b),
  merge: (token: string, from: string, into: string) => call<unknown>(token, 'POST', `/${seg(from)}/merge`, { into }),
  retire: (token: string, slug: string) => call<unknown>(token, 'POST', `/${seg(slug)}/retire`, {}),
  restore: (token: string, slug: string) => call<unknown>(token, 'POST', `/${seg(slug)}/restore`, {}),
  /** Shows a tag the model made (it waits for review until then). */
  show: (token: string, slug: string) => call<unknown>(token, 'POST', `/${seg(slug)}/accept`, {}),
  accept: (token: string, id: number) => call<unknown>(token, 'POST', `/proposals/${id}/accept`, {}),
  dismiss: (token: string, id: number) => call<unknown>(token, 'POST', `/proposals/${id}/dismiss`, {}),
}

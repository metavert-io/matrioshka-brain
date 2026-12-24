// The substance check, the pure pieces:
// GET /api/community/narratives/coins/<mint>/substance (`mb-substance/1`)
// and the per-class numbers for a tag or Pump overall
// (`mb-substance-classes/1`), reading them, and the words and links the
// panel on Check a coin shows. Every fact and word is the brain's (built on
// the server from GitHub and Solana); this file only shapes them. Links
// are made only from values with the right shape (GitHub, Solscan, the
// brain's stored evidence). No React here, so `npm test` runs it.
import { evidenceLink, solscanLink } from '../links.ts'
import { plainError } from '../../states.ts'

export const FORMAT = 'mb-substance/1'
export const FORMAT_CLASSES = 'mb-substance-classes/1'

export type SubstanceClass = 'pure' | 'claims_no_code' | 'code' | 'developer'

/** From least to most substance. */
export const CLASSES: SubstanceClass[] = ['pure', 'claims_no_code', 'code', 'developer']

/** What each class checked (threat model TM-76: never who is behind a coin). */
export const CLASS_LABEL: Record<SubstanceClass, string> = {
  pure: 'Pure narrative',
  claims_no_code: 'Claims software, no code counted',
  code: 'Links a repo with code',
  developer: 'Its project names this coin',
}

/** A short name for the scale. */
export const CLASS_SHORT: Record<SubstanceClass, string> = {
  pure: 'Narrative',
  claims_no_code: 'No code counted',
  code: 'Code',
  developer: 'Names this coin',
}

export const isClass = (x: unknown): x is SubstanceClass => typeof x === 'string' && (CLASSES as string[]).includes(x)

export type Account = { login: string; created_at: number; age_days: number; url: string }

export type Repo = {
  url: string
  owner: string
  name: string
  full_name: string
  created_at: number
  pushed_at: number | null
  commits: number
  commits_capped: boolean
  commit_days: number
  weeks_active: number | null
  contributors: number
  two_way: boolean
  two_way_by: 'mint' | 'site' | null
  names_mint_in: string[]
  names_ticker: boolean
  homepage_is_site: boolean
  stars: number
  forks: number
  fork_of: string | null
  copy: string[]
  clones_of: string | null
  has_code: boolean
  source_files: number | null
  files: number
  whole_tree: boolean
  language: string | null
  predates_days: number
  activity: 'strong' | 'some' | 'thin' | 'none'
  older_accounts: number
  outside_issues: number | null
  outside_prs: number | null
  accounts: Account[]
  found_in: string
  aimed_at_ai: boolean
}

export type FeeGithub = {
  user_id: string
  login: string | null
  url: string | null
  claimed_sol: number
  claimed_words: string
  last_claimed: number | null
  coins_seen: number
  owns_repo: boolean
  commits_to_repo: boolean
}

export type FeeShare = { account: string; url: string | null; share_pct: number; github: FeeGithub | null }

export type FeeSharing = { config: string; url: string; active: boolean; locked: boolean; shares: FeeShare[] }

export type ModelReading = {
  matches: 'yes' | 'partly' | 'no' | 'unclear'
  template: boolean
  copy_said: boolean
  copy_of: string | null
  what_it_is: string | null
  confidence: 'low' | 'medium' | 'high'
}

export type Evidence = { kind: string; label: string; url?: string | null; evidence?: string | null }

export type Substance = {
  format: string
  mint: string
  pool?: string | null
  state: 'done' | 'failed' | 'pending'
  class: SubstanceClass | null
  label: string | null
  about: string | null
  words: string
  claims_software?: boolean | null
  repo: Repo | null
  fee_sharing: FeeSharing | null
  model: ModelReading | null
  website?: string | null
  website_read?: string | null
  checked_at: number | null
  next_at?: number | null
  checks?: number
  links?: string[]
  x_bio?: string
  evidence: Evidence[]
  sources: string[]
}

export type ClassRow = {
  class: SubstanceClass
  label: string
  coins: number
  graduated: number
  alive_1h: number
  alive_24h: number
  dying_1h?: number
  dead_1h?: number
  known_1h?: number
  alive_1h_pct?: number | null
  dying_24h?: number
  dead_24h?: number
  known_24h?: number
  alive_24h_pct?: number | null
  alive_7d?: number
  known_7d?: number
  creators?: number
  buyers?: number
  coins_read?: number
  participation?: number
}

export type Classes = {
  format: string
  slug: string
  days: number
  classes: ClassRow[]
  unchecked: number
  pump?: { classes: ClassRow[]; unchecked: number }
  tag?: { slug: string; label: string; parent: string | null; color: string | null } | null
  definitions?: { class: SubstanceClass; label: string; about: string }[]
  survival?: string
  sources?: string[]
  words: string
}

/** What a read gave: an answer, nothing to show (404: the brain doesn't
 * know the coin, the panel stays hidden), or trouble in plain words. */
export type Got<T> = { ok: true; data: T } | { ok: false; hidden: boolean; status: number; words: string }

async function read<T>(path: string, format: string, f: typeof fetch): Promise<Got<T>> {
  let r: Response
  try {
    r = await f(path, { credentials: 'same-origin', cache: 'no-store' })
  } catch (e) {
    return { ok: false, hidden: false, status: 0, words: `The brain didn’t answer: ${plainError((e as Error).message)}.` }
  }
  let body: unknown = null
  try {
    body = await r.json()
  } catch {
    body = null
  }
  const b = (body && typeof body === 'object' ? body : {}) as Record<string, unknown>
  if (r.ok && b.format === format) return { ok: true, data: b as T }
  return {
    ok: false,
    hidden: r.status === 404 || r.status === 422 || r.status === 400,
    status: r.status,
    words: typeof b.error === 'string' ? b.error : `The brain couldn’t answer: ${plainError(`HTTP ${r.status}`)}.`,
  }
}

export const substancePath = (coin: string) => `/api/community/narratives/coins/${encodeURIComponent(coin)}/substance`

export function getSubstance(coin: string, f: typeof fetch = fetch): Promise<Got<Substance>> {
  return read<Substance>(substancePath(coin), FORMAT, f)
}

export function getClasses(slug: string | null, days = 30, f: typeof fetch = fetch): Promise<Got<Classes>> {
  const path = slug ? `/api/community/narratives/tags/${encodeURIComponent(slug)}/substance?days=${days}` : `/api/community/substance?days=${days}`
  return read<Classes>(path, FORMAT_CLASSES, f)
}

/** A GitHub link, only when it is one. */
export function githubLink(url: unknown): string | null {
  if (typeof url !== 'string' || url.length > 300) return null
  try {
    const u = new URL(url)
    return u.protocol === 'https:' &&
      u.hostname === 'github.com' &&
      u.search === '' &&
      /^\/[A-Za-z0-9-]+(\/[A-Za-z0-9._-]+(\/(blob|tree|commits|issues|pulls|graphs)(\/[A-Za-z0-9._/-]+)?)?)?\/?$/.test(u.pathname)
      ? u.href
      : null
  } catch {
    return null
  }
}

/** "8 Jan 2026" (UTC). */
export function dateWords(ms: number): string {
  const d = new Date(ms)
  const m = ['Jan', 'Feb', 'Mar', 'Apr', 'May', 'Jun', 'Jul', 'Aug', 'Sep', 'Oct', 'Nov', 'Dec'][d.getUTCMonth()]
  return `${d.getUTCDate()} ${m} ${d.getUTCFullYear()}`
}

const days = (d: number) => {
  const a = Math.abs(d)
  return a < 1 ? 'less than a day' : a < 1.5 ? '1 day' : `${Math.round(a)} days`
}

const plural = (n: number, one: string, many: string) => `${n} ${n === 1 ? one : many}`

/** History by GitHub's own clock only (the repo's age, outside issues and pull requests, older accounts): commit dates are the committer's word. */
const ACTIVITY: Record<Repo['activity'], string> = {
  strong: 'made on GitHub half a year or more before the coin, with older accounts or outside help',
  some: 'some history GitHub dated before the coin',
  thin: 'little history GitHub dated before the coin',
  none: 'no history GitHub dated before the coin',
}

const MINT_WHERE: Record<string, string> = { readme: 'its README', description: 'its description', homepage: 'its homepage', topics: 'its topics', site: 'the project’s site' }

/** The repo's facts, one line each, in plain words. */
export function repoLines(r: Repo): string[] {
  const out: string[] = []
  out.push(
    r.predates_days >= 0
      ? `Made ${dateWords(r.created_at)}, ${days(r.predates_days)} before the coin.`
      : `Made ${dateWords(r.created_at)}, ${days(r.predates_days)} after the coin.`,
  )
  out.push(
    r.commits === 0
      ? 'No commits dated before the coin.'
      : `${r.commits}${r.commits_capped ? '+' : ''} ${r.commits === 1 && !r.commits_capped ? 'commit' : 'commits'} on ${plural(r.commit_days, 'day', 'days')} dated before the coin${r.weeks_active != null ? `; ${plural(r.weeks_active, 'week', 'weeks')} with commits` : ''} (dates their authors set, so they count for little).`,
  )
  if (r.accounts.length > 0)
    out.push(
      `${r.contributors > 0 ? `${plural(r.contributors, 'account', 'accounts')} with verified commits` : 'No verified commits'}; ${r.accounts.map((a) => `${a.login} since ${new Date(a.created_at).getUTCFullYear()}`).join(', ')}.`,
    )
  if (r.outside_issues != null || r.outside_prs != null)
    out.push(`From others before the coin: ${plural(r.outside_issues ?? 0, 'issue', 'issues')}, ${plural(r.outside_prs ?? 0, 'pull request', 'pull requests')}.`)
  out.push(
    r.has_code
      ? r.source_files != null
        ? `${plural(r.source_files, 'source file', 'source files')} among ${plural(r.files, 'file', 'files')}.`
        : 'Source code in its top-level folders.'
      : `No source code: ${plural(r.files, 'file', 'files')} of text, pictures and settings.`,
  )
  if (r.fork_of) out.push(`A fork of ${r.fork_of}.`)
  if (r.copy.includes('all_at_once')) out.push(`Its code arrived all at once: ${plural(r.commits, 'commit', 'commits')} on one day, shortly before the coin.`)
  if (r.copy.includes('new')) out.push('GitHub made the repo less than a week before the coin, too recently for its code to count.')
  if (r.aimed_at_ai) out.push('Its README or file names hold text aimed at AI readers, so its code isn’t counted.')
  if (r.clones_of) out.push(`Its README says to clone ${r.clones_of}.`)
  if (r.names_mint_in.length > 0) out.push(`Names this coin’s mint in ${r.names_mint_in.map((w) => MINT_WHERE[w] ?? w).join(' and ')}.`)
  else out.push(r.names_ticker ? 'Names the coin’s ticker, not its mint (other coins can share a ticker).' : 'Doesn’t name this coin.')
  out.push(`Activity: ${ACTIVITY[r.activity] ?? r.activity}.`)
  out.push(`${plural(r.stars, 'star', 'stars')} (stars count for little).`)
  return out
}

/** A share of the coin's creator fees, in words; null for a share that
 * isn't a GitHub account's. */
export function feeLine(s: FeeShare): string | null {
  const g = s.github
  if (!g) return null
  const who = g.login ? `GitHub account ${g.login}` : `GitHub account #${g.user_id}`
  const claimed = g.claimed_sol > 0 ? `which has claimed ${g.claimed_words} in fees in all, from every coin that pays it` : 'which has never claimed its fees'
  const seen = g.coins_seen > 1 ? ` The brain has seen ${g.coins_seen} coins paying it.` : ''
  return `${s.share_pct}% of its creator fees go to ${who} on pump.fun, ${claimed}.${seen}`
}

/** The model's reading in words (never more than it said). */
export function modelLine(m: ModelReading | null): string | null {
  if (!m) return null
  const said: Record<ModelReading['matches'], string> = {
    yes: 'the code is what the coin claims',
    partly: 'the code is related to what the coin claims',
    no: 'the code is something other than what the coin claims',
    unclear: 'too little to tell',
  }
  const extra = m.template ? '; it looks like a starter template or a copy with nothing added' : ''
  return `A small model read its README and files: ${said[m.matches] ?? 'too little to tell'}${extra} (${m.confidence} confidence).`
}

/** Where on the scale a class sits (0–3). */
export const step = (c: SubstanceClass) => CLASSES.indexOf(c)

/** The evidence as links: GitHub and Solscan pages, and the brain's stored copy. */
export function evidenceLinks(ev: Evidence[]): { label: string; page: string | null; stored: string | null }[] {
  return ev.slice(0, 20).map((e) => ({
    label: typeof e.label === 'string' ? e.label.slice(0, 80) : 'Evidence',
    page: githubLink(e.url) ?? (typeof e.url === 'string' && /^https:\/\/solscan\.io\/account\/[1-9A-HJ-NP-Za-km-z]{32,44}$/.test(e.url) ? e.url : null),
    stored: evidenceLink(e.evidence),
  }))
}

/** The sharing config's Solscan page. */
export const configLink = (f: FeeSharing) => solscanLink('account', f.config)

/** Per-class rows in order, each class once (zeros for a missing one). */
export function classRows(c: Classes): ClassRow[] {
  return CLASSES.map((k) => c.classes.find((r) => r.class === k) ?? { class: k, label: CLASS_LABEL[k], coins: 0, graduated: 0, alive_1h: 0, alive_24h: 0 })
}

/** "2 of 5 alive at 1 hour", or null with none known. */
export function aliveWords(r: ClassRow, at: '1h' | '24h'): string | null {
  const known = at === '1h' ? r.known_1h : r.known_24h
  const alive = at === '1h' ? r.alive_1h : r.alive_24h
  if (!known) return null
  return `${alive} of ${known} alive at ${at === '1h' ? '1 hour' : '24 hours'}`
}

/** Who the facts came from, for the panel's foot. */
export function sourceWords(sources: string[]): string {
  const gh = sources.includes('github')
  const sol = sources.includes('solana')
  if (gh && sol) return 'From GitHub and Solana'
  if (gh) return 'From GitHub'
  if (sol) return 'From Solana'
  return 'From the coin’s own words'
}

/** The words' first sentence without the class's name in front (the panel
 * shows the name and the facts on their own lines). */
export function lead(words: string, label: string | null): string {
  let w = words.trim()
  if (label && w.startsWith(`${label}:`)) w = w.slice(label.length + 1).trim()
  const i = w.indexOf('. ')
  const first = i >= 0 ? w.slice(0, i + 1) : w
  // A repo's or account's name keeps its own case.
  return /^\S*\//.test(first) ? first : first.charAt(0).toUpperCase() + first.slice(1)
}

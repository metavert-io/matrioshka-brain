// Wallet Forensics (`ownership/2`), the pure pieces: the section's routes
// (#/forensics, #/forensics/wallet/<address>, #/forensics/coin/<mint>,
// #/forensics/group/<id>), who
// may open it (for now the section is for MATRIOSHKA holders: GET
// /api/community/forensics/access, read before anything else, and the gate's
// words), reading the brain's answers (GET /api/community/forensics[/wallet/
// <a>[/together/<b>]|/coin/<m>|/scan|/group/<id>], the same documents as
// /api/v1/wallets/…; the coin's map fields, the scanner and the group answer
// are read defensively, so an answer without them still reads), and
// the words the pages put beside them. Every fact and sentence is the brain's (built on the
// server from Solana); this file only shapes them. Behavioural findings
// (coordination) arrive only when the brain shows them; otherwise the answer
// says they are being validated. No React here, so `npm test` runs it.
import { TOKEN } from '../site.ts'
import { plainError } from '../../states.ts'
import { OWNER_TOKEN_KEY } from '../developers/developers.ts'
import { evidenceLink, solscanLink } from '../links.ts'

export const FORMAT = 'ownership/2'

export type Channel = 'ownership' | 'coordination'
export type Strength = 'strong' | 'moderate' | 'weak'

export type ErrorRate = { value: number | null; words: string }
export type Tier = 'signed' | 'paper_trail' | 'behaviour'
export const TIERS: Tier[] = ['signed', 'paper_trail', 'behaviour']

export type Link = {
  a: string
  b: string
  type: string
  channel: Channel
  family: string
  strength: Strength
  method: string
  via: string | null
  coins: string[]
  coinsCount: number
  txs: string[]
  evidence: string[]
  words: string
  about: string
  alternative: string
  claim: string
  errorRate: ErrorRate
  internal: boolean
  /** Shown to holders before its type is validated (the owner setting `community.wallets.holders_see_unvalidated`). */
  unvalidated: boolean
  /** 'signed' (ranked above every other link), 'paper_trail' or 'behaviour'. */
  tier: Tier
  /** The transfers a money-path link follows, in order. */
  path: PathHop[]
}

/**
 * One transfer on a money path. `amount` is in raw units of `mint` (SOL's
 * lamports for SOL); `decimals` and `symbol` where the brain knows them.
 * `tx` is null past what the asker may see (the answer's transaction cap).
 */
export type PathHop = {
  from: string
  to: string
  tx: string | null
  at: number | null
  amount: string
  mint: string | null
  decimals: number | null
  symbol: string | null
}

/** Native SOL as the brain names it, and wrapped SOL. */
export const SOL_MINTS = ['So11111111111111111111111111111111111111111', 'So11111111111111111111111111111111111111112']

export type Group = {
  id: string
  kind: Channel
  strength: Strength
  size: number
  core: string[]
  members: string[]
  coinsCount: number
  families: string[]
  robustness: number
  robustnessWords: string
  capped: boolean
  words: string
  claim: string
  links: Link[]
  earlyBuyingPct: number | null
  membersHere: number | null
  internal: boolean
  unvalidated: boolean
  /** The scanner's extras (null or empty elsewhere): the group's best link tier, the graduates where two or more
   * members bought early, up to five of them (`coins_bought_together`), the members' early SOL in over those, and
   * every member. */
  tier: Tier | null
  coinsTogether: number | null
  coinList: CoinRef[]
  solIn: number | null
  membersInfo: MemberInfo[]
}

export type CoinRef = { mint: string; symbol: string | null }
/** A member as the scanner and the group answer give it (`first_s` and `coins` in the group answer only). */
export type MemberInfo = { wallet: string; role: string; solIn: number | null; firstS: number | null; coins: number | null }

/** `unvalidated`: coordination is shown before it is validated (the owner setting holders_see_unvalidated). */
export type Behaviour = { shown: boolean; public: boolean; unvalidated: boolean; words: string | null }
export type Run = { id: number; builtAt: string; coins: number; wallets: number } | null

export type RoleTag = { role: string; about: string; leftOut: boolean; facts: Record<string, unknown> }
export type Recent = {
  mint: string
  symbol: string | null
  graduatedAt: string
  buys: number
  sells: number
  solIn: number
  solOut: number
  firstBuy: number | null
  /** Slots after graduation of its first sell, when it sold. */
  firstSell: number | null
  created: boolean
}
export type MapEntity = { mint: string; stage: string; entity: string; pct: number; wallets: number }

export type Wallet = {
  wallet: string
  role: string
  roleWords: string
  roles: RoleTag[]
  activity: { days: number; coins: number; buys: number; sells: number; solIn: number; solOut: number; paidByOthers: number; paidForOthers: number; recent: Recent[] }
  ownershipMap: MapEntity[]
  groups: Group[]
  links: Link[]
  behaviour: Behaviour
  internal: boolean
  run: Run
  headline: string
  notes: string[]
  coverage: string
}

export type Window = { kind: string; state: string; swaps: number; from: string | null; to: string | null }

/** One of a coin's early buyers, as its map draws it. */
export type Buyer = {
  wallet: string
  solIn: number
  solOut: number
  buys: number
  sells: number
  /** Seconds from graduation to its first buy (negative: on the curve). */
  firstS: number | null
  role: string
  roles: string[]
  leftOut: boolean
  creator: boolean
  /** Ids of the coin's groups it is in. */
  groups: string[]
}
/** One swap of a shown buyer, `t` seconds after graduation. */
export type Trade = { wallet: string; t: number; side: 'buy' | 'sell'; sol: number }
export type Coin = {
  mint: string
  pool: string | null
  symbol: string | null
  /** `expired`: read once, but older than the tape keeps (its swaps are gone): never zero buyers. */
  coverage: { windows: Window[]; read: boolean; expired: boolean; words: string[] }
  /** `wallets`/`sol` null when nothing read is on the tape (missing or expired). Each role class with whether the
   * filters leave its wallets out of the behaviour tests (`leftOutOf`). */
  earlyBuying: { wallets: number | null; sol: number | null; roles: RoleCount[] }
  ownershipMap: { stage: string; largestEntityPct: number | null; largestEntityWallets: number | null; largestWalletPct: number | null } | null
  groups: { ownership: Group[]; coordination: Group[] }
  behaviour: Behaviour
  internal: boolean
  run: Run
  headline: string
  notes: string[]
  graduatedAt: string | null
  /** Whether the answer carries the map's fields at all (an older brain's doesn't). */
  visual: boolean
  buyers: Buyer[]
  buyersTotal: number
  trades: Trade[]
  tradesCut: boolean
  edges: Link[]
  edgesCut: boolean
}

/** A role class among a coin's early buyers: its wallets, their share of the early SOL, and whether the filters leave
 * them out of the behaviour tests. */
export type RoleCount = { role: string; wallets: number; pct: number; leftOut: boolean }

export type Pair = { a: string; b: string; verdict: string; links: Link[]; groups: Group[]; headline: string; notes: string[] }

export type MethodCard = { method: string; title: string; does: string; checked: string; fails: string; types: string[]; errorRate: string; measuredAt: string | null }
/** One behavioural link type at one strength, as the validation measured it. */
export type ValidationCell = {
  type: string
  strength: Strength
  flagged: number
  /** Enough flagged pairs to be written (and shown as an error rate). */
  enough: boolean
  passed: boolean
  /** The lower end of the 95% interval at the deployed base rate (what the bar reads). */
  precision: number | null
  labelledPrecision: number | null
  recall: number | null
  recallFunding: number | null
  recallCoSigned: number | null
}
/** The latest validation pass (docs/forensics-validation.md). */
export type Validation = {
  id: number
  state: string
  measuredAt: string
  headline: string
  notes: string[]
  reasons: string[]
  days: number | null
  graduates: { all: number; earlier: number; later: number }
  paperTrailPairs: number | null
  labelFrequency: string
  cells: ValidationCell[]
  passed: string[]
  independence: { families: string; verdict: string }[]
  twoFamilies: { flagged: number; labelledPrecision: number | null }
  model: { name: string | null; passed: boolean; auc: number | null; aucLow: number | null; calibrationError: number | null; reasons: string[] }
  failures: { cell: string; stratum: number; coins: number; support: number | null }[]
  missed: { route: string; stratum: number; coins: number }[]
  links: { json: string; markdown: string }
}
/** A link type: its rate measured at each strength it can take (`strengths`). */
export type TypeRow = { type: string; channel: Channel; family: string; about: string; strength: string; alternative: string; strengths: Strength[]; errorRate: Partial<Record<Strength, ErrorRate>> }
export type Methods = {
  methods: MethodCard[]
  types: TypeRow[]
  validated: boolean
  behaviour: Behaviour & { bar: string }
  summary: {
    run: Run
    coins: number
    missingWindows: number
    wallets: number
    roles: { role: string; wallets: number; leftOut: boolean }[]
    ownershipGroups: number
    coordinationGroups: number | null
    collapseAlarm: boolean
  } | null
  validation: Validation | null
  headline: string
  notes: string[]
}

export type Got<T> = { kind: 'ok'; v: T } | { kind: 'none'; words: string } | { kind: 'error'; words: string; code: string | null }

type Obj = Record<string, unknown>
const isObj = (v: unknown): v is Obj => !!v && typeof v === 'object' && !Array.isArray(v)
const num = (v: unknown): number | null => (typeof v === 'number' && Number.isFinite(v) ? v : null)
const n0 = (v: unknown) => num(v) ?? 0
const str = (v: unknown, max = 600): string => (typeof v === 'string' ? (v.length > max ? `${v.slice(0, max - 1)}…` : v) : '')
const arr = (v: unknown): unknown[] => (Array.isArray(v) ? v : [])
const strs = (v: unknown, max = 200): string[] => arr(v).filter((x): x is string => typeof x === 'string').slice(0, max)

export const isAddress = (v: unknown): v is string => typeof v === 'string' && /^[1-9A-HJ-NP-Za-km-z]{32,44}$/.test(v)

/** "8ESb…vwrr". */
export const short = (a: string) => (a.length <= 12 ? a : `${a.slice(0, 4)}…${a.slice(-4)}`)

// ---- routes ----

/** A coin's views: its early buyers joined by money or by how they trade, and its whole life. */
export type CoinView = 'money' | 'together' | 'life'
export type Page =
  | { page: 'home' }
  | { page: 'wallet'; address: string; view: 'money' | 'together' | null }
  | { page: 'coin'; mint: string; view: CoinView | null; past: boolean }
  | { page: 'group'; id: string; view: 'money' | 'together' | null }
  | { page: 'tools'; pair: [string, string] | null; scan: string }

const VIEW_PART: Record<CoinView, string> = { money: 'money', together: 'together', life: 'life' }
const viewOf = (part: string | undefined): 'money' | 'together' | null => (part === 'money' || part === 'together' ? part : null)

/** The section's page from the hash's parts after `forensics`. */
export function pageOf(parts: string[]): Page {
  const [kind, id, third, fourth] = parts
  if (kind === 'wallet' && isAddress(id)) return { page: 'wallet', address: id, view: viewOf(third) }
  if (kind === 'coin' && isAddress(id)) return { page: 'coin', mint: id, view: third === 'life' ? 'life' : viewOf(third), past: third === 'life' && fourth === 'history' }
  if (kind === 'group' && isGroupId(id)) return { page: 'group', id, view: viewOf(third) }
  if (kind === 'tools') return { page: 'tools', pair: id === 'pair' && isAddress(third) && isAddress(fourth) && third !== fourth ? [third, fourth] : null, scan: id === 'groups' ? (third ?? '') : '' }
  return { page: 'home' }
}

// Every report, wallet, group, view and search has a link of its own, to keep or send.
const tail = (view: CoinView | null | undefined, past = false) => (view ? `/${VIEW_PART[view]}${view === 'life' && past ? '/history' : ''}` : '')
export const walletHref = (a: string, view?: 'money' | 'together' | null) => `#/forensics/wallet/${a}${tail(view)}`
export const coinHref = (m: string, view?: CoinView | null, past = false) => `#/forensics/coin/${m}${tail(view, past)}`
export const groupHref = (id: string, view?: 'money' | 'together' | null) => `#/forensics/group/${id}${tail(view)}`
export const pairHref = (a: string, b: string) => `#/forensics/tools/pair/${a}/${b}`
/** Changes the address to another view of the same page: no step in the browser's history, no jump to the top. */
export const settle = (href: string) => {
  if (location.hash === href) return
  history.replaceState({ stay: true }, '', href)
  window.dispatchEvent(new HashChangeEvent('hashchange'))
}

export const TOOLS_HREF = '#/forensics/tools'

export const API = '/api/community/forensics'
export const walletPath = (a: string) => `${API}/wallet/${encodeURIComponent(a)}`
export const coinPath = (m: string) => `${API}/coin/${encodeURIComponent(m)}`
export const pairPath = (a: string, b: string) => `${API}/wallet/${encodeURIComponent(a)}/together/${encodeURIComponent(b)}`
export const groupPath = (id: string) => `${API}/group/${encodeURIComponent(id)}`

// ---- the coordination scanner ----

export type ScanChannel = 'all' | Channel
export type ScanSort = 'strength' | 'size' | 'coins' | 'recent'
export type ScanFilters = { channel: ScanChannel; tier: Tier | null; family: string | null; minSize: number; sort: ScanSort; limit: number; offset: number }

/** The scanner's defaults (the brain's own: every channel, groups of two or more, strongest first); a page is six
 * cards, so its first page is the landing's gallery. */
export const SCAN_DEFAULTS: ScanFilters = { channel: 'all', tier: null, family: null, minSize: 2, sort: 'strength', limit: 6, offset: 0 }
export const SCAN_SORTS: ScanSort[] = ['strength', 'size', 'coins', 'recent']
/** The evidence families the brain's scanner takes (its link types' families); anything else is never asked (the
 * brain refuses it with a 400). */
export const FAMILIES = ['funding', 'transfer', 'co_signed', 'alt_authority', 'consolidated', 'deposit', 'timing', 'settings', 'holdings', 'overlap', 'playbook', 'price', 'lifecycle', 'rhythm']

/** The scanner's request: only what differs from the brain's defaults, in a fixed order, so the same filters
 * always ask the same URL (and a family or tier never carries anything but its own word). */
export function scanPath(f: ScanFilters): string {
  const q: string[] = []
  if (f.channel !== 'all') q.push(`channel=${f.channel}`)
  if (f.tier && TIERS.includes(f.tier)) q.push(`tier=${f.tier}`)
  if (f.family && FAMILIES.includes(f.family)) q.push(`family=${f.family}`)
  const min = Math.max(2, Math.min(50, Math.floor(f.minSize) || 2))
  if (min !== 2) q.push(`min_size=${min}`)
  if (f.sort !== 'strength' && SCAN_SORTS.includes(f.sort)) q.push(`sort=${f.sort}`)
  q.push(`limit=${Math.max(1, Math.min(100, Math.floor(f.limit) || 24))}`)
  if (f.offset > 0) q.push(`offset=${Math.floor(f.offset)}`)
  return `${API}/scan?${q.join('&')}`
}

/** The scanner's filters as a link's last part (`#/forensics/tools/groups/channel=coordination&tier=signed`), and back. */
export function scanHref(f: ScanFilters): string {
  const q = scanPath({ ...f, limit: SCAN_DEFAULTS.limit }).split('?')[1].split('&').filter((x) => !x.startsWith('limit='))
  return q.length ? `#/forensics/tools/groups/${q.join('&')}` : TOOLS_HREF
}
export function scanFrom(part: string): ScanFilters {
  const q = new URLSearchParams(part)
  const one = <T extends string>(k: string, of: readonly T[]) => of.find((x) => x === q.get(k)) ?? null
  const int = (k: string, d: number, max: number) => {
    const n = Number(q.get(k) ?? d)
    return Number.isInteger(n) && n >= d && n <= max ? n : d
  }
  return {
    ...SCAN_DEFAULTS,
    channel: one('channel', ['ownership', 'coordination'] as const) ?? 'all',
    tier: one('tier', TIERS),
    family: one('family', FAMILIES),
    minSize: int('min_size', 2, 50),
    sort: one('sort', SCAN_SORTS) ?? 'strength',
    offset: int('offset', 0, 100_000),
  }
}

export type Scan = {
  total: number
  items: Group[]
  families: { family: string; groups: number }[]
  behaviour: Behaviour
  internal: boolean
  run: Run
  headline: string
  notes: string[]
}

export function scanOf(v: unknown): Scan | null {
  if (!isObj(v) || v.format !== FORMAT || v.kind !== 'scan') return null
  const items = arr(v.items).map(groupOf).filter((g): g is Group => g !== null)
  const w = words(v.words)
  return {
    total: Math.max(items.length, n0(v.total)),
    items,
    families: arr(v.families)
      .filter(isObj)
      .filter((f) => typeof f.family === 'string' && FAMILIES.includes(f.family))
      .map((f) => ({ family: f.family as string, groups: n0(f.groups) })),
    behaviour: behaviourOf(v.behaviour),
    internal: v.internal === true,
    run: runOf(v.run),
    headline: w.headline,
    notes: w.notes,
  }
}

/** The scanner's family chips: the brain's counts (under every filter but the family, the most groups first), and
 * the family picked even when the other filters leave it no group (last, with 0), so an active filter is never
 * hidden. */
export function familyChips(families: Scan['families'], picked: string | null): Scan['families'] {
  if (!picked || families.some((x) => x.family === picked)) return families
  return [...families, { family: picked, groups: 0 }]
}

// ---- a group's page ----

/** A coin two or more of a group's members bought early, with each member's first buy. */
export type GroupCoin = { mint: string; symbol: string | null; graduatedAt: string; members: { wallet: string; firstS: number | null; solIn: number; sells: number }[] }
export type GroupAnswer = { group: Group; membersInfo: MemberInfo[]; coins: GroupCoin[]; behaviour: Behaviour; internal: boolean; run: Run; headline: string; notes: string[]; coverage: string }

export function groupAnswerOf(v: unknown): GroupAnswer | null {
  if (!isObj(v) || v.format !== FORMAT || v.kind !== 'group') return null
  const group = groupOf(v.group)
  if (!group) return null
  const w = words(v.words)
  const info = membersOf(v.members_info)
  return {
    group,
    membersInfo: info.length ? info : group.membersInfo,
    coins: arr(v.coins)
      .filter(isObj)
      .filter((c) => isAddress(c.mint))
      .slice(0, 20)
      .map((c) => ({
        mint: c.mint as string,
        symbol: typeof c.symbol === 'string' && c.symbol.trim() ? str(c.symbol.trim(), 16) : null,
        graduatedAt: str(c.graduated_at, 40),
        members: arr(c.members)
          .filter(isObj)
          .filter((m) => isAddress(m.wallet))
          .slice(0, 100)
          .map((m) => ({ wallet: m.wallet as string, firstS: num(m.first_s), solIn: Math.max(0, n0(m.sol_in)), sells: n0(m.sells) })),
      })),
    behaviour: behaviourOf(v.behaviour),
    internal: v.internal === true || group.internal,
    run: runOf(v.run),
    headline: w.headline,
    notes: w.notes,
    coverage: isObj(v.coverage) ? str(v.coverage.words, 600) : '',
  }
}

// ---- reading answers ----

function strength(v: unknown): Strength {
  return v === 'strong' || v === 'moderate' ? v : 'weak'
}

function channel(v: unknown): Channel {
  return v === 'coordination' ? 'coordination' : 'ownership'
}

function errorRate(v: unknown): ErrorRate {
  const o = isObj(v) ? v : {}
  return { value: num(o.value), words: str(o.words) || 'not yet measured' }
}

export function linkOf(v: unknown): Link | null {
  if (!isObj(v) || !isAddress(v.a) || !isAddress(v.b) || typeof v.type !== 'string') return null
  return {
    a: v.a,
    b: v.b,
    type: str(v.type, 40),
    channel: channel(v.channel),
    family: str(v.family, 40),
    strength: strength(v.strength),
    method: str(v.method, 40),
    via: isAddress(v.via) ? v.via : null,
    coins: strs(v.coins).filter(isAddress),
    coinsCount: n0(v.coins_count),
    txs: strs(v.txs, 50),
    evidence: strs(v.evidence, 50),
    words: str(v.words),
    about: str(v.about),
    alternative: str(v.alternative),
    claim: str(v.claim, 80),
    errorRate: errorRate(v.error_rate),
    internal: v.internal === true,
    unvalidated: v.unvalidated === true,
    // An answer from before tiers: a behavioural link is the behaviour tier.
    tier: v.tier === 'signed' || v.tier === 'behaviour' || v.tier === 'paper_trail' ? v.tier : v.channel === 'coordination' ? 'behaviour' : 'paper_trail',
    path: arr(v.path)
      .filter(isObj)
      .filter((h) => isAddress(h.from) && isAddress(h.to) && (typeof h.tx === 'string' || h.tx === null))
      .slice(0, 12)
      .map((h) => ({
        from: h.from as string,
        to: h.to as string,
        tx: typeof h.tx === 'string' ? str(h.tx, 100) : null,
        at: num(h.at),
        amount: str(h.amount, 30),
        mint: isAddress(h.mint) ? h.mint : null,
        decimals: Number.isInteger(h.decimals) && (h.decimals as number) >= 0 && (h.decimals as number) <= 18 ? (h.decimals as number) : null,
        symbol: typeof h.symbol === 'string' && h.symbol.trim() ? str(h.symbol.trim(), 16) : null,
      })),
  }
}

/**
 * A money-path hop in words: "A → B, 3.818 SOL" for SOL, "A → B, 3,500,000
 * PUMP" for a coin in its own units, and only "A → B" when the unit isn't
 * known (never a coin's raw amount read as SOL).
 */
export function hopWords(h: PathHop): string {
  const amount = hopAmount(h)
  return `${short(h.from)} → ${short(h.to)}${amount ? `, ${amount}` : ''}`
}

/** A hop's amount with its unit ("3.818 SOL", "3,500,000 PUMP"), or null when the unit isn't known. */
export function hopAmount(h: PathHop): string | null {
  const raw = /^\d{1,30}$/.test(h.amount) ? Number(h.amount) : NaN
  if (!Number.isFinite(raw) || raw <= 0 || !h.mint) return null
  if (SOL_MINTS.includes(h.mint)) return `${sol(raw / 1e9)} SOL`
  if (h.decimals == null) return null
  const x = raw / 10 ** h.decimals
  return `${x.toLocaleString('en-US', { maximumFractionDigits: x >= 100 ? 0 : 3 })} ${h.symbol ?? 'of the coin'}`
}

export function groupOf(v: unknown): Group | null {
  if (!isObj(v) || typeof v.id !== 'string') return null
  return {
    id: str(v.id, 32),
    kind: channel(v.kind),
    strength: strength(v.strength),
    size: n0(v.size),
    core: strs(v.core).filter(isAddress),
    members: strs(v.members).filter(isAddress),
    coinsCount: n0(v.coins_count),
    families: strs(v.families, 10),
    robustness: n0(v.robustness),
    robustnessWords: str(v.robustness_words),
    capped: v.capped === true,
    words: str(v.words),
    claim: str(v.claim, 80),
    links: arr(v.links).map(linkOf).filter((l): l is Link => l !== null),
    earlyBuyingPct: num(v.early_buying_pct),
    membersHere: num(v.members_here),
    internal: v.internal === true,
    unvalidated: v.unvalidated === true,
    tier: TIERS.includes(v.tier as Tier) ? (v.tier as Tier) : null,
    coinsTogether: num(v.coins_together),
    coinList: coinRefs(v.coins_bought_together),
    solIn: num(v.sol_in),
    membersInfo: membersOf(v.members_info),
  }
}

/** The coins two or more members bought early together, as a scan item names them (`coins_bought_together`:
 * `{mint, symbol}`, up to five). A group's `coins`, the scan item's too, is its evidence (bare mints, counted by
 * `coins_count`): never read as coins together. */
function coinRefs(v: unknown): CoinRef[] {
  return arr(v)
    .filter(isObj)
    .filter((c) => isAddress(c.mint))
    .map((c) => ({ mint: c.mint as string, symbol: typeof c.symbol === 'string' && c.symbol.trim() ? str(c.symbol.trim(), 16) : null }))
    .slice(0, 20)
}

function membersOf(v: unknown): MemberInfo[] {
  return arr(v)
    .filter(isObj)
    .filter((m) => isAddress(m.wallet))
    .slice(0, 200)
    .map((m) => ({ wallet: m.wallet as string, role: str(m.role, 40), solIn: num(m.sol_in), firstS: num(m.first_s), coins: num(m.coins) }))
}

/** A group's id as the brain takes it (letters, digits, `_` and `-`, at most 64): only such an id becomes a link. */
export const isGroupId = (v: unknown): v is string => typeof v === 'string' && /^[0-9A-Za-z_-]{1,64}$/.test(v)

function behaviourOf(v: unknown): Behaviour {
  const o = isObj(v) ? v : {}
  return { shown: o.shown === true, public: o.public === true, unvalidated: o.unvalidated === true, words: typeof o.words === 'string' ? str(o.words, 800) : null }
}

function runOf(v: unknown): Run {
  if (!isObj(v) || num(v.id) == null) return null
  return { id: n0(v.id), builtAt: str(v.built_at, 40), coins: n0(v.coins), wallets: n0(v.wallets) }
}

function words(v: unknown): { headline: string; notes: string[] } {
  const o = isObj(v) ? v : {}
  return { headline: str(o.headline, 800), notes: strs(o.notes, 10).map((s) => str(s, 800)) }
}

export function walletOf(v: unknown): Wallet | null {
  if (!isObj(v) || v.format !== FORMAT || v.kind !== 'wallet' || !isAddress(v.wallet)) return null
  const a = isObj(v.activity) ? v.activity : {}
  const w = words(v.words)
  return {
    wallet: v.wallet,
    role: str(v.role, 40),
    roleWords: str(v.role_words, 200),
    roles: arr(v.roles)
      .filter(isObj)
      .map((r) => ({ role: str(r.role, 40), about: str(r.about, 200), leftOut: r.left_out_of_behaviour === true, facts: isObj(r.facts) ? r.facts : {} })),
    activity: {
      days: n0(a.days),
      coins: n0(a.coins),
      buys: n0(a.buys),
      sells: n0(a.sells),
      solIn: n0(a.sol_in),
      solOut: n0(a.sol_out),
      paidByOthers: n0(a.paid_by_others),
      paidForOthers: n0(a.paid_for_others),
      recent: arr(a.recent)
        .filter(isObj)
        .filter((c) => isAddress(c.mint))
        .map((c) => ({
          mint: c.mint as string,
          symbol: typeof c.symbol === 'string' ? str(c.symbol, 16) : null,
          graduatedAt: str(c.graduated_at, 40),
          buys: n0(c.buys),
          sells: n0(c.sells),
          solIn: n0(c.sol_in),
          solOut: n0(c.sol_out),
          firstBuy: num(c.first_buy_offset_slots),
          firstSell: num(c.first_sell_offset_slots),
          created: c.created === true,
        })),
    },
    ownershipMap: arr(v.ownership_map)
      .filter(isObj)
      .filter((e) => isAddress(e.mint))
      .map((e) => ({ mint: e.mint as string, stage: str(e.stage, 20), entity: str(e.entity, 10), pct: n0(e.entity_pct), wallets: n0(e.entity_wallets) })),
    groups: arr(v.groups).map(groupOf).filter((g): g is Group => g !== null),
    links: arr(v.links).map(linkOf).filter((l): l is Link => l !== null),
    behaviour: behaviourOf(v.behaviour),
    internal: v.internal === true,
    run: runOf(v.run),
    headline: w.headline,
    notes: w.notes,
    coverage: isObj(v.coverage) ? str(v.coverage.words, 600) : '',
  }
}

export function coinOf(v: unknown): Coin | null {
  if (!isObj(v) || v.format !== FORMAT || v.kind !== 'coin' || !isAddress(v.mint)) return null
  const cov = isObj(v.coverage) ? v.coverage : {}
  const eb = isObj(v.early_buying) ? v.early_buying : {}
  const om = isObj(v.ownership_map) ? v.ownership_map : null
  const gs = isObj(v.groups) ? v.groups : {}
  const w = words(v.words)
  return {
    mint: v.mint,
    pool: isAddress(v.pool) ? v.pool : null,
    symbol: typeof v.symbol === 'string' ? str(v.symbol, 16) : null,
    coverage: {
      windows: arr(cov.windows)
        .filter(isObj)
        .map((x) => ({ kind: str(x.kind, 20), state: str(x.state, 20), swaps: n0(x.swaps), from: typeof x.from === 'string' ? str(x.from, 40) : null, to: typeof x.to === 'string' ? str(x.to, 40) : null })),
      read: cov.read === true,
      expired: cov.expired === true,
      words: strs(cov.words, 4).map((s) => str(s, 200)),
    },
    earlyBuying: {
      wallets: num(eb.wallets),
      sol: num(eb.sol),
      roles: arr(eb.roles)
        .filter(isObj)
        .map((r) => {
          const role = str(r.role, 40)
          return { role, wallets: n0(r.wallets), pct: n0(r.early_buying_pct), leftOut: leftOutOf(role, r.left_out_of_behaviour) }
        }),
    },
    ownershipMap: om
      ? { stage: str(om.stage, 20), largestEntityPct: num(om.largest_entity_pct), largestEntityWallets: num(om.largest_entity_wallets), largestWalletPct: num(om.largest_wallet_pct) }
      : null,
    groups: {
      ownership: arr(gs.ownership).map(groupOf).filter((g): g is Group => g !== null),
      coordination: arr(gs.coordination).map(groupOf).filter((g): g is Group => g !== null),
    },
    behaviour: behaviourOf(v.behaviour),
    internal: v.internal === true,
    run: runOf(v.run),
    headline: w.headline,
    notes: w.notes,
    graduatedAt: typeof v.graduated_at === 'string' ? str(v.graduated_at, 40) : null,
    visual: Array.isArray(v.buyers),
    ...visualOf(v),
  }
}

/** Buyers shown on a coin's map at most (the brain's BUYERS_SHOWN), its trades and its links (TRADES_SHOWN,
 * EDGES_SHOWN): more than the brain sends is never drawn. */
export const MAX_BUYERS = 200
export const MAX_TRADES = 3000
export const MAX_EDGES = 800

/** The coin's map fields (`buyers`, `trades`, `edges`), each checked: a trade or a link whose wallet isn't one of
 * the buyers is left out, so the map only joins wallets it draws. */
function visualOf(v: Obj): Pick<Coin, 'buyers' | 'buyersTotal' | 'trades' | 'tradesCut' | 'edges' | 'edgesCut'> {
  const seen = new Set<string>()
  const buyers: Buyer[] = []
  for (const b of arr(v.buyers).filter(isObj)) {
    if (!isAddress(b.wallet) || seen.has(b.wallet) || buyers.length >= MAX_BUYERS) continue
    seen.add(b.wallet)
    buyers.push({
      wallet: b.wallet,
      solIn: Math.max(0, n0(b.sol_in)),
      solOut: Math.max(0, n0(b.sol_out)),
      buys: n0(b.buys),
      sells: n0(b.sells),
      firstS: num(b.first_s),
      role: str(b.role, 40),
      roles: strs(b.roles, 12).map((r) => str(r, 40)),
      leftOut: b.left_out === true,
      creator: b.creator === true,
      groups: strs(b.groups, 20).filter(isGroupId),
    })
  }
  const trades: Trade[] = arr(v.trades)
    .filter(isObj)
    .filter((t) => isAddress(t.wallet) && seen.has(t.wallet) && num(t.t) != null && (t.side === 'buy' || t.side === 'sell'))
    .slice(0, MAX_TRADES)
    .map((t) => ({ wallet: t.wallet as string, t: num(t.t)!, side: t.side as 'buy' | 'sell', sol: Math.max(0, n0(t.sol)) }))
  const edges = arr(v.edges)
    .map(linkOf)
    .filter((l): l is Link => l !== null && l.a !== l.b && seen.has(l.a) && seen.has(l.b))
    .slice(0, MAX_EDGES)
  return {
    buyers,
    buyersTotal: Math.max(buyers.length, n0(v.buyers_total)),
    trades,
    tradesCut: v.trades_cut === true,
    edges,
    edgesCut: v.edges_cut === true,
  }
}

export function pairOf(v: unknown): Pair | null {
  if (!isObj(v) || v.format !== FORMAT || v.kind !== 'pair' || !isAddress(v.a) || !isAddress(v.b)) return null
  const w = words(v.words)
  return {
    a: v.a,
    b: v.b,
    verdict: str(v.verdict, 40),
    links: arr(v.links).map(linkOf).filter((l): l is Link => l !== null),
    groups: arr(v.groups).map(groupOf).filter((g): g is Group => g !== null),
    headline: w.headline,
    notes: w.notes,
  }
}

export function methodsOf(v: unknown): Methods | null {
  if (!isObj(v) || v.format !== FORMAT || v.kind !== 'methods') return null
  const s = isObj(v.summary) ? v.summary : null
  const b = isObj(v.behaviour) ? v.behaviour : {}
  const w = words(v.words)
  const STRENGTHS: Strength[] = ['strong', 'moderate', 'weak']
  const strengthsOf = (x: unknown): Strength[] => STRENGTHS.filter((k) => arr(x).includes(k))
  const rates = (x: unknown, can: Strength[]): Partial<Record<Strength, ErrorRate>> => {
    const o = isObj(x) ? x : {}
    return Object.fromEntries(can.map((k) => [k, errorRate(o[k])]))
  }
  return {
    methods: arr(v.methods)
      .filter(isObj)
      .map((m) => ({ method: str(m.method, 40), title: str(m.title, 80), does: str(m.does, 800), checked: str(m.checked, 600), fails: str(m.fails, 600), types: strs(m.types, 20), errorRate: str(m.error_rate, 80), measuredAt: typeof m.measured_at === 'string' ? str(m.measured_at, 40) : null })),
    types: arr(v.types)
      .filter(isObj)
      .map((t) => {
        const can = strengthsOf(t.strengths)
        return { type: str(t.type, 40), channel: channel(t.channel), family: str(t.family, 40), about: str(t.about, 300), strength: str(t.strength, 400), alternative: str(t.alternative, 300), strengths: can, errorRate: rates(t.error_rate, can) }
      }),
    validated: v.validated === true,
    behaviour: { ...behaviourOf(v.behaviour), bar: str(b.bar, 600) },
    summary: s
      ? {
          run: runOf(s.run),
          coins: n0(s.coins),
          missingWindows: n0(s.missing_windows),
          wallets: n0(s.wallets),
          roles: Object.entries(isObj(s.classes) ? s.classes : {})
            .map(([role, n]) => ({ role, wallets: n0(n), leftOut: leftOutOf(role) }))
            .sort((x, y) => y.wallets - x.wallets || x.role.localeCompare(y.role)),
          ownershipGroups: n0(s.ownership_groups),
          coordinationGroups: num(s.coordination_groups),
          collapseAlarm: s.collapse_alarm === true,
        }
      : null,
    validation: validationOf(v.validation),
    headline: w.headline,
    notes: w.notes,
  }
}

const STRENGTH_SET: Strength[] = ['strong', 'moderate', 'weak']
const safePath = (v: unknown, fallback: string) => {
  const p = str(v, 200)
  return p.startsWith('/api/') ? p : fallback
}

/** The latest validation pass from the methods answer (`validation`). */
export function validationOf(v: unknown): Validation | null {
  if (!isObj(v) || typeof v.state !== 'string') return null
  const d = isObj(v.data) ? v.data : {}
  const g = isObj(d.graduates) ? d.graduates : {}
  const pt = isObj(d.paper_trail_pairs) && isObj(d.paper_trail_pairs.later_half_traders) ? d.paper_trail_pairs.later_half_traders : {}
  const m = isObj(v.model) ? v.model : {}
  const auc = isObj(m.auc) ? m.auc : {}
  const tf = isObj(v.two_families) ? v.two_families : {}
  const f = isObj(v.failures) ? v.failures : {}
  const flagged = isObj(f.flagged_without_paper_trail) ? f.flagged_without_paper_trail : {}
  const links = isObj(v.links) ? v.links : {}
  return {
    id: n0(v.id),
    state: str(v.state, 20),
    measuredAt: str(v.measured_at, 40),
    headline: str(v.headline, 600),
    notes: strs(v.notes, 10).map((x) => str(x, 600)),
    reasons: strs(v.reasons, 10).map((x) => str(x, 300)),
    days: num(d.days),
    graduates: { all: n0(g.all), earlier: n0(g.earlier_half), later: n0(g.later_half) },
    paperTrailPairs: num(pt.any),
    labelFrequency: str(v.label_frequency, 600),
    cells: arr(v.cells)
      .filter(isObj)
      .filter((c) => STRENGTH_SET.includes(c.strength as Strength))
      .map((c) => ({
        type: str(c.type, 40),
        strength: c.strength as Strength,
        flagged: n0(c.flagged),
        enough: c.enough === true,
        passed: c.passed === true,
        precision: num(c.precision),
        labelledPrecision: num(c.labelled_precision),
        recall: num(c.recall),
        recallFunding: num(c.recall_funding_route),
        recallCoSigned: num(c.recall_co_signed),
      })),
    passed: strs(v.passed, 40),
    independence: arr(v.independence)
      .filter(isObj)
      .map((x) => ({ families: str(x.families, 40), verdict: str(x.verdict, 20) })),
    twoFamilies: { flagged: n0(tf.flagged), labelledPrecision: num(tf.labelled_precision) },
    model: {
      name: typeof m.name === 'string' ? str(m.name, 80) : null,
      passed: m.passed === true,
      auc: num(auc.value),
      aucLow: num(auc.low),
      calibrationError: num(m.calibration_error),
      reasons: strs(m.reasons, 10).map((x) => str(x, 300)),
    },
    failures: Object.entries(flagged)
      .flatMap(([cell, xs]) =>
        arr(xs)
          .filter(isObj)
          .map((x) => ({ cell: str(cell, 60), stratum: n0(x.stratum), coins: n0(x.coins_both_entered), support: num(x.support) })),
      )
      .slice(0, 20),
    missed: arr(f.missed)
      .filter(isObj)
      .map((x) => ({ route: str(x.route, 20), stratum: n0(x.stratum), coins: n0(x.coins_both_entered) }))
      .slice(0, 10),
    links: { json: safePath(links.json, '/api/community/forensics/validation'), markdown: safePath(links.markdown, '/api/community/forensics/validation.md') },
  }
}

/** How many examples "What it got wrong" lists: flagged pairs with no paper
 * trail and paper-trail pairs behaviour missed (either may be empty). */
export const wrongCount = (v: Validation) => v.failures.length + v.missed.length

/** A share as a percentage with one decimal ("–" when missing). */
export const pctWords = (x: number | null) => (x == null ? '–' : `${(x * 100).toFixed(1)}%`)

/** Words for the families' verdict. */
export function verdictWords(v: string): string {
  if (v === 'independent') return 'close to independent'
  if (v === 'dependent') return 'not independent: they count as one kind of evidence'
  return 'not enough pairs to check yet'
}

// ---- who may open it, for now ----

export const ACCESS = `${API}/access`

/** Whether this visitor may open the section (`GET /api/community/forensics/access`): no forensics data. */
export type Access = {
  open: boolean
  signedIn: boolean
  wallet: string | null
  /** MATRIOSHKA (whole tokens) a wallet must hold plus stake, for now. */
  minHold: number | null
  /** The signed-in wallet's held plus staked, when it is below the minimum. */
  have: number | null
  /** `signed_out`, `not_holder`, `chain` (its MATRIOSHKA couldn't be read), or null when open. */
  code: string | null
  words: string | null
  mint: string | null
}

export function accessOf(v: unknown): Access | null {
  if (!isObj(v) || typeof v.open !== 'boolean') return null
  const t = isObj(v.token) ? v.token : {}
  return {
    open: v.open,
    signedIn: v.signed_in === true,
    wallet: isAddress(v.wallet) ? v.wallet : null,
    minHold: num(v.min_hold),
    have: num(v.have),
    code: typeof v.code === 'string' ? v.code : null,
    words: typeof v.words === 'string' ? str(v.words, 300) : null,
    mint: isAddress(t.mint) ? t.mint : null,
  }
}

const tokens = (n: number) => Math.round(n).toLocaleString('en-US')

/** What the section needs, in words, from the brain's minimum (never a number of our own). */
export const minimumWords = (min: number | null | undefined) => (min != null && min > 0 ? `at least ${tokens(min)} ${TOKEN}` : 'the minimum holding the site sets')

/** The gate a visitor who may not open the section sees: warm and plain, never an error. */
export type GateWords = {
  title: string
  /** What it takes, for now. */
  thanks: string
  /** The signed-in wallet's own MATRIOSHKA, when it was read. */
  yours: string | null
  /** What the section offers, in two lines. */
  offers: string
  /** Sign in (signed out), or get and stake MATRIOSHKA (signed in), or try again (the chain wasn't read). */
  action: 'sign_in' | 'get_token' | 'retry'
  /** pump.fun's page for MATRIOSHKA. */
  tokenUrl: string | null
}

export const GATE_OFFERS =
  'Wallet Forensics shows which wallets are joined by a paper trail and which only move together in every graduate’s first minutes of trading, with the evidence, the error rate and what else could explain each link.'

export function gateWords(a: Access): GateWords {
  const min = minimumWords(a.minHold)
  const action = !a.signedIn ? 'sign_in' : a.code === 'chain' ? 'retry' : 'get_token'
  const yours =
    a.signedIn && a.have != null
      ? `Your wallet${a.wallet ? ` ${short(a.wallet)}` : ''} has ${tokens(a.have)} ${TOKEN} held or staked.`
      : a.signedIn && a.code === 'chain'
        ? `The brain couldn’t read your wallet’s ${TOKEN} from Solana just now; try again in a moment.`
        : null
  return {
    title: `Wallet Forensics is currently for ${TOKEN} holders`,
    thanks: `Thanks for your interest! For now, this section is open to wallets holding or staking ${min}.`,
    yours,
    offers: GATE_OFFERS,
    action,
    tokenUrl: a.mint ? `https://pump.fun/coin/${a.mint}` : null,
  }
}

/** The tab's owner token, as the Live and Agenda views keep it, if any. */
export function ownerToken(): string | null {
  try {
    return typeof sessionStorage === 'undefined' ? null : sessionStorage.getItem(OWNER_TOKEN_KEY) || null
  } catch {
    return null
  }
}

/** Fetches one of the section's answers and reads it: with the wallet's
 * session (the cookie), and the owner token when the tab has one (the brain
 * opens the section to it, and marks what visitors wouldn't see). */
export async function getAnswer<T>(path: string, read: (v: unknown) => T | null, f: typeof fetch = fetch, token: string | null = ownerToken()): Promise<Got<T>> {
  let r: Response
  try {
    r = await f(path, { cache: 'no-store', credentials: 'same-origin', headers: token ? { authorization: `Bearer ${token}` } : undefined })
  } catch {
    return { kind: 'error', words: 'The brain couldn’t be reached. Try again in a minute.', code: null }
  }
  const body = (await r.json().catch(() => null)) as unknown
  if (r.ok) {
    const v = read(body)
    return v ? { kind: 'ok', v } : { kind: 'error', words: 'The brain’s answer didn’t read.', code: null }
  }
  const words = isObj(body) && typeof body.error === 'string' ? str(body.error, 300) : plainError(`HTTP ${r.status}`)
  const code = isObj(body) && typeof body.code === 'string' ? body.code : null
  if (r.status === 404) return { kind: 'none', words }
  return { kind: 'error', words, code }
}

// ---- words ----

const ROLE_LABELS: Record<string, string> = {
  sniper: 'Sniper',
  every_launch: 'Buys most launches',
  sandwich: 'Sandwich pattern',
  arbitrage: 'Arbitrage',
  copy_trader: 'Copy-trading pattern',
  template: 'Trading-app settings',
  service: 'Acts for many people',
  creator: 'Creator',
  pays_for_others: 'Pays others’ fees',
  flipper: 'Flipper',
  holder: 'Holder',
  seller: 'Seller',
  not_seen: 'Not seen',
}

export const roleLabel = (r: string) => ROLE_LABELS[r] ?? r.replace(/_/g, ' ')

const TYPE_LABELS: Record<string, string> = {
  funded: 'Sent its first SOL',
  shared_funder: 'Same first funder',
  sent: 'Sent SOL or the coin',
  rent_to: 'Sent its rent',
  shared_destination: 'Paid the same receiver',
  shared_sender: 'Got the coin from the same wallet',
  paid_for: 'Paid the other’s fee',
  same_tx: 'One transaction',
  alt_authority: 'Uses the other’s lookup table',
  shared_alt_authority: 'Tables with one controller',
  co_entry: 'Entered together',
  co_exit: 'Sold together',
  follows: 'Follows the other',
  same_slot: 'Bought in the same slot',
  same_settings: 'Same uncommon settings',
  shared_alt: 'Same lookup table',
  shared_payer: 'Same fee payer',
  split: 'Identical balances',
  co_excite: 'Trades minutes apart, together',
  rare_overlap: 'Same uncommon coins',
  same_playbook: 'Same way of playing coins',
  exit_level: 'Sold at the same price',
  split_buy: 'Buys that split one amount',
  same_lifecycle: 'Started or stopped together',
  same_rhythm: 'Same trading hours',
  co_signed: 'Signed one transaction',
  consolidated: 'Sent the coin to a seller',
  funded_via: 'First SOL from one source, a few hops back',
  funded_back: 'Sent its first SOL, a few hops back',
  common_sweep: 'Sent SOL to the same private wallet',
  same_deposit: 'Paid the same exchange deposit address',
}

export const typeLabel = (t: string) => TYPE_LABELS[t] ?? t.replace(/_/g, ' ')

export const channelLabel = (c: Channel) => (c === 'ownership' ? 'Paper trail' : 'Moving together')

/** A tier in words: "Signed together" (a transaction both signed, or the coin sent to one that sold it), "Paper
 * trail", "Moving together". */
export const tierLabel = (t: Tier) => (t === 'signed' ? 'Signed together' : t === 'paper_trail' ? 'Paper trail' : 'Moving together')

const FAMILY_LABELS: Record<string, string> = {
  funding: 'Funding',
  transfer: 'Transfers',
  co_signed: 'Same transaction',
  alt_authority: 'Lookup table',
  consolidated: 'Coin sent to a seller',
  deposit: 'Exchange deposit',
  timing: 'Timing',
  settings: 'Trade settings',
  holdings: 'Holdings',
  overlap: 'Same coins',
  playbook: 'Same playbook',
  price: 'Price levels',
  lifecycle: 'Started or stopped together',
  rhythm: 'Same hours',
}

/** An evidence family in words. */
export const familyLabel = (f: string) => FAMILY_LABELS[f] ?? f.replace(/_/g, ' ')

/** What a map colours a wallet by: it bought and mostly held, it sold within the window, or another role (the
 * classes the filters set aside, the creator, not seen). */
export type RoleClass = 'held' | 'sold' | 'other'
export function roleClass(role: string): RoleClass {
  if (role === 'holder') return 'held'
  if (role === 'flipper' || role === 'seller') return 'sold'
  return 'other'
}
export const ROLE_CLASS_LABELS: Record<RoleClass, string> = { held: 'Bought and held', sold: 'Sold in the window', other: 'Other roles' }

/** The role classes the brain tags but keeps in the behaviour tests (its `Class::excludes`: a trading app's or bot's
 * common settings are shared by unrelated wallets, so their links are only capped); every other class is left out.
 * Used only where an answer doesn't say it itself (`left_out_of_behaviour`). */
export const KEPT_IN_TESTS = ['template']
export const leftOutOf = (role: string, said?: unknown): boolean => (typeof said === 'boolean' ? said : !KEPT_IN_TESTS.includes(role))

/** Role classes split into those the filters leave out of the behaviour tests and the others, each in its order. */
export function rolesLeftOut<T extends { leftOut: boolean }>(roles: T[]): { out: T[]; kept: T[] } {
  return { out: roles.filter((r) => r.leftOut), kept: roles.filter((r) => !r.leftOut) }
}

/** Seconds after graduation in words: "in its first second", "12 s after", "4 min after", "on its curve, 10 s before". */
export function afterWords(s: number | null): string {
  if (s == null || !Number.isFinite(s)) return '–'
  if (s < 0) return `on its curve, ${Math.round(-s)} s before`
  if (s < 1) return 'in its first second'
  return s < 90 ? `${Math.round(s)} s after` : `${Math.round(s / 60)} min after`
}

/** An error rate, short: "5% wrong" (its measured share), or "not yet measured". */
export function errorShort(e: ErrorRate): string {
  if (e.value == null) return 'not yet measured'
  const pct = e.value * 100
  return `${pct < 10 ? pct.toFixed(1).replace(/\.0$/, '') : Math.round(pct)}% wrong`
}

/** What a group claims, in the page's words. */
export const claimLabel = (c: Channel) => (c === 'ownership' ? 'Joined by a paper trail' : 'Moving together · coordination, not ownership')

/** SOL to three places at most ("12.5", "0.004"). */
export function sol(x: number): string {
  if (x === 0) return '0'
  if (Math.abs(x) < 0.001) return '<0.001'
  return x.toLocaleString('en-US', { maximumFractionDigits: x >= 100 ? 1 : 3 })
}

/** Slots after graduation as time (a slot is about 0.4 s): "in its first second", "12 s after", "on its curve". */
export function offsetWords(slots: number | null): string {
  if (slots == null) return '–'
  if (slots < 0) return `on its curve, ${Math.round(-slots * 0.4)} s before`
  if (slots < 3) return 'in its first second'
  const s = slots * 0.4
  return s < 90 ? `${Math.round(s)} s after` : `${Math.round(s / 60)} min after`
}

/** A window in words. */
export function windowLabel(w: Window): string {
  const what = w.kind === 'pool_first' ? 'Pool’s first minutes' : 'Curve’s last minutes'
  const state =
    w.state === 'done'
      ? `read · ${w.swaps.toLocaleString('en-US')} swaps`
      : w.state === 'expired'
        ? 'expired (older than the tape keeps)'
        : w.state === 'incomplete'
          ? 'missing (some transactions couldn’t be read in full)'
        : w.state === 'skipped' || w.state === 'failed'
          ? 'missing (never read)'
          : 'not read yet'
  return `${what}: ${state}`
}

/** A type's error rate at each strength it can take: "not yet measured", or "strong: …; moderate: …". */
export function typeRateWords(t: TypeRow): string {
  const ws = t.strengths.map((k) => [k, t.errorRate[k]?.words ?? 'not yet measured'] as const)
  if (ws.every(([, w]) => w === 'not yet measured')) return 'not yet measured'
  return ws.map(([k, w]) => `${k}: ${w}`).join('; ')
}

/** The links a page lists, paper trails first, then by strength; within a
 * channel and strength the brain's own order (a stable sort: the brain lists
 * a wallet's behavioural links by strength, then by the pairwise model's
 * order when one is in use), never re-sorted by type. */
export function sortedLinks(ls: Link[]): Link[] {
  const rank: Record<Strength, number> = { strong: 0, moderate: 1, weak: 2 }
  const tier = (l: Link) => (l.tier === 'signed' ? 0 : l.channel === 'ownership' ? 1 : 2)
  return [...ls].sort((x, y) => tier(x) - tier(y) || rank[x.strength] - rank[y.strength])
}

/** The other end of a link from `w`. */
export const otherEnd = (l: Link, w: string) => (l.a === w ? l.b : l.a)

/** Where a link's evidence leads: transactions on Solscan, stored answers on the brain. */
export function evidenceLinks(l: Link, max = 5): { label: string; href: string }[] {
  const out: { label: string; href: string }[] = []
  for (const t of l.txs.slice(0, max)) {
    const h = solscanLink('tx', t)
    if (h) out.push({ label: `tx ${t.slice(0, 6)}…`, href: h })
  }
  for (const e of l.evidence.slice(0, max)) {
    const h = evidenceLink(e)
    if (h) out.push({ label: `answer ${e.slice(0, 8)}`, href: h })
  }
  return out
}

/** "3 wallets", "1 wallet". */
export const plural = (n: number, one: string, many = `${one}s`) => `${n.toLocaleString('en-US')} ${n === 1 ? one : many}`

/** A share of the SOL put in: "8.3%", "<0.1%". */
export function solPct(x: number, total: number): string {
  const p = total > 0 ? (100 * x) / total : 0
  return p > 0 && p < 0.1 ? '<0.1%' : `${p.toFixed(p >= 10 ? 0 : 1)}%`
}

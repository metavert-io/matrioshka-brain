// Community voting (the community edition): the API's shapes and the pure
// functions that turn them into what the Community view shows. No React, no
// wallet, no network, so `node --test` runs them.
//
// API (crates/service/src/community/http.rs; contract in the build plan):
//   GET  /api/community                 → Community (mb-community/1)
//   GET  /api/community/me              → Me (session cookie; 401 signed out)
//   GET  /api/community/nonce?wallet=   → Nonce
//   POST /api/community/login|logout|vote|questions
//   GET  /api/community/rounds?limit=   → { rounds: Round[] }
//   GET  /api/community/vision/link     → VisionLink
//
// Token amounts and weights are in whole tokens (the mint has 6 decimals), as
// the owner settings are (`community.min_stake` 100000 means 100,000 tokens).

import { HAS_BADGE, TOKEN } from './site.ts'
import { TERMS_LINE } from './terms.ts'

export type Network = 'mainnet' | 'devnet'

export type Settings = {
  round_hours: number
  min_stake: number
  tier_weights: Record<string, number>
  quorum_share: number
  question_max_chars: number
  questions_per_round: number
  min_hold_to_watch: number
  /** Changes waiting for a later round: each applies from `from_round`. The
   * brain names the setting in full (`community.quorum_share`); the short
   * name is read too. */
  changes?: SettingChange[]
}
export type SettingChange = { key: string; value: unknown; from_round: number }

/** One of the pools. `total_staked` is null when the brain couldn't read the
 * chain; `verified`/`problem` say whether the account on chain is ours. */
export type Pool = { days: number; address: string; weight: number; total_staked: number | null; verified?: boolean | null; problem?: string | null }
export type Snapshot = { slot: number; at: string; total_weight: number; stakers: number }
/** The open round. */
export type OpenRound = { id: number; opens_at: string; closes_at: string; state?: 'open'; snapshot: Snapshot | null }
export type Candidate = {
  id: number
  kind: 'agenda' | 'question'
  title: string
  detail: string | null
  subject: string | null
  /** A shortened wallet ("Ab12…yz") for holders' questions. */
  submitted_by: string | null
  hidden?: boolean
  votes: { weight: number; voters: number }
}
/** `needed` is null while no round is open (there is no snapshot to take a share of). */
export type Quorum = { share: number; needed: number | null; current: number; met: boolean; total_weight?: number }

export type CommunityOn = {
  format: 'mb-community/1'
  enabled: true
  network: Network
  mint: string
  program: string
  token_program: string
  /** The operator's treasury wallet, which pays the site's running costs: an
   * address, or {address, holding} with its MATRIOSHKA (whole tokens; null
   * when the brain couldn't read it). Read it through treasuryOf(). */
  treasury: string | Treasury | null
  /** Wallets that never vote (the treasury, and any the operator lists). */
  excluded?: { wallet: string; reason: string }[]
  pools: Pool[]
  /** null before the first snapshot succeeds, or while the next round can't
   * open (then `problem` says why). */
  round: OpenRound | null
  candidates: Candidate[]
  quorum: Quorum
  settings: Settings
  rules: string[]
  notice: string
  /** When the next round opens (the open round's close), if the brain knows. */
  next_round_at?: string | null
  /** Why no round is open, in plain words (null when nothing is wrong). */
  problem?: string | null
  /** The technical detail behind `problem`, for the curious. */
  problem_detail?: string | null
}
export type Treasury = { address: string; holding: number | null }
export type CommunityOff = { format?: 'mb-community/1'; enabled: false; notice?: string }
export type Community = CommunityOn | CommunityOff

/** One of the wallet's stakes as /me reports it: whether it counts in the
 * open round (it is in that round's snapshot) and whether it would count in
 * the next one (open, no unstake requested, the wallet not left out). */
export type MyStake = { pool_days: number; amount: number; unstaking: boolean; unlock_at: string | null; counts_this_round: boolean; counts_next_round: boolean }
export type Me = {
  wallet: string
  /** null when the brain couldn't read the chain (then `problem` says so). */
  holding: number | null
  stakes: MyStake[]
  weight_this_round: number
  weight_next_round: number
  can_vote: boolean
  can_submit: boolean
  can_watch: boolean
  vote: { candidate_id: number } | null
  question: { id: number; state: string } | null
  /** Set when this wallet never votes (the treasury, or left out by the operator). */
  excluded?: { reason: string; words: string } | null
  problem?: string | null
}

export type RoundState = 'open' | 'researching' | 'done' | 'deferred' | 'no_quorum' | 'failed'
/** A memo's body as the brain stores it: sections of statements (each
 * number in them cited). Older fixtures and tests use plain text. */
export type MemoBody = { sections: { heading: string; statements: { text: string }[] }[] }
export type RoundMemo = { id: number; title: string; grounded: boolean; body: string | MemoBody; subject?: string; created_at?: string }
/** The agenda item a round researches (below quorum: the brain's own top item). */
export type ResearchItem = { id: number; kind: string; subject: string; title: string; detail: string }
export type Research = { state: string; kind?: string | null; item?: ResearchItem | null; conversation_id: number | null; memos: RoundMemo[]; detail: string | null }
export type RoundWeight = { candidate_id: number; title: string; kind?: 'agenda' | 'question'; weight: number; voters: number }
/** The winning candidate: the candidate, with `candidate_id` and the weight it won with. */
export type Winner = { candidate_id: number; kind: 'agenda' | 'question'; title: string; weight: number; id?: number; detail?: string | null; submitted_by?: string | null }
export type Round = {
  id: number
  opens_at: string
  closes_at: string
  state: RoundState
  /** null below quorum (the research is then `research.item`) and while open. */
  winner: Winner | null
  weights: RoundWeight[]
  /** null while the round is open (the tally is taken at the close). */
  quorum: Quorum | null
  research: Research | null
}

export type Nonce = { nonce: string; message: string; expires_at: string }
/** One film holders may watch; `available` false: not uploaded yet.
 * `poster`: its title card's link, null (or absent) when it has none. */
export type FilmEntry = { id: string; title: string; note: string; url: string; available: boolean; poster?: string | null }
/** `available` false: the link is good but no film is uploaded yet. The
 * top-level `url`/`available` are the default film; `films` lists them all,
 * left to right. */
export type VisionLink = { url: string; expires_at: string; available?: boolean; films?: FilmEntry[] }
/** A film with its link: from `films`, or the one film of an older answer. */
export type FilmLink = { id: string; title: string | null; note: string | null; url: string; expires_at: string; available: boolean; poster: string | null }
export function filmsOf(l: VisionLink): FilmLink[] {
  if (l.films?.length) return l.films.map((f) => ({ ...f, poster: f.poster ?? null, expires_at: l.expires_at }))
  return [{ id: 'first', title: null, note: null, url: l.url, expires_at: l.expires_at, available: l.available !== false, poster: null }]
}
export type QuestionAnswer = { candidate: Candidate } | { refused: string }

export { TOKEN }
export const DECIMALS = 6

// ---- numbers and time ----

const full = new Intl.NumberFormat('en-US', { maximumFractionDigits: 2 })
const compact = new Intl.NumberFormat('en-US', { notation: 'compact', maximumFractionDigits: 2 })

/** 250,000 (exact, for confirmations and inputs). `n || 0`: never "-0". */
export const tokensFull = (n: number) => full.format(n || 0)
/** 999,999 in full; 1.25M above (for tiles and bars). */
export const tokensShort = (n: number) => (Math.abs(n) < 1_000_000 ? full.format(Math.round(n) || 0) : compact.format(n))
/** "1.5×" */
export const times = (w: number) => `${full.format(w)}×`
/** "42%" (one decimal under 10%). */
export const percent = (f: number) => {
  const p = f * 100
  return `${p > 0 && p < 10 ? p.toFixed(1).replace(/\.0$/, '') : Math.round(p)}%`
}

/** The time left until `closesAtMs`, as a clock: "03:12:45" ("1 d 03:12:45" past a day). */
export function countdown(closesAtMs: number, nowMs: number): { text: string; done: boolean; seconds: number } {
  const s = Math.max(0, Math.floor((closesAtMs - nowMs) / 1000))
  const d = Math.floor(s / 86_400)
  const two = (n: number) => String(n).padStart(2, '0')
  const clock = `${two(Math.floor((s % 86_400) / 3600))}:${two(Math.floor((s % 3600) / 60))}:${two(s % 60)}`
  return { text: d > 0 ? `${d} d ${clock}` : clock, done: s === 0, seconds: s }
}

/** A length of time in words: "7 days", "21 d 4 h", "3 h 12 min", "45 s". */
export function durationWords(seconds: number): string {
  const s = Math.max(0, Math.round(seconds))
  if (s >= 86_400) {
    const d = Math.floor(s / 86_400)
    const h = Math.floor((s % 86_400) / 3600)
    if (h === 0) return d === 1 ? '1 day' : `${d} days`
    return `${d} d ${h} h`
  }
  if (s >= 3600) {
    const h = Math.floor(s / 3600)
    const m = Math.floor((s % 3600) / 60)
    return m ? `${h} h ${m} min` : `${h} h`
  }
  if (s >= 60) return `${Math.floor(s / 60)} min`
  return `${s} s`
}

const hm = new Intl.DateTimeFormat(undefined, { hour: '2-digit', minute: '2-digit' })
const dayHm = new Intl.DateTimeFormat(undefined, { month: 'short', day: 'numeric', hour: '2-digit', minute: '2-digit' })
/** 18:00, in the reader's time zone. */
export const hhmm = (ms: number) => hm.format(new Date(ms))
/** Dec 20, 14:00, in the reader's time zone. */
export const dayTime = (ms: number) => dayHm.format(new Date(ms))

/** A tier's countdown in words: "7-day", "30-day". */
export const tierName = (days: number) => `${days}-day`

/** The weight a tier gives, from the settings (the pools carry it too). */
export function tierWeight(c: Pick<CommunityOn, 'settings' | 'pools'>, days: number): number {
  return c.settings.tier_weights[String(days)] ?? c.pools.find((p) => p.days === days)?.weight ?? 1
}

// ---- amounts the holder types ----

/** Parses a typed token amount ("250,000", "1.5") into raw units, exactly. */
export function parseAmount(text: string, decimals = DECIMALS): { ok: true; raw: bigint } | { ok: false; error: string } {
  const t = text.replace(/[,_\s]/g, '')
  if (!t) return { ok: false, error: 'Enter an amount.' }
  const m = /^(\d*)(?:\.(\d*))?$/.exec(t)
  if (!m || (m[1] === '' && (m[2] ?? '') === '')) return { ok: false, error: 'Enter a number, like 250000.' }
  const frac = m[2] ?? ''
  if (frac.length > decimals) return { ok: false, error: `The token has ${decimals} decimal places at most.` }
  const raw = BigInt((m[1] || '0') + frac.padEnd(decimals, '0'))
  if (raw <= 0n) return { ok: false, error: 'Enter an amount above zero.' }
  return { ok: true, raw }
}

/** Raw units back to whole tokens (for display only). */
export const rawToTokens = (raw: bigint, decimals = DECIMALS) => Number(raw) / 10 ** decimals

/** Raw units as an exact decimal string with no grouping ("250000.5"). */
export function rawToText(raw: bigint, decimals = DECIMALS): string {
  const s = raw.toString().padStart(decimals + 1, '0')
  const whole = s.slice(0, s.length - decimals)
  const frac = s.slice(s.length - decimals).replace(/0+$/, '')
  return frac ? `${whole}.${frac}` : whole
}

// ---- the round ----

export type CandidateRow = {
  id: number
  kind: Candidate['kind']
  title: string
  detail: string | null
  by: string | null
  weight: number
  voters: number
  /** Share of the weight cast this round (0 when nobody has voted). */
  share: number
  leading: boolean
  mine: boolean
}

/** The candidates in the API's order (agenda by score, then questions as
 * asked), each with its share of the weight cast so far. The leader is the
 * one with the most weight; ties go to the earliest, as the tally does. */
export function candidateRows(candidates: Candidate[], myVote: number | null): CandidateRow[] {
  const cast = candidates.reduce((a, c) => a + c.votes.weight, 0)
  let leader: Candidate | null = null
  for (const c of candidates) if (c.votes.weight > 0 && (!leader || c.votes.weight > leader.votes.weight)) leader = c
  return candidates.map((c) => ({
    id: c.id,
    kind: c.kind,
    title: c.title,
    detail: c.detail,
    by: c.submitted_by,
    weight: c.votes.weight,
    voters: c.votes.voters,
    share: cast > 0 ? c.votes.weight / cast : 0,
    leading: leader?.id === c.id,
    mine: myVote === c.id,
  }))
}

/** The quorum bar: how far the vote weight is toward what's needed. */
export function quorumView(q: Quorum, snapshotTotal: number | null): { fill: number; met: boolean; line: string; rule: string } {
  const needed = q.needed ?? 0
  const fill = needed > 0 ? Math.min(1, q.current / needed) : q.met ? 1 : 0
  const line = `${tokensShort(q.current)} of ${tokensShort(needed)} weight needed`
  const rule =
    snapshotTotal != null ? `${percent(q.share)} of the snapshot's ${tokensShort(snapshotTotal)} total weight` : `${percent(q.share)} of the snapshot's total weight`
  return { fill, met: q.met, line, rule }
}

export type Gate = { ok: boolean; reason: string | null }

/** Why the holder can or can't vote, in words. `me` null = signed out. */
export function voteGate(me: Me | null, c: CommunityOn): Gate & { excluded?: boolean } {
  if (!me) return { ok: false, reason: 'Sign in with your wallet to vote.' }
  const why = excludedReason(c, me.wallet)
  if (why) return { ok: false, excluded: true, reason: `This wallet can't vote (${why}).` }
  if (me.can_vote) return { ok: true, reason: null }
  if (!c.round) return { ok: false, reason: 'No round is open right now, so there is nothing to vote on yet.' }
  return { ok: false, reason: weightReason(me, c, 'Voting') }
}

/** Why the holder can or can't ask a question this round. */
export function submitGate(me: Me | null, c: CommunityOn): Gate {
  if (!me) return { ok: false, reason: 'Sign in with your wallet to ask a question.' }
  const why = excludedReason(c, me.wallet)
  if (why) return { ok: false, reason: `This wallet can't ask questions (${why}).` }
  if (!c.round) return { ok: false, reason: 'No round is open right now. Questions open with the next round.' }
  // The brain decides (can_submit): a question the rules turned down doesn't
  // use up the round's, and a round may allow more than one.
  if (me.can_submit) return { ok: true, reason: null }
  if (me.can_vote && me.question?.state === 'refused')
    return { ok: false, reason: `This wallet can't ask again in round ${c.round.id}: its questions were turned down. You can ask again next round.` }
  if (me.can_vote && me.question) return { ok: false, reason: `You've asked your question for round ${c.round.id}. You can ask again next round.` }
  return { ok: false, reason: weightReason(me, c, 'Asking') }
}

function weightReason(me: Me, c: CommunityOn, what: string): string {
  const min = c.settings.min_stake
  if (!c.round) return `No round is open right now. ${what} opens with the next round.`
  if (me.weight_this_round <= 0 && me.weight_next_round > 0)
    return `Your stake counts from round ${c.round.id + 1}: this round's weights come from the snapshot taken when it opened.`
  if (me.weight_this_round < min)
    return `${what} needs at least ${tokensFull(min)} staked weight in this round's snapshot; yours is ${tokensFull(me.weight_this_round)}.`
  return `${what} isn't open to this wallet this round.`
}

/** What the holder-only preview needs. */
export function watchGate(me: Me | null, c: CommunityOn): Gate {
  const min = c.settings.min_hold_to_watch
  if (!me) return { ok: false, reason: `Sign in with a wallet that holds or stakes at least ${tokensFull(min)} ${TOKEN} to watch it.` }
  if (me.can_watch) return { ok: true, reason: null }
  if (me.holding == null) return { ok: false, reason: me.problem ?? 'The brain couldn’t read this wallet from Solana just now; try again shortly.' }
  const have = me.holding + me.stakes.reduce((a, s) => a + s.amount, 0)
  return { ok: false, reason: `The preview needs at least ${tokensFull(min)} ${TOKEN} held or staked; this wallet has ${tokensFull(have)}.` }
}

const LINK = /(https?:\/\/|www\.)\S+|\b[\w-]+\.(com|io|xyz|fun|net|org|app|finance|gg|so|ai|co)\b/i

/** The checks the brain makes before its model screen, run in the browser
 * first so the holder hears at once. The brain checks again either way. */
export function questionProblem(text: string, c: Pick<CommunityOn, 'mint' | 'pools' | 'settings'>): string | null {
  const t = text.trim()
  if (!t) return 'Write a question first.'
  const n = Array.from(t).length
  if (n > c.settings.question_max_chars) return `Keep it to ${c.settings.question_max_chars} characters (this is ${n}).`
  if (t.includes(c.mint) || c.pools.some((p) => t.includes(p.address)) || /\$matrioshka/i.test(t))
    return 'Questions can’t be about this token or its staking pools: the brain researches other markets.'
  if (LINK.test(t)) return 'Links aren’t allowed in questions.'
  return null
}

const ROUND_STATES: Record<RoundState, { health: 'good' | 'warning' | 'serious' | 'critical'; label: string }> = {
  open: { health: 'good', label: 'Voting' },
  researching: { health: 'serious', label: 'Researching' },
  done: { health: 'good', label: 'Done' },
  deferred: { health: 'warning', label: 'Deferred' },
  no_quorum: { health: 'warning', label: 'No quorum' },
  failed: { health: 'critical', label: 'Failed' },
}
export const roundState = (s: RoundState) => ROUND_STATES[s] ?? { health: 'warning' as const, label: s }

/** One sentence on what happened to a closed round. */
export function roundOutcome(r: Round): string {
  const w = r.winner?.title
  switch (r.state) {
    case 'open':
      return 'Voting is open.'
    case 'researching':
      return w ? `The brain is researching the winning question now.` : 'The brain is researching.'
    case 'done':
      return r.research?.memos.length ? `Researched; ${r.research.memos.length === 1 ? 'the memo is' : `${r.research.memos.length} memos are`} below.` : 'Researched.'
    case 'deferred':
      return r.research?.detail ?? 'The research waits for the daily spending limit to reset; the brain retries for 24 hours.'
    case 'no_quorum': {
      const q = r.quorum
      const why = q ? `Too little weight voted (${tokensShort(q.current)} of ${tokensShort(q.needed ?? 0)} needed)` : 'Too little weight voted'
      const st = r.research?.state
      if (st === 'none' || !r.research?.item) return `${why}, and the brain had no agenda item of its own to research.`
      if (st === 'done') return `${why}, so the brain researched its own top agenda item instead.`
      if (st === 'failed') return `${why}, so the brain tried its own top agenda item instead, but the research didn’t finish${r.research.detail ? `: ${r.research.detail}` : '.'}`
      if (st === 'deferred') return `${why}, so the brain researches its own top agenda item instead. ${r.research.detail ?? 'It waits for the daily spending limit to reset.'}`
      return `${why}, so the brain is researching its own top agenda item instead.`
    }
    case 'failed':
      return r.research?.detail ?? 'The research didn’t finish.'
  }
}

// ---- stakes ----

export type StakeLine = {
  state: 'counting' | 'next_round' | 'not_voting' | 'countdown' | 'unlocked'
  label: string
  unlockAt: number | null
}

const NEXT_ROUND = 'Votes from the next round (staked after this round’s snapshot)'

/** A stake entry read from Solana, in words. Times in seconds. A stake made
 * after the round's snapshot counts from the next round; a stake whose
 * countdown has started stops counting (governance rule 1). */
export function stakeLine(e: { createdTs: number; unstakeTs: number }, unstakePeriod: number, nowSec: number, snapshotSec: number | null, when: (sec: number) => string): StakeLine {
  if (e.unstakeTs > 0) {
    const unlockAt = e.unstakeTs + unstakePeriod
    if (nowSec >= unlockAt) return { state: 'unlocked', label: 'Unlocked: withdraw it whenever you like', unlockAt }
    return { state: 'countdown', label: `Unstaking: unlocks ${when(unlockAt)} (in ${durationWords(unlockAt - nowSec)}); no longer voting`, unlockAt }
  }
  if (snapshotSec != null && e.createdTs >= snapshotSec) return { state: 'next_round', label: NEXT_ROUND, unlockAt: null }
  return { state: 'counting', label: 'Voting now', unlockAt: null }
}

/** A stake as the API reports it (when the wallet isn't connected). */
export function apiStakeLine(s: MyStake, nowMs: number, when: (sec: number) => string): StakeLine {
  if (s.unstaking) {
    const at = s.unlock_at ? Date.parse(s.unlock_at) / 1000 : null
    if (at != null && nowMs / 1000 >= at) return { state: 'unlocked', label: 'Unlocked: withdraw it whenever you like', unlockAt: at }
    return { state: 'countdown', label: at != null ? `Unstaking: unlocks ${when(at)} (in ${durationWords(at - nowMs / 1000)}); no longer voting` : 'Unstaking; no longer voting', unlockAt: at }
  }
  if (s.counts_this_round) return { state: 'counting', label: 'Voting now', unlockAt: null }
  if (s.counts_next_round) return { state: 'next_round', label: NEXT_ROUND, unlockAt: null }
  return { state: 'not_voting', label: 'Staked: doesn’t vote (this wallet is left out)', unlockAt: null }
}

/** What a holder has in one pool. `staked`: still staked, so part of the
 * pool's total on chain; `unstaking`: countdown started or unlocked, which
 * Streamflow takes out of the pool's total (and which no longer votes). */
export function myPoolStake(stakes: { amount: number; unstaking: boolean }[]): { staked: number; unstaking: number } {
  let staked = 0
  let unstaking = 0
  for (const s of stakes) {
    if (s.unstaking) unstaking += s.amount
    else staked += s.amount
  }
  return { staked, unstaking }
}

/** The holder's share of a pool as a fraction (0–1), or null when there's
 * nothing to share. A total older than the stake (smaller than it) reads 1. */
export function poolShare(mine: number, total: number | null): number | null {
  if (!(mine > 0) || total == null || !(total > 0)) return null
  return Math.min(1, mine / total)
}

/** A pool share in words: "100%", "9.8%", "0.25%", "under 0.01%". */
export function shareText(f: number): string {
  const p = f * 100
  if (p > 0 && p < 0.01) return 'under 0.01%'
  return `${new Intl.NumberFormat('en-US', { maximumFractionDigits: p < 1 ? 2 : 1 }).format(p)}%`
}

/** The rent a stake locks (entry + receipt account), returned on withdrawal. */
export const STAKE_RENT_SOL = 0.0017

export type Explained = { title: string; lines: string[] }

/** What a stake transaction does, before the wallet signs it. */
export function explainStake(a: { amount: string; days: number; weight: number; pool: string; snapshot: boolean }): Explained {
  return {
    title: `Stake ${a.amount} ${TOKEN} in the ${tierName(a.days)} pool`,
    lines: [
      `Moves ${a.amount} ${TOKEN} from your wallet into the ${tierName(a.days)} pool (${short(a.pool)}) on Streamflow's staking program. This site never holds them.`,
      a.snapshot
        ? `Votes with ${times(a.weight)} weight from the next round: this round's weights were fixed when it opened.`
        : `Votes with ${times(a.weight)} weight from the next snapshot.`,
      `Stays staked until you start unstaking. Then a ${a.days}-day countdown runs, the stake stops voting, and when it ends you can withdraw.`,
      'Your wallet receives receipt tokens for the stake; they can’t be transferred.',
      `Locks about ${STAKE_RENT_SOL} SOL of rent, returned when you withdraw, plus the network fee.`,
      'Nothing pays stakers: there are no rewards.',
    ],
  }
}

/** What starting the countdown does. `unlock` is when it would end, in words. */
export function explainRequest(a: { amount: string; days: number; unlock: string }): Explained {
  return {
    title: `Start the ${tierName(a.days)} countdown`,
    lines: [
      `Starts unstaking your ${a.amount} ${TOKEN} in the ${tierName(a.days)} pool. No tokens move now.`,
      'The stake stops voting from the next round. The countdown can’t be stopped: to vote with these tokens again, withdraw them when it ends and stake again.',
      `You can withdraw from about ${a.unlock}, ${a.days} days from now. Come back then and press Withdraw.`,
      'Costs only the network fee.',
    ],
  }
}

/** What withdrawing an unlocked stake does. */
export function explainUnstake(a: { amount: string; days: number }): Explained {
  return {
    title: `Withdraw ${a.amount} ${TOKEN}`,
    lines: [
      `Returns ${a.amount} ${TOKEN} from the ${tierName(a.days)} pool to your wallet.`,
      `Closes the stake and its receipt; the rent (about ${STAKE_RENT_SOL} SOL) comes back to you.`,
      'Costs only the network fee.',
    ],
  }
}

// ---- rules, settings, sign-in ----

/** The disclosures, as the build contract lists them. The treasury line
 * shows with the treasury's address when the brain publishes one. */
export const DISCLOSURES = [
  'Staking runs on Streamflow’s staking program, which Streamflow can upgrade through its multisig.',
  'This site never holds your staked tokens: your wallet signs every stake and withdrawal itself.',
  'There are no rewards: nothing pays stakers.',
  'Holding the token gives no rights.',
  'This site is not affiliated with the token’s launcher.',
  'Nothing here is advice.',
  'The brain never trades.',
]
/** What the page says about the treasury wallet, sentence by sentence. */
export const TREASURY_SENTENCES = [
  'The operator owns and controls this wallet, and holders have no say over it.',
  'It pays the site’s running costs.',
  ...(HAS_BADGE ? [`It receives the ${TOKEN} paid for Founder Badges.`] : []),
  `It never trades ${TOKEN}.`,
  'It never votes, and its stakes never count.',
]

/** The treasury in one shape, whichever the brain sent. */
export function treasuryOf(c: Pick<CommunityOn, 'treasury'>): Treasury | null {
  const t = c.treasury
  if (!t) return null
  if (typeof t === 'string') return { address: t, holding: null }
  return { address: t.address, holding: typeof t.holding === 'number' ? t.holding : null }
}

/** Why this wallet never votes, or null. */
const EXCLUDED_WORDS: Record<string, string> = { treasury: 'the site’s treasury', operator: 'left out by the site’s operator' }

export function excludedReason(c: Pick<CommunityOn, 'excluded' | 'treasury'>, wallet: string | null | undefined): string | null {
  if (!wallet) return null
  const hit = (c.excluded ?? []).find((x) => x.wallet === wallet)
  if (hit) return EXCLUDED_WORDS[hit.reason] ?? hit.reason
  return treasuryOf(c)?.address === wallet ? 'the site’s treasury' : null
}

/** The seven rules, from the settings, for a brain that publishes none. */
export function fallbackRules(s: Settings): string[] {
  const w = s.tier_weights
  return [
    `Only staked ${TOKEN} votes: a stake in one of this page's three Streamflow pools counts if it was made before the round opened and its unstaking countdown hasn't started.`,
    `Your weight is the amount staked times the pool's weight: ${times(w['7'] ?? 1)} for the 7-day pool, ${times(w['30'] ?? 1.5)} for 30 days and ${times(w['90'] ?? 2)} for 90 days, added up across your stakes.`,
    'Each round’s weights come from a snapshot of Solana taken when the round opens; a stake made after that counts from the next round.',
    `A round needs votes worth ${percent(s.quorum_share)} of the snapshot's total weight; below that, the brain researches its own top agenda item instead.`,
    `One vote per wallet per round, changeable until the round closes; voting needs at least ${tokensFull(s.min_stake)} weight in the snapshot.`,
    'There are no rewards: nothing pays stakers.',
    'These rules and their settings are published here; a change applies from a later round and says which.',
  ]
}

const SETTING_NAMES: Record<string, string> = {
  round_hours: 'Round length',
  min_stake: 'Weight needed to vote or ask',
  tier_weights: 'Pool weights',
  quorum_share: 'Quorum',
  question_max_chars: 'Question length',
  questions_per_round: 'Questions per wallet per round',
  min_hold_to_watch: 'Held or staked to watch the preview',
}

function settingValue(key: string, v: unknown): string {
  if (key === 'round_hours') return v === 1 ? '1 hour' : `${v} hours`
  if (key === 'quorum_share' && typeof v === 'number') return `${percent(v)} of the snapshot's weight`
  if (key === 'question_max_chars') return `${v} characters`
  if (key === 'tier_weights' && v && typeof v === 'object')
    return Object.entries(v as Record<string, number>)
      .sort(([a], [b]) => Number(a) - Number(b))
      .map(([d, x]) => `${d} days ${times(x)}`)
      .join(' · ')
  if ((key === 'min_stake' || key === 'min_hold_to_watch') && typeof v === 'number') return `${tokensFull(v)} ${TOKEN}`
  return String(v)
}

/** The settings as rows, each with any change waiting for a later round. */
export function settingRows(s: Settings): { key: string; label: string; value: string; next: string | null }[] {
  return Object.keys(SETTING_NAMES).map((key) => {
    const change = (s.changes ?? []).find((p) => p.key === key || p.key === `community.${key}`)
    return {
      key,
      label: SETTING_NAMES[key],
      value: settingValue(key, (s as unknown as Record<string, unknown>)[key]),
      next: change ? `${settingValue(key, change.value)} from round ${change.from_round}` : null,
    }
  })
}

/** Checks the sign-in message the brain built before the wallet signs it:
 * it names this wallet and nonce, says it isn't a transaction, and (off a
 * local machine) names this site. Returns a problem in words, or null. */
export function signInProblem(message: string, nonce: string, wallet: string, hostname: string): string | null {
  const lines = message.split('\n')
  const head = /^(\S+) wants you to sign in with your Solana account:$/.exec(lines[0] ?? '')
  if (!head) return 'The sign-in message isn’t in the expected form, so this page won’t ask your wallet to sign it.'
  if (lines[1] !== wallet) return 'The sign-in message names a different wallet.'
  if (!lines.includes(`Nonce: ${nonce}`)) return 'The sign-in message carries a different nonce.'
  if (!message.includes('This is not a transaction and costs nothing.')) return 'The sign-in message doesn’t say it is free and not a transaction.'
  if (!message.includes(TERMS_LINE)) return 'The sign-in message doesn’t include the Terms of Service line, so this page won’t ask your wallet to sign it.'
  const local = hostname === 'localhost' || hostname === '127.0.0.1' || hostname === '[::1]'
  const domain = head[1].replace(/:\d+$/, '')
  if (!local && domain !== hostname) return `The sign-in message is for ${head[1]}, not this site (${hostname}).`
  return null
}

/** What the round panel says while no round is open: the brain's problem
 * when it has one, else when the next round opens. */
export function noRoundNotice(c: Pick<CommunityOn, 'problem' | 'next_round_at'>, nowMs: number): string {
  if (c.problem) return c.problem
  const at = c.next_round_at ? Date.parse(c.next_round_at) : NaN
  if (Number.isFinite(at) && at - nowMs > 90_000) return `No round is open right now. The next one opens at ${hhmm(at)} your time.`
  return 'No round is open right now. The next one opens within a minute, as soon as the brain has taken its snapshot of the stakes.'
}

/** A memo's body as paragraphs under their headings (plain text stays one block per blank-line paragraph). */
export function memoParagraphs(body: RoundMemo['body'] | null | undefined): { heading: string | null; paragraphs: string[] }[] {
  if (typeof body === 'string') return [{ heading: null, paragraphs: body.split(/\n\s*\n/).filter((p) => p.trim()) }]
  if (!body || !Array.isArray(body.sections)) return []
  return body.sections
    .map((s) => ({ heading: s.heading || null, paragraphs: (s.statements ?? []).map((t) => t.text).filter((t) => typeof t === 'string' && t.trim()) }))
    .filter((s) => s.paragraphs.length > 0)
}

// ---- links ----

/** Solscan's page for an account (the treasury's holdings are easy to read there). */
export const solscan = (address: string, network: Network) => `https://solscan.io/account/${encodeURIComponent(address)}${network === 'devnet' ? '?cluster=devnet' : ''}`

export function explorer(kind: 'address' | 'tx' | 'block', id: string | number, network: Network): string {
  const q = network === 'devnet' ? '?cluster=devnet' : ''
  return `https://explorer.solana.com/${kind}/${encodeURIComponent(String(id))}${q}`
}

/** A Solana address, shortened: 4q1u…Ly8f. */
export const short = (a: string) => (a.length > 12 ? `${a.slice(0, 4)}…${a.slice(-4)}` : a)

/** The cluster's public RPC, which the browser reads stakes from and the wallet sends through. */
/** The network's public RPC: what the wallet adapter is given, so it tells
 * the wallet the right network (it reads the network from this address).
 * The page itself never reads from it: mainnet's refuses web pages. */
export const publicRpc = (network: Network) => (network === 'devnet' ? 'https://api.devnet.solana.com' : 'https://api.mainnet-beta.solana.com')
/** Where the page reads Solana: through this site's brain, which relays a
 * few read methods to the network's RPC (mainnet's public RPC refuses
 * requests from web pages). Wallets send transactions themselves. */
export const chainRpc = (origin: string = globalThis.location?.origin ?? '') => `${origin}/api/community/rpc`
